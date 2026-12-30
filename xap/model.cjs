// LCIRCUIT.XAP in the RP2350 ARM instruction model (RP2350JS).
//
//   M6_RP2350_MODEL=<rp2350js dist/cjs> node xap/model.cjs LCIRCUIT.XAP FACE.LDF GALLERY_DIR HOST_DIR OUT_DIR
//
// GALLERY_DIR: `lctool gallery`; HOST_DIR: `lctool session xap/session.txt`.
// The SDK peers below are written for this test. The card behaves as FAT does
// behind the Core: read-only root, RENAME never overwrites, operations finish
// after a few POLLs, folders list in creation order.
//
// NOT modelled: bus and flash wait states, interrupts, DMA, the LCD, the real
// file system and keyboard. Instruction counts are exact for this binary;
// times derived from them use the assumed rate below and are estimates.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const zlib = require('node:zlib');
const { RP2350 } = require(path.resolve(__dirname, '../../scripts/m6-model-sram.cjs'));

// PROFILE=ELF: only measure one repaint and half a second of the CPU sample.
const [modulePath, facePath, galleryDir, hostDir, outDir] = process.argv.slice(2);
if (!outDir) throw Error('usage: node model.cjs LCIRCUIT.XAP FACE.LDF GALLERY_DIR HOST_DIR OUT_DIR');
fs.mkdirSync(outDir, { recursive: true });
/// Assumptions for the model clock, not measurements.
const MIPS = 100, STEP_OVERHEAD_US = 250, TRANSFER_US = 100;

const capsule = fs.readFileSync(modulePath);
const header = o => capsule.readUInt32LE(o);
assert.equal(capsule.toString('ascii', 0, 4), 'LDM1');
assert.equal(header(12), 1, 'relocatable');
const chip = new RP2350({ coreArch: 'arm' });
const cpu = chip.core0, r = cpu.regs.r;
const ram = 0x20000000;
const api = ram + 0x100, callback = ram + 0x200, returned = ram + 0x300;
const table = header(48) || capsule.length;
const faceAddress = 0x10240000;
const face = fs.readFileSync(facePath);
chip.flash.set(face, faceAddress - 0x10000000);
let base, top, bottom, entry;
let deepest = 0, low;
function place(at) {
  deepest = Math.max(deepest, (top - low) || 0); low = undefined;
  base = at; top = base + header(44); bottom = top - header(40); entry = base + header(20);
  assert.ok(top <= ram + chip.sram.length, 'module does not fit the model SRAM');
}
place(0x20030000);
const read = (a, n) => Buffer.from(chip.sram.subarray(a - ram, a - ram + n));
const write = (a, b) => chip.sram.set(b, a - ram);
const words = (...v) => { const b = Buffer.alloc(v.length * 4); v.forEach((x, i) => b.writeUInt32LE(x >>> 0, i * 4)); return b; };

// ---------------------------------------------------------------- the card
const files = new Map();
function card() {
  files.clear();
  for (const d of ['/', '/assets', '/sd', '/sd/bin', '/sd/data', '/sd/lcircuit']) files.set(d, null);
  // Not in name order, as on a real card.
  for (const n of fs.readdirSync(galleryDir).filter(n => n.endsWith('.LCT')).reverse()) files.set('/sd/lcircuit/' + n, fs.readFileSync(path.join(galleryDir, n)));
}
card();
const IO = -5, NOT_FOUND = -7, EXISTS = -8, READ_ONLY = -12;
const isDir = p => files.has(p) && files.get(p) === null;
const children = dir => [...files.keys()].filter(p => p !== dir && p !== '/' && path.posix.dirname(p) === dir).map(p => path.posix.basename(p));
let granted = true;
const writable = p => granted && p.startsWith('/sd/data/');
/// { op, at, code } fails the at-th call of op; { op, at, cut: true } ends the power there.
let fault = null;
class PowerCut extends Error {}
let prof = null;

