//! `lctool gallery DIR` compiles the samples, `lctool shot NAME FILE [KEYS]`
//! takes a screenshot of one.
use littlecircuit_tools::gallery::{Bench, file_name, sources};
use littlecircuit_tools::plan::compile;
use littlecircuit_tools::rig::{Rig, encode, session};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map(String::as_str).unwrap_or("");
    match arg(0) {
        "gallery" => {
            std::fs::create_dir_all(arg(1)).unwrap();
            let mut failed = false;
            for (stem, text) in sources() {
                match compile(&text) {
                    Ok(plan) => {
                        let bytes = encode(&plan.circuit);
                        std::fs::write(format!("{}/{}.LCT", arg(1), file_name(&stem)), &bytes).unwrap();
                        let parts = plan.circuit.used().count();
                        let wires = plan.circuit.wires.iter().filter(|w| w.used()).count();
                        let r = Bench::new(plan).check();
                        failed |= r.is_err();
                        println!("{stem:16} {:5} bytes {parts:3} parts {wires:3} wires  {r:?}", bytes.len());
                    }
                    Err(e) => {
                        failed = true;
                        println!("{stem:16} {e}");
                    }
                }
            }
            std::process::exit(failed as i32);
        }
        "shot" => {
            let mut r = Rig::new();
            r.press(littlecircuit_studio::Key::Enter);
            let (_, text) = sources().into_iter().find(|(n, _)| n.contains(arg(1))).expect("sample");
            r.world.circuit = *compile(&text).unwrap().circuit;
            r.studio.loaded(&mut r.world);
            r.wait(1000);
            for c in arg(3).chars() {
                if c == '~' { r.wait(500) } else { r.keys(&c.to_string()) }
            }
            r.wait(100);
            std::fs::write(arg(2), r.png(2)).unwrap();
        }
        "reference" => {
            use littlecircuit_engine::{circuit::Circuit, kind::ALL};
            use littlecircuit_studio::i18n::{Lang, about};
            println!("| 部品 | 働き | 入力ピン | 出力ピン | ビット幅 | N の範囲 | 既定の遅延 |\n|---|---|---|---|---|---|---|");
            let c = Circuit::new();
            for kind in ALL {
                let k = kind.defaults();
                let pins = |out: bool| {
                    let list: Vec<_> = (0..c.pin_count(&k))
                        .map(|i| (c.pin(&k, i), i))
                        .filter(|(p, _)| p.out == out)
                        .map(|(p, i)| if p.width > 1 { format!("{}[{}]", c.pin_name(&k, i), p.width) } else { c.pin_name(&k, i).to_string() })
                        .collect();
                    if list.is_empty() { "—".to_string() } else { list.join(" ") }
                };
                let (lo, hi) = kind.n_range();
                println!(
                    "| {} | {} | {} | {} | {} | {} | {} |",
                    kind.name(),
                    about(kind, Lang::Ja),
                    pins(false),
                    pins(true),
                    if kind.has_width() { "1/4/8/16" } else { "—" },
                    if hi > 0 { format!("{lo}–{hi}") } else { "—".to_string() },
                    if kind.has_delay() { format!("{} ns", k.delay) } else { "—".to_string() }
                );
            }
        }
        // Events and evaluations up to a virtual time: with the time that the
        // ARM model reached in one second, its simulation rate.
        "rate" => {
            use littlecircuit_engine::{Kind, circuit::Circuit, format::load, sim::Sim};
            let mut c = Box::new(Circuit::new());
            load(&std::fs::read(arg(1)).unwrap(), &mut c).unwrap();
            for k in c.comps.iter_mut().filter(|k| k.kind == Kind::Switch && arg(3) == "on") {
                k.data = 1;
            }
            let mut sim = Box::new(Sim::new());
            littlecircuit_engine::check::check(&c, &mut sim, 0, &mut littlecircuit_engine::check::Report::new()).unwrap();
            sim.run(arg(2).parse().unwrap(), u32::MAX, &mut ());
            println!("{} ns: {} events, {} evaluations", sim.now, sim.stats.events, sim.stats.evaluations);
        }
        "sizes" => {
            use littlecircuit_engine::{Comp, analyzer::Analyzer, circuit::Circuit, sim::Sim};
            use std::mem::size_of;
            for (n, s) in [
                ("Comp", size_of::<Comp>()),
                ("Circuit", size_of::<Circuit>()),
                ("Sim", size_of::<Sim>()),
                ("Analyzer", size_of::<Analyzer>()),
                ("World", size_of::<littlecircuit_studio::World>()),
                ("Studio", size_of::<littlecircuit_studio::Studio>()),
                ("Strip", size_of::<littlecircuit_studio::Strip>()),
            ] {
                println!("{n} {s}");
            }
        }
        "verify" => {
            for file in &args[1..] {
                let mut c = Box::new(littlecircuit_engine::circuit::Circuit::new());
                let r = littlecircuit_engine::format::load(&std::fs::read(file).unwrap(), &mut c);
                assert!(r.is_ok(), "{file}: {r:?}");
            }
            println!("{} files are complete", args.len() - 1);
        }
        "stress" => {
            std::fs::create_dir_all(arg(1)).unwrap();
            for (name, c) in littlecircuit_tools::stress::all() {
                std::fs::write(format!("{}/{name}.LCT", arg(1)), encode(&c)).unwrap();
            }
        }
        "session" => {
            let dir = arg(2);
            std::fs::create_dir_all(dir).unwrap();
            let mut r = Rig::new();
            r.fill_gallery();
            session(&mut r, &std::fs::read_to_string(arg(1)).unwrap(), |r, name| {
                std::fs::write(format!("{dir}/{name}.png"), r.png(arg(3).parse().unwrap_or(1))).unwrap();
                let raw: Vec<u8> = r.panel.pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
                std::fs::write(format!("{dir}/{name}.raw"), raw).unwrap();
            });
        }
        // Raw RGB565 frames, 25 per second, of a session played by the application.
        "film" => {
            use std::io::Write;
            let mut out = std::io::BufWriter::new(std::io::stdout().lock());
            let mut r = Rig::new();
            r.fill_gallery();
            r.film = Some(Box::new(move |pixels| {
                let raw: Vec<u8> = pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
                out.write_all(&raw).unwrap();
            }));
            session(&mut r, &std::fs::read_to_string(arg(1)).unwrap(), |_, _| {});
            assert!(r.studio.quit, "the recording ends with Quit");
            eprintln!("{} ms", r.ms);
        }
        _ => eprintln!("usage: lctool gallery DIR | shot NAME FILE [KEYS] | reference | stress DIR | rate FILE NS [on] | sizes | verify FILES | session SCRIPT DIR [SCALE] | film SCRIPT"),
    }
}
