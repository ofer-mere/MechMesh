//! Events that come while a run goes on: by hand, and from a script. Written before the session can do either.
//!
//! **The rule of both rows:** the same events written into the project file give an equal recording, byte by byte. Only two things may differ: the
//! `run` record, which holds the fingerprint of the project and its events, and the field `by` of an event.
//!
//! The sensor sends a line of 6 bytes at n · 0.5 s + 0.343711 ms; a byte takes 1.25 ms and arrives 1 us later (worked out in `m3_session_test.rs`).

mod engine_support;
mod run_support;

use engine_support::*;
use run_support::*;
use serde_json::{Value as Json, json};
use std::fs;
use std::path::{Path, PathBuf};

const MS: u64 = 1_000_000;

/// The delay changes at 4 s in the file, so that what is asked for by hand has something to clash with.
const IN_THE_FILE: &str = "      - { at: 4s, set: cable.delay, to: 2ms }\n";

/// 10 s with these events, and maybe more keys of the scenario.
fn project(place: &Place, name: &str, events: &str, more: &str) -> PathBuf {
    let port = "ports: { uart: { baud: 9600, parity: even, stop_bits: 2 } }";
    let events = if events.is_empty() { String::new() } else { format!("    events:\n{events}") };
    let text = format!(
        "{HEAD}libraries: {{ lib: core }}
components:
  sensor: {{ type: lib/line-sensor, {port} }}
  reader: {{ type: lib/line-reader, {port} }}
links: {{ cable: {{ cable: lib/serial-cable, ports: [sensor.uart, reader.uart] }} }}
scenarios:
  s:
    duration: 10s
{more}{events}"
    );
    place.write(&format!("{name}/project.yaml"), &text);
    place.0.join(name)
}

/// The recording without the two things that may differ.
fn what_counts(recording: &str) -> Result<String, String> {
    let (run, rest) = recording.split_once('\n').ok_or("an empty recording")?;
    if !run.starts_with("{\"run\":") {
        return Err(format!("the first record is not the run: {run}"));
    }
    let mut all = String::new();
    for line in rest.lines() {
        if line.starts_with("{\"asked\":") || line.starts_with("{\"event\":") {
            let found: Vec<&str> = ["hand", "script", "scenario"].into_iter().filter(|by| line.contains(&format!("\"by\":\"{by}\""))).collect();
            let [by] = found[..] else { return Err(format!("nobody asked for it: {line}")) };
            all += &line.replacen(&format!("\"by\":\"{by}\""), "\"by\":\"?\"", 1);
        } else {
            all += line;
        }
        all.push('\n');
    }
    Ok(all)
}

/// Says the first line that differs.
fn same(a: &str, b: &str) -> Result<(), String> {
    let (a, b) = (what_counts(a)?, what_counts(b)?);
    match a.lines().zip(b.lines()).find(|(a, b)| a != b) {
        Some((a, b)) => Err(format!("{a}\n{b}")),
        None if a.len() != b.len() => Err("one recording is longer".into()),
        None => Ok(()),
    }
}

fn text(out: &Path) -> String {
    String::from_utf8(bytes(out)).unwrap()
}

/// The line for `events` that does what this `asked` record tells: its words, and its moment in whole nanoseconds.
fn line_of(asked: &Json) -> String {
    let words: String = asked["written"].as_object().unwrap().iter().map(|(verb, what)| format!(", {verb}: {}", what.as_str().unwrap())).collect();
    format!("      - {{ at: {}ns{words} }}\n", asked["time_ns"])
}

fn asked_by(out: &Path, by: &str) -> Vec<Json> {
    of_kind(&records(out), "asked").filter(|a| a["by"] == by).cloned().collect()
}

/// Steps to the first instant after `ms`, does this, and gives the answer. The moment is the first one after the last finished instant.
fn act(client: &mut Client, ms: u64, event: Json) -> u64 {
    client.ok(json!({ "step": { "to_ns": ms * MS } }));
    let now = client.ok(json!({ "step": { "instant": true } }))["time_ns"].as_u64().unwrap();
    assert!(now > ms * MS, "{now}");
    let at = client.ok(json!({ "act": event }))["at_ns"].as_u64().unwrap();
    assert_eq!(at, now + 1);
    at
}

/// Refused with a sentence that names this.
fn refused(client: &mut Client, event: Json, names: &str) {
    let answer = client.call(json!({ "act": event }));
    let text = answer["error"]["text"].as_str().unwrap_or_else(|| panic!("{event} was accepted: {answer}"));
    assert!(text.contains(names), "{event}: {text}");
}

