//! Painting. `paint` draws whatever part of the screen the pixel buffer
//! covers, so the shell can work in strips without a frame buffer.
use crate::app::{
    Ask, CANVAS_BOTTOM, CANVAS_TOP, Export, Field, MENUS, Panel, Place, SCALES, Studio, Then, Tool, W, WAVE_LEFT, Wave, World, bend,
    fields,
};
use crate::draw::{Buf, Fonts, Gfx, Hertz, SMALL_W, Time, rect};
use crate::i18n::{HELP, S, about};
use crate::symbols::{self, Level, Live, level};
use core::fmt::Write;
use littledors_gui::render::{PixelBuffer, Rect};
use littlecircuit_engine::analyzer::{CHANNELS, Condition, Mode, State};
use littlecircuit_engine::check::{Class, Code, NOWHERE};
use littlecircuit_engine::circuit::{COMPS, SHEETS, WIRES, WORDS, text};
use littlecircuit_engine::edit::{JOURNAL, Transform};
use littlecircuit_engine::export::{Channel, Heading, Hex, Name};
use littlecircuit_engine::format::probed;
use littlecircuit_engine::kind::{ALL, ALT, FALLING, INIT_X};
use littlecircuit_engine::sim::{INSTANCES, NETS, PARTS};
use littlecircuit_engine::truth::{Cube, TruthError, simplify};
use littlecircuit_engine::Kind;

/// Draw the screen area `area` into `pb`, whose transform must already map
/// screen coordinates to the buffer.
pub fn paint(s: &Studio, w: &World, fonts: &Fonts, pb: &mut PixelBuffer, area: Rect) {
    let g = &mut Gfx { pb, area, fonts, theme: s.theme() };
    if s.panel == Panel::Title {
        g.clip(area);
        return title(s, g);
    }
    if g.clip(rect(0, 0, W, CANVAS_TOP)) {
        bars(s, w, g);
    }
    if s.canvas_height() > 0 && g.clip(s.canvas()) {
        canvas(s, w, g);
    }
    let (top, bottom) = s.wave_rows();
    if s.wave != Wave::Off && g.clip(rect(0, top, W, bottom - top)) {
        waves(s, w, g, top, bottom);
    }
    if g.clip(rect(0, CANVAS_BOTTOM, W, 32)) {
        status(s, w, g);
        softkeys(s, g);
    }
    if s.panel != Panel::None && g.clip(rect(0, 16, W, CANVAS_BOTTOM - 16)) {
        panel(s, w, g);
    }
    g.pb.reset_clip();
}

fn title(s: &Studio, g: &mut Gfx) {
    let t = g.theme;
    g.fill(0, 0, W, 320, t.back);
    for i in 0..20 {
        g.fill(0, i * 16, W, 1, t.grid);
        g.fill(i * 16, 0, 1, 320, t.grid);
    }
    // An AND gate with its wires, drawn from the same strokes as the editor.
    let (x, y) = (112, 60);
    g.fill(x - 64, y + 20, 64, 4, t.high);
    g.fill(x - 64, y + 60, 64, 2, t.low);
    g.fill(x, y, 48, 84, t.panel);
    g.disc(x + 48, y + 42, 42, true, t.panel);
    g.fill(x, y, 48, 3, t.line);
    g.fill(x, y + 82, 48, 3, t.line);
    g.fill(x, y, 3, 85, t.line);
    for r in 40..43 {
        // Only the right half of the circle belongs to the gate.
        if g.clip(rect(x + 48, y - 2, 60, 90)) {
            g.disc(x + 48, y + 42, r, false, t.line);
        }
    }
    g.clip(g.area);
    g.fill(x + 91, y + 41, 60, 2, t.low);
    g.disc(x + 160, y + 42, 9, false, t.line);
    let name = "LittleCircuit";
    // The small face, enlarged four times by drawing blocks.
    let left = (W - name.len() as i32 * 18) / 2;
    crate::ui::big(g, left, 176, name, 3, t.accent);
    let center = |g: &mut Gfx, y: i32, text: &str, c: u16| {
        let x = (W - g.text_width(text)) / 2;
        g.text(x.max(0), y, W, text, c);
    };
    center(g, 214, s.t(S::Tagline), t.text);
    center(g, 262, s.t(S::TitleKeys), t.accent);
    g.small(4, 308, concat!("v", env!("CARGO_PKG_VERSION"), "  LittleDOrS"), t.dim);
}

/// The small face scaled up.
pub fn big(g: &mut Gfx, x: i32, y: i32, s: &str, scale: i32, c: u16) {
    for (i, ch) in s.bytes().enumerate() {
        let rows = crate::draw::glyph(ch);
        for (dy, r) in rows.iter().enumerate() {
            for dx in (0..5).filter(|dx| r >> (4 - dx) & 1 != 0) {
                g.fill(x + (i as i32 * SMALL_W + dx) * scale, y + dy as i32 * scale, scale, scale, c);
            }
        }
    }
}

// ------------------------------------------------------------------- frame

