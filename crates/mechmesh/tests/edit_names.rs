//! `rename` and `remove` find every place that names a thing. The table of places here is this test's own, made from the
//! schemas, so that a place that the program forgets is noticed.

mod edit_help;

use edit_help::{Files, as_json, ask, ops, projects};
use mm_check::Checker;
use mm_types::Value;
use serde_json::{Value as Json, json};
use std::path::Path;

fn data(checker: &Checker, file: &Path) -> Value {
    let mut report = mm_check::Report::new();
    checker.read(file, &mut report).map_or_else(Value::new_map, |(data, _)| data)
}

/// Every key and every text of the data, with the keys above it. List items count as `*`.
fn texts(value: &Value, above: &[String], out: &mut Vec<(Vec<String>, String, bool)>) {
    match value {
        Value::Map(map) => {
            for (key, value) in map {
                out.push((above.to_vec(), key.clone(), true));
                texts(value, &[above, std::slice::from_ref(key)].concat(), out);
            }
        }
        Value::List(list) => list.iter().for_each(|value| texts(value, &[above, &["*".to_string()]].concat(), out)),
        Value::Text(text) => out.push((above.to_vec(), text.clone(), false)),
        _ => {}
    }
}

/// Which kind of thing the first word of this text names. `path` is worked out by the caller. `None`: no name of a thing.
/// A place that this table does not know is a mistake of the test or of the program.
fn kind_at(above: &[String], is_key: bool) -> Result<Option<&'static str>, String> {
    let words: Vec<&str> = above.iter().map(String::as_str).collect();
    Ok(match (&words[..], is_key) {
        ([], true) => None,
        (["components"], true) => Some("part"),
        (["links"], true) => Some("link"),
        (["bodies"], true) => Some("body"),
        (["components", _, "copies"], true) => Some("part"),
        (["components", _, "body"] | ["components", _, "copies", _, "body"] | ["bodies", _, "attached_to"], false) => Some("body"),
        (["components" | "bodies", _, "motion", "by"], false) => Some("part"),
        // It counts from inside the assembly.
        (["components", _, "set", ..] | ["components", _, "copies", _, "set", ..], _) => None,
        (["components" | "bodies", ..], _) => None,
        (["links", _, "ports", "*"] | ["links", _, "ports", _, "*"], false) => Some("part"),
        (["links", _, "from"], true) => Some("part"),
        (["links", ..], _) => None,
        (["flows", _, "from" | "to"] | ["flows", _, "over", "*"], false) => Some("path"),
        (["flows", ..], _) => None,
        (["variants", _], true) => Some("path"),
        (["variants", _, _, "by"], false) => Some("part"),
        (["variants", ..], _) => None,
        (["scenarios", _, "events", "*", "set" | "cut" | "restore" | "power_off" | "power_on" | "stop" | "start" | "restart" | "unplug" | "plug_in"], false) => Some("path"),
        (["scenarios", _, "expect_crash", "*"] | ["scenarios", _, "tests", _, "check"] | ["tests", _, "check"], false) => Some("path"),
        (["scenarios" | "tests", ..], _) => None,
        (["accepted", "*", "at"], false) => Some("place"),
        (["accepted", ..], _) => None,
        (["format" | "kind" | "name" | "description" | "libraries" | "world" | "time" | "notes" | "view", ..], _) => None,
        _ => return Err(format!("{above:?} is a place that this test does not know")),
    })
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Does this text name the thing `old` of this kind?
fn names_it(place: &str, text: &str, kind: &str, old: &str) -> bool {
    let word = |text: &str| text.split(|c| !is_word(c)).next().unwrap_or("").to_string();
    let body = text.strip_prefix("bodies.").map(word);
    match place {
        "part" | "link" | "body" => place == kind && word(text) == old,
        _ if body.is_some() => kind == "body" && body.as_deref() == Some(old),
        "path" => {
            // The second name is the sender of one direction: link.from.part.port.loss
            let sender = text.split_once(".from.").map(|(_, rest)| word(rest));
            kind != "body" && (word(text) == old || kind == "part" && sender.as_deref() == Some(old))
        }
        // A body has only its name as the place of a finding. Another thing with the name goes first, so this is not decided here.
        _ => kind != "body" && word(text) == old,
    }
}

