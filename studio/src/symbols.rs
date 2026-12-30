//! Schematic symbols and wires. Shapes are given in eighths of a cell in the
//! unrotated body, so they scale with the zoom and turn with the component.
use crate::draw::{Buf, Gfx, SMALL_W};
use littlecircuit_engine::circuit::Circuit;
use littlecircuit_engine::export::Hex;
use littlecircuit_engine::kind::{ALT, FALLING};
use littlecircuit_engine::sim::{CONFLICT, UNSTABLE};
use littlecircuit_engine::{Bits, Comp, Kind, Sim, Wire};

/// How a value is shown. Every state differs in shape as well as colour.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Nothing to show: no simulation of this sheet.
    Dead,
    Low,
    High,
    Unknown,
    Float,
    /// More than one bit, all known.
    Bus,
    BusUnknown,
    Conflict,
}

pub fn level(sim: &Sim, net: u16) -> Level {
    let n = net as usize;
    let (w, v) = (sim.net_width[n], sim.value(net));
    if sim.net_flags[n] & CONFLICT != 0 {
        return Level::Conflict;
    }
    if w > 1 {
        return match () {
            _ if v.is_known(w) => Level::Bus,
            _ if (0..w).all(|i| v.lane(i).char() == b'Z') => Level::Float,
            _ => Level::BusUnknown,
        };
    }
    match v.char() {
        b'0' => Level::Low,
        b'1' => Level::High,
        b'X' => Level::Unknown,
        _ => Level::Float,
    }
}

pub fn color(g: &Gfx, l: Level) -> u16 {
    let t = g.theme;
    match l {
        Level::Dead => t.dim,
        Level::Low => t.low,
        Level::High => t.high,
        Level::Unknown | Level::BusUnknown => t.unknown,
        Level::Float => t.float,
        Level::Bus => t.bus,
        Level::Conflict => t.alarm,
    }
}

/// Where the sheet is on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Port {
    /// Cell at the top-left corner, and pixels per cell.
    pub x: i32,
    pub y: i32,
    pub c: i32,
    /// Screen row of the canvas.
    pub top: i32,
}
impl Port {
    pub fn px(&self, x: i32) -> i32 {
        (x - self.x) * self.c + self.c / 2
    }
    pub fn py(&self, y: i32) -> i32 {
        (y - self.y) * self.c + self.c / 2 + self.top
    }
}

/// A wire. HIGH is thick, LOW thin, X dashed, Z dotted, a bus double, a
/// conflict thick and dashed.
pub fn wire(g: &mut Gfx, p: Port, w: &Wire, l: Level) {
    let (x0, y0, x1, y1) = (p.px(w.x0 as i32), p.py(w.y0 as i32), p.px(w.x1 as i32), p.py(w.y1 as i32));
    if !g.visible(x0 - 1, y0 - 1, x1 - x0 + 4, y1 - y0 + 4) {
        return;
    }
    let c = color(g, l);
    let across = y0 == y1;
    let length = (x1 - x0) + (y1 - y0) + 1;
    let mut run = |at: i32, n: i32, side: i32, thick: i32| {
        if across { g.fill(x0 + at, y0 + side, n, thick, c) } else { g.fill(x0 + side, y0 + at, thick, n, c) }
    };
    match l {
        Level::Dead | Level::Low => run(0, length, 0, 1),
        Level::High => run(0, length + 1, 0, 2),
        Level::Bus => {
            run(0, length, -1, 1);
            run(0, length, 1, 1);
        }
        _ => {
            let (on, step, thick) = match l {
                Level::Float => (1, 3, 1),
                Level::Unknown => (4, 6, 1),
                Level::BusUnknown => (4, 6, 2),
                _ => (3, 5, 3),
            };
            // Fixed to the sheet, so the pattern stands still while panning.
            let mut at = 0;
            while at < length {
                run(at, on.min(length - at), 0, thick);
                at += step;
            }
        }
    }
}

struct Pen<'a, 'p, 'b, 'f> {
    g: &'a mut Gfx<'p, 'b, 'f>,
    x0: i32,
    y0: i32,
    c: i32,
    w: i32,
    h: i32,
    orient: u8,
    color: u16,
}

