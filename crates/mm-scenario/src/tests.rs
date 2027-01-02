//! What the rule tests in `tests/` do not ask. The names are invented, as there.

use crate::*;
use mm_contract::*;
use mm_types::{Count, ExactDecimal, LONGEST_RUN, Seed, Time};
use std::collections::BTreeMap;

const S: u64 = 1_000_000_000;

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

/// Numbers that look like luck and are the same each time.
struct Luck(u64);

impl Luck {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
}

// ---- the schedule ----------------------------------------------------------------------------------------------------------------------

fn fog(from: Option<&str>) -> Target {
    Target::Link { link: "beam".into(), key: "fog".into(), from: from.map(|name| Sender::Port(port(name))) }
}

fn set(on: Target, to: Value) -> Verb {
    Verb::Set { on, to }
}

fn asked(at: Option<u64>, by: By, verb: Verb, lasts: u64, over: u64) -> Asked {
    let mut asked = Asked::new(at.map(t), by, verb, BTreeMap::from([("note".into(), "words".into())]));
    (asked.lasts, asked.over) = ((lasts > 0).then(|| t(lasts)), (over > 0).then(|| t(over)));
    asked
}

fn present() -> Present {
    Present::new(vec![(fog(None), dec("0")), (Target::Setting { part: "lamp".into(), key: "bright".into() }, whole(50))])
}

fn schedule(events: Vec<Asked>, end: u64) -> Schedule {
    Schedule::new(events, present(), t(end), t(5)).unwrap()
}

/// All instants up to and with `until`.
fn go(source: &mut Schedule, until: u64, records: &mut Vec<AskedRecord>, events: &mut Vec<Event>) {
    while let Some(now) = source.next().filter(|now| now.ns() <= until) {
        source.take(now, records, events);
        assert!(source.next().is_none_or(|next| next > now));
    }
}

fn any_event(luck: &mut Luck, by: By) -> Asked {
    let verb = match luck.below(12) {
        0 => Verb::Cut { link: "beam".into() },
        1 => Verb::Restore { link: "beam".into() },
        2 => Verb::PowerOff { part: "lamp".into() },
        3 => Verb::PowerOn { part: "lamp".into() },
        4 => Verb::Restart { part: "lamp".into() },
        5 => Verb::Note { text: format!("note {}", luck.below(3)) },
        6 => set(Target::Setting { part: "lamp".into(), key: "bright".into() }, whole(luck.below(200) as i64 - 100)),
        7 | 8 => set(fog(Some("lamp.a")), dec(&format!("0.{}", luck.below(1000)))),
        9 => set(fog(Some("lamp.b")), dec(&format!("0.{}", luck.below(1000)))),
        _ => set(fog(None), dec(&format!("0.{}", luck.below(1000)))),
    };
    let goes_back = matches!(verb, Verb::Set { .. } | Verb::Cut { .. } | Verb::PowerOff { .. });
    let lasts = if goes_back { luck.below(3) * luck.below(20) } else { 0 };
    let over = if matches!(verb, Verb::Set { .. }) && luck.below(3) == 0 { luck.below(if lasts > 0 { lasts } else { 30 }) } else { 0 };
    asked(Some(luck.below(200)), by, verb, lasts, over)
}