fn places_of(checker: &Checker, file: &Path, kind: &str, old: &str) -> Vec<String> {
    let mut out = Vec::new();
    for file in [file.to_path_buf(), edit_help::layout_of(file)] {
        let mut all = Vec::new();
        texts(&data(checker, &file), &[], &mut all);
        for (above, text, is_key) in all {
            let place = kind_at(&above, is_key).unwrap();
            if place.is_some_and(|place| names_it(place, &text, kind, old)) {
                out.push(format!("{}: {text}", above.join(".")));
            }
        }
    }
    out
}

fn things(checker: &mut Checker, file: &Path) -> Vec<(&'static str, String, Vec<String>)> {
    let project = data(checker, file);
    let copies = |name: &str, part: &Value| (1..=part.get("count").and_then(Value::as_int).unwrap_or(0)).map(|n| format!("{name}{n}")).collect::<Vec<_>>();
    let mut out: Vec<_> = project.map("components").iter().map(|(name, part)| ("part", name.clone(), copies(name, part))).collect();
    out.extend(project.map("links").keys().map(|name| ("link", name.clone(), Vec::new())));
    out.extend(project.map("bodies").keys().map(|name| ("body", name.clone(), Vec::new())));
    out
}

/// The findings as texts, with every whole word `old` as `new`, in the order of the alphabet.
fn findings(checker: &mut Checker, file: &Path, words: &[(String, String)]) -> Vec<String> {
    let view = as_json(&checker.view(file).unwrap());
    let mut out: Vec<String> = view["findings"]["findings"]
        .as_array()
        .unwrap_or_else(|| panic!("{}", view["findings"]))
        .iter()
        .map(|item| {
            let mut item = item.clone();
            item.as_object_mut().unwrap().remove("line");
            let text = item.to_string();
            let mut words_of = String::new();
            let mut word = String::new();
            for c in text.chars().chain(['\n']) {
                if is_word(c) {
                    word.push(c);
                    continue;
                }
                words_of.push_str(words.iter().find(|(old, _)| *old == word).map_or(&word, |(_, new)| new));
                word.clear();
                words_of.push(c);
            }
            words_of
        })
        .collect();
    out.sort();
    out
}

