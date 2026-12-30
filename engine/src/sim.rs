//! Extraction (drawing -> flat netlist) and the event-driven simulator.
//!
//! One *delta* takes every output event due at the current instant, applies
//! them together, resolves the nets they drive, and then evaluates each part
//! that reads a changed net exactly once. Results therefore never depend on
//! the order of events within a delta. An output has at most one pending
//! event (inertial delay), so the queue cannot overflow by construction.
use crate::circuit::{COMPS, Circuit, Comp, SHEETS, WIRES, WORDS};
use crate::kind::{self, Kind, Tie};
use crate::logic::{Bits, mask};

/// Flattened capacity.
pub const PARTS: usize = 512;
pub const NETS: usize = 1024;
pub const PINS: usize = 2048;
pub const OUTS: usize = 1024;
/// Subcircuit instances, the main sheet included.
pub const INSTANCES: usize = 64;
pub const DEPTH: u8 = 8;
/// Pins on all sheets, before expansion.
pub const DESIGN_PINS: usize = 1536;
/// Nets before ports join them.
const RAW: usize = 1536;
const NODES: usize = WIRES + DESIGN_PINS;
pub const RAM_WORDS: usize = 1024;

/// Zero-delay rounds allowed in one instant.
pub const MAX_DELTA: u16 = 256;
/// 2^45 ns: about 9.7 hours of virtual time.
pub const MAX_TIME: u64 = (1 << 45) - 1;
/// Changes of one net without a clock edge or user input: oscillation.
const OSCILLATION: u8 = 100;

/// `pins` entries that are not nets: unwired inputs.
const OPEN: u16 = 0xffff;
const TIED_LOW: u16 = 0xfffe;
const TIED_HIGH: u16 = 0xfffd;

/// `last` before a control input was known for the first time.
const FRESH: u8 = 3;

/// Net flags.
pub const PROBED: u8 = 1;
pub const CONFLICT: u8 = 2;
pub const UNSTABLE: u8 = 4;

/// Why a circuit cannot be simulated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// A subcircuit contains itself: a design error.
    Recursion,
    // Capacity of the simulator, not an error of the design:
    Depth,
    Instances,
    Parts,
    Pins,
    Nets,
    Outputs,
    Memory,
}

/// Why a running simulation stopped for good (until reset).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Halt {
    #[default]
    No,
    /// `MAX_DELTA` zero-delay rounds without settling; the net still changing.
    Delta(u16),
    /// `MAX_TIME` reached.
    Time,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// Simulated up to the requested time.
    Reached,
    /// The evaluation budget ran out first; call again.
    Budget,
    Halted,
}

