#!/usr/bin/env bash
# Build the SD kit in dist/sdkit/: a folder tree to copy to the root of a FAT
# card. Nothing here touches a card or a device. Run xap/build.sh first.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
xap="$here/target/xap/LCIRCUIT.XAP"
out="$here/dist/sdkit"
[ -f "$xap" ] || { echo "build the XAP first: xap/build.sh" >&2; exit 1; }
rm -rf "$out"
mkdir -p "$out/bin" "$out/data" "$out/lcircuit"
cp "$xap" "$out/bin/lcircuit.xap"
icon=$(node -e '
const rows = require("fs").readFileSync(process.argv[1], "utf8").trim().split(/\r?\n/);
if (rows.length !== 32 || rows.some(r => r.length !== 32)) throw Error("icon must be 32x32");
process.stdout.write(rows.map(r => parseInt(r.replace(/#/g, 1).replace(/\./g, 0), 2).toString(16).padStart(8, "0")).join(""));' "$here/sdkit/icon.txt")
cat > "$out/bin/lcircuit.xai" <<EOF
name=LittleCircuit
name.ja=リトルサーキット
name.vi=LittleCircuit
short=Circuit
short.ja=回路
category=tools
desc=Digital circuit editor and simulator
desc.ja=デジタル回路の設計と試験
desc.vi=Vẽ và mô phỏng mạch số
icon=hex:$icon
EOF
size=$(wc -c < "$out/bin/lcircuit.xai")
[ "$size" -le 768 ] || { echo "lcircuit.xai is $size B (> 768)" >&2; exit 1; }
printf 'LittleCircuit saves circuits in this folder.\r\nKeep it: the application never makes folders on the card.\r\n' > "$out/data/LCIRCUIT.TXT"
(cd "$here" && CARGO_TARGET_DIR="${HOST_TARGET:-target}" cargo run --release -q -p littlecircuit-tools -- gallery "$out/lcircuit") > /dev/null
[ "$(ls "$out/lcircuit" | wc -l)" = "$(ls "$here/tools/gallery" | wc -l)" ]
cd "$out"
find . -type f | sed 's|^\./||' | sort > ../files.tmp
{
  echo "LittleCircuit 0.1.0 SD kit"
  echo "source: $(git -C "$here" rev-parse --short HEAD)$([ -z "$(git -C "$here" status --porcelain .)" ] || echo ' + uncommitted changes')"
  head -1 "$here/target/xap/xap-budget.txt"
  echo "status: host tests and RP2350JS instruction model only. Hardware: NOT RUN"
  echo
  echo "Copy bin/, data/ and lcircuit/ to the card root; files of the same names are"
  echo "replaced. lcircuit/ holds samples and is only read; circuits go to data/."
  echo
  while read -r p; do printf '%-24s %8s  %s\n' "$p" "$(wc -c < "$p")" "$(sha256sum "$p" | cut -d' ' -f1)"; done < ../files.tmp
} > MANIFEST.txt
xargs sha256sum < ../files.tmp > SHA256SUMS
rm ../files.tmp
sha256sum -c --quiet SHA256SUMS
echo "SD kit -> $out"
