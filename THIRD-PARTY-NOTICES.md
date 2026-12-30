# Third-party notices

LittleCircuit is licensed under the Apache License 2.0 (`LICENSE`).

All circuit simulation code, UI, 5x7 ASCII pin font, icons, translations, and
22 sample circuits in this repository are original works by Siska Tech Lab.

Build-time dependencies from [LittleDOʳS](https://github.com/siska-tech/LittleDOrS)
(`littledors-sdk` and `littledors-gui`, Apache License 2.0) are referenced by
Cargo at tag `v0.1.0`.

At runtime on LittleDOʳS, LittleCircuit maps the system font `/assets/face.ldf`
(LittleDO Text, derived from GNU Unifont-JP 17.0.01, SIL OFL-1.1) read-only from
the operating environment; it is not bundled inside `LCIRCUIT.XAP`.

For standalone host tests and screenshots (`lctool`), a copy of LittleDO Text
is included in `assets/mixed.ldf` under SIL OFL-1.1
(`licenses/LITTLEDO-TEXT-NOTICE.md`, `licenses/OFL-1.1.txt`).