impl Pen<'_, '_, '_, '_> {
    /// Screen position of a point in eighths of a cell.
    fn at(&self, x: i32, y: i32) -> (i32, i32) {
        let x = if self.orient & 4 != 0 { self.w - x } else { x };
        let (x, y) = match self.orient & 3 {
            0 => (x, y),
            1 => (self.h - y, x),
            2 => (self.w - x, self.h - y),
            _ => (y, self.w - x),
        };
        (self.x0 + (x * self.c).div_euclid(8), self.y0 + (y * self.c).div_euclid(8))
    }
    fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        let ((ax, ay), (bx, by)) = (self.at(x0, y0), self.at(x1, y1));
        self.g.line(ax, ay, bx, by, self.color);
    }
    fn path(&mut self, points: &[(i32, i32)]) {
        for p in points.windows(2) {
            self.line(p[0].0, p[0].1, p[1].0, p[1].1);
        }
    }
    fn frame(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        self.path(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)]);
    }
    fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: u16) {
        let ((ax, ay), (bx, by)) = (self.at(x0, y0), self.at(x1, y1));
        self.g.fill(ax.min(bx) + 1, ay.min(by) + 1, (ax - bx).abs() - 1, (ay - by).abs() - 1, c);
    }
    fn disc(&mut self, x: i32, y: i32, r: i32, fill: bool, c: u16) {
        let (px, py) = self.at(x, y);
        self.g.disc(px, py, (r * self.c / 8).max(1), fill, c);
    }
    fn text(&mut self, x: i32, y: i32, s: &str, c: u16) {
        // Longer text would hide the drawing at the smallest scales.
        if self.c < 6 && s.len() > 1 {
            return;
        }
        let (px, py) = self.at(x, y);
        self.g.small_centered(px, py, s, c);
    }
}

const SEGMENTS: [u8; 16] = [0x3f, 0x06, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 0x07, 0x7f, 0x6f, 0x77, 0x7c, 0x39, 0x5e, 0x79, 0x71];

/// Seven segments (bit 0 = a) in a screen box; `unknown` ones are hatched.
fn segments(g: &mut Gfx, (x, y, w, h): (i32, i32, i32, i32), lit: u8, unknown: u8) {
    let t = (w / 6).max(1);
    let mid = y + (h - t) / 2;
    let half = (h - t) / 2;
    let list = [
        (x + t, y, w - 2 * t, t),
        (x + w - t, y + t, t, half - t),
        (x + w - t, mid + t, t, half - t),
        (x + t, y + h - t, w - 2 * t, t),
        (x, mid + t, t, half - t),
        (x, y + t, t, half - t),
        (x + t, mid, w - 2 * t, t),
    ];
    let (on, off, odd) = (g.theme.alarm, g.theme.grid, g.theme.unknown);
    for (i, (x, y, w, h)) in list.into_iter().enumerate() {
        if lit >> i & 1 != 0 {
            g.fill(x, y, w, h, on);
        } else if unknown >> i & 1 != 0 {
            let mut k = 0;
            while k < w.max(h) {
                if w > h { g.fill(x + k, y, 1, h, odd) } else { g.fill(x, y + k, w, 1, odd) }
                k += 2;
            }
        } else {
            g.fill(x, y, w, h, off);
        }
    }
}

/// What the symbol shows of the running simulation.
pub struct Live<'a> {
    pub sim: &'a Sim,
    pub instance: usize,
    pub slot: usize,
}

impl Live<'_> {
    fn pin(&self, pin: usize) -> Option<Bits> {
        self.sim.pin_net(self.instance, self.slot, pin).map(|n| self.sim.value(n))
    }
    fn part(&self) -> Option<&littlecircuit_engine::sim::Part> {
        self.sim.part_of(self.instance, self.slot).map(|p| &self.sim.parts[p])
    }
}

