//! The search for the slowest input: 200 made-up large projects and libraries inside the size limits.
//!
//! It takes minutes, so it runs only when somebody asks for it:
//! `cargo test --release -p mm-check --test work_worst_case -- --ignored --nocapture`.
//! `docs/checker/README.md` lists the five slowest. The inputs come from a written seed, so they are always the same.
//! A small round over all shapes runs in every test, so that the shapes themselves stay right.

use mm_check::{Checker, Places, Report, resolve};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

const SEED: u64 = 20_261_227;
const START: &str = "format: 1\nkind: project\nname: p\nlibraries: { core: core, own: ./lib }\nworld: { start: \"2026-06-01T10:00:00Z\", seed: 1 }\n";

/// Made-up numbers (xorshift). The same seed gives the same numbers.
struct Luck(u64);

impl Luck {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % limit.max(1)
    }

    /// Between half of the largest number and all of it.
    fn large(&mut self, most: usize) -> usize {
        most / 2 + self.below(most / 2 + 1)
    }
}

/// The files of one input: `project.yaml`, or `lib/library.yaml` with a definition or two.
#[derive(Default)]
struct Input {
    project: String,
    /// The path in the library, and the text.
    library: Vec<(String, String)>,
}

fn of_project(text: String) -> Input {
    Input { project: text, library: Vec::new() }
}

/// `prefix1.p, prefix2.p`, for a list of ports.
fn ports(prefix: &str, many: usize) -> String {
    (1..=many).map(|n| format!("{prefix}{n}.p")).collect::<Vec<_>>().join(", ")
}

/// So many parts, each with one port `p`.
fn parts(prefix: &str, many: usize, mut port: impl FnMut(usize) -> String) -> String {
    (1..=many).fold(String::new(), |mut out, n| {
        let _ = writeln!(out, "  {prefix}{n}: {{ type: unknown, has_ports: {{ p: {{ {} }} }} }}", port(n));
        out
    })
}

fn component(id: &str, rest: &str) -> (String, String) {
    let head = format!("format: 1\nkind: component\nid: {id}\nname: {id}\nsummary: made up\nplaceholder_values: true\n");
    (format!("components/{id}.yaml"), format!("{head}{rest}"))
}

/// So many copies of one part, as names that have a count: one name can have 1,000 copies.
fn counted(prefix: &str, many: usize, rest: &str) -> String {
    let counts = (0..many.div_ceil(1000)).map(|k| (k, 1000.min(many - k * 1000)));
    counts.fold(String::new(), |mut out, (k, count)| {
        let _ = writeln!(out, "  {prefix}{k}x: {{ count: {count}, {rest} }}");
        out
    })
}

/// The ports `p` of all these copies.
fn counted_ports(prefix: &str, many: usize) -> String {
    (0..many.div_ceil(1000)).map(|k| format!("{prefix}{k}x.p")).collect::<Vec<_>>().join(", ")
}

const WAY: &str = "default_way: model\nways: { model: { kind: model, behaviour: register-device, modelled: placeholder, checked: not-checked } }\n";