#[test]
fn a_new_name_stands_everywhere() {
    let mut wrong = Vec::new();
    for project in projects("names-rename") {
        let mut checker = edit_help::checker(project.file.parent().unwrap());
        for (kind, name, copies) in things(&mut checker, &project.file) {
            let request = json!([{ "rename": { "on": { "kind": kind, "path": name }, "name": "zz_new" } }]);
            let mut words = vec![(name.clone(), "zz_new".to_string())];
            words.extend(copies.iter().map(|copy| (copy.clone(), format!("zz_new{}", &copy[name.len()..]))));
            let before = findings(&mut checker, &project.file, &words);
            let used = words.iter().map(|(old, _)| places_of(&checker, &project.file, kind, old).len()).sum::<usize>();
            match ask(&mut checker, &project.file, &ops(request)) {
                // The style of this place cannot be edited. The file is as before.
                Err(error) if error["code"] == "cannot-edit-here" => {}
                Err(error) => wrong.push(format!("{} {kind} {name}: {error}", project.name)),
                Ok(_) => {
                    for (old, _) in &words {
                        wrong.extend(places_of(&checker, &project.file, kind, old).into_iter().map(|place| format!("{} {kind} {name}: still there: {place}", project.name)));
                    }
                    let now: usize = words.iter().map(|(_, new)| places_of(&checker, &project.file, kind, new).len()).sum();
                    if now != used {
                        wrong.push(format!("{} {kind} {name}: {used} places had the name, {now} have the new one", project.name));
                    }
                    let after = findings(&mut checker, &project.file, &words);
                    // A body and a part may share a name. Then words of the other one in a finding say nothing.
                    let is_shared = things(&mut checker, &project.file).iter().any(|(_, other, _)| *other == name);
                    if before != after && !is_shared {
                        wrong.push(format!("{} {kind} {name}:\n  before {before:#?}\n  after {after:#?}", project.name));
                    }
                }
            }
            project.first.write(&project.file);
        }
    }
    assert!(wrong.is_empty(), "{} are wrong. The first ones:\n{}", wrong.len(), wrong.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn a_removed_name_stands_nowhere() {
    let mut wrong = Vec::new();
    for project in projects("names-remove") {
        let mut checker = edit_help::checker(project.file.parent().unwrap());
        for (kind, name, copies) in things(&mut checker, &project.file) {
            let remove = |with_uses: bool| ops(json!([{ "remove": { "things": [{ "kind": kind, "path": name }], "with_uses": with_uses } }]));
            let first = ask(&mut checker, &project.file, &remove(false));
            assert!(first.is_ok() || Files::read(&project.file) == project.first);
            project.first.write(&project.file);
            match (first, ask(&mut checker, &project.file, &remove(true))) {
                (_, Err(error)) if error["code"] == "cannot-edit-here" => {}
                (_, Err(error)) => wrong.push(format!("{} {kind} {name}: {error}", project.name)),
                (first, Ok(answer)) => {
                    for old in std::iter::once(&name).chain(&copies) {
                        wrong.extend(places_of(&checker, &project.file, kind, old).into_iter().map(|place| format!("{} {kind} {name}: still there: {place}", project.name)));
                    }
                    // What was listed before is what went.
                    let texts = |list: &Json| list.as_array().into_iter().flatten().map(|one| (one["line"].as_u64(), one["text"].to_string())).collect::<Vec<_>>();
                    let listed = first.as_ref().map_or_else(|error| texts(&error["uses"]), |_| Vec::new());
                    let gone = texts(&answer["gone"]);
                    if let Some(missing) = listed.iter().find(|one| !gone.contains(one)) {
                        wrong.push(format!("{} {kind} {name}: listed and not gone: {missing:?} in {gone:?}", project.name));
                    }
                }
            }
            project.first.write(&project.file);
        }
    }
    assert!(wrong.is_empty(), "{} are wrong. The first ones:\n{}", wrong.len(), wrong.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}

/// Everything that can name a thing, in one project. The examples do not have every place.
const EVERY_PLACE: &str = "\
format: 1
kind: project
name: every-place
libraries: { lib: core }
world: { start: \"2026-06-01T10:00:00Z\", seed: 1 }
bodies:
  base: { motion: fixed }
  thing: { motion: { by: thing }, joints: [j1, j2] }
  top: { attached_to: thing, at: [0m, 0m, 1m], motion: fixed }
components:
  computer: { type: lib/linux-computer, body: thing, at: [1m, 0m, 0m], run: { programs: { thing: echo thing } } }
  thing: { type: lib/wheeled-physics }
  wheel: { type: lib/can-motor-drive, count: 2, joint: j$(index), body: thing, settings: { node_id: $(index) }, copies: { wheel1: { body: thing } } }
  robot: { type: lib/field-robot, motion: { by: thing }, settings: { number: 1, code: ./agent }, set: { gps.accuracy: 4m } }
  gps: { type: lib/gps-receiver }
links:
  line: { cable: lib/serial-cable, ports: [gps.uart, computer.uart0], from: { gps.uart: { loss: 1% } } }
  can: { bus: lib/can-bus, ports: [computer.can0, wheel.can] }
flows:
  a: { from: gps, to: computer, over: [line] }
  b: { from: wheel1, to: computer, over: [can] }
accepted:
  - { rule: silent, at: gps, reason: The gps is quiet }
  - { rule: must-match, at: line, reason: Known }
variants:
  one: { line.from.gps.uart.loss: 2%, gps.uart.baud: 9600, bodies.thing.motion: { by: thing } }
  two: { robot/gps.accuracy: 5m, wheel1.max_torque: 1Nm }
scenarios:
  s:
    duration: 10s
    expect_crash: [computer.run.thing, gps]
    events:
      - { at: 1s, cut: line }
      - { at: 2s, power_off: gps }
      - { at: 3s, unplug: computer.uart0 }
      - { at: 4s, restart: wheel1 }
      - { at: 5s, note: The gps is off }
    tests:
      t: { check: bodies.thing.speed, below: 1m/s }
tests:
  up: { check: line.up, equals: true }
";

#[test]
fn every_place_that_the_format_has() {
    let folder = edit_help::work("names-every-place");
    let file = folder.join("project.yaml");
    let first = Files {
        project: EVERY_PLACE.to_string(),
        layout: Some("format: 1\nkind: layout\ncomponents:\n  wheel1: { at: [1, 2] }\n  gps: { at: [3, 4] }\nlinks:\n  can: { at: [5, 6] }\n".to_string()),
    };
    first.write(&file);
    let mut checker = edit_help::checker(&folder);
    let view = as_json(&checker.view(&file).unwrap());
    assert_eq!(view["view"]["readable"], true, "{}", view["findings"]);
    for (kind, name, copies) in things(&mut checker, &file) {
        let words: Vec<String> = std::iter::once(name.clone()).chain(copies).collect();
        let count = |checker: &Checker, words: &[String]| words.iter().map(|word| places_of(checker, &file, kind, word).len()).sum::<usize>();
        let used = count(&checker, &words);
        ask(&mut checker, &file, &ops(json!([{ "rename": { "on": { "kind": kind, "path": name }, "name": "zz_new" } }]))).unwrap();
        assert_eq!(count(&checker, &words), 0, "{kind} {name}\n{}", Files::read(&file).project);
        let new: Vec<String> = words.iter().map(|word| format!("zz_new{}", &word[name.len()..])).collect();
        assert_eq!(count(&checker, &new), used, "{kind} {name}");
        // What is no name of this thing.
        let text = Files::read(&file).project;
        assert!(text.contains("gps.accuracy: 4m") && text.contains("robot/gps.accuracy") | text.contains("zz_new/gps.accuracy"), "{text}");
        assert!(text.contains("reason: The gps is quiet") && text.contains("note: The gps is off") && text.contains("{ thing: echo thing }"), "{text}");
        first.write(&file);
        ask(&mut checker, &file, &ops(json!([{ "remove": { "things": [{ "kind": kind, "path": name }], "with_uses": true } }]))).unwrap();
        assert_eq!(count(&checker, &words), 0, "{kind} {name}\n{}", Files::read(&file).project);
        first.write(&file);
    }
}

/// The part `gps` of the project and the one inside each robot have nothing to do with each other.
#[test]
fn a_name_inside_an_assembly_stays() {
    let project = projects("names-inside").into_iter().find(|project| project.name.contains("team")).unwrap();
    let mut checker = edit_help::checker(project.file.parent().unwrap());
    ask(&mut checker, &project.file, &ops(json!([{ "add-part": { "type": "lib/gps-receiver", "name": "gps" } }]))).unwrap();
    let before = Files::read(&project.file).project;
    ask(&mut checker, &project.file, &ops(json!([{ "rename": { "on": { "kind": "part", "path": "gps" }, "name": "other" } }]))).unwrap();
    assert_eq!(Files::read(&project.file).project, before.replace("  gps: { type: lib/gps-receiver }", "  other: { type: lib/gps-receiver }"));
}
