//! Directed tests of extraction, simulation, checks, editing and files.
#![allow(dropping_copy_types)]
mod common;
use common::*;
use littlecircuit_engine::analyzer::{Analyzer, Condition, Mode, State, Trigger};
use littlecircuit_engine::check::{Class, Code, Report, check, running};
use littlecircuit_engine::circuit::{COMPS, Circuit, WIRES};
use littlecircuit_engine::edit::{Clip, EditError, Editor, JOURNAL, Selection, Transform};
use littlecircuit_engine::format::{LoadError, MAX, Window, load, seal, write};
use littlecircuit_engine::sim::{CONFLICT, Fault, Halt, MAX_TIME, Stop, UNSTABLE};
use littlecircuit_engine::truth::{Table, TruthError};
use littlecircuit_engine::{Comp, Kind, Sim, Wire, export};

fn comp(kind: Kind) -> Comp {
    kind.defaults()
}
fn zero_delay(kind: Kind) -> Comp {
    Comp { delay: 0, ..kind.defaults() }
}
fn settle(s: &mut Sim) {
    let until = s.now + 10_000;
    assert_eq!(s.run(until, 1_000_000, &mut ()), Stop::Reached);
}

// ------------------------------------------------------------- simulation

#[test]
fn ripple_carry_adder_is_exhaustively_right() {
    let mut p = Plan::new();
    let a = p.part(Comp { w: 4, ..comp(Kind::Switch) }, &[0]);
    let b = p.part(Comp { w: 4, ..comp(Kind::Switch) }, &[1]);
    p.part(comp(Kind::Splitter), &[0, 10, 11, 12, 13]);
    p.part(comp(Kind::Splitter), &[1, 20, 21, 22, 23]);
    p.part(comp(Kind::Ground), &[30]);
    for i in 0..4 {
        // A full adder from gates.
        let (x, y, ci) = (10 + i, 20 + i, 30 + i);
        p.part(comp(Kind::Xor), &[x, y, 40 + i]);
        p.part(comp(Kind::Xor), &[40 + i, ci, 50 + i]);
        p.part(comp(Kind::And), &[x, y, 60 + i]);
        p.part(comp(Kind::And), &[40 + i, ci, 70 + i]);
        p.part(comp(Kind::Or), &[60 + i, 70 + i, 31 + i]);
    }
    p.part(comp(Kind::Joiner), &[50, 51, 52, 53, 80]);
    let sum = p.part(comp(Kind::HexDisplay), &[80]);
    let carry = p.part(comp(Kind::Led), &[34]);
    let c = p.place();
    let mut s = build(&c);
    for x in 0..16u16 {
        for y in 0..16u16 {
            s.set_input(s.part_of(0, a).unwrap(), x);
            s.set_input(s.part_of(0, b).unwrap(), y);
            settle(&mut s);
            assert_eq!(show(&s, carry, 0, 1) + &show(&s, sum, 0, 4), format!("{:05b}", x + y));
        }
    }
}

#[test]
fn unknown_and_floating_are_not_zero() {
    let mut p = Plan::new();
    let i = p.add(0, comp(Kind::Not), &[None, Some(0)]);
    let led = p.part(comp(Kind::Led), &[0]);
    // 0 AND unknown is 0; 1 AND unknown is not.
    p.part(comp(Kind::Ground), &[1]);
    p.part(comp(Kind::Power), &[2]);
    let low = p.add(0, comp(Kind::And), &[Some(1), None, Some(3)]);
    let high = p.add(0, comp(Kind::And), &[Some(2), None, Some(4)]);
    let mut s = build(&p.place());
    settle(&mut s);
    assert_eq!((show(&s, i, 1, 1), show(&s, led, 0, 1)), ("X".into(), "X".into()));
    assert_eq!((show(&s, low, 2, 1), show(&s, high, 2, 1)), ("0".into(), "X".into()));
}

#[test]
fn shared_bus_with_tristate_pull_and_contention() {
    let mut p = Plan::new();
    let (ea, eb) = (p.part(comp(Kind::Switch), &[0]), p.part(comp(Kind::Switch), &[1]));
    p.part(Comp { w: 4, data: 0b0011, ..comp(Kind::Const) }, &[2]);
    p.part(Comp { w: 4, data: 0b0101, ..comp(Kind::Const) }, &[3]);
    p.part(Comp { w: 4, ..comp(Kind::Tri) }, &[2, 0, 4]);
    p.part(Comp { w: 4, ..comp(Kind::Tri) }, &[3, 1, 4]);
    let bus = p.part(Comp { w: 4, ..comp(Kind::Probe) }, &[4]);
    let mut pulled = p.clone();
    pulled.part(Comp { w: 4, ..comp(Kind::PullUp) }, &[4]);
    for (plan, idle) in [(p, "ZZZZ"), (pulled, "1111")] {
        let mut s = build(&plan.place());
        let mut see = |a, b| {
            s.set_input(s.part_of(0, ea).unwrap(), a);
            s.set_input(s.part_of(0, eb).unwrap(), b);
            settle(&mut s);
            let net = s.pin_net(0, bus, 0).unwrap() as usize;
            (show(&s, bus, 0, 4), s.net_flags[net] & CONFLICT != 0)
        };
        assert_eq!(see(0, 0), (idle.into(), false));
        assert_eq!(see(1, 0), ("0011".into(), false));
        assert_eq!(see(0, 1), ("0101".into(), false));
        assert_eq!(see(1, 1), ("0XX1".into(), true));
        assert_eq!(see(1, 0), ("0011".into(), false));
    }
}

