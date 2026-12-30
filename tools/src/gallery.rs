//! The sample circuits and the machinery that checks them.
use crate::plan::{Plan, Step, compile};
use littlecircuit_engine::export::Hex;
use littlecircuit_engine::sim::{Halt, Stop};
use littlecircuit_engine::{Bits, Sim};
use std::path::PathBuf;

/// `(file name without extension, source)` in gallery order.
pub fn sources() -> Vec<(String, String)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("gallery");
    let mut list: Vec<_> = std::fs::read_dir(dir)
        .expect("gallery")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
        .map(|p| {
            let stem = p.file_stem().unwrap().to_str().unwrap();
            (stem.to_string(), std::fs::read_to_string(&p).unwrap())
        })
        .collect();
    list.sort();
    list
}

/// Name on the card: 8.3, in gallery order when sorted: `05HALFAD`.
pub fn file_name(stem: &str) -> String {
    let (n, name) = stem.split_once('-').expect("NN-NAME");
    format!("{n}{}", &name[..name.len().min(6)])
}

pub fn plan(stem: &str) -> Plan {
    let (_, text) = sources().into_iter().find(|(n, _)| n.ends_with(&format!("-{stem}"))).unwrap_or_else(|| panic!("no sample {stem}"));
    compile(&text).unwrap_or_else(|e| panic!("{stem}: {e}"))
}

/// A sample being simulated without the user interface.
pub struct Bench {
    pub plan: Plan,
    pub sim: Box<Sim>,
}

impl Bench {
    pub fn new(plan: Plan) -> Self {
        let mut sim = Box::new(Sim::new());
        sim.build(&plan.circuit, 0).expect("build");
        Self { plan, sim }
    }
    fn slot(&self, label: &str) -> Result<usize, String> {
        let c = &self.plan.circuit;
        c.on_sheet(0)
            .find(|(_, k)| k.label() == label && (k.kind.is_input() || k.kind.is_display()))
            .map(|(i, _)| i)
            .ok_or(format!("no input or display {label}"))
    }
    pub fn set(&mut self, label: &str, v: u16) {
        let i = self.slot(label).unwrap();
        let part = self.sim.part_of(0, i).unwrap();
        self.sim.set_input(part, v);
    }
    pub fn run(&mut self, ns: u64) {
        let until = self.sim.now + ns;
        assert_eq!(self.sim.run(until, 1_000_000, &mut ()), Stop::Reached, "{:?}", self.sim.halt);
        assert_eq!(self.sim.halt, Halt::No);
    }
    pub fn get(&self, label: &str) -> Bits {
        let i = self.slot(label).unwrap();
        self.sim.value(self.sim.pin_net(0, i, 0).unwrap())
    }
    pub fn text(&self, label: &str) -> String {
        let k = &self.plan.circuit.comps[self.slot(label).unwrap()];
        let w = self.plan.circuit.pin(k, 0).width;
        let v = self.get(label);
        if w == 1 { (v.char() as char).to_string() } else { Hex(v, w).to_string() }
    }
    /// Run the test lines of the sample.
    pub fn check(&mut self) -> Result<usize, String> {
        let mut checked = 0;
        for (n, step) in self.plan.steps.clone().iter().enumerate() {
            match step {
                Step::Set(list) => list.iter().for_each(|(a, v)| self.set(a, *v)),
                Step::Run(ns) => self.run(*ns),
                Step::Expect(list) => {
                    for (a, v) in list {
                        self.slot(a)?;
                        if self.text(a) != *v {
                            return Err(format!("step {n}: {a} = {} instead of {v} at {}", self.text(a), self.sim.now));
                        }
                        checked += 1;
                    }
                }
            }
        }
        Ok(checked)
    }
}
