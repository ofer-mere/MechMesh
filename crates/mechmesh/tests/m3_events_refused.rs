//! Events of a scenario that cannot do what they say are refused, by `mechmesh check` and at the start of a run. Written before the checker does it.
//!
//! **The rules:**
//!
//! 1. An event that cuts or repairs a wire that is no link in a run, or pulls or puts in a plug on it, is refused. Such a wire is power wiring, or a wire
//!    for `pwm` or `analog` signals on which nobody runs. For power the sentence says that no power flows in a run, and that the parts are switched off
//!    by name with `power_off`. It is never called a fault in MechMesh, and never passed over in silence.
//! 2. An event with `set` and no `to` is refused, and so is an event with two verbs, also if one of them is half of a `set`. Neither may pass the check
//!    and then be missing in the run.
//!
//! What a program says is judged by [`judge`]. [`every_wrong_answer_is_seen`] gives it answers that are each wrong in one way.

mod engine_support;
mod run_support;

use engine_support::*;
use run_support::*;
use serde_json::json;
use std::path::PathBuf;

/// A sensor and a reader on a cable that runs. Beside it stand wires on which nothing runs: from a battery to both, and two between parts that are
/// left out of the run.
fn project(place: &Place, name: &str, events: &[&str]) -> PathBuf {
    place.write(&format!("{name}/parts/library.yaml"), "format: 1\nkind: library\nname: test/parts\nversion: 0.1.0\nlicense: Apache-2.0\nlibraries: { core: core }\n");
    place.write(
        &format!("{name}/parts/components/talker.yaml"),
        "format: 1
kind: component
id: talker
name: Talker
summary: A line sensor with a power socket, for a test
placeholder_values: true
ports:
  uart: { type: uart, level: 3.3V, baud: 9600, protocol: x-text-lines }
  supply: { type: power-dc, role: sink, voltage: [4V, 6V], current: 1A }
outputs: { bytes_received: { type: whole }, lines_received: { type: whole }, last_line: { type: text } }
default_way: model
ways: { model: { kind: model, behaviour: serial-stream, modelled: traffic, checked: not-checked } }
",
    );
    place.write(
        &format!("{name}/parts/components/servo.yaml"),
        "format: 1
kind: component
id: servo
name: Servo
summary: Signals in and out, for a test
placeholder_values: true
ports:
  pulse_in: { type: pwm, level: 3.3V, role: input }
  pulse_out: { type: pwm, level: 3.3V, role: output }
  volts_in: { type: analog, level: 3.3V, role: input }
  volts_out: { type: analog, level: 3.3V, role: output }
",
    );
    let events: String = events.iter().map(|event| format!("      - {{ {event} }}\n")).collect();
    place.write(
        &format!("{name}/project.yaml"),
        &format!(
            "{HEAD}libraries: {{ lib: core, mine: ./parts }}
components:
  sensor: {{ type: mine/talker }}
  reader: {{ type: mine/talker }}
  battery: {{ type: lib/battery, way: none }}
  board: {{ type: mine/servo, way: none }}
  wheel: {{ type: mine/servo, way: none }}
links:
  cable: {{ cable: lib/serial-cable, ports: [sensor.uart, reader.uart] }}
  feed: {{ bus: lib/power-wiring, ports: [battery.regulated, sensor.supply, reader.supply] }}
  pulses: {{ cable: lib/signal-wire, ports: [board.pulse_out, wheel.pulse_in] }}
  height: {{ cable: lib/signal-wire, ports: [wheel.volts_out, board.volts_in] }}
scenarios:
  s:
    duration: 2s
    events:
{events}"
        ),
    );
    place.0.join(name)
}

