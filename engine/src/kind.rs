//! The component library: kinds, parameters and pins.
use crate::circuit::{Comp, SHEETS, WORDS};

/// Stored in project files: numbers are permanent, never reuse one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Kind {
    #[default]
    None = 0,
    // Sources
    Switch = 1,
    Button = 2,
    Const = 3,
    Clock = 4,
    Power = 5,
    Ground = 6,
    PullUp = 7,
    PullDown = 8,
    // Displays
    Led = 10,
    Probe = 11,
    SevenSeg = 12,
    HexDisplay = 13,
    BinDisplay = 14,
    // Gates
    Not = 20,
    Buffer = 21,
    And = 22,
    Nand = 23,
    Or = 24,
    Nor = 25,
    Xor = 26,
    Xnor = 27,
    Tri = 28,
    // Combinational blocks
    Mux = 30,
    Demux = 31,
    Encoder = 32,
    Decoder = 33,
    HalfAdder = 34,
    FullAdder = 35,
    Adder = 36,
    Comparator = 37,
    Splitter = 38,
    Joiner = 39,
    // Sequential
    SrLatch = 40,
    DLatch = 41,
    Dff = 42,
    Jkff = 43,
    Tff = 44,
    Register = 45,
    ShiftReg = 46,
    Counter = 47,
    ProgCounter = 48,
    // Memory and arithmetic
    Rom = 50,
    Ram = 51,
    Alu = 52,
    // Structure
    NetLabel = 60,
    InPort = 61,
    OutPort = 62,
    Sub = 63,
    Text = 64,
}

use Kind::*;

/// Every placeable kind, in palette order.
pub const ALL: [Kind; 49] = [
    Switch, Button, Const, Clock, Power, Ground, PullUp, PullDown, Led, Probe, SevenSeg, HexDisplay, BinDisplay, Not, Buffer, And,
    Nand, Or, Nor, Xor, Xnor, Tri, Mux, Demux, Encoder, Decoder, HalfAdder, FullAdder, Adder, Comparator, Splitter, Joiner, SrLatch,
    DLatch, Dff, Jkff, Tff, Register, ShiftReg, Counter, ProgCounter, Rom, Ram, Alu, NetLabel, InPort, OutPort, Sub, Text,
];

/// What an unwired input reads. Only pins documented as optional have a tie;
/// any other unwired input floats (Z, read as X).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tie {
    None,
    Low,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pin {
    /// Cell position in the unrotated body.
    pub x: i8,
    pub y: i8,
    pub out: bool,
    /// Bits; 0 = takes the width of its net (net labels).
    pub width: u8,
    pub tie: Tie,
    pub name: &'static str,
}

/// `Comp::flags` bits.
pub const INIT_X: u8 = 1;
pub const FALLING: u8 = 2;
/// Displays: binary instead of hex. Clock: starts high.
pub const ALT: u8 = 4;

const NUM: [&str; 16] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15"];
const SEG: [&str; 7] = ["a", "b", "c", "d", "e", "f", "g"];

const fn input(name: &'static str, y: i8, width: u8) -> Pin {
    Pin { x: 0, y, out: false, width, tie: Tie::None, name }
}
const fn tied(name: &'static str, y: i8, tie: Tie) -> Pin {
    Pin { x: 0, y, out: false, width: 1, tie, name }
}
const fn output(name: &'static str, x: i8, y: i8, width: u8) -> Pin {
    Pin { x, y, out: true, width, tie: Tie::None, name }
}

impl Kind {
    pub fn from_u8(n: u8) -> Option<Self> {
        ALL.iter().copied().find(|&k| k as u8 == n)
    }

