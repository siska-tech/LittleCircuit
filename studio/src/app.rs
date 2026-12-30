//! The application: keys in, state changes and dirty rectangles out. It
//! knows nothing about the device; the shell (XAP or host tool) feeds keys
//! and time, performs [`Job`]s and presents what `paint` draws.
use crate::draw::{Buf, THEMES, Time};
use crate::i18n::{HELP, Lang, S};
use crate::symbols::Port;
use littledors_gui::render::{DirtyList, Rect};
use littlecircuit_engine::analyzer::{Analyzer, CHANNELS, Condition, Mode, State};
use littlecircuit_engine::check::{NOWHERE, Report, check, running};
use littlecircuit_engine::circuit::{Circuit, Point, ProbeRef, SHEETS};
use littlecircuit_engine::edit::{Clip, EditError, Editor, Selection, Transform};
use littlecircuit_engine::format::{LoadError, probed};
use littlecircuit_engine::kind::{ALL, ALT, FALLING, INIT_X};
use littlecircuit_engine::sim::{Halt, Stop};
use littlecircuit_engine::truth::{Table, TruthError};
use littlecircuit_engine::{Comp, Kind, Sim};

/// The document and everything derived from it. Too large for a stack: the
/// device keeps it in `.bss`, the host in a box.
pub struct World {
    pub circuit: Circuit,
    pub sim: Sim,
    pub analyzer: Analyzer,
    pub editor: Editor,
    pub clip: Clip,
    pub table: Table,
    pub report: Report,
    /// Wire slots in use end here.
    pub wire_end: u16,
}

impl World {
    pub const fn new() -> Self {
        Self {
            circuit: Circuit::new(),
            sim: Sim::new(),
            analyzer: Analyzer::new(),
            editor: Editor::new(),
            clip: Clip::new(),
            table: Table::new(),
            report: Report::new(),
            wire_end: 0,
        }
    }

    /// Check and build the simulation, back at time 0.
    pub fn rebuild(&mut self) -> bool {
        let ok = check(&self.circuit, &mut self.sim, 0, &mut self.report).is_ok();
        self.attach();
        self.wire_end = self.circuit.wires.iter().rposition(|w| w.used()).map_or(0, |i| i as u16 + 1);
        ok
    }

