//! The events of a run. The source is the documentation of `EventSource` and `Schedule`.
//!
//! Every name here is invented: this crate knows no kind of link. Each rule runs on the product (not built yet), on a small right source of this
//! file, and on wrong ones, of which each must be caught.
//!
//! Ruled on 2 January 2027: events that begin in one instant are numbered in the order of `System::events`; when a value for all senders goes back, each
//! sender that had a value of its own gets it back too, as one more undo of the same event; a lasting value for all takes the place of those.

use mm_contract::*;
use mm_scenario::Schedule;
use mm_types::{Count, ExactDecimal, Time};
use std::collections::BTreeSet;

const MS: u64 = 1_000_000;
const S: u64 = 1_000_000_000;
/// The last moment of the run in these tests.
const END: u64 = 100 * S;

fn t(ns: u64) -> Time {
    Time::new(ns).unwrap()
}

fn dec(text: &str) -> Value {
    Value::Decimal(ExactDecimal::parse(text).unwrap())
}

fn whole(n: i64) -> Value {
    Value::try_from(n).unwrap()
}

fn port(name: &str) -> PortName {
    name.to_string().try_into().unwrap()
}

fn key(link: &str, key: &str) -> Target {
    Target::Link { link: link.into(), key: key.into(), from: None }
}

fn set(on: Target, to: Value) -> Verb {
    Verb::Set { on, to }
}

/// The key `fog` of the link `beam`: the thing that most of these tests change.
fn fog(to: &str) -> Verb {
    set(key("beam", "fog"), dec(to))
}

/// `at`, `for`, `over` in ns; the last two may be 0 for "none".
fn asked(at: u64, verb: Verb, lasts: u64, over: u64) -> Asked {
    let mut a = click(By::Scenario, verb);
    a.at = Some(t(at));
    (a.lasts, a.over) = ((lasts > 0).then(|| t(lasts)), (over > 0).then(|| t(over)));
    a
}

/// Without a moment.
fn click(by: By, verb: Verb) -> Asked {
    Asked::new(None, by, verb, [("note".to_string(), "words of the project file".to_string())].into())
}

fn hand_at(at: u64, verb: Verb) -> Asked {
    let mut a = asked(at, verb, 0, 0);
    a.by = By::Hand;
    a
}

fn script_at(at: u64, verb: Verb) -> Asked {
    let mut a = asked(at, verb, 0, 0);
    a.by = By::Script;
    a
}

fn lasting(mut a: Asked, lasts: u64) -> Asked {
    a.lasts = Some(t(lasts));
    a
}

/// What the project says about everything that can change. `lamp2` has no power.
fn present() -> Present {
    let glare = Target::Port { port: port("lamp.a"), key: "glare".into() };
    let mut p = Present::new(vec![
        (key("beam", "fog"), dec("0")),
        (key("beam", "colour"), "red".into()),
        (key("beam", "wait"), whole(0)),
        (key("zeta", "fog"), dec("0.1")),
        (Target::Setting { part: "lamp".into(), key: "bright".into() }, whole(50)),
        (Target::Setting { part: "lamp".into(), key: "on".into() }, false.into()),
        (Target::Fault { part: "lamp".into(), key: "stuck".into() }, false.into()),
        // A part with the name of a link
        (Target::Setting { part: "beam".into(), key: "bright".into() }, whole(50)),
        (glare, dec("1")),
    ]);
    p.off = BTreeSet::from(["lamp2".to_string()]);
    p
}

trait Source: EventSource {
    fn too_late(&self) -> Vec<Asked>;
}

type Make<'m> = &'m dyn Fn(Vec<Asked>, Present, Time, Time) -> Result<Box<dyn Source>, String>;
type Rule = fn(Make);

fn source(make: Make, events: &[Asked]) -> Box<dyn Source> {
    make(events.to_vec(), present(), t(END), t(MS)).unwrap()
}

/// What came out: `(moment, phase, what)`, for each of these its number, and what was asked with its number.
#[derive(Debug, Default)]
struct Seen {
    events: Vec<(u64, Phase, Does)>,
    numbers: Vec<u64>,
    asked: Vec<(u64, u64, Verb)>,
}

/// Goes through all instants up to and with `until`, as the engine does.
fn go(source: &mut dyn Source, until: u64, seen: &mut Seen) {
    while let Some(now) = source.next().filter(|n| n.ns() <= until) {
        let (mut records, mut events) = (vec![], vec![]);
        source.take(now, &mut records, &mut events);
        assert!(source.next().is_none_or(|next| next > now), "after `take` the next moment is later");
        assert!(!(records.is_empty() && events.is_empty()), "an instant at {now:?} for nothing");
        for r in records {
            assert_eq!(r.time, now);
            assert_eq!(r.written["note"], "words of the project file", "the words travel with it");
            assert!(seen.asked.last().is_none_or(|(_, last, _)| *last < r.number.get()), "the numbers rise");
            seen.asked.push((now.ns(), r.number.get(), r.verb));
        }
        for e in events {
            assert_eq!(e.at, now);
            assert!(seen.asked.iter().any(|(_, n, _)| *n == e.number.get()), "an event belongs to one that was asked for");
            seen.events.push((now.ns(), e.phase, e.does));
            seen.numbers.push(e.number.get());
        }
    }
}

fn run(make: Make, events: &[Asked]) -> Seen {
    let mut seen = Seen::default();
    go(&mut *source(make, events), END, &mut seen);
    seen
}

/// The moments and values that this key got.
fn values(seen: &Seen, of: &Target) -> Vec<(u64, Value)> {
    let of = |does: &Does| match (does, of) {
        (Does::Link { link, change: LinkChange::Set { key, value, from } }, Target::Link { link: l, key: k, from: f }) if (link, key, from) == (l, k, f) => Some(value.clone()),
        (Does::Part { part, change: PartChange::Setting { key, value } }, Target::Setting { part: p, key: k }) if (part, key) == (p, k) => Some(value.clone()),
        (Does::Port { port, change: PortChange::Value { key, value } }, Target::Port { port: p, key: k }) if (port, key) == (p, k) => Some(value.clone()),
        _ => None,
    };
    seen.events.iter().filter_map(|(at, _, does)| Some((*at, of(does)?))).collect()
}

fn fogs(seen: &Seen) -> Vec<(u64, Value)> {
    values(seen, &key("beam", "fog"))
}

// ---- points 1 to 3 ---------------------------------------------------------------------------------------------------------------------

/// Point 3: at `at + for` it goes back to what it was. Each verb does what `Verb::does` says; without `for` it stays.
fn back_again(make: Make) {
    let seen = run(make, &[asked(2 * S, fog("0.3"), 3 * S, 0), asked(7 * S, fog("0.4"), 0, 0)]);
    let does = |v: &str| fog(v).does();
    assert_eq!(seen.events, [(2 * S, Phase::Do, does("0.3")), (5 * S, Phase::Undo, does("0")), (7 * S, Phase::Do, does("0.4"))]);
    // Settings, faults and texts too
    let fault = Target::Fault { part: "lamp".into(), key: "stuck".into() };
    let seen = run(make, &[asked(S, set(fault.clone(), true.into()), S, 0), asked(S, set(key("beam", "colour"), "blue".into()), S, 0)]);
    assert!(seen.events.contains(&(2 * S, Phase::Undo, set(fault, false.into()).does())));
    assert!(seen.events.contains(&(2 * S, Phase::Undo, set(key("beam", "colour"), "red".into()).does())));
}

/// Point 1: the value to go back to is read when the event is applied. Set to 0.2 by hand at 30 s, the event of 60 s for 10 s goes back to 0.2 and not
/// to the 0 of the project.
fn back_to_what_a_person_set(make: Make) {
    let mut source = source(make, &[asked(60 * S, fog("0.5"), 10 * S, 0)]);
    let mut seen = Seen::default();
    go(&mut *source, 30 * S - 1, &mut seen);
    assert_eq!(source.add(click(By::Hand, fog("0.2")), Some(t(30 * S - 1))), Ok(t(30 * S)));
    go(&mut *source, END, &mut seen);
    assert_eq!(fogs(&seen), [(30 * S, dec("0.2")), (60 * S, dec("0.5")), (70 * S, dec("0.2"))]);
}