fn bars(s: &Studio, w: &World, g: &mut Gfx) {
    let t = g.theme;
    g.fill(0, 0, W, 16, t.bar);
    let mut x = 4;
    for (i, (name, _)) in MENUS.iter().enumerate() {
        let name = s.t(*name);
        let width = g.text_width(name);
        if matches!(s.panel, Panel::Menu { menu, .. } if menu as usize == i) {
            g.fill(x - 3, 0, width + 6, 16, t.bar_text);
            g.text(x, 0, W, name, t.bar);
        } else {
            g.text(x, 0, W, name, t.bar_text);
        }
        x += width + 10;
    }
    let title = text(&w.circuit.title);
    let name = if title.is_empty() { text(&s.name) } else { title };
    let name = if name.is_empty() { s.t(S::Untitled) } else { name };
    let star = if s.modified(w) { "*" } else { "" };
    let right = Buf::<32>::of(format_args!("{star}{name}"));
    let room = W - x - 4;
    let width = g.text_width(right.as_str());
    if width <= room {
        g.text(W - 4 - width, 0, width + 1, right.as_str(), t.bar_text);
    } else {
        // Too long for the system face: the small one, cut if need be.
        let fits = right.as_str().get(..(room / SMALL_W).max(0) as usize).unwrap_or(right.as_str());
        g.small(W - 4 - fits.len() as i32 * SMALL_W, 4, fits, t.bar_text);
    }

    // Tool bar: tool, state, virtual time, speed.
    g.fill(0, 16, W, 12, t.panel);
    g.fill(0, 27, W, 1, t.grid);
    let tool = match s.tool {
        Tool::Select => "SELECT",
        Tool::Place(k) => k.kind.name(),
        Tool::Wire { .. } => "WIRE",
        Tool::Move { .. } => "MOVE",
        Tool::Area { .. } => "BOX",
        Tool::Paste => "PASTE",
    };
    g.small(4, 18, tool, t.accent);
    let sheet = if s.sheet == 0 { "main" } else { text(&w.circuit.sheet_names[s.sheet as usize]) };
    let b = Buf::<24>::of(format_args!("{sheet}{}", if s.sheet != 0 { "  K:up" } else { "" }));
    g.small(52, 18, b.as_str(), t.dim);
    // A play triangle or two pause bars; `!` if it cannot run.
    if !w.sim.ready || w.sim.halt != littlecircuit_engine::sim::Halt::No {
        g.fill(128, 17, 9, 9, t.alarm);
        g.small(130, 18, "!", t.panel);
    } else if s.running {
        for i in 0..4 {
            g.fill(129 + 2 * i, 18 + i, 2, 7 - 2 * i, t.high);
        }
    } else {
        g.fill(129, 18, 2, 7, t.unknown);
        g.fill(133, 18, 2, 7, t.unknown);
    }
    let b = Buf::<40>::of(format_args!("t={}", Time(w.sim.now)));
    g.small(142, 18, b.as_str(), t.text);
    let speed = s.speed_text();
    let b = Buf::<40>::of(format_args!("{}{}", if s.lagging { "<" } else { "" }, speed.as_str()));
    g.small(W - 4 - b.as_str().len() as i32 * SMALL_W, 18, b.as_str(), if s.lagging { t.unknown } else { t.dim });
}

fn softkeys(s: &Studio, g: &mut Gfx) {
    let t = g.theme;
    g.fill(0, 304, W, 16, t.bar);
    let keys = [S::KHelp, S::KParts, S::KWave, S::KMenu, if s.running { S::KPause } else { S::KRun }];
    for (i, key) in keys.into_iter().enumerate() {
        let x = i as i32 * 64;
        g.small(x + 2, 308, ["F1", "F2", "F3", "F4", "F5"][i], t.dim);
        g.text(x + 15, 304, 49, s.t(key), t.bar_text);
        if i > 0 {
            g.fill(x, 306, 1, 12, t.dim);
        }
    }
}

fn status(s: &Studio, w: &World, g: &mut Gfx) {
    let t = g.theme;
    let y = CANVAS_BOTTOM;
    g.fill(0, y, W, 16, t.panel);
    g.fill(0, y, W, 1, t.grid);
    if let Some(m) = s.message {
        return g.text(4, y, W - 8, s.t(m), t.accent);
    }
    let hint = match s.tool {
        Tool::Place(_) | Tool::Paste => Some(S::Placing),
        Tool::Wire { .. } => Some(S::Wiring),
        Tool::Move { .. } => Some(S::Moving),
        Tool::Area { .. } => Some(S::Selecting),
        Tool::Select => None,
    };
    if let Some(h) = hint {
        return g.text(4, y, W - 8, s.t(h), t.text);
    }
    if s.wave == Wave::Full {
        let b = Buf::<48>::of(format_args!("{} {}", Time(s.wv.cursor), s.t(S::Virtual)));
        return g.text(4, y, W - 8, b.as_str(), t.text);
    }
    if !s.sel.is_empty() {
        let b = Buf::<48>::of(format_args!("{} {}", s.sel.count(), s.t(S::Selected)));
        return g.text(4, y, W - 8, b.as_str(), t.text);
    }
    // What is under the cursor, with its value.
    let c = &w.circuit;
    let mut b = Buf::<64>::new();
    let mut net = None;
    if let Some((i, p)) = c.pin_under(s.sheet, s.cursor) {
        let _ = write!(b, "{}.{}", Name(c, i), c.pin_name(&c.comps[i], p));
        net = s.instance.and_then(|at| w.sim.pin_net(at, i, p));
    } else if let Some(i) = s.under(w, s.cursor) {
        let _ = write!(b, "{} {}", Name(c, i), about(c.comps[i].kind, s.settings.lang));
    } else if let Some(i) = c.wire_at(s.sheet, s.cursor) {
        net = s.instance.and_then(|at| w.sim.wire_net(at, i));
        if let Some(n) = net {
            let _ = write!(b, "N{n}");
        }
    }
    if let Some(n) = net {
        let width = w.sim.net_width[n as usize].max(1);
        let _ = if width == 1 {
            write!(b, " = {}", w.sim.value(n).char() as char)
        } else {
            write!(b, " [{width}] = {}h", Hex(w.sim.value(n), width))
        };
    }
    g.text(4, y, W - 60, b.as_str(), t.text);
    let at = Buf::<12>::of(format_args!("{},{}", s.cursor.0, s.cursor.1));
    g.small(W - 4 - at.as_str().len() as i32 * SMALL_W, y + 5, at.as_str(), t.dim);
}

// ------------------------------------------------------------------ canvas

