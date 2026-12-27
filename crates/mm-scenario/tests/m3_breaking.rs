//! The scenario that breaks every link: design of milestone 3, part 8.5.
//!
//! The links here have invented kinds and invented data under `break_test`: the code must know nothing else about them. The rules go through the whole
//! chain (first pass, scenario, second pass), because nobody outside can make a `Generated`. Each runs on the product (not built yet), on a small right
//! one of this file, and on wrong ones, of which each must be caught.
//!
//! Rulings P12, P13, W3-4, W3-5 and A-3 in `M3-open-readings.md`: a link whose cut and repair is seen is compared from its value at the end of the
//! instant in which the window begins, not from 50 ms after it, or no such link could ever pass. Every change that ends is one event with `for`.

use mm_contract::*;
use mm_scenario::{Breaking, Quiet, StretchKind, TestOutcome, Values, generate};
use mm_types::{Count, Decimal, ExactDecimal, Seed, Time};
use std::collections::BTreeMap;

const MS: u64 = 1_000_000;
const S: u64 = 1_000_000_000;

fn t(ns: u64) -> Time {
    Time::new(ns).unwrap()
}

fn dec(text: &str) -> Value {
    Value::Decimal(ExactDecimal::parse(text).unwrap())
}

fn port(name: &str) -> PortName {
    name.to_string().try_into().unwrap()
}

fn link(name: &str, breaks: Option<BreakTest>) -> LinkSpec {
    let mut link = LinkSpec::new(name, "invented", "invented", Count::new(1).unwrap(), vec![port(&format!("{name}_a.p")), port(&format!("{name}_b.p"))]);
    link.break_test = breaks;
    link
}

fn haze() -> Slow {
    Slow::Set { key: "haze".into(), to: dec("0.05"), written: "5%".into() }
}

/// Shows `passed`, rises while it works.
fn working(slow: Option<Slow>) -> Option<BreakTest> {
    let mut b = BreakTest::new("passed");
    b.slow = slow;
    Some(b)
}

/// Shows `turns`, rises when it is cut and when it is repaired.
fn quiet_wire() -> Option<BreakTest> {
    let mut b = BreakTest::new("turns");
    b.rises = Rises::AtCutAndRepair;
    Some(b)
}

fn system(links: Vec<LinkSpec>) -> System {
    let mut system = System::new("p", Seed::from(1), t(100 * S));
    system.links = links;
    system
}

/// The generated scenario in the words of the tests: `(link, kind, from, to)` for each stretch.
#[derive(Clone, Debug)]
struct Made {
    events: Vec<Asked>,
    end: Time,
    stretches: Vec<(String, StretchKind, u64, u64)>,
    shows: Vec<(String, Rises)>,
    not_broken: Vec<(String, String)>,
}

trait First {
    fn look(&mut self, t: Time, now: &dyn Values);
    fn generate(self: Box<Self>) -> Box<dyn Second>;
}

trait Second {
    fn made(&self) -> Made;
    fn moments(&self) -> Vec<Time>;
    fn look(&mut self, t: Time, now: &dyn Values);
    fn finish(self: Box<Self>) -> Vec<TestOutcome>;
}

type Make<'m> = &'m dyn Fn(&System) -> Box<dyn First>;
type Rule = fn(Make);

/// Counters that rise by one at the given moments: `(link, counter) -> moments`.
type Rising = BTreeMap<(String, String), Vec<u64>>;

struct Counters<'c>(&'c Rising, u64);

impl Values for Counters<'_> {
    fn value(&self, at: &Looked) -> Option<Value> {
        let Looked::Link { link, value } = at else { panic!("only values of links are asked for, not {at:?}") };
        let moments = self.0.get(&(link.clone(), value.clone()));
        let count = moments.map_or(0, |m| m.iter().filter(|at| **at <= self.1).count());
        Some(Value::try_from(count as i64).unwrap())
    }
}

fn rising(list: &[(&str, &str, Vec<u64>)]) -> Rising {
    list.iter().map(|(link, counter, at)| ((link.to_string(), counter.to_string()), at.clone())).collect()
}

/// `from`, `from + step`, ... up to and with `to`.
fn every(step: u64, from: u64, to: u64) -> Vec<u64> {
    (0..).map(|k| from + k * step).take_while(|at| *at <= to).collect()
}

