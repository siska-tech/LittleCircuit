# LittleCircuit

**A digital logic schematic editor, 4-value event-driven simulator, and logic analyzer for [LittleDOʳS](https://github.com/siska-tech/LittleDOrS) on the ClockworkPi PicoCalc (Raspberry Pi Pico 2 / RP2350).**

[![SISKA TECH, Independent Computing Lab](docs/images/siska-tech.svg)](https://siska-tech.github.io/)

[日本語](README.ja.md) · [YouTube Demo Video](https://youtu.be/WyajbQU1QaM)

LittleCircuit turns a PicoCalc running LittleDOʳS into a pocket digital logic
workbench. Draw schematics with the keyboard, run real-time 4-value simulations
(`0`/`1`/`X`/`Z`), inspect waveforms on a built-in logic analyzer, check truth
tables and Karnaugh maps, and explore 22 built-in circuits from basic gates up
to a working 8-bit CPU — all loaded straight from the SD card without
reflashing.

It is a hobby project written in pure Rust (`no_std`).

![Schematic Editor](docs/images/editor.png) ![8-bit CPU Sample](docs/images/cpu.png) ![Logic Analyzer](docs/images/analyzer.png) ![Truth Table](docs/images/truth-table.png) ![7-Segment Display](docs/images/seven-seg.png)

## Features

- **Pure-Rust 4-value digital engine (`engine/`)**: `no_std`, zero external
  dependencies.
  - 4-value logic (`0`, `1`, `X`, `Z`), inertial-delay event-driven simulation,
    tri-state bus conflict detection, and zero-delay loop diagnostics.
  - Components: logic gates, switches, LEDs, clocks, latches, D/JK/T flip-flops,
    registers, MUX/DEMUX, adders, ALU, ROM/RAM (up to 1,024 words each),
    7-segment displays, and hierarchical subcircuits (up to 16 sheets, depth 8).
- **Keyboard-driven Workbench (`studio/`)** for 320x320 screens:
  - Schematic editor with component palette, wire routing, undo/redo, live value
    overlay, and step/run speed control.
  - Built-in **Logic Analyzer** (8 probes, 2,048 transitions, delta cursor),
    **Truth Table** (up to 8 inputs / 16 outputs), **Karnaugh Map**, and
    **Diagnostics** panel.
  - **English, Japanese, and Vietnamese** UI, plus 5 color themes.
- **22 interactive sample circuits (`tools/gallery/`)**:
  Basic gates, XOR, De Morgan's laws, NAND universality, half/full adder, 4-bit
  adder, SR latch, D flip-flop, counter, shift register, MUX, 7-segment display,
  traffic light, PWM, tri-state bus conflict, 4-bit & 8-bit ALU, register file,
  program counter, instruction decoder, and a working **8-bit CPU (`22CPU`)**
  with editable program ROM.
- **Native SD card app (`xap/`)**: relocatable Thumb capsule `LCIRCUIT.XAP`
  (167 KiB) launched directly from the SD card on LittleDOʳS 0.1.0.
- **Host CLI (`tools/`, `lctool`)**: compiles the 22 sample circuits, runs
  scripted sessions, exports screenshots/demos, and runs differential & fuzz
  checks.

## Status

Version **0.1.0** for **ClockworkPi PicoCalc + Raspberry Pi Pico 2 (RP2350)**
running **[LittleDOʳS 0.1.0](https://github.com/siska-tech/LittleDOrS/releases/tag/v0.1.0)**.
The original Raspberry Pi Pico (RP2040) is not supported.

- **Host tests**: 57 tests PASS (including differential checks against an
  independent reference simulator across 12,000 random circuits and 2,000
  hierarchical circuits, exhaustive checks for adders/ALU4, and 8-bit CPU output
  verification).
- **Mutation testing**: 30/30 hand-crafted engine mutations detected.
- **ARM instruction model (RP2350JS)**: PASS (relocated `LCIRCUIT.XAP` boot,
  pixel-exact comparison across 17 scripted screens, editing/saving half adder
  and CPU, fault injection including power-loss points during save, resource
  release).
- **Real PicoCalc hardware**: **NOT RUN**. Hardware qualification items 1–12 in
  [docs/QUALIFICATION.md](docs/QUALIFICATION.md) have not yet been executed on a
  physical device.

This is a hobby project provided without warranty. Digital logic only (no analog
/ SPICE simulation). Do not switch off the device or remove the SD card while
saving. See [docs/KNOWN-LIMITATIONS.md](docs/KNOWN-LIMITATIONS.md).

## Install on PicoCalc (SD card)

1. Install [LittleDOʳS 0.1.0](https://github.com/siska-tech/LittleDOrS/releases/tag/v0.1.0)
   on your PicoCalc (Raspberry Pi Pico 2).
2. Download `littlecircuit-0.1.0-sdkit.zip` from
   [Releases](https://github.com/siska-tech/LittleCircuit/releases).
3. Copy the contents of the `sd/` folder to the root of your SD card:
   ```text
   /bin/lcircuit.xap         LittleCircuit executable capsule
   /bin/lcircuit.xai         Launcher entry (EN/JA/VI names and icon)
   /data/LCIRCUIT.TXT        Keeps /data present for saving user circuits
   /lcircuit/01GATES.LCT ..  22 read-only sample circuits (up to 22CPU.LCT)
   ```
4. Insert the SD card, power on, and launch **LittleCircuit** from the **Tools**
   category on the LittleDOʳS home screen.
   On the title screen, press `N` for a new circuit or `O` to open samples and
   saved circuits.

## Build from source

### Host tools and tests

```sh
cargo test --release
cargo build --release -p littlecircuit-tools
```

Cargo automatically fetches `littledors-sdk` and `littledors-gui` from
[siska-tech/LittleDOrS](https://github.com/siska-tech/LittleDOrS) (`v0.1.0`).

### Build `LCIRCUIT.XAP` and the SD kit

Building the ARM Thumb XAP capsule requires the `thumbv6m-none-eabi` Rust target,
Node.js, and a checkout of [LittleDOʳS v0.1.0](https://github.com/siska-tech/LittleDOrS)
(for `module-stdapps.x`, `stack-bound.cjs`, and `littledors-pack`):

```sh
rustup target add thumbv6m-none-eabi
LITTLEDORS_DIR=/path/to/LittleDOrS bash xap/build.sh
bash sdkit/build.sh
```

## Documentation (`docs/`)

Detailed reference documents are currently written in Japanese:

| Document | Topic |
| --- | --- |
| [CONTROLS.md](docs/CONTROLS.md) | Keymap & navigation |
| [COMPONENT-REFERENCE.md](docs/COMPONENT-REFERENCE.md) | All digital components & pins |
| [CIRCUIT-GALLERY.md](docs/CIRCUIT-GALLERY.md) | 22 built-in sample circuits & 8-bit CPU ISA |
| [SCHEMATIC-EDITOR.md](docs/SCHEMATIC-EDITOR.md) / [LOGIC-ANALYZER.md](docs/LOGIC-ANALYZER.md) | Editor & waveform analyzer |
| [SIMULATION-SEMANTICS.md](docs/SIMULATION-SEMANTICS.md) | 4-value logic & event-driven rules |
| [PROJECT-FORMAT.md](docs/PROJECT-FORMAT.md) | `.LCT` project file format |
| [ARCHITECTURE.md](docs/ARCHITECTURE.md) / [PRODUCT-DESIGN.md](docs/PRODUCT-DESIGN.md) / [RESOURCE-BUDGET.md](docs/RESOURCE-BUDGET.md) | Architecture, design & memory budget |
| [PERFORMANCE-REPORT.md](docs/PERFORMANCE-REPORT.md) / [QUALIFICATION.md](docs/QUALIFICATION.md) | Performance & qualification record |
| [KNOWN-LIMITATIONS.md](docs/KNOWN-LIMITATIONS.md) | Known limitations |
| [HARDWARE-INTEGRATION-DESIGN.md](docs/HARDWARE-INTEGRATION-DESIGN.md) | Future hardware integration design (unimplemented) |

## License

Copyright 2026 Siska Tech Lab.

Licensed under the [Apache License 2.0](LICENSE). See
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) for runtime font attribution.
