//! Compiles a circuit description into a drawn schematic.
//!
//! ```text
//! title Half adder
//! note en Adds two bits...
//! switch a 2 3 label=A data=1
//! xor    x 12 3
//! net a.Q x.0 n.0            pins that are connected, drawn by the router
//! sheet 1 FULLADD            the following parts are on this sheet
//! rom r 4 4 n=4 : 10 2F ...  words in hex
//! probe s.Q c.Q              analyzer channels
//! speed 3
//! set A=1 B=0                a test: set inputs by label...
//! run 200                    ...let ns pass...
//! expect S=1 C=0             ...and compare displays by label (hex, X, Z)
//! ```
use littlecircuit_engine::circuit::{Circuit, Point, ProbeRef};
use littlecircuit_engine::edit::Editor;
use littlecircuit_engine::kind::{ALL, ALT, FALLING, INIT_X};
use littlecircuit_engine::{Comp, Kind, Sim};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Set(Vec<(String, u16)>),
    Run(u64),
    Expect(Vec<(String, String)>),
}

pub struct Plan {
    pub circuit: Box<Circuit>,
    pub steps: Vec<Step>,
    /// Part name to slot.
    pub parts: HashMap<String, usize>,
}

#[derive(Clone, Copy, Default)]
struct Cell {
    /// Net running left-right and up-down through the cell, plus one.
    across: u16,
    down: u16,
    /// A wire ends, turns or branches here.
    node: bool,
    body: bool,
}

struct Router {
    cells: HashMap<(u8, i32, i32), Cell>,
}

const DIRS: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

impl Router {
    fn cell(&self, sheet: u8, at: (i32, i32)) -> Cell {
        self.cells.get(&(sheet, at.0, at.1)).copied().unwrap_or_default()
    }

    /// Cheapest path from a pin to any cell of net `net`, or to `goal`.
    fn find(&self, sheet: u8, from: (i32, i32), goal: (i32, i32), net: u16, limit: (i32, i32)) -> Option<Vec<(i32, i32)>> {
        let mut heap = BinaryHeap::new();
        let mut best: HashMap<((i32, i32), usize), (u32, usize)> = HashMap::new();
        for d in 0..4 {
            heap.push(Reverse((0u32, from, d, 4)));
        }
        while let Some(Reverse((cost, at, d, came))) = heap.pop() {
            if best.contains_key(&(at, d)) {
                continue;
            }
            best.insert((at, d), (cost, came));
            let here = self.cell(sheet, at);
            let own = (here.across == 0 || here.across == net) && (here.down == 0 || here.down == net) && here.across + here.down != 0;
            if at != from && (at == goal || own && !here.body) {
                // Walk back.
                let mut path = vec![at];
                let (mut p, mut dir) = (at, d);
                while p != from {
                    let prev = best[&(p, dir)].1;
                    p = (p.0 - DIRS[dir].0, p.1 - DIRS[dir].1);
                    path.push(p);
                    if prev == 4 {
                        break;
                    }
                    dir = prev;
                }
                path.reverse();
                return Some(path);
            }
            for (turn, step) in DIRS.iter().enumerate() {
                if (turn + 2) % 4 == d {
                    continue;
                }
                let next = (at.0 + step.0, at.1 + step.1);
                if next.0 < 0 || next.1 < 0 || next.0 > limit.0 || next.1 > limit.1 {
                    continue;
                }
                let straight = turn == d;
                // Foreign wires may only be crossed straight, away from nodes.
                let foreign = |c: Cell| (c.across != 0 && c.across != net) || (c.down != 0 && c.down != net);
                if foreign(here) && !straight {
                    continue;
                }
                let c = self.cell(sheet, next);
                if c.body && next != goal {
                    continue;
                }
                if foreign(c) {
                    let along = if turn % 2 == 0 { c.across } else { c.down };
                    if c.node || along != 0 {
                        continue;
                    }
                }
                let mut price = cost + 2 + if straight || at == from { 0 } else { 6 } + if foreign(c) { 7 } else { 0 };
                // Keep a gap to parallel wires and bodies where there is room.
                for side in [1, 3] {
                    let s = DIRS[(turn + side) % 4];
                    let n = self.cell(sheet, (next.0 + s.0, next.1 + s.1));
                    let along = if turn % 2 == 0 { n.across } else { n.down };
                    price += (along != 0 && along != net) as u32 * 2 + n.body as u32 * 2;
                }
                if !best.contains_key(&(next, turn)) {
                    heap.push(Reverse((price, next, turn, d)));
                }
            }
        }
        None
    }

