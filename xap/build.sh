#!/usr/bin/env bash
# Build LCIRCUIT.XAP: a relocatable LDM1 app module for LittleDOʳS.
#
# Linked twice (MODULE_BASE 0x20030000 / 0x20040000) with LittleDOʳS's
# module-stdapps.x linker script, then packed with relocations.
#
#   LITTLEDORS_DIR=/path/to/LittleDOrS bash xap/build.sh
#     -> target/xap/LCIRCUIT.XAP
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
lc=$(cd "$here/.." && pwd)
dors="${LITTLEDORS_DIR:-$(cd "$lc/.." && pwd)/LittleDOrS}"
if ! [ -f "$dors/apps/xap/module-stdapps.x" ]; then
  echo "LittleDOrS checkout not found at '$dors'." >&2
  echo "Set LITTLEDORS_DIR=/path/to/LittleDOrS (https://github.com/siska-tech/LittleDOrS v0.1.0)." >&2
  exit 1
fi
script=$(cd "$dors/apps/xap" && pwd -W 2>/dev/null || pwd)/module-stdapps.x
packer="${LITTLEDORS_PACK:-$dors/target/release/littledors-pack}"
if ! [ -x "$packer" ] && ! [ -x "$packer.exe" ]; then
  echo "littledors-pack not found: set LITTLEDORS_PACK or run in LittleDOrS:" >&2
  echo "  cargo build --release -p littledors-runtime --bin littledors-pack" >&2
  exit 1
fi
out="$lc/target/xap"
mkdir -p "$out"
# PSP: at least 1.25 x the static bound of stack-bound.cjs.
stack=${STACK:-6144}
depth=(--core-call "littledors_sdk.*6Client|littledors_sdk.*7Display|lcircuit4Host"
       --indirect "4core3fmt=3fmt|5Write|7Display|5Debug|9write_str|10write_char")
cd "$here"
export RUSTFLAGS="-C relocation-model=pic -C jump-tables=no"
for base in 0x20030000 0x20040000; do
  cargo rustc --release --target thumbv6m-none-eabi --bin lcircuit --target-dir "$out/link-$base" -- \
    -C "link-arg=-T$script" -C "link-arg=--defsym=MODULE_BASE=$base" 2>&1 | grep -E '^error' -A12 && exit 1 || true
done
a="$out/link-0x20030000/thumbv6m-none-eabi/release/lcircuit"
b="$out/link-0x20040000/thumbv6m-none-eabi/release/lcircuit"
report=$(node "$dors/apps/xap/stack-bound.cjs" "$a" module_entry "${depth[@]}")
echo "$report" > "$out/stack-bound.txt"
bound=$(echo "$report" | sed -n 's/.*bound \([0-9]*\) B.*/\1/p')
if [ -z "$bound" ] || [ $((bound * 5 / 4)) -gt "$stack" ]; then
  echo "stack bound '${bound}' B exceeds PSP $stack B / 1.25" >&2
  exit 1
fi
"$packer" pack app "$a" "$out/abs.tmp" "$stack" >/dev/null
ram=$("$packer" inspect "$out/abs.tmp" | sed -n 's/.* ram=\([0-9]*\).*/\1/p')
rm -f "$out/abs.tmp"
"$packer" pack-relocatable app "$a" "$b" "$out/LCIRCUIT.XAP" "$stack" "$ram"
inspect=$("$packer" inspect "$out/LCIRCUIT.XAP")
size=$(wc -c < "$out/LCIRCUIT.XAP")
{
  echo "LCIRCUIT.XAP $size B  stack-bound=$bound B  PSP=$stack B  ram=$ram B"
  echo "$inspect"
} | tee "$out/xap-budget.txt"
(cd "$out" && sha256sum LCIRCUIT.XAP | tee LCIRCUIT.XAP.sha256)