/// Everything at which something rises, and the moments that somebody asked for.
fn instants(world: &Rising, more: &[Time], end: u64) -> Vec<u64> {
    let mut all: Vec<u64> = world.values().flatten().copied().chain(more.iter().map(|m| m.ns())).chain([0, end]).filter(|at| *at <= end).collect();
    all.sort_unstable();
    all.dedup();
    all
}

fn first_pass(make: Make, system: &System, world: &Rising) -> Box<dyn Second> {
    let mut quiet = make(system);
    for now in instants(world, &[], Quiet::LENGTH_NS) {
        quiet.look(t(now), &Counters(world, now));
    }
    quiet.generate()
}

fn second_pass(mut second: Box<dyn Second>, world: &Rising) -> Vec<TestOutcome> {
    let end = second.made().end.ns();
    for now in instants(world, &second.moments(), end) {
        second.look(t(now), &Counters(world, now));
    }
    second.finish()
}

use StretchKind::{Cut, Normal, Repaired, Slow as Slowed};

// ---- the scenario ----------------------------------------------------------------------------------------------------------------------

/// Links of every sort, in the order of their names. The gaps of the first pass and three of them, at least 1 s:
///
/// | Link | Rises | Longest gap | Window |
/// |---|---|---|---|
/// | `anchor` | each second | 1 s | 3 s |
/// | `boat` | each 100 ms, but nothing between 4 s and 4.5 s | 500 ms | 1.5 s |
/// | `chain` | each 400 ms, only when cut and repaired is said by its definition | 400 ms | 1.2 s |
/// | `dock` | each 2 s; its `slow` has no port | 2 s | 6 s |
/// | `ferry` | each 10 ms; no `slow` | 10 ms | 1 s |
/// | `echo` | no `break_test` | | none |
fn harbour() -> System {
    let lag = |ports: Vec<PortName>| Slow::EachPort { key: "lag".into(), to: Value::try_from(5_000_000i64).unwrap(), written: "5ms".into(), ports };
    system(vec![
        link("anchor", working(Some(haze()))),
        link("boat", working(Some(lag(vec![port("boat_a.p"), port("boat_b.p")])))),
        link("chain", quiet_wire()),
        link("dock", working(Some(lag(vec![])))),
        link("echo", None),
        link("ferry", working(None)),
    ])
}

fn harbour_at_work() -> Rising {
    let boat: Vec<u64> = every(100 * MS, 100 * MS, 10 * S).into_iter().filter(|at| !(4001 * MS..4500 * MS).contains(at)).collect();
    let list = [
        ("anchor", "passed", every(S, S, 10 * S)),
        ("boat", "passed", boat),
        ("chain", "turns", every(400 * MS, 400 * MS, 10 * S)),
        ("dock", "passed", every(2 * S, 2 * S, 10 * S)),
        ("ferry", "passed", every(10 * MS, 10 * MS, 10 * S)),
        // Must not count: only what the definition names
        ("ferry", "sent", vec![S]),
    ];
    rising(&list)
}

/// 2 s of quiet, then the windows of each link, one after the other; `repaired` is 2 s longer. In ms:
/// anchor 2000, 5000, 8000, 11000 to 16000; boat 16000, 17500, 19000, 20500 to 24000; chain 24000, 25200, 26400 to 29600; dock 29600, 35600, 41600 to
/// 49600; ferry 49600, 50600, 51600 to 54600.
fn the_windows(make: Make) {
    let made = first_pass(make, &harbour(), &harbour_at_work()).made();
    let expected = [
        ("anchor", Slowed, 2000, 5000),
        ("anchor", Normal, 5000, 8000),
        ("anchor", Cut, 8000, 11000),
        ("anchor", Repaired, 11000, 16000),
        ("boat", Slowed, 16000, 17500),
        ("boat", Normal, 17500, 19000),
        ("boat", Cut, 19000, 20500),
        ("boat", Repaired, 20500, 24000),
        ("chain", Normal, 24000, 25200),
        ("chain", Cut, 25200, 26400),
        ("chain", Repaired, 26400, 29600),
        ("dock", Normal, 29600, 35600),
        ("dock", Cut, 35600, 41600),
        ("dock", Repaired, 41600, 49600),
        ("ferry", Normal, 49600, 50600),
        ("ferry", Cut, 50600, 51600),
        ("ferry", Repaired, 51600, 54600),
    ];
    assert_eq!(made.stretches, expected.map(|(link, kind, from, to)| (link.to_string(), kind, from * MS, to * MS)));
    assert_eq!(made.end, t(54600 * MS));
    let shows = made.stretches.iter().zip(&made.shows).map(|((link, ..), (shows, rises))| (link.as_str(), shows.as_str(), *rises));
    for (link, shows, rises) in shows {
        assert_eq!((shows, rises), if link == "chain" { ("turns", Rises::AtCutAndRepair) } else { ("passed", Rises::WhileWorking) }, "{link}");
    }
    assert_eq!(made.not_broken.iter().map(|(link, _)| link.as_str()).collect::<Vec<_>>(), ["echo"]);
    assert!(!made.not_broken[0].1.is_empty(), "it says why");
}