#[test]
fn latch_from_gates_keeps_its_state() {
    let mut p = Plan::new();
    let (sn, rn) = (p.part(comp(Kind::Switch), &[0]), p.part(comp(Kind::Switch), &[1]));
    p.part(comp(Kind::Nand), &[0, 3, 2]);
    p.part(comp(Kind::Nand), &[1, 2, 3]);
    let q = p.part(comp(Kind::Led), &[2]);
    let c = p.place();
    let mut s = Box::new(Sim::new());
    let mut r = Report::new();
    check(&c, &mut s, 0, &mut r).unwrap();
    assert!(r.items().iter().any(|d| d.code == Code::Loop) && r.count(Class::Design) == 0, "{:?}", r.items());
    for (a, b, want) in [(0, 1, "1"), (1, 1, "1"), (1, 0, "0"), (1, 1, "0"), (0, 1, "1"), (1, 1, "1")] {
        s.set_input(s.part_of(0, sn).unwrap(), a);
        s.set_input(s.part_of(0, rn).unwrap(), b);
        settle(&mut s);
        assert_eq!(show(&s, q, 0, 1), want);
    }
}

#[test]
fn counter_counts_in_virtual_time() {
    let mut p = Plan::new();
    p.part(Comp { data: 50, ..comp(Kind::Clock) }, &[0]);
    let k = p.add(0, comp(Kind::Counter), &[Some(0), None, None, Some(1), Some(2)]);
    let mut s = build(&p.place());
    // Starts low: rising edges at 50, 150, 250 ... and 10 ns delay.
    for (t, want) in [(59, 0), (60, 1), (159, 1), (160, 2), (1459, 14), (1460, 15), (1560, 0)] {
        assert_eq!(s.run(t, 1000, &mut ()), Stop::Reached);
        assert_eq!((s.now, show(&s, k, 3, 4)), (t, format!("{want:04b}")), "t={t}");
        assert_eq!(show(&s, k, 4, 1), if want == 15 { "1" } else { "0" });
    }
    s.reset();
    assert_eq!((s.now, s.stats.events), (0, 0));
    s.run(60, 1000, &mut ());
    assert_eq!(show(&s, k, 3, 4), "0001");
}

#[test]
fn oscillators_never_hang() {
    // A zero-delay ring stops with a diagnosis.
    let mut p = Plan::new();
    let en = p.part(comp(Kind::Switch), &[0]);
    p.part(zero_delay(Kind::Nand), &[0, 1, 1]);
    let c = p.place();
    let mut s = Box::new(Sim::new());
    let mut r = Report::new();
    check(&c, &mut s, 0, &mut r).unwrap();
    assert!(r.items().iter().any(|d| d.code == Code::ZeroLoop));
    settle(&mut s);
    s.set_input(s.part_of(0, en).unwrap(), 1);
    assert_eq!(s.run(20_000, 1_000_000, &mut ()), Stop::Halted);
    assert!(matches!(s.halt, Halt::Delta(_)));
    // One gate per round: the documented limit is 256 rounds.
    assert!((250..300).contains(&s.stats.evaluations), "{}", s.stats.evaluations);
    running(&s, &mut r);
    assert_eq!(r.items()[0].code, Code::DeltaLimit);
    assert_eq!(s.run(30_000, 1_000_000, &mut ()), Stop::Halted);
    s.reset();
    assert_eq!(s.halt, Halt::No);

    // With a delay it runs for ever, within the budget, and is flagged.
    let mut p = Plan::new();
    let en = p.part(comp(Kind::Switch), &[0]);
    let g = p.part(comp(Kind::Nand), &[0, 1, 1]);
    let mut s = build(&p.place());
    settle(&mut s);
    s.set_input(s.part_of(0, en).unwrap(), 1);
    assert_eq!(s.run(u64::MAX, 100, &mut ()), Stop::Budget);
    s.run(30_000, 1_000_000, &mut ());
    assert!(s.net_flags[s.pin_net(0, g, 2).unwrap() as usize] & UNSTABLE != 0);
}

#[test]
fn a_clock_is_not_an_oscillation() {
    let mut p = Plan::new();
    p.part(Comp { data: 5, ..comp(Kind::Clock) }, &[0]);
    let k = p.part(comp(Kind::Not), &[0, 1]);
    let mut s = build(&p.place());
    s.run(100_000, 10_000_000, &mut ());
    assert_eq!(s.net_flags[s.pin_net(0, k, 1).unwrap() as usize] & UNSTABLE, 0);
}

#[test]
fn time_limit() {
    let mut p = Plan::new();
    p.part(Comp { data: 1_000_000_000, ..comp(Kind::Clock) }, &[0]);
    let mut s = build(&p.place());
    assert_eq!(s.run(u64::MAX, u32::MAX, &mut ()), Stop::Halted);
    assert_eq!((s.halt, s.now), (Halt::Time, MAX_TIME));
}

#[test]
fn short_pulses_are_swallowed() {
    // Inertial delay: 3 ns through a 10 ns gate vanish, 20 ns pass.
    let mut p = Plan::new();
    let sw = p.part(comp(Kind::Switch), &[0]);
    let g = p.part(comp(Kind::Buffer), &[0, 1]);
    let mut s = build(&p.place());
    settle(&mut s);
    let part = s.part_of(0, sw).unwrap();
    for (width, seen) in [(3, "0"), (20, "1")] {
        let t = s.now;
        s.set_input(part, 1);
        s.run(t + width, 1000, &mut ());
        s.set_input(part, 0);
        s.run(t + 12, 1000, &mut ());
        s.run((t + 12).max(t + width), 1000, &mut ());
        assert_eq!(show(&s, g, 1, 1), seen);
        settle(&mut s);
    }
}

// --------------------------------------------------------------- extraction