// ---------------------------------------------------------------- session
const panel = new Uint16Array(320 * 320);
let now, printed, events, focus, display, pending, mapped, handles, completions, ticket, opCount;
let instructions, stat, scene, scenes, keyAt, latency, transfers, bytes, presents;
function reload() {
  deepest = Math.max(deepest, (top - low) || 0);
  chip.sram.fill(0xa5, base - ram, top - ram);
  write(base, capsule.subarray(64, table));
  chip.sram.fill(0, base - ram + (table - 64), top - ram);
  for (let o = table; o < capsule.length; o += 4) {
    const t = base + header(o);
    chip.writeUint32(t, chip.readUint32(t) - header(16) + base);
  }
  write(api, words(0x00010008, callback | 1));
  low = top; now = 1000; printed = ''; events = []; focus = display = false; pending = 0; mapped = 0;
  handles = new Map(); completions = new Map(); ticket = 1; opCount = {}; instructions = 0;
  scenes = {}; keyAt = null; latency = []; transfers = bytes = presents = 0; panel.fill(0);
  scene = 'start';
}
function begin(result, reply) {
  const t = ticket++;
  completions.set(t, { ...result, left: 2 });
  reply(words(t, 0));
  return 0x100;
}

function dispatch() {
  assert.equal(r[0], 12);
  const op = r[1];
  const q = r[3] ? read(r[2], r[3]) : Buffer.alloc(0);
  const output = chip.readUint32(r[13]), capacity = chip.readUint32(r[13] + 4);
  const reply = (b, status = 0) => {
    assert.ok(b.length <= capacity, `reply ${b.length} > ${capacity} for 0x${op.toString(16)}`);
    if (b.length) { assert.ok(output >= base && output + b.length <= top); write(output, b); }
    return status;
  };
  opCount[op] = (opCount[op] || 0) + 1;
  const hit = fault && fault.op === op && opCount[op] === fault.at;
  if (hit && fault.cut) throw new PowerCut();
  const handle = () => { const h = handles.get(q.readUInt32LE(0)); assert.ok(h, 'unknown handle'); return h; };
  switch (op) {
  case 1: printed += q; return 0;
  case 0x0a001a: return reply(words(now, 0));
  case 0x070001: {
    const data = files.get(q.toString());
    if (!Buffer.isBuffer(data)) return NOT_FOUND;
    handles.set(ticket, { path: q.toString(), pos: 0, data });
    return reply(words(ticket++, 0), 8);
  }
  case 0x070002: assert.ok(handles.delete(q.readUInt32LE(0)), 'close of unknown handle'); return 0;
  case 0x070003: {
    const f = handle(); assert.ok(!f.write);
    if (hit) return fault.code;
    const b = f.data.subarray(f.pos, f.pos + Math.min(capacity, 512)); f.pos += b.length;
    return reply(b, b.length);
  }
  case 0x070005: {
    const p = q.toString(); if (!files.has(p)) return NOT_FOUND;
    const d = files.get(p), m = Buffer.alloc(6);
    m[0] = d ? 1 : 2; m[1] = p.startsWith('/sd') && granted ? 0 : 1; m.writeUInt32LE(d ? d.length : 0, 2);
    return reply(m, 6);
  }
  case 0x070006: {
    const dir = q.subarray(4).toString(), name = children(dir)[q.readUInt32LE(0)];
    if (!isDir(dir)) return NOT_FOUND;
    if (name === undefined) return 0;
    const d = files.get(path.posix.join(dir, name)), m = Buffer.alloc(6);
    m[0] = d ? 1 : 2; m.writeUInt32LE(d ? d.length : 0, 2);
    return reply(Buffer.concat([m, Buffer.from(name)]), 6 + name.length);
  }
  case 0x070009: return reply(Buffer.from([1, 1, granted ? 3 : 1, 0, 0, 0, 0, 2, 255, 0, 0, 2]), 12);
  case 0x07000a: {
    const p = q.subarray(4).toString();
    assert.equal(q.readUInt32LE(0), 2 | 4 | 16);
    if (hit) return fault.code;
    if (!writable(p)) return READ_ONLY;
    files.set(p, Buffer.alloc(0));
    handles.set(ticket, { path: p, write: true });
    return begin({ count: 8, out: words(ticket++, 0) }, reply);
  }
  case 0x07000b: {
    const f = handle(), data = q.subarray(8); assert.ok(f.write && data.length && data.length <= 512 && data.length !== 256);
    if (hit) return begin({ count: fault.code }, reply);
    files.set(f.path, Buffer.concat([files.get(f.path), data]));
    return begin({ count: data.length }, reply);
  }
  case 0x07000d: assert.ok(handle().write); return begin({ count: hit ? fault.code : 0 }, reply);
  case 0x07000f: {
    const p = q.toString();
    if (hit) return fault.code;
    if (!Buffer.isBuffer(files.get(p))) return NOT_FOUND;
    assert.ok(writable(p)); files.delete(p); return begin({ count: 0 }, reply);
  }
  case 0x070010: {
    const n = q.readUInt16LE(0), a = q.subarray(2, 2 + n).toString(), b = q.subarray(2 + n).toString();
    if (hit) return fault.code;
    assert.ok(Buffer.isBuffer(files.get(a)) && writable(b));
    assert.ok(![...handles.values()].some(h => h.path === a), 'rename of an open file');
    if (files.has(b)) return EXISTS;
    files.set(b, files.get(a)); files.delete(a); return begin({ count: 0 }, reply);
  }
  case 0x070011: {
    const c = completions.get(q.readUInt32LE(0)); assert.ok(c, 'poll of unknown completion');
    if (c.left-- > 0) return 0x100;
    completions.delete(q.readUInt32LE(0)); if (c.out) reply(c.out); return c.count;
  }
  case 0x070012: return reply(Buffer.from([1, 0, 1, 0]), 4);
  case 0x070013: assert.equal(q.toString(), '/assets/face.ldf'); mapped++; return reply(words(0x00010001, faceAddress, 0, face.length, 8, 1, 1, 7), 32);
  case 0x070014: mapped--; return 0;
  case 0x130002: focus = true; return reply(words(1), 4);
  case 0x130003: {
    assert.ok(focus); if (!events.length) return 0;
    const [code, down, mods] = events.shift();
    if (down) keyAt = keyAt ?? { t: now, i: instructions };
    return reply(words(0x02030001, 1, 1, code | (mods << 16) | ((down ? 9 : 8) << 24)), 16);
  }
  case 0x130004: focus = false; return 0;
  case 0x120000: {
    const res = Buffer.alloc(20); q.copy(res, 0, 0, 3);
    switch (q[2]) {
    case 0: res[3] = 5; res.writeUInt16LE(320, 8); res.writeUInt16LE(320, 10); res.writeUInt16LE(640, 16); res[18] = 1; break;
    case 1: assert.ok(!display); display = true; res.writeUInt32LE(1, 4); res.writeUInt32LE(3, 8); break;
    case 2: {
      assert.ok(display); assert.equal(pending, 0, 'transfer before the last one completed');
      const [x, y, w, h] = [12, 14, 16, 18].map(o => q.readUInt16LE(o)), stride = q.readUInt32LE(20);
      assert.ok(w && h && x + w <= 320 && y + h <= 320 && stride >= 2 * w && stride * (h - 1) + 2 * w === q.length - 24 && q.length <= 664, 'transfer geometry');
      for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) panel[(y + j) * 320 + x + i] = q.readUInt16LE(24 + j * stride + 2 * i);
      transfers++; bytes += q.length - 24; now += TRANSFER_US * (q.length - 24) / 640;
      res[3] = 1; res.writeUInt32LE(pending = ticket++, 4); break;
    }
    case 3: presents++; res[3] = 2; res.writeUInt32LE(pending = ticket++, 4); break;
    case 4:
      assert.equal(q.readUInt32LE(8), pending); pending = 0; res[3] = 1;
      if (q[3] === 2 && keyAt) { latency.push({ us: now - keyAt.t, instructions: instructions - keyAt.i, scene }); keyAt = null; }
      break;
    case 6: assert.ok(display); display = false; pending = 0; break;
    default: throw Error('unexpected display operation ' + q[2]);
    }
    return reply(res);
  }
  }
  throw Error('unexpected SDK operation 0x' + op.toString(16));
}

