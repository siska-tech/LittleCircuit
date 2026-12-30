//! A tiny netlist language for tests, and a second simulator written from
//! SIMULATION-SEMANTICS.md: one character per bit, no event queue structure,
//! no incremental evaluation. It shares no code with the engine.
#![allow(dead_code)]
use littlecircuit_engine::circuit::Circuit;
use littlecircuit_engine::sim::Sim;
use littlecircuit_engine::{Comp, Kind};

#[derive(Clone)]
pub struct Item {
    pub comp: Comp,
    /// Net of each pin; None = left open.
    pub nets: Vec<Option<usize>>,
    pub rom: Vec<u16>,
}

/// Sheets of components with intended connections. `place` draws them with
/// one net label per connected pin.
#[derive(Clone, Default)]
pub struct Plan {
    pub sheets: Vec<Vec<Item>>,
}

impl Plan {
    pub fn new() -> Self {
        Self { sheets: vec![vec![]] }
    }
    pub fn add(&mut self, sheet: usize, comp: Comp, nets: &[Option<usize>]) -> usize {
        while self.sheets.len() <= sheet {
            self.sheets.push(vec![]);
        }
        self.sheets[sheet].push(Item { comp, nets: nets.to_vec(), rom: vec![] });
        self.sheets[sheet].len() - 1
    }
    /// Add to the main sheet with every pin connected; returns its slot.
    pub fn part(&mut self, comp: Comp, nets: &[usize]) -> usize {
        self.add(0, comp, &nets.iter().map(|&n| Some(n)).collect::<Vec<_>>())
    }
    /// Draw it. Slots of the main sheet equal the indices returned by `add`.
    pub fn place(&self) -> Box<Circuit> {
        let mut c = Box::new(Circuit::new());
        let mut slot = 0;
        let mut words = 0;
        for (sheet, items) in self.sheets.iter().enumerate() {
            for (i, item) in items.iter().enumerate() {
                let (x, y) = (4 + (i % 12) as u8 * 20, 4 + (i / 12) as u8 * 26);
                let mut k = Comp { x, y, sheet: sheet as u8, ..item.comp };
                if k.kind == Kind::Rom {
                    k.data = words as u32;
                    c.words[words..words + item.rom.len()].copy_from_slice(&item.rom);
                    words += item.rom.len();
                }
                c.comps[slot] = k;
                slot += 1;
            }
        }
        c.refresh_ports();
        let mut base = 0;
        for items in &self.sheets {
            for (i, item) in items.iter().enumerate() {
                let k = c.comps[base + i];
                for (pin, net) in item.nets.iter().enumerate() {
                    let Some(net) = net else { continue };
                    let (px, py) = c.pin_at(&k, pin);
                    let mut label = Comp { x: px, y: py - 1, sheet: k.sheet, ..Kind::NetLabel.defaults() };
                    label.set_label(&format!("n{net}"));
                    c.comps[slot] = label;
                    slot += 1;
                }
            }
            base += items.len();
        }
        c
    }
}

pub fn build(c: &Circuit) -> Box<Sim> {
    let mut s = Box::new(Sim::new());
    s.build(c, 0).unwrap();
    s
}

/// Value of a component pin as text, most significant bit first.
pub fn show(s: &Sim, comp: usize, pin: usize, w: u8) -> String {
    let v = s.value(s.pin_net(0, comp, pin).unwrap());
    (0..w).rev().map(|i| v.lane(i).char() as char).collect()
}

// ------------------------------------------------------- reference simulator

type Word = Vec<char>;

struct RefPart {
    comp: Comp,
    rom: Vec<u16>,
    nets: Vec<Option<usize>>,
    inputs: usize,
    state: Word,
    ram: Vec<Word>,
    last: char,
    data: u32,
    out: Vec<Word>,
    next: Vec<Option<(u64, Word)>>,
}

pub struct Reference {
    parts: Vec<RefPart>,
    pub nets: Vec<Word>,
    pub now: u64,
    /// Part index of each main-sheet component.
    pub main: Vec<Option<usize>>,
    /// Net index of (path, sheet net).
    pub index: Vec<(Vec<usize>, usize)>,
}