fn draw(c: &mut Circuit, lines: &[(u8, u8, u8, u8)]) {
    for l in lines {
        let slot = c.wires.iter().position(|w| !w.used()).unwrap();
        c.wires[slot] = Wire::new(0, (l.0, l.1), (l.2, l.3)).unwrap();
    }
}

#[test]
fn crossing_wires_connect_only_at_a_junction() {
    let mut c = Box::new(Circuit::new());
    c.comps[0] = Comp { x: 0, y: 4, ..comp(Kind::Switch) }; // Q at (2, 5)
    c.comps[1] = Comp { x: 10, y: 4, ..comp(Kind::Led) }; // A at (10, 5)
    c.comps[2] = Comp { x: 6, y: 9, ..comp(Kind::Led) }; // A at (6, 10)
    draw(&mut c, &[(2, 5, 10, 5), (6, 0, 6, 10)]);
    let mut s = Box::new(Sim::new());
    s.build(&c, 0).unwrap();
    let nets = |s: &Sim| [s.pin_net(0, 0, 0), s.pin_net(0, 1, 0), s.pin_net(0, 2, 0)];
    let n = nets(&s);
    assert!(n[0] == n[1] && n[0] != n[2]);
    let mut e = Editor::new();
    assert_eq!(e.junction(&mut c, 0, (6, 5)), Ok(true));
    s.build(&c, 0).unwrap();
    let n = nets(&s);
    assert!(n[0] == n[1] && n[0] == n[2]);
    // Again on the junction: back to a crossing.
    assert_eq!(e.junction(&mut c, 0, (6, 5)), Ok(false));
    s.build(&c, 0).unwrap();
    assert_ne!(s.pin_net(0, 0, 0), s.pin_net(0, 2, 0));
    // A wire that ends on another one connects (T).
    draw(&mut c, &[(4, 5, 4, 8), (4, 8, 6, 8)]);
    s.build(&c, 0).unwrap();
    assert_eq!(s.pin_net(0, 0, 0), s.pin_net(0, 2, 0));
}

#[test]
fn subcircuits_have_their_own_state() {
    let mut p = Plan::new();
    let (d, clk0, clk1) = (p.part(comp(Kind::Switch), &[0]), p.part(comp(Kind::Switch), &[1]), p.part(comp(Kind::Switch), &[2]));
    let sub = Comp { n: 1, ..comp(Kind::Sub) };
    let a = p.part(sub, &[0, 1, 3]);
    let b = p.part(sub, &[0, 2, 4]);
    p.add(1, comp(Kind::InPort), &[Some(0)]);
    p.add(1, comp(Kind::InPort), &[Some(1)]);
    p.add(1, comp(Kind::OutPort), &[Some(2)]);
    p.add(1, comp(Kind::Dff), &[Some(0), Some(1), None, None, Some(2), None]);
    let mut s = build(&p.place());
    settle(&mut s);
    for (sw, v) in [(d, 1), (clk0, 1)] {
        s.set_input(s.part_of(0, sw).unwrap(), v);
        settle(&mut s);
    }
    assert_eq!((show(&s, a, 2, 1), show(&s, b, 2, 1)), ("1".into(), "0".into()));
    s.set_input(s.part_of(0, clk1).unwrap(), 1);
    settle(&mut s);
    assert_eq!(show(&s, b, 2, 1), "1");
}

#[test]
fn bad_hierarchies_are_refused() {
    let mut c = Box::new(Circuit::new());
    let mut s = Box::new(Sim::new());
    let sub = |sheet, n, x| Comp { sheet, n, x, y: 5, ..comp(Kind::Sub) };
    // 0 -> 1 -> 2 -> 1
    c.comps[0] = sub(0, 1, 5);
    c.comps[1] = sub(1, 2, 5);
    c.comps[2] = sub(2, 1, 5);
    assert_eq!(s.build(&c, 0), Err(Fault::Recursion));
    assert!(!s.ready && s.run(100, 10, &mut ()) == Stop::Halted);
    // A chain that is too deep.
    for i in 0..12 {
        c.comps[i] = sub(i as u8, i as u8 + 1, 5);
    }
    assert_eq!(s.build(&c, 0), Err(Fault::Depth));
    // Two in each of seven levels: 127 instances.
    c.clear();
    for i in 0..12 {
        c.comps[i] = sub(i as u8 / 2, i as u8 / 2 + 1, 5 + 10 * (i as u8 % 2));
    }
    assert_eq!(s.build(&c, 0), Err(Fault::Instances));
    // The editor refuses to create a recursion in the first place.
    let mut e = Editor::new();
    c.clear();
    c.comps[0] = sub(1, 2, 5);
    assert_eq!(e.add(&mut c, sub(2, 1, 5)), Err(EditError::Recursion));
    assert_eq!(e.add(&mut c, sub(2, 2, 5)), Err(EditError::Recursion));
    assert!(e.add(&mut c, sub(0, 1, 5)).is_ok());
}

#[test]
fn capacity_is_reported_not_exceeded() {
    // 24 instances of a sheet with 30 parts: 720 parts.
    let mut p = Plan::new();
    for _ in 0..24 {
        p.add(0, Comp { n: 1, ..comp(Kind::Sub) }, &[]);
    }
    for _ in 0..30 {
        p.add(1, comp(Kind::Power), &[None]);
    }
    let c = p.place();
    let mut s = Box::new(Sim::new());
    let mut r = Report::new();
    assert_eq!(check(&c, &mut s, 0, &mut r), Err(Fault::Parts));
    assert!(r.items().iter().any(|d| d.code == Code::TooManyParts && d.code.class() == Class::Resource));
    // A full sheet of the biggest parts must fail cleanly as well.
    let mut c = Box::new(Circuit::new());
    for i in 0..COMPS {
        c.comps[i] = Comp { n: 3, x: (i % 16) as u8 * 15, y: (i / 16) as u8 * 15, ..comp(Kind::Mux) };
    }
    assert_eq!(s.build(&c, 0), Err(Fault::Pins));
}