type Shape = (&'static str, fn(&mut Luck, usize) -> Input);

/// `size` is a share of the largest input, in percent.
const SHAPES: [Shape; 20] = [
    ("radios with many frequencies", |luck, size| {
        let many = luck.large(100 * size);
        let (steps, spread) = (1 + luck.below(5), many / (1 + luck.below(4)));
        let radios = parts("a", many, |n| format!("type: rf-antenna, protocol: x-a, bandwidth: 1kHz, frequency: {}kHz", 1 + n % spread.max(1) * steps));
        of_project(format!("components:\n{radios}links: {{ l: {{ air: core/radio-channel, ports: [{}] }} }}\n", ports("a", many)))
    }),
    ("radios with long lists of protocols", |luck, size| {
        // Only a definition can have a list, so each radio is a part of its own.
        let many = luck.large(10 * size);
        let spread = 1 + luck.below(500);
        let list = |n: usize| (0..15).map(|p| format!("x-{}", n * 7 % spread * 15 + p)).collect::<Vec<_>>().join(", ");
        let library = (1..=many).map(|n| component(&format!("radio{n}"), &format!("ports: {{ p: {{ type: rf-antenna, frequency: {n}kHz, protocols: [{}] }} }}\n{WAY}", list(n))));
        let project = (1..=many).fold("components:\n".to_string(), |text, n| text + &format!("  a{n}: {{ type: own/radio{n} }}\n"));
        Input { project: format!("{project}links: {{ l: {{ air: core/radio-channel, ports: [{}] }} }}\n", ports("a", many)), library: library.collect() }
    }),
    ("one wire with many supplies and loads", |luck, size| {
        let many = luck.large(50 * size);
        let few = 1 + luck.below(many);
        let from = parts("a", many, |n| format!("type: power-dc, role: source, voltage: [\"{}.1V\", 9000V], current: 90000A", n % few));
        let to = parts("b", many, |n| format!("type: power-dc, role: sink, voltage: [0V, \"9{n}V\"], power_draw: \"{n}.7W\""));
        of_project(format!("components:\n{from}{to}links: {{ l: {{ bus: core/power-wiring, ports: [{}, {}] }} }}\n", ports("a", many), ports("b", many)))
    }),
    ("clocks that are too fast", |luck, size| {
        let many = luck.large(50 * size);
        let few = 1 + luck.below(many);
        let from = parts("a", many, |n| format!("type: i2c, role: controller, level: 3.3V, clock: {}kHz", 1 + n % few));
        let to = parts("b", many, |n| format!("type: i2c, role: target, level: 3.3V, max_clock: {n}kHz"));
        of_project(format!("components:\n{from}{to}links: {{ l: {{ bus: core/i2c-bus, ports: [{}, {}] }} }}\n", ports("a", many), ports("b", many)))
    }),
    ("signal voltages that all differ", |luck, size| {
        let many = luck.large(100 * size);
        let few = 1 + luck.below(many);
        let all = parts("a", many, |n| format!("type: i2c, role: target, level: \"{}.1V\"", n % few));
        of_project(format!("components:\n{all}links: {{ l: {{ bus: core/i2c-bus, ports: [{}] }} }}\n", ports("a", many)))
    }),
    ("two kinds of CAN on many links", |luck, size| {
        let (many, links) = (luck.large(20 * size), 1 + luck.below(size));
        let a = counted("a", many, "type: unknown, has_ports: { p: { type: can } }");
        let b = counted("b", many, "type: unknown, has_ports: { p: { type: can-fd, data_bitrate: 2Mbit/s } }");
        let ends = format!("{}, {}", counted_ports("a", many), counted_ports("b", many));
        let mut text = format!("components:\n{a}{b}links:\n");
        (0..links).for_each(|n| {
            let _ = writeln!(text, "  l{n}: {{ bus: core/can-bus, ports: [{ends}] }}");
        });
        of_project(text)
    }),
    ("a tower of bodies", |luck, size| {
        let many = luck.large(320 * size);
        let mut text = "components: {}\nbodies:\n  b0: { motion: fixed }\n".to_string();
        (1..many).for_each(|n| {
            let _ = writeln!(text, "  b{n}: {{ motion: fixed, attached_to: b{} }}", n - 1);
        });
        of_project(text)
    }),
    ("a long row of cables, and data through all of them", |luck, size| {
        let many = luck.large(80 * size);
        let mut text = "components:\n".to_string();
        (0..=many).for_each(|n| {
            let _ = writeln!(text, "  a{n}: {{ type: unknown, has_ports: {{ p: {{ type: 100base-tx }}, q: {{ type: 100base-tx }} }} }}");
        });
        text += "links:\n";
        (0..many).for_each(|n| {
            let _ = writeln!(text, "  l{n}: {{ cable: core/ethernet-cable, ports: [a{n}.q, a{}.p] }}", n + 1);
        });
        text += &format!("flows: {{ f: {{ from: a0, to: a{many}, rate: 1Mbit/s, over: [{}] }} }}\n", (0..many).map(|n| format!("l{n}")).collect::<Vec<_>>().join(", "));
        of_project(text)
    }),
    ("many flows on a long row of cables", |luck, size| {
        let (many, flows) = (luck.large(50 * size), luck.large(50 * size));
        let mut text = "components:\n".to_string();
        (0..=many).for_each(|n| {
            let _ = writeln!(text, "  a{n}: {{ type: unknown, has_ports: {{ p: {{ type: 100base-tx }}, q: {{ type: 100base-tx }} }} }}");
        });
        text += "links:\n";
        (0..many).for_each(|n| {
            let _ = writeln!(text, "  l{n}: {{ cable: core/ethernet-cable, ports: [a{n}.q, a{}.p] }}", n + 1);
        });
        text += "flows:\n";
        (0..flows).for_each(|n| {
            let _ = writeln!(text, "  f{n}: {{ from: a{}, to: a{}, rate: 1Mbit/s, over: [l{}] }}", n % many, many - n % many, n % many);
        });
        of_project(text)
    }),
    ("the tests of the project in many scenarios", |luck, size| {
        let (scenarios, tests) = (luck.large(200 * size), luck.large(200 * size));
        let mut text = "components:\n  a: { type: unknown, has_ports: { p: { type: uart } } }\nscenarios:\n".to_string();
        (0..scenarios).for_each(|n| {
            let _ = writeln!(text, "  s{n}: {{ duration: 1s }}");
        });
        text += "tests:\n";
        (0..tests).for_each(|n| {
            let _ = writeln!(text, "  t{n}: {{ check: a.p.sent, above: {n} }}");
        });
        of_project(text)
    }),
    ("events that fight", |luck, size| {
        let events = luck.large(280 * size);
        let few = 1 + luck.below(events);
        let mut text = "components:\n  a: { type: unknown, has_ports: { p: { type: uart } } }\nscenarios:\n  s:\n    duration: 99999s\n    events:\n".to_string();
        (0..events).for_each(|n| {
            let _ = writeln!(text, "      - {{ at: {}s, power_off: a, for: 9s }}", n % few);
        });
        of_project(text)
    }),
    ("a system of the largest size", |luck, size| {
        let many = luck.large(900 * size);
        of_project(format!("components:\n{}", counted("a", many, "type: unknown, has_ports: { p: { type: uart, baud: 9600 }, q: { type: gpio, count: 5 } }")))
    }),
    ("a change for each copy", |luck, size| {
        let names = 1 + luck.large(60 * size / 100);
        let changes = luck.large(1000);
        let mut text = "components:\n".to_string();
        (0..names).for_each(|k| {
            let _ = writeln!(text, "  a{k}x:\n    type: unknown\n    count: 1000\n    has_ports: {{ p: {{ type: uart }} }}\n    copies:");
            (1..=changes).for_each(|n| {
                let _ = writeln!(text, "      a{k}x{n}: {{ start_offset: 1ms }}");
            });
        });
        of_project(text)
    }),
    ("many variants of a large system", |luck, size| {
        let (variants, many) = (luck.large(5 * size), luck.large(20 * size));
        let a = counted("a", many, "type: unknown, has_ports: { p: { type: can, bitrate: 500kbit/s } }");
        let mut text = format!("components:\n{a}links: {{ l: {{ bus: core/can-bus, ports: [{}] }} }}\nvariants:\n", counted_ports("a", many));
        (0..variants).for_each(|n| {
            let _ = writeln!(text, "  v{n}: {{ a0x{}.p.bitrate: 250kbit/s }}", 1 + n % many.min(1000));
        });
        of_project(text)
    }),
    ("one network with many addresses", |luck, size| {
        let many = luck.large(90 * size);
        let few = 1 + luck.below(many);
        let mut text = "components:\n".to_string();
        (0..many).for_each(|n| {
            let ip = n % few;
            let _ = writeln!(
                text,
                "  a{n}: {{ type: unknown, has_ports: {{ p: {{ type: 100base-tx, address: 10.{}.{}.{}/24 }}, q: {{ type: 100base-tx }} }} }}",
                ip >> 16,
                ip >> 8 & 255,
                ip & 255
            );
        });
        text += &counted("s", 9000, "type: own/switch");
        text += "links:\n";
        (0..many).for_each(|n| {
            let _ = writeln!(text, "  l{n}: {{ cable: core/ethernet-cable, ports: [a{n}.p, s{}x{}.p{}] }}", n / 8000 % 9, 1 + n / 8 % 1000, 1 + n % 8);
        });
        let switch = component("switch", &format!("ports: {{ p: {{ type: 100base-tx, count: 8 }} }}\none_network: [p]\n{WAY}"));
        Input { project: text, library: vec![switch] }
    }),
    ("findings that the project accepts", |luck, size| {
        let (many, entries) = (luck.large(100 * size), luck.large(300 * size));
        let mut text = format!("components:\n{}accepted:\n", counted("a", many, "type: unknown, has_ports: { p: { type: uart } }"));
        (0..entries).for_each(|n| {
            let _ = writeln!(text, "  - {{ rule: silent, at: a{}x{}, reason: known }}", n / 1000 % 60, 1 + n % 1000);
        });
        of_project(text)
    }),
    ("a part with many settings on one bus", |luck, size| {
        let (settings, copies) = (luck.large(100 * size), luck.large(20 * size));
        let mut text = "ports: { p: { type: can } }\nsettings:\n".to_string();
        (0..settings).for_each(|n| {
            let _ = writeln!(text, "  s{n}: {{ type: whole, default: {n}, must_differ_on: [any-can], help: h }}");
        });
        let project = format!("components:\n{}links: {{ l: {{ bus: core/can-bus, ports: [{}] }} }}\n", counted("a", copies, "type: own/drive"), counted_ports("a", copies));
        Input { project, library: vec![component("drive", &(text + WAY))] }
    }),
    ("one definition with many quotes", |luck, size| {
        let quotes = luck.large(100 * size);
        let line = (0..luck.large(8 * size)).map(|n| format!("{n}.5 V")).collect::<Vec<_>>().join(" and ");
        let line = &line[..line.len().min(4000)];
        let quotes = quotes.min(7_000_000 / (line.len() + 60));
        let mut text = "ports: { p: { type: uart } }\nsettings:\n".to_string();
        (0..quotes).for_each(|n| {
            let _ = writeln!(text, "  s{n}: {{ type: voltage, default: {n}V, help: h }}");
        });
        text += "sources:\n  sheet: { url: \"https://example.com/x\", file: x.txt, sha256: \"0000000000000000000000000000000000000000000000000000000000000000\", opened: \"2026-12-01\" }\nevidence:\n";
        (0..quotes).for_each(|n| {
            let _ = writeln!(text, "  - {{ for: settings.s{n}.default, source: sheet, line: 1, quote: \"{line}\" }}");
        });
        let (path, body) = component("part", &(text + WAY));
        Input { project: "components:\n  a: { type: own/part }\n".to_string(), library: vec![(path, body.replace("placeholder_values: true", "placeholder_values: false"))] }
    }),
    ("many definitions with many registers", |luck, size| {
        let (files, registers) = (1 + size / 5, luck.large(100 * size));
        let library = (0..files).map(|file| {
            let mut text =
                "ports: { p: { type: i2c, role: target } }\nregisters:\n  over: [p]\n  style: chip\n  byte_order: low-byte-first\n  reads: next\n  writes: pairs\n  map:\n"
                    .to_string();
            (0..registers).for_each(|n| {
                let _ = writeln!(text, "    r{n}: {{ address: {}, size: 4, access: read-write }}", n * 2);
            });
            component(&format!("chip{file}"), &(text + WAY))
        });
        Input { project: "components:\n  a: { type: own/chip0, count: 100 }\n".to_string(), library: library.collect() }
    }),
    ("robots of robots", |luck, size| {
        let (inner, outer) = (luck.large(9 * size), luck.large(4 * size));
        let head = |id: &str| format!("format: 1\nkind: assembly\nid: {id}\nname: {id}\nsummary: made up\nplaceholder_values: true\n");
        let arm = format!(
            "{}components:\n  m: {{ type: unknown, count: {inner}, has_ports: {{ p: {{ type: can }} }} }}\n  c: {{ type: unknown, has_ports: {{ p: {{ type: can }} }} }}\nlinks: {{ l: {{ bus: core/can-bus, ports: [m.p, c.p] }} }}\nports: {{ out: c.p }}\n",
            head("arm")
        );
        let project = format!("components:\n  r: {{ type: own/arm, count: {outer}, motion: fixed }}\nlinks: {{ all: {{ bus: core/can-bus, ports: [r.out] }} }}\n");
        Input { project, library: vec![("assemblies/arm.yaml".to_string(), arm)] }
    }),
];

struct Answer {
    /// By the clock on the wall. It grows when other programs use the PC too.
    seconds: f64,
    /// The time in which a processor worked for this check. Linux only.
    worked: Option<f64>,
    steps: u64,
    findings: usize,
    /// The errors that say that a file is no good input, or that a limit was met.
    stopped: Vec<String>,
}

/// The seconds that a processor has worked for this thread, as Linux counts them.
fn processor_time() -> Option<f64> {
    let text = fs::read_to_string("/proc/thread-self/schedstat").ok()?;
    Some(text.split_whitespace().next()?.parse::<f64>().ok()? / 1e9)
}

fn run(name: &str, input: &Input) -> Answer {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("work_worst_case").join(name);
    let _ = fs::remove_dir_all(&folder);
    for part in ["components", "links", "assemblies"] {
        fs::create_dir_all(folder.join("lib").join(part)).unwrap();
    }
    fs::write(folder.join("project.yaml"), format!("{START}{}", input.project)).unwrap();
    fs::write(folder.join("lib/library.yaml"), "format: 1\nkind: library\nname: t/own\nversion: 1.0.0\nlicense: Apache-2.0\nlibraries: { core: core }\n").unwrap();
    for (path, text) in &input.library {
        fs::write(folder.join("lib").join(path), text).unwrap();
    }
    let repository: PathBuf = resolve(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    let mut checker = Checker::new(Places { root: resolve(&folder), core: repository.join("library"), sources: None });
    let mut report = Report::new();
    let (start, worked) = (Instant::now(), processor_time());
    checker.check_file(&folder.join("project.yaml"), &mut report);
    let seconds = start.elapsed().as_secs_f64();
    let worked = processor_time().zip(worked).map(|(after, before)| after - before);
    let stopped = report
        .items()
        .iter()
        .filter(|item| ["yaml", "schema", "too-large", "based-on"].contains(&item.rule.as_str()))
        .take(3)
        .map(|item| item.to_string().chars().take(260).collect());
    let answer = Answer { seconds, worked, steps: checker.steps(), findings: report.items().len(), stopped: stopped.collect() };
    let _ = fs::remove_dir_all(&folder);
    answer
}

/// Small inputs of each shape: they are right files, so the search looks at the rules and not at a spelling mistake.
#[test]
fn every_shape_is_a_right_file() {
    let answers = SHAPES.iter().enumerate().map(|(n, (name, shape))| (name, run(&format!("small{n}"), &shape(&mut Luck(SEED), 1)).stopped));
    let wrong: Vec<_> = answers.filter(|(_, stopped)| !stopped.is_empty()).collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
#[ignore = "it takes minutes, and its result is a time"]
fn the_slowest_of_200_large_inputs() {
    let mut luck = Luck(SEED);
    let mut all = Vec::new();
    for round in 0..10 {
        for (name, shape) in &SHAPES {
            let size = 55 + 5 * round;
            let input = shape(&mut luck, size);
            let answer = run("large", &input);
            println!(
                "{:6.2} s  ({:6.2} s)  {:>11} steps  {:>7} findings  {name}, size {size}  {}",
                answer.worked.unwrap_or(answer.seconds),
                answer.seconds,
                answer.steps,
                answer.findings,
                answer.stopped.join(" | ")
            );
            assert!(
                !answer.stopped.iter().any(|line| line.starts_with("error[yaml]") || line.starts_with("error[schema]")),
                "{name}, size {size}: this input is outside the limits of a file"
            );
            all.push((answer.worked.unwrap_or(answer.seconds), *name, size, answer.steps));
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("\nTimes of a processor, and in brackets by the clock on the wall.");
    println!("The five slowest of {}:", all.len());
    for (seconds, name, size, steps) in all.iter().take(5) {
        println!("{seconds:6.2} s  {steps:>11} steps  {name}, size {size}");
    }
    assert_eq!(all.len(), 200);
    // On a quiet PC. With many other programs beside it, also the time of the processor grows.
    assert!(all[0].0 < 10.0, "the slowest needs {:.1} s", all[0].0);
}
