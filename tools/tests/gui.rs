//! The application driven only by keys, checked on the simulated panel.
use littlecircuit_engine::circuit::Circuit;
use littlecircuit_engine::format::load;
use littlecircuit_studio::app::{Panel, Tool, Wave};
use littlecircuit_studio::i18n::Lang;
use littlecircuit_studio::Key;
use littlecircuit_tools::gallery::{file_name, plan, sources};
use littlecircuit_tools::plan::compile;
use littlecircuit_tools::rig::{Rig, SIDE, encode};

/// What was sent to the panel must equal the screen painted from scratch:
/// otherwise a change was not marked dirty.
fn same(r: &mut Rig, context: &str) {
    // The screen follows the simulation at 20 frames per second: finish the
    // current frame first.
    r.studio.refresh(&mut r.world);
    r.flush();
    let full = r.repaint();
    if let Some(i) = (0..full.len()).find(|&i| full[i] != r.panel.pixels[i]) {
        let file = std::env::temp_dir().join("lcircuit-mismatch.png");
        let mixed: Vec<u16> = (0..full.len()).map(|i| if full[i] != r.panel.pixels[i] { 0xf81f } else { full[i] }).collect();
        std::fs::write(&file, littlecircuit_tools::png::encode(&mixed, SIDE, 2)).unwrap();
        panic!("{context}: stale pixel at {},{} (see {})", i % SIDE, i / SIDE, file.display());
    }
}

fn with_gallery() -> Rig {
    let mut r = Rig::new();
    for (stem, text) in sources() {
        r.gallery.insert(file_name(&stem) + ".LCT", encode(&compile(&text).unwrap().circuit));
    }
    r
}

fn start(sample: &str) -> Rig {
    let mut r = Rig::new();
    r.press(Key::Enter);
    r.world.circuit = *plan(sample).circuit;
    r.studio.loaded(&mut r.world);
    r
}

#[test]
fn draws_wires_and_saves_by_keyboard() {
    let mut r = Rig::new();
    same(&mut r, "title");
    r.keys("n");
    // Two switches from the parts list.
    r.go(4, 4);
    r.keys("pS");
    // `S` jumps past SWITCH to the next name with S; go back to the first.
    r.press(Key::Home);
    r.press(Key::Home);
    (0..9).for_each(|_| r.press(Key::PageUp));
    r.keys("\n");
    assert!(matches!(r.studio.tool, Tool::Place(k) if k.kind == littlecircuit_engine::Kind::Switch));
    r.keys("\n");
    r.go(4, 10);
    r.keys("\n\x1b");
    for (letter, times, x, y) in [('X', 1, 16, 4), ('A', 1, 16, 10), ('L', 1, 28, 4)] {
        r.go(x, y);
        r.keys("p");
        (0..times).for_each(|_| r.press(Key::Char(letter)));
        r.keys("\n\n");
        if letter == 'L' {
            r.go(28, 10);
            r.keys("\n");
        }
        r.keys("\x1b");
        same(&mut r, "placing");
    }
    assert_eq!(r.world.circuit.used().count(), 6);
    // Wires: from pin to pin, the elbow is drawn automatically.
    for (from, to) in [((6, 5), (16, 4)), ((6, 11), (16, 12)), ((8, 5), (16, 10)), ((10, 11), (16, 6)), ((20, 5), (28, 5)), ((20, 11), (28, 11))] {
        r.go(from.0, from.1);
        r.keys("w");
        if from.0 == 8 || from.0 == 10 {
            r.keys("/");
        }
        r.go(to.0, to.1);
        same(&mut r, "wiring");
        r.keys("\n");
        assert!(r.studio.tool == Tool::Select, "wire to {to:?} not finished");
        same(&mut r, "wired");
    }
    // Truth table of a half adder.
    r.keys("t");
    r.wait(200);
    same(&mut r, "truth");
    let t = &r.world.table;
    assert_eq!((t.input_count, t.output_count, t.done), (2, 2, 4));
    let rows: Vec<String> = (0..4).map(|i| format!("{}{}", t.cell(i, 0) as char, t.cell(i, 1) as char)).collect();
    assert_eq!(rows, ["00", "10", "10", "01"]);
    r.keys("k");
    same(&mut r, "map");
    r.press(Key::Esc);
    // Run it.
    r.keys("1");
    r.wait(300);
    same(&mut r, "running");
    let led = r.world.circuit.on_sheet(0).find(|(_, k)| k.kind == littlecircuit_engine::Kind::Led && k.y == 4).unwrap().0;
    let net = r.world.sim.pin_net(0, led, 0).unwrap();
    assert_eq!(r.world.sim.value(net).char(), b'1');
    // Save, change, undo, reload.
    r.ctrl('s');
    r.keys("half-1\n");
    let saved = r.data["HALF-1.LCT"].clone();
    assert!(!r.studio.modified(&r.world));
    r.go(16, 4);
    r.press(Key::Delete);
    assert!(r.studio.modified(&r.world));
    r.ctrl('o');
    r.keys("\n");
    assert!(matches!(r.studio.panel, Panel::Confirm(_)));
    r.keys("y");
    let mut c = Box::new(Circuit::new());
    load(&saved, &mut c).unwrap();
    assert!(c.comps == r.world.circuit.comps && c.wires == r.world.circuit.wires);
    same(&mut r, "reloaded");
    r.ctrl('q');
    assert!(r.studio.quit);
}

