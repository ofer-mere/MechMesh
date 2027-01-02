//! What the checker hands to a run: everything written out with full names. The source is the documentation of
//! `Prepared`, `System::events` and `Present`.
//!
//! The project is `tests/data/m3/prepared/project.yaml`. Each rule looks at what the product makes of it (not built yet), at the same written by hand
//! here, and at wrong ones, of which each must be caught.

use mm_check::{Checker, Places, Prepared, resolve};
use mm_contract::*;
use mm_types::{ExactDecimal, Seed, Time};
use std::path::Path;

const S: u64 = 1_000_000_000;

fn t(s: u64) -> Time {
    Time::new(s * S).unwrap()
}

fn dec(text: &str) -> Value {
    Value::Decimal(ExactDecimal::parse(text).unwrap())
}

fn limit() -> Target {
    Target::Setting { part: "solo".into(), key: "limit".into() }
}

/// Each copy of the counted part `bell` has a value of its own.
fn bell_tone(n: u8) -> Target {
    Target::Setting { part: format!("bell{n}"), key: "tone".into() }
}

fn tone(bell: &str) -> Verb {
    Verb::Set { on: Target::Setting { part: bell.into(), key: "tone".into() }, to: Value::try_from(4i64).unwrap() }
}

type Rule = fn(&Prepared);

/// `power_off: robot2` is written out as one event for each part inside, in the order of the names, all in one instant. The same for a
/// counted name. The list is sorted by moment, then by the name of what changes: `bell1` before `crew1/head`. An event that already names one copy
/// stays one.
///
/// The same for `set` and `restart`. Ruled on 27 December 2026: a counted name means all its copies, for every verb, and a restart of an assembly is that of every
/// part inside. A part that moves a body is left out of all three. In `tour` that is `legs`, so what is left comes in the order `horn`, `lamp`.
fn written_out(p: &Prepared) {
    let seen: Vec<(Time, Verb)> = p.system.events.iter().map(|e| (e.at.unwrap(), e.verb.clone())).collect();
    let off = |part: &str| Verb::PowerOff { part: part.into() };
    let again = |part: &str| Verb::Restart { part: part.into() };
    let expected = [
        (t(3), Verb::Set { on: limit(), to: dec("7") }),
        (t(5), off("crew2/head")),
        (t(5), off("crew2/tail")),
        (t(9), off("bell1")),
        (t(9), off("bell2")),
        (t(9), off("bell3")),
        (t(9), off("crew1/head")),
        (t(9), off("crew1/tail")),
        (t(9), off("crew2/head")),
        (t(9), off("crew2/tail")),
        (t(20), off("bell2")),
        (t(25), tone("bell1")),
        (t(25), tone("bell2")),
        (t(25), tone("bell3")),
        (t(30), again("crew1/head")),
        (t(30), again("crew1/tail")),
        (t(30), again("crew2/head")),
        (t(30), again("crew2/tail")),
        (t(40), off("tour/horn")),
        (t(40), off("tour/lamp")),
        (t(41), Verb::PowerOn { part: "tour/horn".into() }),
        (t(41), Verb::PowerOn { part: "tour/lamp".into() }),
        (t(42), again("tour/horn")),
        (t(42), again("tour/lamp")),
    ];
    assert_eq!(seen, expected);
    assert!(p.system.events.iter().all(|e| e.by == By::Scenario));
}

/// `for` and `over` go to each of them, and the words are those of a line that does the same: the full name, the units of the file, no `at`.
fn words_and_ends(p: &Prepared) {
    let of = |verb: &str, name: &str, at: Time| {
        p.system.events.iter().find(|e| e.at == Some(at) && e.written.get(verb).is_some_and(|n| n == name)).unwrap_or_else(|| panic!("no words `{verb}: {name}`"))
    };
    for bell in ["bell1", "bell2", "bell3"] {
        let e = of("power_off", bell, t(9));
        assert_eq!((e.lasts, e.over, e.written.get("for").map(String::as_str)), (Some(t(2)), None, Some("2s")), "{bell}");
    }
    assert_eq!(of("power_off", "crew1/tail", t(9)).lasts, None);
    of("power_off", "crew2/tail", t(5));
    assert_eq!(of("set", "bell3.tone", t(25)).written["to"], "4");
    of("restart", "crew2/head", t(30));
    of("restart", "tour/lamp", t(42));
    let slope = of("set", "solo.limit", t(3));
    assert_eq!((slope.lasts, slope.over), (None, Some(t(1))));
    assert_eq!((slope.written["to"].as_str(), slope.written["over"].as_str()), ("7deg/s", "1s"));
    assert!(p.system.events.iter().all(|e| !e.written.contains_key("at")));
}