/// The undos of an instant come first: at 5 s the first event ends, and the second one begins, which then goes back to 0 and not to 0.3.
fn an_undo_before_a_new_event(make: Make) {
    let seen = run(make, &[asked(2 * S, fog("0.3"), 3 * S, 0), asked(5 * S, fog("0.7"), 2 * S, 0)]);
    assert_eq!(fogs(&seen), [(2 * S, dec("0.3")), (5 * S, dec("0")), (5 * S, dec("0.7")), (7 * S, dec("0"))]);
}

/// For a cut, a loss of power and a pulled plug the undo is the opposite event; and nothing if the thing was already like that.
fn opposite_events(make: Make) {
    let cut = || Verb::Cut { link: "beam".into() };
    let off = |part: &str| Verb::PowerOff { part: part.into() };
    let pull = || Verb::Unplug { port: port("lamp.a") };
    let undos = |events: &[Asked]| run(make, events).events.into_iter().filter(|(_, phase, _)| *phase == Phase::Undo).map(|(at, _, does)| (at, does)).collect::<Vec<_>>();
    let restore = Verb::Restore { link: "beam".into() }.does();
    let on = Verb::PowerOn { part: "lamp".into() }.does();
    let back = Verb::PlugIn { port: port("lamp.a") }.does();
    assert_eq!(
        undos(&[asked(S, cut(), S, 0), asked(3 * S, off("lamp"), S, 0), asked(5 * S, pull(), S, 0)]),
        [(2 * S, restore.clone()), (4 * S, on.clone()), (6 * S, back.clone())]
    );
    // Already so: by an event, or from the beginning
    assert_eq!(undos(&[asked(S, cut(), 0, 0), asked(2 * S, cut(), S, 0)]), []);
    assert_eq!(undos(&[asked(S, off("lamp"), 0, 0), asked(2 * S, off("lamp"), S, 0)]), []);
    assert_eq!(undos(&[asked(S, pull(), 0, 0), asked(2 * S, pull(), S, 0)]), []);
    assert_eq!(undos(&[asked(S, off("lamp2"), S, 0)]), []);
    // Whole again in between, so this time there is something to undo. A restart gives power too
    assert_eq!(undos(&[asked(S, cut(), 0, 0), asked(2 * S, Verb::Restore { link: "beam".into() }, 0, 0), asked(3 * S, cut(), S, 0)]), [(4 * S, restore)]);
    let twice = [asked(S, Verb::Restart { part: "lamp2".into() }, 0, 0), asked(3 * S, off("lamp2"), S, 0)];
    assert_eq!(undos(&twice), [(4 * S, Verb::PowerOn { part: "lamp2".into() }.does())]);
}

/// `power_on` of a part that has power changes nothing, so a later `for` still knows that it had power. It is recorded as asked for.
fn power_that_is_there(make: Make) {
    let on = || Verb::PowerOn { part: "lamp".into() };
    let seen = run(make, &[asked(S, on(), 0, 0), asked(2 * S, on(), 0, 0), asked(3 * S, Verb::PowerOff { part: "lamp".into() }, S, 0)]);
    assert_eq!(seen.asked.iter().map(|(at, n, _)| (*at, *n)).collect::<Vec<_>>(), [(S, 0), (2 * S, 1), (3 * S, 2)]);
    assert_eq!(seen.events.last(), Some(&(4 * S, Phase::Undo, on().does())));
}

/// Point 2: step k at `at + floor(k · over / 100)` with `v0 + (v1 - v0) · k / 100`. From 0.1 to 0.3 in 1 s: 0.102 at 10 ms, 0.104 at 20 ms, and so on,
/// exactly. At `at` itself nothing changes, but it is recorded there. Step 100 is the goal.
fn a_hundred_steps(make: Make) {
    let target = key("zeta", "fog");
    let seen = run(make, &[asked(10 * S, set(target.clone(), dec("0.3")), 0, S)]);
    assert_eq!(seen.asked.iter().map(|(at, ..)| *at).collect::<Vec<_>>(), [10 * S]);
    let phases: Vec<_> = seen.events.iter().map(|(_, phase, _)| *phase).collect();
    assert_eq!(phases, (1..=100).map(Phase::Step).collect::<Vec<_>>());
    let steps = values(&seen, &target);
    let expected: Vec<_> = (1..=100).map(|k: u64| (10 * S + k * 10 * MS, dec(&format!("0.{:03}", 100 + 2 * k)))).collect();
    assert_eq!(steps, expected);
    assert_eq!(steps[99], (11 * S, dec("0.3")));
}

/// 333 ns: step k at floor(3.33 k): 3, 6, 9, 13 (13.32), … 333. And 50 ns: two steps in one ns, of which only the last one counts. Steps 2 and 3
/// fall on ns 1, so there it is 3 %. Ruled on 27 December 2026: a step that falls on the moment itself, here step 1, is left out, because nothing changes yet at that moment. Step 100 always comes,
/// also with 1 ns.
fn steps_in_short_times(make: Make) {
    let seen = run(make, &[asked(S, fog("1"), 0, 333)]);
    let steps = fogs(&seen);
    assert_eq!(steps[..4], [(S + 3, dec("0.01")), (S + 6, dec("0.02")), (S + 9, dec("0.03")), (S + 13, dec("0.04"))]);
    assert_eq!((steps.len(), steps[99].clone()), (100, (S + 333, dec("1"))));
    let seen = run(make, &[asked(S, fog("1"), 0, 50)]);
    assert_eq!(seen.events.len(), 50);
    assert_eq!(seen.events[0], (S + 1, Phase::Step(3), fog("0.03").does()));
    assert_eq!(seen.events[49], (S + 50, Phase::Step(100), fog("1").does()));
    let seen = run(make, &[asked(S, fog("1"), 0, 1)]);
    assert_eq!(seen.events, [(S + 1, Phase::Step(100), fog("1").does())]);
}

/// A whole number is rounded to the nearest, half away from zero: the value, not the difference. Up from 0 to 50 the steps are 0.5, 1, 1.5: 1, 1, 2.
/// Down from 50 to 0 they are 49.5, 49, 48.5: 50, 49, 49. Below zero the same with a minus.
fn steps_of_whole_numbers(make: Make) {
    let bright = || Target::Setting { part: "lamp".into(), key: "bright".into() };
    let steps = |from: i64, to: i64| {
        let seen = run(make, &[asked(S, set(bright(), whole(from)), 0, 0), asked(2 * S, set(bright(), whole(to)), 0, S)]);
        values(&seen, &bright())[1..4].iter().map(|(_, v)| v.clone()).collect::<Vec<_>>()
    };
    for (from, to, seen) in [(0, 50, [1, 1, 2]), (50, 0, [50, 49, 49]), (0, -50, [-1, -1, -2]), (-50, 0, [-50, -49, -49])] {
        assert_eq!(steps(from, to), seen.map(whole), "from {from} to {to}");
    }
}

/// With both, `for` counts from `at` too, and the undo is one jump back to where the slope began.
fn a_slope_that_ends(make: Make) {
    let seen = run(make, &[asked(S, fog("0.2"), 0, 0), asked(10 * S, fog("0.7"), 3 * S, S)]);
    let steps = fogs(&seen);
    assert_eq!(steps.len(), 1 + 100 + 1);
    assert_eq!([&steps[1], &steps[100], &steps[101]], [&(10 * S + 10 * MS, dec("0.205")), &(11 * S, dec("0.7")), &(13 * S, dec("0.2"))]);
}

/// A value of one sender: what was set for all counts for it too, so that is where it goes back to.
fn one_sender(make: Make) {
    let from = || Target::Link { link: "beam".into(), key: "fog".into(), from: Some(Sender::Port(port("lamp.a"))) };
    let seen = run(make, &[asked(S, fog("0.2"), 0, 0), asked(2 * S, set(from(), dec("0.5")), 2 * S, 0)]);
    assert_eq!(values(&seen, &from()), [(2 * S, dec("0.5")), (4 * S, dec("0.2"))]);
}

