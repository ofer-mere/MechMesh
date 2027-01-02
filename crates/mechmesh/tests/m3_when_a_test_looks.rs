//! When a test looks at the values of a run. Through `mechmesh test`, from outside, because only a whole run knows whether an instant was silent.
//!
//! **The rule,** ruled on 2 January 2027. A test looks at the end of an instant if at least one of these holds: a record was written in it; a part sent
//! something in it, also if the link writes its record later; it is a moment that somebody asked for (both ends of its own `during`, the corners of the paths, the
//! end); it is a whole multiple of 100 ms from the start of the run. Several reasons are one look. An instant in which a part only woke up is not looked at:
//! so a verdict rests only on what the recording holds and on fixed moments, and a part that does nothing changes no result.
//!
//! Each case has its numbers worked out by hand. They are checked in three ways: on the product (not built yet), on a small right run of this file and wrong
//! ones, of which each must be caught, and, today already, against the recordings that the engine writes of these projects.
#![cfg(target_os = "linux")]

mod run_support;

use run_support::*;
use serde_json::Value as Json;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const MS: u64 = 1_000_000;
const S: u64 = 1_000_000_000;

/// A part that wakes every millisecond and does nothing.
const SILENT: &str = "    part.every(1000, lambda: None)";
const NOTHING: &str = "    pass";

/// One project with one test. Its part `v` sets its output `a` to 1, its part `s` runs the code given here and has a cable to `r`, which listens.
struct Case {
    what: &'static str,
    /// What `v` does.
    shows: &'static str,
    /// What `s` does.
    does: &'static str,
    events: &'static str,
    test: &'static str,
    /// Another test of the same scenario, and the moments that it asks for.
    beside: (&'static str, &'static [u64]),
    long: u64,
    // ---- the same for the small run below
    /// Moments at which `s` wakes up, and nothing comes of it.
    wakes: fn() -> Vec<u64>,
    /// Instants with a record, but for that of the first value.
    records: &'static [u64],
    sends: &'static [u64],
    /// Instants in which `s` sends no bytes at all.
    empty: &'static [u64],
    during: (u64, u64),
    /// The first moment at which there is a value.
    from: u64,
    change: bool,
    at_end: bool,
    // ---- what must come out
    looks: u64,
}

const fn case(what: &'static str) -> Case {
    Case {
        what,
        shows: "    part.output('a', 1.0)",
        does: NOTHING,
        events: "",
        test: "{ check: v.a, equals: 1 }",
        beside: ("", &[]),
        long: S,
        wakes: Vec::new,
        records: &[],
        sends: &[],
        empty: &[],
        during: (0, S),
        from: 0,
        change: false,
        at_end: false,
        looks: 11,
    }
}

fn each_ms() -> Vec<u64> {
    (0..=1000).map(|ms| ms * MS).collect()
}