/// Three copies, three paths, three bodies, each moved by its own part.
fn a_path_for_each_copy(p: &Prepared) {
    for (n, east) in [(1, 1_000_000_000i64), (2, 2_000_000_000), (3, 3_000_000_000)] {
        let body = p.system.bodies.iter().find(|b| b.name == format!("walk{n}/frame")).unwrap_or_else(|| panic!("no body of copy {n}"));
        let Moves::Path { by, points } = &body.moves else { panic!("{body:?}") };
        assert_eq!(*by, format!("walk{n}/legs"));
        assert_eq!(points.iter().map(|p| (p.at, i64::from(p.pose.east), i64::from(p.pose.north))).collect::<Vec<_>>(), [(t(0), east, 0), (t(10), east, 5_000_000_000)]);
    }
    let names: Vec<&String> = p.system.bodies.iter().map(|b| &b.name).collect();
    assert!(names.is_sorted(), "{names:?}");
}

/// What everything is at the beginning: the value of the project, else the default of the definition. What an event may not change is not there.
fn the_present(p: &Prepared) {
    let of = |on: &Target| p.present.values.iter().filter(|(t, _)| t == on).map(|(_, v)| v.clone()).collect::<Vec<_>>();
    let setting = |key: &str| Target::Setting { part: "solo".into(), key: key.into() };
    let link = |key: &str| Target::Link { link: "cord".into(), key: key.into(), from: None };
    assert_eq!(of(&limit()), [dec("5")], "the project says 5, the definition 10");
    assert_eq!(of(&setting("colour")), ["red".into()], "only the definition says it");
    assert_eq!(of(&setting("strict")), [false.into()]);
    assert_eq!(of(&setting("teeth")), [], "fixed in a run");
    assert_eq!(of(&Target::Fault { part: "solo".into(), key: "silent".into() }), [false.into()]);
    assert_eq!(of(&link("delay")), [Value::try_from(1_000_000i64).unwrap()], "1 ms in ns");
    assert_eq!(of(&link("loss")), [dec("0")]);
    for n in 1..=3 {
        assert_eq!(of(&bell_tone(n)), [Value::try_from(1i64).unwrap()], "bell{n}");
    }
    assert_eq!(p.present.off.iter().collect::<Vec<_>>(), ["solo"]);
}

/// The tests: values in the base unit, the unit of the user beside them, a missing `during` is the whole scenario, a missing `must` is `always`.
fn the_tests(p: &Prepared) {
    let of = |name: &str| p.tests.iter().find(|t| t.name == name).unwrap_or_else(|| panic!("no test {name}"));
    let look = |output: &str, is, change, during: (u64, u64), must| How::Look {
        at: Looked::Part { part: "solo".into(), output: output.into() },
        is,
        change,
        during: (t(during.0), t(during.1)),
        must,
    };
    assert_eq!(p.tests.len(), 3);
    // 1 rpm is 6 deg/s
    assert_eq!(of("turned").how, look("speed", Compare::AtLeast(dec("6")), false, (1, 5), Must::Eventually));
    assert_eq!(of("turned").unit, Unit::new("rpm", ExactDecimal::parse("6").unwrap()));
    assert_eq!(of("stopped").how, look("speed", Compare::Equals(dec("0")), true, (6, 7), Must::Always));
    assert_eq!((of("stopped").needs.as_slice(), of("turned").needs.as_slice()), (["turned".to_string()].as_slice(), [].as_slice()));
    assert_eq!(of("common").how, look("held", Compare::Equals(false.into()), false, (0, 60), Must::Always));
    assert_eq!(of("common").unit, None);
    let place = |name| p.tests.iter().position(|t| t.name == name);
    assert!(place("turned") < place("stopped"), "the order of the file");
    assert_eq!(p.system.end, t(60));
}

