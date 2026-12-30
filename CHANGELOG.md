# Changelog

## 0.1.0 — 2026-12-31

First public standalone release of LittleCircuit for LittleDOʳS (PicoCalc +
Raspberry Pi Pico 2 / RP2350).

- `no_std`, zero-dependency digital circuit simulator (`littlecircuit-engine`):
  4-value logic (`0`, `1`, `X`, `Z`), inertial-delay event-driven simulation,
  combinational & sequential components (logic gates, flip-flops, registers,
  MUX/DEMUX, adders, ALU, ROM/RAM, counters, 7-segment display, tri-state bus),
  hierarchical subcircuits, bus conflict & zero-delay cycle diagnostics, logic
  analyzer waveform capture, truth table generator, and Karnaugh map view.
- Keyboard-first schematic editor and live simulator UI (`littlecircuit-studio`)
  for 320x320 screens with EN/JA/VI interface and 5 color themes.
- Relocatable LittleDOʳS SD capsule (`LCIRCUIT.XAP`, 167 KiB) and launcher
  sidecar (`lcircuit.xai`) for zero-reflash installation on the microSD card.
- 22 interactive sample circuits (`01GATES` through `22CPU`, culminating in a
  working educational 8-bit CPU with editable program ROM).
- Host CLI (`lctool`) for gallery compilation, verification, scripted sessions,
  screenshots, and demo capture.
