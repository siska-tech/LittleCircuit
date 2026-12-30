# 見本回路

`tools/gallery/*.txt` が原本で、`lctool gallery DIR` が配置と配線をして LCT1 にする。すべて編集でき、実行できる。各回路は英日越の説明、入力、計測点、期待値を持ち、`lctool gallery` と `cargo test` が期待値を確かめる。

| ファイル | 内容 | 追加の確認 |
|---|---|---|
| 01GATES | 基本ゲート | |
| 02XOR | AND・OR・NOT で XOR | |
| 03DEMORG | ド・モルガンの法則 | |
| 04NANDUN | NAND だけで全ゲート | |
| 05HALFAD | 半加算器 | 全入力 |
| 06FULLAD | 全加算器 | 全入力 |
| 07ADDER4 | 4 bit 加算器（子回路 4 個） | 全 256 通り |
| 08SRLATC | NOR の SR ラッチ | |
| 09DFLIPF | D フリップフロップ | |
| 10COUNTE | カウンター | |
| 11SHIFT | シフトレジスター | |
| 12MUX | ゲート版と部品版の MUX | |
| 13SEVENS | 7 セグメント | 0〜9 の形 |
| 14TRAFFI | 信号機 | |
| 15PWM | PWM | |
| 16TRIBUS | トライステートのバスと衝突 | |
| 17ALU4 | 4 bit ALU | 全 2,048 通り |
| 18ALU8 | 8 bit ALU（ALU4 を 2 個） | 4,000 通り |
| 19REGFIL | レジスターファイル | |
| 20PCOUNT | プログラムカウンター | |
| 21DECODE | 命令デコーダー | |
| 22CPU | 8 bit CPU | 出力の全系列 |

## 22CPU

命令は 8 bit。上位 4 bit が命令、下位 4 bit が値または番地。

| 上位 | 命令 | 上位 | 命令 |
|---|---|---|---|
| 0 | ADDI n | 4 | STA m |
| 1 | SUBI n | 5 | OUT |
| 2 | LDI n | 6 | JMP a |
| 3 | LDA m | 7 | JNZ a |

8〜F は ACC と RAM[m] の演算（ALU の OP は 上位 4 bit の下 3 bit）。制御信号は制御 ROM が作る。収録プログラムは 5+4+3+2+1 を計算し、途中の和 05 09 0C 0E 0F を順に出力して止まる。`PROGRAM` の ROM を `E` で書き換えれば別のプログラムになる。教育用の小さな設計で、既存 CPU との互換はない。
