//! Interface text in English, Japanese and Vietnamese. Glyphs come from the
//! system face; nothing here adds font data.
use littlecircuit_engine::Kind;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Lang {
    #[default]
    En,
    Ja,
    Vi,
}
impl Lang {
    pub const ALL: [Self; 3] = [Self::En, Self::Ja, Self::Vi];
    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % 3]
    }
}

macro_rules! strings {
    ($($id:ident $en:literal $ja:literal $vi:literal)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        pub enum S { $($id),* }
        const TABLE: &[[&str; 3]] = &[$([$en, $ja, $vi]),*];
    };
}

impl S {
    pub fn get(self, lang: Lang) -> &'static str {
        TABLE[self as usize][lang as usize]
    }
}

strings! {
    // Menus
    File "File" "ファイル" "Tệp"
    Edit "Edit" "編集" "Sửa"
    Simulate "Sim" "実行" "Chạy"
    View "View" "表示" "Xem"
    Tools "Tools" "道具" "Công cụ"
    New "New circuit" "新しい回路" "Mạch mới"
    Open "Open / gallery" "開く・見本" "Mở / mẫu"
    Save "Save" "保存" "Lưu"
    SaveAs "Save as..." "別名で保存" "Lưu thành..."
    ExportNetlist "Export netlist" "ネットリスト出力" "Xuất netlist"
    ExportVcd "Export VCD" "VCD 出力" "Xuất VCD"
    ExportWave "Export wave CSV" "波形 CSV 出力" "Xuất sóng CSV"
    ExportTruth "Export truth CSV" "真理値表 CSV 出力" "Xuất bảng CSV"
    Quit "Quit" "終了" "Thoát"
    Undo "Undo" "元に戻す" "Hoàn tác"
    Redo "Redo" "やり直す" "Làm lại"
    Cut "Cut" "切り取り" "Cắt"
    Copy "Copy" "コピー" "Chép"
    Paste "Paste" "貼り付け" "Dán"
    Duplicate "Duplicate" "複製" "Nhân đôi"
    SelectAll "Select all" "すべて選択" "Chọn hết"
    Properties "Properties" "特性" "Thuộc tính"
    CircuitTitle "Circuit title" "回路の題名" "Tên mạch"
    RunPause "Run / pause" "実行・一時停止" "Chạy / dừng"
    Step "Step one instant" "1 時点進める" "Tiến một bước"
    StepClock "Next clock edge" "次のクロックまで" "Tới cạnh xung"
    RunUntil "Run until..." "指定時刻まで" "Chạy đến..."
    Reset "Reset" "リセット" "Đặt lại"
    Faster "Faster" "速く" "Nhanh hơn"
    Slower "Slower" "遅く" "Chậm hơn"
    ZoomIn "Zoom in" "拡大" "Phóng to"
    ZoomOut "Zoom out" "縮小" "Thu nhỏ"
    Fit "Fit circuit" "全体表示" "Vừa khung"
    Center "Center cursor" "カーソルを中央へ" "Vào giữa"
    Analyzer "Logic analyzer" "ロジックアナライザー" "Phân tích logic"
    Sheets "Subcircuits" "子回路" "Mạch con"
    Parent "Leave subcircuit" "親回路へ戻る" "Ra mạch cha"
    ThemeName "Theme" "配色" "Giao diện"
    Language "Language" "言語 Language" "Ngôn ngữ"
    Diagnostics "Diagnostics" "診断" "Chẩn đoán"
    Truth "Truth table" "真理値表" "Bảng chân trị"
    Info "Circuit info" "回路情報" "Thông tin mạch"
    AddProbe "Probe this net" "この線を計測" "Đo dây này"
    Description "Description" "回路の説明" "Mô tả"
    Help "Help" "ヘルプ" "Trợ giúp"
    // Softkeys
    KHelp "Help" "ヘルプ" "Giúp"
    KParts "Parts" "部品" "L.kiện"
    KWave "Wave" "波形" "Sóng"
    KMenu "Menu" "Menu" "Menu"
    KRun "Run" "実行" "Chạy"
    KPause "Pause" "停止" "Dừng"
    // Status and messages
    Placing "Enter: place  R: rotate  F: flip  Esc: end" "Enter 配置  R 回転  F 反転  Esc 終了" "Enter: đặt  R: xoay  F: lật  Esc"
    Wiring "Enter: corner or end  /: bend  Esc" "Enter 角・終点  / 曲げ方  Esc 中止" "Enter: góc/cuối  /: hướng gấp  Esc"
    Moving "Arrows, then Enter  Esc: cancel" "矢印で移動 Enter で確定  Esc 中止" "Mũi tên rồi Enter  Esc: hủy"
    Selecting "Arrows, then Enter  Esc: cancel" "矢印で範囲 Enter で選択  Esc 中止" "Mũi tên rồi Enter  Esc: hủy"
    Selected "selected" "個選択" "đã chọn"
    NoUndo "Nothing to undo" "戻す操作がありません" "Không có gì để hoàn tác"
    NoRedo "Nothing to redo" "やり直す操作がありません" "Không có gì để làm lại"
    NothingHere "Nothing here" "ここには何もありません" "Không có gì ở đây"
    Copied "Copied" "コピーしました" "Đã chép"
    TooManyCopied "Too much to copy (48 parts)" "コピーは部品 48 個までです" "Quá nhiều (tối đa 48)"
    ErrParts "Limit: 256 parts" "上限です: 部品 256 個" "Giới hạn: 256 linh kiện"
    ErrWires "Limit: 1024 wires" "上限です: 配線 1024 本" "Giới hạn: 1024 dây"
    ErrWords "Limit: 1024 ROM words" "上限です: ROM 1024 語" "Giới hạn: 1024 từ ROM"
    ErrOutside "Off the sheet" "シートの外です" "Ra ngoài trang"
    ErrNets "Refused: would short or cut a net" "接続が変わるため中止しました" "Từ chối: sẽ chập hoặc đứt dây"
    ErrRecursion "A subcircuit cannot contain itself" "子回路は自分を含められません" "Mạch con không thể chứa chính nó"
    ErrTooLarge "Too much for one step" "一度に変更できる量を超えました" "Quá nhiều cho một bước"
    HistoryLost "Undo history was cleared" "取り消し履歴を消去しました" "Đã xóa lịch sử hoàn tác"
    ProbeOn "Channel on" "計測を開始" "Bật kênh"
    ProbeOff "Channel off" "計測を解除" "Tắt kênh"
    ProbesFull "All 8 channels are in use" "8 チャンネルすべて使用中です" "Đã dùng hết 8 kênh"
    ProbeMain "Probes work on the main sheet" "計測は主回路の線だけです" "Chỉ đo ở mạch chính"
    Halted "Stopped: see Diagnostics" "停止しました。診断を見てください" "Đã dừng: xem Chẩn đoán"
    CannotRun "Cannot run: see Diagnostics" "実行できません。診断を見てください" "Không chạy được: xem Chẩn đoán"
    Saved "Saved" "保存しました" "Đã lưu"
    Loaded "Loaded" "読み込みました" "Đã mở"
    ReadOnly "Read-only storage: not saved" "読取り専用のため保存できません" "Bộ nhớ chỉ đọc: chưa lưu được"
    NoFolder "No /data folder on the card" "カードに data フォルダーがありません" "Thẻ không có thư mục data"
    IoError "Storage error. Circuit kept in memory" "入出力エラー。回路は残っています" "Lỗi lưu trữ. Mạch vẫn còn"
    BadFile "Damaged or not a circuit file" "壊れているか回路ファイルではありません" "Tệp hỏng hoặc không phải mạch"
    NewerFile "Made by a newer version" "新しい版で作られたファイルです" "Tệp của phiên bản mới hơn"
    Working "Working..." "処理中..." "Đang xử lý..."
    // Dialogs
    Unsaved "Discard unsaved changes?" "保存していない変更を捨てますか?" "Bỏ các thay đổi chưa lưu?"
    Overwrite "Replace the existing file?" "同じ名前のファイルを置き換えますか?" "Thay tệp đã có?"
    YesNo "Y: yes   N: no" "Y はい   N いいえ" "Y: có   N: không"
    AskName "File name (8 letters)" "ファイル名 (英数 8 文字)" "Tên tệp (8 ký tự)"
    AskLabel "Label (8 letters)" "ラベル (英数 8 文字)" "Nhãn (8 ký tự)"
    AskNet "Net name (same name = connected)" "線の名前 (同じ名前はつながる)" "Tên dây (trùng tên = nối)"
    AskDelay "Delay in ns (0-65535)" "遅延 ns (0-65535)" "Trễ ns (0-65535)"
    AskHalf "Half period in ns" "半周期 ns" "Nửa chu kỳ ns"
    AskValue "Value in hex" "値 (16 進)" "Giá trị (hex)"
    AskTime "Virtual time in ns" "仮想時刻 ns" "Thời gian ảo ns"
    AskTitle "Title" "題名" "Tên"
    // Files
    Gallery "gallery" "見本" "mẫu"
    NoFiles "No files" "ファイルがありません" "Không có tệp"
    Untitled "untitled" "無題" "chưa đặt tên"
    // Properties
    PLabel "Label" "ラベル" "Nhãn"
    PWidth "Width (bits)" "幅 (bit)" "Độ rộng (bit)"
    PInputs "Inputs" "入力数" "Số ngõ vào"
    PSelect "Select bits" "選択 bit 数" "Số bit chọn"
    PGroups "Groups" "分割数" "Số nhóm"
    PAddress "Address bits" "アドレス bit 数" "Số bit địa chỉ"
    PSheet "Subcircuit" "子回路" "Mạch con"
    PDelay "Delay" "遅延" "Trễ"
    PValue "Value" "値" "Giá trị"
    PPeriod "Period" "周期" "Chu kỳ"
    PEdge "Clock edge" "クロックの向き" "Cạnh xung"
    PRising "rising" "立ち上がり" "lên"
    PFalling "falling" "立ち下がり" "xuống"
    PInit "Initial state" "初期状態" "Trạng thái đầu"
    PStart "Starts" "開始" "Bắt đầu"
    PShow "Show" "表示" "Hiển thị"
    PBinary "binary" "2 進" "nhị phân"
    PHex "hex" "16 進" "hex"
    PWords "Edit words" "内容を編集" "Sửa nội dung"
    // Diagnostics
    DNone "No problems found" "問題はありません" "Không có vấn đề"
    DOpen "input not connected" "入力が未接続" "ngõ vào chưa nối"
    DFloating "net without a driver" "駆動する出力がない線" "dây không có nguồn"
    DMany "several outputs on one net" "出力どうしが直結" "nhiều ngõ ra chung dây"
    DWidth "bus width mismatch" "バス幅の不一致" "lệch độ rộng bus"
    DZeroLoop "loop without delay" "遅延のないループ" "vòng lặp không trễ"
    DBad "bad parameter" "パラメーター不正" "tham số sai"
    DRecursion "subcircuit contains itself" "子回路が自分を含む" "mạch con chứa chính nó"
    DLoop "feedback through gates" "ゲートの帰還ループ" "hồi tiếp qua cổng"
    DUnused "output not used" "出力が未使用" "ngõ ra không dùng"
    DDeep "limit: 8 levels" "上限: 階層 8 段" "giới hạn: 8 cấp"
    DInstances "limit: 64 instances" "上限: 子回路 64 個" "giới hạn: 64 mạch con"
    DParts "limit: 512 parts in all" "上限: 展開後 512 部品" "giới hạn: 512 linh kiện"
    DPins "limit: pins" "上限: ピン数" "giới hạn: số chân"
    DNets "limit: 1024 nets" "上限: 1024 ネット" "giới hạn: 1024 dây"
    DOutputs "limit: 1024 outputs" "上限: 1024 出力" "giới hạn: 1024 ngõ ra"
    DMemory "limit: 1024 RAM words" "上限: RAM 1024 語" "giới hạn: 1024 từ RAM"
    DConflict "0 and 1 drive one net" "0 と 1 が衝突" "0 và 1 xung đột"
    DUnstable "oscillating" "発振しています" "đang dao động"
    DDelta "cannot settle: stopped" "値が決まらず停止" "không ổn định: đã dừng"
    DTime "end of virtual time" "仮想時間の上限" "hết thời gian ảo"
    CDesign "design" "設計" "thiết kế"
    CHint "hint" "注意" "gợi ý"
    CResource "limit" "上限" "giới hạn"
    CRun "running" "実行中" "khi chạy"
    // Truth table
    TNoInputs "Needs switches or input ports" "スイッチか入力ポートが必要です" "Cần công tắc hoặc ngõ vào"
    TNoOutputs "Needs LEDs, probes or output ports" "LED・プローブ・出力ポートが必要です" "Cần LED, đầu đo hoặc ngõ ra"
    TInputs "More than 8 input bits" "入力は 8 bit までです" "Quá 8 bit ngõ vào"
    TOutputs "More than 16 output bits" "出力は 16 bit までです" "Quá 16 bit ngõ ra"
    TSequential "Has clocks or memory: no truth table" "記憶やクロックを含むため作れません" "Có nhớ hoặc xung: không lập bảng"
    TKeys "Left/Right: output  K: map" "左右 出力  K カルノー図" "Trái/Phải: ngõ ra  K: bìa K"
    TNoMap "Map: up to 4 inputs, no X" "カルノー図は 4 入力まで、X なし" "Bìa K: tối đa 4 ngõ vào, không X"
    // Info
    IParts "Parts" "部品" "Linh kiện"
    IWires "Wires" "配線" "Dây"
    IFlat "Expanded parts" "展開後の部品" "Linh kiện (mở rộng)"
    INets "Nets" "ネット" "Dây nối"
    IInstances "Instances" "実体" "Thể hiện"
    IEvents "Events" "イベント" "Sự kiện"
    IQueue "Queue peak" "待ち行列の最大" "Hàng đợi cao nhất"
    IConflicts "Conflicts" "競合" "Xung đột"
    IRom "ROM words" "ROM 語数" "Từ ROM"
    IUndo "Undo records" "取り消し記録" "Bản ghi hoàn tác"
    // Analyzer
    WNoProbe "Press O on a wire to add a channel" "線の上で O を押すと計測します" "Nhấn O trên dây để thêm kênh"
    WTrigger "Trigger" "トリガー" "Kích"
    Virtual "virtual time" "仮想時間" "thời gian ảo"
    Tagline "Draw, run and measure logic" "描いて、動かして、測る論理回路" "Vẽ, chạy và đo mạch logic"
    TitleKeys "N new   O open   Enter continue" "N 新規   O 開く   Enter 続ける" "N: mới   O: mở   Enter: tiếp"
}

