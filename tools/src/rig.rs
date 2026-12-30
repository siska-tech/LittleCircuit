//! The application with a simulated display, keyboard, clock and folder.
use littlecircuit_engine::export;
use littlecircuit_engine::format::{MAX, Window, load, seal, write};
use littlecircuit_studio::app::{Export, MAX_FILES};
use littlecircuit_studio::{Failure, FileEntry, Fonts, Job, Key, KeyEvent, Place, Strip, Studio, World, paint};
use littledors_gui::ldf1::Ldf1Font;
use littledors_gui::render::{BandPresenter, DisplaySink, PixelBuffer, PresentStep, Rect};
use littledors_sdk::display::{Caps, Fence, Format, Handle, Kind, MAX_TRANSFER, Outcome, Rect as DisplayRect};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const SIDE: usize = 320;
const HANDLE: Handle = Handle { display: 1, owner: 1, generation: 1 };
const FENCE: Fence = Fence { handle: HANDLE, ticket: 1, kind: Kind::Transfer };

/// The panel: accepts rectangles as the display service does.
pub struct Panel {
    pub pixels: Vec<u16>,
}

fn caps() -> Caps {
    Caps { width: 320, height: 320, format: Format::Rgb565, max_bytes: MAX_TRANSFER as u16, partial: true, cell_pixels: None }
}

impl DisplaySink for Panel {
    fn caps(&self) -> Caps {
        caps()
    }
    fn handle(&self) -> Handle {
        HANDLE
    }
    fn transfer(&mut self, r: DisplayRect, stride: u32, payload: &[u8]) -> Result<Fence, i32> {
        assert!(payload.len() <= MAX_TRANSFER && payload.len() == stride as usize * r.height as usize);
        for (y, row) in payload.chunks(stride as usize).enumerate() {
            for (x, p) in row.chunks(2).take(r.width as usize).enumerate() {
                self.pixels[(r.y as usize + y) * SIDE + r.x as usize + x] = u16::from_le_bytes([p[0], p[1]]);
            }
        }
        Ok(FENCE)
    }
    fn present(&mut self, _: DisplayRect) -> Result<Fence, i32> {
        Ok(FENCE)
    }
    fn poll(&mut self, _: Fence) -> Result<Option<Outcome>, i32> {
        Ok(Some(Outcome::Complete))
    }
    fn cancel(&mut self, _: Fence) -> Result<(), i32> {
        Ok(())
    }
    fn stop(&mut self) -> Result<(), i32> {
        Ok(())
    }
}

pub struct Rig {
    pub studio: Box<Studio>,
    pub world: Box<World>,
    pub panel: Panel,
    face: Vec<u8>,
    presenter: BandPresenter,
    strip: Box<Strip>,
    band: Vec<u8>,
    hashes: [u32; SIDE],
    pub ms: u32,
    /// The card: read-only samples and the writable folder.
    pub gallery: BTreeMap<String, Vec<u8>>,
    pub data: BTreeMap<String, Vec<u8>>,
    pub writable: bool,
    /// Bytes sent to the panel.
    pub sent: u64,
    /// Recording: receives the panel every `FRAME` ms.
    pub film: Option<Box<dyn FnMut(&[u16])>>,
    /// Time between keys while recording.
    pub pace: u32,
}

/// Milliseconds per recorded frame (25 per second).
const FRAME: u32 = 40;

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn name(b: &[u8]) -> String {
    String::from_utf8(b.iter().copied().take_while(|&b| b != 0).collect()).unwrap()
}

impl Default for Rig {
    fn default() -> Self {
        Self::new()
    }
}

fn load_face() -> Vec<u8> {
    if let Ok(env_path) = std::env::var("LITTLEDORS_FACE_LDF") {
        return std::fs::read(&env_path).expect("LITTLEDORS_FACE_LDF");
    }
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for rel in ["../assets/mixed.ldf", "../../sdk/template/assets/phase9/mixed.ldf"] {
        let p = here.join(rel);
        if p.is_file() {
            return std::fs::read(&p).expect("system face");
        }
    }
    std::fs::read(here.join("../assets/mixed.ldf")).expect("system face")
}

