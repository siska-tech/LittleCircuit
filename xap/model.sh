#!/usr/bin/env bash
# Host session, then the same session and the fault tests in the ARM model.
set -euo pipefail
cd "$(dirname "$0")/.."
export M6_RP2350_MODEL="${M6_RP2350_MODEL:?path of the RP2350JS dist/cjs folder}"
export CARGO_TARGET_DIR="${HOST_TARGET:-target}"
cargo run --offline --release -q -p littlecircuit-tools -- gallery target/gallery >/dev/null
cargo run --offline --release -q -p littlecircuit-tools -- stress target/stress
cargo run --offline --release -q -p littlecircuit-tools -- session xap/session.txt target/session
node xap/model.cjs target/xap/LCIRCUIT.XAP ../sdk/template/assets/phase9/mixed.ldf target/gallery target/session target/model
# The files that the ARM build saved, checksums included, read by the host.
cargo run --offline --release -q -p littlecircuit-tools -- verify target/model/*.LCT
