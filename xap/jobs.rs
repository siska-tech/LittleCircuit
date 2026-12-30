//! File jobs, one bounded step per module STEP.
//!
//! * Samples: `/sd/lcircuit/*.LCT`, only read.
//! * Circuits: `/sd/data/*.LCT`, or the internal volume where that is
//!   writable. The folder on the card comes with the kit and is never made
//!   here: a new FAT folder clears a whole cluster in one operation.
//! * Loading verifies the whole file before the circuit is touched.
//! * Saving writes and syncs a second file (`NAME.LCN`) first. FAT cannot
//!   rename over a file, so the old one is then removed and the new one
//!   renamed. If power fails in between, `NAME.LCN` is complete and is listed
//!   and loaded in its place. This is not atomic in the LittleFS sense.
use crate::Host;
use littlecircuit_engine::export;
use littlecircuit_engine::format::{Loader, Window, seal, write};
use littlecircuit_studio::app::{Export, MAX_FILES, Settings};
use littlecircuit_studio::i18n::Lang;
use littlecircuit_studio::{Failure, FileEntry, Job, Place, Studio, World};
use littledors_sdk::vfs::{Client, FileId, v11 as wire};
use littledors_sdk::{IO, NOT_FOUND};

const CHUNK: usize = 512;
const SAMPLES: &str = "/sd/lcircuit";
const SETTINGS: usize = 6 + 4 * 9;

#[derive(Clone, Copy)]
struct Path {
    b: [u8; 40],
    n: usize,
}
impl Path {
    const EMPTY: Self = Self { b: [0; 40], n: 0 };
    fn of(parts: &[&[u8]]) -> Self {
        let mut p = Self::EMPTY;
        for &c in parts.iter().flat_map(|p| p.iter()).filter(|c| **c != 0).take(p.b.len()) {
            p.b[p.n] = c;
            p.n += 1;
        }
        p
    }
    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.b[..self.n]).unwrap_or("")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    List { samples: bool, index: u32 },
    Check,
    Load,
    /// Before writing: is there a target, or only a left-over replacement?
    Look,
    Recover,
    Open,
    Write,
    Sync,
    Clear,
    Rename,
}

pub struct Jobs {
    phase: Phase,
    job: Option<Job>,
    file: Option<FileId>,
    wait: Option<wire::Completion>,
    loader: Loader,
    buf: [u8; CHUNK],
    target: Path,
    fresh: Path,
    at: usize,
    seal: (usize, u32),
    /// Folder for the user's files, with a slash; empty if there is none.
    base: &'static str,
    writable: bool,
    stored: Option<Settings>,
}

fn failure(e: i32) -> Failure {
    if e == wire::READ_ONLY { Failure::ReadOnly } else { Failure::Io }
}

fn encode_settings(s: &Settings, out: &mut [u8]) {
    out[..6].copy_from_slice(&[b'L', b'C', b'S', b'1', s.lang as u8, s.theme]);
    for (d, f) in out[6..].chunks_exact_mut(9).zip(&s.recent) {
        d[..8].copy_from_slice(&f.name);
        d[8] = (f.place == Place::Data) as u8;
    }
}

fn decode_settings(b: &[u8]) -> Option<Settings> {
    if b.len() != SETTINGS || &b[..4] != b"LCS1" {
        return None;
    }
    let mut s = Settings { lang: *Lang::ALL.get(b[4] as usize)?, theme: b[5] % 5, recent: [FileEntry::EMPTY; 4] };
    for (f, d) in s.recent.iter_mut().zip(b[6..].chunks_exact(9)) {
        // Anything but a plain name ends the list.
        let ok = |c: &u8| *c == 0 || c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-');
        if d[0] == 0 || !d[..8].iter().all(ok) {
            break;
        }
        f.name.copy_from_slice(&d[..8]);
        f.place = if d[8] != 0 { Place::Data } else { Place::Gallery };
    }
    Some(s)
}