impl Rig {
    pub fn new() -> Self {
        let face = load_face();
        let mut r = Self {
            studio: Box::new(Studio::new()),
            world: Box::new(World::new()),
            panel: Panel { pixels: vec![0; SIDE * SIDE] },
            face,
            presenter: BandPresenter::new(),
            strip: Box::new(Strip::new()),
            band: vec![0; MAX_TRANSFER],
            hashes: [0; SIDE],
            ms: 0,
            gallery: BTreeMap::new(),
            data: BTreeMap::new(),
            writable: true,
            sent: 0,
            film: None,
            pace: 0,
        };
        r.world.rebuild();
        r.studio.mark_all();
        r.flush();
        r
    }

    /// Put the samples on the card.
    pub fn fill_gallery(&mut self) {
        for (stem, text) in crate::gallery::sources() {
            let circuit = crate::plan::compile(&text).expect("sample").circuit;
            self.gallery.insert(crate::gallery::file_name(&stem) + ".LCT", encode(&circuit));
        }
    }

    /// Send every dirty rectangle to the panel.
    pub fn flush(&mut self) {
        let face = Fonts { face: Ldf1Font::open(&self.face, 0) };
        assert!(face.face.is_some());
        for _ in 0..100_000 {
            let mut dirty = core::mem::replace(&mut self.studio.dirty, littledors_gui::render::DirtyList::new(320, 320, 1));
            let before = self.presenter.pixels;
            let (s, w, strip) = (&self.studio, &self.world, &mut self.strip);
            let step = self.presenter.step_cached(&mut self.panel, &mut dirty, &mut self.band, &mut self.hashes, |pb, r| {
                strip.band(s, w, &face, pb, r)
            });
            self.studio.dirty = dirty;
            self.sent += (self.presenter.pixels - before) * 2;
            match step.expect("display") {
                PresentStep::Idle => {
                    self.strip.clear();
                    if self.studio.dirty.is_empty() {
                        return;
                    }
                }
                PresentStep::Presented => self.strip.clear(),
                _ => {}
            }
        }
        panic!("the display never becomes idle");
    }

