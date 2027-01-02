//! What this version cannot run is refused before anything starts, with the name of the thing. And what a system gets from its project.

use mm_check::{Checker, Places};
use mm_contract::{Line, Value};
use mm_session::{CannotStart, Lists, Prepared, Wishes, prepare};
use mm_types::{ExactDecimal, Time};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

const PROJECT: &str = "format: 1
kind: project
name: test
libraries: { lib: core, mine: ./parts }
world: { start: \"2026-06-01T10:00:00Z\", seed: 1 }
components:
  gps: { type: mine/sensor }
  reader: { type: mine/reader }
links:
  cable: { cable: mine/cable, ports: [gps.uart, reader.uart] }
scenarios: { s: { duration: 1s } }
";
const LIBRARY: &str = "format: 1
kind: library
name: test/parts
version: 0.1.0
license: Apache-2.0
libraries: { core: core }
behaviours: { later: { planned: true } }
";
const SENSOR: &str = "format: 1
kind: component
id: sensor
name: Sensor
summary: For a test
placeholder_values: true
based_on: core/line-sensor
";
const READER: &str = "format: 1
kind: component
id: reader
name: Reader
summary: For a test
placeholder_values: true
based_on: core/line-reader
";
const CABLE: &str = "format: 1
kind: link
id: cable
name: Cable
summary: For a test
placeholder_values: true
shape: cable
joins: [uart]
smallest_delay: 1us
ports_notice_cut: false
conditions: { delay: { help: later }, corrupt: { help: changed }, loss: { help: lost } }
default_way: model
ways: { model: { kind: model, behaviour: serial-wire, modelled: behaviour, checked: not-checked } }
";

/// A text that lives as long as the test, so that it can stand in a list.
macro_rules! text {
    ($($t:tt)*) => {{
        let text: &'static str = format!($($t)*).leak();
        text
    }};
}

/// The file, the text to look for (empty: the end of the file), and the text in its place.
type Change<'c> = (&'c str, &'c str, &'c str);

struct Folder(PathBuf);

impl Folder {
    /// The project above, after these changes.
    fn new(changes: &[Change]) -> Folder {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("refusals-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let mut files = vec![
            ("project.yaml", PROJECT.to_string()),
            ("parts/library.yaml", LIBRARY.into()),
            ("parts/components/sensor.yaml", SENSOR.into()),
            ("parts/components/reader.yaml", READER.into()),
            ("parts/links/cable.yaml", CABLE.into()),
        ];
        files.push(("parts/extra.py", "# A file for a model that needs one\n".into()));
        for (file, old, new) in changes {
            let Some((_, text)) = files.iter_mut().find(|(name, _)| name.ends_with(file)) else { panic!("{file}") };
            assert!(text.contains(old), "{file} does not hold {old:?}");
            *text = if old.is_empty() { format!("{text}{new}\n") } else { text.replacen(old, new, 1) };
        }
        for (file, text) in files {
            fs::create_dir_all(folder.join(file).parent().unwrap()).unwrap();
            fs::write(folder.join(file), text).unwrap();
        }
        Folder(folder)
    }

