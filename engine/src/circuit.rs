//! The design: components and wires in fixed slots. Nothing here changes
//! while a simulation runs.
use crate::kind::{Kind, Pin, Tie};
use crate::logic::mask;

pub const COMPS: usize = 256;
pub const WIRES: usize = 1024;
/// ROM contents, shared by all ROM components.
pub const WORDS: usize = 1024;
/// Sheet 0 is the main circuit; the others are subcircuits.
pub const SHEETS: usize = 16;
/// Ports of one subcircuit, inputs and outputs together.
pub const PORTS: usize = 24;
pub const NOTES: usize = 768;
pub const PROBES: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Comp {
    pub kind: Kind,
    /// Bits 0-1: quarter turns clockwise. Bit 2: mirrored left-right first.
    pub orient: u8,
    /// Top-left cell of the placed body.
    pub x: u8,
    pub y: u8,
    pub sheet: u8,
    /// Data width in bits: 1, 4, 8 or 16.
    pub w: u8,
    /// Gate inputs, select or address bits, split groups, or the sheet of a Sub.
    pub n: u8,
    pub flags: u8,
    /// Propagation delay in ns of virtual time.
    pub delay: u16,
    /// Const/Switch value, Clock half period in ns, ROM base in `words`.
    pub data: u32,
    pub label: [u8; 8],
}

impl Comp {
    pub const EMPTY: Self =
        Self { kind: Kind::None, orient: 0, x: 0, y: 0, sheet: 0, w: 0, n: 0, flags: 0, delay: 0, data: 0, label: [0; 8] };
    pub fn is_some(&self) -> bool {
        self.kind != Kind::None
    }
    pub fn label(&self) -> &str {
        text(&self.label)
    }
    pub fn set_label(&mut self, s: &str) {
        self.label = [0; 8];
        for (d, b) in self.label.iter_mut().zip(s.bytes()) {
            *d = b;
        }
    }
    /// Body cell -> offset from the placed top-left, for a body `(w, h)`.
    fn turn(&self, (w, h): (i8, i8), x: i8, y: i8) -> (i8, i8) {
        let x = if self.orient & 4 != 0 { w - x } else { x };
        match self.orient & 3 {
            0 => (x, y),
            1 => (h - y, x),
            2 => (w - x, h - y),
            _ => (y, w - x),
        }
    }
}

/// Text up to the first NUL.
pub fn text(b: &[u8]) -> &str {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    core::str::from_utf8(&b[..n]).unwrap_or("")
}

/// A horizontal or vertical segment, `x0 <= x1` and `y0 <= y1`. A zero-length
/// wire marks an empty slot (see `used`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wire {
    pub sheet: u8,
    pub x0: u8,
    pub y0: u8,
    pub x1: u8,
    pub y1: u8,
}

pub type Point = (u8, u8);

impl Wire {
    pub const EMPTY: Self = Self { sheet: 0, x0: 0, y0: 0, x1: 0, y1: 0 };
    /// None unless the points differ and share a row or column.
    pub fn new(sheet: u8, a: Point, b: Point) -> Option<Self> {
        if a == b || (a.0 != b.0 && a.1 != b.1) {
            return None;
        }
        Some(Self { sheet, x0: a.0.min(b.0), y0: a.1.min(b.1), x1: a.0.max(b.0), y1: a.1.max(b.1) })
    }
    pub fn used(&self) -> bool {
        self.x0 != self.x1 || self.y0 != self.y1
    }
    pub fn horizontal(&self) -> bool {
        self.y0 == self.y1
    }
    pub fn covers(&self, (x, y): Point) -> bool {
        self.used() && (self.x0..=self.x1).contains(&x) && (self.y0..=self.y1).contains(&y)
    }
    pub fn ends(&self) -> [Point; 2] {
        [(self.x0, self.y0), (self.x1, self.y1)]
    }
    pub fn ends_at(&self, p: Point) -> bool {
        self.used() && self.ends().contains(&p)
    }
}

/// A logic analyzer channel: one pin of a component of the main sheet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProbeRef {
    /// Component slot + 1; 0 = channel off.
    pub comp: u16,
    pub pin: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub sheet: u8,
    /// Zoom step (index into the studio's cell sizes).
    pub zoom: u8,
    pub x: u8,
    pub y: u8,
}

/// Ports of a sheet in pin order; derived from the components.
#[derive(Clone, Copy)]
struct Ports {
    comp: [u8; PORTS],
    inputs: u8,
    total: u8,
}