/// 100 ms apart from 0 to 1 s are 11 moments: 0 and 1 s are both in.
///
/// **One byte from 250 ms on.** At 9600 bit/s with 10 bits it is 1,041,666.67 ns long. So there are three more instants: the sending at 250 ms, the end of the
/// byte at 251,041,666 (the cable writes `tx`), and the arrival 1 us later at 251,042,666 (`rx`).
const CASES: [Case; 20] = [
    Case { does: SILENT, wakes: each_ms, ..case("a part that wakes each ms and does nothing") },
    case("the same without it"),
    Case { does: "    part.at(123456789, lambda: None)", wakes: || vec![123_456_789], ..case("it wakes once") },
    Case { does: SILENT, wakes: each_ms, events: "{ at: 250ms, note: x }", records: &[250 * MS], looks: 12, ..case("a record at 250 ms") },
    // 50, 100, 200 and 250 ms
    Case { does: SILENT, wakes: each_ms, test: "{ check: v.a, equals: 1, during: [50ms, 250ms] }", during: (50 * MS, 250 * MS), looks: 4, ..case("a part of the run") },
    Case {
        does: "    [part.at(at, lambda: part.note('x')) for at in (30000000, 250000000, 250000001)]",
        records: &[30 * MS, 250 * MS, 250 * MS + 1],
        test: "{ check: v.a, equals: 1, during: [50ms, 250ms] }",
        during: (50 * MS, 250 * MS),
        looks: 4,
        ..case("records outside of it, and one at its end")
    },
    Case { does: "    part.at(300 * mechmesh.MS, lambda: part.note('x'))", records: &[300 * MS], ..case("a record at a fixed moment: two reasons, one look") },
    Case {
        does: "    part.at(250 * mechmesh.MS, lambda: part.output('b', 7.0))",
        events: "{ at: 250ms, note: x }, { at: 250ms, note: z }",
        records: &[250 * MS],
        looks: 12,
        ..case("several records at one moment: one look")
    },
    Case {
        does: "    part.at(333333333, lambda: part.output('b', 7.0))",
        records: &[333_333_333],
        looks: 12,
        ..case("an output that the test does not look at: it is a record too")
    },
    Case {
        does: "    part.at(250 * mechmesh.MS, lambda: part.send('uart', b'x'))",
        records: &[251_041_666, 251_042_666],
        sends: &[250 * MS],
        looks: 14,
        ..case("one byte: sent, closed, arrived")
    },
    Case {
        does: "    part.at(250 * mechmesh.MS, lambda: part.send('uart', b'x'))",
        records: &[251_041_666, 251_042_666],
        sends: &[250 * MS],
        test: "{ check: v.a, equals: 1, during: [210ms, 251ms] }",
        during: (210 * MS, 251 * MS),
        looks: 3,
        ..case("only the sending is in the time of the test, and the cable has written nothing of it")
    },
    Case { does: "    part.at(250 * mechmesh.MS, lambda: part.send('uart', b''))", empty: &[250 * MS], ..case("nothing was sent: an empty write") },
    // 0 to 1 s, and the end
    Case { does: "    part.every(1000, lambda: None)", wakes: each_ms, long: 1050 * MS, during: (0, 1050 * MS), looks: 12, ..case("the end of the run is no multiple of 100 ms") },
    // 450, 500, 600, ... 1000 ms
    Case { shows: "    part.at(450 * mechmesh.MS, lambda: part.output('a', 1.0))", from: 450 * MS, looks: 7, ..case("no value before 450 ms: no look") },
    Case { does: SILENT, wakes: each_ms, test: "{ check: v.a, equals: 1, must: eventually }", ..case("eventually: it is looked at to the end") },
    Case { does: SILENT, wakes: each_ms, test: "{ check: v.a, equals: 1, must: at_end }", at_end: true, looks: 1, ..case("at the end: one look") },
    Case { does: SILENT, wakes: each_ms, test: "{ check: v.a, equals: 0, change: true, during: [0s, 1s] }", change: true, looks: 10, ..case("a change: the start is no look") },
    Case {
        does: SILENT,
        wakes: each_ms,
        test: "{ check: v.a, equals: 0, change: true, during: [50ms, 250ms] }",
        change: true,
        during: (50 * MS, 250 * MS),
        looks: 3,
        ..case("a change in a part of the run")
    },
    // Its ends are at 50 and 250 ms. Who adds a test must not see the numbers of another one move
    Case {
        does: SILENT,
        wakes: each_ms,
        beside: ("{ check: v.a, equals: 1, during: [50ms, 250ms] }", &[50 * MS, 250 * MS]),
        ..case("beside a test that begins and ends at other moments")
    },
    // 410 and 490 ms: no fixed moment between them
    Case {
        does: SILENT,
        wakes: each_ms,
        test: "{ check: v.a, equals: 1, during: [410ms, 490ms] }",
        during: (410 * MS, 490 * MS),
        looks: 2,
        ..case("shorter than 100 ms: its two ends")
    },
];

impl Case {
    /// All instants with a record.
    fn written(&self) -> BTreeSet<u64> {
        self.records.iter().copied().chain([self.from]).collect()
    }