fn canvas(s: &Studio, w: &World, g: &mut Gfx) {
    let t = g.theme;
    let p = s.view;
    let (c, sim) = (&w.circuit, &w.sim);
    g.fill(0, CANVAS_TOP, W, s.canvas_height(), t.back);
    // Grid dots every cell when large, every fourth when small.
    let step = if p.c >= 8 { 1 } else { 4 };
    let (first, last) = ((g.area.y as i32 - p.top) / p.c + p.y - 1, (g.area.bottom() - p.top) / p.c + p.y + 1);
    for y in (first.max(p.y).max(0)..=last).filter(|y| y % step == 0) {
        for x in (p.x.max(0)..=p.x + W / p.c).filter(|x| x % step == 0) {
            g.fill(p.px(x), p.py(y), 1, 1, t.grid);
        }
    }
    let live = s.instance.filter(|_| sim.ready);
    let selected = |g: &Gfx, on: bool, c: u16| if on { g.theme.accent } else { c };
    for (i, wire) in c.wires[..w.wire_end as usize].iter().enumerate() {
        let (x, y) = (p.px(wire.x0 as i32), p.py(wire.y0 as i32));
        // Room for the dots, the bus value and the marks around the wire.
        if wire.sheet != s.sheet || !wire.used() || !g.visible(x - 10, y - 10, p.px(wire.x1 as i32) - x + 20, p.py(wire.y1 as i32) - y + 20) {
            continue;
        }
        let net = live.and_then(|at| sim.wire_net(at, i));
        let l = net.map_or(Level::Dead, |n| level(sim, n));
        symbols::wire(g, p, wire, l);
        if s.sel.wire(i) {
            let accent = t.accent;
            for (x, y) in wire.ends() {
                g.frame(p.px(x as i32) - 2, p.py(y as i32) - 2, 5, 5, accent);
            }
        }
        if let Some(n) = net {
            symbols::mark(g, p.px(wire.x0 as i32), p.py(wire.y0 as i32), sim.net_flags[n as usize]);
            // Bus values on wires long enough to carry them.
            if matches!(l, Level::Bus | Level::BusUnknown) && wire.horizontal() && p.c >= 8 && wire.x1 - wire.x0 >= 4 {
                let b = Buf::<8>::of(format_args!("{}", Hex(sim.value(n), sim.net_width[n as usize])));
                g.small(p.px(wire.x0 as i32) + p.c, p.py(wire.y0 as i32) - 9, b.as_str(), t.bus);
            }
        }
        // A dot where a third wire joins.
        for (e, at) in wire.ends().into_iter().enumerate() {
            let (x, y) = (p.px(at.0 as i32), p.py(at.1 as i32));
            if g.visible(x - 3, y - 3, 7, 7) && sim.joint(i, e) {
                g.disc(x, y, if p.c >= 8 { 2 } else { 1 }, true, symbols::color(g, l));
            }
        }
    }
    for (i, k) in c.on_sheet(s.sheet) {
        let line = selected(g, s.sel.comp(i), t.line);
        symbols::component(g, p, c, k, live.map(|instance| Live { sim, instance, slot: i }), line);
    }
    overlay(s, w, g);
}

/// Ghosts of the current tool, and the cursor.
fn overlay(s: &Studio, w: &World, g: &mut Gfx) {
    let t = g.theme;
    let p = s.view;
    let c = &w.circuit;
    let (cx, cy) = (p.px(s.cursor.0 as i32), p.py(s.cursor.1 as i32));
    let box_of = |g: &mut Gfx, (x0, y0, x1, y1): (i32, i32, i32, i32)| {
        let half = p.c / 2;
        let (x, y) = (p.px(x0) - half, p.py(y0) - half);
        g.frame(x, y, p.px(x1) + half - x, p.py(y1) + half - y, t.accent);
    };
    match s.tool {
        Tool::Place(k) => {
            let k = littlecircuit_engine::Comp { x: s.cursor.0, y: s.cursor.1, ..k };
            symbols::component(g, p, c, &k, None, t.accent);
        }
        Tool::Wire { points, n, down_first } => {
            let mut from = points[0];
            let last = points[n as usize - 1];
            for &q in points[1..n as usize].iter().chain(&[bend(last, s.cursor, down_first), s.cursor]) {
                g.line(p.px(from.0 as i32), p.py(from.1 as i32), p.px(q.0 as i32), p.py(q.1 as i32), t.accent);
                from = q;
            }
        }
        Tool::Move { from } => {
            let how = Transform::Move(s.cursor.0 as i16 - from.0 as i16, s.cursor.1 as i16 - from.1 as i16);
            let sel = s.target(w, from);
            let Transform::Move(dx, dy) = how else { return };
            for (_, k) in c.on_sheet(s.sheet).filter(|(i, _)| sel.comp(*i)) {
                let ghost = littlecircuit_engine::Comp { x: (k.x as i16 + dx).max(0) as u8, y: (k.y as i16 + dy).max(0) as u8, ..*k };
                symbols::component(g, p, c, &ghost, None, t.accent);
            }
            if let Some(b) = sel.bounds(c) {
                let (dx, dy) = (dx as i32, dy as i32);
                box_of(g, (b.0 as i32 + dx, b.1 as i32 + dy, b.2 as i32 + dx, b.3 as i32 + dy));
            }
        }
        Tool::Area { from } => {
            let (a, b) = (from, s.cursor);
            box_of(g, (a.0.min(b.0) as i32, a.1.min(b.1) as i32, a.0.max(b.0) as i32, a.1.max(b.1) as i32));
        }
        Tool::Paste => {
            for k in w.clip.comps() {
                let ghost = littlecircuit_engine::Comp { x: s.cursor.0.saturating_add(k.x), y: s.cursor.1.saturating_add(k.y), ..*k };
                symbols::component(g, p, c, &ghost, None, t.accent);
            }
            for k in w.clip.wires() {
                let (x, y) = (s.cursor.0 as i32, s.cursor.1 as i32);
                let (x0, y0, x1, y1) = (x + k.x0 as i32, y + k.y0 as i32, x + k.x1 as i32, y + k.y1 as i32);
                g.line(p.px(x0), p.py(y0), p.px(x1), p.py(y1), t.accent);
            }
        }
        Tool::Select => {}
    }
    // The cursor: a cross with a gap, so what is under it stays visible.
    let (gap, arm) = (2, p.c.max(5));
    g.fill(cx - arm, cy, arm - gap, 1, t.accent);
    g.fill(cx + gap + 1, cy, arm - gap, 1, t.accent);
    g.fill(cx, cy - arm, 1, arm - gap, t.accent);
    g.fill(cx, cy + gap + 1, 1, arm - gap, t.accent);
}