/// Row 15. The events cover a cut in the middle of a line, two clicks on one thing in one pause, `over`, and the power of a part.
#[test]
#[ignore = "waits for W8b"]
fn events_by_hand_can_be_pasted() {
    let place = Place::new("m3-hand");
    let mut client = Client::new(&place, &project(&place, "hand", IN_THE_FILE, ""));
    let out = place.0.join("by-hand");
    client.ok(start("s", json!("max"), true, Some(&out)));

    let cut = act(&mut client, 1001, json!({ "cut": "cable", "for": "600ms" }));
    let first = act(&mut client, 2499, json!({ "set": "cable.loss", "to": "50%" }));
    // The run is still paused at the same moment: the second click takes effect 1 ns after the first
    let second = client.ok(json!({ "act": { "set": "cable.loss", "to": "0%" } }))["at_ns"].as_u64().unwrap();
    assert_eq!(second, first + 1);
    let over = act(&mut client, 5499, json!({ "set": "cable.loss", "to": "100%", "over": "1s" }));
    let off = act(&mut client, 7999, json!({ "power_off": "sensor", "for": "1s" }));
    client.ok(json!({ "resume": {} }));
    assert_eq!(client.ended()["verdict"], "passed");

    let asked = asked_by(&out, "hand");
    assert_eq!(asked.iter().map(|a| a["time_ns"].as_u64().unwrap()).collect::<Vec<_>>(), [cut, first, second, over, off]);
    let lines: Vec<String> = report(&out)["by_hand"].as_array().unwrap().iter().map(|l| format!("      {}\n", l.as_str().unwrap())).collect();
    assert_eq!(lines.len(), 5, "{lines:?}");

    // The lines of the report, and the lines that anybody can make from the recording alone
    for (name, pasted) in [("report", lines.concat()), ("recording", asked.iter().map(line_of).collect())] {
        let project = project(&place, name, &format!("{IN_THE_FILE}{pasted}"), "");
        let again = place.recorded(&project, &format!("{name}-out"), &[], 0);
        same(&text(&out), &text(&again)).unwrap_or_else(|e| panic!("{name}:\n{pasted}{e}"));
    }
    // They did something
    let plain = place.recorded(&place.0.join("hand"), "plain", &[], 0);
    assert!(same(&text(&out), &text(&plain)).is_err());
    assert!(report(&plain)["by_hand"].as_array().unwrap().is_empty());
}

/// What the file could not say is refused with a sentence, and the run is as if nobody had asked.
#[test]
#[ignore = "waits for W8b"]
fn a_refused_event_changes_nothing() {
    let place = Place::new("m3-refused");
    let project = project(&place, "p", IN_THE_FILE, "");
    let mut client = Client::new(&place, &project);
    let out = place.0.join("out");
    client.ok(start("s", json!("max"), true, Some(&out)));
    client.ok(json!({ "step": { "to_ns": 1500 * MS } }));
    for (event, names) in [
        (json!({ "cut": "nobody" }), "nobody"),
        (json!({ "set": "cable.colour", "to": "red" }), "colour"),
        (json!({ "set": "cable.loss", "to": "much" }), "much"),
        (json!({ "set": "cable.loss", "to": "150%" }), "150"),
        // Until 5.5 s, and the file changes the same thing at 4 s
        (json!({ "set": "cable.delay", "to": "5ms", "for": "4s" }), "cable.delay"),
        (json!({ "cut": "cable", "at": "5s" }), "at"),
    ] {
        refused(&mut client, event, names);
    }
    client.ok(json!({ "resume": {} }));
    client.ended();
    assert!(client.call(json!({ "act": { "cut": "cable" } })).get("error").is_some(), "the run is over");
    let plain = place.recorded(&project, "plain", &[], 0);
    assert!(bytes(&out) == bytes(&plain));
}

// ---- the script ------------------------------------------------------------------------------------------------------------------------

const PLAY: &str = "import mechmesh.scenario as scenario