/// Title and text of each help page.
pub const HELP: [[&str; 3]; 4] = [
    [
        "DRAW\nP  parts list\nW  wire (Enter = corner or end)\nR F  rotate, flip\nM D  move, duplicate\nDel  delete\nE  properties   L  label\nN  net label\nJ  junction on a crossing\nB S  box, add to selection\nC X V  copy, cut, paste\nU Y  undo, redo",
        "描く\nP  部品一覧\nW  配線 (Enter で角・終点)\nR F  回転・反転\nM D  移動・複製\nDel  削除\nE  特性   L  ラベル\nN  線の名前\nJ  交差を接続・解除\nB S  範囲選択・追加選択\nC X V  コピー・切り取り・貼り付け\nU Y  元に戻す・やり直す",
        "VẼ\nP  danh sách linh kiện\nW  dây (Enter = góc hoặc cuối)\nR F  xoay, lật\nM D  di chuyển, nhân đôi\nDel  xóa\nE  thuộc tính   L  nhãn\nN  tên dây\nJ  nối tại chỗ cắt\nB S  chọn vùng, thêm chọn\nC X V  chép, cắt, dán\nU Y  hoàn tác, làm lại",
    ],
    [
        "RUN\nF5  run / pause\n.  one instant   ,  clock edge\n[ ]  slower, faster\nBackslash  reset\nSpace  switch or button here\n1-9  switch number 1-9\nI K  into / out of a subcircuit\nT  truth table\n!  diagnostics",
        "動かす\nF5  実行・一時停止\n.  1 時点   ,  次のクロック\n[ ]  遅く・速く\n\\  リセット\nSpace  ここのスイッチ・ボタン\n1-9  1-9 番目のスイッチ\nI K  子回路に入る・出る\nT  真理値表\n!  診断",
        "CHẠY\nF5  chạy / dừng\n.  một bước   ,  cạnh xung\n[ ]  chậm, nhanh\n\\  đặt lại\nSpace  công tắc / nút tại đây\n1-9  công tắc số 1-9\nI K  vào / ra mạch con\nT  bảng chân trị\n!  chẩn đoán",
    ],
    [
        "MEASURE\nO  probe the net under the cursor\nA  analyzer: split, full, off\nIn the full view:\narrows  time, channel\nEnter  second cursor\n< >  previous, next edge\n+ -  zoom\nT  trigger   P  pattern\nC  single / continuous\nF  freeze   X  remove",
        "測る\nO  カーソル下の線を計測\nA  波形: 分割・全画面・閉じる\n全画面では:\n矢印  時刻・チャンネル\nEnter  2 本目のカーソル\n< >  前後の変化点\n+ -  拡大・縮小\nT  トリガー   P  パターン\nC  単発・連続\nF  固定   X  外す",
        "ĐO\nO  đo dây dưới con trỏ\nA  sóng: chia, toàn màn, tắt\nTrong toàn màn hình:\nmũi tên  thời gian, kênh\nEnter  con trỏ thứ hai\n< >  cạnh trước, sau\n+ -  thu phóng\nT  kích   P  mẫu\nC  một lần / liên tục\nF  giữ   X  bỏ kênh",
    ],
    [
        "SIGNALS\nthick line  1\nthin line  0\ndashes, X  unknown\ndots, Z  not driven\ndouble line  bus\n!  0 and 1 collide\n~  oscillating\nAll times are simulated.",
        "信号の見方\n太線  1\n細線  0\n破線と X  不定\n点線と Z  駆動なし\n二重線  バス\n!  0 と 1 の衝突\n~  発振\n時刻はすべて仮想時間です。",
        "TÍN HIỆU\nnét đậm  1\nnét mảnh  0\nnét đứt, X  không rõ\nchấm, Z  không có nguồn\nnét đôi  bus\n!  0 và 1 va chạm\n~  dao động\nMọi thời gian là mô phỏng.",
    ],
];