/// The promise of the report: the lines of what a person did, written into the project file, give the same run. Only `by` differs. The moments here are
/// so close that many events fall on one nanosecond. Along the way: what is asked for is accepted exactly if `overlap` finds nothing in the list
/// of all events.
#[test]
fn what_a_person_did_goes_into_the_file() {
    let (mut accepted, mut refused, mut together) = (0, 0, 0);
    for round in 0..3000 {
        let mut luck = Luck(round);
        let mut file: Vec<Asked> = vec![];
        for _ in 0..luck.below(8) {
            file.push(any_event(&mut luck, By::Scenario));
            if overlap(&file).is_some() {
                file.pop();
            }
        }
        let end = 150 + luck.below(50);
        let mut live = schedule(file.clone(), end);
        let (mut records, mut events) = (vec![], vec![]);
        let mut all = file;
        for _ in 0..luck.below(12) {
            let after = luck.below(end);
            let last = events.last().map_or(0, |e: &Event| e.at.ns()).max(records.last().map_or(0, |r: &AskedRecord| r.time.ns()));
            let after = after.max(last);
            go(&mut live, after, &mut records, &mut events);
            let by = if luck.below(2) == 0 { By::Hand } else { By::Script };
            let mut new = any_event(&mut luck, by);
            new.at = (luck.below(3) > 0).then(|| t(after + luck.below(40)));
            let first = after + if by == By::Script { 5 } else { 1 };
            let given = new.at.map(Time::ns);
            let answer = live.add(new.clone(), Some(t(after)));
            if let Ok(at) = answer {
                new.at = Some(at);
                together += usize::from(all.iter().any(|other| other.at == new.at));
                all.push(new);
                assert!(at.ns() >= given.unwrap_or(first) && at.ns() <= end);
                assert!(by != By::Script || given.is_none_or(|given| given == at.ns()));
                assert_eq!(overlap(&all), None, "round {round}");
                accepted += 1;
            } else {
                // At the moment that was asked for there is something in the way
                new.at = Some(t(given.unwrap_or(first)));
                let tried = [all.clone(), vec![new.clone()]].concat();
                assert!(overlap(&tried).is_some() || new.at.unwrap().ns() > end || given.is_some_and(|given| given < first), "round {round}: {new:?}: {answer:?}");
                refused += 1;
            }
        }
        go(&mut live, end, &mut records, &mut events);

        for asked in &mut all {
            asked.by = By::Scenario;
        }
        all.sort_by_key(|asked| (asked.at, asked.verb.order()));
        let (mut records_of_file, mut events_of_file) = (vec![], vec![]);
        go(&mut schedule(all, end), end, &mut records_of_file, &mut events_of_file);
        records.iter_mut().for_each(|record| record.by = By::Scenario);
        events.iter_mut().for_each(|event| event.by = By::Scenario);
        assert_eq!(records, records_of_file, "round {round}");
        assert_eq!(events, events_of_file, "round {round}");
    }
    assert!(accepted > 3000 && refused > 3000 && together > 300, "{accepted} accepted, {refused} refused, {together} at the moment of another one");
}

/// What the link uses for each sender, by the rule of `LinkChange::Set`: what came last for it.
fn used(events: &[Event], sender: &str, until: u64) -> Value {
    let mut now = dec("0");
    for event in events.iter().filter(|event| event.at.ns() <= until) {
        if let Does::Link { change: LinkChange::Set { value, from, .. }, .. } = &event.does {
            if from.as_ref().is_none_or(|from| *from == Sender::Port(port(sender))) {
                now = value.clone();
            }
        }
    }
    now
}

/// A value for all counts for a sender with a value of its own too, and afterwards everybody is back where they were.
#[test]
fn a_value_for_all_gives_each_sender_its_own_back() {
    for over in [0, S] {
        let events = vec![
            asked(Some(S), By::Scenario, set(fog(Some("lamp.a")), dec("0.5")), 0, 0),
            asked(Some(2 * S), By::Scenario, set(fog(None), dec("0.9")), 2 * S, over),
            asked(Some(5 * S), By::Scenario, set(fog(None), dec("0.3")), 0, 0),
            asked(Some(6 * S), By::Scenario, set(fog(Some("lamp.a")), dec("0.7")), S, 0),
        ];
        let mut out = vec![];
        go(&mut schedule(events, 10 * S), 10 * S, &mut vec![], &mut out);
        let at = |time: u64| ["lamp.a", "lamp.b"].map(|sender| used(&out, sender, time));
        assert_eq!(at(S), [dec("0.5"), dec("0")]);
        assert_eq!(at(3 * S), [dec("0.9"), dec("0.9")]);
        assert_eq!(at(4 * S), [dec("0.5"), dec("0")]);
        assert_eq!(at(6 * S), [dec("0.7"), dec("0.3")]);
        assert_eq!(at(7 * S), [dec("0.3"), dec("0.3")], "not the 0.5 of long ago");
        assert!(out.iter().filter(|event| event.at == t(4 * S)).all(|event| event.phase == Phase::Undo && event.number.get() == 1));
    }
}

