//! `set` and `unset` are about one value. They never take a whole thing out of a project, or leave something that names
//! what is not there any more, without saying so.

mod edit_help;

use edit_help::{Files, as_json, ask, ops, repository, run, said, work};
use mm_check::Checker;
use serde_json::{Value as Json, json};
use std::fs;
use std::path::PathBuf;

struct Work {
    checker: Checker,
    file: PathBuf,
}

/// Every top-level key of the format, each with something in it.
const ALL: &str = r#"format: 1
kind: project
name: all
description: One of each
libraries: { lib: core }
world: { start: "2026-06-01T10:00:00Z", seed: 1, origin: { latitude: 48deg, longitude: 11deg }, obstacles: { wall: { at: [1m, 0m, 0m], size: [1m, 1m, 1m], blocks_sky: true } } }
time: { mode: fast }
bodies:
  robot: { motion: fixed }
components:
  computer: { type: lib/linux-computer, body: robot, run: { programs: { nav: python3 nav.py } } }
  gps: { type: lib/gps-receiver, body: robot, settings: { accuracy: 2m }, ports: { uart: { baud: 9600 } } }
  bare: { type: lib/gps-receiver }
  wheel: { type: lib/can-motor-drive, count: 3, copies: { wheel3: { settings: { max_torque: 3Nm } } } }
links:
  gps_computer: { cable: lib/serial-cable, ports: [gps.uart, computer.uart0] }
  drive: { bus: lib/can-bus, ports: [computer.can0, wheel1.can, wheel3.can] }
flows:
  fix: { from: gps, to: computer }
accepted:
  - { rule: power, at: gps, reason: it is a drawing }
variants:
  slow: { gps.uart.baud: 4800 }
scenarios:
  day:
    duration: 10s
    events: [{ at: 1s, power_off: gps }, { at: 2s, power_off: wheel3 }]
    tests: { fine: { check: gps.has_fix, equals: true } }
tests:
  always: { check: gps.has_fix, equals: true }
"#;

fn on(kind: &str, path: &str) -> Json {
    json!({ "kind": kind, "path": path })
}

fn unset(on: Json, key: &[&str]) -> Json {
    json!({ "unset": { "on": on, "key": key } })
}

fn set(on: Json, key: &[&str], typed: &str) -> Json {
    json!({ "set": { "on": on, "key": key, "typed": typed } })
}

impl Work {
    fn new(name: &str, text: &str) -> Work {
        let folder = work(name);
        let file = folder.join("project.yaml");
        fs::write(&file, text).unwrap();
        let mut work = Work { checker: edit_help::checker(&folder), file };
        let view = work.view();
        assert_eq!(view["view"]["readable"], true, "{}", view["findings"]);
        work
    }

    fn view(&mut self) -> Json {
        as_json(&self.checker.view(&self.file).unwrap())
    }

    /// Nothing changes. Returns the refusal.
    fn refuses(&mut self, op: &Json, code: &str) -> Json {
        let before = Files::read(&self.file);
        let error = ask(&mut self.checker, &self.file, &ops(json!([op]))).expect_err(&op.to_string());
        assert_eq!(error["code"], code, "{op}: {error}");
        assert_eq!(Files::read(&self.file), before);
        error
    }

    fn does(&mut self, op: &Json) -> Json {
        ask(&mut self.checker, &self.file, &ops(json!([op]))).unwrap_or_else(|error| panic!("{op}: {error}"))
    }

    /// The names that `fits` or the checker call wrong now.
    fn errors(&mut self) -> Vec<String> {
        let view = self.view();
        view["findings"]["findings"].as_array().unwrap().iter().filter(|one| one["level"] == "error").map(|one| format!("{}: {}", one["rule"], one["text"])).collect()
    }
}

fn text(refusal: &Json) -> &str {
    refusal["text"].as_str().unwrap()
}

