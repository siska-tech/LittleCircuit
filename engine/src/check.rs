//! Diagnostics: design rule checks on the netlist and the state of a run.
use crate::circuit::{Circuit, SHEETS};
use crate::kind::{Kind, Tie};
use crate::sim::{CONFLICT, Fault, Halt, NETS, PARTS, Part, Sim, UNSTABLE, open_input};

/// Diagnostics kept; more are only counted.
pub const LIST: usize = 32;
/// No component.
pub const NOWHERE: u16 = 0xffff;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// The circuit as drawn cannot work as intended.
    Design,
    /// Legal, but worth a look.
    Hint,
    /// The circuit is too large for the simulator; the design may be fine.
    Resource,
    /// Happened while running.
    Run,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// An input nothing touches.
    OpenInput,
    /// A net that is read but never driven.
    Floating,
    /// Two outputs that always drive the same net.
    ManyDrivers,
    /// Pins of different widths on one net.
    Width,
    /// A loop of gates without any delay: it cannot settle or oscillate in time.
    ZeroLoop,
    /// Parameters out of range, or a subcircuit without ports.
    BadParameter,
    Recursion,
    /// Feedback through gates (a latch built from gates, or an oscillator).
    Loop,
    /// Nothing reads any output of this component.
    Unused,
    TooDeep,
    TooManyInstances,
    TooManyParts,
    TooManyPins,
    TooManyNets,
    TooManyOutputs,
    TooMuchMemory,
    /// A 0 and a 1 were driven against each other.
    Conflict,
    Unstable,
    /// Stopped: too many zero-delay rounds in one instant.
    DeltaLimit,
    TimeLimit,
}