/// The key `fog` of `beam` for what this port sends.
fn fog_of(sender: &str) -> Target {
    Target::Link { link: "beam".into(), key: "fog".into(), from: Some(Sender::Port(port(sender))) }
}

/// The undos: the moment, the number of the event, what.
fn undos(seen: &Seen) -> Vec<(u64, u64, Does)> {
    seen.events.iter().zip(&seen.numbers).filter(|((_, phase, _), _)| *phase == Phase::Undo).map(|((at, _, does), number)| (*at, *number, does.clone())).collect()
}

/// A value for all senders counts for each of them while it lasts, also for one that had a value of its own. At its end that one gets its own value back:
/// one more undo of the same event, with the same number. First the value for all, because it would overwrite the others, then the senders by name.
fn a_value_for_all_goes_back(make: Make) {
    let own = |sender: &str, to: &str| set(fog_of(sender), dec(to));
    // `lamp2.a` is set before `lamp.a`, and with a higher value
    let events = [
        asked(S, fog("0.1"), 0, 0),
        asked(2 * S, own("lamp2.a", "0.7"), 0, 0),
        asked(3 * S, own("lamp.a", "0.5"), 0, 0),
        asked(4 * S, set(key("beam", "wait"), whole(9)), 0, 0),
        asked(10 * S, fog("0.3"), 2 * S, 0),
        asked(20 * S, own("lamp.a", "0.9"), S, 0),
    ];
    let seen = run(make, &events);
    let expected = [
        (12 * S, 4, fog("0.1").does()),
        (12 * S, 4, own("lamp.a", "0.5").does()),
        (12 * S, 4, own("lamp2.a", "0.7").does()),
        // It has its own value again, so that is what a later `for` goes back to
        (21 * S, 5, own("lamp.a", "0.5").does()),
    ];
    assert_eq!(undos(&seen), expected);
    assert_eq!(seen.asked.len(), 6, "one event each, however many undos it has");
    // Twice: what was given back is a value of its own
    let again = [&events[..5], &[asked(20 * S, fog("0.4"), S, 0)]].concat();
    assert_eq!(undos(&run(make, &again))[3..], [(21 * S, 5, fog("0.1").does()), (21 * S, 5, own("lamp.a", "0.5").does()), (21 * S, 5, own("lamp2.a", "0.7").does())]);
}

/// The same after a slope for all: its steps are for all, and at the end everybody goes back in one jump.
fn a_slope_for_all_goes_back(make: Make) {
    let own = set(fog_of("lamp.a"), dec("0.5"));
    let seen = run(make, &[asked(S, own.clone(), 0, 0), asked(10 * S, fog("0.2"), 3 * S, S)]);
    assert_eq!(undos(&seen), [(13 * S, 1, fog("0").does()), (13 * S, 1, own.does())]);
    assert_eq!(seen.events.len(), 1 + 100 + 2);
    // Without `for` the slope takes the place of the value of the sender
    let seen = run(make, &[asked(S, own, 0, 0), asked(10 * S, fog("0.2"), 0, S), asked(20 * S, set(fog_of("lamp.a"), dec("0.9")), S, 0)]);
    assert_eq!(undos(&seen), [(21 * S, 2, set(fog_of("lamp.a"), dec("0.2")).does())]);
}

/// Only who has a value of its own gets an undo: not a sender that never had one, not one whose value was for a time only and is over, not one whose value
/// was replaced by a lasting one for all, and not one that has its own value for another key.
fn no_undo_for_nothing(make: Make) {
    let own = |to: &str| set(fog_of("lamp.a"), dec(to));
    let all = asked(10 * S, fog("0.3"), 2 * S, 0);
    let wait = set(Target::Link { link: "beam".into(), key: "wait".into(), from: Some(Sender::Port(port("lamp.a"))) }, whole(3));
    for (what, before) in [
        ("never had one", vec![]),
        ("for a time only", vec![asked(S, own("0.5"), 2 * S, 0)]),
        ("replaced by one for all", vec![asked(S, own("0.5"), 0, 0), asked(2 * S, fog("0"), 0, 0)]),
        ("another key", vec![asked(S, wait, 0, 0)]),
    ] {
        let number = before.len() as u64;
        let seen = run(make, &[&before[..], std::slice::from_ref(&all)].concat());
        let last: Vec<_> = undos(&seen).into_iter().filter(|(at, ..)| *at == 12 * S).collect();
        assert_eq!(last, [(12 * S, number, fog("0").does())], "{what}");
    }
}

/// A sender has a value of its own for good, and gets another one for a time. When that is over the first one is its own again, and a value for all with
/// a `for` gives it back too: two undos, the value for all and then that of the sender.
fn an_own_value_after_its_own_for(make: Make) {
    let own = |to: &str| set(fog_of("lamp.a"), dec(to));
    for over in [0, S / 2] {
        let events = [asked(S, own("0.5"), 0, 0), asked(2 * S, own("0.9"), S, over), asked(4 * S, fog("0.3"), S, 0)];
        let expected = [(3 * S, 1, own("0.5").does()), (5 * S, 2, fog("0").does()), (5 * S, 2, own("0.5").does())];
        assert_eq!(undos(&run(make, &events)), expected, "over {over} ns");
        // And once more after that
        let again = [&events[..], &[asked(6 * S, own("0.7"), S, over), asked(8 * S, fog("0.4"), S, 0)]].concat();
        assert_eq!(undos(&run(make, &again))[3..], [(7 * S, 3, own("0.5").does()), (9 * S, 4, fog("0").does()), (9 * S, 4, own("0.5").does())], "over {over} ns");
    }
}

/// The value that came last for a sender counts. So after a lasting value for all, a `for` of one sender goes back to that one, not to its older own one.
fn back_to_the_value_for_all(make: Make) {
    let own = |to: &str| set(fog_of("lamp.a"), dec(to));
    let events = [asked(S, own("0.5"), 0, 0), asked(2 * S, fog("0.2"), 0, 0), asked(3 * S, own("0.9"), 2 * S, 0)];
    assert_eq!(undos(&run(make, &events)), [(5 * S, 2, own("0.2").does())]);
    // The other way round the own one came last
    let events = [asked(S, fog("0.2"), 0, 0), asked(2 * S, own("0.5"), 0, 0), asked(3 * S, own("0.9"), 2 * S, 0)];
    assert_eq!(undos(&run(make, &events)), [(5 * S, 2, own("0.5").does())]);
    // A slope of the sender begins there too: from 0.2 to 0.4 the first step is 0.202
    let events = [asked(S, own("0.5"), 0, 0), asked(2 * S, fog("0.2"), 0, 0), asked(3 * S, own("0.4"), 0, S)];
    assert_eq!(values(&run(make, &events), &fog_of("lamp.a"))[1], (3 * S + 10 * MS, dec("0.202")));
}

/// A part changed a value of its own port. Before the event: that is the value to go back to. In the middle of it: it still goes back to the value
/// that was read (point 3).
fn a_part_changes_its_own_port(make: Make) {
    let glare = Target::Port { port: port("lamp.a"), key: "glare".into() };
    let mut source = source(make, &[asked(10 * S, set(glare.clone(), dec("7")), 5 * S, 0)]);
    source.now_is(&port("lamp.a"), "glare", &dec("3"));
    let mut seen = Seen::default();
    go(&mut *source, 12 * S, &mut seen);
    source.now_is(&port("lamp.a"), "glare", &dec("4"));
    go(&mut *source, END, &mut seen);
    assert_eq!(values(&seen, &glare), [(10 * S, dec("7")), (15 * S, dec("3"))]);
}

// ---- the order, the numbers, the end ---------------------------------------------------------------------------------------------------