function invoke(operation) {
  cpu.PC = entry; cpu.regs.msp = top; r[13] = top; r[14] = returned | 1;
  r[0] = api; r[1] = 12; r[2] = operation; r[3] = 0;
  const codeEnd = base + header(24);
  let clock = 0;
  for (let n = 0; n < 400_000_000; n++) {
    const pc = cpu.PC;
    if (r[13] < low) { low = r[13]; assert.ok(low >= bottom, 'stack left its reservation'); }
    if (pc === returned) {
      const s = scenes[scene] ??= { steps: 0, instructions: 0, max: 0 };
      s.steps++; s.instructions += n; s.max = Math.max(s.max, n);
      return r[0] | 0;
    }
    if (pc === callback) { r[0] = dispatch(); cpu.PC = r[14] & ~1; continue; }
    assert.ok(pc >= base && pc < codeEnd, 'left the code at ' + pc.toString(16));
    const opcode = chip.readUint16(pc), dest = ((opcode & 0x80) >> 4) | (opcode & 7);
    cpu.executeInstruction();
    instructions++;
    if (prof) prof[(pc - base) >> 1]++;
    if (++clock === MIPS) { clock = 0; now++; }
    // Existing Phase 9 RP2350JS correction for Thumb high-register ADD.
    if ((opcode & 0xff78) === 0x4478 && dest < 13 && cpu.PC === pc + 2) r[dest] = (r[dest] + 2) >>> 0;
  }
  throw Error('STEP did not return');
}
function step() { now += STEP_OVERHEAD_US; const s = invoke(2); assert.equal(s, 0x100, `STEP returned ${s}: ${printed}`); }
function wait(ms) { const end = now + ms * 1000; while (now < end) step(); }
const CODES = { up: 0xb5, down: 0xb6, left: 0xb4, right: 0xb7, enter: 13, esc: 27, space: 32, tab: 9, bs: 8, del: 0xd4, home: 0xd2, end: 0xd5, pgup: 0xd6, pgdn: 0xd7 };
function key(name, mods = 0) {
  const code = typeof name === 'number' ? name : CODES[name] ?? 0x80 + Number(name.slice(1));
  events.push([code, true, mods], [code, false, mods]);
  while (events.length) step();
}
const type = s => { for (const c of s) key(c.charCodeAt(0)); };
const ctrl = c => key(c.charCodeAt(0) - 96, 0x01);
function png(name) {
  const raw = Buffer.alloc(320 * 961);
  for (let y = 0; y < 320; y++) for (let x = 0; x < 320; x++) {
    const v = panel[y * 320 + x], o = y * 961 + 1 + 3 * x;
    raw[o] = (v >> 11) * 255 / 31; raw[o + 1] = ((v >> 5) & 63) * 255 / 63; raw[o + 2] = (v & 31) * 255 / 31;
  }
  const part = (t, d) => { const l = Buffer.alloc(8), b = Buffer.concat([Buffer.from(t), d]); l.writeUInt32BE(d.length); l.writeUInt32BE(zlib.crc32(b), 4); return Buffer.concat([l.subarray(0, 4), b, l.subarray(4)]); };
  const ih = Buffer.alloc(13); ih.writeUInt32BE(320, 0); ih.writeUInt32BE(320, 4); ih[8] = 8; ih[9] = 2;
  fs.writeFileSync(path.join(outDir, name + '.png'), Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), part('IHDR', ih), part('IDAT', zlib.deflateSync(raw)), part('IEND', Buffer.alloc(0))]));
}
function quit() {
  ctrl('q');
  for (let i = 0; i < 2000; i++) {
    now += STEP_OVERHEAD_US;
    const s = invoke(2);
    if (s === 0) {
      assert.equal(invoke(4), 0); assert.equal(invoke(5), 0);
      return released();
    }
    assert.equal(s, 0x100, printed);
    // `y`: discard changes.
    if (i === 200) events.push([121, true, 0], [121, false, 0]);
  }
  throw Error('did not quit');
}
function released() {
  assert.deepEqual([focus, display, mapped, handles.size, completions.size], [false, false, 0, 0, 0], 'something was not released');
}
const FILE = '/sd/data/HALF.LCT', FRESH = '/sd/data/HALF.LCN';
const result = { module: path.basename(modulePath), ram: top - base, frames: {}, checks: [] };
const passed = s => { result.checks.push(s); console.log('ok  ' + s); };