// --------------------------------------------------------------- waveforms

fn waves(s: &Studio, w: &World, g: &mut Gfx, top: i32, bottom: i32) {
    let t = g.theme;
    let a = &w.analyzer;
    let c = &w.circuit;
    let full = s.wave == Wave::Full;
    g.fill(0, top, W, bottom - top, t.back);
    g.fill(0, top, W, 10, t.panel);
    let per = SCALES[s.wv.scale as usize];
    let state = match (a.state, a.fired) {
        (State::Armed, _) => "WAIT",
        (State::Frozen, _) => "HOLD",
        (State::Full, _) => "DONE",
        (_, Some(_)) => "TRIG",
        _ => "REC",
    };
    let trigger = match a.trigger.on {
        Condition::None => "-",
        Condition::Rising => "rise",
        Condition::Falling => "fall",
        Condition::Either => "edge",
        Condition::Level => "=",
        Condition::Pattern => "pattern",
    };
    let mut b = Buf::<64>::new();
    let _ = write!(b, "{state} {}/px {}", Time(per), if a.mode == Mode::Single { "single" } else { "cont" });
    if a.trigger.on != Condition::None {
        let _ = write!(b, " {}:{trigger}", a.trigger.channel + 1);
        if a.trigger.on == Condition::Level {
            let _ = write!(b, "{:X}", a.trigger.values[a.trigger.channel as usize % CHANNELS]);
        }
    }
    if a.dropped > 0 {
        let _ = write!(b, " -{}", a.dropped);
    }
    g.small(2, top + 1, b.as_str(), t.text);
    if (0..CHANNELS).all(|ch| !a.on(ch)) {
        let y = top + (bottom - top) / 2 - 8;
        return g.text(8, y, W - 16, s.t(S::WNoProbe), t.text);
    }
    let row = if full { 24 } else { (bottom - top - 12) / CHANNELS as i32 };
    let y_of = |ch: usize| top + 12 + ch as i32 * row;
    let height = row - if full { 8 } else { 3 };
    // The time axis: dotted lines at round steps.
    let rows_end = y_of(CHANNELS);
    let mark = per * 50;
    let mut at = s.wv.left.div_ceil(mark) * mark;
    while at < s.wv.left + (W - WAVE_LEFT) as u64 * per {
        let x = WAVE_LEFT + ((at - s.wv.left) / per) as i32;
        for y in (top + 12..rows_end).step_by(4) {
            g.fill(x, y, 1, 1, t.grid);
        }
        at += mark;
    }
    for ch in 0..CHANNELS {
        let y = y_of(ch);
        if !g.visible(0, y - 1, W, row + 1) {
            continue;
        }
        let here = ch == s.wv.channel as usize;
        if full && here {
            g.fill(0, y - 2, WAVE_LEFT - 2, row, t.panel);
        }
        if !a.on(ch) {
            continue;
        }
        let name = Buf::<10>::of(format_args!("{}", Channel(c, ch)));
        g.small(2, y, name.as_str(), if here && full { t.accent } else { t.text });
        if full {
            let mut b = Buf::<12>::new();
            if let Some(v) = a.value_at(ch, s.wv.cursor) {
                let _ = write!(b, "{}{}", if a.trigger.care >> ch & 1 != 0 { "P " } else { "" }, Hex(v, a.widths[ch]));
            }
            g.small(2, y + 9, b.as_str(), t.bus);
        }
        trace(s, w, g, ch, y, height);
    }
    // Cursors, the trigger point and the measurements.
    let column = |g: &mut Gfx, time: u64, c: u16, dash: i32| {
        if time >= s.wv.left {
            let x = WAVE_LEFT + ((time - s.wv.left) / per).min(10_000) as i32;
            for y in (top + 11..rows_end).step_by(dash as usize) {
                g.fill(x, y, 1, (dash - 1).max(1), c);
            }
        }
    };
    if let Some(f) = a.fired {
        column(g, f, t.alarm, 6);
    }
    if let Some(m) = s.wv.marker {
        column(g, m, t.unknown, 3);
    }
    if full {
        column(g, s.wv.cursor, t.accent, 2);
        numbers(s, w, g, rows_end + 4);
    }
}

/// One channel. Several changes within a pixel become a solid column.
fn trace(s: &Studio, w: &World, g: &mut Gfx, ch: usize, y: i32, h: i32) {
    let a = &w.analyzer;
    let t = g.theme;
    let per = SCALES[s.wv.scale as usize];
    let (begin, end) = a.span();
    let width = a.widths[ch];
    let x_of = |time: u64| WAVE_LEFT + (time.saturating_sub(s.wv.left) / per).min((W - WAVE_LEFT) as u64) as i32;
    let mut value = a.base(ch);
    let mut from = begin;
    let segment = |g: &mut Gfx, value: littlecircuit_engine::Bits, from: u64, to: u64, edge: bool| {
        if to < s.wv.left {
            return;
        }
        let (x0, x1) = (x_of(from), x_of(to));
        let n = x1 - x0 + 1;
        if width == 1 {
            match value.char() {
                b'0' => g.fill(x0, y + h - 1, n, 1, t.low),
                b'1' => g.fill(x0, y, n, 2, t.high),
                b'X' => (0..n).step_by(3).for_each(|i| g.fill(x0 + i, y + (i / 3 % 2) * (h - 1), 2, 1, t.unknown)),
                _ => (0..n).step_by(3).for_each(|i| g.fill(x0 + i, y + h / 2, 1, 1, t.float)),
            }
        } else {
            let c = if value.is_known(width) { t.bus } else { t.unknown };
            g.fill(x0, y, n, 1, c);
            g.fill(x0, y + h - 1, n, 1, c);
            let b = Buf::<8>::of(format_args!("{}", Hex(value, width)));
            let need = b.as_str().len() as i32 * SMALL_W;
            if n > need + 3 && h >= 7 {
                g.small(x0 + 3, y + (h - 7) / 2 + 1, b.as_str(), t.text);
            }
        }
        if edge {
            g.fill(x1, y, 1, h, if width == 1 { t.line } else { t.bus });
        }
    };
    for (time, v) in a.changes(ch) {
        segment(g, value, from, time, true);
        (value, from) = (v, time);
        if time > s.wv.left + (W - WAVE_LEFT) as u64 * per {
            return;
        }
    }
    segment(g, value, from, end, false);
}

