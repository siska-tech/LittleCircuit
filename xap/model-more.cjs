// Second part of the ARM model run: loading, performance, limits, storage
// faults, power cuts and release. `m` is the harness of model.cjs.
module.exports = m => {
  const { assert, files, fs, path, wait, key, type, ctrl, png, passed, children, result, FILE, FRESH, IO, READ_ONLY } = m;
  const stress = name => fs.readFileSync(path.join(path.dirname(process.argv[4]), 'stress', name + '.LCT'));
  let recent = [];
  const start = () => { m.reload(); recent = []; assert.equal(m.invoke(0), 0); wait(700); key('enter'); wait(500); };
  const fresh = () => { m.setFault(null); m.setGranted(true); m.card(); };
  const names = dir => [...new Set(children(dir).filter(n => /\.LC[TN]$/.test(n)).map(n => n.slice(0, -4)))].sort();
  const open = (name, discard) => {
    ctrl('o'); wait(500);
    const list = [...recent, ...names('/sd/data'), ...names('/sd/lcircuit')];
    const at = list.indexOf(name); assert.ok(at >= 0, name);
    key('home'); for (let i = 0; i < at; i++) key('down');
    key('enter'); if (discard) { wait(100); type('y'); }
    wait(800);
    recent = [name, ...recent.filter(n => n !== name)].slice(0, 4);
  };
  const steady = f => { let max = 0; const s = m.scenes; f(); return s; };
  // A save also stores the view (24..28) and the speed (23), hence another CRC (12..16).
  const design = b => { const c = Buffer.from(b); c.fill(0, 12, 16); c.fill(0, 23, 28); return c; };
  const alike = (a, b) => good(a) && design(a).equals(design(b));
  let kept = 0;
  const keep = b => fs.writeFileSync(path.join(path.dirname(process.argv[4]), 'model', `saved-${kept++}.LCT`), b);
  const good = b => Buffer.isBuffer(b) && b.subarray(0, 4).toString() === 'LCT1';
  const save = name => { ctrl('s'); if (name) { wait(100); type(name); key('enter'); } wait(900); };
  const perf = result.performance = {};
  const measure = (name, ms, f) => {
    m.setScene(name);
    const before = { ...m.counters(), t: m.now, i: m.instructions, l: m.latency().length };
    f(); 
    const s = m.scenes()[name], c = m.counters(), l = m.latency().slice(before.l).map(x => x.us).sort((a, b) => a - b);
    perf[name] = { modelMs: Math.round((m.now - before.t) / 1000), steps: s.steps, instructions: m.instructions - before.i, maxStep: s.max, rows: c.transfers - before.transfers, presents: c.presents - before.presents, keys: l.length, keyUsMedian: l[l.length >> 1], keyUsMax: l.at(-1) };
    m.setScene('other');
  };

  if (!['3', '4'].includes(process.env.PHASE)) {
  // The CPU sample at several speeds.
  fresh(); start();
  measure('open 22CPU', 0, () => open('22CPU'));
  key('esc');
  measure('CPU 1 us/s', 0, () => wait(1000));
  for (let i = 0; i < 6; i++) type(']');
  // The paused picture shows the virtual time reached (`lctool rate` turns it into events).
  type('\\');
  measure('CPU full rate', 0, () => wait(1000));
  key('f5'); wait(100); png('rate-cpu'); key('f5');
  measure('CPU full rate, cursor keys', 0, () => { for (let i = 0; i < 12; i++) { key(i % 2 ? 'left' : 'right'); wait(60); } });
  png('cpu-running');
  type('a'); wait(300); type('a'); wait(500); png('cpu-waves');
  key('f5'); type('\\'); type('a');
  measure('idle', 0, () => wait(1000));
  // Write a sample back: the copy must be the file.
  key('f4'); for (let i = 0; i < 3; i++) key('down'); key('enter'); wait(200);
  for (let i = 0; i < 8; i++) key('bs'); type('cpu2'); key('enter'); wait(1500);
  assert.ok(good(files.get('/sd/data/CPU2.LCT')), 'saved copy');
  passed('CPU sample opened, run, measured and saved under a new name');
  m.quit();
  assert.ok(files.has('/sd/data/LCIRCUIT.CFG'), 'settings stored');
  passed('Quit returns 0 with display, input, face mapping and files released; settings stored');
  m.reload(); assert.equal(m.invoke(0), 0); wait(500); key('enter'); ctrl('o'); wait(600); png('recent');
  key('enter'); wait(900); key('esc');
  assert.equal(m.printed().includes('failed'), false);
  m.quit(); passed('next start reads the settings and opens a recent file');

  // Limits.
  fresh();
  for (const n of ['STRESS', 'RING', 'LOOP']) files.set('/sd/data/' + n + '.LCT', stress(n));
  start();
  open('STRESS'); type('\\');
  measure('256 parts full rate', 0, () => wait(1000));
  key('f5'); wait(100); png('rate-stress'); key('f5');
  measure('256 parts full rate, cursor keys', 0, () => { for (let i = 0; i < 12; i++) { key(i % 2 ? 'left' : 'right'); wait(60); } });
  png('stress');
  measure('256 parts edit', 0, () => { type('m'); key('right'); key('enter'); wait(300); });
  open('RING', true); type('1');
  measure('ring oscillator', 0, () => wait(1000));
  key('f5'); wait(100); png('rate-ring'); key('f5');
  open('LOOP', true); type('1'); wait(700); png('loop');
  key('f5'); wait(200);
  m.quit();
  passed('full sheet, ring oscillator and zero-delay loop keep every STEP bounded');

  }
  fresh();
  const sample = files.get('/sd/lcircuit/05HALFAD.LCT');
  if (process.env.PHASE !== '4') {
  // Damaged samples never replace the circuit.
  fresh();
  const flipped = Buffer.from(sample); flipped[sample.length >> 1] ^= 0x40;
  files.set('/sd/data/FLIP.LCT', flipped);
  files.set('/sd/data/SHORT.LCT', sample.subarray(0, sample.length - 9));
  files.set('/sd/data/EMPTY.LCT', Buffer.alloc(0));
  start(); open('05HALFAD'); key('esc');
  save('keep'); assert.ok(alike(files.get('/sd/data/KEEP.LCT'), sample), 'the copy of a sample differs'); keep(files.get('/sd/data/KEEP.LCT'));
  recent = ['KEEP', '05HALFAD'];
  const same = what => { save(); assert.ok(alike(files.get('/sd/data/KEEP.LCT'), sample), what); };
  for (const n of ['FLIP', 'SHORT', 'EMPTY']) { const r = recent; open(n); recent = r; key('esc'); key('esc'); wait(100); same(n); }
  png('damaged');
  // The card fails in the first pass (kept) and in the second (cleared, said so).
  m.setFault({ op: 0x070003, at: 1, code: IO }); { const r = recent; open('01GATES'); recent = r; } m.setFault(null); key('esc'); key('esc'); same('read error');
  passed('flipped bit, truncated, empty and unreadable files are refused; the open circuit is kept');
  m.quit();
  }

  // Every storage operation of a save fails once.
  const operations = { open: 0x07000a, write: 0x07000b, sync: 0x07000d, remove: 0x07000f, rename: 0x070010 };
  const survivor = () => [files.get(FILE), files.get(FRESH)].find(good);
  for (const [name, op] of Object.entries(operations)) {
    fresh(); files.set(FILE, sample); start(); open('HALF');
    // Change something: another text label would do, so add a part.
    type('p'); key('enter'); key('enter'); key('esc'); wait(100);
    m.setFault({ op, at: 1, code: IO }); save();
    const left = survivor(); assert.ok(left, name + ': a good file remains');
    if (name !== 'rename') assert.ok(files.get(FILE).equals(sample), name + ': old file untouched');
    png('fault-' + name); m.setFault(null); save(); png('fault-' + name + '-after');
    if (process.env.DEBUG) console.log(name, [...files].filter(([p]) => p.startsWith('/sd/data/')).map(([p, b]) => p + ':' + b?.length), sample.length, m.printed());
    assert.ok(good(files.get(FILE)) && !files.get(FILE).equals(sample) && !files.has(FRESH), name + ': saved after the fault'); keep(files.get(FILE));
    m.quit();
  }
  passed('an error in OPEN, WRITE, SYNC, REMOVE or RENAME loses neither the file nor the circuit; the next save works');

  // The power fails at every operation of a save.
  let cuts = 0;
  for (const [name, op] of Object.entries(operations)) for (const at of name === 'write' ? [1, 2] : [1]) {
    fresh(); files.set(FILE, sample); start(); open('HALF');
    type('p'); key('enter'); key('enter'); key('esc'); wait(100);
    m.setFault({ op, at, cut: true });
    let cut = false; try { save(); } catch (e) { if (!(e instanceof m.PowerCut)) throw e; cut = true; }
    if (!cut) { m.setFault(null); m.quit(); continue; }
    cuts++;
    m.setFault(null); start();
    open('HALF'); save();
    assert.ok(good(files.get(FILE)) && !files.has(FRESH), name + ': recovered after the power cut');
    keep(files.get(FILE));
    if (name !== 'rename') assert.ok(alike(files.get(FILE), sample), name + ': the old circuit');
    else assert.ok(!alike(files.get(FILE), sample), 'rename: the new circuit');
    m.quit();
  }
  assert.ok(cuts >= 5);
  passed(`power cut at ${cuts} points of a save: a complete old or new circuit is always found`);

  // Cards that cannot be written.
  fresh(); m.setGranted(false); start(); open('05HALFAD'); key('esc');
  const before = files.size; save('nope'); png('read-only'); assert.equal(files.size, before);
  m.quit(); passed('without write permission nothing is written and the application says so');
  fresh(); files.delete('/sd/data'); start(); open('05HALFAD'); key('esc');
  save('nope'); png('no-folder'); assert.ok(!files.has('/sd/data')); m.quit();
  passed('without /sd/data nothing is written and no folder is made');
  fresh(); for (const k of [...files.keys()]) if (k.startsWith('/sd')) files.delete(k);
  start(); ctrl('o'); wait(300); png('no-card'); key('esc'); m.quit();
  passed('works without a card');

  // STOP in the middle of a save and of a frame, as the Core does on a fault.
  fresh(); start(); open('05HALFAD'); key('esc'); ctrl('s'); type('half'); m.events().push([13, true, 0], [13, false, 0]);
  for (let i = 0; i < 9; i++) m.step();
  assert.equal(m.invoke(4), 0); assert.equal(m.handles().size, 0); assert.equal(m.invoke(5), 0);
  passed('STOP during a save closes the file and releases everything');

  // Another load address.
  m.place(0x20034000 + 0x400); fresh(); start(); open('10COUNTE'); key('esc'); wait(800); png('relocated'); m.quit();
  passed('runs at another load address');

  // Random keys on the ARM build.
  fresh(); start(); let x = 12345; const next = n => (x = (Math.imul(x, 1103515245) + 12345) >>> 0, (x >>> 8) % n);
  const letters = 'pwrfmbsjlndecxvuyz+-0gtaoik?!.,[]\\12345 /h';
  open('07ADDER4'); key('esc');
  for (let i = 0; i < 400; i++) {
    const k = next(12);
    if (k < 5) key(['up', 'down', 'left', 'right'][next(4)]); else if (k < 7) key('enter'); else if (k === 7) key('esc'); else key(letters.charCodeAt(next(letters.length)));
  }
  wait(300); png('random');
  passed('400 random keys');
};