impl Jobs {
    pub const fn new() -> Self {
        Self {
            phase: Phase::Idle,
            job: None,
            file: None,
            wait: None,
            loader: Loader::new(),
            buf: [0; CHUNK],
            target: Path::EMPTY,
            fresh: Path::EMPTY,
            at: 0,
            seal: (0, 0),
            base: "",
            writable: false,
            stored: None,
        }
    }
    pub fn busy(&self) -> bool {
        self.phase != Phase::Idle
    }

    /// Find where circuits are kept. STAT speaks for its own volume; the
    /// FEATURES flags speak for any, so they cannot choose.
    fn probe(&mut self, host: &Host) {
        const GRANTED: u32 = wire::WRITABLE_VOLUME | wire::WRITE_GRANTED;
        let vfs = host.vfs();
        let folder = |p: &str| vfs.stat(p).is_ok_and(|m| m.directory);
        let internal = vfs.stat("/").is_ok_and(|m| !m.read_only);
        self.base = match internal {
            true if folder("/data") => "/data/",
            true => "/",
            false if folder("/sd/data") => "/sd/data/",
            false => "",
        };
        self.writable = vfs.features().is_ok_and(|f| f.flags & GRANTED == GRANTED);
    }

    pub fn load_settings(&mut self, host: &Host) -> Option<Settings> {
        self.probe(host);
        let vfs = host.vfs();
        let file = vfs.open(Path::of(&[self.base.as_bytes(), b"LCIRCUIT.CFG"]).as_str()).ok()?;
        let n = vfs.read(file, &mut self.buf);
        let _ = vfs.close(file);
        self.stored = decode_settings(&self.buf[..n.ok()?]);
        self.stored
    }

    /// True if a write was started.
    pub fn save_settings(&mut self, s: &Settings) -> bool {
        if self.busy() || !self.writable || self.base.is_empty() || self.stored == Some(*s) {
            return false;
        }
        self.stored = Some(*s);
        self.job = None;
        self.write_to(b"LCIRCUIT", b".CFG", b".CFN");
        true
    }

    fn write_to(&mut self, name: &[u8], ext: &[u8], fresh: &[u8]) {
        self.target = Path::of(&[self.base.as_bytes(), name, ext]);
        self.fresh = Path::of(&[self.base.as_bytes(), name, fresh]);
        self.at = 0;
        self.wait = None;
        self.phase = Phase::Look;
    }

    pub fn start(&mut self, host: &Host, job: Job, s: &mut Studio, w: &mut World) {
        self.job = Some(job);
        self.probe(host);
        match job {
            Job::List => {
                s.file_count = 0;
                self.phase = Phase::List { samples: self.base.is_empty(), index: 0 };
            }
            Job::Load(_) => {
                self.loader = Loader::new();
                self.phase = Phase::Check;
            }
            Job::Save { name, .. } | Job::Export { name, .. } => {
                if !self.writable || self.base.is_empty() {
                    self.job = None;
                    let why = if self.writable { Failure::NoFolder } else { Failure::ReadOnly };
                    return s.done(w, job, Err(why));
                }
                if let Job::Export { what, .. } = job {
                    let ext: &[u8] = match what {
                        Export::Netlist => b".NET",
                        Export::Vcd => b".VCD",
                        Export::Wave | Export::Truth => b".CSV",
                    };
                    self.write_to(&name, ext, b".TMP");
                } else {
                    s.stamp(w);
                    self.seal = seal(&w.circuit);
                    self.write_to(&name, b".LCT", b".LCN");
                }
            }
        }
    }