fn numbers(s: &Studio, w: &World, g: &mut Gfx, y: i32) {
    let t = g.theme;
    let a = &w.analyzer;
    let ch = s.wv.channel as usize;
    if !a.on(ch) {
        return;
    }
    let (begin, end) = a.span();
    let (from, to) = match s.wv.marker {
        Some(m) if m != s.wv.cursor => (m.min(s.wv.cursor), m.max(s.wv.cursor)),
        _ => (begin, end),
    };
    let m = a.measure(ch, from, to, s.wv.cursor);
    let mut b = Buf::<64>::new();
    let _ = match (m.period, m.millihertz()) {
        (Some(p), Some(f)) => write!(b, "period {}  freq {}", Time(p), Hertz(f)),
        _ => write!(b, "period -  freq -"),
    };
    g.small(4, y, b.as_str(), t.text);
    let mut b = Buf::<64>::new();
    if let (Some(high), Some(duty)) = (m.high, m.duty()) {
        let _ = write!(b, "high {}  duty {}.{}%  ", Time(high), duty / 10, duty % 10);
    }
    let _ = write!(b, "rise {} fall {}", m.rising, m.falling);
    g.small(4, y + 10, b.as_str(), t.text);
    let mut b = Buf::<64>::new();
    if let Some(k) = s.wv.marker {
        let _ = write!(b, "A-B {}  ", Time(k.abs_diff(s.wv.cursor)));
    }
    // Delay to the next channel below that is on.
    if let Some(next) = (ch + 1..CHANNELS).find(|&n| a.on(n))
        && let Some(d) = a.delay(ch, next, s.wv.cursor)
    {
        let _ = write!(b, "delay {}>{} {}", ch + 1, next + 1, Time(d));
    }
    g.small(4, y + 20, b.as_str(), t.text);
    let mut b = Buf::<64>::new();
    let _ = write!(b, "{} {}-{}  {} ev", s.t(S::Virtual), Time(begin), Time(end), a.len());
    g.text(4, y + 30, W - 8, b.as_str(), t.dim);
}

// ------------------------------------------------------------------ panels

/// A box with a heading; returns the first content row.
fn window(g: &mut Gfx, x: i32, y: i32, w: i32, h: i32, heading: &str) -> i32 {
    let t = g.theme;
    g.fill(x, y, w, h, t.panel);
    g.frame(x, y, w, h, t.line);
    if heading.is_empty() {
        return y + 4;
    }
    g.fill(x + 1, y + 1, w - 2, 16, t.bar);
    g.text(x + 6, y + 1, w - 12, heading, t.bar_text);
    y + 20
}

fn row(g: &mut Gfx, x: i32, y: i32, w: i32, here: bool, text: &str) -> u16 {
    let t = g.theme;
    let c = if here { t.bar_text } else { t.text };
    if here {
        g.fill(x, y, w, 16, t.bar);
    }
    g.text(x + 4, y, w - 8, text, c);
    c
}