#[test]
fn design_checks_find_each_fault() {
    let codes = |p: &Plan| {
        let c = p.place();
        let (mut s, mut r) = (Box::new(Sim::new()), Report::new());
        let _ = check(&c, &mut s, 0, &mut r);
        assert!(!s.ready || s.run(1000, 100_000, &mut ()) == Stop::Reached);
        r.items().iter().map(|d| d.code).collect::<Vec<_>>()
    };
    let mut good = Plan::new();
    good.part(comp(Kind::Switch), &[0]);
    good.part(comp(Kind::Not), &[0, 1]);
    good.part(comp(Kind::Led), &[1]);
    assert_eq!(codes(&good), []);
    let with = |f: &dyn Fn(&mut Plan)| {
        let mut p = good.clone();
        f(&mut p);
        codes(&p)
    };
    assert_eq!(with(&|p| drop(p.add(0, comp(Kind::Led), &[None]))), [Code::OpenInput]);
    assert_eq!(with(&|p| { p.part(comp(Kind::Led), &[7]); p.part(comp(Kind::Led), &[7]); }), [Code::Floating]);
    assert_eq!(with(&|p| drop(p.part(comp(Kind::Not), &[0, 1]))), [Code::ManyDrivers]);
    assert_eq!(with(&|p| drop(p.part(Comp { w: 4, ..comp(Kind::Probe) }, &[1]))), [Code::Width]);
    assert_eq!(with(&|p| drop(p.part(comp(Kind::Not), &[1, 9]))), [Code::Unused]);
    assert_eq!(with(&|p| { p.part(comp(Kind::Power), &[5]); p.part(comp(Kind::Power), &[5]); p.part(comp(Kind::Led), &[5]); }), []);
    // Optional inputs may stay open.
    assert_eq!(with(&|p| drop((p.add(0, comp(Kind::Tff), &[Some(0), Some(1), None, None, Some(4), None]), p.part(comp(Kind::Led), &[4])))), []);
    assert_eq!(with(&|p| p.sheets[0][1].comp.w = 3)[0], Code::BadParameter);
}

// ------------------------------------------------------------------- editing

/// Partition of all pins into nets, for comparing connectivity.
fn partition(c: &Circuit) -> Vec<u16> {
    let mut s = Box::new(Sim::new());
    s.trace(c).unwrap();
    let nets: Vec<u16> = (0..s.design_pins(c)).map(|p| s.node_net(p)).collect();
    nets.iter().map(|n| nets.iter().position(|m| m == n).unwrap() as u16).collect()
}

fn same(a: &Circuit, b: &Circuit) -> bool {
    a.comps == b.comps && a.wires == b.wires && a.words == b.words
}
fn copy(c: &Circuit) -> Box<Circuit> {
    let mut d = Box::new(Circuit::new());
    (d.comps, d.wires, d.words) = (c.comps, c.wires, c.words);
    d.refresh_ports();
    d
}

/// Two switches, an AND and a LED, wired the way a person would.
fn small() -> (Box<Circuit>, Editor) {
    let (mut c, mut e) = (Box::new(Circuit::new()), Editor::new());
    for (k, x, y) in [(Kind::Switch, 10, 10), (Kind::Switch, 10, 20), (Kind::And, 30, 14), (Kind::Led, 50, 14)] {
        e.add(&mut c, Comp { x, y, ..comp(k) }).unwrap();
    }
    // Q (12,11) -> 0 (30,14); Q (12,21) -> 1 (30,16); Y (34,15) -> A (50,15)
    e.wire(&mut c, 0, &[(12, 11), (20, 11), (20, 14), (30, 14)]).unwrap();
    e.wire(&mut c, 0, &[(12, 21), (22, 21), (22, 16), (30, 16)]).unwrap();
    e.wire(&mut c, 0, &[(34, 15), (50, 15)]).unwrap();
    (c, e)
}

#[test]
fn moving_a_gate_keeps_its_nets() {
    let (start, _) = small();
    let nets = partition(&start);
    assert_eq!(nets, [0, 1, 0, 1, 4, 4]);
    let mut sel = Selection::new();
    sel.add_comp(2);
    let mut refused = 0;
    let mut s = Box::new(Sim::new());
    for dx in -8..=8 {
        for dy in -8..=8 {
            let (mut c, mut e) = small();
            match e.transform(&mut c, &mut s, &sel, Transform::Move(dx, dy)) {
                Ok(()) => assert_eq!((partition(&c), c.comps[2].x as i16), (nets.clone(), 30 + dx), "{dx},{dy}"),
                Err(e) => {
                    assert_eq!(e, EditError::Nets);
                    assert!(same(&c, &start), "a refused move changes nothing");
                    refused += 1;
                }
            }
        }
    }
    println!("refused {refused} of 289 moves");
    // 7 down puts one wire on the row of the other: that would be a short.
    assert!(refused < 21, "{refused} of 289 moves refused");
    let (mut c, mut e) = small();
    for how in [Transform::Turn, Transform::Mirror] {
        if e.transform(&mut c, &mut s, &sel, how).is_ok() {
            assert_eq!(partition(&c), nets);
        }
    }
    // Moving everything moves the wires rigidly: same shape, same count.
    let (mut c, mut e) = small();
    let all = Selection::area(&c, 0, (0, 0), (255, 255));
    e.transform(&mut c, &mut s, &all, Transform::Move(3, 5)).unwrap();
    assert_eq!((partition(&c), c.wires_on(0).count()), (nets, start.wires_on(0).count()));
}

