//! Circuits at the limits, for performance and responsiveness tests.
use littlecircuit_engine::circuit::{COMPS, Circuit, Point, WIRES, Wire};
use littlecircuit_engine::{Comp, Kind};

struct Sheet {
    c: Box<Circuit>,
    comps: usize,
    wires: usize,
}

impl Sheet {
    fn new(title: &str) -> Self {
        let mut c = Box::new(Circuit::new());
        c.title[..title.len()].copy_from_slice(title.as_bytes());
        c.speed = 8;
        Self { c, comps: 0, wires: 0 }
    }
    fn part(&mut self, k: Comp) -> Comp {
        self.c.comps[self.comps] = k;
        self.comps += 1;
        k
    }
    fn wire(&mut self, points: &[Point]) {
        for p in points.windows(2) {
            self.c.wires[self.wires] = Wire::new(0, p[0], p[1]).expect("straight wire");
            self.wires += 1;
        }
    }
}

fn at(kind: Kind, x: u8, y: u8) -> Comp {
    Comp { x, y, ..kind.defaults() }
}

/// The largest sheet: a clock that drives 255 inverters at the full rate.
fn full() -> Box<Circuit> {
    let mut s = Sheet::new("Stress 256 parts");
    let clock = s.part(Comp { data: 20, ..at(Kind::Clock, 2, 2) });
    let mut last = s.c.pin_at(&clock, 0);
    for i in 0..(COMPS - 1) as u8 {
        let (column, row) = (i / 56, i % 56);
        let gate = s.part(at(Kind::Not, 16 + column * 40, 4 + row * 4));
        let (a, y) = (s.c.pin_at(&gate, 0), s.c.pin_at(&gate, 1));
        if row == 0 {
            // Along the top to the next column.
            let top = (a.0 - 2, 1);
            let from = if column == 0 { (last.0, 1) } else { (a.0 - 42, 1) };
            if column == 0 {
                s.wire(&[last, from]);
            }
            s.wire(&[from, top, (top.0, a.1)]);
        } else {
            s.wire(&[(a.0 - 2, last.1), (a.0 - 2, a.1)]);
        }
        s.wire(&[(a.0 - 2, a.1), a]);
        // A tail on the output, as long as there are wires left.
        s.wire(&[y, (y.0 + 4, y.1)]);
        if s.wires < WIRES - 300 {
            s.wire(&[(y.0 + 4, y.1), (y.0 + 8, y.1)]);
        }
        last = a;
    }
    s.c
}

/// An inverter that drives itself.
fn ring(delay: u16) -> Box<Circuit> {
    let mut s = Sheet::new(if delay == 0 { "Loop without delay" } else { "Ring oscillator" });
    let reset = s.part(at(Kind::Switch, 4, 10));
    let gate = s.part(Comp { delay, ..at(Kind::Nand, 20, 10) });
    let (q, a, b, y) = (s.c.pin_at(&reset, 0), s.c.pin_at(&gate, 0), s.c.pin_at(&gate, 1), s.c.pin_at(&gate, 2));
    s.wire(&[q, (12, q.1)]);
    if q.1 != a.1 {
        s.wire(&[(12, q.1), (12, a.1)]);
    }
    s.wire(&[(12, a.1), a]);
    s.wire(&[y, (y.0 + 2, y.1), (y.0 + 2, 20), (b.0 - 2, 20), (b.0 - 2, b.1), b]);
    s.c
}

pub fn all() -> Vec<(&'static str, Box<Circuit>)> {
    vec![("STRESS", full()), ("RING", ring(1)), ("LOOP", ring(0))]
}