fn panel(s: &Studio, w: &World, g: &mut Gfx) {
    let t = g.theme;
    let c = &w.circuit;
    let lang = s.settings.lang;
    match s.panel {
        Panel::None | Panel::Title => {}
        Panel::Menu { menu, item } => {
            let mut x = 1;
            for (name, _) in &MENUS[..menu as usize] {
                x += g.text_width(s.t(*name)) + 10;
            }
            let items = MENUS[menu as usize].1;
            let width = 184;
            let x = x.min(W - width);
            let mut y = window(g, x, 16, width, items.len() as i32 * 16 + 8, "");
            for (i, (_, name, key)) in items.iter().enumerate() {
                let ink = row(g, x + 1, y, width - 2, i == item as usize, s.t(*name));
                g.small(x + width - 6 - key.len() as i32 * SMALL_W, y + 5, key, ink);
                y += 16;
            }
        }
        Panel::Palette { at } => {
            let y = window(g, 0, 28, W, 260, s.t(S::KParts));
            // Two columns of names and the chosen part below.
            let page = 24;
            let first = at as usize / page * page;
            for (i, k) in ALL.iter().enumerate().skip(first).take(page) {
                let (cx, cy) = (4 + (i % 2) as i32 * 156, y + ((i - first) / 2) as i32 * 13);
                let here = i == at as usize;
                if here {
                    g.fill(cx, cy, 152, 13, t.bar);
                }
                g.small(cx + 4, cy + 3, k.name(), if here { t.bar_text } else { t.text });
            }
            let k = ALL[at as usize].defaults();
            let y = y + 12 * 13 + 4;
            g.fill(4, y, W - 8, 1, t.dim);
            let port = symbols::Port { x: 0, y: 0, c: 8, top: y + 12 };
            let (cw, _) = c.size(&k);
            let ghost = littlecircuit_engine::Comp { x: 3, y: 0, ..k };
            symbols::component(g, port, c, &ghost, None, t.line);
            let x = 40 + cw as i32 * 8 + 12;
            g.small(x, y + 8, k.kind.name(), t.accent);
            g.text(x, y + 18, W - x - 4, about(k.kind, lang), t.text);
            let b = Buf::<16>::of(format_args!("{}/{}", at + 1, ALL.len()));
            g.small(W - 6 - b.as_str().len() as i32 * SMALL_W, 33, b.as_str(), t.bar_text);
        }
        Panel::Props { slot, row: at } => {
            let k = &c.comps[slot as usize];
            let (list, n) = fields(k);
            let b = Buf::<48>::of(format_args!("{} {}", k.kind.name(), s.t(S::Properties)));
            let y = window(g, 30, 60, 260, 28 + n as i32 * 16, b.as_str());
            for (i, f) in list[..n].iter().enumerate() {
                let count = match k.kind {
                    Kind::Mux | Kind::Demux | Kind::Encoder | Kind::Decoder => S::PSelect,
                    Kind::Splitter | Kind::Joiner => S::PGroups,
                    Kind::Rom | Kind::Ram => S::PAddress,
                    Kind::Sub => S::PSheet,
                    _ => S::PInputs,
                };
                let binary = k.flags & ALT != 0;
                let mut v = Buf::<40>::new();
                let (name, _) = match f {
                    Field::Label => (S::PLabel, write!(v, "{}", k.label())),
                    Field::Width => (S::PWidth, write!(v, "{}", k.w)),
                    Field::Count => (count, write!(v, "{}", k.n)),
                    Field::Delay => (S::PDelay, write!(v, "{}ns", k.delay)),
                    Field::Value => (S::PValue, write!(v, "{:X}h", k.data)),
                    Field::Half => {
                        let f = 1_000_000_000_000 / (2 * k.data.max(1) as u64);
                        (S::PPeriod, write!(v, "{} {}", Time(2 * k.data as u64), Hertz(f)))
                    }
                    Field::Edge => (S::PEdge, write!(v, "{}", s.t(if k.flags & FALLING != 0 { S::PFalling } else { S::PRising }))),
                    Field::Init => (S::PInit, write!(v, "{}", if k.flags & INIT_X != 0 { "X" } else { "0" })),
                    Field::Show if k.kind == Kind::Clock => (S::PStart, write!(v, "{}", if binary { "1" } else { "0" })),
                    Field::Show => (S::PShow, write!(v, "{}", s.t(if binary { S::PBinary } else { S::PHex }))),
                    Field::Words => (S::PWords, write!(v, "Enter")),
                };
                let y = y + i as i32 * 16;
                let ink = row(g, 31, y, 258, i == at as usize, s.t(name));
                g.text(156, y, 132, v.as_str(), ink);
            }
        }
        Panel::Words { slot, at } => {
            let k = &c.comps[slot as usize];
            let y = window(g, 20, 40, 280, 236, "ROM");
            let range = c.rom_range(k);
            let digits = k.w.div_ceil(4) as i32;
            let first = (at as usize / 8).saturating_sub(12) * 8;
            for (i, &v) in c.words[range].iter().enumerate().skip(first).take(8 * 16) {
                let (cx, cy) = (50 + (i % 8) as i32 * 30, y + ((i - first) / 8) as i32 * 13);
                if i % 8 == 0 {
                    g.small(26, cy + 3, Buf::<4>::of(format_args!("{i:02X}")).as_str(), t.dim);
                }
                let here = i == at as usize;
                if here {
                    g.fill(cx - 2, cy + 1, digits * SMALL_W + 3, 11, t.bar);
                }
                let v = littlecircuit_engine::Bits::known(v);
                g.small(cx, cy + 3, Buf::<8>::of(format_args!("{}", Hex(v, k.w))).as_str(), if here { t.bar_text } else { t.text });
            }
        }
        Panel::Files { at } => {
            let y = window(g, 10, 28, 300, 260, s.t(S::Open));
            let total = s.recent() + s.file_count as usize;
            if total == 0 {
                g.text(20, y + 8, 280, s.t(S::NoFiles), t.dim);
            }
            let first = (at as usize).saturating_sub(13);
            for i in first..total.min(first + 14) {
                let Some(f) = s.file(i) else { break };
                let cy = y + (i - first) as i32 * 16;
                let ink = row(g, 11, cy, 298, i == at as usize, text(&f.name));
                if i < s.recent() {
                    g.disc(110, cy + 8, 2, true, ink);
                }
                let place = if f.place == Place::Gallery { s.t(S::Gallery) } else { "/data" };
                g.text(130, cy, 170, place, ink);
            }
        }
        Panel::Prompt(what) => {
            let ask = match what {
                Ask::Label(_) | Ask::SheetName(_) => S::AskLabel,
                Ask::NetLabel => S::AskNet,
                Ask::Delay(_) => S::AskDelay,
                Ask::Half(_) => S::AskHalf,
                Ask::Value(_) | Ask::Trigger => S::AskValue,
                Ask::Until => S::AskTime,
                Ask::SaveAs | Ask::Export(_) => S::AskName,
                Ask::Title => S::AskTitle,
            };
            let y = window(g, 20, 110, 280, 52, s.t(ask));
            g.frame(28, y + 4, 264, 20, t.dim);
            let b = Buf::<32>::of(format_args!("{}_", s.typed()));
            g.text(34, y + 6, 250, b.as_str(), t.accent);
            let ext = match what {
                Ask::SaveAs => ".LCT",
                Ask::Export(Export::Netlist) => ".NET",
                Ask::Export(Export::Vcd) => ".VCD",
                Ask::Export(_) => ".CSV",
                _ => "",
            };
            g.text(250, y + 6, 40, ext, t.dim);
        }
        Panel::Confirm(then) => {
            let y = window(g, 10, 110, 300, 60, "LittleCircuit");
            g.text(18, y, 284, s.t(if matches!(then, Then::Overwrite(_)) { S::Overwrite } else { S::Unsaved }), t.text);
            g.text(18, y + 18, 284, s.t(S::YesNo), t.accent);
        }
        Panel::Diag { at } => diagnostics(s, w, g, at as usize),
        Panel::Truth { row, out, map } => truth(s, w, g, row as usize, out as usize, map),
        Panel::Info => {
            let y = window(g, 30, 44, 260, 212, s.t(S::Info));
            let words = c.used().map(|(_, k)| c.rom_range(k).len()).sum::<usize>();
            let list: [(S, usize, usize); 10] = [
                (S::IParts, c.used().count(), COMPS),
                (S::IWires, c.wires.iter().filter(|k| k.used()).count(), WIRES),
                (S::IFlat, w.sim.part_count, PARTS),
                (S::INets, w.sim.net_count, NETS),
                (S::IInstances, w.sim.instance_count, INSTANCES),
                (S::IRom, words, WORDS),
                (S::IUndo, w.editor.depth(), JOURNAL),
                (S::IEvents, w.sim.stats.events as usize, 0),
                (S::IQueue, w.sim.stats.queue_peak as usize, 0),
                (S::IConflicts, w.sim.stats.conflicts as usize, 0),
            ];
            for (i, (name, n, max)) in list.into_iter().enumerate() {
                let y = y + i as i32 * 18;
                g.text(38, y, 150, s.t(name), t.text);
                let mut b = Buf::<24>::new();
                let _ = if max > 0 { write!(b, "{n}/{max}") } else { write!(b, "{n}") };
                g.text(200, y, 86, b.as_str(), t.accent);
            }
        }
        Panel::Help { page } => {
            let b = Buf::<32>::of(format_args!("{} {}/{}", s.t(S::Help), page + 1, HELP.len()));
            let y = window(g, 6, 28, 308, 258, b.as_str());
            g.paragraph(14, y + 4, 292, 230, HELP[page as usize % HELP.len()][lang as usize], t.text);
        }
        Panel::Note => {
            let title = text(&c.title);
            let y = window(g, 6, 28, 308, 258, if title.is_empty() { s.t(S::Description) } else { title });
            g.paragraph(14, y + 4, 292, 230, c.note(lang as usize), t.text);
        }
        Panel::Sheets { at } => {
            let y = window(g, 10, 24, 300, 264, s.t(S::Sheets));
            g.small(150, 29, "Enter:open P:place L:name", t.bar_text);
            for i in 0..SHEETS {
                let cy = y + i as i32 * 15;
                let mut b = Buf::<32>::new();
                let name = if i == 0 { "main" } else { text(&c.sheet_names[i]) };
                let _ = write!(b, "{i:2} {name}");
                let ink = row(g, 11, cy, 298, i == at as usize, b.as_str());
                let n = c.on_sheet(i as u8).count();
                if n > 0 {
                    let b = Buf::<24>::of(format_args!("{n} parts {} pins", c.ports(i as u8).len()));
                    g.small(170, cy + 5, b.as_str(), ink);
                }
            }
        }
    }
}