def play(run):
    run.at(\"2s\").cut(\"cable\", lasting=\"500ms\")
    run.when(\"reader.lines_received\", above=5).set(\"cable.delay\", \"10ms\")


scenario.run(play)
";

/// `body` in the function that a script has.
fn play(body: &str) -> String {
    format!("import mechmesh.scenario as scenario\n\n\ndef play(run):\n{body}\n\n\nscenario.run(play)\n")
}

/// A project with this script, and `top` at the end of its file. The user says yes to it as the app asks for it.
#[cfg(target_os = "linux")]
fn with_script(place: &Place, name: &str, code: &str, top: &str) -> PathBuf {
    let project = project(place, name, "", &format!("    script: play.py\n{top}"));
    place.write(&format!("{name}/play.py"), code);
    trusted(place, project, "play.py")
}

/// The user says yes to this project, after being told of `starts`.
#[cfg(target_os = "linux")]
fn trusted(place: &Place, project: PathBuf, starts: &str) -> PathBuf {
    let never = place.run(&project).arg("--out").arg(place.0.join("never")).output().unwrap();
    assert_eq!(never.status.code(), Some(2), "it is code of the project: {}", words(&never));
    let mut client = Client::new(place, &project);
    let trust = client.ok(json!({ "hello": { "version": 0 } }))["trust"].clone();
    assert!(trust["starts"].to_string().contains(starts), "the user is not told what would start: {trust}");
    client.ok(json!({ "trust": { "ask": trust["ask"] } }));
    client.close();
    project
}

/// The script. Line 4 begins at 2.000343711 s, inside the cut, and is lost. Lines 0 to 3, 5 and 6 arrive, so the sixth one is line 6: it begins at
/// 3.000343711 s and is complete 7.5 ms + 1 us later, at 3.007844711 s. The script is told of that instant, and what it asks for takes effect the reaction time of the project later: 1 ms, or what
/// `time.script_reaction` says (`System::script_reaction`). The cut has a moment of its own and was asked for before the first
/// instant, so it does not wait.
fn the_same_list(reaction: u64) -> String {
    format!("      - {{ at: 2s, cut: cable, for: 500ms }}\n      - {{ at: {}ns, set: cable.delay, to: 10ms }}\n", 3_007_844_711 + reaction)
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "waits for W8b"]
fn a_script_and_a_list_say_the_same() {
    let place = Place::new("m3-script");
    let script = with_script(&place, "script", PLAY, "");
    let out = place.recorded(&script, "script-out", &[], 0);
    let list = place.recorded(&project(&place, "list", &the_same_list(MS), ""), "list-out", &[], 0);
    same(&text(&out), &text(&list)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((asked_by(&out, "script").len(), asked_by(&list, "scenario").len()), (2, 2));
    // The shortest reaction that a project may ask for
    let quick = with_script(&place, "quick", PLAY, "time: { script_reaction: 1ns }\n");
    let quick = place.recorded(&quick, "quick-out", &[], 0);
    let list = place.recorded(&project(&place, "quick-list", &the_same_list(1), ""), "quick-list-out", &[], 0);
    same(&text(&quick), &text(&list)).unwrap_or_else(|e| panic!("{e}"));
    assert!(same(&text(&quick), &text(&out)).is_err());
    // Only what a person did is offered for the file
    assert!(report(&out)["by_hand"].as_array().unwrap().is_empty());
    // 12 equal runs, whatever the way they are run
    for (n, way) in WAYS.iter().chain(WAYS.iter()).enumerate() {
        assert!(bytes(&place.recorded(&script, &format!("again-{n}"), way, 0)) == bytes(&out), "run {n}: {way:?}");
    }
}

/// The control of the 12 equal runs: a script that looks at the clock of the PC gives runs that differ, and they are seen to differ.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "waits for W8b"]
fn a_script_with_the_clock_of_the_pc_is_seen() {
    let place = Place::new("m3-clock");
    let code = PLAY.replace("import", "import time\nimport").replace("\"2s\"", "f\"{10**9 + time.time_ns() % 10**9}ns\"");
    let script = with_script(&place, "clock", &code, "");
    let runs: Vec<Vec<u8>> = (0..3).map(|n| bytes(&place.recorded(&script, &format!("out-{n}"), &[], 0))).collect();
    assert!(runs[0] != runs[1] || runs[1] != runs[2]);
}

/// A script that breaks, and one whose event is refused and that does not catch it, fail the run. One that catches it goes on without the event.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "waits for W8b"]
fn a_script_that_fails() {
    let place = Place::new("m3-broken");
    let clash = "run.at(\"1s\").set(\"cable.loss\", \"50%\", lasting=\"2s\")";
    let second = "run.at(\"2s\").set(\"cable.loss\", \"0%\")";
    for (name, body, code) in [
        ("breaks", "    raise ValueError(\"no such thing\")".to_string(), 1),
        ("clashes", format!("    {clash}\n    {second}"), 1),
        ("nobody", "    run.at(\"1s\").cut(\"nobody\")".to_string(), 1),
        ("good", format!("    {clash}"), 0),
    ] {
        let script = with_script(&place, name, &play(&body), "");
        let out = place.recorded(&script, &format!("{name}-out"), &[], code);
        assert_eq!(report(&out)["verdict"], if code == 0 { "passed" } else { "failed" }, "{name}");
    }
}

/// `lasting=` stands at every call that can be undone, and it is the `for` of the file. Ruled on 27 December 2026: `.set`,
/// `.cut`, `.unplug` and `.power_off` all take it.
const LASTING: [(&str, &str); 4] = [
    ("run.at(\"1s\").set(\"cable.delay\", \"2ms\", lasting=\"500ms\")", "{ at: 1s, set: cable.delay, to: 2ms, for: 500ms }"),
    ("run.at(\"3s\").cut(\"cable\", lasting=\"500ms\")", "{ at: 3s, cut: cable, for: 500ms }"),
    ("run.at(\"5s\").unplug(\"reader.uart\", lasting=\"500ms\")", "{ at: 5s, unplug: reader.uart, for: 500ms }"),
    ("run.at(\"7s\").power_off(\"sensor\", lasting=\"500ms\")", "{ at: 7s, power_off: sensor, for: 500ms }"),
];

fn lasting_in_a_list() -> String {
    LASTING.iter().map(|(_, line)| format!("      - {line}\n")).collect()
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "waits for W8b"]
fn lasting_is_the_same_everywhere() {
    let place = Place::new("m3-lasting");
    let run = |body: String, name: &str| text(&place.recorded(&with_script(&place, name, &play(&body), ""), &format!("{name}-out"), &[], 0));
    let calls: String = LASTING.iter().map(|(call, _)| format!("    {call}\n")).collect();
    let script = run(calls.clone(), "script");
    let list = text(&place.recorded(&project(&place, "list", &lasting_in_a_list(), ""), "list-out", &[], 0));
    same(&script, &list).unwrap_or_else(|e| panic!("{e}"));
    // The controls: each of the four ends counts
    for (n, (call, _)) in LASTING.iter().enumerate() {
        let (without, _) = call.split_once(", lasting=").unwrap();
        let other = run(calls.replace(call, &format!("{without})")), &format!("without-{n}"));
        assert!(same(&other, &list).is_err(), "nobody sees that this ends: {call}");
    }
}

/// A part in Python with a setting that has no unit. It puts out what the setting becomes.
#[cfg(target_os = "linux")]
fn with_a_count(place: &Place, name: &str, scenario: &str) -> PathBuf {
    let code = "    part.output('a', 1.0)\n    part.on_change(lambda what, name, value: part.output('a', float(value)))";
    let project = place.untrusted_part(name, code, &format!("scenarios: {{ s: {{ duration: 2s, {scenario} }} }}"));
    let definition = project.join("parts/components/p.yaml");
    let words = fs::read_to_string(&definition).unwrap().replace("outputs:", "settings: { count: { type: whole, default: 1 }, pause: { type: time, default: 1s } }\noutputs:");
    fs::write(definition, words).unwrap();
    project
}

/// A bare number is for a value without a unit. For another one the script gets a sentence that names the thing, as for a text without a unit; if it does
/// not catch that, the run fails.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "waits for W8b"]
fn a_bare_number() {
    let place = Place::new("m3-bare");
    for (n, (key, to, code)) in [("count", "3", 0), ("pause", "\"3s\"", 0), ("pause", "3", 1), ("pause", "\"3\"", 1)].into_iter().enumerate() {
        let project = with_a_count(&place, &format!("{n}"), "script: play.py");
        place.write(&format!("{n}/play.py"), &play(&format!("    run.at(\"1s\").set(\"p.{key}\", {to})")));
        let project = trusted(&place, project, "play.py");
        let out = place.0.join(format!("{n}-out"));
        let said = place.run(&project).arg("--out").arg(&out).output().unwrap();
        assert_eq!(said.status.code(), Some(code), "{key} = {to}: {}", words(&said));
        assert_eq!(asked_by(&out, "script").len(), usize::from(code == 0), "{key} = {to}");
        if code == 1 {
            let told = words(&said) + &report(&out).to_string();
            assert!(told.contains(&format!("p.{key}")) && told.contains("unit"), "{key} = {to}: {told}");
        }
    }
}

// ---- what runs today -------------------------------------------------------------------------------------------------------------------

/// The checker of today finds no error in the projects of this file, with every line that is pasted into them.
#[test]
fn the_projects_are_right_files() {
    let place = Place::new("m3-events-files");
    let by_hand = [
        json!({ "time_ns": 1_001_594_711, "written": { "cut": "cable", "for": "600ms" } }),
        json!({ "time_ns": 2_500_000_001u64, "written": { "set": "cable.loss", "to": "50%" } }),
        json!({ "time_ns": 5_500_000_001u64, "written": { "set": "cable.loss", "to": "100%", "over": "1s" } }),
        json!({ "time_ns": 8_000_000_001u64, "written": { "power_off": "sensor", "for": "1s" } }),
    ];
    let pasted: String = by_hand.iter().map(line_of).collect();
    let check = |project: &Path| place.command("check").arg(project.join("project.yaml")).arg("--core").arg(repository().join("library")).output().unwrap();
    fs::create_dir_all(place.0.join("script")).unwrap();
    place.write("script/play.py", PLAY);
    for project in [
        project(&place, "lasting", &lasting_in_a_list(), ""),
        project(&place, "pasted", &format!("{IN_THE_FILE}{pasted}"), ""),
        project(&place, "list", &the_same_list(MS), ""),
        project(&place, "script", "", "    script: play.py\n"),
    ] {
        let said = check(&project);
        assert_eq!(said.status.code(), Some(0), "{}", words(&said));
    }
    // The control: what is refused by hand is refused in the file
    let clash = project(&place, "clash", &format!("{IN_THE_FILE}      - {{ at: 1500000001ns, set: cable.delay, to: 5ms, for: 4s }}\n"), "");
    assert_eq!(check(&clash).status.code(), Some(1));
}

/// The numbers of [`the_same_list`] on a run of today, without events: line 6 is complete at 3.007844711 s, and line 4 lies inside the cut.
#[test]
fn the_moment_of_the_script_is_right() {
    let place = Place::new("m3-moment");
    let records = records(&place.recorded(&project(&place, "p", "", ""), "out", &[], 0));
    // At 0 there is only the start value
    let complete: Vec<u64> =
        of_kind(&records, "part").filter(|p| p["outputs"].get("lines_received").is_some() && p["time_ns"] != 0).map(|p| p["time_ns"].as_u64().unwrap()).collect();
    assert_eq!((complete.len(), complete[6]), (20, 3_007_844_711));
    assert!((2_000_000_000..2_500_000_000).contains(&(complete[4] - 7_501_000)) && complete[4] < 2_500_000_000 && complete[5] - 7_501_000 > 2_500_000_000);
}

/// The comparison sees every other difference.
#[test]
fn a_difference_is_seen() {
    let recording = |run: &str, by: &str, ns: u64, number: u64, last: &str| {
        format!(
            "{{\"run\":{{\"x\":\"{run}\"}}}}\n{{\"asked\":{{\"time_ns\":{ns},\"by\":\"{by}\",\"number\":{number}}}}}\n{{\"event\":{{\"time_ns\":{ns},\"by\":\"{by}\",\"number\":{number}}}}}\n{{\"note\":{{\"by\":\"{last}\"}}}}\n"
        )
    };
    let hand = recording("a", "hand", 5, 0, "z");
    same(&hand, &recording("b", "scenario", 5, 0, "z")).unwrap();
    for (what, other) in [
        ("the event is applied at the time of the last wake", recording("a", "scenario", 4, 0, "z")),
        ("another number", recording("a", "scenario", 5, 1, "z")),
        ("`by` in another record", recording("a", "scenario", 5, 0, "hand")),
        ("nobody asked", recording("a", "generated", 5, 0, "z")),
        ("a record is missing at the end", hand.rsplit_once("{\"note\"").unwrap().0.to_string()),
        ("no `run` record", hand.split_once('\n').unwrap().1.to_string()),
        ("nothing", String::new()),
    ] {
        assert!(same(&hand, &other).is_err(), "not seen: {what}");
    }
    assert_eq!(line_of(&json!({ "time_ns": 5, "written": { "cut": "cable", "for": "2s" } })), "      - { at: 5ns, cut: cable, for: 2s }\n");
}
