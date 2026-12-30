//! LittleCircuit XAP for LittleDOrS (PicoCalc RP2350 GENERAL).
//!
//! Each cooperative STEP reads input, advances the simulation by a bounded
//! amount of work, does one step of a file job and sends a few rows to the
//! display. A circuit that is too heavy for the chosen speed slows virtual
//! time down, never the interface.
#![no_std]
#![no_main]

mod jobs;
mod keys;

use core::fmt::Write;
use littlecircuit_studio::draw::Buf;
use littlecircuit_studio::{Fonts, Key, KeyEvent, Strip, Studio, World};
use littledors_gui::ldf1::Ldf1Font;
use littledors_gui::render::{BandPresenter, DirtyList, DisplaySink, PresentStep, Rect};
use littledors_gui::sdk_sink::SdkDisplaySink;
use littledors_sdk::display::{self, Caps, Handle};
use littledors_sdk::font::render::Display;
use littledors_sdk::{Api, CONTINUE, DEINIT, INIT, INVALID, IO, STEP, STOP, UNSUPPORTED, input, io, vfs};

/// Component evaluations per STEP.
const WORK: u32 = 600;
/// Display operations per STEP, and the time after which none is begun.
const DRAWS: usize = 12;
const DRAW_US: u64 = 4_000;
/// Rows painted by one display operation at most: the presenter goes through
/// all rows of a region at once while they are unchanged.
const SLICE: i16 = 16;

pub struct Host<'a> {
    api: &'a Api,
    owner: u32,
}

impl<'a> Host<'a> {
    fn call(&self, op: u32, request: &[u8], response: &mut [u8]) -> i32 {
        // The Core checks the buffers against the foreground image.
        unsafe {
            (self.api.dispatch)(self.owner, op, request.as_ptr(), request.len() as u32, response.as_mut_ptr(), response.len() as u32)
        }
    }
    fn now(&self) -> Result<u64, i32> {
        let mut reply = [0; 8];
        match self.call(io::MONOTONIC, &io::VERSION, &mut reply) {
            0 => Ok(u64::from_le_bytes(reply)),
            e => Err(e),
        }
    }
    fn input(&self) -> input::Client<'a> {
        unsafe { input::Client::new(self.api, self.owner) }
    }
    pub fn vfs(&self) -> vfs::Client<'a> {
        unsafe { vfs::Client::new(self.api, self.owner) }
    }
    fn display(&self) -> Display<'a> {
        unsafe { Display::new(self.api, self.owner) }
    }
    fn log(&self, message: &[u8]) {
        self.call(littledors_sdk::LOG, message, &mut []);
    }
}

#[derive(Default)]
struct Metrics {
    steps: u32,
    step_max: u32,
    tick_max: u32,
    draw_max: u32,
    key_max: u32,
    events: u64,
}

struct App {
    opening: bool,
    face_map: Option<vfs::immutable::Mapping>,
    fonts: Fonts<'static>,
    focus: Option<input::Focus>,
    repeat: keys::Repeat,
    screen: Option<(Caps, Handle)>,
    presenter: BandPresenter,
    /// The region being sent, and the rest of the one it was cut from.
    slice: DirtyList<1>,
    rest: Rect,
    strip: Strip,
    packet: [u8; display::HEADER + display::MAX_TRANSFER],
    hashes: [u32; 320],
    jobs: jobs::Jobs,
    /// A key waits to become visible since this time.
    pressed: Option<u64>,
    metrics: Metrics,
}

impl App {
    const fn new() -> Self {
        Self {
            opening: true,
            face_map: None,
            fonts: Fonts { face: None },
            focus: None,
            repeat: keys::Repeat::new(),
            screen: None,
            presenter: BandPresenter::new(),
            slice: DirtyList::new(320, 320, 1),
            rest: Rect::new(0, 0, 0, 0),
            strip: Strip::new(),
            packet: [0; display::HEADER + display::MAX_TRANSFER],
            hashes: [0; 320],
            jobs: jobs::Jobs::new(),
            pressed: None,
            metrics: Metrics { steps: 0, step_max: 0, tick_max: 0, draw_max: 0, key_max: 0, events: 0 },
        }
    }

