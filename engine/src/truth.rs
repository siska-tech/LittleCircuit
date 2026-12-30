//! Truth tables of combinational circuits, and simplified expressions.
use crate::circuit::Circuit;
use crate::kind::Kind;
use crate::logic::Bits;
use crate::sim::Sim;

pub const INPUTS: usize = 8;
pub const OUTPUTS: usize = 16;
/// Inputs of the simplifier.
pub const SOLVE: usize = 6;
/// Virtual time and work allowed for one row to settle.
const SETTLE: u64 = 1_000_000;
const WORK: u32 = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TruthError {
    NoInputs,
    NoOutputs,
    TooManyInputs,
    TooManyOutputs,
    /// The outputs depend on the past, not only on the inputs.
    Sequential,
    /// The simulator is not ready (see the diagnostics).
    NotReady,
}

/// One column: a bit of a pin of a main-sheet component.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Column {
    pub part: u16,
    pub comp: u16,
    pub pin: u8,
    pub bit: u8,
}

pub struct Table {
    /// Most significant input first: it changes slowest from row to row.
    pub inputs: [Column; INPUTS],
    pub outputs: [Column; OUTPUTS],
    pub input_count: usize,
    pub output_count: usize,
    /// Rows computed so far.
    pub done: usize,
    rows: [Bits; 1 << INPUTS],
    unstable: [u32; (1 << INPUTS) / 32],
}

impl Table {
    pub const fn new() -> Self {
        const C: Column = Column { part: 0, comp: 0, pin: 0, bit: 0 };
        Self {
            inputs: [C; INPUTS],
            outputs: [C; OUTPUTS],
            input_count: 0,
            output_count: 0,
            done: 0,
            rows: [Bits::ZERO; 1 << INPUTS],
            unstable: [0; (1 << INPUTS) / 32],
        }
    }

    pub fn row_count(&self) -> usize {
        1 << self.input_count
    }

    /// Find the columns of the circuit in `sim`. Inputs are switches, buttons
    /// and input ports; outputs are displays and output ports; both in
    /// reading order (top to bottom, then left to right).
    pub fn prepare(&mut self, c: &Circuit, sim: &Sim) -> Result<(), TruthError> {
        (self.input_count, self.output_count, self.done) = (0, 0, 0);
        self.unstable.fill(0);
        if !sim.ready {
            return Err(TruthError::NotReady);
        }
        let parts = &sim.parts[..sim.part_count];
        if parts.iter().any(|p| p.kind.is_sequential() || p.kind == Kind::Clock) {
            return Err(TruthError::Sequential);
        }
        let mut last = (0u8, 0u8, 0u16);
        let mut first = true;
        loop {
            // The next component in reading order.
            let next = (0..parts.len())
                .filter(|&i| {
                    let p = &parts[i];
                    p.instance == 0 && (p.kind.is_input() || p.kind.is_display() || matches!(p.kind, Kind::InPort | Kind::OutPort))
                })
                .map(|i| {
                    let k = &c.comps[parts[i].comp as usize];
                    ((k.y, k.x, i as u16), k)
                })
                .filter(|(key, _)| first || *key > last)
                .min_by_key(|(key, _)| *key);
            let Some((key, k)) = next else { break };
            first = false;
            last = key;
            let input = k.kind.is_input() || k.kind == Kind::InPort;
            for pin in 0..k.fixed_pin_count() {
                for bit in (0..k.fixed_pin(pin).width).rev() {
                    let col = Column { part: key.2, comp: parts[key.2 as usize].comp, pin: pin as u8, bit };
                    if input {
                        *self.inputs.get_mut(self.input_count).ok_or(TruthError::TooManyInputs)? = col;
                        self.input_count += 1;
                    } else {
                        *self.outputs.get_mut(self.output_count).ok_or(TruthError::TooManyOutputs)? = col;
                        self.output_count += 1;
                    }
                }
            }
        }
        match (self.input_count, self.output_count) {
            (0, _) => Err(TruthError::NoInputs),
            (_, 0) => Err(TruthError::NoOutputs),
            _ => Ok(()),
        }
    }

    /// Compute the next row; false when the table is complete. Every row
    /// starts from a reset, so it does not depend on the ones before.
    pub fn step(&mut self, sim: &mut Sim) -> bool {
        if self.done >= self.row_count() || self.input_count == 0 || !sim.ready {
            return false;
        }
        let row = self.done;
        for col in &self.inputs[..self.input_count] {
            sim.parts[col.part as usize].data = 0;
        }
        for (i, col) in self.inputs[..self.input_count].iter().enumerate() {
            let on = row >> (self.input_count - 1 - i) & 1;
            sim.parts[col.part as usize].data |= (on as u32) << col.bit;
        }
        sim.reset();
        sim.run(SETTLE, WORK, &mut ());
        let mut r = Bits::ZERO;
        for (i, col) in self.outputs[..self.output_count].iter().enumerate() {
            let v = sim.pin_of(col.part as usize, col.pin as usize).map_or(Bits::Z, |n| sim.value(n));
            r = r.join(v.lane(col.bit).shl(i as u8));
        }
        self.rows[row] = r;
        if sim.pending() > 0 || !sim.ready || sim.halt != crate::sim::Halt::No {
            self.unstable[row / 32] |= 1 << (row % 32);
        }
        self.done += 1;
        true
    }

