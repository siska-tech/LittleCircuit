//! The LCT1 project file. All numbers are little endian.
//!
//! | offset | size | |
//! |---|---|---|
//! | 0 | 4 | `LCT1` |
//! | 4 | 2 | version, 1 |
//! | 6 | 2 | header length, 64 |
//! | 8 | 4 | file length |
//! | 12 | 4 | CRC-32 of everything from offset 16 |
//! | 16 | 2+2+2 | components, wires, ROM words |
//! | 22 | 1+1 | probes, speed |
//! | 24 | 4 | view: sheet, zoom, x, y |
//! | 28 | 2 | length of the notes |
//! | 30 | 2 | 0 |
//! | 32 | 24 | title, UTF-8 |
//! | 56 | 8 | 0 |
//!
//! Then sheet names (16 x 8), components (24 each), wires (5), words (2),
//! probes (3) and notes. A file holds the design only, never a run.
use crate::circuit::{COMPS, Circuit, Comp, NOTES, PROBES, ProbeRef, SHEETS, View, WIRES, WORDS, Wire};
use crate::kind::Kind;

pub const VERSION: u16 = 1;
const HEADER: usize = 64;
const NAME: usize = 8;
const COMP: usize = 24;
const WIRE: usize = 5;
const PROBE: usize = 3;
/// Largest possible file.
pub const MAX: usize = HEADER + SHEETS * NAME + COMPS * COMP + WIRES * WIRE + WORDS * 2 + PROBES * PROBE + NOTES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// Not an LCT1 file.
    Magic,
    /// Written by a newer version.
    Version,
    /// Shorter or longer than it says.
    Length,
    /// The checksum does not match.
    Damaged,
    /// A record this version cannot represent.
    Record,
}

pub fn crc32(mut crc: u32, bytes: &[u8]) -> u32 {
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = crc >> 1 ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    crc
}

/// Collects a window of a longer output: a generator writes everything, and
/// `out` keeps the bytes from `skip` on. Lets files larger than memory be
/// written in chunks by running the generator once per chunk.
pub struct Window<'a> {
    skip: usize,
    out: &'a mut [u8],
    /// Bytes generated so far, kept or not.
    pub total: usize,
}

impl<'a> Window<'a> {
    pub fn new(skip: usize, out: &'a mut [u8]) -> Self {
        Self { skip, out, total: 0 }
    }
    pub fn bytes(&mut self, b: &[u8]) {
        let at = self.total;
        self.total += b.len();
        let end = self.skip + self.out.len();
        if self.total <= self.skip || at >= end {
            return;
        }
        let from = self.skip.saturating_sub(at);
        let to = b.len().min(end - at);
        self.out[at + from - self.skip..at + to - self.skip].copy_from_slice(&b[from..to]);
    }
    /// The window is full: the generator may stop early.
    pub fn done(&self) -> bool {
        self.total >= self.skip + self.out.len() && !self.out.is_empty()
    }
    /// Bytes placed in the window.
    pub fn len(&self) -> usize {
        self.total.saturating_sub(self.skip).min(self.out.len())
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl core::fmt::Write for Window<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        self.bytes(s.as_bytes());
        Ok(())
    }
}

fn comp_record(k: &Comp) -> [u8; COMP] {
    let mut r = [0; COMP];
    r[..8].copy_from_slice(&[k.kind as u8, k.orient, k.x, k.y, k.sheet, k.w, k.n, k.flags]);
    r[8..10].copy_from_slice(&k.delay.to_le_bytes());
    r[10..14].copy_from_slice(&k.data.to_le_bytes());
    r[14..22].copy_from_slice(&k.label);
    r
}

fn parse_comp(r: &[u8]) -> Option<Comp> {
    let mut k = Comp {
        kind: Kind::from_u8(r[0])?,
        orient: r[1],
        x: r[2],
        y: r[3],
        sheet: r[4],
        w: r[5],
        n: r[6],
        flags: r[7],
        delay: u16::from_le_bytes([r[8], r[9]]),
        data: u32::from_le_bytes([r[10], r[11], r[12], r[13]]),
        label: [0; 8],
    };
    k.label.copy_from_slice(&r[14..22]);
    // Whatever `sanitize` would change was never written by this program.
    (!k.sanitize() && (k.sheet as usize) < SHEETS && r[22] == 0 && r[23] == 0).then_some(k)
}

