// Mutation test of the engine: plant one fault at a time in a copy
// (target/mutate) and see whether the engine tests notice it.
//
//   node tools/mutate.cjs
//
// The faults were chosen by hand where a mistake would be plausible; the
// share found is not a coverage figure.
const fs = require('node:fs'), path = require('node:path'), { spawnSync } = require('node:child_process');
const root = path.resolve(__dirname, '..'), copy = path.join(root, 'target/mutate');
const M = [
  ['sim.rs', 'Kind::And | Kind::Nand => r.and(x)', 'Kind::And | Kind::Nand => r.or(x)', 'AND computes OR'],
  ['sim.rs', '_ => r.xor(x),', '_ => r.or(x),', 'XOR computes OR'],
  ['sim.rs', 'Kind::Nand | Kind::Nor | Kind::Xnor) { r.not()', 'Kind::Nand | Kind::Nor) { r.not()', 'XNOR not inverted'],
  ['sim.rs', "b'0' => Bits::Z,", "b'0' => Bits::ZERO,", 'disabled tri-state drives 0'],
  ['sim.rs', 'self.now + p.delay as u64', 'self.now + (p.delay as u64).saturating_sub(1)', 'delay one short'],
  ['sim.rs', '(0, 2) | (2, 1) => Edge::Maybe', '(0, 2) | (2, 1) => Edge::No', 'uncertain edges ignored'],
  ['sim.rs', '(0, 1) => Edge::Yes', '(0, 1) | (2, 1) => Edge::Yes', 'X to 1 is a certain edge'],
  ['sim.rs', 'if p.flags & kind::FALLING != 0 && now < 2', 'if false && now < 2', 'falling edge option ignored'],
  ['sim.rs', 'p.state = when(rst, Bits::ZERO, p.state).trim(p.w);', 'p.state = p.state.trim(p.w);', 'reset ignored'],
  ['sim.rs', 'let next = when(en, next, q);', '', 'enable ignored'],
  ['sim.rs', 'when(k, q.not(), one)', 'when(k, one, one)', 'JK does not toggle'],
  ['sim.rs', 'conflict |= c;', '', 'bus conflicts not reported'],
  ['sim.rs', 'strong.pulled(weak)', 'strong', 'pull resistors ignored'],
  ['sim.rs', '1 => Bits::add(a, b.not(), Bits::known(1), w)', '1 => Bits::add(a, b.not(), Bits::ZERO, w)', 'ALU subtracts one too many'],
  ['sim.rs', '6 => (a.shl(1), a.lane(w - 1))', '6 => (a.shl(1), a.lane(0))', 'wrong carry of a left shift'],
  ['sim.rs', 'if certain { data } else { data.merge(*cell) }', 'data', 'uncertain RAM write is certain'],
  ['sim.rs', "if edge != Edge::No && we.char() != b'0'", 'if edge != Edge::No', 'RAM write enable ignored'],
  ['sim.rs', 'self.put(&p, 2, lt);', 'self.put(&p, 2, gt);', 'comparator less = greater'],
  ['sim.rs', 'code = when(x, Bits::known(i as u16), code);', 'code = when(x, Bits::known(i as u16), Bits::ZERO);', 'encoder forgets lower lines'],
  ['sim.rs', 'if both { Bits::ZERO } else { q.not() }', 'q.not()', 'SR latch with S = R = 1'],
  ['sim.rs', 'self.unqueue(at - 1);', 'if value != self.out_value[o] { self.unqueue(at - 1) } else { return }', 'short pulse is not cancelled'],
  ['sim.rs', 'child += 1;', '', 'heap takes the wrong child'],
  ['sim.rs', 'if w.sheet == sheet && w.covers(p)', 'if w.covers(p)', 'wires of other sheets connect'],
  ['sim.rs', '>= 2 {\n                    self.joints', '>= 3 {\n                    self.joints', 'junction dot missing'],
  ['sim.rs', 'const MAX_DELTA: u16 = 256', 'const MAX_DELTA: u16 = u16::MAX', 'zero-delay loop limit much higher'],
  ['circuit.rs', '1 => (h - y, x)', '1 => (y, x)', 'rotation mirrors the pins'],
  ['circuit.rs', '(self.x0..=self.x1).contains(&x)', '(self.x0..self.x1).contains(&x)', 'right wire end does not connect'],
  ['check.rs', 'Kind::Mux => pin == 1 << p.n', 'Kind::Mux => true', 'mux accepts wide data'],
  ['format.rs', 'if !self.crc != self.expect', 'if false', 'checksum not compared'],
  ['format.rs', 'h[7] = c.speed;', '', 'speed not saved'],
];
fs.rmSync(copy, { recursive: true, force: true });
fs.cpSync(path.join(root, 'engine'), path.join(copy, 'engine'), { recursive: true });
const manifest = fs.readFileSync(path.join(root, 'Cargo.toml'), 'utf8').replace(/members\s*=\s*\[[^\]]*\]/, 'members = ["engine"]');
fs.writeFileSync(path.join(copy, 'Cargo.toml'), manifest);
const cargo = args => spawnSync('cargo', ['test', '--offline', '--release', ...args], { cwd: copy, encoding: 'utf8', timeout: 240_000, env: { ...process.env, CARGO_TARGET_DIR: path.join(copy, 'target') } });
if (cargo([]).status !== 0) throw Error('the unchanged engine fails its tests');
let found = 0, count = 0;
const missed = [];
for (const [file, from, to, what] of M) {
  const p = path.join(copy, 'engine/src', file), text = fs.readFileSync(p, 'utf8').replace(/\r\n/g, '\n');
  if (text.split(from).length !== 2) throw Error(`${what}: ${text.split(from).length - 1} matches`);
  fs.writeFileSync(p, text.replace(from, () => to));
  const built = cargo(['--no-run']);
  if (built.status !== 0) throw Error(`${what}: does not compile\n${built.stderr.slice(-1500)}`);
  const run = cargo([]);
  fs.writeFileSync(p, text);
  count++;
  if (run.status !== 0) { found++; console.log(`found   ${what}`); } else { missed.push(what); console.log(`MISSED  ${what}`); }
}
console.log(`${found} of ${count} faults found`);
process.exit(missed.length ? 1 : 0);