    fn prepare(&self, wishes: &Wishes) -> Result<Prepared, CannotStart> {
        let core = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../library"));
        prepare(&self.0, &mut Checker::new(Places { core, root: self.0.clone(), sources: None }), wishes, &Lists::default())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ready(changes: &[Change]) -> Prepared {
    Folder::new(changes).prepare(&Wishes::default()).unwrap_or_else(|e| match e {
        CannotStart::Findings(report) => panic!("{changes:?}: {:?}", report.errors().collect::<Vec<_>>()),
        e => panic!("{changes:?}: {e}"),
    })
}

/// The sentences of a refusal. The checker must have nothing against the project, or the test shows nothing about the session.
fn sentences(changes: &[Change], wishes: &Wishes) -> Vec<String> {
    match Folder::new(changes).prepare(wishes) {
        Err(CannotStart::NotYet(why)) => why,
        Err(CannotStart::Findings(report)) => panic!("{changes:?}: the checker refused it: {:?}", report.errors().collect::<Vec<_>>()),
        Err(e) => panic!("{changes:?}: {e}"),
        Ok(_) => panic!("{changes:?}: it was not refused"),
    }
}

/// The control for all others: without a change, the project can be run.
#[test]
fn the_project_itself_can_be_run() {
    let prepared = ready(&[]);
    assert_eq!(prepared.notes, [""; 0]);
    assert_eq!(prepared.system.parts.iter().map(|p| p.kind.as_str()).collect::<Vec<_>>(), ["test/parts/sensor", "test/parts/reader"]);
}

#[test]
fn what_cannot_be_run_yet() {
    let sensor = "gps: { type: mine/sensor";
    let cable = "ports: [gps.uart, reader.uart]";
    let ways = |extra: &str| format!("ways: {{ {extra} }}");
    let way = |kind: &str| ways(text!("other: {kind}")) + "\ndefault_way: other";
    let labels = "modelled: behaviour, checked: not-checked";
    let planned = way(text!("{{ kind: model, behaviour: later, {labels} }}"));
    let extra = way(text!("{{ kind: model, behaviour: serial-stream, code: extra.py, {labels} }}"));
    let replay = way("{ kind: replay, behaviour: later }");
    let many = "ports: { second: { type: uart, level: 3.3V, baud: 9600, protocols: [x-text-lines] } }\nmessages: { lines: { over: [uart, second], protocol: x-text-lines, sends: { line: settings.rate } } }";
    let request = "messages: { lines: { over: [uart], protocol: x-text-lines, sends: { line: on-request } } }";
    let change = request.replace("on-request", "on-change");
    let cases: Vec<(&str, Vec<Change>)> = vec![
        // The behaviour of a part, and of a link
        ("gps: the code of the behaviour \"later\" does not exist yet", vec![("sensor.yaml", "", &planned)]),
        ("cable: the code of the behaviour \"later\" does not exist yet", vec![("cable.yaml", "behaviour: serial-wire", "behaviour: later")]),
        ("gps: the way \"other\" is of the kind \"replay\"", vec![("sensor.yaml", "", &replay)]),
        ("gps: its model needs the extra file \"extra.py\"", vec![("sensor.yaml", "", &extra)]),
        (
            "a link cannot bring its own code",
            vec![("cable.yaml", "behaviour: serial-wire", "behaviour: own"), ("library.yaml", "planned: true }", "planned: true }, own: { launch: python3 p.py }")],
        ),
        // The scenario
        ("scenarios.s: the scenario has a script", vec![("project.yaml", "duration: 1s", "duration: 1s, script: events.py")]),
        ("the test t: it is a script", vec![("project.yaml", "", "tests: { t: { script: judge.py } }")]),
        ("several scenarios. Choose one with --scenario: s, long", vec![("project.yaml", "duration: 1s }", "duration: 1s }, long: { duration: 2s }")]),
        ("Say it with --for", vec![("project.yaml", "scenarios: { s: { duration: 1s } }", "")]),
        ("duration: a run can last at most 104 days", vec![("project.yaml", "duration: 1s", "duration: 2497h")]),
        // Time
        ("time.mode: the project asks for real time", vec![("project.yaml", "", "time: { mode: real }")]),
        // Links
        // Not here: the condition `corrupt`. The checker refuses it first (`c10-corrupt` and `c10-corrupt-by-an-event` in the tests of mm-check).
        ("cable: it has conditions for one direction (from)", vec![("project.yaml", cable, text!("{cable}, from: {{ gps.uart: {{ loss: 1% }} }}"))]),
        // Two speeds are an error for the checker, and a user can accept it
        (
            "its two ports are set differently",
            vec![
                ("project.yaml", sensor, text!("{sensor}, ports: {{ uart: {{ parity: even }} }}")),
                ("project.yaml", "", "accepted: [{ rule: must-match, at: cable, reason: for this test }]"),
            ],
        ),
        (
            "its two ports are set differently",
            vec![
                ("project.yaml", sensor, text!("{sensor}, ports: {{ uart: {{ baud: 19200 }} }}")),
                ("project.yaml", "", "accepted: [{ rule: must-match, at: cable, reason: for this test }]"),
            ],
        ),
        // Parts
        ("gps, message lines: it goes over several ports", vec![("sensor.yaml", "", many)]),
        ("gps, message lines: line is sent on-request", vec![("sensor.yaml", "", request)]),
        ("gps, message lines: line is sent on-change", vec![("sensor.yaml", "", &change)]),
        ("gps: it makes a hot start", vec![("project.yaml", sensor, text!("{sensor}, start: hot")), ("sensor.yaml", "", "starts: [cold, hot]")]),
    ];
    for (sentence, changes) in cases {
        let said = sentences(&changes, &Wishes::default());
        assert_eq!(said.len(), 1, "one thing is wrong, and one sentence says it: {said:?}");
        assert!(said[0].contains(sentence), "{sentence:?} is not in {said:?}");
    }
}

/// What the first milestone refused, and what runs since then.
#[test]
fn events_tests_and_power_can_be_run() {
    let sensor = "gps: { type: mine/sensor";
    let scenario = "duration: 1s, events: [{ at: 500ms, set: cable.loss, to: 10% }], tests: { own: { check: reader.lines_received, above: 1, must: at_end } }";
    let all = "tests: { shared: { check: cable.delivered, above: 1, must: at_end } }";
    let prepared = ready(&[("project.yaml", "duration: 1s", scenario), ("project.yaml", "", all), ("project.yaml", sensor, text!("{sensor}, powered: false"))]);
    assert_eq!((prepared.system.events.len(), prepared.tests.iter().map(|test| test.name.as_str()).collect::<Vec<_>>()), (1, vec!["shared", "own"]));
    assert_eq!(prepared.notes, [""; 0]);
}

/// A real example: its computers run programs of the user, and its robot drives. Every reason is told, each with the name of its thing.
#[test]
fn a_robot_with_computers() {
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut checker = Checker::new(Places { core: root.join("library"), root: root.clone(), sources: None });
    let Err(CannotStart::NotYet(said)) = prepare(&root.join("examples/ground-robot"), &mut checker, &Wishes::default(), &Lists::default()) else { panic!() };
    assert!(said.len() > 5 && said.iter().any(|s| s.ends_with(": it runs programs of the user. MechMesh cannot run this yet")), "{said:?}");
}

#[test]
fn everything_is_told_at_once() {
    // A real device needs real time, or the checker is against it
    let device = "ways: { other: { kind: real, host_ports: { uart: serial-device } } }\ndefault_way: other";
    let said = sentences(&[("sensor.yaml", "", device), ("project.yaml", "", "time: { mode: real }")], &Wishes::default());
    assert!(said.len() == 2 && said.iter().any(|s| s.contains("gps: the way \"other\" is of the kind \"real\"")), "{said:?}");
    let said = sentences(
        &[
            ("project.yaml", "", "time: { mode: real }"),
            ("project.yaml", "gps: { type: mine/sensor", "gps: { type: mine/sensor, start: hot"),
            ("sensor.yaml", "", "starts: [cold, hot]"),
        ],
        &Wishes::default(),
    );
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said.iter().all(|s| s.ends_with("MechMesh cannot run this yet")), "{said:?}");
}

#[test]
fn a_project_with_errors_is_not_run() {
    let folder = Folder::new(&[("project.yaml", "mine/sensor", "mine/nothing")]);
    let Err(CannotStart::Findings(report)) = folder.prepare(&Wishes::default()) else { panic!() };
    assert!(report.has_errors());
    // A link without a delay is an error for the checker already
    let folder = Folder::new(&[("cable.yaml", "smallest_delay: 1us", "smallest_delay: 0s")]);
    let Err(CannotStart::Findings(report)) = folder.prepare(&Wishes::default()) else { panic!() };
    assert!(report.errors().any(|e| e.rule == "zero-delay"));
    // And a serial speed above 1 Gbit/s
    let folder = Folder::new(&[("project.yaml", "gps: { type: mine/sensor", "gps: { type: mine/sensor, ports: { uart: { baud: 2Gbit/s } }")]);
    let Err(CannotStart::Findings(report)) = folder.prepare(&Wishes::default()) else { panic!() };
    assert!(report.errors().any(|e| e.message.contains("above the highest allowed value 1Gbit/s")));
    // A variant with an error, too: the user sees the finding with the name of the variant
    let folder = Folder::new(&[("project.yaml", "", "variants: { v: { gps.rate: 1MHz } }")]);
    assert!(matches!(folder.prepare(&Wishes::default()), Err(CannotStart::Findings(_))));
    assert!(matches!(folder.prepare(&Wishes { scenario: Some("x".into()), end: None }), Err(CannotStart::Findings(_))));
}

#[test]
fn the_wishes_of_the_user() {
    let two = [("project.yaml", "duration: 1s }", "duration: 1s }, long: { duration: 2s, expect_crash: [reader] }")];
    let wish = |scenario: Option<&str>, ns: Option<u64>| Wishes { scenario: scenario.map(String::from), end: ns.map(|ns| Time::new(ns).unwrap()) };
    let system = Folder::new(&two).prepare(&wish(Some("long"), None)).unwrap().system;
    assert_eq!((system.scenario.as_deref(), system.end.ns(), system.expect_crash.len()), (Some("long"), 2_000_000_000, 1));
    let system = Folder::new(&two).prepare(&wish(Some("s"), Some(5))).unwrap().system;
    assert_eq!((system.scenario.as_deref(), system.end.ns(), system.expect_crash.len()), (Some("s"), 5, 0));
    let none = [("project.yaml", "scenarios: { s: { duration: 1s } }", "")];
    let system = Folder::new(&none).prepare(&wish(None, Some(5))).unwrap().system;
    assert_eq!((system.scenario, system.end.ns()), (None, 5));
    assert!(sentences(&two, &wish(Some("short"), None))[0].contains("The project has: s, long"));
    // 104 days are allowed, and one nanosecond more is not
    assert!(Folder::new(&[]).prepare(&wish(None, Some(8_985_600_000_000_000))).is_ok());
    assert!(sentences(&[], &wish(None, Some(8_985_600_000_000_001)))[0].contains("104 days"));
}

fn part<'p>(prepared: &'p Prepared, name: &str) -> &'p mm_contract::PartSpec {
    prepared.system.parts.iter().find(|p| p.name == name).unwrap()
}

