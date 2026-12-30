//! Four-value logic on 16 lanes, bit-packed in two planes.
//!
//! | value | `u` | `v` |
//! |---|---|---|
//! | 0 | 0 | 0 |
//! | 1 | 0 | 1 |
//! | X (unknown) | 1 | 0 |
//! | Z (high impedance) | 1 | 1 |

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bits {
    pub v: u16,
    pub u: u16,
}

/// Lanes `0..w` set.
pub const fn mask(w: u8) -> u16 {
    if w >= 16 { 0xffff } else { (1 << w) - 1 }
}

impl Bits {
    pub const ZERO: Self = Self { v: 0, u: 0 };
    pub const X: Self = Self { v: 0, u: 0xffff };
    pub const Z: Self = Self { v: 0xffff, u: 0xffff };

    pub const fn known(v: u16) -> Self {
        Self { v, u: 0 }
    }
    pub const fn bit(b: bool) -> Self {
        Self::known(b as u16)
    }
    /// What a driver of width `w` puts on the net: lanes above are Z.
    pub const fn drive(self, w: u8) -> Self {
        let m = !mask(w);
        Self { v: self.v | m, u: self.u | m }
    }
    /// Only the lanes `0..w`; the others read 0.
    pub const fn trim(self, w: u8) -> Self {
        Self { v: self.v & mask(w), u: self.u & mask(w) }
    }
    /// A gate input: Z reads as X.
    pub const fn input(self) -> Self {
        Self { v: self.v & !self.u, u: self.u }
    }
    pub const fn is_known(self, w: u8) -> bool {
        self.u & mask(w) == 0
    }
    pub const fn lane(self, i: u8) -> Self {
        Self { v: self.v >> i & 1, u: self.u >> i & 1 }
    }
    pub const fn shr(self, n: u8) -> Self {
        Self { v: self.v >> n, u: self.u >> n }
    }
    pub const fn shl(self, n: u8) -> Self {
        Self { v: self.v << n, u: self.u << n }
    }
    pub const fn join(self, o: Self) -> Self {
        Self { v: self.v | o.v, u: self.u | o.u }
    }
    /// One character for lane 0: `0`, `1`, `X` or `Z`.
    pub const fn char(self) -> u8 {
        match (self.u & 1, self.v & 1) {
            (0, 0) => b'0',
            (0, _) => b'1',
            (_, 0) => b'X',
            _ => b'Z',
        }
    }
    /// The hex digit of the lowest `min(w, 4)` lanes: `X`/`Z` if every lane
    /// is, `x` if known and unknown lanes are mixed.
    pub const fn hex(self, w: u8) -> u8 {
        let m = if w >= 4 { 15 } else { mask(w) };
        let (v, u) = (self.v & m, self.u & m);
        if u == 0 {
            b"0123456789ABCDEF"[v as usize]
        } else if u == m && v == 0 {
            b'X'
        } else if u == m && v == m {
            b'Z'
        } else {
            b'x'
        }
    }

    // Gate operators. Operands must come from `input()`; results never hold Z.
    pub const fn not(self) -> Self {
        Self { v: !self.v & !self.u, u: self.u }
    }
    pub const fn and(self, o: Self) -> Self {
        let zero = (!self.v & !self.u) | (!o.v & !o.u);
        let v = self.v & o.v;
        Self { v, u: !(zero | v) }
    }
    pub const fn or(self, o: Self) -> Self {
        let v = self.v | o.v;
        Self { v, u: (self.u | o.u) & !v }
    }
    pub const fn xor(self, o: Self) -> Self {
        let u = self.u | o.u;
        Self { v: (self.v ^ o.v) & !u, u }
    }
    /// Lanes where both agree on a known value keep it; the others are X.
    /// The result of "one of the two, unknown which".
    pub const fn merge(self, o: Self) -> Self {
        let u = self.u | o.u | (self.v ^ o.v);
        Self { v: self.v & !u, u }
    }