/// Ruling W3-5. A link that never rises tells nothing about its rhythm: 1 s each, 3 s for the last. With a rise the gaps from 0 to the first and from the
/// last to the end count too, so one rise gives at least 15 s: at 4 s the gaps are 4 and 6 s, at 5 s twice 5 s, at 10 s it is one of 10 s.
fn windows_of_a_slow_rhythm(make: Make) {
    for (at, long) in [(vec![], [1, 1, 3]), (vec![4], [18, 18, 20]), (vec![5], [15, 15, 17]), (vec![10], [30, 30, 32]), (vec![1, 8], [21, 21, 23])] {
        let world = rising(&[("anchor", "passed", at.iter().map(|s| s * S).collect())]);
        let made = first_pass(make, &system(vec![link("anchor", working(None))]), &world).made();
        assert_eq!(made.stretches.iter().map(|(_, _, from, to)| (to - from) / S).collect::<Vec<_>>(), long, "it rises at {at:?} s");
        assert_eq!(made.end, t((2 + long.iter().sum::<u64>()) * S));
    }
}

/// Reads `3s`, `1500ms`, `1.5s` as ns.
fn long(text: &str) -> u64 {
    let digits = text.trim_end_matches(char::is_alphabetic).trim();
    let unit = match text[digits.len()..].trim() {
        "s" => S,
        "ms" => MS,
        "us" => 1000,
        "ns" => 1,
        other => panic!("{other:?} is no unit of time"),
    };
    let n = ExactDecimal::parse(digits).unwrap().get() * Decimal::from(unit);
    n.to_string().parse::<f64>().unwrap() as u64
}

/// What is done: one event for the link with `Set`, one for each port with `EachPort`, one cut. Each lasts as long as its window. The words are a line
/// for the project file, with `to` as the definition writes it, and without `at`.
fn the_events(make: Make) {
    let made = first_pass(make, &harbour(), &harbour_at_work()).made();
    assert!(made.events.iter().all(|e| e.by == By::Generated && e.over.is_none()));
    assert_eq!(overlap(&made.events), None);
    let mut events: Vec<(u64, u64, Verb)> = made.events.iter().map(|e| (e.at.unwrap().ns(), e.lasts.unwrap().ns(), e.verb.clone())).collect();
    events.sort_by_key(|(at, _, verb)| (*at, format!("{verb:?}")));
    let cut = |link: &str| Verb::Cut { link: link.into() };
    let lag = |name: &str| Verb::Set { on: Target::Port { port: port(name), key: "lag".into() }, to: Value::try_from(5_000_000i64).unwrap() };
    let expected = [
        (2000, 3000, Verb::Set { on: Target::Link { link: "anchor".into(), key: "haze".into(), from: None }, to: dec("0.05") }),
        (8000, 3000, cut("anchor")),
        (16000, 1500, lag("boat_a.p")),
        (16000, 1500, lag("boat_b.p")),
        (19000, 1500, cut("boat")),
        (25200, 1200, cut("chain")),
        (35600, 6000, cut("dock")),
        (50600, 1000, cut("ferry")),
    ];
    assert_eq!(events, expected.map(|(at, lasts, verb)| (at * MS, lasts * MS, verb)));
    for e in &made.events {
        let (verb, name, to) = match &e.verb {
            Verb::Cut { link } => ("cut", link.clone(), None),
            Verb::Set { on: Target::Link { .. }, .. } => ("set", "anchor.haze".into(), Some("5%")),
            Verb::Set { on: Target::Port { port, .. }, .. } => ("set", format!("{}.{}.lag", port.part(), port.port()), Some("5ms")),
            other => panic!("{other:?}"),
        };
        assert_eq!((e.written.get(verb), e.written.get("to").map(String::as_str)), (Some(&name), to));
        assert_eq!(long(&e.written["for"]), e.lasts.unwrap().ns());
        assert_eq!(e.written.len(), 2 + usize::from(to.is_some()), "nothing else, and no `at`: {:?}", e.written);
    }
}