/// Inside one instant: first all undos, then the new events; each group by the full name of what it changes. The file has them in another order.
fn the_order_of_one_instant(make: Make) {
    let cut = |link: &str| Verb::Cut { link: link.into() };
    let glare = set(Target::Port { port: port("lamp.a"), key: "glare".into() }, dec("7"));
    let zeta = set(key("zeta", "fog"), dec("0.9"));
    let off = Verb::PowerOff { part: "lamp".into() };
    let events = [
        asked(5 * S, cut("zeta"), 0, 0),
        asked(5 * S, glare.clone(), 0, 0),
        asked(5 * S, off.clone(), 0, 0),
        asked(5 * S, fog("0.7"), 0, 0),
        asked(3 * S, zeta, 2 * S, 0),
        asked(2 * S, cut("beam"), 3 * S, 0),
    ];
    let seen = run(make, &events);
    let now: Vec<_> = seen.events.iter().filter(|(at, ..)| *at == 5 * S).map(|(_, phase, does)| (*phase, does.clone())).collect();
    let expected = [
        (Phase::Undo, Verb::Restore { link: "beam".into() }.does()),
        (Phase::Undo, set(key("zeta", "fog"), dec("0.1")).does()),
        (Phase::Do, fog("0.7").does()),
        (Phase::Do, off.does()),
        (Phase::Do, glare.does()),
        (Phase::Do, cut("zeta").does()),
    ];
    assert_eq!(now, expected);
}

/// The numbers count from 0 as the moments come, not as the file or the clicks come. A click that comes in between moves the later ones.
fn numbers(make: Make) {
    let note = |text: &str| Verb::Note { text: text.into() };
    let mut source = source(make, &[asked(60 * S, note("c"), 0, 0), asked(10 * S, note("a"), 0, 0)]);
    let mut seen = Seen::default();
    go(&mut *source, 20 * S, &mut seen);
    assert_eq!(source.add(hand_at(30 * S, note("b")), Some(t(20 * S))), Ok(t(30 * S)));
    go(&mut *source, END, &mut seen);
    let expected = [(10 * S, 0, note("a")), (30 * S, 1, note("b")), (60 * S, 2, note("c"))];
    assert_eq!(seen.asked, expected);
    assert_eq!(seen.events.iter().map(|(_, _, does)| does.clone()).collect::<Vec<_>>(), expected.map(|(_, _, verb)| verb.does()));
}

/// Events that begin in one instant are numbered in the order of the list of the project: by the full name of what they change, then by the word of the
/// verb, then by the sender, one for all first. Not as they were asked for. So a click keeps its number when its line is written into the project file.
///
/// Here the link `beam`, the part `beam` and a note with the text `beam` have one name, so the words decide: cut, note, power_off.
fn numbers_of_one_instant(make: Make) {
    let of = |sender: Option<Sender>| set(Target::Link { link: "zeta".into(), key: "fog".into(), from: sender }, dec("0.9"));
    let right = [
        Verb::Cut { link: "beam".into() },
        Verb::Note { text: "beam".into() },
        Verb::PowerOff { part: "beam".into() },
        fog("0.7"),
        Verb::PowerOff { part: "lamp".into() },
        Verb::Unplug { port: port("lamp.a") },
        set(Target::Port { port: port("lamp.a"), key: "glare".into() }, dec("7")),
        set(Target::Setting { part: "lamp".into(), key: "bright".into() }, whole(7)),
        of(Some(Sender::Port(port("lamp.a")))),
        of(Some(Sender::Port(port("lamp2.a")))),
    ];
    let expected: Vec<_> = right.iter().enumerate().map(|(n, verb)| (5 * S, n as u64, verb.clone())).collect();
    let does: Vec<_> = right.iter().enumerate().map(|(n, verb)| (n as u64, verb.does())).collect();
    let check = |seen: &Seen, what: &str| {
        assert_eq!(seen.asked, expected, "{what}");
        assert_eq!(seen.numbers.iter().copied().zip(seen.events.iter().map(|e| e.2.clone())).collect::<Vec<_>>(), does, "{what}");
    };
    // From the file, in each of the orders that begin somewhere else, forwards and backwards
    for k in 0..right.len() {
        let mut list: Vec<Asked> = right.iter().map(|verb| asked(5 * S, verb.clone(), 0, 0)).collect();
        list.rotate_left(k);
        check(&run(make, &list), "from the file");
        list.reverse();
        check(&run(make, &list), "from the file, backwards");
        // The second half comes by hand during the run
        let (file, clicks) = list.split_at(right.len() / 2);
        let mut source = source(make, file);
        for click in clicks {
            assert_eq!(source.add(hand_at(5 * S, click.verb.clone()), Some(t(S))), Ok(t(5 * S)));
        }
        let mut seen = Seen::default();
        go(&mut *source, END, &mut seen);
        check(&seen, "half of it by hand");
    }
    // They go on with the next instant
    let list = [asked(6 * S, of(None), 0, 0), asked(5 * S, of(Some(Sender::Port(port("lamp.a")))), 0, 0), asked(5 * S, fog("0.1"), 0, 0)];
    assert_eq!(run(make, &list).asked.iter().map(|(at, n, _)| (*at, *n)).collect::<Vec<_>>(), [(5 * S, 0), (5 * S, 1), (6 * S, 2)]);
}

/// Point 5: an event at the end counts, one after it does nothing and stands in `too_late`. An event at 0 counts.
fn the_ends_of_the_run(make: Make) {
    let late = asked(END + 1, fog("0.3"), 0, 0);
    let events = [asked(0, fog("0.1"), 0, 0), late.clone(), asked(END, fog("0.2"), 0, 0)];
    assert_eq!(source(make, &events).too_late(), [late]);
    assert_eq!(fogs(&run(make, &events)), [(0, dec("0.1")), (END, dec("0.2"))]);
}

/// What makes no sense is refused before the run: the checker finds it before, with the place in the file.
fn a_list_that_makes_no_sense(make: Make) {
    let new = |events: &[Asked]| make(events.to_vec(), present(), t(END), t(MS)).map(|_| ());
    let slope = |to: Value, on: Target, lasts| asked(S, set(on, to), lasts, S);
    for (what, events) in [
        ("two at one moment", vec![asked(S, fog("0.1"), 0, 0), asked(S, fog("0.2"), 0, 0)]),
        ("one in the time of another", vec![asked(S, fog("0.1"), 5 * S, 0), asked(3 * S, fog("0.2"), 0, 0)]),
        ("at the last step of a slope", vec![asked(S, fog("0.1"), 0, S), asked(2 * S, fog("0.2"), 0, 0)]),
        ("a cut and a repair at once", vec![asked(S, Verb::Cut { link: "beam".into() }, 0, 0), asked(S, Verb::Restore { link: "beam".into() }, 0, 0)]),
        ("no moment", vec![click(By::Scenario, fog("0.1"))]),
        ("a key that nothing has", vec![asked(S, set(key("beam", "rain"), dec("1")), 0, 0)]),
        ("a slope of a text", vec![slope("blue".into(), key("beam", "colour"), 0)]),
        ("a slope of a switch", vec![slope(true.into(), Target::Setting { part: "lamp".into(), key: "on".into() }, 0)]),
        ("`for` as long as `over`", vec![slope(dec("1"), key("beam", "fog"), S)]),
        ("`for` shorter than `over`", vec![slope(dec("1"), key("beam", "fog"), S / 2)]),
    ] {
        assert!(new(&events).is_err(), "{what}");
    }
    assert_eq!(new(&[asked(S, fog("0.1"), 2 * S, 0), asked(3 * S, fog("0.2"), 0, 0)]), Ok(()), "an event with `for` ends just before its last moment");
}

// ---- point 4: what is asked for during the run -----------------------------------------------------------------------------------------

/// The sentence says what is in the way. After a refusal nothing has changed.
fn refused_in_the_time_of_another(make: Make) {
    let mut source = source(make, &[asked(60 * S, fog("0.5"), 10 * S, 0)]);
    let mut seen = Seen::default();
    go(&mut *source, 65 * S, &mut seen);
    let said = source.add(click(By::Hand, fog("0.1")), Some(t(65 * S))).unwrap_err().to_string();
    assert!(said.contains("beam.fog is changed until 70 s by the event at 60 s"), "{said}");
    // Another key of the link is another thing, and so is its cut
    assert_eq!(source.add(click(By::Hand, set(key("beam", "wait"), whole(7))), Some(t(65 * S))), Ok(t(65 * S + 1)));
    assert_eq!(source.add(click(By::Hand, Verb::Cut { link: "beam".into() }), Some(t(65 * S))), Ok(t(65 * S + 1)));
    // At 70 s the undo goes first, so that moment is free
    assert_eq!(source.add(hand_at(70 * S, fog("0.1")), Some(t(66 * S))), Ok(t(70 * S)));
    go(&mut *source, END, &mut seen);
    assert_eq!(fogs(&seen), [(60 * S, dec("0.5")), (70 * S, dec("0")), (70 * S, dec("0.1"))]);
}