fn decimal(text: &str) -> Value {
    Value::Decimal(ExactDecimal::parse(text).unwrap())
}

/// Times in whole nanoseconds, shares from 0 to 1, everything else in its base unit, and nothing is rounded.
#[test]
fn values_have_the_form_of_the_contract() {
    let settings = "settings: { t: { type: time, default: 1.5ms }, r: { type: ratio, default: 5% }, small: { type: ratio, default: 1ppm }, v: { type: voltage, default: 3300mV }, f: { type: frequency, default: 1.5kHz }, w: { type: whole, default: -3 }, num: { type: number, default: 0.1 }, b: { type: switch, default: true }, c: { type: choice, choices: [left, right], default: right }, o: { type: length, optional: true } }";
    let cable = "ports: [gps.uart, reader.uart]";
    let prepared = ready(&[("reader.yaml", "", settings), ("project.yaml", cable, text!("{cable}, loss: 5%, delay: 2ms"))]);
    let settings = &part(&prepared, "reader").settings;
    let whole = |n: i64| Value::try_from(n).unwrap();
    for (name, value) in [
        ("t", whole(1_500_000)),
        ("r", decimal("0.05")),
        ("small", decimal("0.000001")),
        ("v", decimal("3.3")),
        ("f", decimal("1500")),
        ("w", whole(-3)),
        ("num", decimal("0.1")),
        ("b", Value::Switch(true)),
        ("c", Value::from("right")),
    ] {
        assert_eq!(settings.get(name), Some(&value), "{name}");
    }
    assert!(!settings.contains_key("o"), "an optional setting without a value is missing");
    let link = &prepared.system.links[0];
    assert_eq!((&link.conditions["loss"], &link.conditions["delay"], link.smallest_delay_ns.get()), (&decimal("0.05"), &whole(2_000_000), 1000));
    assert_eq!(link.behaviour, "serial-wire");
    let sends = &part(&prepared, "gps").messages["lines"].sends;
    assert_eq!(sends["line"], ExactDecimal::parse("2").unwrap());
}