/// Draw a component at its cell. `live` is None for ghosts and for sheets
/// that are not being simulated.
pub fn component(g: &mut Gfx, p: Port, c: &Circuit, k: &Comp, live: Option<Live>, line: u16) {
    let (cw, ch) = c.size(k);
    let (x0, y0) = (p.px(k.x as i32), p.py(k.y as i32));
    let s = p.c;
    // Labels hang over the body by up to a cell and a half.
    if !g.visible(x0 - s - 10, y0 - s - 10, cw as i32 * s + 2 * s + 60, ch as i32 * s + 2 * s + 20) {
        return;
    }
    let (bw, bh) = c.body(k);
    let (w, h) = (bw as i32 * 8, bh as i32 * 8);
    let t = g.theme;
    let mut pen = Pen { g, x0, y0, c: s, w, h, orient: k.orient, color: line };
    let live = live.filter(|l| l.sim.ready);
    let value = |pin: usize| live.as_ref().and_then(|l| l.pin(pin));
    let wide = k.w > 1;
    let mid = h / 2;
    // Stubs from the pins to the body.
    let pins = c.pin_count(k);
    let mut boxed = false;
    for i in 0..pins {
        let q = c.pin(k, i);
        let (x, y) = (q.x as i32 * 8, q.y as i32 * 8);
        let inner = match k.kind {
            Kind::Splitter | Kind::Joiner => 4,
            _ => 8,
        };
        let (ex, ey) = match (x, y) {
            (0, _) => (inner, y),
            _ if x == w => (w - inner, y),
            (_, 0) => (x, 8),
            _ => (x, h - 4),
        };
        pen.line(x, y, ex, ey);
    }
    match k.kind {
        Kind::And | Kind::Nand | Kind::Or | Kind::Nor | Kind::Xor | Kind::Xnor => {
            let (top, bottom) = (-4, h + 4);
            let (cy, ry) = ((top + bottom) / 2, (bottom - top) / 2);
            let inverted = matches!(k.kind, Kind::Nand | Kind::Nor | Kind::Xnor);
            // The output pin of an even gate sits half a cell off centre.
            let out = c.pin(k, pins - 1).y as i32 * 8;
            if matches!(k.kind, Kind::And | Kind::Nand) {
                let arc = [(14, 100), (19, 92), (22, 71), (24, 38), (25, 0)];
                pen.path(&[(14, top), (8, top), (8, bottom), (14, bottom)]);
                for a in arc.windows(2) {
                    for sign in [-1, 1] {
                        pen.line(a[0].0, cy + sign * a[0].1 * ry / 100, a[1].0, cy + sign * a[1].1 * ry / 100);
                    }
                }
            } else {
                let arc = [(6, 100), (13, 96), (18, 70), (22, 36), (25, 0)];
                for a in arc.windows(2) {
                    for sign in [-1, 1] {
                        pen.line(a[0].0, cy + sign * a[0].1 * ry / 100, a[1].0, cy + sign * a[1].1 * ry / 100);
                    }
                }
                let back = [(6, 100), (9, 50), (10, 0)];
                let offsets: &[i32] = if matches!(k.kind, Kind::Xor | Kind::Xnor) { &[0, -4] } else { &[0] };
                for &o in offsets {
                    for a in back.windows(2) {
                        for sign in [-1, 1] {
                            pen.line(a[0].0 + o, cy + sign * a[0].1 * ry / 100, a[1].0 + o, cy + sign * a[1].1 * ry / 100);
                        }
                    }
                }
            }
            if inverted {
                pen.disc(27, out, 2, true, t.back);
                pen.disc(27, out, 2, false, line);
            }
        }
        Kind::Not | Kind::Buffer | Kind::Tri => {
            pen.path(&[(8, 0), (8, 16), (24, 8), (8, 0)]);
            if k.kind == Kind::Not {
                pen.disc(26, 8, 2, true, t.back);
                pen.disc(26, 8, 2, false, line);
            }
        }
        Kind::Led => {
            match value(0).map(|v| v.char()) {
                Some(b'1') => pen.disc(9, 8, 7, true, t.high),
                Some(b'X') => pen.text(9, 8, "X", t.unknown),
                Some(b'Z') => pen.text(9, 8, "Z", t.float),
                _ => {}
            }
            pen.disc(9, 8, 7, false, line);
        }
        Kind::Switch | Kind::Button => {
            let v = live.as_ref().and_then(|l| l.part()).map_or(k.data, |p| p.data) as u16;
            pen.frame(-4, 0, 12, 16);
            if !wide {
                if v & 1 != 0 {
                    pen.fill(-4, 0, 12, 16, t.high);
                }
                let ink = if v & 1 != 0 { t.back } else { line };
                if k.kind == Kind::Button {
                    pen.disc(4, 8, 5, false, ink);
                } else {
                    pen.text(4, 8, if v & 1 != 0 { "1" } else { "0" }, ink);
                }
            } else {
                pen.text(4, 8, Buf::<8>::of(format_args!("{}", Hex(Bits::known(v), k.w))).as_str(), t.bus);
            }
        }
        Kind::Const => {
            let b = Buf::<8>::of(format_args!("{}", Hex(Bits::known(k.data as u16), k.w)));
            pen.text(4, 8, b.as_str(), if wide { t.bus } else { line });
            pen.line(-4, 15, 12, 15);
        }
        Kind::Clock => {
            pen.frame(-4, 0, 12, 16);
            if value(0).is_some_and(|v| v.char() == b'1') {
                pen.fill(-4, 0, 12, 16, t.high);
                pen.color = t.back;
            }
            pen.path(&[(-1, 11), (2, 11), (2, 5), (6, 5), (6, 11), (9, 11)]);
            pen.color = line;
        }
        Kind::Power => pen.path(&[(3, 6), (8, 0), (13, 6), (3, 6)]),
        Kind::Ground => {
            for (i, half) in [(8, 6), (11, 4), (14, 2)] {
                pen.line(8 - half, i, 8 + half, i);
            }
        }
        Kind::PullUp | Kind::PullDown => {
            let f = |y: i32| if k.kind == Kind::PullUp { 16 - y } else { y };
            pen.path(&[(8, f(4)), (5, f(5)), (11, f(7)), (5, f(9)), (11, f(11)), (8, f(12)), (8, f(14))]);
            if k.kind == Kind::PullUp { pen.line(4, f(15), 12, f(15)) } else { pen.line(3, f(14), 13, f(14)) }
        }
        Kind::Probe => {
            pen.path(&[(8, 0), (4, 8), (8, 16), (32, 16), (32, 0), (8, 0)]);
            if let Some(v) = value(0) {
                let b = if wide {
                    Buf::<8>::of(format_args!("{}", Hex(v, k.w)))
                } else {
                    Buf::of(format_args!("{}", v.char() as char))
                };
                pen.text(20, 8, b.as_str(), if v.is_known(k.w) { t.high } else { t.unknown });
            }
        }
        Kind::BinDisplay => {
            pen.frame(6, 0, w, 16);
            if let Some(v) = value(0) {
                let mut b = Buf::<16>::new();
                let fits = (w - 6) * s / 8 > k.w as i32 * SMALL_W;
                let _ = if k.flags & ALT != 0 && fits {
                    (0..k.w).rev().try_for_each(|i| core::fmt::Write::write_char(&mut b, v.lane(i).char() as char))
                } else {
                    core::fmt::Write::write_fmt(&mut b, format_args!("{}", Hex(v, k.w)))
                };
                pen.text((w + 6) / 2, 8, b.as_str(), if v.is_known(k.w) { t.high } else { t.unknown });
            }
        }
        Kind::HexDisplay | Kind::SevenSeg => {
            pen.frame(8, 0, w, h);
            let (lit, unknown) = if k.kind == Kind::HexDisplay {
                match value(0) {
                    Some(v) if v.is_known(4) => (SEGMENTS[(v.v & 15) as usize], 0),
                    Some(_) => (0, 0x7f),
                    None => (0, 0),
                }
            } else {
                (0..7).fold((0, 0), |(l, u), i| match value(i).map(|v| v.char()) {
                    Some(b'1') => (l | 1 << i, u),
                    Some(b'X' | b'Z') => (l, u | 1 << i),
                    _ => (l, u),
                })
            };
            // Always upright, whatever the rotation.
            let ((ax, ay), (bx, by)) = (pen.at(8, 0), pen.at(w, h));
            let (x, y, dw, dh) = (ax.min(bx), ay.min(by), (ax - bx).abs(), (ay - by).abs());
            let gw = (dh * 5 / 9).min(dw * 2 / 3);
            segments(pen.g, (x + (dw - gw) / 2, y + dh / 8, gw, dh * 3 / 4), lit, unknown);
        }
        Kind::NetLabel => {
            pen.path(&[(0, 8), (4, 3), (32, 3), (32, 13), (4, 13), (0, 8)]);
            pen.text(18, 8, k.label(), t.accent);
        }
        Kind::InPort | Kind::OutPort => {
            let shape = [(0, 2), (12, 2), (16, 8), (12, 14), (0, 14), (0, 2)];
            let shift = if k.kind == Kind::OutPort { 8 } else { 0 };
            pen.path(&shape.map(|(x, y)| (x + shift, y)));
            if s >= 8
                && let Some(v) = value(0)
            {
                pen.text(6 + shift, 8, Buf::<8>::of(format_args!("{}", Hex(v, k.w))).as_str(), t.high);
            }
        }
        Kind::Text => pen.text(24, 4, k.label(), t.dim),
        Kind::Splitter | Kind::Joiner => {
            let ((ax, ay), (bx, by)) = if k.kind == Kind::Splitter { (pen.at(4, 4), pen.at(8, h - 2)) } else { (pen.at(16, 4), pen.at(20, h - 2)) };
            pen.g.fill(ax.min(bx), ay.min(by), (ax - bx).abs().max(2), (ay - by).abs().max(2), line);
            for i in 0..pins {
                let q = c.pin(k, i);
                let y = q.y as i32 * 8;
                if q.x == 0 { pen.line(4, y, 8, y) } else { pen.line(w - 4, y, w - 8, y) }
                if k.kind == Kind::Splitter && q.x != 0 { pen.line(8, y, 20, y) }
                if k.kind == Kind::Joiner && q.x == 0 { pen.line(4, y, 16, y) }
            }
        }
        Kind::Mux => {
            pen.path(&[(8, 0), (8, h), (w - 8, h - 6), (w - 8, 6), (8, 0)]);
            boxed = true;
        }
        Kind::Demux => {
            pen.path(&[(8, 6), (8, h - 6), (w - 8, h), (w - 8, 0), (8, 6)]);
            boxed = true;
        }
        Kind::None => {}
        _ => {
            pen.frame(8, 2, w - 8, h - 2);
            boxed = true;
        }
    }
    if boxed {
        let name = if k.kind == Kind::Sub { littlecircuit_engine::circuit::text(&c.sheet_names[k.n as usize % 16]) } else { k.kind.name() };
        if s >= 8 {
            for i in 0..pins {
                let q = c.pin(k, i);
                let n = c.pin_name(k, i);
                let half = (n.len() as i32 * SMALL_W * 4 / s).max(3) + 2;
                // Upright text beside the pin: shift along the screen x axis.
                let inward = if q.x == 0 { 8 + half } else { w - 8 - half };
                let clock = n == "CLK";
                pen.text(inward + if clock && q.x == 0 { 4 } else { 0 }, q.y as i32 * 8, n, t.dim);
                if clock {
                    let y = q.y as i32 * 8;
                    pen.path(&[(8, y - 3), (12, y), (8, y + 3)]);
                    if k.flags & FALLING != 0 {
                        pen.disc(6, y, 2, false, line);
                    }
                }
            }
        } else if name.len() as i32 * SMALL_W <= (w - 14) * s / 8 && h * s / 8 > 8 {
            pen.text(w / 2, mid, name, t.dim);
        }
        // Stored value of registers and counters.
        if s >= 8
            && k.kind.is_sequential()
            && wide
            && k.kind != Kind::Ram
            && let Some(part) = live.as_ref().and_then(|l| l.part())
        {
            let b = Buf::<8>::of(format_args!("{}", Hex(part.state, k.w)));
            let half = b.as_str().len() as i32 * SMALL_W * 4 / s;
            pen.text(w - 11 - half, h - 8, b.as_str(), t.bus);
        }
        if s >= 6 && k.label[0] == 0 && s >= 8 {
            above(pen.g, x0, y0, name, t.dim);
        }
    }
    if s >= 6 && k.label[0] != 0 && !matches!(k.kind, Kind::NetLabel | Kind::Text) {
        above(g, x0, y0 - if k.kind.is_gate() { s / 2 } else { 0 }, k.label(), t.accent);
    }
}

fn above(g: &mut Gfx, x: i32, y: i32, s: &str, c: u16) {
    g.small(x, y - 9, s, c);
}

/// Marks beside a net: `!` conflict, `~` oscillation.
pub fn mark(g: &mut Gfx, x: i32, y: i32, flags: u8) {
    let c = g.theme.alarm;
    if flags & CONFLICT != 0 {
        g.small(x + 2, y - 9, "!", c);
    } else if flags & UNSTABLE != 0 {
        g.small(x + 2, y - 9, "~", c);
    }
}