    fn project(&self, place: &Place, name: &str, test: bool) -> PathBuf {
        let parts = [("v", self.shows), ("s", self.does), ("r", "    part.on_bytes('uart', lambda data: None)")];
        let test = if test {
            format!("    tests: {{ t: {}{} }}\n", self.test, if self.beside.0.is_empty() { String::new() } else { format!(", other: {}", self.beside.0) })
        } else {
            String::new()
        };
        let more = format!(
            "links: {{ wire: {{ cable: lib/serial-cable, ports: [s.uart, r.uart] }} }}\nscenarios:\n  x:\n    duration: {}ns\n{}{test}",
            self.long,
            if self.events.is_empty() { String::new() } else { format!("    events: [{}]\n", self.events) }
        );
        project(place, name, &parts, UART, "", &more)
    }
}

/// A project of parts in Python, each with the outputs `a` and `b`. The user has said yes to them.
fn project(place: &Place, name: &str, parts: &[(&str, &str)], port: &str, components: &str, more: &str) -> PathBuf {
    let of = |f: &dyn Fn(&str) -> String| parts.iter().map(|(part, _)| f(part)).collect::<String>();
    let mine = of(&|part| format!("  {part}: {{ type: mine/{part} }}\n"));
    place.write(&format!("{name}/project.yaml"), &format!("{HEAD}libraries: {{ lib: core, mine: ./parts }}\ncomponents:\n{mine}{components}{more}"));
    let behaviours = of(&|part| format!("  {part}: {{ launch: python3 behaviours/{part}.py }}\n"));
    place.write(&format!("{name}/parts/library.yaml"), &format!("format: 1\nkind: library\nname: test/parts\nversion: 0.1.0\nlicense: Apache-2.0\nbehaviours:\n{behaviours}"));
    for (part, code) in parts {
        place.write(
            &format!("{name}/parts/components/{part}.yaml"),
            &format!(
                "format: 1\nkind: component\nid: {part}\nname: {part}\nsummary: For a test\nplaceholder_values: true\nports: {{ {port} }}\n\
                 outputs: {{ a: {{ type: number }}, b: {{ type: number }} }}\ndefault_way: model\n\
                 ways: {{ model: {{ kind: model, behaviour: {part}, modelled: behaviour, checked: not-checked }} }}\n"
            ),
        );
        place.write(&format!("{name}/parts/behaviours/{part}.py"), &format!("import mechmesh\n\ndef build(part):\n{code}\n\nmechmesh.run(build)\n"));
    }
    let folder = place.0.join(name);
    let lines: Vec<String> = parts.iter().map(|(part, _)| format!("python3 behaviours/{part}.py")).collect();
    place.trust(&folder, &[(&folder.join("parts"), &lines.iter().map(String::as_str).collect::<Vec<_>>())]);
    folder
}

const UART: &str = "uart: { type: uart, level: 3.3V, baud: 9600 }";

/// See [`the_load_of_a_bus_that_is_silent_again`]. 3,333 frames, the last one at 2.9996 s. `silent`: what one more part does.
fn loaded_bus(place: &Place, name: &str, silent: &str) -> PathBuf {
    let sends = "    def one(k):\n        part.send_can('can', 1, bytes(8))\n        if k < 3332:\n            part.after(300 * mechmesh.US, lambda: one(k + 1))\n    part.at(2 * mechmesh.SECOND, lambda: one(0))";
    let parts = [("s", sends), ("r", "    part.on_can('can', lambda frame: None)"), ("p", silent)];
    let more = "links: { bus: { bus: lib/can-bus, ports: [s.can, r.can] } }\nscenarios: { x: { duration: 5s, tests: { t: { check: bus.load, at_most: 50% } } } }\n";
    project(place, name, &parts, "can: { type: can, bitrate: 500000, terminator: true }", "", more)
}