/// The part's own value, then the one of the project, then the luck. The number for `gps` is 4470327418856133984, as in the test in `mm-types/src/luck.rs`.
#[test]
fn start_offsets() {
    let offset = |changes: &[Change]| part(&ready(changes), "gps").start_offset.ns();
    let gps = "gps: { type: mine/sensor";
    let by_luck = (4_470_327_418_856_133_984u128 * 10_000_000 / (1 << 64)) as u64;
    assert_eq!((offset(&[]), by_luck), (2_423_369, 2_423_369));
    let all = ("project.yaml", "", "time: { start_offset: 3ms }");
    assert_eq!(offset(&[all]), 3_000_000);
    let own = format!("{gps}, start_offset: 250us");
    assert_eq!(offset(&[all, ("project.yaml", gps, &own)]), 250_000);
    // Of several copies, one can have a value of its own
    let copies = "gps: { type: mine/sensor }\n  m: { type: mine/reader, count: 2, start_offset: 7ms, copies: { m2: { start_offset: 9ms } } }";
    let prepared = ready(&[("project.yaml", "gps: { type: mine/sensor }", copies)]);
    assert_eq!((part(&prepared, "m1").start_offset.ns(), part(&prepared, "m2").start_offset.ns()), (7_000_000, 9_000_000));
}