/// 28 digits at both ends: two more would be needed between them. The steps stay decimals, go one way, and end at the goal.
#[test]
fn a_slope_between_very_long_numbers() {
    let (low, high) = ("0.1234567890123456789012345678", "0.1234567890123456789012345999");
    let events = vec![asked(Some(0), By::Scenario, set(fog(None), dec(low)), 0, 0), asked(Some(S), By::Scenario, set(fog(None), dec(high)), 0, S)];
    let mut out = vec![];
    go(&mut schedule(events, 10 * S), 10 * S, &mut vec![], &mut out);
    let values = out.iter().map(|event| match &event.does {
        Does::Link { change: LinkChange::Set { value: Value::Decimal(value), .. }, .. } => *value,
        other => panic!("{other:?}"),
    });
    let values: Vec<ExactDecimal> = values.collect();
    assert!(values.is_sorted());
    assert_eq!((values.len(), values[100]), (101, ExactDecimal::parse(high).unwrap()));
}

/// From a number of more than 28 digits to the same number: every step is that number.
#[test]
fn a_slope_that_goes_nowhere() {
    for number in ["1.0000000000000000000000000001", "79228162514264337593543950335"] {
        let slope = asked(Some(0), By::Scenario, set(fog(None), dec(number)), 0, S);
        let mut out = vec![];
        let mut source = Schedule::new(vec![slope], Present::new(vec![(fog(None), dec(number))]), t(2 * S), t(1)).unwrap();
        go(&mut source, 2 * S, &mut vec![], &mut out);
        let same = out.iter().filter(|event| matches!(&event.does, Does::Link { change: LinkChange::Set { value, .. }, .. } if *value == dec(number)));
        assert_eq!(same.count(), 100, "{number}");
    }
}

/// A change that would go back after the end, and a slope that is not at its goal then: the end cuts both off, and nobody is asked for a later
/// instant.
#[test]
fn nothing_happens_after_the_end() {
    let slope = asked(Some(8 * S), By::Scenario, set(fog(None), dec("1")), 0, 4 * S);
    let cut = asked(Some(9 * S), By::Scenario, Verb::Cut { link: "beam".into() }, 2 * S, 0);
    let late = asked(Some(11 * S), By::Scenario, Verb::PowerOff { part: "lamp".into() }, 0, 0);
    let mut source = schedule(vec![slope, cut, late.clone()], 10 * S);
    let mut out = vec![];
    go(&mut source, 10 * S, &mut vec![], &mut out);
    assert_eq!((source.next(), source.too_late()), (None, vec![late]));
    assert_eq!(out.last().map(|event| (event.at, event.phase)), Some((t(10 * S), Phase::Step(50))));
}

#[test]
fn sentences_of_refusals() {
    let cut = || Verb::Cut { link: "beam".into() };
    let mut source = schedule(vec![asked(Some(60 * S), By::Scenario, cut(), 10 * S, 0), asked(Some(5 * S), By::Scenario, set(fog(None), dec("1")), 0, 0)], 100 * S);
    let mut say = |event: Asked, after: u64| source.add(event, Some(t(after))).unwrap_err().to_string();
    assert_eq!(say(asked(Some(65 * S), By::Hand, cut(), 0, 0), S), "the cut of beam is changed until 70 s by the event at 60 s");
    assert_eq!(say(asked(Some(55 * S), By::Hand, cut(), 6 * S, 0), S), "the cut of beam is changed until 70 s by the event at 60 s, and this one would last until 61 s");
    assert_eq!(say(asked(Some(5 * S), By::Script, set(fog(None), dec("0.1")), 0, 0), S), "beam.fog is changed by the event at 5 s");
    assert_eq!(say(asked(Some(2 * S), By::Hand, cut(), 0, 0), 2 * S), "2 s is too early: the run is past that moment. The first possible one is 2.000000001 s");
    assert_eq!(say(asked(Some(2 * S), By::Script, cut(), 0, 0), 2 * S), "2 s is too early: a script cannot change anything earlier than 2.000000005 s");
    assert_eq!(say(asked(None, By::Hand, cut(), 0, 7), 0), "'over' belongs to 'set', not to 'cut'");
    assert_eq!(say(asked(None, By::Hand, Verb::Restart { part: "lamp".into() }, 7, 0), 0), "'for' has no meaning with 'restart'");
    assert_eq!(say(asked(None, By::Hand, Verb::Restore { link: "beam".into() }, 7, 0), 0), "'for' has no meaning with 'restore'");
    let mut zero = asked(None, By::Hand, cut(), 1, 0);
    zero.lasts = Some(Time::ZERO);
    assert_eq!(say(zero, 0), "'for' must be more than 0 for beam");
    let both = vec![asked(Some(S), By::Scenario, cut(), 2 * S, 0), asked(Some(2 * S), By::Scenario, Verb::Restore { link: "beam".into() }, 0, 0)];
    let why = Schedule::new(both, present(), t(10 * S), t(1)).err().unwrap().to_string();
    assert_eq!(why, "the cut of beam is changed until 3 s by the event at 1 s, and the event at 2 s changes it too");
}