#[test]
fn rotations_return_to_the_start() {
    let (start, _) = small();
    let mut s = Box::new(Sim::new());
    let all = Selection::area(&start, 0, (0, 0), (255, 255));
    for (how, times) in [(Transform::Turn, 4), (Transform::Mirror, 2)] {
        let (mut c, mut e) = small();
        for i in 0..times {
            e.transform(&mut c, &mut s, &all, how).unwrap();
            assert_eq!(partition(&c), partition(&start), "{how:?} {i}");
        }
        assert_eq!(c.comps, start.comps);
    }
}

#[test]
fn a_wire_drawn_onto_a_crossing_connects() {
    let (mut c, mut e) = (Box::new(Circuit::new()), Editor::new());
    e.wire(&mut c, 0, &[(0, 5), (10, 5)]).unwrap();
    e.wire(&mut c, 0, &[(5, 0), (5, 10)]).unwrap();
    e.wire(&mut c, 0, &[(2, 5), (5, 5)]).unwrap();
    let mut s = Box::new(Sim::new());
    s.build(&c, 0).unwrap();
    assert_eq!(s.net_count, 1);
    // But a piece that ends on nothing new is dropped.
    let n = c.wires_on(0).count();
    e.wire(&mut c, 0, &[(6, 5), (8, 5)]).unwrap();
    assert_eq!(c.wires_on(0).count(), n);
}

#[test]
fn random_editing_undoes_and_redoes_exactly() {
    let kinds = [Kind::And, Kind::Not, Kind::Switch, Kind::Rom, Kind::Counter, Kind::InPort, Kind::Mux, Kind::NetLabel];
    let mut s = Box::new(Sim::new());
    let mut clip = Clip::new();
    let mut transforms = [0; 2];
    for seed in 1..=300u64 {
        let mut r = Random::seed(seed ^ 77_777_777);
        let (mut c, mut e) = (Box::new(Circuit::new()), Editor::new());
        let mut history = vec![copy(&c)];
        for step in 0..60 {
            let before = copy(&c);
            let (revision, depth) = (e.revision, e.depth());
            let p = |r: &mut Random| (r.below(60) as u8, r.below(60) as u8);
            let (a, b) = (p(&mut r), p(&mut r));
            let area = Selection::area(&c, 0, a, b);
            let nets = partition(&c);
            let done = match r.below(10) {
                0..3 => {
                    let k = kinds[r.below(kinds.len())];
                    e.add(&mut c, Comp { x: a.0, y: a.1, n: 2, orient: r.below(8) as u8, ..comp(k) }).is_ok()
                }
                3..6 => e.wire(&mut c, 0, &[a, (b.0, a.1), b]).is_ok(),
                6 => {
                    e.delete(&mut c, &area);
                    true
                }
                7 => {
                    let how = match r.below(3) {
                        0 => Transform::Turn,
                        1 => Transform::Mirror,
                        _ => Transform::Move(r.below(9) as i16 - 4, r.below(9) as i16 - 4),
                    };
                    let ok = e.transform(&mut c, &mut s, &area, how).is_ok();
                    transforms[ok as usize] += 1;
                    if ok {
                        assert_eq!(partition(&c), nets, "seed {seed} step {step}: {how:?}");
                    }
                    ok
                }
                8 => clip.copy(&c, &area) && e.paste(&mut c, &clip, 0, b).is_ok(),
                _ => e.junction(&mut c, 0, a).is_ok(),
            };
            if !done {
                assert!(same(&c, &before), "seed {seed} step {step}: a failed operation left traces");
                if e.revision == revision {
                    continue;
                }
            }
            if e.depth() != depth || !same(&c, &before) {
                history.push(copy(&c));
            }
            // Now and then go back and forth.
            if r.chance(15) {
                let n = 1 + r.below(4);
                let mut at = history.len() - 1;
                let mut undone = 0;
                while undone < n && at > 0 && e.undo(&mut c) {
                    // Operations without effect are not in the history list.
                    at -= 1;
                    undone += 1;
                    assert!(same(&c, &history[at]), "seed {seed} step {step}: undo");
                }
                for _ in 0..undone {
                    assert!(e.redo(&mut c));
                    at += 1;
                    assert!(same(&c, &history[at]), "seed {seed} step {step}: redo");
                }
            }
        }
        if !e.lost {
            while e.undo(&mut c) {}
            assert!(same(&c, &history[0]), "seed {seed}: undo everything");
        }
    }
    println!("transforms refused {} accepted {}", transforms[0], transforms[1]);
}

#[test]
fn huge_operations_fail_cleanly_or_drop_the_history() {
    let (mut c, mut e) = (Box::new(Circuit::new()), Editor::new());
    for i in 0..JOURNAL + 50 {
        let (x, y) = ((i % 100) as u8 * 2, (i / 100) as u8 * 2);
        c.wires[i] = Wire::new(0, (x, y), (x + 1, y)).unwrap();
    }
    let all = Selection::area(&c, 0, (0, 0), (255, 255));
    let before = copy(&c);
    let mut s = Box::new(Sim::new());
    assert_eq!(e.transform(&mut c, &mut s, &all, Transform::Move(1, 1)), Err(EditError::TooLarge));
    assert!(same(&c, &before) && !e.can_undo());
    e.delete(&mut c, &all);
    assert!(c.wires_on(0).next().is_none() && !e.can_undo() && e.lost);
    // Slots run out without damage.
    for i in 0..WIRES {
        c.wires[i] = Wire::new(1, ((i % 200) as u8, (i / 200) as u8 * 2), ((i % 200) as u8, (i / 200) as u8 * 2 + 1)).unwrap();
    }
    assert_eq!(e.wire(&mut c, 0, &[(0, 0), (5, 0)]), Err(EditError::Wires));
    for i in 0..COMPS {
        assert_eq!(e.add(&mut c, comp(Kind::Led)), Ok(i));
    }
    assert_eq!(e.add(&mut c, comp(Kind::Led)), Err(EditError::Components));
}