/// Exact rule 5.5: `max_chunk`, or the smaller one of 1 ms and half of the pause that ends a message.
#[test]
fn the_longest_piece_of_a_port() {
    let reader = "reader: { type: mine/reader";
    // Without the cable, or the speeds of its two ports would have to agree
    let piece = |ports: &str| {
        let prepared = ready(&[
            ("project.yaml", reader, text!("{reader}, ports: {{ uart: {{ {ports} }} }}")),
            ("project.yaml", "links:\n  cable: { cable: mine/cable, ports: [gps.uart, reader.uart] }\n", ""),
            ("reader.yaml", "", "ports: { uart: { protocols: [x-text-lines, modbus-rtu] } }"),
        ]);
        let Some(Line::Serial(line)) = &part(&prepared, "reader").ports["uart"].line else { panic!() };
        line.longest_piece_ns().get()
    };
    assert_eq!(piece("baud: 9600"), 1_000_000);
    assert_eq!(piece("max_chunk: 300us"), 300_000);
    assert_eq!(piece("message_pause: 500us"), 250_000);
    assert_eq!(piece("message_pause: 5s"), 1_000_000);
    // Modbus: 1.75 ms above 19200 bit/s, and 3.5 characters of 10 bits below: 1.8229 ms at 19200
    assert_eq!(piece("protocol: modbus-rtu, baud: 115200"), 875_000);
    assert_eq!(piece("protocol: modbus-rtu, baud: 19200"), 911_458);
    assert_eq!(piece("protocol: modbus-rtu, baud: 9600"), 1_000_000);
}

#[test]
fn what_is_not_simulated_is_told() {
    let gps = "gps: { type: mine/sensor";
    let notes = |changes: &[Change]| ready(changes).notes;
    let one = |changes: &[Change], word: &str| {
        let notes = notes(changes);
        assert!(notes.len() == 1 && notes[0].contains(word), "{word:?}: {notes:?}");
    };
    one(&[("project.yaml", "", "variants: { slow: { gps.rate: 1Hz } }")], "variants (slow). This run is the project without them");
    one(&[("project.yaml", "", "time: { mode: fast, pace: 2 }")], "the pace was not used");
    one(&[("project.yaml", gps, text!("{gps}, ports: {{ uart: {{ receive_buffer: 128B }} }}"))], "receive_buffer (128B) is not simulated yet");
    one(&[("project.yaml", gps, "box: { type: unknown, has_ports: { a: { type: uart, level: 3.3V, baud: 9600 } } }\n  gps: { type: mine/sensor")], "box has only ports");
    one(&[("project.yaml", gps, text!("{gps}, way: none"))], "gps is left out");
}