    pub const fn name(self) -> &'static str {
        match self {
            None => "",
            Switch => "SWITCH",
            Button => "BUTTON",
            Const => "CONST",
            Clock => "CLOCK",
            Power => "POWER",
            Ground => "GROUND",
            PullUp => "PULLUP",
            PullDown => "PULLDN",
            Led => "LED",
            Probe => "PROBE",
            SevenSeg => "SEG7",
            HexDisplay => "HEX",
            BinDisplay => "BIN",
            Not => "NOT",
            Buffer => "BUFFER",
            And => "AND",
            Nand => "NAND",
            Or => "OR",
            Nor => "NOR",
            Xor => "XOR",
            Xnor => "XNOR",
            Tri => "TRI",
            Mux => "MUX",
            Demux => "DEMUX",
            Encoder => "ENC",
            Decoder => "DEC",
            HalfAdder => "HA",
            FullAdder => "FA",
            Adder => "ADDER",
            Comparator => "CMP",
            Splitter => "SPLIT",
            Joiner => "JOIN",
            SrLatch => "SR",
            DLatch => "DLATCH",
            Dff => "DFF",
            Jkff => "JKFF",
            Tff => "TFF",
            Register => "REG",
            ShiftReg => "SHIFT",
            Counter => "COUNT",
            ProgCounter => "PC",
            Rom => "ROM",
            Ram => "RAM",
            Alu => "ALU",
            NetLabel => "LABEL",
            InPort => "IN",
            OutPort => "OUT",
            Sub => "SUB",
            Text => "TEXT",
        }
    }

    /// AND, NAND, OR, NOR, XOR, XNOR: a settable number of inputs.
    pub const fn is_gate(self) -> bool {
        matches!(self, And | Nand | Or | Nor | Xor | Xnor)
    }
    /// Holds state; ends a combinational path.
    pub const fn is_sequential(self) -> bool {
        matches!(self, SrLatch | DLatch | Dff | Jkff | Tff | Register | ShiftReg | Counter | ProgCounter | Ram)
    }
    /// Has a CLK edge input, so `FALLING` applies.
    pub const fn is_clocked(self) -> bool {
        matches!(self, Dff | Jkff | Tff | Register | ShiftReg | Counter | ProgCounter | Ram)
    }
    /// Operated by the user while running.
    pub const fn is_input(self) -> bool {
        matches!(self, Switch | Button)
    }
    pub const fn is_display(self) -> bool {
        matches!(self, Led | Probe | SevenSeg | HexDisplay | BinDisplay)
    }
    /// Has a settable data width (1, 4, 8 or 16 bits).
    pub const fn has_width(self) -> bool {
        self.is_gate()
            || matches!(
                self,
                Switch | Const | PullUp | PullDown | Probe | BinDisplay | Not | Buffer | Tri | Mux | Demux | Adder | Comparator
                    | Splitter | Joiner | Register | ShiftReg | Counter | ProgCounter | Rom | Ram | Alu | InPort | OutPort
            )
    }
    /// Has a propagation delay.
    pub const fn has_delay(self) -> bool {
        self as u8 >= 20 && (self as u8) < 60 && !matches!(self, Splitter | Joiner)
    }
    /// Range of the parameter `n`, or (0, 0) if the kind has none.
    pub const fn n_range(self) -> (u8, u8) {
        match self {
            And | Nand | Or | Nor | Xor | Xnor => (2, 8),
            Mux | Demux | Encoder | Decoder => (1, 3),
            Splitter | Joiner => (2, 16),
            Rom | Ram => (1, 8),
            Sub => (1, SHEETS as u8 - 1),
            _ => (0, 0),
        }
    }

    /// A new component with working defaults.
    pub fn defaults(self) -> Comp {
        let mut c = Comp { kind: self, w: 1, ..Comp::EMPTY };
        match self {
            Mux | Demux | Encoder | Decoder | Sub => c.n = 1,
            Splitter | Joiner => (c.w, c.n) = (4, 4),
            Adder | Comparator | Register | ShiftReg | Counter | ProgCounter | Alu => c.w = 4,
            BinDisplay => (c.w, c.flags) = (4, ALT),
            // No words yet: placing it finds room.
            Rom => (c.w, c.n, c.data) = (8, 4, WORDS as u32),
            Ram => (c.w, c.n) = (4, 4),
            Clock => c.data = 500,
            _ if self.is_gate() => c.n = 2,
            _ => {}
        }
        c.delay = if self.has_delay() { 10 } else { 0 };
        c
    }
}

impl Comp {
    /// Fix parameters outside the documented ranges. Returns true if changed.
    pub fn sanitize(&mut self) -> bool {
        let before = *self;
        let (lo, hi) = self.kind.n_range();
        self.n = self.n.clamp(lo, hi);
        self.w = match self.w {
            _ if !self.kind.has_width() => 1,
            0..4 => 1,
            4..8 => 4,
            8..16 => 8,
            _ => 16,
        };
        if matches!(self.kind, Splitter | Joiner) {
            self.w = self.w.max(4);
            self.n = (1 << self.n.ilog2()).min(self.w);
        }
        if !self.kind.has_delay() {
            self.delay = 0;
        }
        self.orient &= 7;
        self.flags &= 7;
        if self.kind == Clock {
            self.data = self.data.clamp(1, 1_000_000_000);
        }
        let mut end = false;
        for b in &mut self.label {
            end |= *b == 0;
            if end {
                *b = 0;
            } else if !(0x21..0x7f).contains(b) {
                *b = b'_';
            }
        }
        before != *self
    }