    /// Two drivers on one net. Z gives way; equal known values agree; a 0
    /// against a 1 is X and sets the lane in the returned conflict mask.
    pub const fn resolve(self, o: Self) -> (Self, u16) {
        let za = self.u & self.v;
        let zb = o.u & o.v;
        let both = !za & !zb;
        let known = both & !self.u & !o.u;
        let conflict = known & (self.v ^ o.v);
        let agree = known & !conflict;
        let x = both & !agree;
        let v = (za & o.v) | (zb & self.v) | (agree & self.v);
        let u = (za & o.u) | (zb & self.u) | x;
        (Self { v, u }, conflict)
    }
    /// A weak driver (pull resistor) shows only where the net floats.
    pub const fn pulled(self, weak: Self) -> Self {
        let z = self.u & self.v;
        Self { v: (self.v & !z) | (weak.v & z), u: (self.u & !z) | (weak.u & z) }
    }

    /// `a + b + c` over `w` lanes, unknown lanes spreading only as far as the
    /// carry can take them. Returns the sum and the carry out.
    pub fn add(a: Self, b: Self, c: Self, w: u8) -> (Self, Self) {
        let m = mask(w);
        if (a.u | b.u) & m == 0 && c.u & 1 == 0 {
            let s = (a.v & m) as u32 + (b.v & m) as u32 + (c.v & 1) as u32;
            return (Self::known(s as u16 & m), Self::bit(s >> w & 1 != 0));
        }
        let mut sum = Self::ZERO;
        let mut carry = c.lane(0);
        for i in 0..w {
            let (x, y) = (a.lane(i), b.lane(i));
            sum = sum.join(x.xor(y).xor(carry).trim(1).shl(i));
            carry = x.and(y).or(carry.and(x.or(y))).trim(1);
        }
        (sum, carry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [u8; 4] = *b"01XZ";
    fn of(c: u8) -> Bits {
        match c {
            b'0' => Bits::ZERO,
            b'1' => Bits::known(1),
            b'X' => Bits { v: 0, u: 1 },
            _ => Bits { v: 1, u: 1 },
        }
    }

    /// The published tables (SIMULATION-SEMANTICS.md), rows and columns 0 1 X Z.
    #[test]
    fn truth_tables() {
        type Op = fn(Bits, Bits) -> Bits;
        let tables: [(&str, Op, [&[u8; 4]; 4]); 3] = [
            ("and", Bits::and, [b"0000", b"01XX", b"0XXX", b"0XXX"]),
            ("or", Bits::or, [b"01XX", b"1111", b"X1XX", b"X1XX"]),
            ("xor", Bits::xor, [b"01XX", b"10XX", b"XXXX", b"XXXX"]),
        ];
        for (name, f, t) in tables {
            for (i, a) in ALL.into_iter().enumerate() {
                for (j, b) in ALL.into_iter().enumerate() {
                    assert_eq!(f(of(a).input(), of(b).input()).char(), t[i][j], "{name} {} {}", a as char, b as char);
                }
            }
        }
        for (a, r) in ALL.into_iter().zip(*b"10XX") {
            assert_eq!(of(a).input().not().char(), r);
        }
    }

    #[test]
    fn bus_resolution() {
        let t = [b"0XX0", b"X1X1", b"XXXX", b"01XZ"];
        for (i, a) in ALL.into_iter().enumerate() {
            for (j, b) in ALL.into_iter().enumerate() {
                let (r, c) = of(a).resolve(of(b));
                assert_eq!(r.char(), t[i][j], "{} {}", a as char, b as char);
                assert_eq!(c & 1 == 1, (a == b'0' && b == b'1') || (a == b'1' && b == b'0'));
            }
        }
    }

    #[test]
    fn adder_known_and_unknown() {
        for a in 0..16 {
            for b in 0..16 {
                let (s, c) = Bits::add(Bits::known(a), Bits::known(b), Bits::ZERO, 4);
                assert_eq!((s.v | c.v << 4, s.u | c.u), (a + b, 0));
            }
        }
        // 0 + 0 + X: only lane 0 is unknown.
        let (s, c) = Bits::add(Bits::ZERO, Bits::ZERO, Bits { v: 0, u: 1 }, 4);
        assert_eq!((s, c), (Bits { v: 0, u: 1 }, Bits::ZERO));
        // Every completion of an unknown operand agrees with the known lanes.
        let (s, _) = Bits::add(Bits { v: 0b0100, u: 0b0010 }, Bits::known(0b0011), Bits::ZERO, 4);
        for low in [0, 2] {
            assert_eq!((0b0100 + low + 0b0011) & !s.u & 15, s.v);
        }
    }
}
