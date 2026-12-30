//! Text exports. Each writes everything into a [`Window`], so a caller can
//! produce a file of any length in chunks.
use crate::analyzer::{Analyzer, CHANNELS};
use crate::circuit::Circuit;
use crate::format::Window;
use crate::kind::Kind;
use crate::logic::Bits;
use crate::sim::Sim;
use crate::truth::Table;
use core::fmt::{self, Display, Write};

/// A component's label, or its kind and slot (`AND_12`).
pub struct Name<'a>(pub &'a Circuit, pub usize);
impl Display for Name<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let k = &self.0.comps[self.1];
        if k.label[0] != 0 { f.write_str(k.label()) } else { write!(f, "{}_{}", k.kind.name(), self.1) }
    }
}

/// Lanes `w-1..0` as `01xz`.
struct Binary(Bits, u8);
impl Display for Binary {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        (0..self.1).rev().try_for_each(|i| f.write_char(self.0.lane(i).char().to_ascii_lowercase() as char))
    }
}

/// Hex digits, most significant first; `x` marks a partly unknown digit.
pub struct Hex(pub Bits, pub u8);
impl Display for Hex {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let digits = self.1.div_ceil(4);
        (0..digits).rev().try_for_each(|i| f.write_char(self.0.shr(i * 4).hex(self.1 - i * 4) as char))
    }
}

/// `main`, or `main/ADD1/FA2` for a part inside subcircuits.
struct Path<'a>(&'a Circuit, &'a Sim, usize);
impl Display for Path<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("main")?;
        let mut chain = [0u8; crate::sim::DEPTH as usize];
        let mut n = 0;
        let mut at = self.2;
        while at != 0 && n < chain.len() {
            chain[n] = at as u8;
            n += 1;
            at = self.1.instances[at].parent as usize;
        }
        chain[..n].iter().rev().try_for_each(|&i| write!(f, "/{}", Name(self.0, self.1.instances[i as usize].comp as usize)))
    }
}

/// The flat netlist, one line per part.
pub fn netlist(c: &Circuit, sim: &Sim, w: &mut Window) {
    let _ = write!(w, "# LittleCircuit netlist 1\n# title: {}\n", crate::circuit::text(&c.title));
    let _ = writeln!(w, "# parts {} nets {} instances {}", sim.part_count, sim.net_count, sim.instance_count);
    for (i, p) in sim.parts[..sim.part_count].iter().enumerate() {
        if w.done() {
            return;
        }
        let k = &c.comps[p.comp as usize];
        let _ = write!(w, "{} {}/{} w={}", p.kind.name(), Path(c, sim, p.instance as usize), Name(c, p.comp as usize), p.w);
        if p.n != 0 {
            let _ = write!(w, " n={}", p.n);
        }
        if p.kind.has_delay() {
            let _ = write!(w, " delay={}ns", p.delay());
        }
        match p.kind {
            Kind::Clock => {
                let _ = write!(w, " half={}ns", p.data);
            }
            Kind::Switch | Kind::Const => {
                let _ = write!(w, " value={:X}", p.data);
            }
            Kind::Rom => {
                let _ = write!(w, " words=");
                c.words[c.rom_range(k)].iter().enumerate().for_each(|(i, x)| {
                    let _ = write!(w, "{}{x:X}", if i == 0 { "" } else { "," });
                });
            }
            _ => {}
        }
        for pin in 0..p.pins as usize {
            let name = k.fixed_pin(pin).name;
            let _ = match sim.pin_of(i, pin) {
                Some(n) => write!(w, " {}=N{n}", if name.is_empty() { "BUS" } else { name }),
                None => write!(w, " {}=open", if name.is_empty() { "BUS" } else { name }),
            };
        }
        let _ = writeln!(w);
    }
}

/// Name of an analyzer channel: component and pin.
pub struct Channel<'a>(pub &'a Circuit, pub usize);
impl Display for Channel<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let p = &self.0.probes[self.1];
        match crate::format::probed(self.0, p) {
            None => write!(f, "CH{}", self.1 + 1),
            Some(k) => {
                write!(f, "{}", Name(self.0, p.comp as usize - 1))?;
                if self.0.pin_count(k) > 1 { write!(f, ".{}", self.0.pin_name(k, p.pin as usize)) } else { Ok(()) }
            }
        }
    }
}

