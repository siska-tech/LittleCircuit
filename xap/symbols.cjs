// Function names of an ELF file by address (for the profile in model.cjs).
const fs = require('node:fs');
module.exports = file => {
  const b = fs.readFileSync(file), u32 = o => b.readUInt32LE(o);
  const sections = [...Array(b.readUInt16LE(48))].map((_, i) => { const o = u32(32) + i * b.readUInt16LE(46); return { type: u32(o + 4), off: u32(o + 16), size: u32(o + 20), link: u32(o + 24) }; });
  const table = sections.find(s => s.type === 2), names = sections[table.link].off, list = [];
  for (let o = table.off; o < table.off + table.size; o += 16) {
    if ((b[o + 12] & 15) !== 2) continue;
    const at = names + u32(o);
    list.push([u32(o + 4) & ~1, b.toString('latin1', at, b.indexOf(0, at)).replace(/^_R\w*?Cs\w{11}_/, '').slice(-60)]);
  }
  list.sort((a, b) => a[0] - b[0]);
  return address => { let lo = 0, hi = list.length; while (hi - lo > 1) { const m = (lo + hi) >> 1; if (list[m][0] <= address) lo = m; else hi = m; } return list[lo][1]; };
};