#[test]
fn unset_of_every_top_level_key() {
    let schema: Json = serde_json::from_str(&fs::read_to_string(repository().join("format/schema/project.schema.json")).unwrap()).unwrap();
    for key in schema["properties"].as_object().unwrap().keys() {
        let mut work = Work::new("whole-top", ALL);
        assert!(ALL.contains(&format!("\n{key}:")) || key == "format", "the test project has no {key}");
        let op = unset(on("project", ""), &[key]);
        match key.as_str() {
            // One value, and a group of values with fixed names.
            "description" | "time" => drop(work.does(&op)),
            "format" | "kind" | "name" | "libraries" | "world" => assert!(text(&work.refuses(&op, "cannot-set")).contains("must be there"), "{key}"),
            _ => assert!(text(&work.refuses(&op, "cannot-set")).contains("remove"), "{key}"),
        }
    }
}

#[test]
fn unset_never_takes_a_whole_thing() {
    let mut work = Work::new("whole-unset", ALL);
    let project = || on("project", "");
    let whole = [
        // The type is the last thing in it, and with more beside it.
        unset(on("part", "bare"), &["type"]),
        unset(on("part", "gps"), &["type"]),
        unset(on("link", "gps_computer"), &["cable"]),
        unset(on("link", "gps_computer"), &["ports"]),
        unset(on("link", "gps_computer"), &["type"]),
        unset(on("body", "robot"), &["motion"]),
        unset(project(), &["components", "gps"]),
        unset(project(), &["components", "bare", "type"]),
        unset(project(), &["links", "drive"]),
        unset(project(), &["links", "drive", "bus"]),
        unset(project(), &["bodies", "robot"]),
        unset(project(), &["bodies", "robot", "motion"]),
        unset(project(), &["flows", "fix"]),
        unset(project(), &["flows", "fix", "to"]),
        unset(project(), &["variants", "slow"]),
        unset(project(), &["variants", "slow", "gps.uart.baud"]),
        unset(project(), &["scenarios", "day"]),
        unset(project(), &["scenarios", "day", "duration"]),
        unset(project(), &["scenarios", "day", "events"]),
        unset(project(), &["scenarios", "day", "tests"]),
        unset(project(), &["scenarios", "day", "tests", "fine"]),
        unset(project(), &["tests", "always"]),
        unset(project(), &["tests", "always", "check"]),
        unset(project(), &["world", "obstacles"]),
        unset(project(), &["world", "obstacles", "wall"]),
        unset(on("part", "computer"), &["run", "programs"]),
        unset(on("part", "computer"), &["run", "programs", "nav"]),
        unset(on("part", "wheel"), &["copies"]),
    ];
    for op in whole {
        let refusal = work.refuses(&op, "cannot-set");
        assert!(text(&refusal).contains("remove"), "{op}: {refusal}");
    }
    // Values still go out, and what is empty then goes with them.
    let gone = |answer: Json| answer["gone"].as_array().unwrap().len();
    assert_eq!(gone(work.does(&unset(on("part", "gps"), &["settings", "accuracy"]))), 1);
    assert_eq!(gone(work.does(&unset(on("port", "gps.uart"), &["baud"]))), 1);
    assert_eq!(gone(work.does(&unset(on("part", "wheel3"), &["settings", "max_torque"]))), 1);
    work.does(&unset(on("part", "gps"), &["body"]));
    work.does(&unset(project(), &["world", "origin"]));
    let left = Files::read(&work.file).project;
    assert!(left.contains("  gps: { type: lib/gps-receiver }\n") && left.contains("count: 3 }"), "{left}");
}

