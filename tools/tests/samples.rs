//! The samples against plain arithmetic, not only their few listed steps.
use littlecircuit_tools::gallery::{Bench, plan, sources};
use littlecircuit_tools::plan::compile;

fn number(b: &Bench, label: &str) -> u16 {
    u16::from_str_radix(&b.text(label), 16).unwrap_or_else(|_| panic!("{label} = {}", b.text(label)))
}

#[test]
fn listed_steps() {
    for (stem, text) in sources() {
        let n = Bench::new(compile(&text).unwrap()).check().unwrap_or_else(|e| panic!("{stem}: {e}"));
        assert!(n > 0, "{stem} checks nothing");
    }
}

#[test]
fn adders_are_exhaustively_right() {
    let mut b = Bench::new(plan("ADDER4"));
    for x in 0..256 {
        b.set("A", x & 15);
        b.set("B", x >> 4);
        b.run(400);
        assert_eq!(number(&b, "SUM") | number(&b, "CARRY") << 4, (x & 15) + (x >> 4));
    }
    for (name, inputs, carry) in [("HALFADD", 2, "C"), ("FULLADD", 3, "CO")] {
        let mut b = Bench::new(plan(name));
        let labels: Vec<String> = b.plan.circuit.on_sheet(0).filter(|(_, k)| k.kind == littlecircuit_engine::Kind::Switch).map(|(_, k)| k.label().to_string()).collect();
        assert_eq!(labels.len(), inputs, "{name}");
        for x in 0..1u16 << inputs {
            labels.iter().enumerate().for_each(|(i, l)| b.set(l, x >> i & 1));
            b.run(200);
            assert_eq!(number(&b, "S") + 2 * number(&b, carry), x.count_ones() as u16, "{name} {x:b}");
        }
    }
}

fn alu(op: u16, sub: u16, a: u16, b: u16, mask: u16) -> u16 {
    mask & match op {
        0 if sub == 0 => a + b,
        0 => a.wrapping_sub(b),
        1 => a & b,
        2 => a | b,
        _ => a ^ b,
    }
}

#[test]
fn alu4_is_exhaustively_right() {
    let mut u = Bench::new(plan("ALU4"));
    for x in 0..2048u16 {
        let (a, b, op, sub) = (x & 15, x >> 4 & 15, x >> 8 & 3, x >> 10);
        u.set("A", a);
        u.set("B", b);
        u.set("OP", op);
        u.set("SUB", sub);
        u.run(400);
        let y = alu(op, sub, a, b, 15);
        assert_eq!((number(&u, "Y"), number(&u, "Z")), (y, (y == 0) as u16), "a={a} b={b} op={op} sub={sub}");
        if op == 0 {
            // Carry of an addition; "no borrow" of a subtraction.
            assert_eq!(number(&u, "C"), if sub == 0 { a + b > 15 } else { a >= b } as u16, "carry a={a} b={b} sub={sub}");
        }
    }
}

#[test]
fn alu8_agrees_with_arithmetic() {
    let mut u = Bench::new(plan("ALU8"));
    let mut x = 0x2545_f491u32;
    for i in 0..4000u32 {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        let (a, b) = if i < 64 { ([0, 1, 15, 16, 127, 128, 240, 255][i as usize & 7], [0, 1, 15, 16, 127, 128, 240, 255][i as usize >> 3]) } else { (x as u16 & 255, (x >> 8) as u16 & 255) };
        let (op, sub) = ((x >> 16) as u16 & 3, (x >> 18) as u16 & 1);
        u.set("A", a);
        u.set("B", b);
        u.set("OP", op);
        u.set("SUB", sub);
        u.run(700);
        let y = alu(op, sub, a, b, 255);
        assert_eq!((number(&u, "Y"), number(&u, "Z")), (y, (y == 0) as u16), "a={a} b={b} op={op} sub={sub}");
        if op == 0 {
            assert_eq!(number(&u, "C"), if sub == 0 { a + b > 255 } else { a >= b } as u16);
        }
    }
}

#[test]
fn seven_segments_show_each_digit() {
    let shapes = [0x3f, 0x06, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 0x07, 0x7f, 0x6f];
    let mut b = Bench::new(plan("SEVENSEG"));
    b.run(100);
    for _ in 0..20 {
        let v = number(&b, "VALUE") as usize;
        if let Some(s) = shapes.get(v) {
            assert_eq!(number(&b, "SEGMENTS"), *s, "digit {v}");
        }
        b.run(1000);
    }
}

#[test]
fn the_cpu_runs_its_program() {
    let mut b = Bench::new(plan("CPU"));
    let mut seen = vec![];
    for _ in 0..1000 {
        b.run(10);
        let (h, l) = (b.text("HIGH"), b.text("LOW"));
        if let (Ok(h), Ok(l)) = (u8::from_str_radix(&h, 16), u8::from_str_radix(&l, 16))
            && seen.last() != Some(&(h << 4 | l))
        {
            seen.push(h << 4 | l);
        }
    }
    assert_eq!(seen.strip_prefix(&[0]).unwrap_or(&seen), [5, 9, 12, 14, 15]);
}