/// It also looks at what the file does later: a click for 10 s at 55 s would last into the event of 60 s.
fn refused_because_of_what_comes(make: Make) {
    let mut source = source(make, &[asked(60 * S, fog("0.5"), 0, 0)]);
    let long = |lasts: u64| lasting(hand_at(55 * S, fog("0.1")), lasts);
    let said = source.add(long(10 * S), Some(t(50 * S))).unwrap_err().to_string();
    assert!(said.contains("beam.fog") && said.contains("60 s"), "{said}");
    assert_eq!(source.add(long(5 * S), Some(t(50 * S))), Ok(t(55 * S)), "it ends just before 60 s");
    let mut seen = Seen::default();
    go(&mut *source, END, &mut seen);
    assert_eq!(fogs(&seen), [(55 * S, dec("0.1")), (60 * S, dec("0")), (60 * S, dec("0.5"))]);
}

/// Two clicks on one thing while the run is paused, without a moment and with the same one: the second takes effect 1 ns after the first. Also a
/// click at the very moment of an event of the file.
fn two_clicks_at_one_moment(make: Make) {
    let mut source = source(make, &[asked(60 * S, fog("0.9"), 0, 0)]);
    let mut add = |asked: Asked| source.add(asked, Some(t(10 * S)));
    let clicks = ["0.1", "0.2", "0.3"].map(|v| add(click(By::Hand, fog(v))));
    assert_eq!(clicks, [1, 2, 3].map(|ns| Ok(t(10 * S + ns))));
    let with_time = ["0.4", "0.5"].map(|v| add(hand_at(20 * S, fog(v))));
    assert_eq!(with_time, [Ok(t(20 * S)), Ok(t(20 * S + 1))]);
    assert_eq!(add(hand_at(60 * S, fog("0.6"))), Ok(t(60 * S + 1)));
    let mut seen = Seen::default();
    go(&mut *source, END, &mut seen);
    let last: Vec<_> = fogs(&seen).into_iter().skip(5).collect();
    assert_eq!(last, [(60 * S, dec("0.9")), (60 * S + 1, dec("0.6"))]);
}

/// The first moment is the one after the last instant that is over; before the first instant it is 0. A given moment that is over is refused, and so is
/// one after the end.
fn the_earliest_moment_by_hand(make: Make) {
    let new = || source(make, &[]);
    assert_eq!(new().add(click(By::Hand, fog("0.1")), None), Ok(t(0)));
    assert_eq!(new().add(click(By::Hand, fog("0.1")), Some(t(0))), Ok(t(1)));
    assert!(new().add(hand_at(5 * S, fog("0.1")), Some(t(5 * S))).is_err(), "it is over");
    assert_eq!(new().add(hand_at(END, fog("0.1")), Some(t(5 * S))), Ok(t(END)));
    for (asked, after) in [(hand_at(END + 1, fog("0.1")), 5 * S), (click(By::Hand, fog("0.1")), END)] {
        let mut source = new();
        let said = source.add(asked, Some(t(after))).unwrap_err().to_string();
        assert!(said.contains("the run is over then"), "{said}");
        assert_eq!(source.next(), None, "no record is made of it");
    }
    assert!(new().add(click(By::Hand, set(key("beam", "rain"), dec("1"))), None).is_err(), "a key that nothing has");
}

/// A script: its event takes effect the reaction time after the instant of which it was told, 1 ms here and 2 ms there; not earlier, also not if it
/// says so. What it asks before it has seen anything can take effect at 0. Its moment is exact: a clash is refused and not moved.
fn the_reaction_time_of_a_script(make: Make) {
    let new = |reaction: u64| make(vec![], present(), t(END), t(reaction)).unwrap();
    assert_eq!(new(MS).add(click(By::Script, fog("0.1")), Some(t(5 * S))), Ok(t(5 * S + MS)));
    assert_eq!(new(2 * MS).add(click(By::Script, fog("0.1")), Some(t(5 * S))), Ok(t(5 * S + 2 * MS)));
    assert_eq!(new(MS).add(click(By::Script, fog("0.1")), None), Ok(t(0)));
    assert!(new(MS).add(script_at(5 * S + MS - 1, fog("0.1")), Some(t(5 * S))).is_err());
    let mut source = new(MS);
    assert_eq!(source.add(script_at(5 * S + MS, fog("0.1")), Some(t(5 * S))), Ok(t(5 * S + MS)));
    assert!(source.add(script_at(5 * S + MS, fog("0.2")), Some(t(5 * S))).is_err(), "exact, so refused");
    // Two without a moment on one thing: the second 1 ns after the first
    let mut source = new(MS);
    let both = ["0.1", "0.2"].map(|v| source.add(click(By::Script, fog(v)), Some(t(5 * S))));
    assert_eq!(both, [Ok(t(5 * S + MS)), Ok(t(5 * S + MS + 1))]);
}

/// What a person asks for lasts as an event of the file does: `for`, `over` and the record.
fn a_click_with_an_end(make: Make) {
    let mut source = source(make, &[]);
    let click = lasting(click(By::Hand, Verb::Cut { link: "beam".into() }), 2 * S);
    assert_eq!(source.add(click, Some(t(S))), Ok(t(S + 1)));
    let mut seen = Seen::default();
    go(&mut *source, END, &mut seen);
    let cut = |verb: Verb| verb.does();
    let expected = [(S + 1, Phase::Do, cut(Verb::Cut { link: "beam".into() })), (3 * S + 1, Phase::Undo, cut(Verb::Restore { link: "beam".into() }))];
    assert_eq!(seen.events, expected);
}

const RULES: [Rule; 27] = [
    back_again,
    back_to_what_a_person_set,
    an_undo_before_a_new_event,
    opposite_events,
    power_that_is_there,
    a_hundred_steps,
    steps_in_short_times,
    steps_of_whole_numbers,
    a_slope_that_ends,
    one_sender,
    a_value_for_all_goes_back,
    a_slope_for_all_goes_back,
    no_undo_for_nothing,
    an_own_value_after_its_own_for,
    back_to_the_value_for_all,
    a_part_changes_its_own_port,
    the_order_of_one_instant,
    numbers,
    numbers_of_one_instant,
    the_ends_of_the_run,
    a_list_that_makes_no_sense,
    refused_in_the_time_of_another,
    refused_because_of_what_comes,
    two_clicks_at_one_moment,
    the_earliest_moment_by_hand,
    the_reaction_time_of_a_script,
    a_click_with_an_end,
];

mod product {
    use super::*;

    impl Source for Schedule {
        fn too_late(&self) -> Vec<Asked> {
            Schedule::too_late(self)
        }
    }

    fn real(events: Vec<Asked>, present: Present, end: Time, reaction: Time) -> Result<Box<dyn Source>, String> {
        Schedule::new(events, present, end, reaction).map(|s| Box::new(s) as Box<dyn Source>).map_err(|e| e.to_string())
    }