    pub fn step(&mut self, host: &Host, s: &mut Studio, w: &mut World) {
        let r = match self.phase {
            Phase::Idle => return,
            Phase::List { samples, index } => self.list(host, s, samples, index),
            Phase::Check | Phase::Load => self.load(host, w),
            _ => self.write(host, s, w),
        };
        let r = match r {
            Ok(false) => return,
            Ok(true) => Ok(()),
            Err(f) => Err(f),
        };
        // The circuit was being replaced when the card failed.
        let lost = r.is_err() && self.phase == Phase::Load;
        self.close(host);
        self.phase = Phase::Idle;
        if lost {
            w.circuit.clear();
            s.name = [0; 8];
            s.loaded(w);
        }
        if let Some(job) = self.job.take() {
            s.done(w, job, r);
        }
    }

    pub fn close(&mut self, host: &Host) {
        if let Some(f) = self.file.take() {
            let _ = host.vfs().close(f);
        }
        self.wait = None;
    }

    fn list(&mut self, host: &Host, s: &mut Studio, samples: bool, index: u32) -> Result<bool, Failure> {
        let vfs = host.vfs();
        let base = self.base.trim_end_matches('/');
        let dir = match samples {
            true => SAMPLES,
            false if base.is_empty() => "/",
            false => base,
        };
        // A few entries per step.
        for i in index..index + 4 {
            let mut out = [0; 80];
            let (is_dir, name) = match vfs.read_dir(dir, i, &mut out) {
                Ok(Some(e)) => e,
                // A missing folder is an empty list.
                Ok(None) | Err(_) => {
                    self.phase = Phase::List { samples: true, index: 0 };
                    return Ok(samples);
                }
            };
            let Some((stem, ext)) = name.rsplit_once('.') else { continue };
            // A left-over replacement stands for a file that is missing.
            let spare = !samples && ext.eq_ignore_ascii_case("LCN");
            if is_dir || !(ext.eq_ignore_ascii_case("LCT") || spare) || stem.is_empty() || stem.len() > 8 {
                continue;
            }
            let mut f = FileEntry { name: [0; 8], place: if samples { Place::Gallery } else { Place::Data } };
            for (d, c) in f.name.iter_mut().zip(stem.bytes()) {
                *d = c.to_ascii_uppercase();
            }
            let n = s.file_count as usize;
            if n < MAX_FILES && !s.files[..n].contains(&f) {
                // Sorted by name within each folder.
                let start = s.files[..n].iter().position(|o| o.place == f.place).unwrap_or(n);
                let at = start + s.files[start..n].iter().take_while(|o| o.name < f.name).count();
                s.files[n] = f;
                s.files[at..=n].rotate_right(1);
                s.file_count += 1;
            }
        }
        self.phase = Phase::List { samples, index: index + 4 };
        Ok(false)
    }

    fn load(&mut self, host: &Host, w: &mut World) -> Result<bool, Failure> {
        let Some(Job::Load(entry)) = self.job else { return Err(Failure::Io) };
        let vfs = host.vfs();
        let file = match self.file {
            Some(f) => f,
            None => {
                let base = if entry.place == Place::Gallery { "/sd/lcircuit/" } else { self.base };
                let path = |ext: &[u8]| Path::of(&[base.as_bytes(), &entry.name, ext]);
                let f = match vfs.open(path(b".LCT").as_str()) {
                    Err(NOT_FOUND) => vfs.open(path(b".LCN").as_str()),
                    r => r,
                };
                let f = f.map_err(failure)?;
                self.file = Some(f);
                f
            }
        };
        for _ in 0..2 {
            let n = vfs.read(file, &mut self.buf).map_err(failure)?;
            let target = if self.phase == Phase::Load { Some(&mut w.circuit) } else { None };
            if n != 0 {
                self.loader.feed(&self.buf[..n], target).map_err(Failure::Format)?;
                continue;
            }
            self.loader.finish(target).map_err(Failure::Format)?;
            self.close(host);
            if self.phase == Phase::Load {
                return Ok(true);
            }
            self.loader = Loader::new();
            self.phase = Phase::Load;
            break;
        }
        Ok(false)
    }