// ---- the judge -------------------------------------------------------------------------------------------------------------------------

struct Now(Option<Value>);

impl Values for Now {
    fn value(&self, _: &Looked) -> Option<Value> {
        self.0.clone()
    }
}

fn test(name: &str, is: Compare, must: Must, change: bool) -> TestSpec {
    let at = Looked::Part { part: "tank".into(), output: "level".into() };
    TestSpec::new(name, How::Look { at, is, change, during: (t(S), t(3 * S)), must })
}

/// The values at 0 s, 1 s, and so on.
fn judged(tests: Vec<TestSpec>, values: &[Option<Value>]) -> Vec<TestOutcome> {
    let mut judge = Judge::new(tests, t(10 * S));
    for (i, value) in values.iter().enumerate() {
        judge.look(t(i as u64 * S), &Now(value.clone()));
    }
    judge.finish(vec![])
}

#[test]
fn sentences_of_results() {
    let some = |list: &[i64]| list.iter().map(|n| Some(whole(*n))).collect::<Vec<_>>();
    let say = |is: Compare, must: Must, change: bool, values: &[Option<Value>]| judged(vec![test("x", is, must, change)], values).remove(0).sentence;
    let rising = some(&[0, 1, 2, 3, 4]);
    use Compare::*;
    for (is, must, change, sentence) in [
        (Above(whole(0)), Must::Always, false, "x passed: tank.level must be above 0 from 1 s to 3 s, and this was so at each of 3 looks"),
        (Below(whole(2)), Must::Always, false, "x failed: tank.level was 2 at 2 s, and it must be below 2"),
        (Between(whole(2), dec("2.5")), Must::Eventually, false, "x passed: tank.level was 2 at 2 s, and it must be between 2 and 2.5 at least once from 1 s to 3 s"),
        (Above(whole(3)), Must::Eventually, false, "x failed: tank.level must be above 3 at least once from 1 s to 3 s, and this never was so. At the last look, at 3 s, it was 3"),
        (Equals(whole(2)), Must::AtEnd, true, "x passed: the change of tank.level since 1 s was 2 at 3 s, and it must equal 2"),
        (Not("full".into()), Must::AtEnd, false, "x passed: tank.level was 3 at 3 s, and it must not be \"full\""),
    ] {
        assert_eq!(say(is, must, change, &rising), sentence);
    }
    assert_eq!(say(Above(whole(0)), Must::Always, false, &rising[..3]), "x invalid: the run ended at 2 s, and this test needs it until 3 s");
    assert_eq!(say(Above(whole(0)), Must::Always, false, &[]), "x invalid: the run never began");
    let none = [None, None, None, None, Some(whole(1))];
    assert_eq!(say(Above(whole(0)), Must::Always, false, &none), "x invalid: there was no value of tank.level from 1 s to 3 s");
    assert_eq!(say(Above(whole(0)), Must::AtEnd, false, &none), "x invalid: there was no value of tank.level at 3 s");
    let text = [None, Some("red".into()), Some("red".into()), Some("red".into())];
    assert_eq!(say(Equals(whole(0)), Must::Always, true, &text), "x invalid: tank.level had no number at 1 s, so nobody can say how it changed");
    let near = vec![Some(dec("0.10000000000000000001")); 4];
    assert_eq!(
        say(Equals(dec("0.1")), Must::Always, false, &near),
        "x failed: tank.level was 0.1 at 1 s, and it must equal 0.1. The two differ, but not in the digits that are shown here"
    );
}