/// The parts of a file in order: everything except length and checksum.
fn body(c: &Circuit, out: &mut Window) {
    let words = c.used().map(|(_, k)| c.rom_range(k).end).max().unwrap_or(0);
    let probes = c.probes.iter().filter(|p| probed(c, p).is_some());
    let notes = NOTES - c.notes.iter().rev().take_while(|&&b| b == 0).count();
    let mut h = [0u8; HEADER - 16];
    h[0..2].copy_from_slice(&(c.used().count() as u16).to_le_bytes());
    h[2..4].copy_from_slice(&(c.wires.iter().filter(|w| w.used()).count() as u16).to_le_bytes());
    h[4..6].copy_from_slice(&(words as u16).to_le_bytes());
    h[6] = probes.clone().count() as u8;
    h[7] = c.speed;
    h[8..12].copy_from_slice(&[c.view.sheet, c.view.zoom, c.view.x, c.view.y]);
    h[12..14].copy_from_slice(&(notes as u16).to_le_bytes());
    h[16..40].copy_from_slice(&c.title);
    out.bytes(&h);
    c.sheet_names.iter().for_each(|n| out.bytes(n));
    c.used().for_each(|(_, k)| out.bytes(&comp_record(k)));
    c.wires.iter().filter(|w| w.used()).for_each(|w| out.bytes(&[w.sheet, w.x0, w.y0, w.x1, w.y1]));
    c.words[..words].iter().for_each(|w| out.bytes(&w.to_le_bytes()));
    for p in probes {
        // Slots are renumbered: empty ones are not written.
        let index = c.used().position(|(i, _)| i + 1 == p.comp as usize).unwrap_or(0) as u16;
        let [a, b] = index.to_le_bytes();
        out.bytes(&[a, b, p.pin]);
    }
    out.bytes(&c.notes[..notes]);
}

/// The component of a probe that is on and still exists.
pub fn probed<'a>(c: &'a Circuit, p: &ProbeRef) -> Option<&'a Comp> {
    let k = c.comps.get((p.comp as usize).checked_sub(1)?)?;
    (k.is_some() && (p.pin as usize) < c.pin_count(k)).then_some(k)
}

/// File length and checksum of a circuit; pass them to [`write`].
pub fn seal(c: &Circuit) -> (usize, u32) {
    let mut crc = !0;
    let mut at = 0;
    loop {
        let mut chunk = [0; 256];
        let mut w = Window::new(at, &mut chunk);
        body(c, &mut w);
        let n = w.len();
        crc = crc32(crc, &chunk[..n]);
        at += n;
        if n < chunk.len() {
            return (at + 16, !crc);
        }
    }
}

/// Write the file's bytes from `skip` on; returns how many were placed.
pub fn write(c: &Circuit, (len, crc): (usize, u32), skip: usize, out: &mut [u8]) -> usize {
    let mut w = Window::new(skip, out);
    w.bytes(b"LCT1");
    w.bytes(&VERSION.to_le_bytes());
    w.bytes(&(HEADER as u16).to_le_bytes());
    w.bytes(&(len as u32).to_le_bytes());
    w.bytes(&crc.to_le_bytes());
    body(c, &mut w);
    w.len()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Header,
    Names,
    Comps,
    Wires,
    Words,
    Probes,
    Notes,
    End,
}

/// Reads a file in chunks of any size. Run it twice: first without a circuit
/// to verify every byte, then with one to load. So a damaged file never
/// replaces the circuit being edited.
pub struct Loader {
    section: Section,
    /// Records of the section still to come.
    left: usize,
    index: usize,
    counts: [usize; 5],
    buf: [u8; HEADER],
    have: usize,
    len: usize,
    seen: usize,
    crc: u32,
    expect: u32,
    /// Pins cannot be checked in the first pass, only component numbers.
    rom_end: usize,
}

impl Loader {
    pub const fn new() -> Self {
        Self {
            section: Section::Header,
            left: 1,
            index: 0,
            counts: [0; 5],
            buf: [0; HEADER],
            have: 0,
            len: 0,
            seen: 0,
            crc: !0,
            expect: 0,
            rom_end: 0,
        }
    }

    fn size(&self) -> usize {
        match self.section {
            Section::Header => HEADER,
            Section::Names => NAME,
            Section::Comps => COMP,
            Section::Wires => WIRE,
            Section::Words => 2,
            Section::Probes => PROBE,
            Section::Notes | Section::End => 1,
        }
    }

    pub fn feed(&mut self, mut bytes: &[u8], mut c: Option<&mut Circuit>) -> Result<(), LoadError> {
        while !bytes.is_empty() {
            if self.section == Section::End {
                return Err(LoadError::Length);
            }
            let size = self.size();
            let n = bytes.len().min(size - self.have);
            self.buf[self.have..self.have + n].copy_from_slice(&bytes[..n]);
            self.have += n;
            bytes = &bytes[n..];
            if self.have < size {
                break;
            }
            self.have = 0;
            self.seen += size;
            let start = if self.section == Section::Header { 16 } else { 0 };
            self.crc = crc32(self.crc, &self.buf[start..size]);
            self.record(c.as_deref_mut())?;
            self.index += 1;
            self.left -= 1;
            while self.left == 0 && self.section != Section::End {
                self.index = 0;
                (self.section, self.left) = match self.section {
                    Section::Header => (Section::Names, SHEETS),
                    Section::Names => (Section::Comps, self.counts[0]),
                    Section::Comps => (Section::Wires, self.counts[1]),
                    Section::Wires => (Section::Words, self.counts[2]),
                    Section::Words => (Section::Probes, self.counts[3]),
                    Section::Probes => (Section::Notes, self.counts[4]),
                    Section::Notes | Section::End => (Section::End, 0),
                };
            }
        }
        Ok(())
    }