/// Receives changes of nets flagged `PROBED`.
pub trait Observer {
    fn change(&mut self, time: u64, net: u16, value: Bits);
}
impl Observer for () {
    fn change(&mut self, _: u64, _: u16, _: Bits) {}
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Part {
    pub kind: Kind,
    pub w: u8,
    pub n: u8,
    pub flags: u8,
    pub instance: u8,
    /// Pins and outputs (the last `outs` pins).
    pub pins: u8,
    pub outs: u8,
    last: u8,
    /// Design component.
    pub comp: u16,
    pin: u16,
    pub out: u16,
    delay: u16,
    /// Switch position, clock half period, ROM or RAM base.
    pub data: u32,
    /// Stored bits of sequential parts.
    pub state: Bits,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Instance {
    pub sheet: u8,
    pub depth: u8,
    pub parent: u8,
    /// The Sub component in the parent's sheet.
    pub comp: u16,
    base: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub events: u64,
    pub evaluations: u64,
    pub deltas: u64,
    pub queue_peak: u16,
    pub conflicts: u32,
}

pub struct Sim {
    // Extraction, kept to answer the editor's questions.
    pin_base: [u16; COMPS],
    /// Wire or design pin -> net number within its sheet.
    local: [u16; NODES],
    /// Design pins touched by a wire, another pin or a net label.
    wired: [u32; DESIGN_PINS.div_ceil(32)],
    /// Wire ends where at least three wires meet: two bits per wire.
    joints: [u32; WIRES / 16],
    sheet_nets: [u16; SHEETS],
    raw: [u16; RAW],
    pub instances: [Instance; INSTANCES],
    pub instance_count: usize,

    pub parts: [Part; PARTS],
    pub part_count: usize,
    pins: [u16; PINS],
    pin_total: usize,

    pub net_count: usize,
    values: [Bits; NETS],
    pub net_flags: [u8; NETS],
    /// Widest pin on each net.
    pub net_width: [u8; NETS],
    stamp: [u8; NETS],
    toggles: [u8; NETS],
    reader_at: [u16; NETS + 1],
    readers: [u16; PINS],
    driver_at: [u16; NETS + 1],
    drivers: [u16; OUTS],

    out_count: usize,
    out_value: [Bits; OUTS],
    out_next: [Bits; OUTS],
    out_time: [u64; OUTS],
    out_owner: [u16; OUTS],
    out_width: [u8; OUTS],
    heap: [u16; OUTS],
    /// Heap position + 1; 0 = nothing pending.
    heap_at: [u16; OUTS],
    heap_len: usize,

    dirty: [u32; PARTS.div_ceil(32)],
    touched: [u32; NETS.div_ceil(32)],
    /// Nets whose value changed since the caller last cleared it.
    pub changed: [u32; NETS.div_ceil(32)],

    rom: [u16; WORDS],
    ram: [Bits; RAM_WORDS],
    ram_len: usize,

    pub ready: bool,
    pub now: u64,
    delta: u16,
    epoch: u8,
    pub halt: Halt,
    pub stats: Stats,
}

/// Union-find where the root is always the smallest member.
fn root(link: &mut [u16], mut i: usize) -> usize {
    while link[i] as usize != i {
        link[i] = link[link[i] as usize];
        i = link[i] as usize;
    }
    i
}
fn join(link: &mut [u16], a: usize, b: usize) {
    let (a, b) = (root(link, a), root(link, b));
    link[a.max(b)] = a.min(b) as u16;
}

/// Replace links by numbers `0..`, in place: every link points to a smaller
/// index, which already holds its number. `scope` restarts the numbering.
fn number(link: &mut [u16], mut next: impl FnMut(usize) -> u16) {
    for i in 0..link.len() {
        let l = link[i] as usize;
        link[i] = if l == i { next(i) } else { link[l] };
    }
}

fn set(bits: &mut [u32], i: usize) {
    bits[i / 32] |= 1 << (i % 32);
}
fn get(bits: &[u32], i: usize) -> bool {
    bits[i / 32] >> (i % 32) & 1 != 0
}

/// Could the partly unknown number `a` be `i`?
fn could_be(a: Bits, i: usize, n: u8) -> bool {
    (i as u16 ^ a.v) & !a.u & mask(n) == 0
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Edge {
    No,
    Maybe,
    Yes,
}

/// `next` if `control` is 1, `hold` if 0, what both share if unknown.
fn when(control: Bits, next: Bits, hold: Bits) -> Bits {
    match control.char() {
        b'1' => next,
        b'0' => hold,
        _ => next.merge(hold),
    }
}

impl Part {
    pub fn delay(&self) -> u16 {
        self.delay
    }
}

impl Sim {
    pub const fn new() -> Self {
        Self {
            pin_base: [0; COMPS],
            local: [0; NODES],
            wired: [0; DESIGN_PINS.div_ceil(32)],
            joints: [0; WIRES / 16],
            sheet_nets: [0; SHEETS],
            raw: [0; RAW],
            instances: [Instance { sheet: 0, depth: 0, parent: 0, comp: 0, base: 0 }; INSTANCES],
            instance_count: 0,
            parts: [Part {
                kind: Kind::None,
                w: 0,
                n: 0,
                flags: 0,
                instance: 0,
                pins: 0,
                outs: 0,
                last: 0,
                comp: 0,
                pin: 0,
                out: 0,
                delay: 0,
                data: 0,
                state: Bits::ZERO,
            }; PARTS],
            part_count: 0,
            pins: [0; PINS],
            pin_total: 0,
            net_count: 0,
            values: [Bits::ZERO; NETS],
            net_flags: [0; NETS],
            net_width: [0; NETS],
            stamp: [0; NETS],
            toggles: [0; NETS],
            reader_at: [0; NETS + 1],
            readers: [0; PINS],
            driver_at: [0; NETS + 1],
            drivers: [0; OUTS],
            out_count: 0,
            out_value: [Bits::ZERO; OUTS],
            out_next: [Bits::ZERO; OUTS],
            out_time: [0; OUTS],
            out_owner: [0; OUTS],
            out_width: [0; OUTS],
            heap: [0; OUTS],
            heap_at: [0; OUTS],
            heap_len: 0,
            dirty: [0; PARTS.div_ceil(32)],
            touched: [0; NETS.div_ceil(32)],
            changed: [0; NETS.div_ceil(32)],
            rom: [0; WORDS],
            ram: [Bits::ZERO; RAM_WORDS],
            ram_len: 0,
            ready: false,
            now: 0,
            delta: 0,
            epoch: 0,
            halt: Halt::No,
            stats: Stats { events: 0, evaluations: 0, deltas: 0, queue_peak: 0, conflicts: 0 },
        }
    }

    // ---------------------------------------------------------- extraction

    /// Build the netlist of `root_sheet` and reset. On an error `ready` is
    /// false and only the connectivity queries of the drawing work.
    pub fn build(&mut self, c: &Circuit, root_sheet: u8) -> Result<(), Fault> {
        self.ready = false;
        self.halt = Halt::No;
        self.now = 0;
        self.instance_count = 0;
        self.part_count = 0;
        self.net_count = 0;
        self.connect(c)?;
        self.expand(c, root_sheet)?;
        self.flatten(c)?;
        self.index();
        self.rom = c.words;
        self.ready = true;
        self.reset();
        Ok(())
    }

    /// Electrical nodes of every sheet: a wire end or pin joins whatever wire
    /// or pin it lies on; crossing wires stay apart; equal net labels join.
    /// Is end `e` of this wire a junction, to be drawn with a dot?
    pub fn joint(&self, wire: usize, e: usize) -> bool {
        self.joints[wire / 16] >> (wire % 16 * 2 + e) & 1 != 0
    }

    fn connect(&mut self, c: &Circuit) -> Result<(), Fault> {
        let mut total = 0;
        for (i, comp) in c.comps.iter().enumerate() {
            self.pin_base[i] = total as u16;
            if comp.is_some() {
                total += c.pin_count(comp);
            }
            if total > DESIGN_PINS {
                return Err(Fault::Pins);
            }
        }
        for (i, l) in self.local.iter_mut().enumerate() {
            *l = i as u16;
        }
        self.wired.fill(0);
        self.joints.fill(0);
        // Buckets of horizontal wires by row, vertical by column, pins by
        // column. The run-time tables are free now and serve as links.
        const END: u16 = 0xffff;
        let (heads, wire_next, pin_next) = (&mut self.heap_at, &mut self.heap, &mut self.pins);
        heads[..768].fill(END);
        for (i, w) in c.wires.iter().enumerate().filter(|(_, w)| w.used()) {
            let h = if w.horizontal() { w.y0 as usize } else { 256 + w.x0 as usize };
            wire_next[i] = heads[h];
            heads[h] = i as u16;
        }
        let link = &mut self.local;
        // Wires a point lies on.
        let wires_at = |link: &mut [u16], heads: &[u16], sheet: u8, p: (u8, u8), node: usize| {
            // Wires that end here count once, wires that pass twice.
            let mut hit = 0;
            for h in [p.1 as usize, 256 + p.0 as usize] {
                let mut i = heads[h];
                while i != END {
                    let w = &c.wires[i as usize];
                    if w.sheet == sheet && w.covers(p) && i as usize != node {
                        join(link, i as usize, node);
                        hit += if w.ends_at(p) { 1 } else { 2 };
                    }
                    i = wire_next[i as usize];
                }
            }
            hit
        };
        for (i, w) in c.wires.iter().enumerate().filter(|(_, w)| w.used()) {
            for (e, p) in w.ends().into_iter().enumerate() {
                if wires_at(link, heads, w.sheet, p, i) >= 2 {
                    self.joints[i / 16] |= 1 << (i % 16 * 2 + e);
                }
            }
        }
        for (i, comp) in c.used() {
            for k in 0..c.pin_count(comp) {
                let pin = self.pin_base[i] as usize + k;
                let at = c.pin_at(comp, k);
                if wires_at(link, heads, comp.sheet, at, WIRES + pin) != 0 {
                    set(&mut self.wired, pin);
                }
                // Earlier pins at the same cell. `owner` finds their component.
                let h = 512 + at.0 as usize;
                let mut q = heads[h];
                while q != END {
                    let o = self.pin_base.partition_point(|&b| b <= q) - 1;
                    let other = &c.comps[o];
                    if other.sheet == comp.sheet && c.pin_at(other, (q - self.pin_base[o]) as usize) == at {
                        join(link, WIRES + q as usize, WIRES + pin);
                        set(&mut self.wired, pin);
                        set(&mut self.wired, q as usize);
                    }
                    q = pin_next[q as usize];
                }
                pin_next[pin] = heads[h];
                heads[h] = pin as u16;
            }
            if comp.kind == Kind::NetLabel && comp.label[0] != 0 {
                let pin = self.pin_base[i] as usize;
                let twin = c.comps[..i].iter().position(|o| o.kind == comp.kind && o.sheet == comp.sheet && o.label == comp.label);
                if let Some(o) = twin {
                    let other = self.pin_base[o] as usize;
                    join(link, WIRES + other, WIRES + pin);
                }
            }
        }
        // Number the nets of each sheet from 0. Unused slots get no number.
        let mut counts = [0u16; SHEETS];
        let base = &self.pin_base;
        number(link, |node| {
            let sheet = if node < WIRES {
                if !c.wires[node].used() {
                    return 0;
                }
                c.wires[node].sheet
            } else {
                let pin = (node - WIRES) as u16;
                if pin as usize >= total {
                    return 0;
                }
                // The last component that starts at or before the pin owns it:
                // later slots, empty ones included, start after it.
                c.comps[base.partition_point(|&b| b <= pin) - 1].sheet
            };
            let n = &mut counts[sheet as usize % SHEETS];
            *n += 1;
            *n - 1
        });
        self.sheet_nets = counts;
        Ok(())
    }

    /// List the instances breadth first and join ports with the outside.
    fn expand(&mut self, c: &Circuit, root_sheet: u8) -> Result<(), Fault> {
        let sheet = root_sheet % SHEETS as u8;
        self.instances[0] = Instance { sheet, ..Default::default() };
        self.instance_count = 1;
        let mut raw = self.sheet_nets[sheet as usize] as usize;
        if raw > RAW {
            return Err(Fault::Nets);
        }
        for (i, r) in self.raw.iter_mut().enumerate() {
            *r = i as u16;
        }
        let mut at = 0;
        while at < self.instance_count {
            let outer = self.instances[at];
            for (i, comp) in c.on_sheet(outer.sheet).filter(|(_, k)| k.kind == Kind::Sub) {
                let mut up = at;
                loop {
                    if self.instances[up].sheet == comp.n {
                        return Err(Fault::Recursion);
                    }
                    if up == 0 {
                        break;
                    }
                    up = self.instances[up].parent as usize;
                }
                if outer.depth + 1 >= DEPTH {
                    return Err(Fault::Depth);
                }
                if self.instance_count == INSTANCES {
                    return Err(Fault::Instances);
                }
                let inner = Instance { sheet: comp.n, depth: outer.depth + 1, parent: at as u8, comp: i as u16, base: raw as u16 };
                raw += self.sheet_nets[comp.n as usize] as usize;
                if raw > RAW {
                    return Err(Fault::Nets);
                }
                self.instances[self.instance_count] = inner;
                self.instance_count += 1;
                for (k, &port) in c.ports(comp.n).iter().enumerate() {
                    let outside = outer.base + self.local[WIRES + self.pin_base[i] as usize + k];
                    let inside = inner.base + self.local[WIRES + self.pin_base[port as usize] as usize];
                    join(&mut self.raw, outside as usize, inside as usize);
                }
            }
            at += 1;
        }
        let mut nets = 0u16;
        number(&mut self.raw[..raw], |_| {
            nets += 1;
            nets - 1
        });
        self.net_count = nets as usize;
        if self.net_count > NETS {
            self.net_count = 0;
            return Err(Fault::Nets);
        }
        Ok(())
    }

    fn flatten(&mut self, c: &Circuit) -> Result<(), Fault> {
        (self.pin_total, self.out_count, self.ram_len) = (0, 0, 0);
        self.net_width.fill(0);
        for at in 0..self.instance_count {
            let sheet = self.instances[at].sheet;
            for (i, comp) in c.on_sheet(sheet) {
                match comp.kind {
                    Kind::NetLabel | Kind::Sub | Kind::Text => continue,
                    // Ports of the simulated sheet itself act as switch and probe.
                    Kind::InPort | Kind::OutPort if at != 0 => continue,
                    _ => {}
                }
                let (pins, outs) = (comp.fixed_pin_count(), comp.fixed_outputs());
                if self.part_count == PARTS {
                    return Err(Fault::Parts);
                }
                if self.pin_total + pins > PINS {
                    return Err(Fault::Pins);
                }
                if self.out_count + outs > OUTS {
                    return Err(Fault::Outputs);
                }
                let mut part = Part {
                    kind: comp.kind,
                    w: comp.w,
                    n: comp.n,
                    flags: comp.flags,
                    instance: at as u8,
                    pins: pins as u8,
                    outs: outs as u8,
                    last: FRESH,
                    comp: i as u16,
                    pin: self.pin_total as u16,
                    out: self.out_count as u16,
                    delay: comp.delay,
                    data: comp.data,
                    state: Bits::ZERO,
                };
                match comp.kind {
                    Kind::Rom => part.data = c.rom_range(comp).start as u32,
                    Kind::Ram => {
                        part.data = self.ram_len as u32;
                        self.ram_len += 1 << comp.n.min(8);
                        if self.ram_len > RAM_WORDS {
                            return Err(Fault::Memory);
                        }
                    }
                    Kind::InPort => part.data = 0,
                    _ => {}
                }
                for k in 0..pins {
                    let pin = comp.fixed_pin(k);
                    let node = self.pin_base[i] as usize + k;
                    self.pins[self.pin_total + k] = match pin.tie {
                        _ if pin.out || get(&self.wired, node) => self.raw_net(at, WIRES + node),
                        Tie::None => OPEN,
                        Tie::Low => TIED_LOW,
                        Tie::High => TIED_HIGH,
                    };
                    if let Some(w) = self.net_width.get_mut(self.pins[self.pin_total + k] as usize) {
                        *w = (*w).max(pin.width);
                    }
                    if pin.out {
                        self.out_owner[self.out_count] = self.part_count as u16;
                        self.out_width[self.out_count] = pin.width;
                        self.out_count += 1;
                    }
                }
                self.pin_total += pins;
                self.parts[self.part_count] = part;
                self.part_count += 1;
            }
        }
        Ok(())
    }

    /// Reader and driver lists of every net (counting sort).
    fn index(&mut self) {
        self.reader_at.fill(0);
        self.driver_at.fill(0);
        for pass in 0..2 {
            for (p, part) in self.parts[..self.part_count].iter().enumerate() {
                let first_out = part.pins - part.outs;
                for k in 0..part.pins {
                    let net = self.pins[(part.pin + k as u16) as usize] as usize;
                    if net >= NETS {
                        continue;
                    }
                    let (at, list, item) = if k >= first_out {
                        (&mut self.driver_at, &mut self.drivers[..], part.out + (k - first_out) as u16)
                    } else {
                        (&mut self.reader_at, &mut self.readers[..], p as u16)
                    };
                    if pass == 0 {
                        at[net + 1] += 1;
                    } else {
                        // `at[net]` is the write position; it ends at the
                        // start of the next net and is shifted back below.
                        list[at[net] as usize] = item;
                        at[net] += 1;
                    }
                }
            }
            for at in [&mut self.reader_at, &mut self.driver_at] {
                if pass == 0 {
                    for i in 1..at.len() {
                        at[i] += at[i - 1];
                    }
                } else {
                    at.copy_within(0..NETS, 1);
                    at[0] = 0;
                }
            }
        }
    }

    // ------------------------------------------------------------- queries

    fn raw_net(&self, instance: usize, node: usize) -> u16 {
        let raw = self.instances[instance].base as usize + self.local[node] as usize;
        self.raw.get(raw).copied().unwrap_or(0)
    }

    /// The net of a design pin inside an instance.
    pub fn pin_net(&self, instance: usize, comp: usize, pin: usize) -> Option<u16> {
        self.ready.then(|| self.raw_net(instance, WIRES + self.pin_base[comp] as usize + pin))
    }
    pub fn wire_net(&self, instance: usize, wire: usize) -> Option<u16> {
        self.ready.then(|| self.raw_net(instance, wire))
    }
    /// Net number within the sheet; valid after `connect` even if the
    /// circuit cannot be simulated.
    pub fn local_net(&self, comp: usize, pin: usize) -> u16 {
        self.local[WIRES + self.pin_base[comp] as usize + pin]
    }
    /// Does anything touch this design pin?
    pub fn is_wired(&self, comp: usize, pin: usize) -> bool {
        get(&self.wired, self.pin_base[comp] as usize + pin)
    }
    /// Connectivity only, without building a simulation (used by the editor
    /// to check that a move neither breaks nor shorts anything).
    pub fn trace(&mut self, c: &Circuit) -> Result<(), Fault> {
        self.ready = false;
        self.connect(c)
    }
    pub fn design_pins(&self, c: &Circuit) -> usize {
        self.pin_base[COMPS - 1] as usize + if c.comps[COMPS - 1].is_some() { c.pin_count(&c.comps[COMPS - 1]) } else { 0 }
    }
    /// Net number within the sheet of a wire (see `local_net`).
    pub fn wire_node(&self, wire: usize) -> u16 {
        self.local[wire]
    }
    pub fn node_net(&self, design_pin: usize) -> u16 {
        self.local[WIRES + design_pin]
    }

    pub fn value(&self, net: u16) -> Bits {
        self.values[net as usize % NETS]
    }
    pub fn part_of(&self, instance: usize, comp: usize) -> Option<usize> {
        self.parts[..self.part_count].iter().position(|p| p.instance as usize == instance && p.comp as usize == comp)
    }
    /// The instance behind a Sub component.
    pub fn child(&self, instance: usize, comp: usize) -> Option<usize> {
        (1..self.instance_count).find(|&i| self.instances[i].parent as usize == instance && self.instances[i].comp as usize == comp)
    }
    pub fn pin_of(&self, part: usize, pin: usize) -> Option<u16> {
        let n = self.pins[self.parts[part].pin as usize + pin];
        ((n as usize) < NETS).then_some(n)
    }
    /// Parts that read a net (one entry per pin) and outputs that drive it.
    pub fn readers(&self, net: usize) -> &[u16] {
        &self.readers[self.reader_at[net] as usize..self.reader_at[net + 1] as usize]
    }
    pub fn drivers(&self, net: usize) -> &[u16] {
        &self.drivers[self.driver_at[net] as usize..self.driver_at[net + 1] as usize]
    }
    pub fn owner(&self, out: u16) -> usize {
        self.out_owner[out as usize] as usize
    }
    /// What one output drives right now.
    pub fn driven(&self, out: u16) -> Bits {
        self.out_value[out as usize]
    }
    pub fn pending(&self) -> usize {
        self.heap_len
    }
    /// Work space for static checks; valid only between `build` and `reset`.
    pub(crate) fn scratch(&mut self) -> (&mut [u16; OUTS], &mut [u16; OUTS]) {
        (&mut self.heap, &mut self.heap_at)
    }
    pub fn output_count(&self) -> usize {
        self.out_count
    }
    pub fn ram_word(&self, part: usize, i: usize) -> Bits {
        self.ram.get(self.parts[part].data as usize + i).copied().unwrap_or(Bits::X)
    }

    /// Report changes of exactly these nets to the observer.
    pub fn watch(&mut self, nets: impl Iterator<Item = u16>) {
        for f in &mut self.net_flags {
            *f &= !PROBED;
        }
        for n in nets {
            self.net_flags[n as usize % NETS] |= PROBED;
        }
    }

    // ---------------------------------------------------------- simulation

    /// Back to time 0 with the initial state of every part.
    pub fn reset(&mut self) {
        self.now = 0;
        self.delta = 0;
        self.halt = Halt::No;
        self.stats = Stats::default();
        self.heap_len = 0;
        self.heap_at.fill(0);
        self.touched.fill(0);
        self.changed.fill(u32::MAX);
        self.toggles.fill(0);
        self.epoch = 0;
        self.stamp.fill(0);
        if !self.ready {
            return;
        }
        for o in 0..self.out_count {
            self.out_value[o] = Bits::X.drive(self.out_width[o]);
        }
        for i in 0..self.part_count {
            let p = &mut self.parts[i];
            p.last = FRESH;
            p.state = if p.flags & kind::INIT_X != 0 { Bits::X } else { Bits::ZERO };
            if p.kind == Kind::Ram {
                let base = p.data as usize;
                let fill = p.state;
                self.ram[base..base + (1 << p.n.min(8))].fill(fill);
            }
        }
        for net in 0..self.net_count {
            self.net_flags[net] &= PROBED;
            self.values[net] = self.resolve(net);
        }
        for i in 0..self.part_count {
            self.evaluate(i);
        }
    }

    /// Set a switch, button or main-sheet input port.
    pub fn set_input(&mut self, part: usize, value: u16) {
        self.parts[part].data = value as u32;
        self.delta = 0;
        self.epoch = self.epoch.wrapping_add(1);
        self.evaluate(part);
    }

    /// Change a clock's half period; takes effect after its next edge.
    pub fn set_period(&mut self, part: usize, half: u32) {
        self.parts[part].data = half.max(1);
    }

    pub fn next_time(&self) -> Option<u64> {
        (self.heap_len > 0).then(|| self.out_time[self.heap[0] as usize])
    }

    /// When an output changes next, as far as is known now.
    pub fn pending_time(&self, out: u16) -> Option<u64> {
        (self.heap_at[out as usize] != 0).then(|| self.out_time[out as usize])
    }

    /// Simulate up to and including `until`, doing at most about `budget`
    /// evaluations (one delta is never split).
    pub fn run(&mut self, until: u64, budget: u32, observer: &mut impl Observer) -> Stop {
        let end = self.stats.evaluations + self.stats.events + budget as u64;
        loop {
            if !self.ready || self.halt != Halt::No {
                return Stop::Halted;
            }
            match self.next_time() {
                Some(t) if t <= until.min(MAX_TIME) => {
                    if self.stats.evaluations + self.stats.events >= end {
                        return Stop::Budget;
                    }
                    self.round(t, observer);
                }
                next => {
                    if until > MAX_TIME {
                        self.now = MAX_TIME;
                        if next.is_some() {
                            self.halt = Halt::Time;
                            return Stop::Halted;
                        }
                        return Stop::Reached;
                    }
                    self.now = self.now.max(until);
                    return Stop::Reached;
                }
            }
        }
    }

    /// One delta cycle at time `t`.
    fn round(&mut self, t: u64, observer: &mut impl Observer) {
        if t > self.now {
            self.now = t;
            self.delta = 0;
        }
        self.delta += 1;
        self.stats.deltas += 1;
        self.stats.queue_peak = self.stats.queue_peak.max(self.heap_len as u16);
        while self.next_time() == Some(t) {
            let o = self.heap[0] as usize;
            self.unqueue(0);
            self.out_value[o] = self.out_next[o];
            self.stats.events += 1;
            let p = self.parts[self.out_owner[o] as usize];
            if p.kind == Kind::Clock {
                self.epoch = self.epoch.wrapping_add(1);
                self.queue(o, Bits::bit(self.out_value[o].v & 1 == 0).drive(1), t + p.data.max(1) as u64);
            }
            let net = self.pins[(p.pin + (p.pins - p.outs) as u16 + (o as u16 - p.out)) as usize];
            set(&mut self.touched, net as usize);
        }
        let mut last = 0;
        for word in 0..self.touched.len() {
            let mut bits = core::mem::take(&mut self.touched[word]);
            while bits != 0 {
                let net = word * 32 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let value = self.resolve(net);
                if value == self.values[net] {
                    continue;
                }
                last = net as u16;
                self.values[net] = value;
                set(&mut self.changed, net);
                if self.stamp[net] != self.epoch {
                    self.stamp[net] = self.epoch;
                    self.toggles[net] = 0;
                }
                self.toggles[net] = self.toggles[net].saturating_add(1);
                if self.toggles[net] >= OSCILLATION {
                    self.net_flags[net] |= UNSTABLE;
                }
                if self.net_flags[net] & PROBED != 0 {
                    observer.change(t, net as u16, value);
                }
                for i in self.reader_at[net]..self.reader_at[net + 1] {
                    set(&mut self.dirty, self.readers[i as usize] as usize);
                }
            }
        }
        for word in 0..self.dirty.len() {
            let mut bits = core::mem::take(&mut self.dirty[word]);
            while bits != 0 {
                let part = word * 32 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                self.evaluate(part);
            }
        }
        if self.delta >= MAX_DELTA && self.next_time() == Some(t) {
            self.halt = Halt::Delta(last);
            self.net_flags[last as usize] |= UNSTABLE;
        }
    }

    /// Combine the drivers of a net; keeps its conflict flag current.
    fn resolve(&mut self, net: usize) -> Bits {
        let (from, to) = (self.driver_at[net] as usize, self.driver_at[net + 1] as usize);
        let (mut strong, mut weak, mut conflict) = (Bits::Z, Bits::Z, 0);
        for &o in &self.drivers[from..to] {
            let v = self.out_value[o as usize];
            if matches!(self.parts[self.out_owner[o as usize] as usize].kind, Kind::PullUp | Kind::PullDown) {
                weak = weak.resolve(v).0;
            } else {
                let (r, c) = strong.resolve(v);
                strong = r;
                conflict |= c;
            }
        }
        if (conflict != 0) != (self.net_flags[net] & CONFLICT != 0) {
            // Shown even when the value stays the same.
            set(&mut self.changed, net);
        }
        if conflict != 0 {
            if self.net_flags[net] & CONFLICT == 0 {
                self.stats.conflicts += 1;
            }
            self.net_flags[net] |= CONFLICT;
        } else {
            self.net_flags[net] &= !CONFLICT;
        }
        strong.pulled(weak)
    }

    /// The value part `p` sees on input `i`: Z becomes X.
    fn sample(&self, p: &Part, i: usize) -> Bits {
        match self.pins[p.pin as usize + i] {
            OPEN => Bits::X,
            TIED_LOW => Bits::ZERO,
            TIED_HIGH => Bits::known(1),
            net => self.values[net as usize].input(),
        }
    }

    fn edge(p: &mut Part, clk: Bits) -> Edge {
        let mut now = match clk.char() {
            b'0' => 0,
            b'1' => 1,
            _ => 2,
        };
        if p.flags & kind::FALLING != 0 && now < 2 {
            now = 1 - now;
        }
        if p.last == FRESH {
            // The first known level after reset is not an edge.
            if now < 2 {
                p.last = now;
            }
            return Edge::No;
        }
        let was = core::mem::replace(&mut p.last, now);
        match (was, now) {
            (0, 1) => Edge::Yes,
            (0, 2) | (2, 1) => Edge::Maybe,
            _ => Edge::No,
        }
    }

    fn evaluate(&mut self, index: usize) {
        self.stats.evaluations += 1;
        let mut p = self.parts[index];
        let w = p.w;
        let a = if p.pins > p.outs { self.sample(&p, 0) } else { Bits::X };
        let b = if p.pins - p.outs > 1 { self.sample(&p, 1) } else { Bits::X };
        let many = 1usize << (p.n & 7);
        match p.kind {
            Kind::Switch | Kind::Button | Kind::Const | Kind::InPort => self.put(&p, 0, Bits::known(p.data as u16)),
            Kind::Power | Kind::PullUp => self.put(&p, 0, Bits::known(0xffff)),
            Kind::Ground | Kind::PullDown => self.put(&p, 0, Bits::ZERO),
            // Later edges are queued when one takes effect.
            Kind::Clock => self.put(&p, 0, Bits::bit(p.flags & kind::ALT != 0)),
            Kind::Buffer => self.put(&p, 0, a),
            Kind::Not => self.put(&p, 0, a.not()),
            Kind::And | Kind::Nand | Kind::Or | Kind::Nor | Kind::Xor | Kind::Xnor => {
                let mut r = a;
                for i in 1..p.n as usize {
                    let x = self.sample(&p, i);
                    r = match p.kind {
                        Kind::And | Kind::Nand => r.and(x),
                        Kind::Or | Kind::Nor => r.or(x),
                        _ => r.xor(x),
                    };
                }
                self.put(&p, 0, if matches!(p.kind, Kind::Nand | Kind::Nor | Kind::Xnor) { r.not() } else { r });
            }
            Kind::Tri => {
                let y = match b.char() {
                    b'1' => a,
                    b'0' => Bits::Z,
                    _ => Bits::X,
                };
                self.put(&p, 0, y);
            }
            Kind::Mux => {
                let s = self.sample(&p, many);
                let y = (0..many).filter(|&i| could_be(s, i, p.n)).map(|i| self.sample(&p, i)).reduce(Bits::merge);
                self.put(&p, 0, y.unwrap_or(Bits::X));
            }
            Kind::Demux | Kind::Decoder => {
                // Demux: D, S. Decoder: A, EN.
                let (s, d) = if p.kind == Kind::Demux { (b, a) } else { (a, b) };
                for i in 0..many {
                    let y = match could_be(s, i, p.n) {
                        false => Bits::ZERO,
                        true if s.is_known(p.n) => d,
                        true => d.merge(Bits::ZERO),
                    };
                    self.put(&p, i, y);
                }
            }
            Kind::Encoder => {
                let (mut code, mut valid) = (Bits::ZERO, Bits::ZERO);
                for i in 0..many {
                    let x = self.sample(&p, i).lane(0);
                    code = when(x, Bits::known(i as u16), code);
                    valid = when(x, Bits::known(1), valid);
                }
                self.put(&p, 0, code);
                self.put(&p, 1, valid);
            }
            Kind::HalfAdder => {
                self.put(&p, 0, a.xor(b));
                self.put(&p, 1, a.and(b));
            }
            Kind::FullAdder | Kind::Adder => {
                let (s, carry) = Bits::add(a, b, self.sample(&p, 2), w);
                self.put(&p, 0, s);
                self.put(&p, 1, carry);
            }
            Kind::Comparator => {
                // From the top: the first certain difference decides.
                let (mut gt, mut lt) = (Bits::ZERO, Bits::ZERO);
                for i in 0..w {
                    let (x, y) = (a.lane(i), b.lane(i));
                    let differ = x.xor(y).trim(1);
                    gt = when(differ, x, gt);
                    lt = when(differ, y, lt);
                }
                self.put(&p, 0, gt);
                self.put(&p, 1, Self::is_zero(a.xor(b), w));
                self.put(&p, 2, lt);
            }
            Kind::Splitter => {
                let each = w / p.n.max(1);
                for i in 0..p.n {
                    self.put(&p, i as usize, a.shr(i * each));
                }
            }
            Kind::Joiner => {
                let each = w / p.n.max(1);
                let y = (0..p.n).fold(Bits::ZERO, |y, i| y.join(self.sample(&p, i as usize).trim(each).shl(i * each)));
                self.put(&p, 0, y);
            }
            Kind::Rom => {
                let base = p.data as usize;
                let size = 1usize << p.n.min(8);
                let y = if a.is_known(p.n) {
                    Bits::known(self.rom[(base + (a.v & mask(p.n)) as usize).min(WORDS - 1)])
                } else {
                    let words = (0..size).filter(|&i| could_be(a, i, p.n));
                    words.map(|i| Bits::known(self.rom[(base + i).min(WORDS - 1)])).reduce(Bits::merge).unwrap_or(Bits::X)
                };
                self.put(&p, 0, y);
            }
            Kind::Alu => {
                let (y, carry) = Self::alu(a, b, self.sample(&p, 2), w);
                self.put(&p, 0, y);
                self.put(&p, 1, Self::is_zero(y, w));
                self.put(&p, 2, carry);
            }
            Kind::SrLatch | Kind::DLatch => {
                // The initial state holds until both inputs were known once.
                if a.is_known(1) && b.is_known(1) {
                    p.last = 0;
                }
                let both = p.kind == Kind::SrLatch && a.char() == b'1' && b.char() == b'1';
                if p.last != FRESH {
                    p.state = match (p.kind, a.char(), b.char()) {
                        (Kind::DLatch, ..) => when(b, a, p.state),
                        (_, _, b'0') => when(a, Bits::known(1), p.state),
                        (_, b'0', _) => when(b, Bits::ZERO, p.state),
                        // Set and reset together (or possibly together).
                        _ => Bits::X,
                    }
                    .trim(1);
                }
                let q = p.state;
                self.put(&p, 0, if both { Bits::ZERO } else { q });
                self.put(&p, 1, if both { Bits::ZERO } else { q.not() });
            }
            Kind::Ram => self.memory(&mut p, a, b),
            Kind::Dff | Kind::Tff | Kind::Jkff | Kind::Register | Kind::ShiftReg | Kind::Counter | Kind::ProgCounter => {
                self.clocked(&mut p, a, b)
            }
            Kind::None
            | Kind::Led
            | Kind::Probe
            | Kind::SevenSeg
            | Kind::HexDisplay
            | Kind::BinDisplay
            | Kind::NetLabel
            | Kind::OutPort
            | Kind::Sub
            | Kind::Text => {}
        }
        self.parts[index].state = p.state;
        self.parts[index].last = p.last;
    }

    fn clocked(&mut self, p: &mut Part, a: Bits, b: Bits) {
        let q = p.state;
        let one = Bits::known(1);
        let pin = |s: &Self, i| s.sample(p, i);
        let (clk, en, rst) = match p.kind {
            Kind::Counter => (a, b, pin(self, 2)),
            Kind::Jkff => (b, one, pin(self, 3)),
            Kind::ProgCounter => (pin(self, 2), pin(self, 3), pin(self, 4)),
            _ => (b, pin(self, 2), pin(self, 3)),
        };
        let edge = Self::edge(p, clk);
        if edge != Edge::No {
            let next = match p.kind {
                Kind::Dff | Kind::Register => a,
                Kind::Tff => when(a, q.not(), q),
                Kind::Jkff => {
                    let k = self.sample(p, 2);
                    when(a, when(k, q.not(), one), when(k, Bits::ZERO, q))
                }
                Kind::ShiftReg => q.shl(1).join(a.trim(1)),
                Kind::Counter => Bits::add(q, Bits::ZERO, one, p.w).0,
                _ => when(b, a, Bits::add(q, Bits::ZERO, one, p.w).0),
            };
            let next = when(en, next, q);
            p.state = if edge == Edge::Yes { next } else { next.merge(q) };
        }
        p.state = when(rst, Bits::ZERO, p.state).trim(p.w);
        let q = p.state;
        self.put(p, 0, q);
        match p.kind {
            Kind::Dff | Kind::Tff | Kind::Jkff => self.put(p, 1, q.not()),
            Kind::ShiftReg => self.put(p, 1, q.shr(p.w - 1)),
            // Terminal count: every stage at 1 while enabled.
            Kind::Counter => self.put(p, 1, Self::is_zero(q.not(), p.w).and(en)),
            _ => {}
        }
    }

    fn memory(&mut self, p: &mut Part, addr: Bits, data: Bits) {
        let (we, clk) = (self.sample(p, 2), self.sample(p, 3));
        let base = p.data as usize;
        let size = 1usize << p.n.min(8);
        let edge = Self::edge(p, clk);
        if edge != Edge::No && we.char() != b'0' {
            let certain = edge == Edge::Yes && we.char() == b'1' && addr.is_known(p.n);
            for i in (0..size).filter(|&i| could_be(addr, i, p.n)) {
                let cell = &mut self.ram[base + i];
                *cell = if certain { data } else { data.merge(*cell) }.trim(p.w);
            }
        }
        let q = (0..size).filter(|&i| could_be(addr, i, p.n)).map(|i| self.ram[base + i]).reduce(Bits::merge);
        self.put(p, 0, q.unwrap_or(Bits::X));
    }

    /// 1 if every lane is 0, 0 if any is 1, X otherwise.
    fn is_zero(x: Bits, w: u8) -> Bits {
        let m = mask(w);
        if x.v & m != 0 {
            Bits::ZERO
        } else if x.u & m != 0 {
            Bits::X
        } else {
            Bits::known(1)
        }
    }

    /// 0 A+B, 1 A-B, 2 AND, 3 OR, 4 XOR, 5 NOT A, 6 A<<1, 7 A>>1.
    fn alu(a: Bits, b: Bits, op: Bits, w: u8) -> (Bits, Bits) {
        if !op.is_known(3) {
            return (Bits::X, Bits::X);
        }
        let a = a.trim(w);
        let (y, carry) = match op.v & 7 {
            0 => Bits::add(a, b, Bits::ZERO, w),
            // Carry 1 means "no borrow": A >= B.
            1 => Bits::add(a, b.not(), Bits::known(1), w),
            2 => (a.and(b), Bits::ZERO),
            3 => (a.or(b), Bits::ZERO),
            4 => (a.xor(b), Bits::ZERO),
            5 => (a.not(), Bits::ZERO),
            6 => (a.shl(1), a.lane(w - 1)),
            _ => (a.shr(1), a.lane(0)),
        };
        (y.trim(w), carry.trim(1))
    }

    // --------------------------------------------------------------- queue

    /// Inertial delay: a new result replaces the pending one; a result equal
    /// to the present output cancels it.
    fn put(&mut self, p: &Part, k: usize, value: Bits) {
        let o = p.out as usize + k;
        let value = value.drive(self.out_width[o]);
        let at = self.heap_at[o] as usize;
        if at != 0 {
            if self.out_next[o] == value {
                return;
            }
            self.unqueue(at - 1);
        }
        if value != self.out_value[o] {
            self.queue(o, value, self.now + p.delay as u64);
        }
    }

    fn before(&self, a: u16, b: u16) -> bool {
        (self.out_time[a as usize], a) < (self.out_time[b as usize], b)
    }
    fn place(&mut self, at: usize, o: u16) {
        self.heap[at] = o;
        self.heap_at[o as usize] = at as u16 + 1;
    }

    fn queue(&mut self, o: usize, value: Bits, time: u64) {
        self.out_next[o] = value;
        self.out_time[o] = time;
        let at = self.heap_len;
        self.heap_len += 1;
        self.sift(at, o as u16);
    }

    /// Put `o` where it belongs, starting from the hole at `at`.
    fn sift(&mut self, mut at: usize, o: u16) {
        while at > 0 && self.before(o, self.heap[(at - 1) / 2]) {
            self.place(at, self.heap[(at - 1) / 2]);
            at = (at - 1) / 2;
        }
        loop {
            let mut child = 2 * at + 1;
            if child >= self.heap_len {
                break;
            }
            if child + 1 < self.heap_len && self.before(self.heap[child + 1], self.heap[child]) {
                child += 1;
            }
            if !self.before(self.heap[child], o) {
                break;
            }
            self.place(at, self.heap[child]);
            at = child;
        }
        self.place(at, o);
    }

    fn unqueue(&mut self, at: usize) {
        self.heap_at[self.heap[at] as usize] = 0;
        self.heap_len -= 1;
        if at != self.heap_len {
            let moved = self.heap[self.heap_len];
            self.sift(at, moved);
        }
    }
}

impl Default for Sim {
    fn default() -> Self {
        Self::new()
    }
}

/// Is this an input pin the simulator treats as open?
pub fn open_input(sim: &Sim, c: &Circuit, comp: usize, pin: usize) -> bool {
    let k: &Comp = &c.comps[comp];
    let p = c.pin(k, pin);
    !p.out && p.tie == Tie::None && !sim.is_wired(comp, pin)
}