    /// Record a path and return its corners.
    fn lay(&mut self, sheet: u8, path: &[(i32, i32)], net: u16) -> Vec<Point> {
        let mut corners = vec![];
        for (i, &(x, y)) in path.iter().enumerate() {
            let before = i.checked_sub(1).map(|k| path[k]);
            let after = path.get(i + 1);
            let c = self.cells.entry((sheet, x, y)).or_default();
            for n in [before.as_ref(), after].into_iter().flatten() {
                if n.1 == y { c.across = net } else { c.down = net }
            }
            let straight = matches!((before, after), (Some(b), Some(a)) if b.0 == a.0 || b.1 == a.1);
            if !straight {
                c.node = true;
                corners.push((x as u8, y as u8));
            }
        }
        corners
    }
}

struct Net {
    line: usize,
    sheet: u8,
    pins: Vec<(usize, usize)>,
}

fn number(s: &str) -> Result<u32, String> {
    let r = if let Some(h) = s.strip_prefix("0x") { u32::from_str_radix(h, 16) } else { s.parse() };
    r.map_err(|_| format!("not a number: {s}"))
}

pub fn compile(source: &str) -> Result<Plan, String> {
    let mut c = Box::new(Circuit::new());
    let mut parts = HashMap::new();
    let mut nets: Vec<Net> = vec![];
    let mut steps = vec![];
    let mut probes = vec![];
    let mut notes = [String::new(), String::new(), String::new()];
    let (mut sheet, mut slot, mut words) = (0u8, 0, 0);
    let mut pending: Vec<(usize, u8, Vec<String>)> = vec![];
    for (i, line) in source.lines().enumerate() {
        let line = line.split(" #").next().unwrap_or("").trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = |m: String| format!("line {}: {m}", i + 1);
        let mut word = line.split_whitespace();
        let head = word.next().unwrap_or("");
        let rest: Vec<&str> = word.collect();
        let pair = |s: &str| s.split_once('=').map(|(a, b)| (a.to_string(), b.to_string())).ok_or(bad(format!("expected name=value: {s}")));
        match head {
            "title" => {
                let t = rest.join(" ");
                c.title[..t.len()].copy_from_slice(t.as_bytes());
            }
            "note" => {
                let lang = ["en", "ja", "vi"].iter().position(|l| *l == rest[0]).ok_or(bad("language".into()))?;
                if !notes[lang].is_empty() {
                    notes[lang].push('\n');
                }
                notes[lang] += &rest[1..].join(" ");
            }
            "sheet" => {
                sheet = number(rest[0]).map_err(bad)? as u8;
                if let Some(n) = rest.get(1) {
                    c.sheet_names[sheet as usize][..n.len()].copy_from_slice(n.as_bytes());
                }
            }
            "speed" => c.speed = number(rest[0]).map_err(bad)? as u8 + 1,
            "net" => pending.push((i + 1, sheet, rest.iter().map(|s| s.to_string()).collect())),
            "probe" if rest.get(1).is_none_or(|s| number(s).is_err()) => probes.extend(rest.iter().map(|s| s.to_string())),
            "run" => steps.push(Step::Run(number(rest[0]).map_err(bad)? as u64)),
            "set" => {
                let mut list = vec![];
                for s in rest {
                    let (a, b) = pair(s)?;
                    list.push((a, u16::from_str_radix(&b, 16).map_err(|e| bad(e.to_string()))?));
                }
                steps.push(Step::Set(list));
            }
            "expect" => steps.push(Step::Expect(rest.iter().map(|s| pair(s)).collect::<Result<_, _>>()?)),
            _ => {
                let kind = ALL.iter().find(|k| k.name().eq_ignore_ascii_case(head)).ok_or(bad(format!("unknown part {head}")))?;
                let mut k = Comp { sheet, ..kind.defaults() };
                let (x, y) = (number(rest[1]).map_err(bad)?, number(rest[2]).map_err(bad)?);
                (k.x, k.y) = (x as u8, y as u8);
                let mut data = None;
                for (n, s) in rest[3..].iter().enumerate() {
                    if *s == ":" {
                        data = Some(&rest[3 + n + 1..]);
                        break;
                    }
                    let (name, v) = pair(s)?;
                    match name.as_str() {
                        "label" => k.set_label(&v),
                        "w" => k.w = number(&v).map_err(bad)? as u8,
                        "n" => k.n = number(&v).map_err(bad)? as u8,
                        "delay" => k.delay = number(&v).map_err(bad)? as u16,
                        "data" => k.data = number(&v).map_err(bad)?,
                        "o" => k.orient = number(&v).map_err(bad)? as u8,
                        "flags" => {
                            k.flags = v.split(',').map(|f| match f { "falling" => FALLING, "x" => INIT_X, "alt" => ALT, _ => 0 }).sum();
                        }
                        _ => return Err(bad(format!("unknown property {name}"))),
                    }
                }
                if k.kind == Kind::Rom {
                    k.data = words as u32;
                    for (n, v) in data.unwrap_or(&[]).iter().enumerate() {
                        c.words[words + n] = u16::from_str_radix(v, 16).map_err(|e| bad(e.to_string()))?;
                    }
                    words += 1 << k.n;
                }
                if k.sanitize() {
                    return Err(bad("parameters out of range".into()));
                }
                c.comps[slot] = k;
                if parts.insert(rest[0].to_string(), slot).is_some() {
                    return Err(bad(format!("{} exists already", rest[0])));
                }
                slot += 1;
            }
        }
    }
    c.refresh_ports();
    let mut at = 0;
    for (i, n) in notes.iter().enumerate() {
        if at + n.len() + 1 > c.notes.len() {
            return Err(format!("notes are {} bytes too long", at + n.len() + 1 - c.notes.len()));
        }
        c.notes[at..at + n.len()].copy_from_slice(n.as_bytes());
        at += n.len() + (i < 2) as usize;
    }

    // Pins are `part.name`; a part with one pin may be named alone.
    let resolve = |s: &str| -> Result<(usize, usize), String> {
        let (part, pin) = s.split_once('.').unwrap_or((s, ""));
        let i = *parts.get(part).ok_or(format!("no part {part}"))?;
        let k = &c.comps[i];
        let names: Vec<_> = (0..c.pin_count(k)).map(|p| c.pin_name(k, p)).collect();
        if names.len() == 1 && pin.is_empty() {
            return Ok((i, 0));
        }
        // `in`/`out` are the unnamed bus pins of splitters and joiners.
        let pin = if pin == "bus" { "" } else { pin };
        names.iter().position(|n| *n == pin).map(|p| (i, p)).ok_or(format!("{part} has no pin {pin}: {names:?}"))
    };
    for (line, sheet, list) in pending {
        let pins = list.iter().map(|s| resolve(s)).collect::<Result<Vec<_>, _>>().map_err(|e| format!("line {line}: {e}"))?;
        nets.push(Net { line, sheet, pins });
    }
    let probes = probes.iter().map(|s| resolve(s)).collect::<Result<Vec<_>, _>>()?;
    for (d, (i, p)) in c.probes.iter_mut().zip(probes) {
        *d = ProbeRef { comp: i as u16 + 1, pin: p as u8 };
    }
    route(&mut c, &nets)?;
    verify(&c, &nets)?;
    Ok(Plan { circuit: c, steps, parts })
}