    /// Connect the analyzer channels to their nets and restart the capture.
    pub fn attach(&mut self) {
        let (c, sim, a) = (&self.circuit, &mut self.sim, &mut self.analyzer);
        for (ch, p) in c.probes.iter().enumerate() {
            a.widths[ch] = 0;
            let Some(k) = probed(c, p).filter(|k| k.sheet == 0) else { continue };
            if let Some(net) = sim.pin_net(0, p.comp as usize - 1, p.pin as usize) {
                a.nets[ch] = net;
                a.widths[ch] = c.pin(k, p.pin as usize).width.max(sim.net_width[net as usize]).max(1);
            }
        }
        let (nets, widths) = (a.nets, a.widths);
        sim.watch((0..CHANNELS).filter(|&ch| widths[ch] != 0).map(|ch| nets[ch]));
        let sim = &*sim;
        a.start(sim.now, |n| sim.value(n));
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Esc,
    Tab,
    Backspace,
    Delete,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    F(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: Key,
    pub down: bool,
    pub ctrl: bool,
}

pub const W: i32 = 320;
pub const CANVAS_TOP: i32 = 28;
pub const CANVAS_BOTTOM: i32 = 288;
/// Height of the waveforms below the schematic.
pub const SPLIT: i32 = 96;
pub const CELLS: [i32; 7] = [3, 4, 6, 8, 10, 12, 16];
/// Simulated ns per second.
pub const SPEEDS: [u64; 9] = [10, 100, 1_000, 10_000, 100_000, 1_000_000, 10_000_000, 100_000_000, 1_000_000_000];
const DEFAULT_SPEED: u8 = 2;
/// ns per pixel of the waveform view.
pub const SCALES: [u64; 22] = [
    1, 2, 5, 10, 20, 50, 100, 200, 500, 1_000, 2_000, 5_000, 10_000, 20_000, 50_000, 100_000, 200_000, 500_000, 1_000_000, 2_000_000,
    5_000_000, 10_000_000,
];
pub const MAX_FILES: usize = 48;
/// Names and values are drawn left of this column.
pub const WAVE_LEFT: i32 = 62;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Read-only samples on the card.
    Gallery,
    /// The writable folder.
    Data,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileEntry {
    /// 8.3 name without the extension.
    pub name: [u8; 8],
    pub place: Place,
}
impl FileEntry {
    pub const EMPTY: Self = Self { name: [0; 8], place: Place::Data };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Export {
    Netlist,
    Vcd,
    Wave,
    Truth,
}

/// Work for the shell. It answers with [`Studio::done`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    /// Fill `files` and `file_count`.
    List,
    /// Verify the file completely, then load it into the circuit.
    Load(FileEntry),
    /// Fails with `Exists` instead of overwriting unless `replace`.
    Save { name: [u8; 8], replace: bool },
    Export { what: Export, name: [u8; 8], replace: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    ReadOnly,
    /// The writable volume lacks its folder.
    NoFolder,
    /// There is a file of that name.
    Exists,
    Io,
    Format(LoadError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub lang: Lang,
    pub theme: u8,
    /// Last files, newest first; an empty name ends the list.
    pub recent: [FileEntry; 4],
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Place(Comp),
    Wire { points: [Point; 16], n: u8, down_first: bool },
    Move { from: Point },
    Area { from: Point },
    Paste,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Label(u8),
    NetLabel,
    Delay(u8),
    Half(u8),
    Value(u8),
    Until,
    SaveAs,
    Export(Export),
    Title,
    SheetName(u8),
    Trigger,
}

/// What to do after "discard changes?" or "replace?".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    New,
    Load(FileEntry),
    Quit,
    /// Repeat the job, replacing the file.
    Overwrite(Job),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    None,
    Title,
    Menu { menu: u8, item: u8 },
    Palette { at: u8 },
    Props { slot: u8, row: u8 },
    Words { slot: u8, at: u8 },
    Files { at: u8 },
    Prompt(Ask),
    Confirm(Then),
    Diag { at: u8 },
    Truth { row: u8, out: u8, map: bool },
    Info,
    Help { page: u8 },
    Note,
    Sheets { at: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wave {
    Off,
    Split,
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaveView {
    pub left: u64,
    pub scale: u8,
    pub cursor: u64,
    pub marker: Option<u64>,
    pub channel: u8,
    /// Keep the newest time at the right edge.
    pub follow: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    New,
    Open,
    Save,
    SaveAs,
    Export(Export),
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Duplicate,
    SelectAll,
    Properties,
    CircuitTitle,
    RunPause,
    Step,
    StepClock,
    RunUntil,
    Reset,
    Faster,
    Slower,
    ZoomIn,
    ZoomOut,
    Fit,
    Center,
    Analyzer,
    Sheets,
    Parent,
    Theme,
    Language,
    Diagnostics,
    Truth,
    Info,
    AddProbe,
    Description,
    Help,
}

type Item = (Cmd, S, &'static str);
pub const MENUS: [(S, &[Item]); 5] = [
    (
        S::File,
        &[
            (Cmd::New, S::New, ""),
            (Cmd::Open, S::Open, "^O"),
            (Cmd::Save, S::Save, "^S"),
            (Cmd::SaveAs, S::SaveAs, ""),
            (Cmd::CircuitTitle, S::CircuitTitle, ""),
            (Cmd::Export(Export::Netlist), S::ExportNetlist, ""),
            (Cmd::Export(Export::Vcd), S::ExportVcd, ""),
            (Cmd::Export(Export::Wave), S::ExportWave, ""),
            (Cmd::Export(Export::Truth), S::ExportTruth, ""),
            (Cmd::Quit, S::Quit, "^Q"),
        ],
    ),
    (
        S::Edit,
        &[
            (Cmd::Undo, S::Undo, "U"),
            (Cmd::Redo, S::Redo, "Y"),
            (Cmd::Cut, S::Cut, "X"),
            (Cmd::Copy, S::Copy, "C"),
            (Cmd::Paste, S::Paste, "V"),
            (Cmd::Duplicate, S::Duplicate, "D"),
            (Cmd::SelectAll, S::SelectAll, "^A"),
            (Cmd::Properties, S::Properties, "E"),
        ],
    ),
    (
        S::Simulate,
        &[
            (Cmd::RunPause, S::RunPause, "F5"),
            (Cmd::Step, S::Step, "."),
            (Cmd::StepClock, S::StepClock, ","),
            (Cmd::RunUntil, S::RunUntil, ""),
            (Cmd::Reset, S::Reset, "\\"),
            (Cmd::Faster, S::Faster, "]"),
            (Cmd::Slower, S::Slower, "["),
        ],
    ),
    (
        S::View,
        &[
            (Cmd::ZoomIn, S::ZoomIn, "+"),
            (Cmd::ZoomOut, S::ZoomOut, "-"),
            (Cmd::Fit, S::Fit, "0"),
            (Cmd::Center, S::Center, "G"),
            (Cmd::Analyzer, S::Analyzer, "A"),
            (Cmd::Sheets, S::Sheets, "^P"),
            (Cmd::Parent, S::Parent, "K"),
            (Cmd::Theme, S::ThemeName, "^T"),
            (Cmd::Language, S::Language, "^L"),
        ],
    ),
    (
        S::Tools,
        &[
            (Cmd::Diagnostics, S::Diagnostics, "!"),
            (Cmd::Truth, S::Truth, "T"),
            (Cmd::Info, S::Info, ""),
            (Cmd::AddProbe, S::AddProbe, "O"),
            (Cmd::Description, S::Description, "?"),
            (Cmd::Help, S::Help, "F1"),
        ],
    ),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Label,
    Width,
    Count,
    Delay,
    Value,
    Half,
    Edge,
    Init,
    Show,
    Words,
}

/// Editable properties of a component.
pub fn fields(k: &Comp) -> ([Field; 8], usize) {
    let mut list = [Field::Label; 8];
    let mut n = 1;
    let mut add = |on: bool, f: Field| {
        if on {
            list[n] = f;
            n += 1;
        }
    };
    add(k.kind.has_width(), Field::Width);
    add(k.kind.n_range().1 > 0, Field::Count);
    add(k.kind.has_delay(), Field::Delay);
    add(matches!(k.kind, Kind::Switch | Kind::Const), Field::Value);
    add(k.kind == Kind::Clock, Field::Half);
    add(k.kind.is_clocked(), Field::Edge);
    add(k.kind.is_sequential(), Field::Init);
    add(matches!(k.kind, Kind::BinDisplay | Kind::Clock), Field::Show);
    add(k.kind == Kind::Rom, Field::Words);
    (list, n)
}

pub struct Studio {
    pub settings: Settings,
    pub settings_changed: bool,
    pub panel: Panel,
    pub tool: Tool,
    pub cursor: Point,
    pub sel: Selection,
    pub sheet: u8,
    /// Sub components that lead from the main sheet to this one.
    path: [u8; 8],
    depth: u8,
    /// Instance shown, if this sheet is part of the simulation.
    pub instance: Option<usize>,
    pub view: Port,
    pub zoom: u8,
    pub wave: Wave,
    pub wv: WaveView,
    pub running: bool,
    /// The simulation cannot keep up with the chosen speed.
    pub lagging: bool,
    pub speed: u8,
    target: u64,
    /// Rest of the time conversion, in ns * 1000.
    carry: u64,
    last_ms: u32,
    drawn_ms: u32,
    pressed: Option<u16>,
    pub message: Option<S>,
    message_until: u32,
    /// Text being typed.
    pub input: [u8; 24],
    pub input_len: u8,
    pub name: [u8; 8],
    saved_revision: u32,
    touched: bool,
    pub files: [FileEntry; MAX_FILES],
    pub file_count: u8,
    pub job: Option<Job>,
    busy: bool,
    /// The title was last painted with the mark for changes.
    star: bool,
    pub truth_error: Option<TruthError>,
    pub quit: bool,
    pub dirty: DirtyList<12>,
}

fn upper(b: u8) -> u8 {
    b.to_ascii_uppercase()
}

impl Studio {
    pub const fn new() -> Self {
        Self {
            settings: Settings { lang: Lang::En, theme: 0, recent: [FileEntry::EMPTY; 4] },
            settings_changed: false,
            panel: Panel::Title,
            tool: Tool::Select,
            cursor: (16, 12),
            sel: Selection::new(),
            sheet: 0,
            path: [0; 8],
            depth: 0,
            instance: None,
            view: Port { x: 0, y: 0, c: 8, top: CANVAS_TOP },
            zoom: 3,
            wave: Wave::Off,
            wv: WaveView { left: 0, scale: 3, cursor: 0, marker: None, channel: 0, follow: true },
            running: true,
            lagging: false,
            speed: DEFAULT_SPEED,
            target: 0,
            carry: 0,
            last_ms: 0,
            drawn_ms: 0,
            pressed: None,
            message: None,
            message_until: 0,
            input: [0; 24],
            input_len: 0,
            name: [0; 8],
            saved_revision: 0,
            touched: false,
            files: [FileEntry::EMPTY; MAX_FILES],
            file_count: 0,
            job: None,
            busy: false,
            star: false,
            truth_error: None,
            quit: false,
            dirty: DirtyList::new(320, 320, 1),
        }
    }

    pub fn t(&self, s: S) -> &'static str {
        s.get(self.settings.lang)
    }
    pub fn theme(&self) -> &'static crate::draw::Theme {
        &THEMES[self.settings.theme as usize % THEMES.len()]
    }
    pub fn modified(&self, w: &World) -> bool {
        self.touched || w.editor.revision != self.saved_revision
    }
    pub fn depth(&self) -> u8 {
        self.depth
    }

    // ----------------------------------------------------------- dirtiness

    pub fn canvas_height(&self) -> i32 {
        match self.wave {
            Wave::Off => CANVAS_BOTTOM - CANVAS_TOP,
            Wave::Split => CANVAS_BOTTOM - CANVAS_TOP - SPLIT,
            Wave::Full => 0,
        }
    }
    /// Screen rows of the waveforms.
    pub fn wave_rows(&self) -> (i32, i32) {
        (CANVAS_TOP + self.canvas_height(), CANVAS_BOTTOM)
    }
    fn mark(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.dirty.push(crate::draw::rect(x, y, w, h));
    }
    fn mark_canvas(&mut self) {
        self.mark(0, CANVAS_TOP, W, self.canvas_height());
    }
    fn mark_wave(&mut self) {
        let (top, bottom) = self.wave_rows();
        if self.wave != Wave::Off {
            self.mark(0, top, W, bottom - top);
        }
    }
    pub fn mark_all(&mut self) {
        self.dirty.mark_all();
    }
    fn mark_status(&mut self) {
        self.mark(0, CANVAS_BOTTOM, W, 16);
    }
    fn mark_tools(&mut self) {
        self.mark(0, 0, W, CANVAS_TOP);
        self.mark(0, 304, W, 16);
    }
    fn mark_cell(&mut self, (x, y): Point) {
        // At least the arms of the cursor.
        let (px, py, c) = (self.view.px(x as i32), self.view.py(y as i32), self.view.c.max(5));
        let r = rect_in(px - c, py - c, 2 * c + 1, 2 * c + 1, self.canvas());
        self.dirty.push(r);
    }
    pub fn canvas(&self) -> Rect {
        crate::draw::rect(0, CANVAS_TOP, W, self.canvas_height())
    }

    /// Mark what the simulation changed since the last call.
    fn mark_changes(&mut self, w: &mut World) {
        if w.sim.changed.iter().all(|&b| b == 0) {
            return;
        }
        if let Some(at) = self.instance
            && self.canvas_height() > 0
        {
            let sim = &w.sim;
            let hit = |net: Option<u16>| net.is_some_and(|n| sim.changed[n as usize / 32] >> (n % 32) & 1 != 0);
            let c = &w.circuit;
            let (p, area) = (self.view, self.canvas());
            for (i, k) in c.wires_on(self.sheet) {
                if hit(sim.wire_net(at, i)) {
                    let (x, y) = (p.px(k.x0 as i32), p.py(k.y0 as i32));
                    let r = rect_in(x - 3, y - 9, p.px(k.x1 as i32) - x + 11, p.py(k.y1 as i32) - y + 13, area);
                    self.dirty.push(r);
                }
            }
            for (i, k) in c.on_sheet(self.sheet) {
                if (0..c.pin_count(k)).any(|q| hit(sim.pin_net(at, i, q))) {
                    let (cw, ch) = c.size(k);
                    let (x, y) = (p.px(k.x as i32), p.py(k.y as i32));
                    let r = rect_in(x - p.c / 2, y - p.c / 2, (cw as i32 + 1) * p.c, (ch as i32 + 1) * p.c, area);
                    self.dirty.push(r);
                }
            }
        }
        // The value under the cursor.
        self.mark_status();
        w.sim.changed.fill(0);
    }

    pub fn say(&mut self, s: S) {
        self.message = Some(s);
        self.message_until = self.last_ms.wrapping_add(4000);
        self.mark_status();
    }

    // -------------------------------------------------------------- time

    /// Is something on the screen moving?
    pub fn animated(&self) -> bool {
        self.running || self.message.is_some() || matches!(self.panel, Panel::Truth { .. })
    }

    /// Advance the simulation to match the clock `ms`, spending at most about
    /// `budget` evaluations.
    pub fn tick(&mut self, w: &mut World, ms: u32, budget: u32) {
        let elapsed = ms.wrapping_sub(self.last_ms).min(100) as u64;
        self.last_ms = ms;
        if self.busy {
            // The file being written must not change half-way.
            return self.refresh(w);
        }
        if self.message.is_some() && ms.wrapping_sub(self.message_until) as i32 >= 0 {
            self.message = None;
            self.mark_status();
        }
        if let Panel::Truth { .. } = self.panel {
            let mut left = budget as i64;
            let before = w.table.done;
            while left > 0 && self.truth_error.is_none() && w.table.step(&mut w.sim) {
                left -= w.sim.stats.evaluations as i64 + w.sim.part_count as i64;
            }
            if w.table.done != before {
                self.mark_canvas();
            }
            return;
        }
        if self.running && w.sim.ready && w.sim.halt == Halt::No {
            self.carry += elapsed * SPEEDS[self.speed as usize];
            self.target += self.carry / 1000;
            self.carry %= 1000;
            self.advance(w, budget);
        }
        // Repaint at about 20 frames per second.
        if ms.wrapping_sub(self.drawn_ms) >= 50 {
            self.drawn_ms = ms;
            self.refresh(w);
        }
    }

    /// Mark what moved since the last frame.
    pub fn refresh(&mut self, w: &mut World) {
        // The title carries a mark for unsaved changes.
        let star = self.modified(w);
        if star != self.star {
            self.star = star;
            self.mark(160, 0, W - 160, 16);
        }
        let moving = w.sim.now != self.wv.cursor && self.wv.follow || w.sim.changed.iter().any(|b| *b != 0);
        self.mark_changes(w);
        if self.running || moving {
            self.mark(120, 16, 200, 12);
            if self.wv.follow && w.analyzer.state != State::Frozen {
                self.follow(w);
                self.mark_status();
            }
            self.mark_wave();
        }
    }

    fn follow(&mut self, w: &World) {
        let now = w.analyzer.span().1;
        let shown = (W - WAVE_LEFT - 8) as u64 * SCALES[self.wv.scale as usize];
        self.wv.cursor = now;
        self.wv.left = now.saturating_sub(shown);
    }

    fn advance(&mut self, w: &mut World, budget: u32) {
        let stop = w.sim.run(self.target, budget, &mut w.analyzer);
        w.analyzer.advance(w.sim.now);
        match stop {
            Stop::Reached => self.lagging = false,
            Stop::Budget => {
                // Too much work for this speed: virtual time runs slower,
                // the interface stays responsive.
                self.lagging = true;
                self.target = w.sim.now;
            }
            Stop::Halted => self.halted(w),
        }
    }

    fn halted(&mut self, w: &mut World) {
        self.running = false;
        self.say(if w.sim.ready { S::Halted } else { S::CannotRun });
        self.mark_tools();
    }

    /// The design changed: check it and restart the simulation.
    fn edited(&mut self, w: &mut World) {
        w.rebuild();
        self.restarted(w);
        if w.editor.lost {
            w.editor.lost = false;
        }
        self.mark_canvas();
        self.mark_tools();
        self.mark_status();
    }

    fn restarted(&mut self, w: &mut World) {
        self.target = 0;
        self.carry = 0;
        self.pressed = None;
        self.wv = WaveView { left: 0, cursor: 0, marker: None, follow: true, ..self.wv };
        self.instance = (w.sim.ready && (self.depth > 0 || self.sheet == 0))
            .then(|| self.path[..self.depth as usize].iter().try_fold(0, |at, &comp| w.sim.child(at, comp as usize)))
            .flatten();
        self.mark_wave();
    }

    fn report(&mut self, w: &mut World, r: Result<(), EditError>) -> bool {
        match r {
            Ok(()) => {
                let lost = w.editor.lost;
                self.edited(w);
                if lost && !w.editor.can_undo() {
                    self.say(S::HistoryLost);
                }
                true
            }
            Err(e) => {
                self.say(match e {
                    EditError::Components => S::ErrParts,
                    EditError::Wires => S::ErrWires,
                    EditError::Words => S::ErrWords,
                    EditError::Outside => S::ErrOutside,
                    EditError::Nets => S::ErrNets,
                    EditError::Recursion => S::ErrRecursion,
                    EditError::TooLarge => S::ErrTooLarge,
                });
                // A check of the nets may have used the simulator's tables.
                if !w.sim.ready {
                    self.edited(w);
                }
                false
            }
        }
    }

    // --------------------------------------------------------------- view

    /// Keep the cursor visible; repaint all of the canvas if it scrolled.
    fn reveal(&mut self) {
        let c = self.view.c;
        let (cols, rows) = (W / c, self.canvas_height().max(c) / c);
        let (x, y) = (self.cursor.0 as i32, self.cursor.1 as i32);
        let slide = |at: i32, first: i32, n: i32| {
            let margin = 2.min(n / 4);
            if at < first + margin {
                at - margin - n / 8
            } else if at >= first + n - margin {
                at + margin + n / 8 - n + 1
            } else {
                first
            }
        };
        let next = (slide(x, self.view.x, cols), slide(y, self.view.y, rows));
        if next != (self.view.x, self.view.y) {
            (self.view.x, self.view.y) = next;
            self.mark_canvas();
        }
    }

    fn set_zoom(&mut self, zoom: u8) {
        self.zoom = zoom.min(CELLS.len() as u8 - 1);
        self.view.c = CELLS[self.zoom as usize];
        self.center();
    }

    fn center(&mut self) {
        let c = self.view.c;
        self.view.x = self.cursor.0 as i32 - W / c / 2;
        self.view.y = self.cursor.1 as i32 - self.canvas_height() / c / 2;
        self.mark_canvas();
        self.mark_tools();
    }

    pub fn fit(&mut self, w: &World) {
        let Some((x0, y0, x1, y1)) = w.circuit.bounds(self.sheet) else {
            return self.set_zoom(3);
        };
        let (cw, ch) = (x1 as i32 - x0 as i32 + 3, y1 as i32 - y0 as i32 + 3);
        let fits = |c: &i32| cw * c <= W && ch * c <= self.canvas_height().max(60);
        // No larger than normal: a small circuit need not fill the screen.
        self.zoom = CELLS[..5].iter().rposition(fits).unwrap_or(0) as u8;
        let c = CELLS[self.zoom as usize];
        self.view.c = c;
        self.view.x = x0 as i32 - 1 - (W / c - cw).max(0) / 2;
        self.view.y = y0 as i32 - 1 - (self.canvas_height() / c - ch).max(0) / 2;
        let clamp = |v: u8, a: u8, b: u8| v.clamp(a, b);
        self.cursor = (clamp(self.cursor.0, x0, x1), clamp(self.cursor.1, y0, y1));
        self.mark_canvas();
        self.mark_tools();
    }

    fn move_cursor(&mut self, dx: i32, dy: i32) {
        let old = self.cursor;
        self.cursor = ((old.0 as i32 + dx).clamp(0, 250) as u8, (old.1 as i32 + dy).clamp(0, 250) as u8);
        if self.cursor == old {
            return;
        }
        match self.tool {
            Tool::Select => {
                self.mark_cell(old);
                self.mark_cell(self.cursor);
            }
            // Ghosts follow the cursor over any distance.
            _ => self.mark_canvas(),
        }
        self.mark_status();
        self.reveal();
    }

    fn jump(&mut self, to: Point) {
        self.move_cursor(to.0 as i32 - self.cursor.0 as i32, to.1 as i32 - self.cursor.1 as i32);
    }

    fn show_sheet(&mut self, w: &mut World, sheet: u8) {
        self.sheet = sheet;
        self.sel = Selection::new();
        self.tool = Tool::Select;
        self.restarted_view(w);
        self.fit(w);
        self.mark_all();
    }
    fn restarted_view(&mut self, w: &World) {
        self.instance = (w.sim.ready && (self.depth > 0 || self.sheet == 0))
            .then(|| self.path[..self.depth as usize].iter().try_fold(0, |at, &comp| w.sim.child(at, comp as usize)))
            .flatten();
    }

    fn enter_sub(&mut self, w: &mut World, slot: usize) {
        let k = w.circuit.comps[slot];
        if self.instance.is_some() || self.sheet == 0 {
            if (self.depth as usize) < self.path.len() {
                self.path[self.depth as usize] = slot as u8;
                self.depth += 1;
            }
        } else {
            self.depth = 0;
        }
        self.show_sheet(w, k.n);
    }

    fn leave_sub(&mut self, w: &mut World) {
        let from = if self.depth > 0 { Some(self.path[self.depth as usize - 1]) } else { None };
        self.depth = self.depth.saturating_sub(1);
        let sheet = from.map_or(0, |slot| w.circuit.comps[slot as usize].sheet);
        self.show_sheet(w, sheet);
        if let Some(slot) = from {
            let k = &w.circuit.comps[slot as usize];
            self.jump((k.x + 1, k.y + 1));
        }
    }

    // --------------------------------------------------------------- keys

    pub fn key(&mut self, w: &mut World, e: KeyEvent) {
        if !e.down {
            // Buttons act as long as their key is held.
            if matches!(e.key, Key::Char(_) | Key::Enter)
                && let Some(part) = self.pressed.take()
            {
                self.set_input(w, part as usize, 0);
            }
            return;
        }
        if self.busy {
            return;
        }
        if self.message.take().is_some() {
            self.mark_status();
        }
        if e.ctrl {
            let cmd = match e.key {
                Key::Char(c) => match c.to_ascii_lowercase() {
                    's' => Cmd::Save,
                    'o' => Cmd::Open,
                    'q' => Cmd::Quit,
                    'z' => Cmd::Undo,
                    'y' => Cmd::Redo,
                    'a' => Cmd::SelectAll,
                    'p' => Cmd::Sheets,
                    't' => Cmd::Theme,
                    'l' => Cmd::Language,
                    'r' => Cmd::RunPause,
                    'e' => Cmd::Reset,
                    _ => return,
                },
                _ => return,
            };
            if !matches!(self.panel, Panel::Prompt(_) | Panel::Confirm(_)) || matches!(cmd, Cmd::Theme | Cmd::Language) {
                if !matches!(cmd, Cmd::Theme | Cmd::Language) {
                    self.close(w);
                }
                self.run(w, cmd);
            }
            return;
        }
        if self.panel != Panel::None {
            return self.panel_key(w, e.key);
        }
        match e.key {
            Key::F(1) => return self.run(w, Cmd::Help),
            Key::F(2) => return self.open(Panel::Palette { at: 0 }),
            Key::F(3) => return self.run(w, Cmd::Analyzer),
            Key::F(4) | Key::F(10) => return self.open(Panel::Menu { menu: 0, item: 0 }),
            Key::F(5) => return self.run(w, Cmd::RunPause),
            Key::F(6) => return self.run(w, Cmd::Step),
            _ => {}
        }
        if self.wave == Wave::Full { self.wave_key(w, e.key) } else { self.canvas_key(w, e.key) }
    }

    fn open(&mut self, p: Panel) {
        self.panel = p;
        self.mark_all();
    }

    /// Close the panel. A truth table borrowed the simulator: restart it.
    fn close(&mut self, w: &mut World) {
        let was = core::mem::replace(&mut self.panel, Panel::None);
        if matches!(was, Panel::Truth { .. }) {
            w.rebuild();
            self.restarted(w);
        }
        self.mark_all();
    }

    fn arrow(key: Key) -> Option<(i32, i32)> {
        Some(match key {
            Key::Left => (-1, 0),
            Key::Right => (1, 0),
            Key::Up => (0, -1),
            Key::Down => (0, 1),
            Key::Home => (-8, 0),
            Key::End => (8, 0),
            Key::PageUp => (0, -8),
            Key::PageDown => (0, 8),
            _ => return None,
        })
    }

    fn canvas_key(&mut self, w: &mut World, key: Key) {
        if let Some((dx, dy)) = Self::arrow(key) {
            return self.move_cursor(dx, dy);
        }
        let lower = match key {
            Key::Char(c) => c.to_ascii_lowercase(),
            _ => '\0',
        };
        match (&mut self.tool, key, lower) {
            (Tool::Select, Key::Esc, _) => {
                if self.sel.is_empty() {
                    self.open(Panel::Menu { menu: 0, item: 0 });
                } else {
                    self.sel = Selection::new();
                    self.mark_canvas();
                    self.mark_status();
                }
            }
            (_, Key::Esc, _) => self.set_tool(Tool::Select),
            (Tool::Place(k), _, 'r') => {
                k.orient = (k.orient & 4) | ((k.orient + 1) & 3);
                self.mark_canvas();
            }
            (Tool::Place(k), _, 'f') => {
                k.orient ^= 4;
                self.mark_canvas();
            }
            (Tool::Place(k), Key::Enter, _) | (Tool::Place(k), _, ' ') => {
                let v = Comp { x: self.cursor.0, y: self.cursor.1, sheet: self.sheet, ..*k };
                let r = w.editor.add(&mut w.circuit, v).map(|_| ());
                if self.report(w, r) && v.kind == Kind::NetLabel {
                    self.set_tool(Tool::Select);
                }
            }
            (Tool::Wire { down_first, .. }, _, '/') => {
                *down_first = !*down_first;
                self.mark_canvas();
            }
            (Tool::Wire { .. }, Key::Enter, _) | (Tool::Wire { .. }, _, 'w' | ' ') => self.wire_point(w),
            (Tool::Wire { n, .. }, Key::Backspace, _) => {
                if *n > 1 {
                    *n -= 1;
                    self.mark_canvas();
                } else {
                    self.set_tool(Tool::Select);
                }
            }
            (Tool::Move { from }, Key::Enter, _) | (Tool::Move { from }, _, 'm' | ' ') => {
                let from = *from;
                let (dx, dy) = (self.cursor.0 as i16 - from.0 as i16, self.cursor.1 as i16 - from.1 as i16);
                let sel = self.target(w, from);
                let r = w.editor.transform(&mut w.circuit, &mut w.sim, &sel, Transform::Move(dx, dy));
                if self.report(w, r) {
                    self.set_tool(Tool::Select);
                }
            }
            (Tool::Area { from }, Key::Enter, _) | (Tool::Area { from }, _, 'b' | ' ') => {
                self.sel = Selection::area(&w.circuit, self.sheet, *from, self.cursor);
                self.set_tool(Tool::Select);
            }
            (Tool::Paste, Key::Enter, _) | (Tool::Paste, _, 'v' | ' ') => {
                let r = w.editor.paste(&mut w.circuit, &w.clip, self.sheet, self.cursor);
                if let Ok(sel) = r {
                    self.sel = sel;
                    self.tool = Tool::Select;
                }
                self.report(w, r.map(|_| ()));
            }
            // Any other key ends the tool and does what it always does.
            _ => {
                if self.tool != Tool::Select && lower != '\0' && !matches!(lower, '+' | '=' | '-' | '0' | 'g') {
                    self.set_tool(Tool::Select);
                }
                self.command_key(w, key, lower);
            }
        }
    }

    fn command_key(&mut self, w: &mut World, key: Key, lower: char) {
        let at = self.cursor;
        match (key, lower) {
            (Key::Enter, _) => self.enter(w),
            (_, ' ') => {
                if let Some(slot) = self.under(w, at)
                    && w.circuit.comps[slot].kind.is_input()
                {
                    self.operate(w, slot);
                } else {
                    self.enter(w);
                }
            }
            (_, '1'..='9') => {
                if let Some(slot) = self.input_slot(w, lower as usize - '1' as usize) {
                    self.operate(w, slot);
                }
            }
            (_, 'p') => self.open(Panel::Palette { at: 0 }),
            (_, 'w') => {
                let mut points = [(0, 0); 16];
                points[0] = at;
                self.set_tool(Tool::Wire { points, n: 1, down_first: false });
            }
            (_, 'r' | 'f') => {
                let sel = self.target(w, at);
                if sel.is_empty() {
                    return self.say(S::NothingHere);
                }
                let how = if lower == 'r' { Transform::Turn } else { Transform::Mirror };
                let r = w.editor.transform(&mut w.circuit, &mut w.sim, &sel, how);
                self.report(w, r);
            }
            (_, 'm') => {
                if self.target(w, at).is_empty() { self.say(S::NothingHere) } else { self.set_tool(Tool::Move { from: at }) }
            }
            (_, 'b') => self.set_tool(Tool::Area { from: at }),
            (_, 's') => {
                if let Some(slot) = self.under(w, at) {
                    self.sel.toggle_comp(slot);
                } else if let Some(i) = w.circuit.wire_at(self.sheet, at) {
                    self.sel.toggle_wire(i);
                }
                self.mark_canvas();
                self.mark_status();
            }
            (Key::Delete | Key::Backspace, _) => {
                let sel = self.target(w, at);
                if sel.is_empty() {
                    return self.say(S::NothingHere);
                }
                w.editor.delete(&mut w.circuit, &sel);
                self.sel = Selection::new();
                self.report(w, Ok(()));
            }
            (_, 'j') => {
                let r = w.editor.junction(&mut w.circuit, self.sheet, at).map(|_| ());
                self.report(w, r);
            }
            (_, 'l') => match self.under(w, at) {
                Some(slot) => {
                    let label = w.circuit.comps[slot].label;
                    self.ask(Ask::Label(slot as u8), littlecircuit_engine::circuit::text(&label));
                }
                None => self.say(S::NothingHere),
            },
            (_, 'n') => self.ask(Ask::NetLabel, ""),
            (Key::Tab, _) => self.next_comp(w),
            (_, 'i') => match self.under(w, at) {
                Some(slot) if w.circuit.comps[slot].kind == Kind::Sub => self.enter_sub(w, slot),
                _ => self.say(S::NothingHere),
            },
            _ => {
                let cmd = match lower {
                    'c' => Cmd::Copy,
                    'x' => Cmd::Cut,
                    'v' => Cmd::Paste,
                    'd' => Cmd::Duplicate,
                    'u' | 'z' => Cmd::Undo,
                    'y' => Cmd::Redo,
                    'e' => Cmd::Properties,
                    '+' | '=' => Cmd::ZoomIn,
                    '-' => Cmd::ZoomOut,
                    '0' => Cmd::Fit,
                    'g' => Cmd::Center,
                    't' => Cmd::Truth,
                    'a' => Cmd::Analyzer,
                    'o' => Cmd::AddProbe,
                    'k' => Cmd::Parent,
                    'h' => Cmd::Help,
                    '?' => Cmd::Description,
                    '!' => Cmd::Diagnostics,
                    '.' => Cmd::Step,
                    ',' => Cmd::StepClock,
                    '[' => Cmd::Slower,
                    ']' => Cmd::Faster,
                    '\\' => Cmd::Reset,
                    _ => return,
                };
                self.run(w, cmd);
            }
        }
    }

    fn set_tool(&mut self, t: Tool) {
        self.tool = t;
        self.mark_canvas();
        self.mark_status();
        self.mark_tools();
    }

    /// Component whose body or pin is at a cell.
    pub fn under(&self, w: &World, at: Point) -> Option<usize> {
        w.circuit.comp_at(self.sheet, at)
    }

    /// The selection, or whatever is at `at`.
    pub fn target(&self, w: &World, at: Point) -> Selection {
        let mut sel = self.sel;
        if sel.is_empty() {
            if let Some(slot) = self.under(w, at) {
                sel.add_comp(slot);
            } else if let Some(i) = w.circuit.wire_at(self.sheet, at) {
                sel.add_wire(i);
            }
        }
        sel
    }

    /// Enter: operate, start a wire at a pin, or open what is here.
    fn enter(&mut self, w: &mut World) {
        let at = self.cursor;
        match self.under(w, at) {
            Some(slot) if w.circuit.pin_under(self.sheet, at).is_none() => {
                let kind = w.circuit.comps[slot].kind;
                if kind.is_input() {
                    self.operate(w, slot);
                } else if kind == Kind::Sub {
                    self.enter_sub(w, slot);
                } else {
                    self.open(Panel::Props { slot: slot as u8, row: 0 });
                }
            }
            _ if w.circuit.pin_under(self.sheet, at).is_some() || w.circuit.wire_at(self.sheet, at).is_some() => {
                self.command_key(w, Key::Char('w'), 'w')
            }
            _ => self.open(Panel::Palette { at: 0 }),
        }
    }

    fn wire_point(&mut self, w: &mut World) {
        let at = self.cursor;
        let Tool::Wire { mut points, n, down_first } = self.tool else { return };
        let mut n = n as usize;
        let last = points[n - 1];
        // On a pin or wire, or twice at the same place: the wire ends here.
        let ends = last == at || w.circuit.pin_under(self.sheet, at).is_some() || w.circuit.wire_at(self.sheet, at).is_some();
        for p in [bend(last, at, down_first), at] {
            if p != points[n - 1] && n < points.len() {
                points[n] = p;
                n += 1;
            }
        }
        if !ends && n + 2 <= points.len() {
            self.tool = Tool::Wire { points, n: n as u8, down_first };
            return self.mark_canvas();
        }
        let r = w.editor.wire(&mut w.circuit, self.sheet, &points[..n]);
        if self.report(w, r) {
            self.set_tool(Tool::Select);
        }
    }

    fn next_comp(&mut self, w: &World) {
        let key = |k: &Comp| (k.y, k.x);
        let here = (self.cursor.1.saturating_sub(1), self.cursor.0.saturating_sub(1));
        let list = || w.circuit.on_sheet(self.sheet).filter(|(_, k)| !matches!(k.kind, Kind::NetLabel | Kind::Text)).map(|(_, k)| k);
        let next = list().filter(|k| key(k) > here).min_by_key(|k| key(k)).or_else(|| list().min_by_key(|k| key(k)));
        if let Some(k) = next {
            self.jump((k.x + 1, k.y + 1));
        }
    }

    /// The `n`-th switch or button of the main sheet in reading order.
    pub fn input_slot(&self, w: &World, n: usize) -> Option<usize> {
        let mut last = None;
        for _ in 0..=n {
            let inputs = w.circuit.on_sheet(0).filter(|(_, k)| k.kind.is_input() || k.kind == Kind::InPort);
            last = Some(inputs.map(|(i, k)| (k.y, k.x, i)).filter(|k| last.is_none_or(|l| *k > l)).min()?);
        }
        last.map(|l| l.2)
    }

    fn set_input(&mut self, w: &mut World, part: usize, v: u16) {
        if w.sim.ready && part < w.sim.part_count {
            w.sim.set_input(part, v);
            // While paused, still let the change take effect at this instant.
            if !self.running && w.sim.halt == Halt::No {
                self.settle_now(w);
            }
            self.refresh_soon();
        }
    }
    fn settle_now(&mut self, w: &mut World) {
        let now = w.sim.now;
        if w.sim.run(now, 20_000, &mut w.analyzer) == Stop::Halted {
            self.halted(w);
        }
    }
    fn refresh_soon(&mut self) {
        self.drawn_ms = self.last_ms.wrapping_sub(1000);
    }

    /// Turn a switch, press a button, or step a wide switch up by one.
    fn operate(&mut self, w: &mut World, slot: usize) {
        let k = w.circuit.comps[slot];
        let instance = if k.sheet == 0 { Some(0) } else { self.instance };
        let Some(part) = instance.and_then(|i| w.sim.part_of(i, slot)) else { return self.say(S::CannotRun) };
        let mask = littlecircuit_engine::logic::mask(k.w) as u32;
        let v = w.sim.parts[part].data + 1 & mask;
        if k.kind == Kind::Button {
            self.pressed = Some(part as u16);
            self.set_input(w, part, 1);
        } else {
            // The position is where the switch starts next time.
            if k.kind == Kind::Switch {
                w.circuit.comps[slot].data = v;
            }
            self.set_input(w, part, v as u16);
        }
        let p = self.view;
        let (x, y) = (p.px(k.x as i32), p.py(k.y as i32));
        self.dirty.push(rect_in(x - p.c, y - p.c, 4 * p.c, 4 * p.c, self.canvas()));
    }

    // ----------------------------------------------------------- commands

    pub fn run(&mut self, w: &mut World, cmd: Cmd) {
        match cmd {
            Cmd::New => self.guarded(w, Then::New),
            Cmd::Open => {
                self.start_job(Job::List);
                self.open(Panel::Files { at: 0 });
            }
            Cmd::Save => {
                if self.name[0] == 0 { self.run(w, Cmd::SaveAs) } else { self.start_job(Job::Save { name: self.name, replace: true }) }
            }
            Cmd::SaveAs => {
                let name = self.name;
                self.ask(Ask::SaveAs, littlecircuit_engine::circuit::text(&name));
            }
            Cmd::Export(what) => {
                if what == Export::Truth {
                    // The table must be complete before it can be written.
                    self.prepare_truth(w);
                    if self.truth_error.is_some() {
                        self.open(Panel::Truth { row: 0, out: 0, map: false });
                        return;
                    }
                    while w.table.step(&mut w.sim) {}
                }
                let name = self.name;
                self.ask(Ask::Export(what), littlecircuit_engine::circuit::text(&name));
            }
            Cmd::Quit => self.guarded(w, Then::Quit),
            Cmd::Undo => {
                if w.editor.undo(&mut w.circuit) {
                    self.sel = Selection::new();
                    self.edited(w);
                } else {
                    self.say(S::NoUndo);
                }
            }
            Cmd::Redo => {
                if w.editor.redo(&mut w.circuit) {
                    self.sel = Selection::new();
                    self.edited(w);
                } else {
                    self.say(S::NoRedo);
                }
            }
            Cmd::Copy | Cmd::Cut | Cmd::Duplicate => {
                let sel = self.target(w, self.cursor);
                if sel.is_empty() {
                    return self.say(S::NothingHere);
                }
                if !w.clip.copy(&w.circuit, &sel) {
                    return self.say(S::TooManyCopied);
                }
                match cmd {
                    Cmd::Cut => {
                        w.editor.delete(&mut w.circuit, &sel);
                        self.sel = Selection::new();
                        self.report(w, Ok(()));
                    }
                    Cmd::Duplicate => self.set_tool(Tool::Paste),
                    _ => self.say(S::Copied),
                }
            }
            Cmd::Paste => {
                if w.clip.is_empty() { self.say(S::NothingHere) } else { self.set_tool(Tool::Paste) }
            }
            Cmd::SelectAll => {
                self.sel = Selection::area(&w.circuit, self.sheet, (0, 0), (255, 255));
                self.mark_canvas();
                self.mark_status();
            }
            Cmd::Properties => match self.sel.first_comp().or_else(|| self.under(w, self.cursor)) {
                Some(slot) => self.open(Panel::Props { slot: slot as u8, row: 0 }),
                None => self.say(S::NothingHere),
            },
            Cmd::CircuitTitle => {
                let title = w.circuit.title;
                self.ask(Ask::Title, littlecircuit_engine::circuit::text(&title));
            }
            Cmd::RunPause => {
                if !w.sim.ready {
                    return self.say(S::CannotRun);
                }
                if w.sim.halt != Halt::No {
                    return self.say(S::Halted);
                }
                self.running = !self.running;
                self.target = w.sim.now;
                self.lagging = false;
                self.mark_tools();
            }
            Cmd::Step => {
                self.running = false;
                self.mark_tools();
                if let Some(t) = w.sim.next_time() {
                    self.run_to(w, t);
                }
            }
            Cmd::StepClock => {
                self.running = false;
                self.mark_tools();
                // The next event of any clock.
                let edge = (0..w.sim.part_count)
                    .filter(|&p| w.sim.parts[p].kind == Kind::Clock)
                    .filter_map(|p| w.sim.pending_time(w.sim.parts[p].out))
                    .min();
                if let Some(t) = edge {
                    self.run_to(w, t);
                }
            }
            Cmd::RunUntil => self.ask(Ask::Until, ""),
            Cmd::Reset => {
                w.sim.reset();
                w.attach();
                self.restarted(w);
                self.mark_all();
            }
            Cmd::Faster | Cmd::Slower => {
                let up = cmd == Cmd::Faster;
                self.speed = if up { (self.speed + 1).min(SPEEDS.len() as u8 - 1) } else { self.speed.saturating_sub(1) };
                self.target = w.sim.now;
                self.mark_tools();
            }
            Cmd::ZoomIn => self.set_zoom(self.zoom + 1),
            Cmd::ZoomOut => self.set_zoom(self.zoom.saturating_sub(1)),
            Cmd::Fit => self.fit(w),
            Cmd::Center => self.center(),
            Cmd::Analyzer => {
                self.wave = match self.wave {
                    Wave::Off => Wave::Split,
                    Wave::Split => Wave::Full,
                    Wave::Full => Wave::Off,
                };
                if self.wave != Wave::Full {
                    self.reveal();
                }
                self.mark_all();
            }
            Cmd::Sheets => self.open(Panel::Sheets { at: self.sheet }),
            Cmd::Parent => {
                if self.sheet != 0 {
                    self.leave_sub(w);
                }
            }
            Cmd::Theme => {
                self.settings.theme = (self.settings.theme + 1) % THEMES.len() as u8;
                self.settings_changed = true;
                self.mark_all();
            }
            Cmd::Language => {
                self.settings.lang = self.settings.lang.next();
                self.settings_changed = true;
                self.mark_all();
            }
            Cmd::Diagnostics => {
                // What happened while running comes first, if anything did.
                running(&w.sim, &mut w.report);
                if w.report.total == 0 {
                    w.rebuild();
                    self.restarted(w);
                }
                self.open(Panel::Diag { at: 0 });
            }
            Cmd::Truth => {
                self.prepare_truth(w);
                self.open(Panel::Truth { row: 0, out: 0, map: false });
            }
            Cmd::Info => self.open(Panel::Info),
            Cmd::AddProbe => self.toggle_probe(w),
            Cmd::Description => self.open(Panel::Note),
            Cmd::Help => self.open(Panel::Help { page: 0 }),
        }
    }

    fn prepare_truth(&mut self, w: &mut World) {
        w.rebuild();
        self.truth_error = w.table.prepare(&w.circuit, &w.sim).err();
    }

    fn run_to(&mut self, w: &mut World, t: u64) {
        self.target = t;
        self.advance(w, 50_000);
        self.refresh(w);
        self.mark_tools();
        self.mark_status();
    }

    fn toggle_probe(&mut self, w: &mut World) {
        if self.sheet != 0 {
            return self.say(S::ProbeMain);
        }
        // A pin here, or any pin of the net under the cursor; an output if
        // there is one, because its name says where the signal comes from.
        let c = &w.circuit;
        let net = match c.pin_under(0, self.cursor) {
            Some((i, p)) => w.sim.pin_net(0, i, p),
            None => c.wire_at(0, self.cursor).and_then(|i| w.sim.wire_net(0, i)),
        };
        let Some(net) = net else { return self.say(S::NothingHere) };
        let on = (0..CHANNELS).find(|&ch| w.analyzer.on(ch) && w.analyzer.nets[ch] == net);
        if let Some(ch) = on {
            w.circuit.probes[ch] = ProbeRef::default();
            w.circuit.probes[ch..].rotate_left(1);
            self.say(S::ProbeOff);
        } else {
            let pins = || {
                c.on_sheet(0)
                    .filter(|(_, k)| k.kind != Kind::NetLabel)
                    .flat_map(|(i, k)| (0..c.pin_count(k)).map(move |p| (i, p)))
                    .filter(|&(i, p)| w.sim.pin_net(0, i, p) == Some(net))
            };
            let pin = pins().find(|&(i, p)| c.pin(&c.comps[i], p).out).or_else(|| pins().next());
            let Some((i, p)) = pin else { return self.say(S::NothingHere) };
            let Some(ch) = (0..CHANNELS).find(|&ch| probed(c, &c.probes[ch]).is_none()) else { return self.say(S::ProbesFull) };
            w.circuit.probes[ch] = ProbeRef { comp: i as u16 + 1, pin: p as u8 };
            self.wv.channel = ch as u8;
            self.say(S::ProbeOn);
            if self.wave == Wave::Off {
                self.wave = Wave::Split;
                self.reveal();
            }
        }
        self.touched = true;
        w.attach();
        self.mark_all();
    }

    /// Do it now, or ask first if unsaved work would be lost.
    fn guarded(&mut self, w: &mut World, then: Then) {
        if self.modified(w) { self.open(Panel::Confirm(then)) } else { self.proceed(w, then) }
    }

    fn proceed(&mut self, w: &mut World, then: Then) {
        self.panel = Panel::None;
        self.mark_all();
        match then {
            Then::New => {
                w.circuit.clear();
                self.name = [0; 8];
                self.loaded(w);
            }
            Then::Load(f) => self.start_job(Job::Load(f)),
            Then::Quit => self.quit = true,
            Then::Overwrite(job) => self.start_job(job),
        }
    }

    /// The circuit was replaced as a whole.
    pub fn loaded(&mut self, w: &mut World) {
        w.editor.clear();
        self.saved_revision = 0;
        self.touched = false;
        self.sheet = 0;
        self.depth = 0;
        self.sel = Selection::new();
        self.tool = Tool::Select;
        self.speed = if w.circuit.speed == 0 { DEFAULT_SPEED } else { (w.circuit.speed - 1).min(SPEEDS.len() as u8 - 1) };
        self.wave = Wave::Off;
        self.running = true;
        w.rebuild();
        self.restarted(w);
        self.fit(w);
        self.mark_all();
    }

    fn start_job(&mut self, job: Job) {
        self.job = Some(job);
        self.busy = true;
        self.message = Some(S::Working);
        self.message_until = self.last_ms.wrapping_add(60_000);
        self.mark_status();
    }

    /// Called before a save, so that the file records how it looks.
    pub fn stamp(&mut self, w: &mut World) {
        w.circuit.speed = self.speed + 1;
        w.circuit.view = littlecircuit_engine::circuit::View { sheet: 0, zoom: self.zoom, x: self.view.x.clamp(0, 255) as u8, y: self.view.y.clamp(0, 255) as u8 };
    }

    /// The shell finished a job.
    pub fn done(&mut self, w: &mut World, job: Job, r: Result<(), Failure>) {
        self.busy = false;
        self.message = None;
        self.mark_status();
        if let Err(f) = r {
            let again = match job {
                Job::Save { name, .. } => Job::Save { name, replace: true },
                Job::Export { what, name, .. } => Job::Export { what, name, replace: true },
                other => other,
            };
            if f == Failure::Exists {
                return self.open(Panel::Confirm(Then::Overwrite(again)));
            }
            if job != Job::List {
                self.say(match f {
                    Failure::ReadOnly => S::ReadOnly,
                    Failure::NoFolder => S::NoFolder,
                    Failure::Io | Failure::Exists => S::IoError,
                    Failure::Format(LoadError::Version) => S::NewerFile,
                    Failure::Format(_) => S::BadFile,
                });
            }
            self.mark_all();
            return;
        }
        match job {
            Job::List => {}
            Job::Load(f) => {
                // A sample is a template: saving it asks for a new name.
                self.name = if f.place == Place::Data { f.name } else { [0; 8] };
                self.remember(f);
                self.loaded(w);
                self.say(S::Loaded);
                if f.place == Place::Gallery && !w.circuit.note(0).is_empty() {
                    self.panel = Panel::Note;
                }
            }
            Job::Save { name, .. } => {
                self.name = name;
                self.saved_revision = w.editor.revision;
                self.touched = false;
                self.remember(FileEntry { name, place: Place::Data });
                self.say(S::Saved);
            }
            Job::Export { .. } => self.say(S::Saved),
        }
        self.mark_all();
    }

    fn remember(&mut self, f: FileEntry) {
        let r = &mut self.settings.recent;
        let at = r.iter().position(|x| *x == f).unwrap_or(r.len() - 1);
        r[..=at].rotate_right(1);
        r[0] = f;
        self.settings_changed = true;
    }

    // ------------------------------------------------------------- panels

    fn ask(&mut self, what: Ask, start: &str) {
        self.input = [0; 24];
        let n = start.len().min(24);
        self.input[..n].copy_from_slice(&start.as_bytes()[..n]);
        self.input_len = n as u8;
        self.open(Panel::Prompt(what));
    }
    pub fn typed(&self) -> &str {
        core::str::from_utf8(&self.input[..self.input_len as usize]).unwrap_or("")
    }

    /// Entries of the open list, recent files first.
    pub fn file(&self, i: usize) -> Option<FileEntry> {
        let recent = self.recent();
        if i < recent { Some(self.settings.recent[i]) } else { self.files[..self.file_count as usize].get(i - recent).copied() }
    }
    pub fn recent(&self) -> usize {
        self.settings.recent.iter().take_while(|f| f.name[0] != 0).count()
    }

    fn panel_key(&mut self, w: &mut World, key: Key) {
        let arrow = Self::arrow(key).unwrap_or((0, 0));
        let lower = match key {
            Key::Char(c) => c.to_ascii_lowercase(),
            _ => '\0',
        };
        let step = |at: u8, n: usize, d: i32| (at as i32 + d).clamp(0, n.max(1) as i32 - 1) as u8;
        let enter = key == Key::Enter || lower == ' ';
        match self.panel {
            Panel::None => {}
            Panel::Title => match lower {
                'n' => self.proceed(w, Then::New),
                'o' => self.run(w, Cmd::Open),
                _ => self.close(w),
            },
            Panel::Menu { menu, item } => {
                let items = MENUS[menu as usize].1;
                match key {
                    Key::Esc | Key::F(4) | Key::F(10) => self.close(w),
                    Key::Left | Key::Right => {
                        let n = MENUS.len() as i32;
                        self.open(Panel::Menu { menu: (menu as i32 + arrow.0 + n).rem_euclid(n) as u8, item: 0 });
                    }
                    Key::Up | Key::Down => {
                        let n = items.len() as i32;
                        self.open(Panel::Menu { menu, item: (item as i32 + arrow.1).rem_euclid(n) as u8 });
                    }
                    _ if enter => {
                        self.close(w);
                        self.run(w, items[item as usize].0);
                    }
                    _ => {}
                }
            }
            Panel::Palette { at } => match key {
                _ if arrow != (0, 0) => {
                    // Two columns.
                    let d = arrow.0.signum() + arrow.1.signum() * 2 * if arrow.1.abs() > 1 { 6 } else { 1 };
                    self.panel = Panel::Palette { at: step(at, ALL.len(), d) };
                    self.mark_canvas_panel();
                }
                _ if enter => {
                    self.panel = Panel::None;
                    self.mark_all();
                    self.set_tool(Tool::Place(ALL[at as usize].defaults()));
                }
                // A letter jumps to the next name that starts with it.
                Key::Char(c) => {
                    let n = ALL.len();
                    let hit = (1..=n).map(|d| (at as usize + d) % n).find(|&i| ALL[i].name().starts_with(c.to_ascii_uppercase()));
                    if let Some(i) = hit {
                        self.panel = Panel::Palette { at: i as u8 };
                        self.mark_canvas_panel();
                    }
                }
                _ => self.close(w),
            },
            Panel::Props { slot, row } => self.props_key(w, slot, row, key, arrow, enter),
            Panel::Words { slot, at } => self.words_key(w, slot, at, key, arrow),
            Panel::Files { at } => match key {
                Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End => {
                    let by = match key {
                        Key::Home => -255,
                        Key::End => 255,
                        _ => arrow.1,
                    };
                    self.panel = Panel::Files { at: step(at, self.recent() + self.file_count as usize, by) };
                    self.mark_canvas_panel();
                }
                _ if enter => {
                    if let Some(f) = self.file(at as usize) {
                        self.guarded(w, Then::Load(f));
                    }
                }
                _ => self.close(w),
            },
            Panel::Prompt(what) => match key {
                Key::Char(c) if (' '..='~').contains(&c) => {
                    let max = match what {
                        Ask::Title => 23,
                        Ask::Until => 14,
                        Ask::Half(_) => 10,
                        _ => 8,
                    };
                    if self.input_len < max {
                        self.input[self.input_len as usize] = c as u8;
                        self.input_len += 1;
                        self.mark_canvas_panel();
                    }
                }
                Key::Backspace | Key::Delete => {
                    self.input_len = self.input_len.saturating_sub(1);
                    self.input[self.input_len as usize] = 0;
                    self.mark_canvas_panel();
                }
                Key::Enter => self.answer(w, what),
                Key::Esc => self.close(w),
                _ => {}
            },
            Panel::Confirm(then) => match lower {
                'y' => self.proceed(w, then),
                'n' => self.close(w),
                _ if key == Key::Esc => self.close(w),
                _ => {}
            },
            Panel::Diag { at } => match key {
                Key::Up | Key::Down | Key::PageUp | Key::PageDown => {
                    self.panel = Panel::Diag { at: step(at, w.report.items().len(), arrow.1) };
                    self.mark_canvas_panel();
                }
                _ if enter => {
                    let d = w.report.items().get(at as usize).copied();
                    self.close(w);
                    if let Some(d) = d.filter(|d| d.comp != NOWHERE) {
                        self.go_to(w, d.instance as usize, d.comp as usize, d.pin as usize);
                    }
                }
                _ => self.close(w),
            },
            Panel::Truth { row, out, map } => match (key, lower) {
                (Key::Up | Key::Down | Key::PageUp | Key::PageDown, _) => {
                    self.panel = Panel::Truth { row: step(row, w.table.row_count(), arrow.1), out, map };
                    self.mark_canvas_panel();
                }
                (Key::Left | Key::Right, _) => {
                    self.panel = Panel::Truth { row, out: step(out, w.table.output_count, arrow.0), map };
                    self.mark_canvas_panel();
                }
                (_, 'k') => {
                    self.panel = Panel::Truth { row, out, map: !map };
                    self.mark_canvas_panel();
                }
                _ => self.close(w),
            },
            Panel::Help { page } => match key {
                Key::Left | Key::Right | Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Enter | Key::F(1) => {
                    let d = if matches!(key, Key::Left | Key::Up | Key::PageUp) { -1 } else { 1 };
                    self.panel = Panel::Help { page: (page as i32 + d).rem_euclid(HELP.len() as i32) as u8 };
                    self.mark_canvas_panel();
                }
                _ => self.close(w),
            },
            Panel::Sheets { at } => match (key, lower) {
                (Key::Up | Key::Down | Key::PageUp | Key::PageDown, _) => {
                    self.panel = Panel::Sheets { at: step(at, SHEETS, arrow.1) };
                    self.mark_canvas_panel();
                }
                (_, 'l') if at > 0 => {
                    let name = w.circuit.sheet_names[at as usize];
                    self.ask(Ask::SheetName(at), littlecircuit_engine::circuit::text(&name));
                }
                (_, 'p') if at > 0 => {
                    self.panel = Panel::None;
                    self.mark_all();
                    self.set_tool(Tool::Place(Comp { n: at, ..Kind::Sub.defaults() }));
                }
                _ if enter => {
                    self.panel = Panel::None;
                    self.depth = 0;
                    self.show_sheet(w, at);
                }
                _ => self.close(w),
            },
            Panel::Info | Panel::Note => self.close(w),
        }
    }

    fn mark_canvas_panel(&mut self) {
        self.mark(0, 16, W, CANVAS_BOTTOM - 16);
    }

    /// Show a component wherever it is, following the instance path.
    fn go_to(&mut self, w: &mut World, instance: usize, comp: usize, pin: usize) {
        let mut chain = [0u8; 8];
        let mut n = 0;
        let mut at = instance;
        while at != 0 && at < w.sim.instance_count && n < chain.len() {
            chain[n] = w.sim.instances[at].comp as u8;
            at = w.sim.instances[at].parent as usize;
            n += 1;
        }
        chain[..n].reverse();
        let k = w.circuit.comps[comp];
        if !k.is_some() {
            return;
        }
        (self.path, self.depth) = (chain, n as u8);
        if k.sheet != self.sheet {
            self.show_sheet(w, k.sheet);
        }
        self.restarted_view(w);
        self.wave = if self.wave == Wave::Full { Wave::Split } else { self.wave };
        let cell = if pin < w.circuit.pin_count(&k) { w.circuit.pin_at(&k, pin) } else { (k.x, k.y) };
        self.jump(cell);
        self.sel = Selection::new();
        self.sel.add_comp(comp);
        self.mark_all();
    }

    fn props_key(&mut self, w: &mut World, slot: u8, row: u8, key: Key, arrow: (i32, i32), enter: bool) {
        let k = w.circuit.comps[slot as usize];
        let (list, n) = fields(&k);
        let field = list[(row as usize).min(n - 1)];
        match key {
            Key::Up | Key::Down => {
                self.panel = Panel::Props { slot, row: (row as i32 + arrow.1).rem_euclid(n as i32) as u8 };
                self.mark_canvas_panel();
            }
            Key::Left | Key::Right => {
                let up = arrow.0 > 0;
                let mut v = k;
                match field {
                    Field::Width => v.w = if up { [4, 8, 16, 16] } else { [1, 1, 4, 8] }[(k.w.ilog2() as usize).saturating_sub(1)],
                    Field::Count if matches!(k.kind, Kind::Splitter | Kind::Joiner) => v.n = if up { k.n * 2 } else { k.n / 2 },
                    Field::Count => v.n = if up { k.n + 1 } else { k.n - 1 },
                    Field::Delay => v.delay = if up { k.delay.saturating_add(1) } else { k.delay.saturating_sub(1) },
                    Field::Value => {
                        let mask = littlecircuit_engine::logic::mask(k.w) as u32;
                        v.data = if up { k.data.wrapping_add(1) } else { k.data.wrapping_sub(1) } & mask;
                    }
                    Field::Half => v.data = if up { k.data.saturating_mul(2) } else { k.data / 2 },
                    Field::Edge => v.flags ^= FALLING,
                    Field::Init => v.flags ^= INIT_X,
                    Field::Show => v.flags ^= ALT,
                    Field::Label | Field::Words => return,
                }
                v.sanitize();
                if v != k {
                    let r = w.editor.update(&mut w.circuit, slot as usize, v);
                    self.report(w, r);
                    self.mark_all();
                }
            }
            _ if enter => match field {
                Field::Label => self.ask(Ask::Label(slot), k.label()),
                Field::Delay => self.ask(Ask::Delay(slot), Buf::<8>::of(format_args!("{}", k.delay)).as_str()),
                Field::Value => self.ask(Ask::Value(slot), Buf::<8>::of(format_args!("{:X}", k.data)).as_str()),
                Field::Half => self.ask(Ask::Half(slot), Buf::<12>::of(format_args!("{}", k.data)).as_str()),
                Field::Words => self.open(Panel::Words { slot, at: 0 }),
                _ => self.props_key(w, slot, row, Key::Right, (1, 0), false),
            },
            _ => self.close(w),
        }
    }

    fn words_key(&mut self, w: &mut World, slot: u8, at: u8, key: Key, arrow: (i32, i32)) {
        let k = w.circuit.comps[slot as usize];
        let range = w.circuit.rom_range(&k);
        if range.is_empty() {
            return self.close(w);
        }
        match key {
            _ if arrow != (0, 0) => {
                let d = arrow.0.signum() + arrow.1.signum() * 8;
                let to = at as i32 + d;
                if (0..range.len() as i32).contains(&to) {
                    self.panel = Panel::Words { slot, at: to as u8 };
                    self.mark_canvas_panel();
                }
            }
            Key::Char(c) if c.is_ascii_hexdigit() => {
                let slot_word = range.start + at as usize;
                let v = (w.circuit.words[slot_word] << 4 | c.to_digit(16).unwrap_or(0) as u16) & littlecircuit_engine::logic::mask(k.w);
                w.editor.begin();
                w.editor.set_word(&mut w.circuit, slot_word, v);
                self.mark_canvas_panel();
            }
            Key::Enter => {
                let next = (at as usize + 1) % range.len();
                self.panel = Panel::Words { slot, at: next as u8 };
                self.mark_canvas_panel();
            }
            _ => {
                self.close(w);
                self.edited(w);
            }
        }
    }

    fn answer(&mut self, w: &mut World, what: Ask) {
        let text = Buf::<24>::of(format_args!("{}", self.typed().trim()));
        let text = text.as_str();
        let number = |radix: u32| u64::from_str_radix(text, radix).ok();
        let mut file = [0u8; 8];
        let ok_name = !text.is_empty() && text.len() <= 8 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if ok_name {
            file[..text.len()].copy_from_slice(text.as_bytes());
            file = file.map(upper);
        }
        let mut update = |s: &mut Self, slot: u8, f: &dyn Fn(&mut Comp)| {
            let mut v = w.circuit.comps[slot as usize];
            f(&mut v);
            let r = w.editor.update(&mut w.circuit, slot as usize, v);
            s.close(w);
            s.report(w, r);
        };
        match what {
            Ask::Label(slot) => update(self, slot, &|v| v.set_label(text)),
            Ask::Delay(slot) => {
                if let Some(d) = number(10).and_then(|d| u16::try_from(d).ok()) {
                    update(self, slot, &|v| v.delay = d);
                }
            }
            Ask::Half(slot) => {
                if let Some(d) = number(10).and_then(|d| u32::try_from(d).ok()) {
                    update(self, slot, &|v| v.data = d);
                }
            }
            Ask::Value(slot) => {
                if let Some(d) = number(16).filter(|d| *d <= 0xffff) {
                    update(self, slot, &|v| v.data = d as u32 & littlecircuit_engine::logic::mask(v.w) as u32);
                }
            }
            Ask::NetLabel => {
                if !text.is_empty() {
                    let mut k = Kind::NetLabel.defaults();
                    k.set_label(text);
                    self.close(w);
                    // Its pin goes to the cursor, where the wire is.
                    if self.cursor.1 > 0 {
                        self.cursor.1 -= 1;
                    }
                    self.set_tool(Tool::Place(k));
                }
            }
            Ask::Until => {
                if let Some(t) = number(10) {
                    self.close(w);
                    self.target = t.max(w.sim.now);
                    self.running = false;
                    self.advance(w, 200_000);
                    self.refresh(w);
                }
            }
            Ask::SaveAs => {
                if ok_name {
                    self.close(w);
                    self.start_job(Job::Save { name: file, replace: file == self.name });
                }
            }
            Ask::Export(kind) => {
                if ok_name {
                    self.close(w);
                    self.start_job(Job::Export { what: kind, name: file, replace: false });
                }
            }
            Ask::Title => {
                w.circuit.title = [0; 24];
                w.circuit.title[..text.len()].copy_from_slice(text.as_bytes());
                self.touched = true;
                self.close(w);
            }
            Ask::SheetName(sheet) => {
                let name = &mut w.circuit.sheet_names[sheet as usize];
                *name = [0; 8];
                for (d, b) in name.iter_mut().zip(text.bytes()) {
                    *d = b;
                }
                self.touched = true;
                self.open(Panel::Sheets { at: sheet });
            }
            Ask::Trigger => {
                if let Some(v) = number(16) {
                    let ch = self.wv.channel as usize;
                    w.analyzer.trigger.values[ch] = v as u16;
                    w.attach();
                    self.close(w);
                }
            }
        }
    }

    // ------------------------------------------------------------ analyzer

    fn wave_key(&mut self, w: &mut World, key: Key) {
        let per = SCALES[self.wv.scale as usize];
        let (begin, end) = w.analyzer.span();
        let ch = self.wv.channel as usize;
        let lower = match key {
            Key::Char(c) => c.to_ascii_lowercase(),
            _ => '\0',
        };
        let mut to = self.wv.cursor;
        match (key, lower) {
            (Key::Esc, _) | (_, 'a') => return self.run(w, Cmd::Analyzer),
            (Key::Left, _) => to = to.saturating_sub(per * 4),
            (Key::Right, _) => to += per * 4,
            (Key::Home, _) => to = begin,
            (Key::End, _) => {
                self.wv.follow = true;
                self.follow(w);
                return self.mark_wave();
            }
            (Key::PageUp, _) => to = to.saturating_sub(per * 128),
            (Key::PageDown, _) => to += per * 128,
            (_, '<' | ',') => to = w.analyzer.previous_change(ch, to).unwrap_or(to),
            (_, '>' | '.') => to = w.analyzer.next_change(ch, to).unwrap_or(to),
            (Key::Up, _) => self.wv.channel = self.wv.channel.saturating_sub(1),
            (Key::Down, _) => self.wv.channel = (self.wv.channel + 1).min(CHANNELS as u8 - 1),
            (Key::Enter, _) => self.wv.marker = if self.wv.marker == Some(to) { None } else { Some(to) },
            (_, '+' | '=') | (_, '-') => {
                let near = lower != '-';
                self.wv.scale = if near { self.wv.scale.saturating_sub(1) } else { (self.wv.scale + 1).min(SCALES.len() as u8 - 1) };
                let half = (W - WAVE_LEFT) as u64 / 2 * SCALES[self.wv.scale as usize];
                self.wv.left = to.saturating_sub(half);
            }
            (_, '0') => {
                let need = (end - begin) / (W - WAVE_LEFT - 8) as u64;
                self.wv.scale = SCALES.iter().position(|&s| s > need).unwrap_or(SCALES.len() - 1) as u8;
                self.wv.left = begin;
                self.wv.follow = false;
            }
            (_, 'f') => {
                if w.analyzer.state == State::Frozen { w.attach() } else { w.analyzer.state = State::Frozen }
            }
            (_, 'c') => {
                w.analyzer.mode = if w.analyzer.mode == Mode::Single { Mode::Continuous } else { Mode::Single };
                w.attach();
            }
            (_, 't') => {
                let t = &mut w.analyzer.trigger;
                t.channel = ch as u8;
                t.on = match t.on {
                    Condition::None => Condition::Rising,
                    Condition::Rising => Condition::Falling,
                    Condition::Falling => Condition::Either,
                    Condition::Either => Condition::Level,
                    Condition::Level => Condition::Pattern,
                    Condition::Pattern => Condition::None,
                };
                w.attach();
                if w.analyzer.trigger.on == Condition::Level {
                    self.ask(Ask::Trigger, "");
                }
            }
            (_, 'p') => {
                // This channel's value at the cursor joins the pattern.
                let v = w.analyzer.value_at(ch, to);
                let t = &mut w.analyzer.trigger;
                t.care ^= 1 << ch;
                if let Some(v) = v {
                    t.values[ch] = v.v & !v.u;
                }
            }
            (_, 'r') => w.attach(),
            (_, 'x') => {
                if w.circuit.probes[ch].comp != 0 {
                    w.circuit.probes[ch] = ProbeRef::default();
                    w.circuit.probes[ch..].rotate_left(1);
                    self.touched = true;
                    w.attach();
                }
            }
            (_, '1'..='9') => {
                if let Some(slot) = self.input_slot(w, lower as usize - '1' as usize) {
                    self.operate(w, slot);
                }
            }
            (_, '[') => self.run(w, Cmd::Slower),
            (_, ']') => self.run(w, Cmd::Faster),
            (_, '\\') => self.run(w, Cmd::Reset),
            _ => return,
        }
        if to != self.wv.cursor {
            self.wv.cursor = to.clamp(begin, end);
            self.wv.follow = false;
            let shown = (W - WAVE_LEFT) as u64 * per;
            if self.wv.cursor < self.wv.left || self.wv.cursor >= self.wv.left + shown {
                self.wv.left = self.wv.cursor.saturating_sub(shown / 2);
            }
        }
        self.mark_wave();
        self.mark_status();
    }

    /// Speed as text, e.g. `1us/s`.
    pub fn speed_text(&self) -> Buf<16> {
        Buf::of(format_args!("{}/s", Time(SPEEDS[self.speed as usize])))
    }
}

impl Default for Studio {
    fn default() -> Self {
        Self::new()
    }
}

/// Corner of an L from `a` to `b`.
pub fn bend(a: Point, b: Point, down_first: bool) -> Point {
    if down_first { (a.0, b.1) } else { (b.0, a.1) }
}

fn rect_in(x: i32, y: i32, w: i32, h: i32, area: Rect) -> Rect {
    crate::draw::rect(x, y, w, h).intersect(area)
}