/// See [`a_body_that_moves_without_a_record`].
fn moving_body(place: &Place, name: &str, does: &str) -> PathBuf {
    place.write(&format!("{name}/path.csv"), "0,0,0,0,0,0,0\n0.33,0.33,0,0,0,0,0\n1,1,0,0,0,0,0\n");
    let more = "bodies: { cart: { motion: { by: legs } } }\nscenarios: { x: { duration: 1s, tests: { t: { check: bodies.cart.east, above: 350mm, must: eventually } } } }\n";
    let legs = "  legs: { type: lib/scripted-motion, run: { files: { path: ./path.csv } } }\n";
    project(place, name, &[("s", does)], UART, legs, more)
}

/// Five bytes a second over a cable, and a part without a link.
fn cable_to_break(place: &Place, name: &str, does: &str) -> PathBuf {
    let sends = "    part.every(5, lambda: part.send('uart', b'x'))";
    let parts = [("s", sends), ("r", "    part.on_bytes('uart', lambda data: None)"), ("p", does)];
    project(place, name, &parts, UART, "", "links: { wire: { cable: lib/serial-cable, ports: [s.uart, r.uart] } }\n")
}

/// The checker of today finds no mistake in the projects that it cannot run yet, nor in those of the cases with their tests in them.
#[test]
fn the_projects_are_right_files() {
    let place = Place::new("m3-looks-files");
    let mut all = vec![loaded_bus(&place, "bus", SILENT), moving_body(&place, "body", SILENT), cable_to_break(&place, "cable", SILENT)];
    all.extend(CASES.iter().enumerate().map(|(n, case)| case.project(&place, &format!("{n}"), true)));
    for project in all {
        let said = place.command("check").arg(&project).arg("--core").arg(repository().join("library")).output().unwrap();
        assert_eq!(said.status.code(), Some(0), "{}: {}", project.display(), words(&said));
    }
}

/// The instants of a recording in which something was written. The first line is about the run; what comes after the end of the run is no instant.
fn instants(out: &Path) -> BTreeSet<u64> {
    let all = records(out);
    all.iter().filter(|(kind, _)| !matches!(kind.as_str(), "run" | "test" | "end")).map(|(kind, r)| r["time_ns"].as_u64().unwrap_or_else(|| panic!("{kind}: {r}"))).collect()
}

/// Today already: the engine writes its records at the moments that the cases say, and at no other. Those with an event have to wait.
#[test]
fn the_records_are_where_the_cases_say() {
    let place = Place::new("m3-looks-records");
    for (n, case) in CASES.iter().enumerate() {
        if !case.events.is_empty() {
            continue;
        }
        let project = case.project(&place, &format!("{n}"), false);
        let seen = instants(&place.recorded(&project, &format!("{n}-out"), &[], 0));
        assert_eq!(seen, case.written(), "{}", case.what);
    }
}

/// The one scenario of this project, as `mechmesh test` left it: the lines of its tests, and its folder.
fn tested(place: &Place, project: &Path, out: &str, more: &[&str]) -> (Vec<Json>, PathBuf) {
    let out = place.0.join(out);
    let said = place.command("test").arg(project).arg("--core").arg(repository().join("library")).arg("--out").arg(&out).args(more).output().unwrap();
    let list: Json = serde_json::from_slice(&std::fs::read(out.join("tests.json")).unwrap_or_else(|_| panic!("{}", words(&said)))).unwrap();
    let scenarios = list["scenarios"].as_array().unwrap();
    assert_eq!(scenarios.len(), 1, "{list}");
    let folder = out.join(scenarios[0]["folder"].as_str().unwrap());
    (of_kind(&records(&folder), "test").cloned().collect(), folder)
}