#[test]
fn roms_own_their_words() {
    let (mut c, mut e) = (Box::new(Circuit::new()), Editor::new());
    let a = e.add(&mut c, comp(Kind::Rom)).unwrap();
    for i in 0..16 {
        e.begin();
        e.set_word(&mut c, i, 100 + i as u16);
    }
    let b = e.add(&mut c, Comp { x: 20, ..comp(Kind::Rom) }).unwrap();
    assert!(c.words[c.rom_range(&c.comps[b])].iter().all(|w| *w == 0), "a new ROM is empty");
    let mut sel = Selection::new();
    sel.add_comp(a);
    let mut clip = Clip::new();
    assert!(clip.copy(&c, &sel));
    let d = e.paste(&mut c, &clip, 0, (50, 50)).unwrap().first_comp().unwrap();
    assert_ne!(c.comps[a].data, c.comps[d].data);
    assert_eq!(c.words[c.rom_range(&c.comps[d])], c.words[c.rom_range(&c.comps[a])]);
    // Growing moves the words along.
    let bigger = Comp { n: 6, ..c.comps[a] };
    e.update(&mut c, a, bigger).unwrap();
    let r = c.rom_range(&c.comps[a]);
    assert_eq!((r.len(), c.words[r.start + 15], c.words[r.start + 16]), (64, 115, 0));
    assert!(e.undo(&mut c));
    assert_eq!(c.words[c.rom_range(&c.comps[a])][15], 115);
}

// --------------------------------------------------------------------- files

fn file(c: &Circuit) -> Vec<u8> {
    let s = seal(c);
    let mut out = vec![0; s.0];
    // In odd chunks, as the device writes it.
    for (i, chunk) in out.chunks_mut(97).enumerate() {
        assert_eq!(write(c, s, i * 97, chunk), chunk.len());
    }
    assert_eq!(write(c, s, s.0, &mut [0; 8]), 0);
    out
}

fn random_circuit(seed: u64) -> Box<Circuit> {
    let mut r = Random::seed(seed ^ 0x1234_5678_9abc_def1);
    let (mut c, mut e) = (Box::new(Circuit::new()), Editor::new());
    for _ in 0..r.below(COMPS) {
        let k = littlecircuit_engine::kind::ALL[r.below(49)];
        let mut v = Comp { x: r.below(230) as u8, y: r.below(230) as u8, sheet: r.below(3) as u8, orient: r.below(8) as u8, ..comp(k) };
        v.n = if k == Kind::Sub { 1 + r.below(4) as u8 } else { r.below(9) as u8 };
        v.w = r.below(20) as u8;
        v.set_label(["", "CLK", "DATA_BUS", "a"][r.below(4)]);
        let _ = e.add(&mut c, v);
    }
    for _ in 0..r.below(300) {
        let (a, b) = ((r.below(250) as u8, r.below(250) as u8), (r.below(250) as u8, r.below(250) as u8));
        let _ = e.wire(&mut c, r.below(3) as u8, &[a, (b.0, a.1), b]);
    }
    let used = c.used().map(|(_, k)| c.rom_range(k).end).max().unwrap_or(0);
    for w in &mut c.words[..used] {
        *w = r.next() as u16;
    }
    // A hole in the slots, to see probes renumbered.
    let mut sel = Selection::new();
    sel.add_comp(0);
    e.delete(&mut c, &sel);
    for i in 0..4 {
        let n = c.used().count();
        if n > 0 {
            let slot = c.used().nth(r.below(n)).unwrap().0;
            if c.pin_count(&c.comps[slot]) > 0 {
                c.probes[i] = littlecircuit_engine::circuit::ProbeRef { comp: slot as u16 + 1, pin: 0 };
            }
        }
    }
    c.title[..8].copy_from_slice(b"Test 123");
    c.notes[..11].copy_from_slice("hello\0日本".as_bytes().get(..11).unwrap());
    c.sheet_names[1][..3].copy_from_slice(b"ALU");
    c
}

#[test]
fn save_and_load_round_trip() {
    let mut d = Box::new(Circuit::new());
    for seed in 1..=300 {
        let mut c = random_circuit(seed);
        c.speed = (seed % 9) as u8;
        let bytes = file(&c);
        assert!(bytes.len() <= MAX);
        assert_eq!(load(&bytes, &mut d), Ok(()), "seed {seed}");
        assert_eq!(file(&d), bytes, "seed {seed}: saving again gives the same file");
        assert_eq!(c.used().map(|x| *x.1).collect::<Vec<_>>(), d.used().map(|x| *x.1).collect::<Vec<_>>());
        assert_eq!((c.title, c.notes, c.sheet_names, c.speed), (d.title, d.notes, d.sheet_names, d.speed));
        assert_eq!(partition(&c), partition(&d));
        let named = |c: &Circuit| {
            c.probes.iter().filter(|p| p.comp > 0).map(|p| c.comps[p.comp as usize - 1]).filter(|k| k.is_some()).collect::<Vec<_>>()
        };
        assert_eq!(named(&c), named(&d));
    }
}