    /// Is this row's result only a snapshot of something still changing?
    pub fn is_unstable(&self, row: usize) -> bool {
        self.unstable[row / 32] >> (row % 32) & 1 != 0
    }
    /// `0`, `1`, `X`, `Z`, or `~` for a row that never settles.
    pub fn cell(&self, row: usize, output: usize) -> u8 {
        if self.is_unstable(row) { b'~' } else { self.rows[row].lane(output as u8).char() }
    }

    /// Minterms of one output, if the table is complete, has at most
    /// [`SOLVE`] inputs and the output is 0 or 1 everywhere.
    pub fn minterms(&self, output: usize) -> Option<u64> {
        if self.input_count > SOLVE || self.done < self.row_count() || output >= self.output_count {
            return None;
        }
        (0..self.row_count()).try_fold(0, |set, row| match self.cell(row, output) {
            b'0' => Some(set),
            b'1' => Some(set | 1 << row),
            _ => None,
        })
    }
}

impl Default for Table {
    fn default() -> Self {
        Self::new()
    }
}

/// A product term: the inputs in `care` have the values in `value`. Bit
/// `n - 1` is the first input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cube {
    pub care: u8,
    pub value: u8,
}

impl Cube {
    fn covers(self, n: usize) -> u64 {
        (0..1usize << n).filter(|&row| (row as u8 ^ self.value) & self.care == 0).fold(0, |set, row| set | 1 << row)
    }
}

/// A sum of prime implicants equal to `minterms`: essential ones first, then
/// the one that covers most of the rest. Correct always, minimal usually.
/// Returns the number of terms; 0 terms = constant 0, one empty term = 1.
pub fn simplify(minterms: u64, n: usize, terms: &mut [Cube; 32]) -> usize {
    let mut count = 0;
    let mut rest = minterms;
    let implicant = |cube: Cube| cube.covers(n) & !minterms == 0;
    let prime = |cube: Cube| {
        implicant(cube)
            && (0..n).filter(|i| cube.care >> i & 1 != 0).all(|i| {
                let care = cube.care & !(1 << i);
                !implicant(Cube { care, value: cube.value & care })
            })
    };
    let cubes = |f: &mut dyn FnMut(Cube)| {
        for care in 0..1u8 << n {
            // Every value within `care`, by counting through the mask.
            let mut value = 0u8;
            loop {
                let cube = Cube { care, value };
                if prime(cube) {
                    f(cube);
                }
                value = (value | !care).wrapping_add(1) & care;
                if value == 0 {
                    break;
                }
            }
        }
    };
    let (mut once, mut twice) = (0u64, 0u64);
    cubes(&mut |cube| {
        let set = cube.covers(n);
        twice |= once & set;
        once |= set;
    });
    let essential = once & !twice;
    cubes(&mut |cube| {
        let set = cube.covers(n);
        if set & essential != 0 && count < terms.len() {
            terms[count] = cube;
            count += 1;
            rest &= !set;
        }
    });
    while rest != 0 && count < terms.len() {
        let mut best = (0, Cube::default());
        cubes(&mut |cube| {
            let gain = (cube.covers(n) & rest).count_ones();
            if gain > best.0 {
                best = (gain, cube);
            }
        });
        terms[count] = best.1;
        count += 1;
        rest &= !best.1.covers(n);
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simplified_terms_equal_the_function() {
        // All functions of 1..=4 inputs, and a spread of 6-input ones.
        let mut terms = [Cube::default(); 32];
        for n in 1..=4usize {
            for f in 0..1u64 << (1 << n) {
                let k = simplify(f, n, &mut terms);
                assert_eq!(terms[..k].iter().fold(0, |s, t| s | t.covers(n)), f, "n{n} {f:x}");
            }
        }
        let mut f = 0x9e37_79b9_7f4a_7c15u64;
        for _ in 0..50 {
            f = f.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(1);
            let k = simplify(f, 6, &mut terms);
            assert_eq!(terms[..k].iter().fold(0, |s, t| s | t.covers(6)), f);
        }
        // Parity needs every one of its 32 minterms.
        let parity = (0..64u64).filter(|r| r.count_ones() & 1 == 1).fold(0, |s, r| s | 1 << r);
        assert_eq!(simplify(parity, 6, &mut terms), 32);
        // Majority: ab + ac + bc.
        assert_eq!(simplify(0b1110_1000, 3, &mut terms), 3);
        assert_eq!((simplify(0, 3, &mut terms), simplify(0xff, 3, &mut terms), terms[0]), (0, 1, Cube::default()));
    }
}
