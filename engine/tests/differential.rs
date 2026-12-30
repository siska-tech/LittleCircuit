//! Random circuits: the engine against the reference simulator.
mod common;
use common::*;
use littlecircuit_engine::kind::ALL;
use littlecircuit_engine::sim::{Halt, Stop};
use littlecircuit_engine::{Comp, Kind};

/// Kinds that do something in a simulation.
fn active() -> Vec<Kind> {
    ALL.into_iter().filter(|k| !matches!(k, Kind::NetLabel | Kind::Text | Kind::Sub | Kind::InPort | Kind::OutPort)).collect()
}

fn random_comp(r: &mut Random, kind: Kind) -> (Comp, Vec<u16>) {
    let mut k = kind.defaults();
    let (lo, hi) = kind.n_range();
    k.n = lo + r.below((hi - lo + 1).min(5) as usize) as u8;
    k.w = [1, 1, 4, 8, 16][r.below(5)];
    k.flags = r.next() as u8 & 7;
    if kind.has_delay() {
        k.delay = [0, 1, 1, 3, 10][r.below(5)];
    }
    k.data = match kind {
        Kind::Clock => 5 + r.below(40) as u32,
        Kind::Rom => 0,
        _ => r.next() as u32 & 0xffff,
    };
    k.sanitize();
    let rom = if kind == Kind::Rom { (0..1usize << k.n).map(|_| r.next() as u16).collect() } else { vec![] };
    (k, rom)
}

/// Fill a sheet with random parts. Nets have a width; most pins take a net of
/// their own width, some do not, some stay open.
fn random_sheet(r: &mut Random, plan: &mut Plan, sheet: usize, parts: usize, kinds: &[Kind], widths: &mut Vec<u8>) {
    for _ in 0..parts {
        let kind = kinds[r.below(kinds.len())];
        let (k, rom) = random_comp(r, kind);
        let nets: Vec<Option<usize>> = (0..k.fixed_pin_count())
            .map(|p| {
                let pin = k.fixed_pin(p);
                if r.chance(4) {
                    return None;
                }
                let same: Vec<usize> = (0..widths.len()).filter(|&n| widths[n] == pin.width).collect();
                // Outputs mostly start a net; sometimes they share one.
                let fresh = same.is_empty() || if pin.out { r.chance(88) } else { r.chance(8) };
                if fresh {
                    widths.push(pin.width);
                    Some(widths.len() - 1)
                } else if r.chance(3) {
                    Some(r.below(widths.len()))
                } else {
                    Some(same[r.below(same.len())])
                }
            })
            .collect();
        let at = plan.add(sheet, k, &nets);
        plan.sheets[sheet][at].rom = rom;
    }
}

fn pins(plan: &Plan) -> usize {
    plan.sheets.iter().flatten().map(|i| i.nets.iter().flatten().count() + 1).sum()
}

fn compare(seed: u64, plan: &Plan, steps: usize, r: &mut Random) -> (bool, u64) {
    let c = plan.place();
    let mut s = build(&c);
    let mut reference = Reference::new(plan, &c);
    let inputs: Vec<usize> = (0..plan.sheets[0].len()).filter(|&i| matches!(plan.sheets[0][i].comp.kind, Kind::Switch | Kind::Button)).collect();
    let mut now = 0;
    for step in 0..steps {
        if !inputs.is_empty() && step > 0 {
            for _ in 0..1 + r.below(2) {
                let i = inputs[r.below(inputs.len())];
                let v = r.next() as u16 & littlecircuit_engine::logic::mask(plan.sheets[0][i].comp.w);
                s.set_input(s.part_of(0, i).unwrap(), v);
                reference.set_input(reference.main[i].unwrap(), v as u32);
            }
        }
        now += r.below(60) as u64;
        let settled = reference.run(now, 256);
        // A small budget now and then: stopping early must not matter.
        let budget = if r.chance(30) { 3 } else { 1_000_000 };
        let stop = loop {
            match s.run(now, budget, &mut ()) {
                Stop::Budget => continue,
                other => break other,
            }
        };
        assert_eq!(settled, stop == Stop::Reached, "seed {seed}: {stop:?} {:?}", s.halt);
        if !settled {
            assert!(matches!(s.halt, Halt::Delta(_)));
            return (false, s.stats.events);
        }
        assert_eq!(s.next_time(), reference.next_time(), "seed {seed} step {step}: next event");
        // Every net of every instance, through the engine's own lookup.
        for (at, (path, net)) in reference.index.iter().enumerate() {
            if *net == usize::MAX {
                continue;
            }
            let instance = path.iter().fold(0, |i, &comp| s.child(i, slot(plan, i, &s, comp)).unwrap());
            let sheet = s.instances[instance].sheet as usize;
            let base: usize = plan.sheets[..sheet].iter().map(Vec::len).sum();
            let (item, pin) = plan.sheets[sheet]
                .iter()
                .enumerate()
                .find_map(|(i, item)| item.nets.iter().position(|n| *n == Some(*net)).map(|p| (i, p)))
                .unwrap();
            let v = s.value(s.pin_net(instance, base + item, pin).unwrap());
            let got: Vec<char> = (0..16).map(|b| v.lane(b).char() as char).collect();
            assert_eq!(got, reference.nets[at], "seed {seed} step {step} t={now}: net n{net} of {path:?}");
        }
    }
    (true, s.stats.events)
}