/// The same input gives the same scenario.
fn always_the_same(make: Make) {
    let one = || first_pass(make, &harbour(), &harbour_at_work()).made();
    let (a, b) = (one(), one());
    assert_eq!((a.events, a.end, a.stretches, a.not_broken), (b.events, b.end, b.stretches, b.not_broken));
}

/// Somebody must look 50 ms after the beginning of each stretch and at its end.
fn the_moments_to_look(make: Make) {
    let world = rising(&[("anchor", "passed", every(S, S, 10 * S))]);
    let second = first_pass(make, &system(vec![link("anchor", working(Some(haze())))]), &world);
    assert_eq!(second.moments(), [2050, 5000, 5050, 8000, 8050, 11000, 11050, 16000].map(|ms| t(ms * MS)));
}

// ---- the results -----------------------------------------------------------------------------------------------------------------------

/// The result of `anchor`, with windows from 2, 5, 8 and 11 s to 16 s. `sent` and `passed` rise at these moments in ms.
fn anchor(make: Make, sent: Vec<u64>, passed: Vec<u64>) -> TestResult {
    let quiet = rising(&[("anchor", "passed", every(S, S, 10 * S)), ("anchor", "sent", every(S, S, 10 * S))]);
    let second = first_pass(make, &system(vec![link("anchor", working(Some(haze())))]), &quiet);
    let ns = |list: Vec<u64>| list.into_iter().map(|ms| ms * MS).collect();
    let mut outcomes = second_pass(second, &rising(&[("anchor", "passed", ns(passed)), ("anchor", "sent", ns(sent))]));
    assert_eq!(outcomes.len(), 1);
    let one = outcomes.remove(0);
    assert_eq!(one.record.name, "anchor", "the test has the name of the link");
    assert!(one.sentence.contains("anchor"), "{}", one.sentence);
    one.record.result
}

/// At 0.5, 1.5, 2.5, ... s, without those in the given ranges, in ms.
fn halves(without: &[std::ops::Range<u64>]) -> Vec<u64> {
    every(1000, 500, 15500).into_iter().filter(|at| !without.iter().any(|r| r.contains(at))).collect()
}

const CUT: std::ops::Range<u64> = 8000..11000;

use TestResult::{Failed, Invalid, Passed};

/// It passes if what the link shows rises in slow, normal and repaired and stands still in the cut. It is broken if it rises in the cut, or stands still
/// in another window although something was offered.
fn a_link_that_works(make: Make) {
    assert_eq!(anchor(make, halves(&[]), halves(&[CUT])), Passed);
    assert_eq!(anchor(make, halves(&[]), halves(&[])), Failed, "rises in the cut");
    for dead in [2000..5000, 5000..8000, 11000..16000] {
        assert_eq!(anchor(make, halves(&[]), halves(&[CUT, dead.clone()])), Failed, "stands still from {dead:?}");
    }
    assert_eq!(anchor(make, halves(&[]), halves(&[CUT, 11000..15000])), Passed, "it may need the 2 s more to come back");
}

/// What is still on its way when the window begins does not count: the first 50 ms are not looked at.
fn the_first_moments(make: Make) {
    let mut passed = halves(&[CUT]);
    passed.push(8020);
    assert_eq!(anchor(make, halves(&[]), passed), Passed, "20 ms after the cut");
    let mut passed = halves(&[CUT]);
    passed.push(8060);
    assert_eq!(anchor(make, halves(&[]), passed), Failed, "60 ms after the cut");
}

/// What rises in the very instant of a cut or a repair has its cause before it, so it belongs to the window that ends there (ruling A-3).
fn a_rise_in_the_instant_of_the_cut(make: Make) {
    let only = |at: u64| [halves(&[CUT, 5000..8000]), vec![at]].concat();
    assert_eq!(anchor(make, halves(&[]), only(8000)), Passed, "the only one of the window before the cut");
    assert_eq!(anchor(make, halves(&[]), [halves(&[CUT]), vec![11000]].concat()), Failed, "in the instant of the repair: it came through the cut link");
}