    #[test]
    #[ignore = "waits for W8a"]
    fn back_again() {
        super::back_again(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn back_to_what_a_person_set() {
        super::back_to_what_a_person_set(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn an_undo_before_a_new_event() {
        super::an_undo_before_a_new_event(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn opposite_events() {
        super::opposite_events(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn power_that_is_there() {
        super::power_that_is_there(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn a_hundred_steps() {
        super::a_hundred_steps(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn steps_in_short_times() {
        super::steps_in_short_times(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn steps_of_whole_numbers() {
        super::steps_of_whole_numbers(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn a_slope_that_ends() {
        super::a_slope_that_ends(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn one_sender() {
        super::one_sender(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn a_value_for_all_goes_back() {
        super::a_value_for_all_goes_back(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn a_slope_for_all_goes_back() {
        super::a_slope_for_all_goes_back(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn no_undo_for_nothing() {
        super::no_undo_for_nothing(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn an_own_value_after_its_own_for() {
        super::an_own_value_after_its_own_for(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn back_to_the_value_for_all() {
        super::back_to_the_value_for_all(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn a_part_changes_its_own_port() {
        super::a_part_changes_its_own_port(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn the_order_of_one_instant() {
        super::the_order_of_one_instant(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn numbers() {
        super::numbers(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn numbers_of_one_instant() {
        super::numbers_of_one_instant(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn the_ends_of_the_run() {
        super::the_ends_of_the_run(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn a_list_that_makes_no_sense() {
        super::a_list_that_makes_no_sense(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn refused_in_the_time_of_another() {
        super::refused_in_the_time_of_another(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn refused_because_of_what_comes() {
        super::refused_because_of_what_comes(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn two_clicks_at_one_moment() {
        super::two_clicks_at_one_moment(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn the_earliest_moment_by_hand() {
        super::the_earliest_moment_by_hand(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn the_reaction_time_of_a_script() {
        super::the_reaction_time_of_a_script(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn a_click_with_an_end() {
        super::a_click_with_an_end(&real);
    }
}

// ---- the controls ----------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    NeverGoesBack,
    BackToTheProject,
    NewBeforeUndo,
    UndoesWhatWasSoBefore,
    PowerOnIsARestart,
    FirstStepAtOnce,
    EveryStepOfOneMoment,
    AStepAtTheMomentItself,
    RoundsTheTimeOfAStep,
    HalfToEven,
    RoundsTheDifference,
    EndCountsFromTheLastStep,
    ForgetsTheSender,
    IgnoresTheParts,
    ReadsAgainAtTheEnd,
    OrderOfTheFile,
    NumbersOfTheFile,
    TakesWhatIsTooLate,
    EndIsTooLate,
    TakesEveryList,
    LooksOnlyBack,
    LooksOnlyAtNow,
    MovesNothing,
    MovesScripts,
    NoReactionTime,
    SaysNothing,
    TakesTheMomentOfNow,
    OnlyForAllGoesBack,
    SendersGoBackFirst,
    SendersInTheOrderOfTheirEvents,
    UndoWithAnotherNumber,
    UndoForEverySender,
    BackToAnOlderOwnValue,
    OwnForEndsTheOwnValue,
    NumbersAsAsked,
    NumbersByTheNameOnly,
    WordsInTheOrderOfTheType,
}

/// One thing that will happen.
#[derive(Clone, Debug)]
enum Will {
    Begin(usize),
    Step(usize, u8, Value),
    /// `true`: a sender goes back to the value for all, and has none of its own any more.
    Undo(usize, Verb, bool),
}

/// A source for the tests, slow and plain.
struct Model {
    wrong: Wrong,
    /// Each with its moment.
    all: Vec<Asked>,
    /// The senders that ever had a value of their own.
    senders: Vec<Target>,
    numbers: Vec<Option<u64>>,
    next_number: u64,
    will: Vec<(u64, Will)>,
    project: Vec<(Target, Value)>,
    now: Vec<(Target, Value)>,
    /// `cut beam`, `off lamp`, `out lamp.a`.
    down: BTreeSet<String>,
    end: u64,
    reaction: u64,
}

/// The full name of what it changes.
fn name(verb: &Verb) -> String {
    let text = |p: &PortName| format!("{}.{}", p.part(), p.port());
    match verb {
        Verb::Set { on, .. } => match on {
            Target::Link { link, key, .. } => format!("{link}.{key}"),
            Target::Setting { part, key } | Target::Fault { part, key } => format!("{part}.{key}"),
            Target::Port { port, key } => format!("{}.{key}", text(port)),
            _ => panic!(),
        },
        Verb::Cut { link: n } | Verb::Restore { link: n } => n.clone(),
        Verb::PowerOff { part: n } | Verb::PowerOn { part: n } | Verb::Restart { part: n } => n.clone(),
        Verb::Unplug { port } | Verb::PlugIn { port } => text(port),
        Verb::Note { text } => text.clone(),
        _ => String::new(),
    }
}

/// The word of the project file.
fn word(verb: &Verb) -> &'static str {
    match verb {
        Verb::Set { .. } => "set",
        Verb::Cut { .. } => "cut",
        Verb::Restore { .. } => "restore",
        Verb::PowerOff { .. } => "power_off",
        Verb::PowerOn { .. } => "power_on",
        Verb::Restart { .. } => "restart",
        Verb::Unplug { .. } => "unplug",
        Verb::PlugIn { .. } => "plug_in",
        Verb::Note { .. } => "note",
        other => panic!("{other:?}"),
    }
}

/// The name of the sender for which it counts; none for all.
fn sender_of(on: &Target) -> Option<String> {
    match on {
        Target::Link { from: Some(Sender::Port(p)), .. } => Some(format!("{}.{}", p.part(), p.port())),
        _ => None,
    }
}

/// One key of one link, whoever sends.
fn same_key(a: &Target, b: &Target) -> bool {
    matches!((a, b), (Target::Link { link: l, key: k, .. }, Target::Link { link: m, key: n, .. }) if (l, k) == (m, n))
}

/// `a + (b - a) · k / 100` for exact decimals, with six digits after the point: enough for these tests.
fn part_of_the_way(wrong: Wrong, a: &Value, b: &Value, k: i128) -> Value {
    match (a, b) {
        (Value::Whole(a), Value::Whole(b)) => {
            let (a, b) = (i128::from(i64::from(*a)), i128::from(i64::from(*b)));
            let round = |n: i128| {
                let (whole, rest) = (n / 100, (n % 100).abs());
                let up = rest > 50 || (rest == 50 && (wrong != Wrong::HalfToEven || whole % 2 != 0));
                whole + if up { n.signum() } else { 0 }
            };
            let n = if wrong == Wrong::RoundsTheDifference { a + round((b - a) * k) } else { round(a * 100 + (b - a) * k) };
            whole(n as i64)
        }
        (Value::Decimal(a), Value::Decimal(b)) => {
            let millionths = |d: &ExactDecimal| (d.to_string().parse::<f64>().unwrap() * 1e6).round() as i128;
            let (a, b) = (millionths(a), millionths(b));
            let n = a + (b - a) * k / 100;
            assert!(n >= 0);
            dec(&format!("{}.{:06}", n / 1_000_000, n % 1_000_000))
        }
        _ => panic!("a slope of {a:?}"),
    }
}

impl Model {
    fn read(list: &[(Target, Value)], on: &Target) -> Option<Value> {
        let find = |on: &Target| list.iter().find(|(t, _)| t == on).map(|(_, v)| v.clone());
        let for_all = || match on {
            Target::Link { link, key, .. } => find(&Target::Link { link: link.clone(), key: key.clone(), from: None }),
            _ => None,
        };
        find(on).or_else(for_all)
    }

    /// A value for all takes the place of those of single senders.
    fn write(&mut self, on: &Target, value: Value) {
        let all = matches!(on, Target::Link { from: None, .. }) && self.wrong != Wrong::BackToAnOlderOwnValue;
        self.now.retain(|(t, _)| t != on && !(all && same_key(t, on)));
        self.now.push((on.clone(), value));
        if matches!(on, Target::Link { from: Some(_), .. }) && !self.senders.contains(on) {
            self.senders.push(on.clone());
        }
    }

    /// What this has to go back to: the thing itself, and for a value for all also each sender with one of its own.
    fn before(&self, on: &Target) -> Vec<(Verb, bool)> {
        let list = if self.wrong == Wrong::BackToTheProject { &self.project } else { &self.now };
        let own = |on: &Target| list.iter().any(|(t, _)| t == on);
        let mut back: Vec<(Verb, bool)> = Model::read(list, on).map(|to| (set(on.clone(), to), !own(on))).into_iter().collect();
        if !matches!(on, Target::Link { from: None, .. }) || self.wrong == Wrong::OnlyForAllGoesBack {
            return back;
        }
        let mut senders: Vec<Target> = self.senders.iter().filter(|s| same_key(s, on) && (own(s) || self.wrong == Wrong::UndoForEverySender)).cloned().collect();
        if self.wrong != Wrong::SendersInTheOrderOfTheirEvents {
            senders.sort_by_key(sender_of);
        }
        let senders = senders.into_iter().filter_map(|s| Some((set(s.clone(), Model::read(list, &s)?), !own(&s))));
        if self.wrong == Wrong::SendersGoBackFirst {
            senders.chain(back).collect()
        } else {
            back.extend(senders);
            back
        }
    }

    /// Does it as the engine will. Gives the undos that belong to it: none if nothing changes.
    fn apply(&mut self, verb: &Verb) -> Vec<(Verb, bool)> {
        let back = match verb {
            Verb::Set { on, to } => {
                let back = self.before(on);
                self.write(on, to.clone());
                return back;
            }
            Verb::Cut { link } => (self.down.insert(format!("cut {link}")), Verb::Restore { link: link.clone() }),
            Verb::Unplug { port } => (self.down.insert(format!("out {}", name(verb))), Verb::PlugIn { port: port.clone() }),
            Verb::PowerOff { part } => (self.down.insert(format!("off {part}")), Verb::PowerOn { part: part.clone() }),
            Verb::Restore { link } => (self.down.remove(&format!("cut {link}")), Verb::Cut { link: link.clone() }),
            Verb::PlugIn { port } => (self.down.remove(&format!("out {}", name(verb))), Verb::Unplug { port: port.clone() }),
            Verb::PowerOn { part } | Verb::Restart { part } => (self.down.remove(&format!("off {part}")), Verb::PowerOff { part: part.clone() }),
            _ => return vec![],
        };
        if back.0 || self.wrong == Wrong::UndoesWhatWasSoBefore { vec![(back.1, false)] } else { vec![] }
    }

    fn check(&self, asked: &Asked) -> Result<(), String> {
        if let Verb::Set { on, .. } = &asked.verb {
            let value = Model::read(&self.now, on).ok_or(format!("{} is nothing that can be set", name(&asked.verb)))?;
            if asked.over.is_some() && !matches!(value, Value::Whole(_) | Value::Decimal(_)) {
                return Err("`over` needs a number".into());
            }
        }
        match (asked.lasts, asked.over) {
            (Some(lasts), Some(over)) if lasts <= over => Err("`for` must be longer than `over`".into()),
            _ => Ok(()),
        }
    }

    fn put(&mut self, asked: Asked) {
        let at = asked.at.unwrap().ns();
        if at <= self.end && !(at == self.end && self.wrong == Wrong::EndIsTooLate) || self.wrong == Wrong::TakesWhatIsTooLate {
            self.will.push((at.min(self.end), Will::Begin(self.all.len())));
        }
        self.numbers.push(None);
        self.all.push(asked);
    }
}

impl EventSource for Model {
    fn next(&self) -> Option<Time> {
        self.will.iter().map(|(at, _)| *at).min().map(t)
    }

    fn take(&mut self, time: Time, records: &mut Vec<AskedRecord>, out: &mut Vec<Event>) {
        let now = time.ns();
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.will).into_iter().partition(|(at, _)| *at == now);
        self.will = later;
        let (undos, mut others): (Vec<_>, Vec<_>) = due.into_iter().map(|(_, w)| w).partition(|w| matches!(w, Will::Undo(..)));
        let place = |all: &[Asked], numbers: &[Option<u64>], w: &Will| match w {
            Will::Begin(i) | Will::Step(i, ..) | Will::Undo(i, ..) => (name(&all[*i].verb), numbers[*i]),
        };
        let mut undos = undos;
        undos.sort_by_key(|w| place(&self.all, &self.numbers, w));
        // Numbers in the order of the list of the project
        let mut new: Vec<usize> = others.iter().filter_map(|w| if let Will::Begin(i) = w { Some(*i) } else { None }).collect();
        new.sort_by_key(|i| {
            let verb = &self.all[*i].verb;
            let sender = if let Verb::Set { on, .. } = verb { sender_of(on) } else { None };
            let of_the_type = ["set", "cut", "restore", "power_off", "power_on", "restart", "unplug", "plug_in", "note"].iter().position(|w| *w == word(verb));
            match self.wrong {
                Wrong::NumbersAsAsked | Wrong::NumbersOfTheFile => (String::new(), None, "", None, *i),
                Wrong::NumbersByTheNameOnly => (name(verb), None, "", None, *i),
                Wrong::WordsInTheOrderOfTheType => (name(verb), of_the_type, "", sender, *i),
                _ => (name(verb), None, word(verb), sender, *i),
            }
        });
        for i in new {
            let number = if self.wrong == Wrong::NumbersOfTheFile { i as u64 } else { self.next_number };
            self.next_number += 1;
            self.numbers[i] = Some(number);
            records.push(AskedRecord::new(time, Count::new(number).unwrap(), self.all[i].clone()));
        }
        if self.wrong != Wrong::OrderOfTheFile {
            others.sort_by_key(|w| place(&self.all, &self.numbers, w));
        }
        let order = if self.wrong == Wrong::NewBeforeUndo { [others, undos].concat() } else { [undos, others].concat() };
        for w in order {
            let (i, phase, verb) = match w {
                Will::Undo(i, verb, to_all) => {
                    self.apply(&verb);
                    // The value is right, but nobody knows any more that it is the sender's own
                    let forgets = self.wrong == Wrong::OwnForEndsTheOwnValue && matches!(&self.all[i].verb, Verb::Set { on, .. } if sender_of(on).is_some());
                    if let (true, Verb::Set { on, .. }) = (to_all || forgets, &verb) {
                        self.now.retain(|(t, _)| t != on);
                    }
                    (i, Phase::Undo, verb)
                }
                Will::Step(i, k, value) => {
                    let Verb::Set { on, .. } = self.all[i].verb.clone() else { panic!() };
                    self.write(&on, value.clone());
                    (i, Phase::Step(k), set(on, value))
                }
                Will::Begin(i) => {
                    let asked = self.all[i].clone();
                    let wrong = self.wrong;
                    let ends = |over: u64| asked.lasts.map(|l| now + l.ns() + if wrong == Wrong::EndCountsFromTheLastStep { over } else { 0 });
                    if let (Some(over), Verb::Set { on, to }) = (asked.over, &asked.verb) {
                        let from = Model::read(&self.now, on).unwrap();
                        let mut steps: Vec<(u64, Will)> = vec![];
                        for k in 1..=100u64 {
                            let long = u128::from(over.ns()) * u128::from(k);
                            let long = if self.wrong == Wrong::RoundsTheTimeOfAStep { (long + 50) / 100 } else { long / 100 } as u64;
                            let long = if self.wrong == Wrong::FirstStepAtOnce { over.ns() * (k - 1) / 99 } else { long };
                            let step = Will::Step(i, k as u8, part_of_the_way(self.wrong, &from, to, k.into()));
                            if long == 0 && self.wrong != Wrong::FirstStepAtOnce {
                                if let (Wrong::AStepAtTheMomentItself, Will::Step(_, k, value)) = (self.wrong, step) {
                                    let number = Count::new(self.numbers[i].unwrap()).unwrap();
                                    out.push(Event::new(time, asked.by, number, Phase::Step(k), set(on.clone(), value).does()));
                                }
                                continue;
                            }
                            if steps.last().is_some_and(|(at, _)| *at == now + long) && self.wrong != Wrong::EveryStepOfOneMoment {
                                steps.pop();
                            }
                            steps.push((now + long.max(1), step));
                        }
                        self.will.extend(steps);
                        if let Some(end) = ends(over.ns()) {
                            self.will.extend(self.before(on).into_iter().map(|(verb, to_all)| (end, Will::Undo(i, verb, to_all))));
                        }
                        continue;
                    }
                    let back = if self.wrong == Wrong::ForgetsTheSender && matches!(&asked.verb, Verb::Set { on: Target::Link { from: Some(_), .. }, .. }) {
                        let Verb::Set { on, .. } = &asked.verb else { panic!() };
                        vec![(set(on.clone(), dec("0")), false)]
                    } else {
                        self.apply(&asked.verb)
                    };
                    if self.wrong == Wrong::PowerOnIsARestart && matches!(asked.verb, Verb::PowerOn { .. }) {
                        self.down.insert(format!("off {}", name(&asked.verb)));
                    }
                    if let (Some(end), true) = (ends(0), self.wrong != Wrong::NeverGoesBack) {
                        self.will.extend(back.into_iter().map(|(verb, to_all)| (end, Will::Undo(i, verb, to_all))));
                    }
                    (i, Phase::Do, asked.verb)
                }
            };
            let by = self.all[i].by;
            let mut number = self.numbers[i].unwrap();
            if self.wrong == Wrong::UndoWithAnotherNumber && phase == Phase::Undo && matches!(&verb, Verb::Set { on: Target::Link { from: Some(_), .. }, .. }) {
                // One that was given before, so that only the number itself is wrong
                number = number.saturating_sub(1);
            }
            out.push(Event::new(time, by, Count::new(number).unwrap(), phase, verb.does()));
        }
        let end = self.end;
        self.will.retain(|(at, _)| *at <= end);
    }

    fn add(&mut self, mut asked: Asked, after: Option<Time>) -> Result<Time, ChangeError> {
        let refuse = |why: String| Err(ChangeError::new(why));
        if let Err(why) = self.check(&asked) {
            return refuse(why);
        }
        let script = asked.by == By::Script;
        let wait = if script && self.wrong != Wrong::NoReactionTime { self.reaction } else { u64::from(self.wrong != Wrong::TakesTheMomentOfNow) };
        let first = after.map_or(0, |a| a.ns() + wait);
        let given = asked.at.map(Time::ns);
        if given.is_some_and(|at| at < first) {
            return refuse(format!("{} is over", given.unwrap()));
        }
        let mut at = given.unwrap_or(first);
        let seconds = |ns: u64| format!("{} s", ns as f64 / 1e9);
        loop {
            if at > self.end {
                return refuse("the run is over then".into());
            }
            asked.at = Some(t(at));
            let known = self.all.iter().enumerate().filter(|(i, _)| match self.wrong {
                Wrong::LooksOnlyBack => self.numbers[*i].is_some(),
                Wrong::LooksOnlyAtNow => self.numbers[*i].is_none(),
                _ => true,
            });
            let mut list: Vec<Asked> = known.map(|(_, a)| a.clone()).collect();
            list.push(asked.clone());
            let new = list.len() - 1;
            let Some((a, b)) = overlap(&list) else { break };
            let other = &list[if a == new { b } else { a }];
            let begins = other.at.unwrap().ns();
            let moves = (!script || given.is_none() || self.wrong == Wrong::MovesScripts) && self.wrong != Wrong::MovesNothing;
            if begins == at && other.lasts.is_none() && other.over.is_none() && moves {
                at += 1;
                continue;
            }
            if self.wrong == Wrong::SaysNothing {
                return refuse("something is in the way".into());
            }
            let ends = begins + other.lasts.or(other.over).map_or(0, |l| l.ns());
            return refuse(format!("{} is changed until {} by the event at {}", name(&other.verb), seconds(ends), seconds(begins)));
        }
        self.put(asked);
        Ok(t(at))
    }

    fn now_is(&mut self, port: &PortName, key: &str, value: &Value) {
        if self.wrong == Wrong::IgnoresTheParts {
            return;
        }
        let on = Target::Port { port: port.clone(), key: key.into() };
        self.write(&on, value.clone());
        if self.wrong == Wrong::ReadsAgainAtTheEnd {
            for (_, w) in &mut self.will {
                if let Will::Undo(_, Verb::Set { to, .. }, _) = w {
                    *to = value.clone();
                }
            }
        }
    }
}

impl Source for Model {
    fn too_late(&self) -> Vec<Asked> {
        self.all.iter().filter(|a| a.at.unwrap().ns() > self.end).cloned().collect()
    }
}

fn model(wrong: Wrong) -> impl Fn(Vec<Asked>, Present, Time, Time) -> Result<Box<dyn Source>, String> {
    move |events, present, end, reaction| {
        let down = present.off.iter().map(|p| format!("off {p}")).collect();
        let (project, now) = (present.values.clone(), present.values);
        let mut m = Model { wrong, all: vec![], senders: vec![], numbers: vec![], next_number: 0, will: vec![], project, now, down, end: end.ns(), reaction: reaction.ns() };
        if wrong != Wrong::TakesEveryList {
            if let Some((a, b)) = overlap(&events) {
                return Err(format!("the events {a} and {b} change one thing at one time"));
            }
            for e in &events {
                m.check(e)?;
                e.at.ok_or("no moment")?;
            }
        }
        events.into_iter().filter(|e| e.at.is_some()).for_each(|e| m.put(e));
        Ok(Box::new(m) as Box<dyn Source>)
    }
}

#[test]
fn a_right_source_passes() {
    for rule in RULES {
        rule(&model(Wrong::Nothing));
    }
}

#[test]
fn every_wrong_source_is_caught() {
    let cases: [(Wrong, Rule); 43] = [
        (Wrong::NeverGoesBack, back_again),
        (Wrong::BackToTheProject, back_to_what_a_person_set),
        (Wrong::NewBeforeUndo, an_undo_before_a_new_event),
        (Wrong::UndoesWhatWasSoBefore, opposite_events),
        (Wrong::PowerOnIsARestart, power_that_is_there),
        (Wrong::FirstStepAtOnce, a_hundred_steps),
        (Wrong::EveryStepOfOneMoment, steps_in_short_times),
        (Wrong::RoundsTheTimeOfAStep, steps_in_short_times),
        (Wrong::AStepAtTheMomentItself, steps_in_short_times),
        (Wrong::HalfToEven, steps_of_whole_numbers),
        (Wrong::RoundsTheDifference, steps_of_whole_numbers),
        (Wrong::EndCountsFromTheLastStep, a_slope_that_ends),
        (Wrong::ForgetsTheSender, one_sender),
        (Wrong::IgnoresTheParts, a_part_changes_its_own_port),
        (Wrong::ReadsAgainAtTheEnd, a_part_changes_its_own_port),
        (Wrong::OrderOfTheFile, the_order_of_one_instant),
        (Wrong::NumbersOfTheFile, numbers),
        (Wrong::TakesWhatIsTooLate, the_ends_of_the_run),
        (Wrong::EndIsTooLate, the_ends_of_the_run),
        (Wrong::TakesEveryList, a_list_that_makes_no_sense),
        (Wrong::LooksOnlyBack, refused_because_of_what_comes),
        (Wrong::LooksOnlyAtNow, refused_in_the_time_of_another),
        (Wrong::SaysNothing, refused_in_the_time_of_another),
        (Wrong::MovesNothing, two_clicks_at_one_moment),
        (Wrong::MovesScripts, the_reaction_time_of_a_script),
        (Wrong::NoReactionTime, the_reaction_time_of_a_script),
        (Wrong::TakesTheMomentOfNow, the_earliest_moment_by_hand),
        (Wrong::OnlyForAllGoesBack, a_value_for_all_goes_back),
        (Wrong::OnlyForAllGoesBack, a_slope_for_all_goes_back),
        (Wrong::SendersGoBackFirst, a_value_for_all_goes_back),
        (Wrong::SendersGoBackFirst, a_slope_for_all_goes_back),
        (Wrong::SendersInTheOrderOfTheirEvents, a_value_for_all_goes_back),
        (Wrong::UndoWithAnotherNumber, a_value_for_all_goes_back),
        (Wrong::UndoForEverySender, no_undo_for_nothing),
        (Wrong::BackToAnOlderOwnValue, back_to_the_value_for_all),
        (Wrong::BackToAnOlderOwnValue, a_slope_for_all_goes_back),
        (Wrong::BackToAnOlderOwnValue, no_undo_for_nothing),
        (Wrong::OwnForEndsTheOwnValue, an_own_value_after_its_own_for),
        (Wrong::NumbersAsAsked, numbers_of_one_instant),
        (Wrong::NumbersOfTheFile, numbers_of_one_instant),
        (Wrong::NumbersByTheNameOnly, numbers_of_one_instant),
        (Wrong::WordsInTheOrderOfTheType, numbers_of_one_instant),
        (Wrong::OrderOfTheFile, numbers_of_one_instant),
    ];
    for (wrong, rule) in cases {
        let caught = std::panic::catch_unwind(|| rule(&model(wrong))).is_err();
        assert!(caught, "{wrong:?} was not caught");
    }
}
