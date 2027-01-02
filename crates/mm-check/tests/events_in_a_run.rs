//! What a script or a person asks for while a run goes on is judged by the same function as a scenario.

use mm_check::events::Meant;
use mm_check::{Checker, Places};
use mm_contract::{By, Target, Verb, WrittenEvent};
use mm_types::Time;
use std::fs;
use std::path::Path;

const PROJECT: &str = "format: 1
kind: project
name: p
libraries: { lib: core }
world: { start: \"2026-06-01T10:00:00Z\", seed: 1 }
components:
  solo: { type: lib/axle, settings: { node: 1 } }
  bell: { type: lib/bell, count: 3 }
  crew: { type: lib/crew, count: 2 }
  walk: { type: lib/own-path, count: 3, settings: { route: ./path.csv } }
  here: { type: lib/board }
  there: { type: lib/board }
links:
  cord: { cable: lib/cord, ports: [here.e0, there.e0], delay: 1ms }
  serial: { cable: lib/pair, ports: [here.s0, there.s0] }
";

/// Asks each of these events. `name`: a folder for this test alone.
fn ask(name: &str, events: &[&[(&str, &str)]]) -> Vec<Result<Meant, Vec<String>>> {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("events_{name}"));
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("project.yaml"), PROJECT).unwrap();
    fs::write(folder.join("path.csv"), "0,0,0,0,0,0,0\n").unwrap();
    let mut checker = Checker::new(Places { root: folder.clone(), core: Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/m3/core"), sources: None });
    let checked = checker.system(&folder.join("project.yaml")).unwrap();
    assert!(checked.system.is_some(), "{:?}", checked.report);
    let reader = checker.events(&checked).expect("the project has no error");
    let written = |event: &&[(&str, &str)]| -> WrittenEvent { event.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect() };
    events.iter().map(|event| reader.read(&written(event), By::Script)).collect()
}

fn parts(meant: &Result<Meant, Vec<String>>) -> Vec<String> {
    let of = |verb: &Verb| match verb {
        Verb::PowerOff { part } | Verb::PowerOn { part } | Verb::Restart { part } | Verb::Set { on: Target::Setting { part, .. }, .. } => part.clone(),
        other => panic!("{other:?}"),
    };
    meant.as_ref().unwrap().asked.iter().map(|asked| of(&asked.verb)).collect()
}

#[test]
fn a_counted_name_means_all_copies() {
    let all = ask("copies", &[&[("power_off", "bell"), ("for", "2s")], &[("restart", "bell")], &[("power_off", "bell2")]]);
    assert_eq!(parts(&all[0]), ["bell1", "bell2", "bell3"]);
    assert_eq!(parts(&all[1]), ["bell1", "bell2", "bell3"]);
    assert_eq!(parts(&all[2]), ["bell2"]);
    for (asked, name) in all[0].as_ref().unwrap().asked.iter().zip(["bell1", "bell2", "bell3"]) {
        // As soon as possible, by the one who asked, and in words that name one copy only.
        assert_eq!((asked.at, asked.by, asked.lasts), (None, By::Script, Some(Time::new(2_000_000_000).unwrap())));
        assert_eq!(asked.written.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>(), ["for: 2s".to_string(), format!("power_off: {name}")]);
    }
}

/// The part that moves a body goes on when its assembly is switched off, and nobody can name it.
#[test]
fn the_world_goes_on() {
    let all = ask("world", &[&[("power_off", "walk2")], &[("power_off", "walk2/legs")], &[("restart", "crew1")]]);
    let meant = all[0].as_ref().unwrap();
    assert!(!parts(&all[0]).contains(&"walk2/legs".to_string()), "{meant:?}");
    assert!(meant.notices.iter().any(|notice| notice.contains("walk2/legs")), "{meant:?}");
    assert!(all[1].as_ref().unwrap_err()[0].contains("walk2/legs"), "{:?}", all[1]);
    assert!(parts(&all[2]).len() > 1 && parts(&all[2]).iter().all(|part| part.starts_with("crew1/")), "{:?}", all[2]);
}

#[test]
fn a_value_is_read_with_its_unit() {
    let all = ask("value", &[&[("set", "solo.limit"), ("to", "7deg/s"), ("over", "1s")], &[("set", "cord.delay"), ("to", "5ms")]]);
    assert_eq!(all[0].as_ref().unwrap().asked[0].over, Some(Time::new(1_000_000_000).unwrap()));
    assert!(
        matches!(&all[1].as_ref().unwrap().asked[..], [asked] if matches!(&asked.verb, Verb::Set { on: Target::Link { link, key, from: None }, .. } if link == "cord" && key == "delay")),
        "{:?}",
        all[1]
    );
}

/// `for` undoes a change after a time. The project schema allows it with `set`, `cut`, `power_off` and `unplug` alone, and what is asked in a run
/// is judged the same way.
#[test]
fn for_belongs_to_what_can_be_undone() {
    let events: [&[(&str, &str)]; 14] = [
        &[("restore", "cord")],
        &[("restore", "cord"), ("for", "1s")],
        &[("power_on", "solo")],
        &[("power_on", "solo"), ("for", "1s")],
        &[("plug_in", "here.e0")],
        &[("plug_in", "here.e0"), ("for", "1s")],
        &[("stop", "here.run.app"), ("for", "1s")],
        &[("start", "here.run.app"), ("for", "1s")],
        &[("restart", "solo"), ("for", "1s")],
        &[("note", "now"), ("for", "1s")],
        &[("set", "cord.delay"), ("to", "5ms"), ("for", "1s")],
        &[("cut", "cord"), ("for", "1s")],
        &[("power_off", "solo"), ("for", "1s")],
        &[("unplug", "here.e0"), ("for", "1s")],
    ];
    let answers = ask("undone", &events);
    // Without `for` each of the three is done
    for number in [0, 2, 4, 10, 11, 12, 13] {
        assert!(answers[number].is_ok(), "{:?}: {:?}", events[number], answers[number]);
    }
    for number in [1, 3, 5, 6, 7, 8, 9] {
        let refused = format!("'for' has no meaning with '{}'", events[number][0].0);
        assert_eq!(answers[number].as_ref().err(), Some(&vec![refused]), "{:?}", events[number]);
    }
}

/// An event that is undone in the instant in which it happens does nothing. Ruled on 2 January 2027: refused, also when a script or a person asks for it, as
/// `over` of nothing is. 1 ns is the shortest.
#[test]
#[ignore = "waits for the checker: `for` of nothing is refused"]
fn for_of_nothing() {
    let long = |word, lasts| -> Vec<(&str, &str)> { vec![("set", "solo.limit"), ("to", "7deg/s"), (word, lasts)] };
    let cut = |lasts| -> Vec<(&str, &str)> { vec![("cut", "cord"), ("for", lasts)] };
    let events = [cut("0s"), cut("0ms"), long("for", "0s"), long("over", "0s"), cut("1ns"), long("for", "1ns"), long("over", "1ns")];
    let all = ask("nothing", &events.iter().map(Vec::as_slice).collect::<Vec<_>>());
    for (answer, word) in all.iter().zip(["for", "for", "for", "over"]) {
        assert!(answer.as_ref().is_err_and(|why| why.iter().any(|one| one.contains(word))), "{answer:?}");
    }
    assert!(all[4..].iter().all(Result::is_ok), "{all:?}");
}

/// Each is refused with a sentence that names what is wrong.
#[test]
fn what_is_refused() {
    let cases: [(&[(&str, &str)], &str); 12] = [
        (&[("power_off", "nobody")], "nobody"),
        (&[("set", "solo.weight"), ("to", "1")], "weight"),
        (&[("set", "solo.teeth"), ("to", "3")], "teeth"),
        (&[("set", "solo.limit"), ("to", "7m")], "7m"),
        (&[("set", "solo.limit")], "to"),
        (&[("set", "serial.corrupt"), ("to", "1%")], "corrupt"),
        (&[("restart", "solo"), ("as", "warm")], "warm"),
        (&[("cut", "cord"), ("restore", "cord")], "one thing"),
        (&[("cut", "cord"), ("to", "1")], "'to' belongs to 'set'"),
        (&[("cut", "cord"), ("speed", "1")], "no 'speed'"),
        (&[("for", "1s")], "needs one of"),
        (&[("cut", "cord"), ("for", "-1s")], "-1s"),
    ];
    let events: Vec<&[(&str, &str)]> = cases.iter().map(|(event, _)| *event).collect();
    for ((event, word), answer) in cases.iter().zip(ask("refused", &events)) {
        match answer {
            Ok(meant) => panic!("{event:?} was done: {meant:?}"),
            Err(why) => assert!(why.iter().any(|one| one.contains(word)), "{event:?}: '{word}' is not in {why:?}"),
        }
    }
}