/// Something is offered and nothing ever arrives: it does not work even whole, so it has failed, also if the first pass saw nothing or one rise only
/// (ruling W3-4).
fn nothing_ever_arrives(make: Make) {
    for before in [vec![], vec![5 * S]] {
        let sent = |to| ("anchor", "sent", every(100 * MS, 100 * MS, to));
        let second = first_pass(make, &system(vec![link("anchor", working(None))]), &rising(&[sent(10 * S), ("anchor", "passed", before.clone())]));
        let end = second.made().end.ns();
        let outcomes = second_pass(second, &rising(&[sent(end)]));
        assert_eq!(outcomes.iter().map(|o| o.record.result).collect::<Vec<_>>(), [Failed], "the first pass saw {before:?}");
    }
}

/// **A link on which nothing was offered is never called broken**, also not if it was only in one window; and it did not pass either.
fn nothing_was_offered(make: Make) {
    assert_eq!(anchor(make, vec![], vec![]), Invalid);
    for silent in [2000..5000, 5000..8000, CUT, 11000..16000] {
        assert_eq!(anchor(make, halves(std::slice::from_ref(&silent)), halves(&[CUT, silent.clone()])), Invalid, "nothing was sent from {silent:?}");
    }
    // Nothing in the first pass either
    let second = first_pass(make, &system(vec![link("anchor", working(None))]), &rising(&[]));
    assert_eq!(second_pass(second, &rising(&[])).iter().map(|o| o.record.result).collect::<Vec<_>>(), [Invalid]);
}

/// A wire that says nothing by itself. Its windows here: normal from 2 s, cut from 3.2 s, repaired from 4.4 s to 7.6 s. A reader sees a change 1 us after
/// the cut and 1 us after the repair.
fn a_wire_whose_cut_is_seen(make: Make) {
    let quiet = rising(&[("chain", "turns", every(400 * MS, 400 * MS, 10 * S))]);
    let result = |turns: &[u64]| {
        let second = first_pass(make, &system(vec![link("chain", quiet_wire())]), &quiet);
        assert_eq!(second.made().stretches.iter().map(|(_, _, from, _)| from / MS).collect::<Vec<_>>(), [2000, 3200, 4400]);
        let mut outcomes = second_pass(second, &rising(&[("chain", "turns", turns.to_vec())]));
        outcomes.remove(0).record.result
    };
    let (cut, repaired) = (3200 * MS + 1000, 4400 * MS + 1000);
    assert_eq!(result(&[cut, repaired]), Passed);
    assert_eq!(result(&[]), Invalid, "the wire carries what the pull gives anyway");
    assert_eq!(result(&[cut]), Failed);
    assert_eq!(result(&[repaired]), Failed);
    assert_eq!(result(&[2500 * MS]), Invalid, "a change before the cut shows nothing");
    // In the instants themselves (ruling A-3): the first belongs to the window before the cut, the second to that of the cut
    assert_eq!(result(&[3200 * MS]), Invalid);
    assert_eq!(result(&[3200 * MS, repaired]), Failed, "the cut was not seen");
    assert_eq!(result(&[3200 * MS, 4400 * MS]), Failed, "the repair was not seen");
}

/// One result for each link that was broken, by name; the one that cannot be broken has none.
fn a_result_for_each_link(make: Make) {
    let second = first_pass(make, &harbour(), &harbour_at_work());
    let end = second.made().end.ns();
    let names = ["anchor", "boat", "chain", "dock", "ferry"];
    let sent: Vec<_> = names.iter().map(|n| (*n, "sent", every(100 * MS, 100 * MS, end))).collect();
    let outcomes = second_pass(second, &rising(&sent));
    let results: Vec<_> = outcomes.iter().map(|o| (o.record.name.as_str(), o.record.result)).collect();
    assert_eq!(results, [("anchor", Failed), ("boat", Failed), ("chain", Invalid), ("dock", Failed), ("ferry", Failed)]);
}

const RULES: [Rule; 12] = [
    the_windows,
    windows_of_a_slow_rhythm,
    a_rise_in_the_instant_of_the_cut,
    nothing_ever_arrives,
    the_events,
    always_the_same,
    the_moments_to_look,
    a_link_that_works,
    the_first_moments,
    nothing_was_offered,
    a_wire_whose_cut_is_seen,
    a_result_for_each_link,
];