pub struct Circuit {
    pub comps: [Comp; COMPS],
    pub wires: [Wire; WIRES],
    pub words: [u16; WORDS],
    pub sheet_names: [[u8; 8]; SHEETS],
    pub title: [u8; 24],
    /// UTF-8 description: English, Japanese and Vietnamese, NUL-separated.
    pub notes: [u8; NOTES],
    pub probes: [ProbeRef; PROBES],
    pub view: View,
    /// Index of the simulation speed.
    pub speed: u8,
    ports: [Ports; SHEETS],
}

impl Circuit {
    pub const fn new() -> Self {
        Self {
            comps: [Comp::EMPTY; COMPS],
            wires: [Wire::EMPTY; WIRES],
            words: [0; WORDS],
            sheet_names: [[0; 8]; SHEETS],
            title: [0; 24],
            notes: [0; NOTES],
            probes: [ProbeRef { comp: 0, pin: 0 }; PROBES],
            view: View { sheet: 0, zoom: 0, x: 0, y: 0 },
            speed: 0,
            ports: [Ports { comp: [0; PORTS], inputs: 0, total: 0 }; SHEETS],
        }
    }

    /// In place: the value is too large for the device's stack.
    pub fn clear(&mut self) {
        self.comps.fill(Comp::EMPTY);
        self.wires.fill(Wire::EMPTY);
        self.words.fill(0);
        self.sheet_names.fill([0; 8]);
        self.title.fill(0);
        self.notes.fill(0);
        self.probes.fill(ProbeRef::default());
        self.view = View::default();
        self.speed = 0;
        self.refresh_ports();
    }

    pub fn used(&self) -> impl Iterator<Item = (usize, &Comp)> + Clone {
        self.comps.iter().enumerate().filter(|(_, c)| c.is_some())
    }
    pub fn on_sheet(&self, sheet: u8) -> impl Iterator<Item = (usize, &Comp)> + Clone {
        self.used().filter(move |(_, c)| c.sheet == sheet)
    }
    pub fn wires_on(&self, sheet: u8) -> impl Iterator<Item = (usize, &Wire)> + Clone {
        self.wires.iter().enumerate().filter(move |(_, w)| w.sheet == sheet && w.used())
    }

    /// Recompute the port lists. Call after ports were added, moved or removed.
    pub fn refresh_ports(&mut self) {
        for (sheet, ports) in self.ports.iter_mut().enumerate() {
            let mut p = Ports { comp: [0; PORTS], inputs: 0, total: 0 };
            for kind in [Kind::InPort, Kind::OutPort] {
                let start = p.total as usize;
                for (i, c) in self.comps.iter().enumerate() {
                    if c.kind != kind || c.sheet as usize != sheet || p.total as usize == PORTS {
                        continue;
                    }
                    // Insertion sort by (y, x): top to bottom on the symbol.
                    let mut at = p.total as usize;
                    while at > start {
                        let q = &self.comps[p.comp[at - 1] as usize];
                        if (q.y, q.x) <= (c.y, c.x) {
                            break;
                        }
                        p.comp[at] = p.comp[at - 1];
                        at -= 1;
                    }
                    p.comp[at] = i as u8;
                    p.total += 1;
                }
                if kind == Kind::InPort {
                    p.inputs = p.total;
                }
            }
            *ports = p;
        }
    }

    /// Port components of `sheet` in pin order (inputs, then outputs).
    pub fn ports(&self, sheet: u8) -> &[u8] {
        let p = &self.ports[sheet as usize % SHEETS];
        &p.comp[..p.total as usize]
    }

    pub fn pin_count(&self, c: &Comp) -> usize {
        if c.kind == Kind::Sub { self.ports(c.n).len() } else { c.fixed_pin_count() }
    }

    pub fn outputs(&self, c: &Comp) -> usize {
        if c.kind == Kind::Sub {
            let p = &self.ports[c.n as usize % SHEETS];
            (p.total - p.inputs) as usize
        } else {
            c.fixed_outputs()
        }
    }

    pub fn pin(&self, c: &Comp, i: usize) -> Pin {
        if c.kind != Kind::Sub {
            return c.fixed_pin(i);
        }
        let p = &self.ports[c.n as usize % SHEETS];
        let inner = &self.comps[p.comp[i.min(PORTS - 1)] as usize];
        let out = i >= p.inputs as usize;
        let row = if out { i - p.inputs as usize } else { i };
        Pin { x: if out { 6 } else { 0 }, y: 1 + row as i8, out, width: inner.w, tie: Tie::None, name: "" }
    }