    /// The next piece of the file being written.
    fn produce(&mut self, s: &Studio, w: &World) -> usize {
        // Never 256 bytes: POLL answers a count and "running" (0x100) alike.
        let trim = |n: usize| if n == 256 { 248 } else { n };
        let what = match self.job {
            None => {
                let mut all = [0; SETTINGS];
                encode_settings(&s.settings, &mut all);
                let rest = &all[self.at.min(SETTINGS)..];
                self.buf[..rest.len()].copy_from_slice(rest);
                return rest.len();
            }
            Some(Job::Export { what, .. }) => what,
            _ => return trim(write(&w.circuit, self.seal, self.at, &mut self.buf)),
        };
        let mut out = Window::new(self.at, &mut self.buf);
        match what {
            Export::Netlist => export::netlist(&w.circuit, &w.sim, &mut out),
            Export::Vcd => export::vcd(&w.circuit, &w.analyzer, &mut out),
            Export::Wave => export::wave_csv(&w.circuit, &w.analyzer, &mut out),
            Export::Truth => export::truth_csv(&w.circuit, &w.table, &mut out),
        }
        trim(out.len())
    }

    fn write(&mut self, host: &Host, s: &Studio, w: &World) -> Result<bool, Failure> {
        let vfs = host.vfs();
        let mut out = [0; 8];
        let done = if let Some(ticket) = self.wait {
            match vfs.poll(ticket, &mut out) {
                Ok(None) => return Ok(false),
                Ok(Some(n)) => Ok(n),
                Err(e) => Err(e),
            }
        } else {
            let started = match self.phase {
                Phase::Look => {
                    let there = vfs.stat(self.target.as_str()).is_ok();
                    let replace = !matches!(self.job, Some(Job::Save { replace: false, .. } | Job::Export { replace: false, .. }));
                    let spare = matches!(self.job, None | Some(Job::Save { .. })) && vfs.stat(self.fresh.as_str()).is_ok();
                    if (there || spare) && !replace {
                        return Err(Failure::Exists);
                    }
                    // A lone replacement is the only good copy: name it first.
                    self.phase = if spare && !there { Phase::Recover } else { Phase::Open };
                    return Ok(false);
                }
                Phase::Open => vfs.open_ex(self.fresh.as_str(), wire::OPEN_WRITE | wire::OPEN_CREATE | wire::OPEN_TRUNCATE),
                Phase::Write => {
                    let n = self.produce(s, w);
                    if n == 0 {
                        self.phase = Phase::Sync;
                        return Ok(false);
                    }
                    vfs.write(self.file.ok_or(Failure::Io)?, &self.buf[..n])
                }
                Phase::Sync => vfs.sync(self.file.ok_or(Failure::Io)?),
                Phase::Clear => vfs.remove(self.target.as_str()),
                Phase::Recover | Phase::Rename => vfs.rename(self.fresh.as_str(), self.target.as_str()),
                _ => Err(IO),
            };
            match started {
                Ok(wire::Started::Done(n)) => Ok(n),
                Ok(wire::Started::Pending(t)) => {
                    self.wait = Some(t);
                    return Ok(false);
                }
                Err(e) => Err(e),
            }
        };
        self.wait = None;
        let count = match (done, self.phase) {
            (Err(NOT_FOUND), Phase::Clear) => 0,
            (r, _) => r.map_err(failure)?,
        };
        self.phase = match self.phase {
            Phase::Recover => Phase::Open,
            Phase::Open => {
                self.file = Some(Client::opened(&out).map_err(failure)?);
                Phase::Write
            }
            Phase::Write if count > 0 => {
                self.at += count;
                Phase::Write
            }
            Phase::Sync => {
                let f = self.file.take().ok_or(Failure::Io)?;
                vfs.close(f).map_err(failure)?;
                Phase::Clear
            }
            Phase::Clear => Phase::Rename,
            Phase::Rename => return Ok(true),
            _ => return Err(Failure::Io),
        };
        Ok(false)
    }
}