/// A chain in the wrong order, a circle, and a name that nobody has.
#[test]
fn needs_through_many_tests() {
    let needing = |name: &str, needs: &[&str], good: bool| {
        let mut test = test(name, if good { Compare::Above(whole(0)) } else { Compare::Below(whole(0)) }, Must::Always, false);
        test.needs = needs.iter().map(|need| need.to_string()).collect();
        test
    };
    let results = |tests: Vec<TestSpec>| judged(tests, &vec![Some(whole(1)); 4]);
    let chain = |good: bool| {
        (0..1000)
            .map(|i| needing(&format!("t{i}"), &if i < 999 { vec![format!("t{}", i + 1)] } else { vec![] }.iter().map(String::as_str).collect::<Vec<_>>(), i < 999 || good))
            .collect()
    };
    assert!(results(chain(true)).iter().all(|o| o.record.result == TestResult::Passed));
    let broken = results(chain(false));
    assert!(broken[..999].iter().all(|o| o.record.result == TestResult::Invalid) && broken[999].record.result == TestResult::Failed);
    assert_eq!(broken[0].sentence, "t0 invalid: it counts only if t1 passed, and it is invalid");
    assert_eq!(broken[998].sentence, "t998 invalid: it counts only if t999 passed, and it failed");
    let circle = results(vec![needing("a", &["b"], true), needing("b", &["a", "c"], true), needing("c", &[], false), needing("d", &["nobody"], true)]);
    assert_eq!(circle.iter().map(|o| o.record.result).collect::<Vec<_>>(), [TestResult::Invalid, TestResult::Invalid, TestResult::Failed, TestResult::Invalid]);
    assert_eq!(circle[3].sentence, "d invalid: it counts only if nobody passed, and there is no such test");
}

/// The record says only what its own documentation says, also if another test made this one invalid.
#[test]
fn an_invalid_test_has_no_first_moment() {
    let mut x = test("x", Compare::Equals(whole(2)), Must::Eventually, false);
    x.needs = vec!["y".into()];
    let values: Vec<_> = (0..5).map(|n| Some(whole(n))).collect();
    let got = judged(vec![x, test("y", Compare::Equals(whole(9)), Must::Eventually, false)], &values);
    let record = &got[0].record;
    assert_eq!((record.result, record.looks.get(), record.first, record.value.clone()), (TestResult::Invalid, 3, None, Some(whole(3))));
}

/// The differences of numbers that are far apart are compared exactly, also where nothing can hold them.
#[test]
fn a_change_through_all_floating_numbers() {
    let number = |n: f64| Some(Value::try_from(n).unwrap());
    let at_end = |is: Compare, from: f64, to: f64| judged(vec![test("x", is, Must::AtEnd, true)], &[None, number(from), None, number(to)]).remove(0);
    let tiny = at_end(Compare::Below(dec("1")), 1.0, 5e-324);
    assert_eq!(tiny.record.result, TestResult::Passed);
    let hair = at_end(Compare::Above(Value::try_from(1e308).unwrap()), -5e-324, 1e308);
    assert_eq!((hair.record.result, hair.record.value), (TestResult::Passed, number(1e308)), "above by 5e-324, and written as the nearest");
    let huge = at_end(Compare::Above(whole(0)), -1e308, 1e308);
    assert_eq!((huge.record.result, huge.record.value), (TestResult::Passed, None));
    assert!(huge.sentence.contains("was 2e308 at 3 s"), "{}", huge.sentence);
}

/// A `during` that the run cannot reach: nobody asks the engine for an instant after the end.
#[test]
fn nothing_is_looked_at_after_the_end() {
    let judge = Judge::new(vec![test("x", Compare::Above(whole(0)), Must::Always, false)], t(2 * S));
    assert_eq!(judge.moments(), [S, 2 * S].map(t));
}