/// A project whose events all begin at 5 s, written in no order.
const ONE_INSTANT: &str = "format: 1
kind: project
name: p
libraries: { lib: core }
world: { start: \"2026-06-01T10:00:00Z\", seed: 1 }
components:
  solo: { type: lib/axle, settings: { node: 1 } }
  here: { type: lib/board }
  there: { type: lib/board }
links:
  cord: { cable: lib/cord, ports: [here.e0, there.e0], delay: 1ms }
scenarios:
  s:
    duration: 60s
    events:
      - { at: 5s, set: solo.limit, to: 7deg/s }
      - { at: 5s, unplug: here.e0 }
      - { at: 5s, note: cord }
      - { at: 5s, set: cord.delay, to: 2ms }
      - { at: 5s, note: here.a }
      - { at: 5s, power_off: here }
      - { at: 5s, cut: cord }
";

/// Inside one instant: by the full name of what is changed, then by the word of the verb. A note has its text for a name, and a cut has that of its link:
/// both are `cord` here, and `cut` comes before `note`. `cord` comes before `cord.delay`, and `here` before `here.a` before `here.e0`. The source of the
/// events numbers them in this order too.
fn the_order_of_one_instant(events: &[Asked]) {
    let seen: Vec<(Option<Time>, Verb)> = events.iter().map(|e| (e.at, e.verb.clone())).collect();
    let expected = [
        Verb::Cut { link: "cord".into() },
        Verb::Note { text: "cord".into() },
        Verb::Set { on: Target::Link { link: "cord".into(), key: "delay".into(), from: None }, to: Value::try_from(2_000_000i64).unwrap() },
        Verb::PowerOff { part: "here".into() },
        Verb::Note { text: "here.a".into() },
        Verb::Unplug { port: "here.e0".to_string().try_into().unwrap() },
        Verb::Set { on: limit(), to: dec("7") },
    ];
    assert_eq!(seen, expected.map(|verb| (Some(t(5)), verb)));
}

mod product {
    use super::*;

    #[test]
    #[ignore = "waits for W7b"]
    fn the_order_of_one_instant() {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("m3_one_instant");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("project.yaml"), ONE_INSTANT).unwrap();
        let folder = resolve(&folder);
        let core = resolve(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/m3/core"));
        let mut checker = Checker::new(Places { root: folder.clone(), core, sources: None });
        let checked = checker.system(&folder).unwrap();
        assert!(checked.system.is_some(), "{:?}", checked.report.items().iter().map(|i| i.to_string()).filter(|l| l.starts_with("error")).collect::<Vec<_>>());
        super::the_order_of_one_instant(&checker.prepared(&checked, Some("s"), None).unwrap().system.events);
    }

    fn made() -> Prepared {
        let data = resolve(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/m3"));
        let folder = data.join("prepared");
        let mut checker = Checker::new(Places { root: folder.clone(), core: data.join("core"), sources: None });
        let checked = checker.system(&folder).unwrap();
        assert!(checked.system.is_some(), "{:?}", checked.report.items().iter().map(|i| i.to_string()).filter(|l| l.starts_with("error")).collect::<Vec<_>>());
        // The part that moves a body is left out, and the user is told
        let told = checked.report.items().iter().map(|i| i.to_string()).filter(|l| l.starts_with("notice") && l.contains("tour") && l.contains("legs")).count();
        assert!(told > 0, "nobody says that tour/legs is left out");
        let one = checker.prepared(&checked, Some("s"), None).unwrap();
        assert_eq!(checker.prepared(&checked, None, None).unwrap(), one, "it is the only scenario");
        assert!(checker.prepared(&checked, Some("other"), None).is_err_and(|e| e.concat().contains("other")));
        one
    }

    #[test]
    #[ignore = "waits for W7b"]
    fn written_out() {
        super::written_out(&made());
    }
    #[test]
    #[ignore = "waits for W7b"]
    fn words_and_ends() {
        super::words_and_ends(&made());
    }
    #[test]
    #[ignore = "waits for W7b"]
    fn a_path_for_each_copy() {
        super::a_path_for_each_copy(&made());
    }
    #[test]
    #[ignore = "waits for W7b"]
    fn the_present() {
        super::the_present(&made());
    }
    #[test]
    #[ignore = "waits for W7b"]
    fn the_tests() {
        super::the_tests(&made());
    }
}

// ---- the controls ----------------------------------------------------------------------------------------------------------------------

fn event(at: u64, verb: Verb, words: &[(&str, &str)]) -> Asked {
    Asked::new(Some(t(at)), By::Scenario, verb, words.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect())
}

/// What the project means, written by hand.
fn right() -> Prepared {
    let mut events = vec![];
    let mut slope = event(3, Verb::Set { on: limit(), to: dec("7") }, &[("set", "solo.limit"), ("to", "7deg/s"), ("over", "1s")]);
    slope.over = Some(t(1));
    events.push(slope);
    for part in ["crew2/head", "crew2/tail"] {
        events.push(event(5, Verb::PowerOff { part: part.into() }, &[("power_off", part)]));
    }
    for part in ["bell1", "bell2", "bell3"] {
        let mut off = event(9, Verb::PowerOff { part: part.into() }, &[("power_off", part), ("for", "2s")]);
        off.lasts = Some(t(2));
        events.push(off);
    }
    for part in ["crew1/head", "crew1/tail", "crew2/head", "crew2/tail"] {
        events.push(event(9, Verb::PowerOff { part: part.into() }, &[("power_off", part)]));
    }
    events.push(event(20, Verb::PowerOff { part: "bell2".into() }, &[("power_off", "bell2")]));

    for bell in ["bell1", "bell2", "bell3"] {
        events.push(event(25, tone(bell), &[("set", &format!("{bell}.tone")), ("to", "4")]));
    }
    for part in ["crew1/head", "crew1/tail", "crew2/head", "crew2/tail"] {
        events.push(event(30, Verb::Restart { part: part.into() }, &[("restart", part)]));
    }
    for (at, word) in [(40, "power_off"), (41, "power_on"), (42, "restart")] {
        for name in ["tour/horn", "tour/lamp"] {
            let part = name.to_string();
            let verb = match at {
                40 => Verb::PowerOff { part },
                41 => Verb::PowerOn { part },
                _ => Verb::Restart { part },
            };
            events.push(event(at, verb, &[(word, name)]));
        }
    }

    let mut system = System::new("p", Seed::from(1), t(60));
    system.events = events;
    let whole = |n: i64| Whole::try_from(n).unwrap();
    // `tour` follows the same file as the first copy of `walk`
    for (name, n) in [("tour", 1), ("walk1", 1), ("walk2", 2), ("walk3", 3)] {
        let at = |north: i64| Pose::new([whole(n * 1_000_000_000), whole(north), whole(0)], [whole(0); 3]);
        let mut body = BodySpec::new(format!("{name}/frame"), at(0));
        body.moves = Moves::Path { by: format!("{name}/legs"), points: vec![PathPoint::new(t(0), at(0)), PathPoint::new(t(10), at(5_000_000_000))] };
        system.bodies.push(body);
    }

    let setting = |key: &str| Target::Setting { part: "solo".into(), key: key.into() };
    let link = |key: &str| Target::Link { link: "cord".into(), key: key.into(), from: None };
    let mut present = Present::new(vec![
        (limit(), dec("5")),
        (setting("colour"), "red".into()),
        (setting("strict"), false.into()),
        (Target::Fault { part: "solo".into(), key: "silent".into() }, false.into()),
        (link("delay"), Value::try_from(1_000_000i64).unwrap()),
        (link("loss"), dec("0")),
        (bell_tone(1), Value::try_from(1i64).unwrap()),
        (bell_tone(2), Value::try_from(1i64).unwrap()),
        (bell_tone(3), Value::try_from(1i64).unwrap()),
    ]);
    present.off.insert("solo".into());

    let mut p = Prepared::new(system, present);
    let test = |name: &str, output: &str, is, change, during: (u64, u64), must| {
        TestSpec::new(name, How::Look { at: Looked::Part { part: "solo".into(), output: output.into() }, is, change, during: (t(during.0), t(during.1)), must })
    };
    let mut turned = test("turned", "speed", Compare::AtLeast(dec("6")), false, (1, 5), Must::Eventually);
    turned.unit = Unit::new("rpm", ExactDecimal::parse("6").unwrap());
    let mut stopped = test("stopped", "speed", Compare::Equals(dec("0")), true, (6, 7), Must::Always);
    stopped.needs = vec!["turned".into()];
    p.tests = vec![test("common", "held", Compare::Equals(false.into()), false, (0, 60), Must::Always), turned, stopped];
    p
}

#[test]
fn what_is_written_by_hand_passes() {
    for rule in [written_out, words_and_ends, a_path_for_each_copy, the_present, the_tests] {
        rule(&right());
    }
}

#[test]
fn every_wrong_one_is_caught() {
    type Break = fn(&mut Prepared);
    let cases: [(&str, Break, Rule); 18] = [
        ("the counted name stays", |p| drop(p.system.events.drain(4..6)), written_out),
        ("the order of the file", |p| p.system.events[3..10].rotate_left(3), written_out),
        ("a copy of its own names all copies", |p| p.system.events.push(p.system.events[10].clone()), written_out),
        ("a value goes to the first copy only", |p| drop(p.system.events.drain(12..14)), written_out),
        ("the restart of an assembly is lost", |p| drop(p.system.events.drain(14..18)), written_out),
        (
            "the part that moves a body loses its power",
            |p| p.system.events.insert(19, event(40, Verb::PowerOff { part: "tour/legs".into() }, &[("power_off", "tour/legs")])),
            written_out,
        ),
        (
            "the part that moves a body starts again",
            |p| p.system.events.insert(23, event(42, Verb::Restart { part: "tour/legs".into() }, &[("restart", "tour/legs")])),
            written_out,
        ),
        ("the words of a value name them all", |p| drop(p.system.events[13].written.insert("set".into(), "bell.tone".into())), words_and_ends),
        ("only the first one gets `for`", |p| p.system.events[4].lasts = None, words_and_ends),
        ("the words name them all", |p| drop(p.system.events[4].written.insert("power_off".into(), "bell".into())), words_and_ends),
        ("the words have a moment", |p| drop(p.system.events[0].written.insert("at".into(), "3s".into())), words_and_ends),
        ("one path for all", |p| p.system.bodies[2].moves = p.system.bodies[1].moves.clone(), a_path_for_each_copy),
        ("the default in place of the project", |p| p.present.values[0].1 = dec("10"), the_present),
        ("only what the project sets", |p| drop(p.present.values.remove(1)), the_present),
        ("one value for all copies", |p| drop(p.present.values.pop()), the_present),
        ("everybody has power", |p| p.present.off.clear(), the_present),
        (
            "the unit is not turned into the base unit",
            |p| {
                if let How::Look { is, .. } = &mut p.tests[1].how {
                    *is = Compare::AtLeast(dec("1"))
                }
            },
            the_tests,
        ),
        ("the need is lost", |p| p.tests[2].needs.clear(), the_tests),
    ];
    for (what, wrong, rule) in cases {
        let mut p = right();
        wrong(&mut p);
        assert!(std::panic::catch_unwind(|| rule(&p)).is_err(), "not caught: {what}");
    }
}

/// The right order passes; that of the file, that of the names only and that of the verbs only do not.
#[test]
fn a_wrong_order_is_caught() {
    let by_hand = |verb: Verb| Asked::new(Some(t(5)), By::Scenario, verb, [("note".to_string(), "x".to_string())].into());
    let here = || "here.e0".to_string().try_into().unwrap();
    let delay = Verb::Set { on: Target::Link { link: "cord".into(), key: "delay".into(), from: None }, to: Value::try_from(2_000_000i64).unwrap() };
    // As the file has them, each with its name and its word
    let file = [
        ("solo.limit", "set", Verb::Set { on: limit(), to: dec("7") }),
        ("here.e0", "unplug", Verb::Unplug { port: here() }),
        ("cord", "note", Verb::Note { text: "cord".into() }),
        ("cord.delay", "set", delay),
        ("here.a", "note", Verb::Note { text: "here.a".into() }),
        ("here", "power_off", Verb::PowerOff { part: "here".into() }),
        ("cord", "cut", Verb::Cut { link: "cord".into() }),
    ];
    let judged = |key: fn(&(&'static str, &'static str, Verb)) -> (&'static str, &'static str)| {
        let mut list = file.clone();
        list.sort_by_key(key);
        let events: Vec<Asked> = list.into_iter().map(|(.., verb)| by_hand(verb)).collect();
        std::panic::catch_unwind(|| the_order_of_one_instant(&events)).is_ok()
    };
    assert!(judged(|(name, word, _)| (*name, *word)));
    assert!(!judged(|_| ("", "")), "the order of the file");
    assert!(!judged(|(name, ..)| (*name, "")), "the names only");
    assert!(!judged(|(name, word, _)| (*word, *name)), "the words first");
}