/// What the sentence must say beside the place of the event.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Needs {
    /// The wire, or what the event names; that no power flows; and what to write in its place.
    Power(&'static str),
    /// The wire, or what the event names.
    Wire(&'static str),
    Nothing,
}
use Needs::*;

/// Each alone in a scenario is refused.
const WIRES: [(&str, Needs); 17] = [
    ("at: 1s, cut: feed", Power("feed")),
    ("at: 1s, cut: feed, for: 500ms", Power("feed")),
    ("at: 1s, restore: feed", Power("feed")),
    ("at: 1s, unplug: battery.regulated", Power("feed")),
    ("at: 1s, unplug: reader.supply", Power("feed")),
    ("at: 1s, unplug: reader.supply, for: 500ms", Power("feed")),
    ("at: 1s, plug_in: reader.supply", Power("feed")),
    ("at: 0s, cut: feed", Power("feed")),
    ("at: 1s, cut: pulses", Wire("pulses")),
    ("at: 1s, cut: pulses, for: 500ms", Wire("pulses")),
    ("at: 1s, restore: pulses", Wire("pulses")),
    ("at: 1s, unplug: board.pulse_out", Wire("pulses")),
    ("at: 1s, unplug: wheel.pulse_in", Wire("pulses")),
    ("at: 1s, cut: height", Wire("height")),
    ("at: 1s, restore: height", Wire("height")),
    ("at: 1s, unplug: wheel.volts_out", Wire("height")),
    ("at: 1s, plug_in: board.volts_in", Wire("height")),
];

/// The verbs, each as it is right alone. Together any two of them are wrong.
const VERBS: [&str; 9] = [
    "set: cable.loss, to: 50%",
    "cut: cable",
    "restore: cable",
    "power_off: reader",
    "power_on: reader",
    "restart: reader",
    "unplug: reader.uart",
    "plug_in: reader.uart",
    "note: here",
];

const HALF: &str = "set: cable.loss";

/// Every wrong form of rule 2.
fn forms() -> Vec<String> {
    let mut all = vec![format!("at: 1s, {HALF}"), format!("at: 1s, {HALF}, for: 500ms"), format!("at: 1s, {HALF}, over: 500ms")];
    for (n, verb) in VERBS.iter().enumerate() {
        all.extend(VERBS[n + 1..].iter().map(|other| format!("at: 1s, {verb}, {other}")));
        if n > 0 {
            all.push(format!("at: 1s, {HALF}, {verb}"));
            // The same the other way round in the file
            all.push(format!("at: 1s, {verb}, {HALF}"));
        }
    }
    all
}

/// Is this the refusal of the event `number`, which stands as `event` in the file? `refused` is what the exit code or the code of the answer says.
fn judge(said: &str, refused: bool, number: usize, event: &str, needs: Needs) -> Result<(), String> {
    if !refused {
        return Err("it is not refused".into());
    }
    if said.contains("fault in MechMesh") {
        return Err("it blames MechMesh".into());
    }
    // The checker counts from 1, the schema from 0
    let places = [format!("scenarios.s.events[{number}]: "), format!("scenarios.s.events.{}: ", number - 1)];
    let of_the_event = |line: &str| places.iter().find_map(|place| Some(line.split_once(place)?.1.to_string()));
    let sentences: Vec<String> = said.lines().filter(|line| line.starts_with("error[")).filter_map(of_the_event).collect();
    if sentences.is_empty() {
        return Err("no error at the place of the event".into());
    }
    let all_in_one = |words: &[&str]| sentences.iter().any(|sentence| words.iter().all(|w| sentence.contains(w)));
    let named = |wire: &str, words: &[&str]| {
        let object = event.split(", ").nth(1).unwrap().split(": ").nth(1).unwrap();
        [wire, object].iter().any(|name| all_in_one(&[&[*name], words].concat()))
    };
    match needs {
        Power(wire) if !named(wire, &["no power flows in a run", "power_off"]) => Err(format!("no sentence says what is wrong with {wire} and what to do")),
        Wire(wire) if !named(wire, &[]) => Err(format!("no sentence names {wire}")),
        _ => Ok(()),
    }
}

/// Every wrong event, with what its sentence needs.
fn all_wrong() -> Vec<(String, Needs)> {
    WIRES.iter().map(|(event, needs)| (event.to_string(), *needs)).chain(forms().into_iter().map(|event| (event, Nothing))).collect()
}

fn no_complaints(wrong: &[String]) {
    assert!(wrong.is_empty(), "{} wrong answers:\n{}", wrong.len(), wrong.join("\n"));
}

// ---- the program -----------------------------------------------------------------------------------------------------------------------

/// The control of the projects: each verb alone, on things that are in the run, is right. So is the project with the wires and no event on them.
#[test]
fn what_is_right_passes_the_check() {
    let place = Place::new("m3-refused-right");
    for (n, verb) in VERBS.iter().enumerate() {
        let said = place.command("check").arg(project(&place, &n.to_string(), &[&format!("at: 1s, {verb}")])).arg("--core").arg(repository().join("library")).output().unwrap();
        assert_eq!(said.status.code(), Some(0), "{verb}: {}", words(&said));
    }
}

/// The wrong one is the second of three events, so that its place says something.
#[test]
#[ignore = "waits for the check of events that do nothing"]
fn the_check_refuses() {
    let place = Place::new("m3-refused-check");
    let mut wrong = vec![];
    for (n, (event, needs)) in all_wrong().into_iter().enumerate() {
        let project = project(&place, &n.to_string(), &["at: 100ms, note: before", &event, "at: 1900ms, note: after"]);
        let said = place.command("check").arg(&project).arg("--core").arg(repository().join("library")).output().unwrap();
        if let Err(why) = judge(&words(&said).replace("\r", ""), said.status.code() == Some(1), 2, &event, needs) {
            wrong.push(format!("{event}: {why}"));
        }
    }
    no_complaints(&wrong);
}

/// `mechmesh run` says the same and leaves no recording, and the app, which speaks to `mechmesh engine`, is told the same.
#[test]
#[ignore = "waits for the check of events that do nothing"]
fn a_run_does_not_start() {
    let place = Place::new("m3-refused-run");
    let mut wrong = vec![];
    for (n, (event, needs)) in all_wrong().into_iter().enumerate() {
        let project = project(&place, &n.to_string(), &[&event]);
        let out = place.0.join(format!("{n}-out"));
        let said = place.run(&project).arg("--out").arg(&out).output().unwrap();
        if let Err(why) = judge(&words(&said), said.status.code() == Some(2), 1, &event, needs) {
            wrong.push(format!("run, {event}: {why}"));
        }
        if out.exists() {
            wrong.push(format!("run, {event}: there is a folder with results"));
        }
        let mut client = Client::new(&place, &project);
        let answer = client.call(start("s", json!("max"), true, None));
        if let Err(why) = judge(answer["error"]["text"].as_str().unwrap_or_default(), answer["error"]["code"] == "cannot-run", 1, &event, needs) {
            wrong.push(format!("engine, {event}: {why}"));
        }
    }
    no_complaints(&wrong);
}

/// A hand may do what the file could say, so it may not do this either. The run goes on, and what is right is still taken.
#[test]
#[ignore = "waits for `act`, and for the check of events that do nothing"]
fn a_hand_is_refused_too() {
    let place = Place::new("m3-refused-hand");
    let mut client = Client::new(&place, &project(&place, "p", &["at: 100ms, note: before"]));
    client.ok(start("s", json!("max"), true, None));
    client.ok(json!({ "step": { "to_ns": 1_000_000_000u64 } }));
    for (event, name, is_power) in [
        (json!({ "cut": "feed" }), "feed", true),
        (json!({ "unplug": "reader.supply" }), "reader.supply", true),
        (json!({ "cut": "pulses" }), "pulses", false),
        (json!({ "unplug": "wheel.pulse_in" }), "wheel.pulse_in", false),
    ] {
        let answer = client.call(json!({ "act": event }));
        let text = answer["error"]["text"].as_str().unwrap_or_else(|| panic!("{event} was accepted: {answer}"));
        let wire = if is_power { "feed" } else { "pulses" };
        assert!((text.contains(name) || text.contains(wire)) && !text.contains("fault in MechMesh"), "{event}: {text}");
        assert!(!is_power || text.contains("no power flows in a run") && text.contains("power_off"), "{event}: {text}");
    }
    for event in [json!({ "set": "cable.loss" }), json!({ "set": "cable.loss", "cut": "cable" }), json!({ "cut": "cable", "power_off": "reader" })] {
        let answer = client.call(json!({ "act": event }));
        assert!(answer.get("error").is_some(), "{event} was accepted: {answer}");
    }
    client.ok(json!({ "act": { "cut": "cable" } }));
    client.ok(json!({ "resume": {} }));
    assert_eq!(client.ended()["verdict"], "passed");
}

// ---- the control -----------------------------------------------------------------------------------------------------------------------

/// Answers as a program could give them: right ones pass, and each wrong one is seen.
#[test]
fn every_wrong_answer_is_seen() {
    let (power, wire) = (("at: 1s, cut: feed", Power("feed")), ("at: 1s, unplug: wheel.pulse_in", Wire("pulses")));
    let form = ("at: 1s, set: cable.loss, cut: cable", Nothing);
    let at = "error[x] /p/project.yaml scenarios.s.events[2]:";
    let good = "no power flows in a run, so nothing would change. Switch the parts off by name, with power_off";
    for ((event, needs), said) in [
        (power, format!("{at} feed: {good}")),
        (wire, format!("{at} nobody runs on pulses")),
        (wire, format!("{at} nothing listens at wheel.pulse_in")),
        (form, "error[schema] /p/project.yaml:16: scenarios.s.events.1: 'to' is missing".to_string()),
    ] {
        assert_eq!(judge(&said, true, 2, event, needs), Ok(()), "{said}");
    }
    for (what, (event, needs), refused, said) in [
        ("it passes in silence", power, false, String::new()),
        ("it only warns", power, false, format!("warning[x] scenarios.s.events[2]: feed: {good}")),
        ("a warning, and another error", power, true, format!("warning[x] scenarios.s.events[2]: feed: {good}\nerror[x] feed: bad")),
        ("the run ends with a fault", power, true, format!("{at} feed: {good}\nthis is a fault in MechMesh")),
        ("the place of another event", power, true, format!("error[x] scenarios.s.events[1]: feed: {good}")),
        ("the place of another event, counted from 0", form, true, "error[x] scenarios.s.events.2: two verbs".to_string()),
        ("no wire", power, true, format!("{at} {good}")),
        ("not what to do", power, true, format!("{at} feed: no power flows in a run")),
        ("not why", power, true, format!("{at} feed: write power_off")),
        ("half of it in each of two sentences", power, true, format!("{at} feed: no power flows in a run\n{at} feed: write power_off")),
        ("another wire", wire, true, format!("{at} nobody runs on height")),
    ] {
        assert!(judge(&said, refused, 2, event, needs).is_err(), "{what}: not seen");
    }
}