    fn start(&mut self, host: &Host, s: &mut Studio, w: &mut World) -> Result<(), i32> {
        let caps = host.display().query()?;
        if caps.format != display::Format::Rgb565 || (caps.width, caps.height) != (320, 320) || caps.max_bytes < 640 || !caps.partial {
            return Err(UNSUPPORTED);
        }
        self.load_face(host);
        self.focus = Some(host.input().acquire()?);
        self.screen = Some((caps, host.display().acquire()?));
        if let Some(settings) = self.jobs.load_settings(host) {
            s.settings = settings;
        }
        w.rebuild();
        s.mark_all();
        self.opening = false;
        Ok(())
    }

    fn load_face(&mut self, host: &Host) {
        let vfs = host.vfs();
        if vfs.discover_immutable().is_err() {
            return host.log(b"LCIRCUIT: no immutable assets, small font only\r\n");
        }
        let Ok(map) = vfs.map_immutable("/assets/face.ldf") else {
            return host.log(b"LCIRCUIT: /assets/face.ldf missing, small font only\r\n");
        };
        // The mapping stays leased until `retire`, which drops the face first.
        let bytes: &'static [u8] =
            unsafe { core::slice::from_raw_parts(core::ptr::with_exposed_provenance(map.address as usize), map.length as usize) };
        self.fonts.face = Ldf1Font::open(bytes, 0);
        if self.fonts.face.is_some() {
            self.face_map = Some(map);
        } else {
            let _ = vfs.unmap_immutable(map);
            host.log(b"LCIRCUIT: face.ldf is not LDF1\r\n");
        }
    }

    fn read_input(&mut self, host: &Host, s: &mut Studio, w: &mut World, now: u64) -> Result<(), i32> {
        let client = host.input();
        let focus = self.focus.as_ref().ok_or(IO)?;
        for _ in 0..8 {
            let Some(e) = client.poll(focus)? else { break };
            if matches!(e.kind, input::RESET | input::DISCONNECT) {
                self.repeat.clear();
                // A push button must not stay pressed.
                s.key(w, KeyEvent { key: Key::Enter, down: false, ctrl: false });
                continue;
            }
            if e.kind != input::KEY {
                continue;
            }
            let Some(k) = keys::translate(e.code, e.modifiers, e.flags & input::USAGE != 0, e.flags & input::DOWN != 0) else { continue };
            self.repeat.event(k, now, e.flags & input::REPEAT != 0);
            self.pressed = self.pressed.or(Some(now));
            s.key(w, k);
        }
        if let Some(k) = self.repeat.tick(now) {
            self.pressed = self.pressed.or(Some(now));
            s.key(w, k);
        }
        Ok(())
    }

    fn draw(&mut self, host: &Host, s: &mut Studio, w: &World) -> Result<(), i32> {
        let Some((caps, handle)) = self.screen else { return Ok(()) };
        let mut sink = SdkDisplaySink::new(host.display(), caps, handle);
        let start = host.now()?;
        for _ in 0..DRAWS {
            if self.slice.is_empty() {
                if self.rest.is_empty() {
                    self.rest = s.dirty.take_first().unwrap_or(self.rest);
                }
                let r = self.rest;
                let h = r.h.min(SLICE);
                self.slice.push(Rect::new(r.x, r.y, r.w, h));
                self.rest = Rect::new(r.x, r.y + h, r.w, r.h - h);
            }
            let (strip, fonts) = (&mut self.strip, &self.fonts);
            let studio = &*s;
            let step = self.presenter.step_cached(&mut sink, &mut self.slice, &mut self.packet, &mut self.hashes, |pb, r| {
                strip.band(studio, w, fonts, pb, r)
            });
            match step? {
                PresentStep::Idle => {
                    self.strip.clear();
                    if s.dirty.is_empty() && self.slice.is_empty() && self.rest.is_empty() {
                        break;
                    }
                }
                PresentStep::Presented => {
                    self.strip.clear();
                    if s.dirty.is_empty()
                        && self.slice.is_empty()
                        && self.rest.is_empty()
                        && let Some(t) = self.pressed.take()
                    {
                        self.metrics.key_max = self.metrics.key_max.max(host.now()?.saturating_sub(t) as u32);
                    }
                }
                PresentStep::Waiting => break,
                PresentStep::Transferred => {}
            }
            if host.now()? - start > DRAW_US {
                break;
            }
        }
        Ok(())
    }