#[test]
fn every_sample_opens_runs_and_redraws_correctly() {
    let mut r = with_gallery();
    r.press(Key::Enter);
    for (i, (stem, _)) in sources().iter().enumerate() {
        r.ctrl('o');
        same(&mut r, "file list");
        let recent = r.studio.recent();
        (0..recent + i).for_each(|_| r.press(Key::Down));
        r.press(Key::Enter);
        if matches!(r.studio.panel, Panel::Confirm(_)) {
            r.keys("y");
        }
        assert!(r.studio.panel == Panel::Note, "{stem}: no description");
        for _ in 0..3 {
            same(&mut r, stem);
            r.ctrl('l');
        }
        r.press(Key::Esc);
        for k in "1~2~+~3~a~a~a~-~0~".chars() {
            if k == '~' { r.wait(120) } else { r.keys(&k.to_string()) }
            same(&mut r, stem);
        }
        assert!(r.world.sim.ready, "{stem}");
        for d in r.world.report.items() {
            use littlecircuit_engine::check::Class;
            assert!(d.code.class() == Class::Hint, "{stem}: {d:?}");
        }
    }
}

/// Random keys must never panic, leave stale pixels or break undo.
#[test]
fn random_keys() {
    let runs: u64 = std::env::var("RUNS").ok().and_then(|s| s.parse().ok()).unwrap_or(40);
    let keys = "pwrfmbsjlndecxvuyz+-0gtaoik?!.,[]\\12345 /hP<>";
    // A run that once left the title without its mark for changes.
    for seed in (0..runs).chain([1058]) {
        let mut r = with_gallery();
        r.writable = seed % 3 != 0;
        let list = sources();
        if seed % 2 == 0 {
            r.keys("\n");
            r.world.circuit = *compile(&list[seed as usize / 2 % list.len()].1).unwrap().circuit;
            r.studio.loaded(&mut r.world);
        }
        let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let mut next = |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 20) as usize % n
        };
        for step in 0..400 {
            let c = keys.as_bytes()[next(keys.len())] as char;
            match next(20) {
                0..8 => r.press([Key::Left, Key::Right, Key::Up, Key::Down][next(4)]),
                8 => r.press([Key::Home, Key::End, Key::PageUp, Key::PageDown][next(4)]),
                9 | 10 => r.press(Key::Enter),
                11 => r.press(Key::Esc),
                12 => r.press([Key::Tab, Key::Backspace, Key::Delete][next(3)]),
                13 => r.press(Key::F(next(7) as u8)),
                14 if next(3) == 0 => r.ctrl(['s', 'o', 'z', 'y', 'a', 'p', 't', 'l', 'r', 'e'][next(10)]),
                15 => r.wait(next(200) as u32),
                _ => r.press(Key::Char(c)),
            }
            if step % 4 == 0 {
                same(&mut r, &format!("seed {seed} step {step} key {c}"));
            }
            if r.studio.quit {
                break;
            }
        }
        // Whatever happened, the document can be written and read back.
        let mut c = Box::new(Circuit::new());
        // (Empty slots are not stored, so the second copy is the fixed point.)
        let file = encode(&r.world.circuit);
        load(&file, &mut c).unwrap();
        assert_eq!(c.used().count(), r.world.circuit.used().count());
        let again = encode(&c);
        load(&again, &mut c).unwrap();
        assert!(encode(&c) == again && again.len() == file.len(), "seed {seed}");
    }
}