    /// Pins of every kind except `Sub` (see `Circuit::pin_count`).
    pub fn fixed_pin_count(&self) -> usize {
        let n = self.n as usize;
        match self.kind {
            Switch | Button | Const | Clock | Power | Ground | PullUp | PullDown | Led | Probe | HexDisplay | BinDisplay | NetLabel
            | InPort | OutPort => 1,
            Not | Buffer | Rom => 2,
            Tri => 3,
            HalfAdder | SrLatch | DLatch => 4,
            FullAdder | Adder | Comparator | Register | Counter | Ram => 5,
            Dff | Jkff | Tff | ShiftReg | ProgCounter | Alu => 6,
            SevenSeg => 7,
            And | Nand | Or | Nor | Xor | Xnor | Splitter | Joiner => n + 1,
            Mux | Demux | Encoder | Decoder => (1 << n) + 2,
            None | Sub | Text => 0,
        }
    }

    /// Pin `i`; inputs come first, then outputs.
    pub fn fixed_pin(&self, i: usize) -> Pin {
        let (w, n) = (self.w, self.n);
        let many = 1usize << (n & 7);
        let k = i as i8;
        let pick = |list: &[Pin]| list[i.min(list.len() - 1)];
        let num = |i: usize| NUM[i & 15];
        const CLK: &str = "CLK";
        match self.kind {
            Switch | Const => output("Q", 2, 1, w),
            Button | Clock => output("Q", 2, 1, 1),
            Power => output("1", 1, 2, 1),
            Ground => output("0", 1, 0, 1),
            PullUp => output("1", 1, 2, w),
            PullDown => output("0", 1, 0, w),
            Led => input("A", 1, 1),
            Probe | BinDisplay | OutPort => input("A", 1, w),
            HexDisplay => input("A", 1, 4),
            NetLabel => input("A", 1, 0),
            InPort => output("Q", 3, 1, w),
            SevenSeg => input(SEG[i.min(6)], 1 + k, 1),
            Not | Buffer => pick(&[input("A", 1, w), output("Y", 4, 1, w)]),
            Tri => pick(&[input("A", 1, w), Pin { x: 2, ..input("EN", 2, 1) }, output("Y", 4, 1, w)]),
            And | Nand | Or | Nor | Xor | Xnor => match i < n as usize {
                true => input(num(i), if n == 2 { 2 * k } else { k }, w),
                false => output("Y", 4, if n == 2 { 1 } else { (n as i8 - 1) / 2 }, w),
            },
            Mux => match i {
                _ if i < many => input(num(i), 1 + k, w),
                _ if i == many => input("S", 1 + k, n),
                _ => output("Y", 5, 1, w),
            },
            Demux => match i {
                0 => input("D", 1, w),
                1 => input("S", 2, n),
                _ => output(num(i - 2), 5, k - 1, w),
            },
            Encoder => match i {
                _ if i < many => input(num(i), 1 + k, 1),
                _ if i == many => output("A", 5, 1, n),
                _ => output("V", 5, 2, 1),
            },
            Decoder => match i {
                0 => input("A", 1, n),
                1 => tied("EN", 2, Tie::High),
                _ => output(num(i - 2), 5, k - 1, 1),
            },
            HalfAdder => pick(&[input("A", 1, 1), input("B", 2, 1), output("S", 5, 1, 1), output("C", 5, 2, 1)]),
            FullAdder => {
                pick(&[input("A", 1, 1), input("B", 2, 1), input("CI", 3, 1), output("S", 5, 1, 1), output("CO", 5, 2, 1)])
            }
            Adder => pick(&[input("A", 1, w), input("B", 2, w), tied("CI", 3, Tie::Low), output("S", 5, 1, w), output("CO", 5, 2, 1)]),
            Comparator => pick(&[input("A", 1, w), input("B", 2, w), output("GT", 5, 1, 1), output("EQ", 5, 2, 1), output("LT", 5, 3, 1)]),
            Splitter => match i {
                0 => input("", 1, w),
                _ => output(num(i - 1), 3, k, w / n.max(1)),
            },
            Joiner => match i < n as usize {
                true => input(num(i), 1 + k, w / n.max(1)),
                false => output("", 3, 1, w),
            },
            SrLatch => pick(&[input("S", 1, 1), input("R", 2, 1), output("Q", 5, 1, 1), output("Q'", 5, 2, 1)]),
            DLatch => pick(&[input("D", 1, 1), input("E", 2, 1), output("Q", 5, 1, 1), output("Q'", 5, 2, 1)]),
            Dff | Tff => pick(&[
                input(if matches!(self.kind, Dff) { "D" } else { "T" }, 1, 1),
                input(CLK, 2, 1),
                tied("EN", 3, Tie::High),
                tied("RST", 4, Tie::Low),
                output("Q", 6, 1, 1),
                output("Q'", 6, 2, 1),
            ]),
            Jkff => pick(&[
                input("J", 1, 1),
                input(CLK, 2, 1),
                input("K", 3, 1),
                tied("RST", 4, Tie::Low),
                output("Q", 6, 1, 1),
                output("Q'", 6, 2, 1),
            ]),
            Register => {
                pick(&[input("D", 1, w), input(CLK, 2, 1), tied("EN", 3, Tie::High), tied("RST", 4, Tie::Low), output("Q", 6, 1, w)])
            }
            ShiftReg => pick(&[
                input("SI", 1, 1),
                input(CLK, 2, 1),
                tied("EN", 3, Tie::High),
                tied("RST", 4, Tie::Low),
                output("Q", 6, 1, w),
                output("SO", 6, 2, 1),
            ]),
            Counter => {
                pick(&[input(CLK, 1, 1), tied("EN", 2, Tie::High), tied("RST", 3, Tie::Low), output("Q", 6, 1, w), output("CO", 6, 2, 1)])
            }
            ProgCounter => pick(&[
                input("D", 1, w),
                tied("LD", 2, Tie::Low),
                input(CLK, 3, 1),
                tied("EN", 4, Tie::High),
                tied("RST", 5, Tie::Low),
                output("Q", 6, 1, w),
            ]),
            Rom => pick(&[input("A", 1, n), output("D", 6, 1, w)]),
            Ram => pick(&[input("A", 1, n), input("D", 2, w), input("WE", 3, 1), input(CLK, 4, 1), output("Q", 6, 1, w)]),
            Alu => pick(&[
                input("A", 1, w),
                input("B", 2, w),
                input("OP", 3, 3),
                output("Y", 6, 1, w),
                output("Z", 6, 2, 1),
                output("C", 6, 3, 1),
            ]),
            None | Sub | Text => input("", 0, 0),
        }
    }