/// Where nothing happened only those tests look that begin or end there, and the run was alive until then.
#[test]
fn a_silent_instant() {
    let long = test("long", Compare::Equals(whole(1)), Must::Always, false);
    let How::Look { during, .. } = &long.how else { panic!() };
    let (from, to) = *during;
    let mut short = test("short", Compare::Equals(whole(1)), Must::Always, false);
    let (begin, end) = (from.after(5).unwrap(), from.after(9).unwrap());
    if let How::Look { during, .. } = &mut short.how {
        *during = (begin, end);
    }
    struct One;
    impl Values for One {
        fn value(&self, _: &Looked) -> Option<Value> {
            Some(whole(1))
        }
    }
    let mut judge = Judge::new(vec![long, short], to);
    judge.look(from, &One);
    (5..=10).for_each(|ns| judge.look_at_ends(from.after(ns).unwrap(), &One));
    let got = judge.finish(vec![]);
    assert_eq!(got.iter().map(|test| (test.record.result, test.record.looks.get())).collect::<Vec<_>>(), [(TestResult::Invalid, 1), (TestResult::Passed, 2)]);
    assert!(got[0].sentence.contains(&format!("the run ended at {}", crate::number::at(from.after(10).unwrap()))), "{}", got[0].sentence);
}

// ---- breaking --------------------------------------------------------------------------------------------------------------------------

fn link(name: &str, rises: Rises) -> LinkSpec {
    let mut link = LinkSpec::new(name, "invented", "invented", Count::new(1).unwrap(), vec![]);
    let mut test = BreakTest::new("passed");
    test.rises = rises;
    link.break_test = Some(test);
    link
}

fn generated(links: Vec<LinkSpec>) -> Generated {
    let mut system = System::new("p", Seed::from(1), t(S));
    system.links = links;
    generate(Quiet::new(&system))
}

struct Counting<'c>(&'c dyn Fn(&str) -> Option<i64>);

impl Values for Counting<'_> {
    fn value(&self, at: &Looked) -> Option<Value> {
        let Looked::Link { value, .. } = at else { panic!() };
        (self.0)(value).map(whole)
    }
}

/// `count`: what the link shows, and what was sent, at a moment in ms. It is looked at when `Breaking` asks for it, and each 100 ms.
fn broken(rises: Rises, until: u64, count: &dyn Fn(&str, u64) -> Option<i64>) -> TestOutcome {
    let mut breaking = Breaking::new(generated(vec![link("rope", rises)]));
    let fixed = (1..=until * 10).map(|n| t(n * S / 10));
    let moments: std::collections::BTreeSet<Time> = breaking.moments().into_iter().filter(|now| now.ns() <= until * S).chain(fixed).collect();
    for now in moments {
        breaking.look(now, &Counting(&|value| count(value, now.ns() / 1_000_000)));
    }
    breaking.finish().remove(0)
}