#[test]
#[ignore = "waits for W8a"]
fn how_often_a_test_looks() {
    let place = Place::new("m3-looks-cases");
    let mut wrong = vec![];
    for (n, case) in CASES.iter().enumerate() {
        let (tests, folder) = tested(&place, &case.project(&place, &format!("{n}"), true), &format!("{n}-out"), &[]);
        let t = tests.iter().find(|t| t["name"] == "t").unwrap_or_else(|| panic!("{}: {tests:?}", case.what));
        if t["result"] != "passed" || t["looks"] != case.looks {
            wrong.push(format!("{}: {} looks wanted: {tests:?}", case.what, case.looks));
        }
        // No fixed moment shows in the recording
        assert_eq!(instants(&folder), case.written(), "{}", case.what);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A CAN bus that is busy for most of the second from 2 s to 3 s: each 0.3 ms one frame of 8 bytes at 500 kbit/s. It has 108 bits without the added ones, so
/// it takes at least 216 us, and the load is above 0.7. `load` is that of the last whole second: above 0.5 from 3 s on, and 0 again from 4 s on.
///
/// The bus is silent after 3 s, so no record is at 3 s: the fixed moment finds it. And a part that wakes at 3.5 s and does nothing changes no number.
#[test]
#[ignore = "waits for W8a"]
fn the_load_of_a_bus_that_is_silent_again() {
    let place = Place::new("m3-looks-load");
    let run = |name: &str, silent: &str| {
        let (tests, folder) = tested(&place, &loaded_bus(&place, name, silent), &format!("{name}-out"), &[]);
        assert!(!instants(&folder).iter().any(|at| *at >= 3 * S), "nothing happens from 3 s on");
        assert_eq!(tests.len(), 1);
        tests[0].clone()
    };
    let (without, with) = (run("without", NOTHING), run("with", "    part.at(3500 * mechmesh.MS, lambda: None)"));
    assert_eq!((&without["result"], without["first_ns"].as_u64()), (&Json::from("failed"), Some(3 * S)), "{without}");
    assert_eq!(with, without);
}

/// A body on a straight path of 1 m in 1 s, with a corner at 330 ms that changes nothing. It passes 0.35 m at 350 ms, and there is no record then: the test
/// finds it at the next fixed moment, 400 ms, whoever wakes in between. The corner is a look more.
#[test]
#[ignore = "waits for W8a"]
fn a_body_that_moves_without_a_record() {
    let place = Place::new("m3-looks-body");
    let run = |name: &str, does: &str| tested(&place, &moving_body(&place, name, does), &format!("{name}-out"), &[]).0.remove(0);
    let (without, with) = (run("without", NOTHING), run("with", SILENT));
    assert_eq!((&without["result"], without["first_ns"].as_u64(), without["looks"].as_u64()), (&Json::from("passed"), Some(400 * MS), Some(12)), "{without}");
    assert_eq!(with, without);
}

/// The scenario that breaks every link follows the same rule: a part that only wakes changes no line of its results.
#[test]
#[ignore = "waits for W8a"]
fn breaking_the_links_with_a_silent_part() {
    let place = Place::new("m3-looks-break");
    let run = |name: &str, does: &str| tested(&place, &cable_to_break(&place, name, does), &format!("{name}-out"), &["--break-links"]).0;
    let (without, with) = (run("without", NOTHING), run("with", SILENT));
    assert_eq!(without.iter().map(|t| (&t["name"], &t["result"])).collect::<Vec<_>>(), [(&Json::from("wire"), &Json::from("passed"))]);
    assert_eq!(with, without);
}

// ---- the controls ----------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    LooksAtEveryInstant,
    OnlyAtRecords,
    OnlyAtFixedMoments,
    ASendingIsNoReason,
    AnEmptyWriteIsASending,
    FixedMomentsFromTheStartOfTheTest,
    ForgetsTheEndOfTheRun,
    ForgetsTheEndsOfTheTest,
    EachReasonIsALook,
    CountsOutsideOfTheTest,
    CountsWithoutAValue,
    CountsTheStartOfAChange,
    AtEndCountsAll,
    EndsOfEveryTest,
}

/// How often a small run looks.
fn looks(case: &Case, wrong: Wrong) -> u64 {
    let (from, to) = case.during;
    let records = case.written();
    let first = match wrong {
        Wrong::FixedMomentsFromTheStartOfTheTest => from,
        _ => 0,
    };
    let fixed: BTreeSet<u64> = (0..).map(|k| first + k * 100 * MS).take_while(|at| *at <= case.long).collect();
    let end = (wrong != Wrong::ForgetsTheEndOfTheRun).then_some(case.long);
    let ends = (wrong != Wrong::ForgetsTheEndsOfTheTest).then_some([from, to]).into_iter().flatten();
    // The end of a test that lasts to the end of the run is that of the run
    let asked: BTreeSet<u64> = ends.filter(|at| *at != case.long).chain(end).collect();
    let asked: BTreeSet<u64> = asked.into_iter().chain(case.beside.1.iter().copied().filter(|_| wrong == Wrong::EndsOfEveryTest)).collect();
    let all: BTreeSet<u64> =
        (case.wakes)().into_iter().chain([&records, &fixed, &asked].into_iter().flatten().copied()).chain(case.sends.iter().chain(case.empty).copied()).collect();

    let mut count = 0;
    for at in all {
        let sent = case.sends.contains(&at) || wrong == Wrong::AnEmptyWriteIsASending && case.empty.contains(&at);
        let reasons = match wrong {
            Wrong::LooksAtEveryInstant => 1,
            Wrong::OnlyAtRecords => [records.contains(&at), sent, asked.contains(&at), false].iter().filter(|r| **r).count(),
            Wrong::OnlyAtFixedMoments => [asked.contains(&at), fixed.contains(&at)].iter().filter(|r| **r).count(),
            _ => [records.contains(&at), sent && wrong != Wrong::ASendingIsNoReason, asked.contains(&at), fixed.contains(&at)].iter().filter(|r| **r).count(),
        };
        let inside = from <= at && at <= to || wrong == Wrong::CountsOutsideOfTheTest;
        let value = at >= case.from || wrong == Wrong::CountsWithoutAValue;
        let start = case.change && at == from && wrong != Wrong::CountsTheStartOfAChange;
        let early = case.at_end && at != to && wrong != Wrong::AtEndCountsAll;
        if inside && value && !start && !early {
            count += if wrong == Wrong::EachReasonIsALook { reasons as u64 } else { u64::from(reasons > 0) };
        }
    }
    count
}

#[test]
fn a_right_run_looks_as_often_as_the_cases_say() {
    for case in &CASES {
        assert_eq!(looks(case, Wrong::Nothing), case.looks, "{}", case.what);
    }
}

#[test]
fn every_wrong_run_is_caught() {
    for (wrong, what) in [
        (Wrong::LooksAtEveryInstant, "a part that wakes each ms and does nothing"),
        (Wrong::LooksAtEveryInstant, "it wakes once"),
        (Wrong::OnlyAtRecords, "the same without it"),
        (Wrong::OnlyAtFixedMoments, "a record at 250 ms"),
        (Wrong::OnlyAtFixedMoments, "an output that the test does not look at: it is a record too"),
        (Wrong::ASendingIsNoReason, "one byte: sent, closed, arrived"),
        (Wrong::ASendingIsNoReason, "only the sending is in the time of the test, and the cable has written nothing of it"),
        (Wrong::AnEmptyWriteIsASending, "nothing was sent: an empty write"),
        (Wrong::FixedMomentsFromTheStartOfTheTest, "a part of the run"),
        (Wrong::ForgetsTheEndOfTheRun, "the end of the run is no multiple of 100 ms"),
        (Wrong::ForgetsTheEndsOfTheTest, "a part of the run"),
        (Wrong::ForgetsTheEndsOfTheTest, "shorter than 100 ms: its two ends"),
        (Wrong::EachReasonIsALook, "a record at a fixed moment: two reasons, one look"),
        (Wrong::CountsOutsideOfTheTest, "records outside of it, and one at its end"),
        (Wrong::CountsWithoutAValue, "no value before 450 ms: no look"),
        (Wrong::CountsTheStartOfAChange, "a change: the start is no look"),
        (Wrong::AtEndCountsAll, "at the end: one look"),
        (Wrong::EndsOfEveryTest, "beside a test that begins and ends at other moments"),
    ] {
        let case = CASES.iter().find(|c| c.what == what).unwrap();
        assert_ne!(looks(case, wrong), case.looks, "{wrong:?} was not caught by: {what}");
    }
}