mod product {
    use super::*;

    struct Whole {
        made: Made,
        breaking: Breaking,
    }

    impl First for Quiet {
        fn look(&mut self, t: Time, now: &dyn Values) {
            Quiet::look(self, t, now);
        }
        fn generate(self: Box<Self>) -> Box<dyn Second> {
            let g = generate(*self);
            let made = Made {
                events: g.events.clone(),
                end: g.end,
                stretches: g.stretches.iter().map(|s| (s.link.clone(), s.kind, s.from.ns(), s.to.ns())).collect(),
                shows: g.stretches.iter().map(|s| (s.shows.clone(), s.rises)).collect(),
                not_broken: g.not_broken.iter().map(|n| (n.link.clone(), n.why.clone())).collect(),
            };
            Box::new(Whole { made, breaking: Breaking::new(g) })
        }
    }

    impl Second for Whole {
        fn made(&self) -> Made {
            self.made.clone()
        }
        fn moments(&self) -> Vec<Time> {
            self.breaking.moments()
        }
        fn look(&mut self, t: Time, now: &dyn Values) {
            self.breaking.look(t, now);
        }
        fn finish(self: Box<Self>) -> Vec<TestOutcome> {
            self.breaking.finish()
        }
    }

    fn real(system: &System) -> Box<dyn First> {
        Box::new(Quiet::new(system))
    }