fn known(v: u32, w: usize) -> Word {
    (0..w).map(|i| if v >> i & 1 == 1 { '1' } else { '0' }).collect()
}
fn number(w: &[char]) -> Option<usize> {
    w.iter().enumerate().try_fold(0, |n, (i, c)| match c {
        '0' => Some(n),
        '1' => Some(n | 1 << i),
        _ => None,
    })
}
/// Numbers the partly unknown word could be.
fn candidates(w: &[char]) -> Vec<usize> {
    (0..1usize << w.len()).filter(|n| w.iter().enumerate().all(|(i, c)| *c == 'X' || (*c == '1') == (n >> i & 1 == 1))).collect()
}
fn either(a: &[char], b: &[char]) -> Word {
    a.iter().zip(b).map(|(x, y)| if x == y { *x } else { 'X' }).collect()
}
fn choose(control: char, yes: &[char], no: &[char]) -> Word {
    match control {
        '1' => yes.to_vec(),
        '0' => no.to_vec(),
        _ => either(yes, no),
    }
}
fn invert(w: &[char]) -> Word {
    w.iter().map(|c| [('0', '1'), ('1', '0')].iter().find(|p| p.0 == *c).map_or('X', |p| p.1)).collect()
}
/// Sum and carry by enumerating the carry chain.
fn plus(a: &[char], b: &[char], mut carry: char) -> (Word, char) {
    let mut sum = vec![];
    for (&x, &y) in a.iter().zip(b) {
        let three = [x, y, carry];
        sum.push(if three.contains(&'X') { 'X' } else { ['0', '1'][three.iter().filter(|c| **c == '1').count() % 2] });
        carry = match (three.iter().filter(|c| **c == '1').count(), three.iter().filter(|c| **c == '0').count()) {
            (2.., _) => '1',
            (_, 2..) => '0',
            _ => 'X',
        };
    }
    (sum, carry)
}
fn gate(kind: Kind, bits: &[char]) -> char {
    let ones = bits.iter().filter(|c| **c == '1').count();
    let r = match kind {
        Kind::And | Kind::Nand if bits.contains(&'0') => '0',
        Kind::Or | Kind::Nor if ones > 0 => '1',
        _ if bits.contains(&'X') => 'X',
        Kind::And | Kind::Nand => '1',
        Kind::Or | Kind::Nor => '0',
        _ => ['0', '1'][ones % 2],
    };
    if matches!(kind, Kind::Nand | Kind::Nor | Kind::Xnor) { invert(&[r])[0] } else { r }
}
fn zero(w: &[char]) -> char {
    if w.contains(&'1') {
        '0'
    } else if w.contains(&'X') {
        'X'
    } else {
        '1'
    }
}

impl Reference {
    pub fn new(plan: &Plan, circuit: &Circuit) -> Self {
        let mut r = Self { parts: vec![], nets: vec![], now: 0, main: vec![], index: vec![] };
        // Expand recursively: `bound` maps port order to outer nets.
        fn expand(r: &mut Reference, plan: &Plan, c: &Circuit, sheet: usize, path: &[usize], bound: &[Option<usize>]) {
            let items = &plan.sheets[sheet];
            let mut names: Vec<(usize, usize)> = vec![];
            // Ports in pin order: inputs, then outputs, each by position,
            // which is the order they were added.
            if !path.is_empty() {
                let ports = [Kind::InPort, Kind::OutPort].into_iter().flat_map(|k| items.iter().filter(move |i| i.comp.kind == k));
                for (item, outer) in ports.zip(bound) {
                    if let (Some(inner), Some(outer)) = (item.nets[0], outer) {
                        names.push((inner, *outer));
                    }
                }
            }
            let mut net_of = |r: &mut Reference, n: usize| -> usize {
                if let Some(p) = names.iter().find(|p| p.0 == n) {
                    return p.1;
                }
                r.nets.push(vec!['Z'; 16]);
                r.index.push((path.to_vec(), n));
                names.push((n, r.nets.len() - 1));
                r.nets.len() - 1
            };
            for (i, item) in items.iter().enumerate() {
                let k = item.comp;
                let mut nets: Vec<Option<usize>> = item.nets.iter().map(|n| n.map(|n| net_of(r, n))).collect();
                if k.kind == Kind::Sub {
                    // Open pins still need a net inside; keep None.
                    let inner: Vec<usize> = path.iter().copied().chain([i]).collect();
                    expand(r, plan, c, k.n as usize, &inner, &nets);
                    if path.is_empty() {
                        r.main.push(None);
                    }
                    continue;
                }
                if matches!(k.kind, Kind::InPort | Kind::OutPort) && !path.is_empty() {
                    continue;
                }
                let inputs = (0..nets.len()).filter(|&p| !k.fixed_pin(p).out).count();
                // An unconnected output drives a net of its own.
                for net in nets.iter_mut().skip(inputs) {
                    if net.is_none() {
                        r.nets.push(vec!['Z'; 16]);
                        r.index.push((path.to_vec(), usize::MAX));
                        *net = Some(r.nets.len() - 1);
                    }
                }
                let init = if k.flags & 1 != 0 { 'X' } else { '0' };
                let outs = nets.len() - inputs;
                if path.is_empty() {
                    r.main.push(Some(r.parts.len()));
                }
                r.parts.push(RefPart {
                    comp: k,
                    rom: item.rom.clone(),
                    inputs,
                    state: vec![init; k.w as usize],
                    ram: if k.kind == Kind::Ram { vec![vec![init; k.w as usize]; 1 << k.n] } else { vec![] },
                    last: '?',
                    data: if k.kind == Kind::InPort { 0 } else { k.data },
                    out: (0..outs).map(|o| vec!['X'; k.fixed_pin(inputs + o).width as usize]).collect(),
                    next: vec![None; outs],
                    nets,
                });
            }
        }
        expand(&mut r, plan, circuit, 0, &[], &[]);
        r.resolve();
        r.evaluate(true);
        r
    }