    fn record(&mut self, c: Option<&mut Circuit>) -> Result<(), LoadError> {
        let b = &self.buf;
        let i = self.index;
        let half = |at: usize| u16::from_le_bytes([b[at], b[at + 1]]);
        match self.section {
            Section::Header => {
                if &b[..4] != b"LCT1" {
                    return Err(LoadError::Magic);
                }
                if half(4) != VERSION {
                    return Err(LoadError::Version);
                }
                self.len = u32::from_le_bytes([b[8], b[9], b[10], b[11]]) as usize;
                self.expect = u32::from_le_bytes([b[12], b[13], b[14], b[15]]);
                self.counts = [half(16) as usize, half(18) as usize, half(20) as usize, b[22] as usize, half(28) as usize];
                let limits = [COMPS, WIRES, WORDS, PROBES, NOTES];
                let sizes = [COMP, WIRE, 2, PROBE, 1];
                let sum: usize = self.counts.iter().zip(sizes).map(|(n, s)| n * s).sum();
                if half(6) as usize != HEADER || self.counts.iter().zip(limits).any(|(n, max)| *n > max) {
                    return Err(LoadError::Record);
                }
                if self.len != HEADER + SHEETS * NAME + sum {
                    return Err(LoadError::Length);
                }
                if let Some(c) = c {
                    c.clear();
                    c.speed = b[23];
                    c.view = View { sheet: b[24] % SHEETS as u8, zoom: b[25], x: b[26], y: b[27] };
                    c.title.copy_from_slice(&b[32..56]);
                }
            }
            Section::Names => {
                if let Some(c) = c {
                    c.sheet_names[i].copy_from_slice(&b[..NAME]);
                }
            }
            Section::Comps => {
                let k = parse_comp(&b[..COMP]).ok_or(LoadError::Record)?;
                if k.kind == Kind::Rom {
                    let end = (k.data as usize).checked_add(1 << k.n).filter(|&e| e <= self.counts[2]);
                    self.rom_end = self.rom_end.max(end.ok_or(LoadError::Record)?);
                }
                if let Some(c) = c {
                    c.comps[i] = k;
                }
            }
            Section::Wires => {
                let w = Wire { sheet: b[0], x0: b[1], y0: b[2], x1: b[3], y1: b[4] };
                let straight = (w.x0 == w.x1 && w.y0 < w.y1) || (w.y0 == w.y1 && w.x0 < w.x1);
                if !straight || w.sheet as usize >= SHEETS {
                    return Err(LoadError::Record);
                }
                if let Some(c) = c {
                    c.wires[i] = w;
                }
            }
            Section::Words => {
                if let Some(c) = c {
                    c.words[i] = half(0);
                }
            }
            Section::Probes => {
                let comp = half(0);
                if comp as usize >= self.counts[0] {
                    return Err(LoadError::Record);
                }
                if let Some(c) = c {
                    c.probes[i] = ProbeRef { comp: comp + 1, pin: b[2] };
                }
            }
            Section::Notes => {
                if let Some(c) = c {
                    c.notes[i] = b[0];
                }
            }
            Section::End => {}
        }
        Ok(())
    }

    /// Call after the last chunk.
    pub fn finish(&self, c: Option<&mut Circuit>) -> Result<(), LoadError> {
        if self.section == Section::Header {
            return Err(if self.have >= 4 && &self.buf[..4] == b"LCT1" { LoadError::Length } else { LoadError::Magic });
        }
        if self.section != Section::End || self.seen != self.len {
            return Err(LoadError::Length);
        }
        if !self.crc != self.expect {
            return Err(LoadError::Damaged);
        }
        if let Some(c) = c {
            c.refresh_ports();
        }
        Ok(())
    }
}

impl Default for Loader {
    fn default() -> Self {
        Self::new()
    }
}

/// Verify and load a whole file in memory. `c` changes only on success.
pub fn load(bytes: &[u8], c: &mut Circuit) -> Result<(), LoadError> {
    let mut check = Loader::new();
    check.feed(bytes, None)?;
    check.finish(None)?;
    let mut l = Loader::new();
    l.feed(bytes, Some(c))?;
    l.finish(Some(c))
}