    #[test]
    #[ignore = "waits for W8a"]
    fn the_windows() {
        super::the_windows(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn windows_of_a_slow_rhythm() {
        super::windows_of_a_slow_rhythm(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn a_rise_in_the_instant_of_the_cut() {
        super::a_rise_in_the_instant_of_the_cut(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn nothing_ever_arrives() {
        super::nothing_ever_arrives(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn the_events() {
        super::the_events(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn always_the_same() {
        super::always_the_same(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn the_moments_to_look() {
        super::the_moments_to_look(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn a_link_that_works() {
        super::a_link_that_works(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn the_first_moments() {
        super::the_first_moments(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn nothing_was_offered() {
        super::nothing_was_offered(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn a_wire_whose_cut_is_seen() {
        super::a_wire_whose_cut_is_seen(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn a_result_for_each_link() {
        super::a_result_for_each_link(&real);
    }
}

// ---- the controls ----------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    WindowsOfOneSecond,
    TheMeanGap,
    NoLongerRepair,
    SlowWithoutAPort,
    OneEventForAllPorts,
    WordsOfTheValue,
    CutNeverEnds,
    ForgetsWhatCannotBreak,
    LooksFromTheBeginning,
    CallsSilenceBroken,
    CallsSilencePassed,
    TakesARiseInTheCut,
    WiresFrom50MsOn,
    OneRiseIsEnough,
    SilenceIsALongGap,
    OneRiseIsNoRhythm,
    OnlyBetweenTwoRises,
    BelongsToTheWindowAfter,
    QuietPassDecides,
}

struct ModelFirst {
    wrong: Wrong,
    links: Vec<LinkSpec>,
    /// The last count, the moment of the last rise, the longest gap, how many rises.
    seen: Vec<(i64, u64, u64, u64)>,
}

struct ModelSecond {
    wrong: Wrong,
    made: Made,
    /// The links that rose less than twice in the first pass.
    slow: Vec<String>,
    /// For each stretch: the last (shows, sent) before it, the first from 50 ms on, the last in it.
    seen: Vec<[Option<(i64, i64)>; 3]>,
}

fn count(now: &dyn Values, link: &str, value: &str) -> i64 {
    match now.value(&Looked::Link { link: link.into(), value: value.into() }) {
        Some(Value::Whole(n)) => n.into(),
        other => panic!("{other:?}"),
    }
}

impl First for ModelFirst {
    fn look(&mut self, t: Time, now: &dyn Values) {
        for (link, seen) in self.links.iter().zip(&mut self.seen) {
            let Some(b) = &link.break_test else { continue };
            let n = count(now, &link.name, &b.shows);
            let ends = t.ns() == Quiet::LENGTH_NS;
            if n > seen.0 || ends {
                let counts = self.wrong != Wrong::OnlyBetweenTwoRises || (seen.3 > 0 && n > seen.0);
                *seen = (n, t.ns(), seen.2.max(if counts { t.ns() - seen.1 } else { 0 }), seen.3 + u64::from(n > seen.0));
            }
        }
    }

    fn generate(self: Box<Self>) -> Box<dyn Second> {
        let wrong = self.wrong;
        let mut made = Made { events: vec![], end: t(0), stretches: vec![], shows: vec![], not_broken: vec![] };
        let mut at = 2 * S;
        for (link, seen) in self.links.iter().zip(&self.seen) {
            let Some(b) = &link.break_test else {
                if wrong != Wrong::ForgetsWhatCannotBreak {
                    made.not_broken.push((link.name.clone(), "its type does not say how".into()));
                }
                continue;
            };
            let gap = if wrong == Wrong::TheMeanGap { Quiet::LENGTH_NS / seen.3.max(1) } else { seen.2 };
            let none = if wrong == Wrong::OneRiseIsNoRhythm { seen.3 < 2 } else { seen.3 == 0 };
            let gap = if none && wrong != Wrong::SilenceIsALongGap { 0 } else { gap };
            let window = if wrong == Wrong::WindowsOfOneSecond { S } else { (3 * gap).max(S) };
            let event = |at: u64, verb: Verb, words: &[(&str, &str)]| {
                let mut written: BTreeMap<String, String> = words.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
                written.insert("for".into(), format!("{}ms", window / MS));
                let mut asked = Asked::new(Some(t(at)), By::Generated, verb, written);
                asked.lasts = Some(t(window));
                asked
            };
            let (targets, to, written) = match &b.slow {
                Some(Slow::Set { key, to, written }) => {
                    (vec![(format!("{}.{key}", link.name), Target::Link { link: link.name.clone(), key: key.clone(), from: None })], Some(to), written.as_str())
                }
                Some(Slow::EachPort { key, to, written, ports }) => {
                    let all = ports.iter().map(|p| (format!("{}.{}.{key}", p.part(), p.port()), Target::Port { port: p.clone(), key: key.clone() }));
                    (all.take(if wrong == Wrong::OneEventForAllPorts { 1 } else { usize::MAX }).collect(), Some(to), written.as_str())
                }
                _ => (vec![], None, ""),
            };
            let mut kinds = vec![Normal, Cut, Repaired];
            if !targets.is_empty() || (wrong == Wrong::SlowWithoutAPort && to.is_some()) {
                kinds.insert(0, Slowed);
            }
            for (name, on) in targets {
                let words = if wrong == Wrong::WordsOfTheValue { "0.05" } else { written };
                made.events.push(event(at, Verb::Set { on, to: to.unwrap().clone() }, &[("set", &name), ("to", words)]));
            }
            for kind in kinds {
                if kind == Cut {
                    let mut cut = event(at, Verb::Cut { link: link.name.clone() }, &[("cut", &link.name)]);
                    if wrong == Wrong::CutNeverEnds {
                        cut.lasts = None;
                    }
                    made.events.push(cut);
                }
                let more = if kind == Repaired && wrong != Wrong::NoLongerRepair { 2 * S } else { 0 };
                made.stretches.push((link.name.clone(), kind, at, at + window + more));
                made.shows.push((b.shows.clone(), b.rises));
                at += window + more;
            }
        }
        made.end = t(at);
        let seen = made.stretches.iter().map(|_| [None; 3]).collect();
        let slow = self.links.iter().zip(&self.seen).filter(|(_, seen)| seen.3 < 2).map(|(link, _)| link.name.clone()).collect();
        Box::new(ModelSecond { wrong, made, slow, seen })
    }
}

impl ModelSecond {
    fn delay(&self) -> u64 {
        if self.wrong == Wrong::LooksFromTheBeginning { 0 } else { 50 * MS }
    }
}

impl Second for ModelSecond {
    fn made(&self) -> Made {
        self.made.clone()
    }

    fn moments(&self) -> Vec<Time> {
        let mut all: Vec<Time> = self.made.stretches.iter().flat_map(|(_, _, from, to)| [t(from + self.delay()), t(*to)]).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    fn look(&mut self, t: Time, now: &dyn Values) {
        let delay = self.delay();
        for (((link, _, from, to), (shows, _)), seen) in self.made.stretches.iter().zip(&self.made.shows).zip(&mut self.seen) {
            let values = (count(now, link, shows), count(now, link, "sent"));
            let late = u64::from(self.wrong == Wrong::BelongsToTheWindowAfter);
            if t.ns() + late <= *from {
                seen[0] = Some(values);
            }
            if t.ns() >= from + delay && t.ns() + late <= *to {
                seen[1].get_or_insert(values);
                seen[2] = Some(values);
            }
        }
    }

    fn finish(self: Box<Self>) -> Vec<TestOutcome> {
        let mut names: Vec<&String> = self.made.stretches.iter().map(|(link, ..)| link).collect();
        names.dedup();
        let result = |name: &String| {
            let mine = self.made.stretches.iter().zip(&self.made.shows).zip(&self.seen).filter(|((s, _), _)| s.0 == *name);
            let (mut rises, mut silent) = (vec![], false);
            let mut wire = false;
            for (((_, kind, ..), (_, how)), seen) in mine {
                wire = *how == Rises::AtCutAndRepair;
                let begin = if wire && self.wrong != Wrong::WiresFrom50MsOn { seen[0] } else { seen[1] }.unwrap();
                let end = seen[2].unwrap();
                rises.push((*kind, end.0 > begin.0));
                silent |= end.1 == begin.1;
            }
            let rose = |kind| rises.iter().any(|(k, r)| *k == kind && *r);
            if wire {
                return match (rose(Cut), rose(Repaired)) {
                    (true, true) => Passed,
                    (false, false) => Invalid,
                    _ if self.wrong == Wrong::OneRiseIsEnough => Passed,
                    _ => Failed,
                };
            }
            match self.wrong {
                Wrong::QuietPassDecides if self.slow.contains(name) => return Invalid,
                Wrong::CallsSilenceBroken => {}
                Wrong::CallsSilencePassed if silent => return Passed,
                _ if silent => return Invalid,
                _ => {}
            }
            let good = rises.iter().all(|(kind, r)| if *kind == Cut { !r || self.wrong == Wrong::TakesARiseInTheCut } else { *r });
            if good { Passed } else { Failed }
        };
        names.into_iter().map(|n| TestOutcome::new(TestRecord::new(n, result(n), Count::ZERO), format!("the link {n}"))).collect()
    }
}

fn model(wrong: Wrong) -> impl Fn(&System) -> Box<dyn First> {
    move |system| Box::new(ModelFirst { wrong, links: system.links.clone(), seen: vec![(0, 0, 0, 0); system.links.len()] }) as Box<dyn First>
}

#[test]
fn a_right_one_passes() {
    for rule in RULES {
        rule(&model(Wrong::Nothing));
    }
}

#[test]
fn every_wrong_one_is_caught() {
    let cases: [(Wrong, Rule); 20] = [
        (Wrong::WindowsOfOneSecond, the_windows),
        (Wrong::TheMeanGap, the_windows),
        (Wrong::NoLongerRepair, the_windows),
        (Wrong::SlowWithoutAPort, the_windows),
        (Wrong::ForgetsWhatCannotBreak, the_windows),
        (Wrong::OneEventForAllPorts, the_events),
        (Wrong::WordsOfTheValue, the_events),
        (Wrong::CutNeverEnds, the_events),
        (Wrong::LooksFromTheBeginning, the_first_moments),
        (Wrong::CallsSilenceBroken, nothing_was_offered),
        (Wrong::CallsSilencePassed, nothing_was_offered),
        (Wrong::TakesARiseInTheCut, a_link_that_works),
        (Wrong::WiresFrom50MsOn, a_wire_whose_cut_is_seen),
        (Wrong::OneRiseIsEnough, a_wire_whose_cut_is_seen),
        (Wrong::SilenceIsALongGap, windows_of_a_slow_rhythm),
        (Wrong::OneRiseIsNoRhythm, windows_of_a_slow_rhythm),
        (Wrong::OnlyBetweenTwoRises, windows_of_a_slow_rhythm),
        (Wrong::BelongsToTheWindowAfter, a_rise_in_the_instant_of_the_cut),
        (Wrong::BelongsToTheWindowAfter, a_wire_whose_cut_is_seen),
        (Wrong::QuietPassDecides, nothing_ever_arrives),
    ];
    for (wrong, rule) in cases {
        let caught = std::panic::catch_unwind(|| rule(&model(wrong))).is_err();
        assert!(caught, "{wrong:?} was not caught");
    }
}