// ---------------------------------------------------------------- 1: the scripted session
// PHASE=1 or PHASE=2 runs one half only, PHASE=3 the second without the measurements.
if (!['2', '3', '4'].includes(process.env.PHASE)) {
reload();
assert.equal(invoke(0), 0);
wait(400);
const differ = [];
for (const line of (process.env.PROFILE ? 'type n\nctrl o\nwait 900\nkey end\nkey enter\nwait 900\nkey esc\nkey f5\ntype \\\nwait 900' : fs.readFileSync(path.join(__dirname, 'session.txt'), 'utf8')).split(/\r?\n/).filter(l => l && l[0] !== '#')) {
  const [verb, rest] = [line.split(' ')[0], line.slice(line.indexOf(' ') + 1)];
  if (verb === 'key') { const [n, times] = rest.split(' '); for (let i = 0; i < Number(times ?? 1); i++) key(n); }
  else if (verb === 'ctrl') ctrl(rest);
  else if (verb === 'type') type(rest);
  else if (verb === 'wait') wait(Number(rest));
  else if (verb === 'look') { wait(400); png(rest); }
  else if (verb === 'frame') {
    wait(400);
    png(rest);
    const host = fs.readFileSync(path.join(hostDir, rest + '.raw'));
    let bad = 0; for (let i = 0; i < panel.length; i++) bad += panel[i] !== host.readUInt16LE(2 * i);
    result.frames[rest] = bad; if (bad) differ.push(`${rest}: ${bad} px`);
    scene = 'after ' + rest;
  } else throw Error(line);
}
if (!process.env.PROFILE) {
assert.deepEqual(differ, [], 'ARM and host frames differ');
passed(`${Object.keys(result.frames).length} frames equal the host application pixel by pixel`);
assert.ok(files.get(FILE)?.subarray(0, 4).toString() === 'LCT1' && !files.has(FRESH));
fs.writeFileSync(path.join(outDir, 'HALF.LCT'), files.get(FILE));
passed('half adder built from the keyboard and saved to the card');
}

if (!process.env.PROFILE) quit();
}
if (process.env.PROFILE) {
  // Whole-screen repaints of the last sample, by function.
  const elf = require('./symbols.cjs')(process.env.PROFILE);
  const report = name => {
    const by = new Map(); let sum = 0;
    prof.forEach((n, i) => { if (n) { sum += n; const s = elf(0x20030000 + 2 * i); by.set(s, (by.get(s) || 0) + n); } });
    fs.writeFileSync(path.join(outDir, name.replace(/\W/g, '_') + '.prof'), Buffer.from(prof.buffer));
    console.log(name, sum); for (const [s, n] of [...by].sort((a, b) => b[1] - a[1]).slice(0, 16)) console.log(String(n).padStart(10), (100 * n / sum).toFixed(1) + '%', s);
    prof = null;
  };
  prof = new Uint32Array(header(24) / 2); ctrl('t'); wait(700); report('repaint');
  prof = new Uint32Array(header(24) / 2); key('f5'); wait(500); report('run 0.5 s');
  files.set('/sd/data/STRESS.LCT', fs.readFileSync(path.join(path.dirname(galleryDir), 'stress/STRESS.LCT')));
  key('f5'); ctrl('o'); wait(500); key('home'); key('down'); prof = new Uint32Array(header(24) / 2); key('enter'); wait(300); report('open stress');
  type('m'); key('right'); prof = new Uint32Array(header(24) / 2); key('enter'); wait(300); report('edit stress');
  console.log('longest STEP', Math.max(...Object.values(scenes).map(s => s.max)));
  process.exit();
}
if (process.env.PHASE !== '1') require('./model-more.cjs')({ get now() { return now; }, get instructions() { return instructions; }, setScene: s => { scene = s; }, scenes: () => scenes, fs, path, assert, files, card, reload, invoke, wait, key, type, ctrl, png, quit, passed, children, step,
  setFault: f => { fault = f; opCount = {}; }, setGranted: g => { granted = g; }, PowerCut, place, result, FILE, FRESH, IO, READ_ONLY, NOT_FOUND, latency: () => latency, counters: () => ({ transfers, bytes, presents }), printed: () => printed, events: () => events, handles: () => handles });
result.stackUsed = Math.max(deepest, top - low); result.stackReserve = top - bottom;
result.scenes = scenes; result.latency = latency;
fs.writeFileSync(path.join(outDir, 'model-result.json'), JSON.stringify(result, null, 1));
console.log(`stack used ${result.stackUsed} of ${top - bottom} B`);