pub fn code_text(code: Code) -> S {
    match code {
        Code::OpenInput => S::DOpen,
        Code::Floating => S::DFloating,
        Code::ManyDrivers => S::DMany,
        Code::Width => S::DWidth,
        Code::ZeroLoop => S::DZeroLoop,
        Code::BadParameter => S::DBad,
        Code::Recursion => S::DRecursion,
        Code::Loop => S::DLoop,
        Code::Unused => S::DUnused,
        Code::TooDeep => S::DDeep,
        Code::TooManyInstances => S::DInstances,
        Code::TooManyParts => S::DParts,
        Code::TooManyPins => S::DPins,
        Code::TooManyNets => S::DNets,
        Code::TooManyOutputs => S::DOutputs,
        Code::TooMuchMemory => S::DMemory,
        Code::Conflict => S::DConflict,
        Code::Unstable => S::DUnstable,
        Code::DeltaLimit => S::DDelta,
        Code::TimeLimit => S::DTime,
    }
}

fn diagnostics(s: &Studio, w: &World, g: &mut Gfx, at: usize) {
    let t = g.theme;
    let items = w.report.items();
    let b = Buf::<40>::of(format_args!("{} {}", s.t(S::Diagnostics), w.report.total));
    let y = window(g, 0, 28, W, 260, b.as_str());
    if items.is_empty() {
        return g.text(10, y + 8, 300, s.t(S::DNone), t.high);
    }
    let first = at.saturating_sub(6);
    for (i, d) in items.iter().enumerate().skip(first).take(7) {
        let cy = y + (i - first) as i32 * 33;
        let (class, color) = match d.code.class() {
            Class::Design => (S::CDesign, t.alarm),
            Class::Hint => (S::CHint, t.bus),
            Class::Resource => (S::CResource, t.unknown),
            Class::Run => (S::CRun, t.alarm),
        };
        let here = i == at;
        if here {
            g.fill(1, cy, W - 2, 32, t.bar);
        }
        let ink = if here { t.bar_text } else { t.text };
        g.fill(4, cy + 3, 3, 26, color);
        g.text(12, cy, 60, s.t(class), if here { ink } else { color });
        g.text(80, cy, 236, s.t(code_text(d.code)), ink);
        if d.comp != NOWHERE {
            let k = &w.circuit.comps[d.comp as usize];
            let mut b = Buf::<40>::new();
            let _ = write!(b, "{}", Name(&w.circuit, d.comp as usize));
            if (d.pin as usize) < w.circuit.pin_count(k) {
                let _ = write!(b, ".{}", w.circuit.pin_name(k, d.pin as usize));
            }
            if k.sheet != 0 {
                let _ = write!(b, " @{}", text(&w.circuit.sheet_names[k.sheet as usize]));
            }
            g.text(80, cy + 16, 236, b.as_str(), if here { ink } else { t.dim });
        }
    }
}