/// One line about a component, for the palette.
pub fn about(k: Kind, lang: Lang) -> &'static str {
    let t: [&str; 3] = match k {
        Kind::Switch => ["on/off or a value", "0/1 や値を入れる", "bật/tắt hoặc giá trị"],
        Kind::Button => ["1 while pressed", "押す間だけ 1", "1 khi nhấn"],
        Kind::Const => ["fixed value", "決まった値", "giá trị cố định"],
        Kind::Clock => ["square wave", "周期的な 0/1", "xung vuông"],
        Kind::Power => ["always 1", "常に 1", "luôn 1"],
        Kind::Ground => ["always 0", "常に 0", "luôn 0"],
        Kind::PullUp => ["1 if not driven", "駆動なしなら 1", "1 khi thả nổi"],
        Kind::PullDown => ["0 if not driven", "駆動なしなら 0", "0 khi thả nổi"],
        Kind::Led => ["lamp", "ランプ", "đèn"],
        Kind::Probe => ["shows a value", "値を表示", "hiện giá trị"],
        Kind::SevenSeg => ["7 segments a-g", "7 セグメント a-g", "7 đoạn a-g"],
        Kind::HexDisplay => ["4 bits as a digit", "4 bit を 1 桁で", "4 bit thành chữ số"],
        Kind::BinDisplay => ["bits or hex", "2 進・16 進表示", "nhị phân hoặc hex"],
        Kind::Not => ["inverter", "反転", "đảo"],
        Kind::Buffer => ["same value, later", "遅れて同じ値", "giữ nguyên, trễ"],
        Kind::And => ["1 if all are 1", "全部 1 なら 1", "1 nếu tất cả 1"],
        Kind::Nand => ["AND, inverted", "AND の反転", "AND đảo"],
        Kind::Or => ["1 if any is 1", "どれか 1 なら 1", "1 nếu có 1"],
        Kind::Nor => ["OR, inverted", "OR の反転", "OR đảo"],
        Kind::Xor => ["1 if odd count", "1 が奇数個なら 1", "1 nếu số lẻ"],
        Kind::Xnor => ["1 if even count", "1 が偶数個なら 1", "1 nếu số chẵn"],
        Kind::Tri => ["off = Z", "EN=0 で Z", "tắt = Z"],
        Kind::Mux => ["selects an input", "入力を選ぶ", "chọn ngõ vào"],
        Kind::Demux => ["selects an output", "出力先を選ぶ", "chọn ngõ ra"],
        Kind::Encoder => ["highest 1 -> number", "最上位の 1 の番号", "vị trí bit 1 cao nhất"],
        Kind::Decoder => ["number -> one line", "番号の線だけ 1", "số -> một dây"],
        Kind::HalfAdder => ["A + B", "A + B", "A + B"],
        Kind::FullAdder => ["A + B + carry", "A + B + 桁上げ", "A + B + nhớ"],
        Kind::Adder => ["adds two buses", "バスの加算", "cộng hai bus"],
        Kind::Comparator => ["greater/equal/less", "大小の比較", "so sánh"],
        Kind::Splitter => ["bus -> groups", "バスを分ける", "tách bus"],
        Kind::Joiner => ["groups -> bus", "バスにまとめる", "gộp bus"],
        Kind::SrLatch => ["set / reset", "セット・リセット", "đặt / xóa"],
        Kind::DLatch => ["follows D while E", "E の間 D に追従", "theo D khi E"],
        Kind::Dff => ["D at clock edge", "クロックで D を記憶", "nhớ D theo xung"],
        Kind::Jkff => ["set/reset/toggle", "セット・解除・反転", "đặt/xóa/đảo"],
        Kind::Tff => ["toggles if T", "T=1 で反転", "đảo khi T"],
        Kind::Register => ["stores a bus", "バスを記憶", "nhớ một bus"],
        Kind::ShiftReg => ["shifts up by one", "1 bit ずつずらす", "dịch một bit"],
        Kind::Counter => ["counts clocks", "クロックを数える", "đếm xung"],
        Kind::ProgCounter => ["counts or loads", "計数と読込み", "đếm hoặc nạp"],
        Kind::Rom => ["fixed table", "固定の表", "bảng cố định"],
        Kind::Ram => ["read/write memory", "読み書きメモリー", "bộ nhớ đọc/ghi"],
        Kind::Alu => ["8 operations", "8 種の演算", "8 phép toán"],
        Kind::NetLabel => ["joins equal names", "同名の線をつなぐ", "nối cùng tên"],
        Kind::InPort => ["subcircuit input", "子回路の入力", "ngõ vào mạch con"],
        Kind::OutPort => ["subcircuit output", "子回路の出力", "ngõ ra mạch con"],
        Kind::Sub => ["uses a subcircuit", "子回路を使う", "dùng mạch con"],
        Kind::Text => ["a short note", "短い注記", "ghi chú ngắn"],
        Kind::None => [""; 3],
    };
    t[lang as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 48 pixels of text beside each function key number.
    #[test]
    fn function_key_names_fit() {
        for s in [S::KHelp, S::KParts, S::KWave, S::KMenu, S::KRun, S::KPause] {
            for lang in Lang::ALL {
                let t = s.get(lang);
                let width: usize = t.chars().map(|c| if c < '\u{2e80}' { 8 } else { 16 }).sum();
                assert!(width <= 48, "{t}");
            }
        }
    }
}