    fn resolve(&mut self) {
        for net in 0..self.nets.len() {
            for bit in 0..16 {
                let (mut strong, mut weak) = (vec![], vec![]);
                for p in &self.parts {
                    for (o, value) in p.out.iter().enumerate() {
                        if p.nets[p.inputs + o] == Some(net)
                            && let Some(&c) = value.get(bit)
                            && c != 'Z'
                        {
                            if matches!(p.comp.kind, Kind::PullUp | Kind::PullDown) { weak.push(c) } else { strong.push(c) }
                        }
                    }
                }
                let list = if strong.is_empty() { weak } else { strong };
                self.nets[net][bit] = match list.first() {
                    None => 'Z',
                    Some(&c) if list.iter().all(|x| *x == c) => c,
                    _ => 'X',
                };
            }
        }
    }

    fn evaluate(&mut self, start: bool) {
        for i in 0..self.parts.len() {
            if self.parts[i].comp.kind == Kind::Clock && !start {
                continue;
            }
            let input: Vec<Word> = {
                let p = &self.parts[i];
                (0..p.inputs)
                    .map(|k| {
                        let pin = p.comp.fixed_pin(k);
                        let open = match (p.comp.kind, pin.name) {
                            (_, "EN") if p.comp.kind != Kind::Tri => '1',
                            (_, "RST" | "LD") => '0',
                            (Kind::Adder, "CI") => '0',
                            _ => 'X',
                        };
                        let value = p.nets[k].map_or(vec![open; 16], |n| self.nets[n].clone());
                        value[..pin.width as usize].iter().map(|c| if *c == 'Z' { 'X' } else { *c }).collect()
                    })
                    .collect()
            };
            let results = self.parts[i].compute(&input);
            let delay = self.parts[i].comp.delay as u64;
            let p = &mut self.parts[i];
            for (o, value) in results.into_iter().enumerate() {
                if p.next[o].as_ref().is_some_and(|n| n.1 == value) {
                    continue;
                }
                p.next[o] = if value == p.out[o] { None } else { Some((self.now + delay, value)) };
            }
        }
    }

    pub fn set_input(&mut self, part: usize, value: u32) {
        self.parts[part].data = value;
        let w = self.parts[part].comp.w as usize;
        let value = known(value, w);
        let p = &mut self.parts[part];
        if p.next[0].as_ref().is_none_or(|n| n.1 != value) {
            p.next[0] = if value == p.out[0] { None } else { Some((self.now, value)) };
        }
    }

    pub fn next_time(&self) -> Option<u64> {
        self.parts.iter().flat_map(|p| p.next.iter().flatten().map(|n| n.0)).min()
    }