fn vcd_value(w: &mut Window, ch: usize, width: u8, b: Bits) {
    let id = (b'!' + ch as u8) as char;
    let _ = if width == 1 { writeln!(w, "{}{id}", Binary(b, 1)) } else { writeln!(w, "b{} {id}", Binary(b, width)) };
}

/// Value change dump of a capture (IEEE 1364 section 18 subset).
pub fn vcd(c: &Circuit, a: &Analyzer, w: &mut Window) {
    let _ = write!(w, "$version LittleCircuit $end\n$comment simulated time, not a measurement $end\n");
    let _ = write!(w, "$timescale 1ns $end\n$scope module main $end\n");
    let on = |ch: &usize| a.on(*ch);
    for ch in (0..CHANNELS).filter(on) {
        let _ = writeln!(w, "$var wire {} {} {} $end", a.widths[ch], (b'!' + ch as u8) as char, Channel(c, ch));
    }
    let (begin, end) = a.span();
    let _ = write!(w, "$upscope $end\n$enddefinitions $end\n#{begin}\n$dumpvars\n");
    (0..CHANNELS).filter(on).for_each(|ch| vcd_value(w, ch, a.widths[ch], a.base(ch)));
    let _ = writeln!(w, "$end");
    let mut now = begin;
    for (t, ch, b) in a.events() {
        if w.done() {
            return;
        }
        if t != now {
            now = t;
            let _ = writeln!(w, "#{t}");
        }
        vcd_value(w, ch, a.widths[ch], b);
    }
    if end != now {
        let _ = writeln!(w, "#{end}");
    }
}

/// One line per instant with a change: time and every channel, in hex.
pub fn wave_csv(c: &Circuit, a: &Analyzer, w: &mut Window) {
    let _ = write!(w, "time_ns");
    let on = |ch: &usize| a.on(*ch);
    (0..CHANNELS).filter(on).for_each(|ch| {
        let _ = write!(w, ",{}", Channel(c, ch));
    });
    let mut now: [Bits; CHANNELS] = core::array::from_fn(|ch| a.base(ch));
    let line = |w: &mut Window, t: u64, now: &[Bits; CHANNELS]| {
        let _ = write!(w, "\n{t}");
        (0..CHANNELS).filter(on).for_each(|ch| {
            let _ = write!(w, ",{}", Hex(now[ch], a.widths[ch]));
        });
    };
    let mut time = a.span().0;
    for (t, ch, b) in a.events() {
        if w.done() {
            return;
        }
        if t != time {
            line(w, time, &now);
            time = t;
        }
        now[ch] = b;
    }
    line(w, time, &now);
    let _ = writeln!(w);
}

/// Column heading of a truth table: name, and the pin or bit if needed.
pub struct Heading<'a>(pub &'a Circuit, pub crate::truth::Column);
impl Display for Heading<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let k = &self.0.comps[self.1.comp as usize];
        write!(f, "{}", Name(self.0, self.1.comp as usize))?;
        if k.fixed_pin_count() > 1 {
            write!(f, ".{}", k.fixed_pin(self.1.pin as usize).name)?;
        }
        if k.fixed_pin(self.1.pin as usize).width > 1 { write!(f, "[{}]", self.1.bit) } else { Ok(()) }
    }
}

pub fn truth_csv(c: &Circuit, t: &Table, w: &mut Window) {
    let columns = t.inputs[..t.input_count].iter().chain(&t.outputs[..t.output_count]);
    for (i, col) in columns.enumerate() {
        let _ = write!(w, "{}{}", if i == 0 { "" } else { "," }, Heading(c, *col));
    }
    let _ = writeln!(w);
    for row in 0..t.done {
        if w.done() {
            return;
        }
        for i in (0..t.input_count).rev() {
            let _ = write!(w, "{},", row >> i & 1);
        }
        for o in 0..t.output_count {
            let _ = write!(w, "{}{}", if o == 0 { "" } else { "," }, t.cell(row, o) as char);
        }
        let _ = writeln!(w);
    }
}