/// Every value that the format knows for a port that carries bytes either changes the run or is named in the notes. So a new word in the
/// vocabulary fails here until somebody decides about it.
#[test]
fn no_value_of_a_serial_port_is_ignored_without_a_word() {
    // What the cable uses, and the pause that sets the longest piece
    let used = ["baud", "data_bits", "max_chunk", "message_pause", "parity", "protocol", "stop_bits"];
    let vocabulary = Checker::new(Places { core: PathBuf::new(), root: PathBuf::new(), sources: None }).vocab;
    let mut walked = 0;
    for (kind, facts) in vocabulary.map("types").iter().filter(|(_, facts)| facts.text("class") == "bytes") {
        let settings = facts.strings("settings");
        if !settings.contains(&"baud") {
            // No link of this version carries it, so such a port refuses the run
            assert!(["other", "usb-serial"].contains(&kind.as_str()), "{kind}");
            continue;
        }
        let level = if settings.contains(&"level") { "level: 3.3V, " } else { "" };
        let part = |id: &str| {
            text!(
                "format: 1\nkind: component\nid: {id}\nname: X\nsummary: For a test\nplaceholder_values: true\nports: {{ uart: {{ type: {kind}, {level}baud: 9600, protocol: x-text-lines }} }}\ndefault_way: model\nways: {{ model: {{ kind: model, behaviour: serial-stream, modelled: traffic, checked: not-checked }} }}\n"
            )
        };
        let run = |a: &str, b: &str| {
            ready(&[
                ("sensor.yaml", SENSOR, part("sensor")),
                ("reader.yaml", READER, part("reader")),
                ("cable.yaml", "joins: [uart]", text!("joins: [{kind}]")),
                ("project.yaml", "mine/sensor", text!("mine/sensor, ports: {{ uart: {{ {a} }} }}")),
                ("project.yaml", "mine/reader", text!("mine/reader, ports: {{ uart: {{ {b} }} }}")),
            ])
            .notes
        };
        // What only the definition says is no news
        assert_eq!(run("baud: 9600", "baud: 9600"), [""; 0], "{kind}");
        for key in settings.into_iter().filter(|key| !used.contains(key)) {
            let (a, b) = match key {
                "flow_control" => ("rts-cts", "rts-cts"),
                "send_queue" | "receive_buffer" => ("16B", "16B"),
                "timeout" | "answer_delay" | "answer_spread" => ("5ms", "5ms"),
                "device" => ("/dev/ttyAMA0", "/dev/ttyAMA0"),
                "address" => ("7", "8"),
                "level" => ("5V", "5V"),
                "accepts_level" => ("[0V, 6V]", "[0V, 6V]"),
                "sends" => ("1kbit/s", "1kbit/s"),
                "terminator" => ("true", "true"),
                other => panic!("the format has a new value for {kind}: {other}. Does a run use it?"),
            };
            let notes = run(&format!("{key}: {a}"), &format!("{key}: {b}"));
            assert!(notes.len() == 2 && notes.iter().all(|n| n.contains(&format!("uart: {key} (")) && n.contains("not simulated yet")), "{kind}, {key}: {notes:?}");
            walked += 1;
        }
    }
    assert!(walked > 30, "{walked}");
}

#[test]
fn a_cable_that_is_said_to_be_whole() {
    let cable = "ports: [gps.uart, reader.uart]";
    let changes = |cut: &str| [("project.yaml", cable, text!("{cable}, cut: {cut}"))];
    assert_eq!(ready(&changes("false")).notes, [""; 0]);
    assert!(sentences(&changes("true"), &Wishes::default())[0].contains("cut"));
}