#[test]
fn damaged_files_never_replace_the_circuit() {
    let bytes = file(&random_circuit(5));
    let mut c = random_circuit(6);
    let before = file(&c);
    let mut r = Random(99);
    for cut in 0..bytes.len().min(400) {
        assert!(load(&bytes[..cut], &mut c).is_err());
    }
    for _ in 0..3000 {
        let mut b = bytes.clone();
        let at = r.below(b.len());
        b[at] ^= 1 << r.below(8);
        assert!(load(&b, &mut c).is_err(), "bit flip at {at}");
    }
    let mut longer = bytes.clone();
    longer.push(0);
    assert_eq!(load(&longer, &mut c), Err(LoadError::Length));
    assert_eq!(load(b"LDP1 something else entirely, long enough to be a header .......", &mut c), Err(LoadError::Magic));
    let mut newer = bytes.clone();
    newer[4] = 2;
    assert_eq!(load(&newer, &mut c), Err(LoadError::Version));
    assert_eq!(file(&c), before);
}

/// Any content with a right checksum: loading may refuse, never panic, and
/// whatever it accepts must be safe to simulate.
#[test]
fn hostile_files_are_harmless() {
    let mut c = Box::new(Circuit::new());
    let mut s = Box::new(Sim::new());
    let mut r = Random(4242);
    let mut accepted = 0;
    let files: Vec<_> = (1..=40).map(|seed| file(&random_circuit(seed))).collect();
    for seed in 1..=1500 {
        let mut b = files[seed % 40].clone();
        for _ in 0..1 + r.below(3) {
            let at = 16 + r.below(b.len() - 16);
            b[at] = r.next() as u8;
        }
        let crc = !littlecircuit_engine::format::crc32(!0, &b[16..]);
        b[12..16].copy_from_slice(&crc.to_le_bytes());
        if load(&b, &mut c).is_ok() {
            accepted += 1;
            let mut report = Report::new();
            if check(&c, &mut s, 0, &mut report).is_ok() {
                s.run(2_000, 20_000, &mut ());
            }
            let _ = file(&c);
        }
    }
    println!("accepted {accepted} of 1500 altered files");
    assert!(accepted > 300);
}

// ------------------------------------------------------------------ analysis

#[test]
fn truth_table_of_a_full_adder() {
    let mut p = Plan::new();
    for i in 0..3 {
        p.part(comp(Kind::Switch), &[i]);
    }
    p.part(comp(Kind::FullAdder), &[0, 1, 2, 3, 4]);
    p.part(comp(Kind::Led), &[3]);
    p.part(comp(Kind::Led), &[4]);
    let c = p.place();
    let mut s = build(&c);
    let mut t = Table::new();
    t.prepare(&c, &s).unwrap();
    while t.step(&mut s) {}
    assert_eq!((t.input_count, t.output_count, t.done), (3, 2, 8));
    for row in 0..8usize {
        let n = row.count_ones();
        assert_eq!([t.cell(row, 0), t.cell(row, 1)], [b'0' + (n & 1) as u8, b'0' + (n >> 1) as u8]);
    }
    assert_eq!((t.minterms(0), t.minterms(1)), (Some(0b1001_0110), Some(0b1110_1000)));
    let mut buf = [0; 200];
    let mut w = Window::new(0, &mut buf);
    export::truth_csv(&c, &t, &mut w);
    let n = w.len();
    assert!(std::str::from_utf8(&buf[..n]).unwrap().starts_with("SWITCH_0,SWITCH_1,SWITCH_2,LED_4,LED_5\n0,0,0,0,0\n0,0,1,1,0\n"));
}

#[test]
fn truth_table_refusals() {
    let mut t = Table::new();
    let mut with = |f: &dyn Fn(&mut Plan)| {
        let mut p = Plan::new();
        p.part(comp(Kind::Switch), &[0]);
        f(&mut p);
        let c = p.place();
        t.prepare(&c, &build(&c))
    };
    assert_eq!(with(&|_| {}), Err(TruthError::NoOutputs));
    let led = |p: &mut Plan| drop(p.part(comp(Kind::Led), &[0]));
    assert_eq!(with(&led), Ok(()));
    assert_eq!(with(&|p| (led(p), p.part(comp(Kind::Clock), &[1])).0), Err(TruthError::Sequential));
    assert_eq!(with(&|p| (led(p), p.part(Comp { w: 8, ..comp(Kind::Switch) }, &[1])).0), Err(TruthError::TooManyInputs));
    // A ring that starts unknown stays unknown: X, neither 0 nor a hang.
    let mut p = Plan::new();
    p.part(comp(Kind::Switch), &[0]);
    p.part(comp(Kind::Nand), &[0, 1, 1]);
    p.part(comp(Kind::Led), &[1]);
    let c = p.place();
    let mut s = build(&c);
    t.prepare(&c, &s).unwrap();
    while t.step(&mut s) {}
    assert_eq!((t.cell(0, 0), t.cell(1, 0), t.minterms(0)), (b'1', b'X', None));
}