fn route(c: &mut Circuit, nets: &[Net]) -> Result<(), String> {
    // Short nets first; if one is blocked, try again with it at the front.
    let mut order: Vec<usize> = (0..nets.len()).collect();
    let span = |n: &Net| {
        let at: Vec<Point> = n.pins.iter().map(|&(i, p)| c.pin_at(&c.comps[i], p)).collect();
        let f = |v: Vec<u8>| v.iter().max().unwrap_or(&0) - v.iter().min().unwrap_or(&0);
        f(at.iter().map(|p| p.0).collect()) as u32 + f(at.iter().map(|p| p.1).collect()) as u32
    };
    order.sort_by_key(|&i| (nets[i].pins.len() > 3, span(&nets[i])));
    for _ in 0..60 {
        match attempt(c, nets, &order) {
            Ok(paths) => {
                let mut ed = Box::new(Editor::new());
                for (sheet, points) in paths {
                    ed.wire(c, sheet, &points).map_err(|e| format!("{e:?}"))?;
                }
                return Ok(());
            }
            Err(i) => {
                let at = order.iter().position(|&k| k == i).unwrap_or(0);
                if at == 0 {
                    return Err(format!("line {}: no room for this net", nets[i].line));
                }
                order[..=at].rotate_right(1);
            }
        }
    }
    Err("the nets block each other".into())
}