    /// Name of a pin on the symbol (port labels for subcircuits).
    pub fn pin_name(&self, c: &Comp, i: usize) -> &str {
        if c.kind == Kind::Sub {
            self.ports(c.n).get(i).map_or("", |&k| self.comps[k as usize].label())
        } else {
            c.fixed_pin(i).name
        }
    }

    /// Body size in cells before rotation.
    pub fn body(&self, c: &Comp) -> (i8, i8) {
        if c.kind == Kind::Sub {
            let p = &self.ports[c.n as usize % SHEETS];
            (6, (p.inputs.max(p.total - p.inputs) as i8 + 1).max(2))
        } else {
            c.fixed_size()
        }
    }

    /// Placed size in cells.
    pub fn size(&self, c: &Comp) -> (u8, u8) {
        let (w, h) = self.body(c);
        if c.orient & 1 != 0 { (h as u8, w as u8) } else { (w as u8, h as u8) }
    }

    /// Sheet cell of pin `i` (saturating at the sheet edge).
    pub fn pin_at(&self, c: &Comp, i: usize) -> Point {
        let p = self.pin(c, i);
        let (dx, dy) = c.turn(self.body(c), p.x, p.y);
        (c.x.saturating_add_signed(dx), c.y.saturating_add_signed(dy))
    }

    /// Does the body stay on the 256 x 256 sheet?
    pub fn fits(&self, c: &Comp) -> bool {
        let (w, h) = self.size(c);
        c.x as u16 + (w as u16) < 256 && c.y as u16 + (h as u16) < 256
    }

    /// The smallest component whose body covers a cell.
    pub fn comp_at(&self, sheet: u8, (x, y): Point) -> Option<usize> {
        self.on_sheet(sheet)
            .filter_map(|(i, c)| {
                let (w, h) = self.size(c);
                (x >= c.x && x - c.x <= w && y >= c.y && y - c.y <= h).then_some((i, w as u16 * h as u16))
            })
            .min_by_key(|&(_, area)| area)
            .map(|(i, _)| i)
    }
    /// The component and pin exactly at a cell.
    pub fn pin_under(&self, sheet: u8, at: Point) -> Option<(usize, usize)> {
        self.on_sheet(sheet).find_map(|(i, c)| (0..self.pin_count(c)).find(|&p| self.pin_at(c, p) == at).map(|p| (i, p)))
    }
    pub fn wire_at(&self, sheet: u8, at: Point) -> Option<usize> {
        self.wires_on(sheet).find(|(_, w)| w.covers(at)).map(|(i, _)| i)
    }

    /// Words a ROM uses; empty for other kinds.
    pub fn rom_range(&self, c: &Comp) -> core::ops::Range<usize> {
        if c.kind != Kind::Rom {
            return 0..0;
        }
        let base = (c.data as usize).min(WORDS);
        base..(base + (1 << c.n.min(8))).min(WORDS)
    }

    /// First free run of `len` ROM words, ignoring the component `skip`.
    pub fn find_words(&self, len: usize, skip: usize) -> Option<usize> {
        let mut at = 0;
        'next: while at + len <= WORDS {
            for (i, c) in self.used() {
                let r = self.rom_range(c);
                if i != skip && r.start < at + len && at < r.end {
                    at = r.end;
                    continue 'next;
                }
            }
            return Some(at);
        }
        None
    }

    pub fn rom_word(&self, c: &Comp, i: usize) -> u16 {
        self.rom_range(c).nth(i).map_or(0, |k| self.words[k] & mask(c.w))
    }

    /// The bounding box `(x0, y0, x1, y1)` of a sheet, if it holds anything.
    pub fn bounds(&self, sheet: u8) -> Option<(u8, u8, u8, u8)> {
        let comps = self.on_sheet(sheet).map(|(_, c)| {
            let (w, h) = self.size(c);
            (c.x, c.y, c.x.saturating_add(w), c.y.saturating_add(h))
        });
        let wires = self.wires_on(sheet).map(|(_, w)| (w.x0, w.y0, w.x1, w.y1));
        comps.chain(wires).reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
    }

    /// The description in language `lang`, falling back to English.
    pub fn note(&self, lang: usize) -> &str {
        let mut parts = self.notes.split(|&b| b == 0);
        let first = parts.next().unwrap_or(&[]);
        let pick = if lang == 0 { first } else { parts.nth(lang - 1).filter(|p| !p.is_empty()).unwrap_or(first) };
        core::str::from_utf8(pick).unwrap_or("")
    }
}

impl Default for Circuit {
    fn default() -> Self {
        Self::new()
    }
}