fn truth(s: &Studio, w: &World, g: &mut Gfx, row: usize, out: usize, map: bool) {
    let t = g.theme;
    let y = window(g, 0, 28, W, 260, s.t(S::Truth));
    if let Some(e) = s.truth_error {
        let m = match e {
            TruthError::NoInputs => S::TNoInputs,
            TruthError::NoOutputs => S::TNoOutputs,
            TruthError::TooManyInputs => S::TInputs,
            TruthError::TooManyOutputs => S::TOutputs,
            TruthError::Sequential => S::TSequential,
            TruthError::NotReady => S::CannotRun,
        };
        return g.text(10, y + 8, 300, s.t(m), t.unknown);
    }
    let table = &w.table;
    let (n, outs) = (table.input_count, table.output_count);
    if map {
        return karnaugh(s, w, g, y, out);
    }
    // Headings stand upright, one letter below the other.
    let column = |i: usize| 14 + i as i32 * 12 + if i >= n { 10 } else { 0 };
    let heads = 6;
    let columns = table.inputs[..n].iter().chain(&table.outputs[..outs]);
    for (i, col) in columns.enumerate() {
        let mut b = Buf::<20>::of(format_args!("{}", Heading(&w.circuit, *col)));
        let mut skip = b.as_str().len().saturating_sub(heads);
        // `Q[3]` keeps its index: cut the name, not the bit.
        if skip > 0 && b.as_str().ends_with(']') {
            let open = b.as_str().rfind('[').unwrap_or(0);
            let keep = heads.saturating_sub(b.as_str().len() - open - 1).min(open);
            let mut short = Buf::<20>::new();
            let _ = write!(short, "{}{}", &b.as_str()[..keep], b.as_str()[open + 1..].trim_end_matches(']'));
            b = short;
            skip = 0;
        }
        let ink = if i == n + out { t.accent } else if i < n { t.text } else { t.bus };
        for (k, ch) in b.as_str().bytes().take(heads.max(b.as_str().len() - skip)).take(heads).enumerate() {
            let one = [ch];
            g.small(column(i), y + k as i32 * 8, core::str::from_utf8(&one).unwrap_or("?"), ink);
        }
    }
    let body = y + heads as i32 * 8 + 4;
    g.fill(4, body - 3, W - 8, 1, t.dim);
    g.fill(column(n) - 7, y, 1, 240, t.dim);
    let first = row.saturating_sub(13);
    for r in first..table.row_count().min(first + 14) {
        let cy = body + (r - first) as i32 * 12;
        if r == row {
            g.fill(4, cy - 2, W - 8, 11, t.bar);
        }
        let ink = |c: u16| if r == row { t.bar_text } else { c };
        for i in 0..n {
            let v = if r >> (n - 1 - i) & 1 != 0 { "1" } else { "0" };
            g.small(column(i), cy, v, ink(t.text));
        }
        for o in 0..outs {
            let v = [if r < table.done { table.cell(r, o) } else { b'.' }];
            let c = match v[0] {
                b'1' => t.high,
                b'0' => t.low,
                _ => t.unknown,
            };
            g.small(column(n + o), cy, core::str::from_utf8(&v).unwrap_or("?"), ink(c));
        }
    }
    g.text(10, 28 + 260 - 18, 300, s.t(S::TKeys), t.dim);
}

/// Karnaugh map of one output and its simplified sum of products.
fn karnaugh(s: &Studio, w: &World, g: &mut Gfx, y: i32, out: usize) {
    let t = g.theme;
    let table = &w.table;
    let n = table.input_count;
    let head = Buf::<24>::of(format_args!("F = {}", Heading(&w.circuit, table.outputs[out])));
    g.text(10, y, 300, head.as_str(), t.accent);
    // Inputs get one letter each; the legend tells which is which.
    for i in 0..n {
        let b = Buf::<24>::of(format_args!("{} {}", (b'A' + i as u8) as char, Heading(&w.circuit, table.inputs[i])));
        g.small(200, y + 24 + i as i32 * 10, b.as_str(), t.text);
    }
    let Some(ones) = table.minterms(out) else {
        return g.text(10, y + 24, 300, s.t(S::TNoMap), t.unknown);
    };
    if (2..=4).contains(&n) {
        let (high, low) = (n / 2, n - n / 2);
        let gray = |i: usize| i ^ i >> 1;
        let bits = |v: usize, k: usize| Buf::<4>::of(format_args!("{:0k$b}", v));
        let (x0, y0) = (40, y + 40);
        let names = |a: usize, b: usize| {
            let mut s = Buf::<8>::new();
            (a..b).for_each(|i| { let _ = s.write_char((b'A' + i as u8) as char); });
            s
        };
        g.small(8, y0 - 12, names(0, high).as_str(), t.text);
        g.small(x0 + 4, y0 - 24, names(high, n).as_str(), t.text);
        for r in 0..1 << high {
            g.small(x0 - 18, y0 + r as i32 * 20 + 7, bits(gray(r), high).as_str(), t.dim);
            for c in 0..1 << low {
                let (x, y) = (x0 + c as i32 * 28, y0 + r as i32 * 20);
                if r == 0 {
                    g.small(x + 8, y0 - 12, bits(gray(c), low).as_str(), t.dim);
                }
                let on = ones >> (gray(r) << low | gray(c)) & 1 != 0;
                g.frame(x, y, 29, 21, t.dim);
                if on {
                    g.fill(x + 1, y + 1, 27, 19, t.high);
                }
                g.small(x + 12, y + 7, if on { "1" } else { "0" }, if on { t.back } else { t.low });
            }
        }
    }
    let mut terms = [Cube::default(); 32];
    let count = simplify(ones, n, &mut terms);
    let mut b = Buf::<256>::new();
    let _ = write!(b, "F = ");
    if count == 0 {
        let _ = write!(b, "0");
    }
    for (i, term) in terms[..count].iter().enumerate() {
        if i > 0 {
            let _ = write!(b, " + ");
        }
        if term.care == 0 {
            let _ = write!(b, "1");
        }
        for k in (0..n).filter(|k| term.care >> (n - 1 - k) & 1 != 0) {
            let _ = write!(b, "{}{}", (b'A' + k as u8) as char, if term.value >> (n - 1 - k) & 1 != 0 { "" } else { "'" });
        }
    }
    g.paragraph(10, y + 140, 300, 80, b.as_str(), t.text);
}

/// Name shown for a probe slot, used by tests and tools.
pub fn channel_name(w: &World, ch: usize) -> Option<Buf<24>> {
    probed(&w.circuit, &w.circuit.probes[ch])?;
    Some(Buf::of(format_args!("{}", Channel(&w.circuit, ch))))
}