type Paths = Vec<(u8, Vec<Point>)>;

fn attempt(c: &Circuit, nets: &[Net], order: &[usize]) -> Result<Paths, usize> {
    let mut r = Router { cells: HashMap::new() };
    for (_, k) in c.used().filter(|(_, k)| k.kind != Kind::Text) {
        let (w, h) = c.size(k);
        for y in k.y..=k.y + h {
            for x in k.x..=k.x + w {
                r.cells.entry((k.sheet, x as i32, y as i32)).or_default().body = true;
            }
        }
    }
    let mut paths = vec![];
    for &i in order {
        let n = &nets[i];
        let net = i as u16 + 1;
        let at: Vec<(i32, i32)> = n.pins.iter().map(|&(i, p)| c.pin_at(&c.comps[i], p)).map(|(x, y)| (x as i32, y as i32)).collect();
        let (_, _, x1, y1) = c.bounds(n.sheet).unwrap_or_default();
        let limit = (x1 as i32 + 6, y1 as i32 + 6);
        let mut left: Vec<_> = at[1..].to_vec();
        // The nearest pin next, each from its own side to the net so far.
        let mut first = true;
        while !left.is_empty() {
            let d = |p: &(i32, i32)| (p.0 - at[0].0).abs() + (p.1 - at[0].1).abs();
            let k = (0..left.len()).min_by_key(|&k| d(&left[k])).unwrap_or(0);
            let p = left.remove(k);
            let path = if first { r.find(n.sheet, at[0], p, net, limit) } else { r.find(n.sheet, p, at[0], net, limit) };
            first = false;
            paths.push((n.sheet, r.lay(n.sheet, &path.ok_or(i)?, net)));
        }
    }
    Ok(paths)
}

/// The drawn nets must be exactly the intended ones.
fn verify(c: &Circuit, nets: &[Net]) -> Result<(), String> {
    let mut sim = Box::new(Sim::new());
    sim.trace(c).map_err(|e| format!("{e:?}"))?;
    let mut owner: HashMap<u16, usize> = HashMap::new();
    let mut wanted = HashMap::new();
    for (i, n) in nets.iter().enumerate() {
        let first = sim.local_net(n.pins[0].0, n.pins[0].1);
        for &(k, p) in &n.pins {
            if wanted.insert((k, p), i).is_some() {
                return Err(format!("line {}: a pin is in two nets", n.line));
            }
            if sim.local_net(k, p) != first {
                return Err(format!("line {}: not all pins are connected", n.line));
            }
        }
        if let Some(o) = owner.insert(first, i)
            && nets[o].sheet == n.sheet
            && !share_label(c, &nets[o], n)
        {
            return Err(format!("lines {} and {} are shorted", nets[o].line, n.line));
        }
    }
    for (i, k) in c.used().filter(|(_, k)| k.kind != Kind::NetLabel) {
        for p in (0..c.pin_count(k)).filter(|p| !wanted.contains_key(&(i, *p))) {
            if sim.is_wired(i, p) {
                return Err(format!("{} pin {p} touches a wire", k.kind.name()));
            }
        }
    }
    Ok(())
}

/// Are both nets joined on purpose by labels with the same name?
fn share_label(c: &Circuit, a: &Net, b: &Net) -> bool {
    let names =
        |n: &Net| -> Vec<[u8; 8]> { n.pins.iter().map(|p| c.comps[p.0]).filter(|k| k.kind == Kind::NetLabel).map(|k| k.label).collect() };
    let other = names(b);
    names(a).iter().any(|l| other.contains(l))
}