#[test]
fn waveforms_and_vcd() {
    let mut p = Plan::new();
    let clk = p.part(Comp { data: 50, ..comp(Kind::Clock) }, &[0]);
    let k = p.add(0, comp(Kind::Counter), &[Some(0), None, None, Some(1), None]);
    let mut c = p.place();
    c.comps[clk].set_label("CLK");
    c.probes[0] = littlecircuit_engine::circuit::ProbeRef { comp: clk as u16 + 1, pin: 0 };
    c.probes[1] = littlecircuit_engine::circuit::ProbeRef { comp: k as u16 + 1, pin: 3 };
    let mut s = build(&c);
    let mut a = Box::new(Analyzer::new());
    a.nets[..2].copy_from_slice(&[s.pin_net(0, clk, 0).unwrap(), s.pin_net(0, k, 3).unwrap()]);
    a.widths[..2].copy_from_slice(&[1, 4]);
    a.mode = Mode::Single;
    a.trigger = Trigger { on: Condition::Level, channel: 1, values: [0, 3, 0, 0, 0, 0, 0, 0], care: 0 };
    let nets = a.nets;
    s.watch(nets[..2].iter().copied());
    a.start(0, |n| s.value(n));
    assert_eq!(a.state, State::Armed);
    s.run(1000, 100_000, &mut *a);
    a.advance(s.now);
    assert_eq!((a.state, a.fired), (State::Recording, Some(260)));
    let m = a.measure(0, 0, 1000, 500);
    assert_eq!((m.period, m.duty()), (Some(100), Some(500)));
    // Counter output follows the rising edge by the gate delay.
    assert_eq!(a.delay(0, 1, 350), Some(10));

    // The same bytes come out however the export is cut.
    let mut whole = vec![0; 20_000];
    let mut w = Window::new(0, &mut whole);
    export::vcd(&c, &a, &mut w);
    let n = w.len();
    whole.truncate(n);
    let mut pieces = vec![];
    loop {
        let mut chunk = [0; 113];
        let mut w = Window::new(pieces.len(), &mut chunk);
        export::vcd(&c, &a, &mut w);
        let n = w.len();
        pieces.extend_from_slice(&chunk[..n]);
        if n < chunk.len() {
            break;
        }
    }
    assert_eq!(whole, pieces);
    let text = String::from_utf8(whole).unwrap();
    assert!(text.contains("$var wire 1 ! CLK $end\n$var wire 4 \" COUNT_1.Q $end\n"), "{text}");
    assert!(text.contains("\n#250\n1!\n#260\nb0011 \"\n"), "{text}");
    let mut buf = vec![0; 20_000];
    let mut w = Window::new(0, &mut buf);
    export::wave_csv(&c, &a, &mut w);
    let n = w.len();
    let text = std::str::from_utf8(&buf[..n]).unwrap();
    assert!(text.starts_with("time_ns,CLK,COUNT_1.Q\n0,") && text.contains("\n260,1,3\n"), "{text}");
    let mut w = Window::new(0, &mut buf);
    export::netlist(&c, &s, &mut w);
    let n = w.len();
    let text = std::str::from_utf8(&buf[..n]).unwrap();
    assert!(text.contains("COUNT main/COUNT_1 w=4 delay=10ns CLK=N") && text.contains("EN=open"), "{text}");
}

#[test]
fn select_and_address_pins_take_the_low_bits_of_a_wider_bus() {
    // 4-bit switch on the 2-bit select of a 4-way multiplexer: value 0b0110
    // selects input 2. The data pins still need their exact width.
    let mut p = Plan::new();
    let s = p.part(Comp { w: 4, data: 0b0110, ..comp(Kind::Switch) }, &[4]);
    for i in 0..4 {
        p.part(Comp { data: (i == 2) as u32, ..comp(Kind::Switch) }, &[i]);
    }
    let m = p.part(Comp { n: 2, ..comp(Kind::Mux) }, &[0, 1, 2, 3, 4, 5]);
    let c = p.place();
    let mut sim = Box::new(Sim::new());
    let mut r = Report::new();
    check(&c, &mut sim, 0, &mut r).unwrap();
    assert!(!r.items().iter().any(|d| d.code == Code::Width), "{:?}", r.items());
    settle(&mut sim);
    let out = |sim: &Sim| sim.value(sim.pin_net(0, m, 5).unwrap()).char();
    assert_eq!(out(&sim), b'1');
    sim.set_input(sim.part_of(0, s).unwrap(), 0b0111);
    settle(&mut sim);
    assert_eq!(out(&sim), b'0');

    let mut p = Plan::new();
    p.part(Comp { w: 4, ..comp(Kind::Switch) }, &[0]);
    p.part(comp(Kind::Not), &[0, 1]);
    let mut r = Report::new();
    let refused = check(&p.place(), &mut sim, 0, &mut r).is_err() || r.items().iter().any(|d| d.code == Code::Width);
    assert!(refused, "a gate must not take a wider bus");

    // Neither may the data pins of a multiplexer.
    let mut p = Plan::new();
    p.part(Comp { w: 4, ..comp(Kind::Switch) }, &[0]);
    p.part(comp(Kind::Switch), &[1]);
    p.part(comp(Kind::Mux), &[0, 1, 1, 2]);
    let mut r = Report::new();
    let refused = check(&p.place(), &mut sim, 0, &mut r).is_err() || r.items().iter().any(|d| d.code == Code::Width);
    assert!(refused, "a multiplexer must not take a wider bus as data");
}

#[test]
fn junction_dots_are_where_three_wires_meet() {
    let mut x = 77u32;
    let mut next = |n: u32| {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (x >> 8) % n
    };
    let mut seen = 0;
    for _ in 0..300 {
        let mut c = Box::new(Circuit::new());
        for i in 0..40 {
            let a = (next(12) as u8, next(12) as u8);
            let b = if next(2) == 0 { (next(12) as u8, a.1) } else { (a.0, next(12) as u8) };
            if let Some(w) = Wire::new(next(2) as u8, a, b) {
                c.wires[i] = w;
            }
        }
        let mut sim = Box::new(Sim::new());
        let _ = check(&c, &mut sim, 0, &mut Report::new());
        for (i, w) in c.wires.iter().enumerate().filter(|(_, w)| w.used()) {
            for (e, at) in w.ends().into_iter().enumerate() {
                let n: u32 = c.wires_on(w.sheet).filter(|(_, o)| o.covers(at)).map(|(_, o)| if o.ends_at(at) { 1 } else { 2 }).sum();
                assert_eq!(sim.joint(i, e), n >= 3);
                seen += (n >= 3) as u32;
            }
        }
    }
    assert!(seen > 1000);
}