/// Normal from 2 s, cut from 3 s, repaired from 4 to 7 s.
#[test]
fn sentences_about_links() {
    let say = |rises: Rises, until: u64, count: &dyn Fn(&str, u64) -> Option<i64>| broken(rises, until, count).sentence;
    let sent = |value: &str, ms: u64| (value == "sent").then_some(ms as i64);
    let but = |from: u64, to: u64| move |value: &str, ms: u64| sent(value, ms).or(Some(ms.min(from).max(ms.saturating_sub(to - from)) as i64));
    let works = Rises::WhileWorking;
    assert_eq!(say(works, 7, &but(3000, 4000)), "rope passed: 'passed' rose while it was whole and repaired, and stood still while it was cut");
    assert_eq!(say(works, 7, &|_, ms| Some(ms as i64)), "rope failed: 'passed' rose while it was cut");
    assert_eq!(
        say(works, 7, &|value, ms| sent(value, ms).or(Some(0))),
        "rope failed: it does not work even when nobody breaks it: 'passed' stood still while it was whole and repaired, although something was sent"
    );
    assert_eq!(say(works, 7, &|value, ms| sent(value, ms).or(Some(ms.min(3000) as i64))), "rope failed: 'passed' stood still while it was repaired, although something was sent");
    assert_eq!(say(works, 7, &|_, _| Some(4)), "rope invalid: nothing was sent on this link, so breaking it shows nothing");
    assert_eq!(say(works, 7, &|_, ms| Some(ms.min(3000) as i64)), "rope invalid: nothing was sent on this link while it was cut and repaired, so breaking it shows nothing");
    assert_eq!(say(works, 7, &|value, ms| sent(value, ms)), "rope invalid: the link has no value 'passed' to look at");
    assert_eq!(say(works, 5, &but(3000, 4000)), "rope invalid: the run ended at 5 s, and this link is tested until 7 s");
    assert_eq!(say(works, 0, &|_, _| None), "rope invalid: the run never began");

    let wire = Rises::AtCutAndRepair;
    // Nobody says anything on the wire, so only the cut and the repair can show
    let silent = |cut: bool, repair: bool| say(wire, 7, &|value, ms| Some(if value == "sent" { 1 } else { i64::from(cut && ms > 3000) + i64::from(repair && ms > 4000) }));
    assert_eq!(silent(true, true), "rope passed: 'passed' rose after the cut and after the repair");
    assert_eq!(silent(true, false), "rope failed: 'passed' rose after the cut, but not in the 3 s after the repair");
    assert_eq!(silent(false, true), "rope failed: 'passed' rose after the repair, but not in the 1 s after the cut");
    // In use, and what its readers see rises all the time
    let used = |lets_through: bool| say(wire, 7, &|value, ms| Some(if value == "delivered" && !lets_through { ms.min(3000).max(ms.saturating_sub(1000)) } else { ms } as i64));
    assert_eq!(used(false), "rope passed: 'delivered' rose while it was whole and repaired, and stood still while it was cut");
    assert_eq!(used(true), "rope failed: 'delivered' rose while it was cut");
}

/// A silent instant is no look, and the two moments that each stretch asks for are one each.
#[test]
fn a_silent_instant_of_a_link() {
    let looks = |more: &[u64]| {
        let mut breaking = Breaking::new(generated(vec![link("rope", Rises::WhileWorking)]));
        let mut moments: Vec<Time> = breaking.moments().into_iter().chain(more.iter().copied().map(t)).collect();
        moments.sort_unstable();
        moments.into_iter().for_each(|now| breaking.look_at_ends(now, &Counting(&|_| Some(now.ns() as i64))));
        breaking.finish().remove(0).record.looks.get()
    };
    assert_eq!(looks(&[]), 6);
    assert_eq!(looks(&[1, 2 * S + 1, 2 * S + 500_000_000, 4 * S + 51_000_000, 6 * S]), 6);
}

/// The list of the engine may have any order. And so many links that their stretches are longer than the longest run: the rest is named, and the scenario
/// can still run.
#[test]
fn the_order_and_the_number_of_links() {
    let names = |made: &Generated| made.stretches.iter().map(|stretch| stretch.link.clone()).collect::<Vec<_>>();
    let made = generated(["c", "a", "b"].map(|name| link(name, Rises::WhileWorking)).to_vec());
    assert!(names(&made).is_sorted());

    // One rise at the end of the first pass is a gap of 10 s: 30 s whole, 30 s cut, 32 s repaired
    let many = LONGEST_RUN.ns() / (92 * S) + 10;
    let mut system = System::new("p", Seed::from(1), t(S));
    system.links = (0..many).map(|i| link(&format!("l{i:09}"), Rises::WhileWorking)).collect();
    let mut quiet = Quiet::new(&system);
    quiet.look(t(Quiet::LENGTH_NS), &Counting(&|_| Some(1)));
    let made = generate(quiet);
    assert!(made.end <= LONGEST_RUN && !made.not_broken.is_empty());
    assert_eq!(names(&made).len() / 3 + made.not_broken.len(), many as usize);
    assert!(made.not_broken[0].why.contains("longer than 104 days"), "{}", made.not_broken[0].why);
}
