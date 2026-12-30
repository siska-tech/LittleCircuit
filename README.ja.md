# LittleCircuit

**ClockworkPi PicoCalc（Raspberry Pi Pico 2 / RP2350）上の [LittleDOʳS](https://github.com/siska-tech/LittleDOrS) で動く、デジタル回路の設計・4 値シミュレーション・ロジックアナライザー環境。**

[![SISKA TECH, Independent Computing Lab](docs/images/siska-tech.svg)](https://siska-tech.github.io/)

[English](README.md) · [YouTube 紹介動画](https://youtu.be/WyajbQU1QaM)

回路図をキーボードで描き、リアルタイムに動かし、ロジックアナライザーで波形を測り、真理値表・カルノー図で確認して保存できます。基本ゲートから 8 bit CPU まで 22 個の見本回路を同梱。SD カードへコピーするだけで、Flash を書き換えずに起動できます。

![回路図エディター](docs/images/editor.png) ![8 bit CPU 見本](docs/images/cpu.png) ![ロジックアナライザー](docs/images/analyzer.png) ![真理値表](docs/images/truth-table.png) ![7 セグメント表示](docs/images/seven-seg.png)

## 状態

**LittleDOʳS 0.1.0**（PicoCalc + Raspberry Pi Pico 2 / RP2350）向け **0.1.0** です。初代 Pico（RP2040）では動作しません。

- ホスト試験 57 件 PASS（参照シミュレーターとの差分試験 12,000 回路 + 階層 2,000 回路、加算器・ALU4 総当たり、8 bit CPU 出力列検証を含む）。
- 変異試験 30/30 検出、ARM 命令モデル（RP2350JS）での XAP 検証（17 画面のピクセル一致・障害注入を含む）PASS。
- **実機では未確認（NOT RUN）**です。詳細は [docs/QUALIFICATION.md](docs/QUALIFICATION.md) をご覧ください。
- 趣味のプロジェクトであり無保証です。デジタル論理専用（アナログ／SPICE には非対応）です。保存中に電源を切ったり SD カードを抜いたりしないでください。

## 入れ方（SD カード）

1. PicoCalc（Pico 2）に [LittleDOʳS 0.1.0](https://github.com/siska-tech/LittleDOrS/releases/tag/v0.1.0) を導入します。
2. [Releases](https://github.com/siska-tech/LittleCircuit/releases) から `littlecircuit-0.1.0-sdkit.zip` をダウンロードします。
3. 中の `sd/` フォルダの中身（`bin/`、`data/`、`lcircuit/`）を SD カードのルートへコピーします。
4. ホーム画面の「ツール」カテゴリから **LittleCircuit** を起動します。題名画面で `N` は新しい回路、`O` は 22 個の見本と保存済み回路です。

## ビルド

### ホスト試験とツール

```sh
cargo test --release
cargo build --release -p littlecircuit-tools
```

`littledors-sdk` と `littledors-gui` は [siska-tech/LittleDOrS](https://github.com/siska-tech/LittleDOrS)（`v0.1.0`）から Cargo が自動取得します。

### `LCIRCUIT.XAP` と SD キット

`thumbv6m-none-eabi` ターゲット、Node.js、および [LittleDOʳS v0.1.0](https://github.com/siska-tech/LittleDOrS) のソース（`module-stdapps.x`・`stack-bound.cjs`・`littledors-pack`）が必要です。

```sh
rustup target add thumbv6m-none-eabi
LITTLEDORS_DIR=/path/to/LittleDOrS bash xap/build.sh
bash sdkit/build.sh
```

## 文書（`docs/`）

| 文書 | 内容 |
| --- | --- |
| [CONTROLS](docs/CONTROLS.md) | キー |
| [COMPONENT-REFERENCE](docs/COMPONENT-REFERENCE.md) | 部品 |
| [CIRCUIT-GALLERY](docs/CIRCUIT-GALLERY.md) | 見本 22 個（8 bit CPU 命令一覧を含む） |
| [SCHEMATIC-EDITOR](docs/SCHEMATIC-EDITOR.md) / [LOGIC-ANALYZER](docs/LOGIC-ANALYZER.md) | 編集 / 波形 |
| [SIMULATION-SEMANTICS](docs/SIMULATION-SEMANTICS.md) | シミュレーションの仕様 |
| [PROJECT-FORMAT](docs/PROJECT-FORMAT.md) | ファイル形式 |
| [ARCHITECTURE](docs/ARCHITECTURE.md) / [PRODUCT-DESIGN](docs/PRODUCT-DESIGN.md) / [RESOURCE-BUDGET](docs/RESOURCE-BUDGET.md) | 構成 / 設計 / 資源 |
| [PERFORMANCE-REPORT](docs/PERFORMANCE-REPORT.md) / [QUALIFICATION](docs/QUALIFICATION.md) | 性能 / 試験 |
| [KNOWN-LIMITATIONS](docs/KNOWN-LIMITATIONS.md) | 制約 |
| [HARDWARE-INTEGRATION-DESIGN](docs/HARDWARE-INTEGRATION-DESIGN.md) | 実機連携の設計（未実装） |

## ライセンス

Copyright 2026 Siska Tech Lab. Apache License 2.0（[LICENSE](LICENSE)）。実行時のシステムフォント参照については [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) をご覧ください。
