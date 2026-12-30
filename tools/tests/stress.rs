use littlecircuit_engine::check::{Report, check};
use littlecircuit_engine::circuit::COMPS;
use littlecircuit_engine::sim::{Halt, Sim, Stop};
use littlecircuit_tools::stress::all;

#[test]
fn stress_circuits_are_what_they_claim() {
    for (name, c) in all() {
        let mut sim = Box::new(Sim::new());
        let mut report = Report::new();
        check(&c, &mut sim, 0, &mut report).unwrap_or_else(|e| panic!("{name}: {e:?} {:?}", report.items().first()));
        sim.run(100, 1_000_000, &mut ());
        for i in 0..sim.part_count as u32 {
            if name != "STRESS" && c.comps[sim.parts[i as usize].comp as usize].kind == littlecircuit_engine::Kind::Switch {
                sim.set_input(i as usize, 1);
            }
        }
        let stop = sim.run(1000, 1_000_000, &mut ());
        match name {
            "STRESS" => {
                assert_eq!((c.used().count(), sim.net_count, stop), (COMPS, COMPS, Stop::Reached));
                assert!(sim.stats.events > 45 * 255, "{:?}", sim.stats);
            }
            "RING" => assert!(stop == Stop::Reached && sim.stats.events > 800, "{:?}", sim.stats),
            _ => assert!(stop == Stop::Halted && matches!(sim.halt, Halt::Delta(_))),
        }
        eprintln!("{name}: {stop:?} {:?}", sim.stats);
    }
}