    /// Number of outputs (they follow the inputs).
    pub fn fixed_outputs(&self) -> usize {
        (0..self.fixed_pin_count()).rev().take_while(|&i| self.fixed_pin(i).out).count()
    }

    /// Body size in cells before rotation. `Sub` is sized by the circuit.
    pub fn fixed_size(&self) -> (i8, i8) {
        match self.kind {
            None => (0, 0),
            Switch | Const | Button | Clock | Power | Ground | PullUp | PullDown | Led => (2, 2),
            Probe | NetLabel | Not | Buffer | Tri => (4, 2),
            BinDisplay if self.w > 8 => (12, 2),
            BinDisplay if self.w > 4 => (7, 2),
            BinDisplay => (4, 2),
            HexDisplay => (4, 4),
            SevenSeg => (6, 8),
            InPort | OutPort => (3, 2),
            And | Nand | Or | Nor | Xor | Xnor => (4, (self.n as i8 - 1).max(2)),
            Mux | Demux | Encoder | Decoder => (5, (1i8 << (self.n & 3)) + 2),
            HalfAdder | SrLatch | DLatch => (5, 3),
            FullAdder | Adder | Comparator => (5, 4),
            Splitter | Joiner => (3, self.n as i8 + 1),
            Dff | Jkff | Tff | Register | ShiftReg | Ram => (6, 5),
            Counter | Alu => (6, 4),
            ProgCounter => (6, 6),
            Rom => (6, 3),
            Sub => (6, 2),
            Text => (6, 1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_are_consistent() {
        for &k in &ALL {
            assert_eq!(Kind::from_u8(k as u8), Some(k));
            let (lo, hi) = k.n_range();
            for n in lo..=hi {
                for w in [1, 4, 8, 16] {
                    let mut c = Comp { n, w, ..k.defaults() };
                    c.sanitize();
                    let (bw, bh) = c.fixed_size();
                    let mut outputs = false;
                    for i in 0..c.fixed_pin_count() {
                        let p = c.fixed_pin(i);
                        assert!(!outputs || p.out, "{k:?}: input after output");
                        outputs |= p.out;
                        assert!((0..=bw).contains(&p.x) && (0..=bh).contains(&p.y), "{k:?} n{n}: pin {i} outside");
                        assert!(p.width <= 16 && (p.width > 0 || k == NetLabel), "{k:?}");
                        for j in 0..i {
                            let q = c.fixed_pin(j);
                            assert!((q.x, q.y) != (p.x, p.y), "{k:?} n{n}: pins {i} and {j} overlap");
                        }
                    }
                }
            }
        }
    }
}