/// Slot of the `comp`-th item of the sheet that `instance` shows.
fn slot(plan: &Plan, instance: usize, s: &littlecircuit_engine::Sim, comp: usize) -> usize {
    let sheet = s.instances[instance].sheet as usize;
    plan.sheets[..sheet].iter().map(Vec::len).sum::<usize>() + comp
}

fn cases(default: u64) -> u64 {
    std::env::var("CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

#[test]
fn flat_circuits() {
    let kinds = active();
    let (mut settled, mut events, mut done) = (0, 0, 0);
    for seed in 1..=cases(12_000) {
        let mut r = Random::seed(seed ^ 0x9e37_79b9_7f4a_7c15);
        let mut plan = Plan::new();
        let parts = 2 + r.below(24);
        random_sheet(&mut r, &mut plan, 0, parts, &kinds, &mut vec![]);
        if pins(&plan) > 256 {
            continue;
        }
        let (ok, n) = compare(seed, &plan, 8, &mut r);
        done += 1;
        settled += ok as u64;
        events += n;
    }
    println!("flat: {done} circuits, {settled} settled, {events} events");
    assert!(settled * 10 > done * 8, "most random circuits should settle: {settled} of {done}");
}

/// Every kind, alone, with switches on every input: millions of input
/// patterns are out of reach, so random ones, including X and Z.
#[test]
fn single_parts() {
    let mut seed = 0;
    for kind in active() {
        for _ in 0..cases(60) {
            seed += 1;
            let mut r = Random::seed(seed ^ 0xd1b5_4a32_d192_ed03);
            let (k, rom) = random_comp(&mut r, kind);
            let mut plan = Plan::new();
            let nets: Vec<Option<usize>> = (0..k.fixed_pin_count()).map(Some).collect();
            let at = plan.add(0, k, &nets);
            plan.sheets[0][at].rom = rom;
            for p in 0..k.fixed_pin_count() {
                let pin = k.fixed_pin(p);
                if pin.out {
                    continue;
                }
                let w = [1, 4, 8, 16].into_iter().find(|w| *w >= pin.width).unwrap();
                let (a, b) = (100 + 3 * p, 101 + 3 * p);
                // Sometimes through a tri-state driver, so the pin can float.
                if r.chance(25) {
                    plan.part(Comp { w, ..Kind::Switch.defaults() }, &[a]);
                    plan.part(Kind::Switch.defaults(), &[b]);
                    plan.part(Comp { w, delay: 0, ..Kind::Tri.defaults() }, &[a, b, p]);
                } else {
                    plan.part(Comp { w, ..Kind::Switch.defaults() }, &[p]);
                }
            }
            compare(seed, &plan, 40, &mut r);
        }
    }
}

/// Subcircuits: random sheets with ports, used several times and nested.
#[test]
fn hierarchical_circuits() {
    let kinds = active();
    let (mut settled, mut done) = (0, 0);
    for seed in 1..=cases(2_000) {
        let mut r = Random::seed(seed ^ 0xa076_1d64_78bd_642f);
        let mut plan = Plan::new();
        plan.sheets = vec![vec![]; 3];
        for sheet in [2, 1, 0] {
            let mut widths = vec![];
            if sheet != 0 {
                for kind in [Kind::InPort, Kind::OutPort] {
                    for _ in 0..1 + r.below(3) {
                        let w = [1, 4, 8][r.below(3)];
                        widths.push(w);
                        plan.add(sheet, Comp { w, ..kind.defaults() }, &[Some(widths.len() - 1)]);
                    }
                }
            }
            let parts = 2 + r.below(5);
            random_sheet(&mut r, &mut plan, sheet, parts, &kinds, &mut widths);
            for inner in sheet + 1..3 {
                for _ in 0..r.below(3) {
                    let ports: Vec<u8> = [Kind::InPort, Kind::OutPort]
                        .into_iter()
                        .flat_map(|k| plan.sheets[inner].iter().filter(move |i| i.comp.kind == k).map(|i| i.comp.w))
                        .collect();
                    let nets: Vec<Option<usize>> = ports
                        .iter()
                        .map(|w| {
                            let same: Vec<usize> = (0..widths.len()).filter(|&n| widths[n] == *w).collect();
                            if same.is_empty() || r.chance(30) {
                                widths.push(*w);
                                Some(widths.len() - 1)
                            } else {
                                Some(same[r.below(same.len())])
                            }
                        })
                        .collect();
                    plan.add(sheet, Comp { n: inner as u8, ..Kind::Sub.defaults() }, &nets);
                }
            }
        }
        // Ports of one sheet that share a net would join two outer nets; the
        // reference does not model that, the engine tests do separately.
        if pins(&plan) > 256 {
            continue;
        }
        done += 1;
        settled += compare(seed, &plan, 6, &mut r).0 as u32;
    }
    println!("hierarchical: {done} circuits, {settled} settled");
    assert!(done > cases(2_000) * 8 / 10 && settled * 10 > done as u32 * 7);
}