    fn step(&mut self, host: &Host, s: &mut Studio, w: &mut World) -> Result<i32, i32> {
        if self.opening {
            self.start(host, s, w)?;
            return Ok(CONTINUE);
        }
        if s.quit {
            // Give the devices back first, then store the settings.
            if self.screen.is_some() {
                self.release(host);
                return Ok(CONTINUE);
            }
            if self.jobs.busy() {
                self.jobs.step(host, s, w);
                return Ok(CONTINUE);
            }
            if core::mem::take(&mut s.settings_changed) && self.jobs.save_settings(&s.settings) {
                return Ok(CONTINUE);
            }
            return Ok(0);
        }
        let now = host.now()?;
        // Keys typed during a file job wait in the Core's queue.
        if !self.jobs.busy() {
            self.read_input(host, s, w, now)?;
        }
        let t0 = host.now()?;
        let before = w.sim.stats.events;
        s.tick(w, (now / 1000) as u32, WORK);
        self.metrics.events += w.sim.stats.events.saturating_sub(before) as u64;
        let t1 = host.now()?;
        if !self.jobs.busy()
            && let Some(job) = s.job.take()
        {
            self.jobs.start(host, job, s, w);
        }
        self.jobs.step(host, s, w);
        let t2 = host.now()?;
        self.draw(host, s, w)?;
        let t3 = host.now()?;
        let m = &mut self.metrics;
        m.steps += 1;
        m.step_max = m.step_max.max((t3 - now) as u32);
        m.tick_max = m.tick_max.max((t1 - t0) as u32);
        m.draw_max = m.draw_max.max((t3 - t2) as u32);
        Ok(CONTINUE)
    }

    fn release(&mut self, host: &Host) {
        if let Some((caps, handle)) = self.screen.take() {
            // This line is how numbers are collected on the hardware.
            let (m, p) = (&self.metrics, &self.presenter);
            let mut b = Buf::<200>::new();
            let _ = write!(
                b,
                "LCIRCUIT steps={} step_us={} tick_us={} draw_us={} key_us={} events={} rows={} skipped={} presents={}\r\n",
                m.steps, m.step_max, m.tick_max, m.draw_max, m.key_max, m.events as u32, p.transfers, p.skipped, p.presents
            );
            host.log(b.as_str().as_bytes());
            let _ = SdkDisplaySink::new(host.display(), caps, handle).stop();
        }
        if let Some(focus) = self.focus.take() {
            let _ = host.input().release(focus);
        }
    }

    fn retire(&mut self, host: &Host) {
        self.release(host);
        self.jobs.close(host);
        self.fonts.face = None;
        if let Some(map) = self.face_map.take() {
            let _ = host.vfs().unmap_immutable(map);
        }
    }
}

static mut APP: App = App::new();
static mut STUDIO: Studio = Studio::new();
static mut WORLD: World = World::new();

/// # Safety
/// The OS launches one instance and serializes entry calls and teardown.
#[unsafe(no_mangle)]
#[unsafe(link_section = ".text.module_entry")]
pub unsafe extern "C" fn module_entry(api: *const Api, owner: u32, op: u32, _argument: u32) -> i32 {
    let Some(api) = (unsafe { api.as_ref() }).filter(|api| api.compatible(0)) else {
        return INVALID;
    };
    let host = Host { api, owner };
    let app = unsafe { &mut *core::ptr::addr_of_mut!(APP) };
    let studio = unsafe { &mut *core::ptr::addr_of_mut!(STUDIO) };
    let world = unsafe { &mut *core::ptr::addr_of_mut!(WORLD) };
    match op {
        INIT => 0,
        STEP => app.step(&host, studio, world).unwrap_or_else(|error| {
            host.log(b"LCIRCUIT: device I/O failed\r\n");
            error
        }),
        STOP | DEINIT => {
            app.retire(&host);
            0
        }
        _ => INVALID,
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // An undefined instruction enters the Core's application fault path.
    unsafe { core::arch::asm!("udf #0", options(noreturn)) }
}