/// The words of the review: at the command line, in the project of the guide.
#[test]
fn the_type_of_a_part() {
    let mut work = Work::new("whole-type", ALL);
    let gps = |type_: &str| set(on("part", "gps"), &["type"], type_);
    let refusal = work.refuses(&gps("lib/linux-computer"), "has-uses");
    let uses = refusal["uses"].as_array().unwrap();
    let line = |part: &str| ALL.lines().position(|line| line.contains(part)).unwrap() + 1;
    let has = |number: usize, words: &str| uses.iter().any(|one| one["line"] == number && one["text"].as_str().unwrap().contains(words) && one["goes"] == false);
    assert!(has(line("  gps_computer:"), "gps has no port 'uart'"), "{refusal}");
    assert!(has(line("  gps: {"), "has no setting 'accuracy'"), "{refusal}");
    assert!(has(line("  always:"), "gps.has_fix"), "{refusal}");
    assert!(has(line("  slow:"), "gps.uart.baud"), "{refusal}");
    assert!(text(&refusal).contains("Remove or change these first"), "{refusal}");
    // The same door by the long way.
    work.refuses(&set(on("project", ""), &["components", "gps", "type"], "lib/linux-computer"), "has-uses");

    let refusal = work.refuses(&gps("lib/serial-cable"), "no-such-thing");
    assert!(text(&refusal).contains("lib/serial-cable is a type of link, not of a part"), "{refusal}");
    assert!(text(&work.refuses(&gps("nolib/x"), "no-such-thing")).contains("there is no part type 'nolib/x'"));
    assert!(text(&work.refuses(&gps("lib/nothing"), "no-such-thing")).contains("there is no part type 'lib/nothing'"));
    work.refuses(&gps("unknown"), "cannot-set");
    work.refuses(&set(on("part", "wheel2"), &["type"], "lib/can-esc"), "one-copy");

    // A part that nothing names, and a type that has all that is named.
    work.does(&set(on("part", "bare"), &["type"], "lib/linux-computer"));
    work.does(&gps("lib/gps-receiver"));
    let before = work.errors();
    let text = Files::read(&work.file).project;
    assert!(text.contains("  bare: { type: lib/linux-computer }"), "{text}");
    assert!(before.iter().all(|error| !error.contains("bare")), "{before:?}");

    // At the command line: the places, and no word about an option that does not exist here.
    let output = run(work.file.parent().unwrap(), &["edit", ".", "set", "gps", "type", "lib/linux-computer"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(said(&output).contains("project.yaml:") && !said(&output).contains("--with-uses") && !said(&output).contains("(stays)"), "{}", said(&output));
}

#[test]
fn the_type_of_a_link() {
    let text_ = ALL.replace("ports: [gps.uart, computer.uart0] }", "ports: [gps.uart, computer.uart0], loss: 1% }");
    let mut work = Work::new("whole-link-type", &text_);
    // A CAN bus has no loss.
    let refusal = work.refuses(&set(on("link", "gps_computer"), &["type"], "lib/can-bus"), "has-uses");
    assert!(refusal["uses"].to_string().contains("loss"), "{refusal}");
    work.refuses(&set(on("link", "gps_computer"), &["type"], "lib/gps-receiver"), "no-such-thing");
    work.refuses(&set(on("link", "gps_computer"), &["type"], "lib/nothing"), "no-such-thing");
    // The key behind the word `type`, by its own name and by the long way.
    work.refuses(&set(on("link", "gps_computer"), &["cable"], "lib/gps-receiver"), "no-such-thing");
    work.refuses(&set(on("project", ""), &["links", "gps_computer", "cable"], "lib/gps-receiver"), "no-such-thing");
}

#[test]
fn another_count() {
    let mut work = Work::new("whole-count", &ALL.replace("  bare:", "  wheel5:"));
    let count = |n: &str| set(on("part", "wheel"), &["count"], n);
    let refusal = work.refuses(&count("5"), "name-taken");
    assert!(text(&refusal).contains("'wheel5' is in use, and one copy would get it"), "{refusal}");
    work.does(&count("4"));
    work.does(&count("3"));
    let refusal = work.refuses(&count("2"), "has-uses");
    let uses = refusal["uses"].as_array().unwrap();
    let words: Vec<&str> = uses.iter().map(|one| one["text"].as_str().unwrap()).collect();
    assert_eq!(words, ["wheel3 has values of its own", "the bus drive ends at wheel3.can", "event 2 of the scenario day: power_off wheel3"]);
    assert!(uses.iter().all(|one| one["goes"] == false) && text(&refusal).contains("Remove or change these first"), "{refusal}");
    work.refuses(&set(on("project", ""), &["components", "wheel", "count"], "2"), "has-uses");
    // Without a count there are no copies at all.
    assert_eq!(work.refuses(&unset(on("part", "wheel"), &["count"]), "has-uses")["uses"].as_array().unwrap().len(), 4);
    // The number is refused by its own rule, not by this one.
    work.refuses(&count("0"), "would-be-unreadable");
}

/// The eight pairs of the review that `check` calls an error. The edit is done, and the answer says it.
#[test]
fn a_link_with_a_mistake_brings_a_note() {
    let parts = ["linux-computer", "gps-receiver", "linux-computer", "battery", "bosch-bmp388", "ebyte-e22-400t22s", "ethernet-lidar"];
    let names = ["computer", "gps", "second", "battery", "bosch_bmp388", "ebyte_e22_400t22s", "ethernet_lidar"];
    let all: String = names.iter().zip(parts).map(|(name, type_)| format!("  {name}: {{ type: lib/{type_} }}\n")).collect();
    let head = "format: 1\nkind: project\nname: x\nlibraries: { lib: core }\nworld: { start: \"2026-06-01T10:00:00Z\", seed: 1 }\n";
    let mut work = Work::new("whole-mistakes", &format!("{head}components:\n{all}links: {{}}\n"));
    let first = Files::read(&work.file);
    let pairs = [
        ("battery.regulated", "ethernet_lidar.power", "battery.regulated gives 5V..5.2V, ethernet_lidar.power accepts 9V..27V"),
        ("battery.regulated", "bosch_bmp388.power", "accepts 1.65V..3.6V"),
        ("computer.uart1", "gps.uart", "baud must be the same everywhere"),
        ("gps.uart", "ebyte_e22_400t22s.uart", "must be the same everywhere"),
        ("gps.uart", "second.uart0", "baud must be the same everywhere"),
        ("computer.power", "ebyte_e22_400t22s.power", "needs exactly one source"),
        ("second.wlan0", "ebyte_e22_400t22s.antenna", "no common protocol"),
        ("gps.uart", "second.uart1", "baud must be the same everywhere"),
    ];
    for (a, b, words) in pairs {
        let answer = work.does(&json!({ "connect": { "ports": [on("port", a), on("port", b)] } }));
        let notes = answer["notes"].as_array().unwrap();
        let says = |note: &Json| note.as_str().is_some_and(|note| note.contains(words) && note.ends_with(". `mechmesh check` reports it"));
        assert!(notes.iter().any(says), "{a} {b}: {notes:?}");
        first.write(&work.file);
    }
    // A link that fits has nothing to say. Then one end moves to a port with another speed.
    let ports = json!([on("port", "computer.uart0"), on("port", "second.uart0")]);
    assert_eq!(work.does(&json!({ "connect": { "ports": ports, "name": "wire" } }))["notes"], json!([]));
    let answer = work.does(&json!({ "replug": { "link": on("link", "wire"), "from": on("port", "second.uart0"), "to": on("port", "gps.uart") } }));
    assert!(answer["notes"][0].as_str().is_some_and(|note| note.contains("baud must be the same") && note.ends_with("`mechmesh check` reports it")), "{answer}");
    first.write(&work.file);
    let output = run(work.file.parent().unwrap(), &["edit", ".", "connect", "battery.regulated", "ethernet_lidar.power"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(said(&output).contains("\n  Note: battery.regulated gives 5V..5.2V, ethernet_lidar.power accepts 9V..27V. `mechmesh check` reports it"), "{}", said(&output));
}