#[test]
fn storage_errors_keep_the_circuit() {
    let mut r = start("HALFADD");
    r.writable = false;
    let before = encode(&r.world.circuit);
    r.ctrl('s');
    r.keys("x\n");
    assert_eq!(r.studio.message, Some(littlecircuit_studio::i18n::S::ReadOnly));
    same(&mut r, "read only");
    assert_eq!(encode(&r.world.circuit).len(), before.len());
    // A damaged file must not replace the circuit.
    r.writable = true;
    let mut bad = before.clone();
    bad[100] ^= 1;
    r.data.insert("BAD.LCT".into(), bad);
    r.ctrl('o');
    r.keys("\n");
    assert_eq!(r.studio.message, Some(littlecircuit_studio::i18n::S::BadFile));
    assert_eq!(r.world.circuit.used().count(), 6);
}

#[test]
fn stepping_probing_and_measuring() {
    let mut r = start("PWM");
    r.wait(4000);
    r.keys("aa");
    assert!(r.studio.wave == Wave::Full);
    r.press(Key::Down);
    r.press(Key::Down);
    let (a, wv) = (&r.world.analyzer, r.studio.wv);
    let (from, to) = a.span();
    let m = a.measure(2, from, to, wv.cursor);
    // Duty 4 of 16.
    assert_eq!((m.period, m.duty()), (Some(1600), Some(250)));
    same(&mut r, "analyzer");
    r.keys("a");
    // Pause, then one clock edge at a time.
    r.press(Key::F(5));
    assert!(!r.studio.running);
    let t = r.world.sim.now;
    r.keys(",");
    let t1 = r.world.sim.now;
    r.keys(",");
    assert_eq!(r.world.sim.now - t1, 50);
    assert!(t1 > t && t1 - t <= 50);
    // Removing and adding a probe.
    let on = |r: &Rig| (0..8).filter(|&c| r.world.analyzer.on(c)).count();
    assert_eq!(on(&r), 3);
    r.go(4, 4);
    r.keys("o");
    assert_eq!(on(&r), 4);
    r.keys("o");
    assert_eq!(on(&r), 3);
    r.keys("\\");
    assert_eq!(r.world.sim.now, 0);
}

#[test]
fn subcircuits_show_their_own_instance() {
    let mut r = start("ADDER4");
    // A=3 B=1: the carry leaves the first digit but not the second one.
    r.go(3, 7);
    r.keys("   ");
    r.go(3, 27);
    r.keys(" ");
    r.wait(400);
    let mut seen = vec![];
    for x in [25, 35, 45, 55] {
        let y = 4 + (x - 25) / 10 * 7 + 2;
        r.go(x as u8, y as u8);
        r.keys("i");
        assert_eq!(r.studio.sheet, 1);
        same(&mut r, "inside");
        let at = r.studio.instance.unwrap();
        let co = r.world.circuit.on_sheet(1).find(|(_, k)| k.label() == "CO").unwrap().0;
        seen.push(r.world.sim.value(r.world.sim.pin_net(at, co, 0).unwrap()).char() as char);
        r.keys("k");
        assert_eq!(r.studio.sheet, 0);
    }
    assert_eq!(seen, ['1', '1', '0', '0']);
}

#[test]
fn text_fits_in_every_language() {
    for lang in Lang::ALL {
        let mut r = start("HALFADD");
        r.studio.settings.lang = lang;
        // Every menu, panel and dialog is painted.
        for keys in ["\x1b", "p", "h", "?", "!", "t", "E", "n", "o"] {
            r.keys(keys);
            same(&mut r, keys);
            r.press(Key::Esc);
            r.press(Key::Esc);
        }
    }
}