    /// The whole screen painted from scratch, for comparison.
    pub fn repaint(&self) -> Vec<u16> {
        let fonts = Fonts { face: Ldf1Font::open(&self.face, 0) };
        let mut bytes = vec![0; SIDE * SIDE * 2];
        let mut pb = PixelBuffer::new(&mut bytes, Format::Rgb565, 320, 320).unwrap();
        paint(&self.studio, &self.world, &fonts, &mut pb, Rect::new(0, 0, 320, 320));
        bytes.chunks(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect()
    }

    /// Let `ms` pass in steps of about one frame.
    pub fn wait(&mut self, ms: u32) {
        let end = self.ms + ms;
        while self.ms < end {
            self.ms = end.min(self.ms + if self.film.is_some() { FRAME } else { 25 });
            self.jobs();
            self.studio.tick(&mut self.world, self.ms, 20_000);
            if self.film.is_some() {
                self.flush();
                if let Some(film) = &mut self.film {
                    film(&self.panel.pixels);
                }
            }
        }
    }

    pub fn event(&mut self, key: Key, down: bool, ctrl: bool) {
        self.studio.key(&mut self.world, KeyEvent { key, down, ctrl });
        self.jobs();
    }
    /// Press and release.
    pub fn press(&mut self, key: Key) {
        self.event(key, true, false);
        self.wait(self.pace);
        self.event(key, false, false);
    }
    pub fn ctrl(&mut self, c: char) {
        self.event(Key::Char(c), true, true);
        self.event(Key::Char(c), false, true);
    }
    /// Type characters; `\n` is Enter, `\x1b` Esc.
    pub fn keys(&mut self, s: &str) {
        for c in s.chars() {
            self.press(match c {
                '\n' => Key::Enter,
                '\x1b' => Key::Esc,
                '\t' => Key::Tab,
                c => Key::Char(c),
            });
        }
    }
    /// Move the cursor with arrow keys.
    pub fn go(&mut self, x: u8, y: u8) {
        while self.studio.cursor.0 != x {
            self.press(if self.studio.cursor.0 < x { Key::Right } else { Key::Left });
        }
        while self.studio.cursor.1 != y {
            self.press(if self.studio.cursor.1 < y { Key::Down } else { Key::Up });
        }
    }

    pub fn png(&mut self, scale: usize) -> Vec<u8> {
        self.flush();
        crate::png::encode(&self.panel.pixels, SIDE, scale)
    }

    /// Do pending storage work, as the device shell does in small steps.
    pub fn jobs(&mut self) {
        while let Some(job) = self.studio.job.take() {
            let r = self.perform(job);
            self.studio.done(&mut self.world, job, r);
        }
    }

    fn perform(&mut self, job: Job) -> Result<(), Failure> {
        match job {
            Job::List => {
                let list = self.data.keys().map(|n| (n, Place::Data)).chain(self.gallery.keys().map(|n| (n, Place::Gallery)));
                let mut n = 0;
                for (file, place) in list.filter(|(n, _)| n.ends_with(".LCT")).take(MAX_FILES) {
                    let mut e = FileEntry { name: [0; 8], place };
                    let stem = file.trim_end_matches(".LCT").as_bytes();
                    e.name[..stem.len()].copy_from_slice(stem);
                    self.studio.files[n] = e;
                    n += 1;
                }
                self.studio.file_count = n as u8;
                Ok(())
            }
            Job::Load(f) => {
                let from = if f.place == Place::Data { &self.data } else { &self.gallery };
                let bytes = from.get(&(name(&f.name) + ".LCT")).ok_or(Failure::Io)?;
                load(bytes, &mut self.world.circuit).map_err(Failure::Format)
            }
            Job::Save { name: file, replace } => {
                if !self.writable {
                    return Err(Failure::ReadOnly);
                }
                if !replace && self.data.contains_key(&(name(&file) + ".LCT")) {
                    return Err(Failure::Exists);
                }
                self.studio.stamp(&mut self.world);
                self.data.insert(name(&file) + ".LCT", encode(&self.world.circuit));
                Ok(())
            }
            Job::Export { what, name: file, replace } => {
                if !self.writable {
                    return Err(Failure::ReadOnly);
                }
                let w = &self.world;
                let text = whole(|o| match what {
                    Export::Netlist => export::netlist(&w.circuit, &w.sim, o),
                    Export::Vcd => export::vcd(&w.circuit, &w.analyzer, o),
                    Export::Wave => export::wave_csv(&w.circuit, &w.analyzer, o),
                    Export::Truth => export::truth_csv(&w.circuit, &w.table, o),
                });
                let ext = match what {
                    Export::Netlist => ".NET",
                    Export::Vcd => ".VCD",
                    _ => ".CSV",
                };
                if !replace && self.data.contains_key(&(name(&file) + ext)) {
                    return Err(Failure::Exists);
                }
                self.data.insert(name(&file) + ext, text);
                Ok(())
            }
        }
    }
}

/// Collect a streamed export in pieces of 512 bytes.
pub fn whole(mut f: impl FnMut(&mut Window)) -> Vec<u8> {
    let mut all = vec![];
    loop {
        let mut buf = [0; 512];
        let mut w = Window::new(all.len(), &mut buf);
        f(&mut w);
        let n = w.len();
        all.extend(&buf[..n]);
        if n < buf.len() {
            return all;
        }
    }
}

pub fn encode(c: &littlecircuit_engine::circuit::Circuit) -> Vec<u8> {
    let mut out = vec![0; MAX];
    let n = write(c, seal(c), 0, &mut out);
    out.truncate(n);
    out
}

/// Run a session script; the ARM model (xap/model.cjs) runs the same file.
/// Lines: `key NAME`, `ctrl C`, `type TEXT`, `wait MS`, `frame NAME`; only
/// for recordings: `pace MS` (between keys).
pub fn session(r: &mut Rig, text: &str, mut frame: impl FnMut(&mut Rig, &str)) {
    for line in text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
        match verb {
            "key" => {
                let mut parts = rest.split(' ');
                let key = named(parts.next().unwrap());
                for _ in 0..parts.next().map_or(1, |n| n.parse().unwrap()) {
                    r.press(key);
                }
            }
            "ctrl" => r.ctrl(rest.chars().next().unwrap()),
            "type" => r.keys(rest),
            "wait" => r.wait(rest.parse().unwrap()),
            "pace" => r.pace = rest.parse().unwrap(),
            // `look`: a picture that depends on the time, not compared.
            "frame" | "look" => {
                r.wait(100);
                r.flush();
                frame(r, rest);
            }
            _ => panic!("unknown line: {line}"),
        }
    }
}

fn named(s: &str) -> Key {
    match s {
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "enter" => Key::Enter,
        "esc" => Key::Esc,
        "space" => Key::Char(' '),
        "tab" => Key::Tab,
        "bs" => Key::Backspace,
        "del" => Key::Delete,
        "home" => Key::Home,
        "end" => Key::End,
        "pgup" => Key::PageUp,
        "pgdn" => Key::PageDown,
        f => Key::F(f.strip_prefix('f').and_then(|n| n.parse().ok()).expect("key name")),
    }
}