    /// False if an instant did not settle within `deltas` rounds.
    pub fn run(&mut self, until: u64, deltas: usize) -> bool {
        let mut rounds = 0;
        while let Some(t) = self.next_time().filter(|t| *t <= until) {
            rounds = if t > self.now { 1 } else { rounds + 1 };
            if rounds > deltas {
                return false;
            }
            self.now = t;
            for p in &mut self.parts {
                for o in 0..p.out.len() {
                    if p.next[o].as_ref().is_some_and(|n| n.0 == t) {
                        p.out[o] = p.next[o].take().unwrap().1;
                        if p.comp.kind == Kind::Clock {
                            p.next[o] = Some((t + p.data as u64, invert(&p.out[o])));
                        }
                    }
                }
            }
            self.resolve();
            self.evaluate(false);
        }
        self.now = until;
        true
    }
}

impl RefPart {
    fn compute(&mut self, i: &[Word]) -> Vec<Word> {
        let k = self.comp;
        let w = k.w as usize;
        let bit = |c: char| vec![c];
        let pick = |choices: Vec<Word>| choices.into_iter().reduce(|a, b| either(&a, &b)).unwrap();
        match k.kind {
            Kind::Switch | Kind::Button | Kind::Const | Kind::InPort => vec![known(self.data, w)],
            Kind::Power | Kind::PullUp => vec![known(0xffff, w)],
            Kind::Ground | Kind::PullDown => vec![known(0, w)],
            Kind::Clock => vec![known((k.flags >> 2 & 1) as u32, 1)],
            Kind::Buffer => vec![i[0].clone()],
            Kind::Not => vec![invert(&i[0])],
            Kind::And | Kind::Nand | Kind::Or | Kind::Nor | Kind::Xor | Kind::Xnor => {
                vec![(0..w).map(|b| gate(k.kind, &i.iter().map(|x| x[b]).collect::<Vec<_>>())).collect()]
            }
            Kind::Tri => vec![match i[1][0] {
                '1' => i[0].clone(),
                '0' => vec!['Z'; w],
                _ => vec!['X'; w],
            }],
            Kind::Mux => vec![pick(candidates(&i[1 << k.n]).into_iter().map(|s| i[s].clone()).collect())],
            Kind::Demux | Kind::Decoder => {
                let (data, select) = if k.kind == Kind::Demux { (i[0].clone(), &i[1]) } else { (i[1].clone(), &i[0]) };
                let off = vec!['0'; data.len()];
                let all = candidates(select);
                let y = |o: usize| pick(all.iter().map(|&s| if s == o { data.clone() } else { off.clone() }).collect());
                (0..1 << k.n).map(y).collect()
            }
            Kind::Encoder => {
                let (mut code, mut valid) = (known(0, k.n as usize), bit('0'));
                for (at, x) in i.iter().enumerate() {
                    code = choose(x[0], &known(at as u32, k.n as usize), &code);
                    valid = choose(x[0], &['1'], &valid);
                }
                vec![code, valid]
            }
            Kind::HalfAdder => vec![bit(gate(Kind::Xor, &[i[0][0], i[1][0]])), bit(gate(Kind::And, &[i[0][0], i[1][0]]))],
            Kind::FullAdder | Kind::Adder => {
                let (s, c) = plus(&i[0], &i[1], i[2][0]);
                vec![s, bit(c)]
            }
            Kind::Comparator => {
                let (mut gt, mut lt) = ('0', '0');
                for b in 0..w {
                    let (x, y) = (i[0][b], i[1][b]);
                    let differ = gate(Kind::Xor, &[x, y]);
                    gt = choose(differ, &[x], &[gt])[0];
                    lt = choose(differ, &[y], &[lt])[0];
                }
                let same: Word = (0..w).map(|b| gate(Kind::Xor, &[i[0][b], i[1][b]])).collect();
                vec![bit(gt), bit(zero(&same)), bit(lt)]
            }
            Kind::Splitter => i[0].chunks(w / k.n as usize).map(|c| c.to_vec()).collect(),
            Kind::Joiner => vec![i.concat()],
            Kind::Rom => vec![pick(candidates(&i[0]).into_iter().map(|a| known(self.rom[a] as u32, w)).collect())],
            Kind::Alu => {
                let (a, b) = (&i[0], &i[1]);
                let each = |g: Kind| (0..w).map(|n| gate(g, &[a[n], b[n]])).collect::<Word>();
                let (y, c) = match number(&i[2]) {
                    None => (vec!['X'; w], 'X'),
                    Some(0) => plus(a, b, '0'),
                    Some(1) => plus(a, &invert(b), '1'),
                    Some(2) => (each(Kind::And), '0'),
                    Some(3) => (each(Kind::Or), '0'),
                    Some(4) => (each(Kind::Xor), '0'),
                    Some(5) => (invert(a), '0'),
                    Some(6) => ([&['0'], &a[..w - 1]].concat(), a[w - 1]),
                    Some(_) => ([&a[1..], &['0']].concat(), a[0]),
                };
                let z = zero(&y);
                vec![y, bit(z), bit(c)]
            }
            Kind::SrLatch | Kind::DLatch => {
                let (a, b) = (i[0][0], i[1][0]);
                if a != 'X' && b != 'X' {
                    self.last = 'L';
                }
                if self.last == 'L' {
                    self.state = match (k.kind, a, b) {
                        (Kind::DLatch, ..) => choose(b, &[a], &self.state),
                        (_, _, '0') => choose(a, &['1'], &self.state),
                        (_, '0', _) => choose(b, &['0'], &self.state),
                        _ => bit('X'),
                    };
                }
                if k.kind == Kind::SrLatch && a == '1' && b == '1' {
                    return vec![bit('0'), bit('0')];
                }
                vec![self.state.clone(), invert(&self.state)]
            }
            Kind::Dff | Kind::Tff | Kind::Jkff | Kind::Register | Kind::ShiftReg | Kind::Counter | Kind::ProgCounter | Kind::Ram => {
                let named = |name: &str| (0..self.inputs).find(|&p| k.fixed_pin(p).name == name).map(|p| i[p].clone());
                let mut clk = named("CLK").unwrap()[0];
                if k.flags & 2 != 0 {
                    clk = invert(&[clk])[0];
                }
                // '1' = edge, '0' = none, 'X' = perhaps.
                let edge = match (self.last, clk) {
                    ('?', _) => '0',
                    ('0', '1') => '1',
                    ('0', 'X') | ('X', '1') => 'X',
                    _ => '0',
                };
                if self.last != '?' || clk != 'X' {
                    self.last = clk;
                }
                if k.kind == Kind::Ram {
                    let write = gate(Kind::And, &[edge, i[2][0]]);
                    let cells = candidates(&i[0]);
                    let sure = if cells.len() == 1 { write } else if write == '0' { '0' } else { 'X' };
                    for &a in &cells {
                        self.ram[a] = choose(sure, &i[1], &self.ram[a]);
                    }
                    return vec![pick(cells.iter().map(|&a| self.ram[a].clone()).collect())];
                }
                let q = self.state.clone();
                let up = || plus(&q, &known(0, w), '1').0;
                let next = match k.kind {
                    Kind::Dff | Kind::Register => i[0].clone(),
                    Kind::Tff => choose(i[0][0], &invert(&q), &q),
                    Kind::Jkff => {
                        let on = choose(i[2][0], &invert(&q), &['1']);
                        choose(i[0][0], &on, &choose(i[2][0], &['0'], &q))
                    }
                    Kind::ShiftReg => [&[i[0][0]], &q[..w - 1]].concat(),
                    Kind::Counter => up(),
                    _ => choose(i[1][0], &i[0], &up()),
                };
                let en = named("EN").map_or('1', |e| e[0]);
                self.state = choose(edge, &choose(en, &next, &q), &q);
                self.state = choose(named("RST").unwrap()[0], &known(0, w), &self.state);
                let q = self.state.clone();
                match k.kind {
                    Kind::Dff | Kind::Tff | Kind::Jkff => vec![q.clone(), invert(&q)],
                    Kind::ShiftReg => vec![q.clone(), bit(q[w - 1])],
                    Kind::Counter => vec![q.clone(), bit(gate(Kind::And, &[zero(&invert(&q)), en]))],
                    _ => vec![q],
                }
            }
            _ => vec![],
        }
    }
}

/// xorshift64*: repeatable across platforms.
pub struct Random(pub u64);
impl Random {
    pub fn seed(n: u64) -> Self {
        Self(n.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 16
    }
    pub fn below(&mut self, n: usize) -> usize {
        self.next() as usize % n
    }
    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}