impl Code {
    pub fn class(self) -> Class {
        use Code::*;
        match self {
            OpenInput | Floating | ManyDrivers | Width | ZeroLoop | BadParameter | Recursion => Class::Design,
            Loop | Unused => Class::Hint,
            TooDeep | TooManyInstances | TooManyParts | TooManyPins | TooManyNets | TooManyOutputs | TooMuchMemory | TimeLimit => {
                Class::Resource
            }
            Conflict | Unstable | DeltaLimit => Class::Run,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Diag {
    pub code: Code,
    pub instance: u8,
    /// Component slot or `NOWHERE`.
    pub comp: u16,
    pub pin: u8,
}

pub struct Report {
    list: [Diag; LIST],
    len: usize,
    /// Findings, listed or not.
    pub total: usize,
}

impl Report {
    pub const fn new() -> Self {
        Self { list: [Diag { code: Code::OpenInput, instance: 0, comp: 0, pin: 0 }; LIST], len: 0, total: 0 }
    }
    pub fn clear(&mut self) {
        (self.len, self.total) = (0, 0);
    }
    pub fn items(&self) -> &[Diag] {
        &self.list[..self.len]
    }
    /// Findings of a class among the listed ones.
    pub fn count(&self, class: Class) -> usize {
        self.items().iter().filter(|d| d.code.class() == class).count()
    }
    fn add(&mut self, code: Code, instance: u8, comp: u16, pin: u8) {
        self.total += 1;
        if self.len < LIST {
            self.list[self.len] = Diag { code, instance, comp, pin };
            self.len += 1;
        }
    }
    fn at(&mut self, code: Code, p: &Part, pin: usize) {
        self.add(code, p.instance, p.comp, pin as u8);
    }
}

impl Default for Report {
    fn default() -> Self {
        Self::new()
    }
}

/// Build `sheet`, check it, and leave the simulator reset and ready (unless
/// the circuit cannot be built).
pub fn check(c: &Circuit, sim: &mut Sim, sheet: u8, r: &mut Report) -> Result<(), Fault> {
    r.clear();
    parameters(c, r);
    if let Err(fault) = sim.build(c, sheet) {
        let code = match fault {
            Fault::Recursion => Code::Recursion,
            Fault::Depth => Code::TooDeep,
            Fault::Instances => Code::TooManyInstances,
            Fault::Parts => Code::TooManyParts,
            Fault::Pins => Code::TooManyPins,
            Fault::Nets => Code::TooManyNets,
            Fault::Outputs => Code::TooManyOutputs,
            Fault::Memory => Code::TooMuchMemory,
        };
        r.add(code, 0, NOWHERE, 0);
        return Err(fault);
    }
    pins(c, sim, r);
    nets(sim, r);
    if let Some(p) = find_loop(sim, true) {
        r.at(Code::ZeroLoop, &sim.parts[p], 0);
    } else if let Some(p) = find_loop(sim, false) {
        r.at(Code::Loop, &sim.parts[p], 0);
    }
    unused(sim, r);
    // The loop search borrowed the event queue.
    sim.reset();
    Ok(())
}

fn parameters(c: &Circuit, r: &mut Report) {
    for (i, comp) in c.used() {
        let mut fixed = *comp;
        let bad = fixed.sanitize()
            || (comp.kind == Kind::Rom && c.rom_range(comp).len() != 1 << comp.n)
            || (comp.kind == Kind::Sub && c.ports(comp.n).is_empty())
            || !c.fits(comp);
        if bad {
            r.add(Code::BadParameter, 0, i as u16, 0);
        }
    }
}

/// Unconnected inputs, once per design pin.
fn pins(c: &Circuit, sim: &Sim, r: &mut Report) {
    let mut seen = 0u32;
    for at in 0..sim.instance_count {
        let sheet = sim.instances[at].sheet;
        if seen >> (sheet as usize % SHEETS) & 1 != 0 {
            continue;
        }
        seen |= 1 << sheet;
        for (i, comp) in c.on_sheet(sheet) {
            for k in 0..c.pin_count(comp) {
                if comp.kind != Kind::NetLabel && open_input(sim, c, i, k) {
                    r.add(Code::OpenInput, at as u8, i as u16, k as u8);
                }
            }
        }
    }
}

fn pin_of_driver(p: &Part, out: u16) -> usize {
    (p.pins - p.outs) as usize + (out - p.out) as usize
}

fn nets(sim: &Sim, r: &mut Report) {
    for net in 0..sim.net_count {
        let (mut fixed, mut tri, mut supply) = (0, 0, [0, 0]);
        let mut width = 0;
        let mut mismatch = None;
        for &o in sim.drivers(net) {
            let p = &sim.parts[sim.owner(o)];
            let pin = pin_of_driver(p, o);
            match p.kind {
                Kind::PullUp | Kind::PullDown => {}
                Kind::Tri => tri += 1,
                _ => fixed += 1,
            }
            supply[0] += (p.kind == Kind::Power) as u32;
            supply[1] += (p.kind == Kind::Ground) as u32;
            let w = pin_width(p, pin);
            if width == 0 {
                width = w;
            } else if w != width {
                mismatch = mismatch.or(Some((p, pin)));
            }
        }
        // Rails may be connected in many places.
        if fixed >= 1 && fixed + tri >= 2 && supply[0] != fixed + tri && supply[1] != fixed + tri {
            let o = *sim.drivers(net).last().unwrap_or(&0);
            let p = &sim.parts[sim.owner(o)];
            r.at(Code::ManyDrivers, p, pin_of_driver(p, o));
        }
        for &part in sim.readers(net) {
            let p = &sim.parts[part as usize];
            let pin = (0..(p.pins - p.outs) as usize).find(|&k| sim.pin_of(part as usize, k) == Some(net as u16)).unwrap_or(0);
            if sim.drivers(net).is_empty() {
                r.at(Code::Floating, p, pin);
                break;
            }
            // A part may read the net on several pins.
            for k in 0..(p.pins - p.outs) as usize {
                if sim.pin_of(part as usize, k) == Some(net as u16) && !fits(p, k, width) {
                    mismatch = mismatch.or(Some((p, k)));
                }
            }
        }
        if let Some((p, pin)) = mismatch {
            r.at(Code::Width, p, pin);
        }
    }
}

/// Address, select and operation inputs use the low bits of a wider bus;
/// every other pin must match its net exactly.
fn fits(p: &Part, pin: usize, width: u8) -> bool {
    let wants = pin_width(p, pin);
    let low_bits = match p.kind {
        Kind::Mux => pin == 1 << p.n,
        Kind::Demux => pin == 1,
        Kind::Decoder | Kind::Rom | Kind::Ram => pin == 0,
        Kind::Alu => pin == 2,
        _ => false,
    };
    wants == width || low_bits && wants < width
}

fn pin_width(p: &Part, pin: usize) -> u8 {
    crate::Comp { kind: p.kind, w: p.w, n: p.n, ..crate::Comp::EMPTY }.fixed_pin(pin).width
}

/// Does a change pass straight through this part?
fn passes(p: &Part, zero_only: bool) -> bool {
    !p.kind.is_sequential() && p.outs > 0 && !(zero_only && p.delay() > 0)
}

/// A part on a feedback path without storage, if any. Parts whose inputs all
/// come from settled parts are peeled off; then, from the other side, parts
/// that only lead out of a loop.
fn find_loop(sim: &mut Sim, zero_only: bool) -> Option<usize> {
    let count = sim.part_count;
    let mut left = [0u32; PARTS.div_ceil(32)];
    for i in 0..count {
        if passes(&sim.parts[i], zero_only) {
            left[i / 32] |= 1 << (i % 32);
        }
    }
    // Peeling in passes is quadratic at worst but needs no work lists; a
    // counter per part makes it linear.
    for forward in [true, false] {
        let mut stack = 0;
        for i in (0..count).filter(|&i| left[i / 32] >> (i % 32) & 1 != 0) {
            let mut n = 0;
            neighbours(sim, i, forward, |j| n += (left[j / 32] >> (j % 32) & 1) as u16);
            let (degree, work) = sim.scratch();
            degree[i] = n;
            if n == 0 {
                work[stack] = i as u16;
                stack += 1;
            }
        }
        while stack > 0 {
            stack -= 1;
            let i = sim.scratch().1[stack] as usize;
            left[i / 32] &= !(1 << (i % 32));
            let inputs = sim.parts[i].pins as usize;
            // Walk the other side by index: `scratch` needs the whole borrow.
            for k in 0..inputs {
                let is_out = k >= inputs - sim.parts[i].outs as usize;
                if is_out != forward {
                    continue;
                }
                let Some(net) = sim.pin_of(i, k) else { continue };
                let many = if forward { sim.readers(net as usize).len() } else { sim.drivers(net as usize).len() };
                for m in 0..many {
                    let j = if forward {
                        sim.readers(net as usize)[m] as usize
                    } else {
                        sim.owner(sim.drivers(net as usize)[m])
                    };
                    if left[j / 32] >> (j % 32) & 1 == 0 {
                        continue;
                    }
                    let (degree, work) = sim.scratch();
                    degree[j] = degree[j].saturating_sub(1);
                    if degree[j] == 0 {
                        work[stack] = j as u16;
                        stack += 1;
                    }
                }
            }
        }
    }
    (0..count).find(|&i| left[i / 32] >> (i % 32) & 1 != 0)
}

/// Parts that feed `i` (one call per connection), or that it feeds.
fn neighbours(sim: &Sim, i: usize, feeding: bool, mut f: impl FnMut(usize)) {
    let p = &sim.parts[i];
    let inputs = (p.pins - p.outs) as usize;
    let range = if feeding { 0..inputs } else { inputs..p.pins as usize };
    for net in range.filter_map(|k| sim.pin_of(i, k)) {
        if feeding {
            sim.drivers(net as usize).iter().for_each(|&o| f(sim.owner(o)));
        } else {
            sim.readers(net as usize).iter().for_each(|&q| f(q as usize));
        }
    }
}

fn unused(sim: &Sim, r: &mut Report) {
    for i in 0..sim.part_count {
        let p = &sim.parts[i];
        // Clocks and inputs may wait for their circuit.
        if p.outs == 0 || p.kind.is_input() || p.kind == Kind::InPort {
            continue;
        }
        let first = (p.pins - p.outs) as usize;
        if (first..p.pins as usize).all(|k| sim.pin_of(i, k).is_none_or(|n| sim.readers(n as usize).is_empty())) {
            r.at(Code::Unused, p, first);
        }
    }
}

/// Findings of the running simulation: conflicts, oscillation, limits.
pub fn running(sim: &Sim, r: &mut Report) {
    r.clear();
    let locate = |net: usize| {
        let driver = sim.drivers(net).first().map(|&o| (sim.owner(o), o));
        driver.map(|(p, o)| (&sim.parts[p], pin_of_driver(&sim.parts[p], o)))
    };
    match sim.halt {
        Halt::No => {}
        Halt::Time => r.add(Code::TimeLimit, 0, NOWHERE, 0),
        Halt::Delta(net) => match locate(net as usize) {
            Some((p, pin)) => r.at(Code::DeltaLimit, p, pin),
            None => r.add(Code::DeltaLimit, 0, NOWHERE, 0),
        },
    }
    for net in 0..sim.net_count.min(NETS) {
        for (flag, code) in [(CONFLICT, Code::Conflict), (UNSTABLE, Code::Unstable)] {
            if sim.net_flags[net] & flag != 0
                && let Some((p, pin)) = locate(net)
            {
                r.at(code, p, pin);
            }
        }
    }
}

/// An unwired optional input reads this; used by the property panel.
pub fn tie_text(t: Tie) -> &'static str {
    match t {
        Tie::None => "",
        Tie::Low => "=0",
        Tie::High => "=1",
    }
}
