//! The rule "two events never change one thing at the same time", case by case. The cases of the checker's own test are here too.

use mm_contract::*;
use mm_types::Time;

fn ns(n: u64) -> Time {
    Time::new(n).unwrap()
}

/// `for_ns` and `over_ns`: 0 is "not given".
fn at(at: u64, verb: Verb, for_ns: u64, over_ns: u64) -> Asked {
    let mut asked = Asked::new(Some(ns(at)), By::Scenario, verb, WrittenEvent::from([("a".into(), "b".into())]));
    asked.lasts = (for_ns > 0).then(|| ns(for_ns));
    asked.over = (over_ns > 0).then(|| ns(over_ns));
    asked
}

fn cut(link: &str) -> Verb {
    Verb::Cut { link: link.into() }
}

fn delay(from: Option<&str>) -> Verb {
    let from = from.map(|p| Sender::Port(PortName::new(p, "uart").unwrap()));
    Verb::Set { on: Target::Link { link: "a".into(), key: "delay".into(), from }, to: true.into() }
}

fn port(p: &str) -> PortName {
    PortName::new(p, "bus").unwrap()
}

#[test]
fn a_moment_and_a_span() {
    let restore = || Verb::Restore { link: "a".into() };
    // A plain event is a moment: a cut and a later repair do not clash
    assert_eq!(overlap(&[at(1, cut("a"), 0, 0), at(2, restore(), 0, 0)]), None);
    // At one moment always
    assert_eq!(overlap(&[at(1, cut("a"), 0, 0), at(1, restore(), 0, 0)]), Some((0, 1)));
    // `for` ends just before its last moment, because the undo goes first
    assert_eq!(overlap(&[at(10, cut("a"), 5, 0), at(14, restore(), 0, 0)]), Some((0, 1)));
    assert_eq!(overlap(&[at(10, cut("a"), 5, 0), at(15, cut("a"), 5, 0)]), None);
    // `over` ends with its last moment
    assert_eq!(overlap(&[at(10, delay(None), 0, 5), at(15, delay(None), 0, 0)]), Some((0, 1)));
    assert_eq!(overlap(&[at(10, delay(None), 0, 5), at(16, delay(None), 0, 0)]), None);
    // With both, `for` counts
    assert_eq!(overlap(&[at(10, delay(None), 8, 5), at(18, delay(None), 0, 0)]), None);
    assert_eq!(overlap(&[at(10, delay(None), 8, 5), at(17, delay(None), 0, 0)]), Some((0, 1)));
    // The end of time
    assert_eq!(overlap(&[at(Time::MAX.ns(), cut("a"), Time::MAX.ns(), 0), at(1, cut("a"), 0, 0)]), None);
}

#[test]
fn what_is_one_thing() {
    let power = |f: fn(String) -> Verb| at(5, f("p".into()), 0, 0);
    let (off, on, again) = (|part| Verb::PowerOff { part }, |part| Verb::PowerOn { part }, |part| Verb::Restart { part });
    assert_eq!(overlap(&[power(off), power(on)]), Some((0, 1)));
    assert_eq!(overlap(&[power(on), power(again)]), Some((0, 1)));
    assert_eq!(overlap(&[at(5, Verb::Unplug { port: port("p") }, 0, 0), at(5, Verb::PlugIn { port: port("p") }, 0, 0)]), Some((0, 1)));

    let set = |on| Verb::Set { on, to: 1i64.try_into().map(Value::Whole).unwrap() };
    let (part, key) = (|| "p".to_string(), || "k".to_string());
    let different = [
        cut("p"),
        cut("q"),
        Verb::PowerOff { part: part() },
        Verb::Unplug { port: port("p") },
        Verb::Unplug { port: port("q") },
        set(Target::Link { link: part(), key: key(), from: None }),
        set(Target::Link { link: part(), key: "k2".into(), from: None }),
        set(Target::Setting { part: part(), key: key() }),
        set(Target::Fault { part: part(), key: key() }),
        set(Target::Port { port: port("p"), key: key() }),
    ];
    assert_eq!(overlap(&different.clone().map(|v| at(5, v, 9, 0))), None);
    // The control: each of them clashes with itself
    for verb in different {
        assert_eq!(overlap(&[at(5, verb.clone(), 9, 0), at(6, verb.clone(), 0, 0)]), Some((0, 1)), "{verb:?}");
    }
    let note = || at(5, Verb::Note { text: "x".into() }, 0, 0);
    assert_eq!(overlap(&[note(), note()]), None);
}

#[test]
fn a_value_for_one_sender() {
    let pair = |a, b| overlap(&[at(5, delay(a), 9, 0), at(6, delay(b), 0, 0)]);
    assert_eq!(pair(Some("x"), Some("y")), None);
    assert_eq!(pair(Some("x"), Some("x")), Some((0, 1)));
    // For all senders is the same thing as for each of them, in both orders
    assert_eq!(pair(None, Some("y")), Some((0, 1)));
    assert_eq!(pair(Some("x"), None), Some((0, 1)));
    // Two open spans at once, and the third event meets the older one
    assert_eq!(overlap(&[at(5, delay(Some("x")), 9, 0), at(6, delay(Some("y")), 1, 0), at(8, delay(None), 0, 0)]), Some((0, 2)));
}

#[test]
fn which_pair_is_given() {
    // The order of the list does not matter, only the moments. The pair names the earlier event first
    let (long, later) = (at(10, cut("a"), 100, 0), at(50, cut("a"), 0, 0));
    assert_eq!(overlap(&[later.clone(), long.clone()]), Some((1, 0)));
    // Two clashes: the one whose later event begins first, also if its thing comes later in the alphabet
    let others = [long, later, at(1, cut("b"), 0, 0), at(1, cut("b"), 0, 0)];
    assert_eq!(overlap(&others), Some((2, 3)));
    // Not only neighbours: a short one lies between
    assert_eq!(overlap(&[at(0, delay(Some("x")), 100, 0), at(1, delay(Some("y")), 1, 0), at(99, delay(Some("x")), 0, 0)]), Some((0, 2)));
    // Without a moment nobody can say
    let mut open = at(1, cut("b"), 0, 0);
    open.at = None;
    assert_eq!(overlap(&[open.clone(), open]), None);
    assert_eq!(overlap(&[]), None);
}

/// The long way, by the definition, against the short one. All pairs of a few hundred made-up lists.
#[test]
fn the_same_as_looking_at_every_pair() {
    fn slow(events: &[Asked]) -> Option<(usize, usize)> {
        let mut found: Vec<(u64, usize, usize)> = vec![];
        for (i, a) in events.iter().enumerate() {
            for (j, b) in events.iter().enumerate().skip(i + 1) {
                if overlap(&[a.clone(), b.clone()]).is_some() {
                    let (early, late) = if a.at <= b.at { (i, j) } else { (j, i) };
                    found.push((events[late].at.unwrap().ns(), late, early));
                }
            }
        }
        found.iter().min().map(|&(_, late, _)| late).map(|late| (found.iter().filter(|f| f.1 == late).map(|f| f.2).min().unwrap(), late))
    }
    let mut number = 1u64;
    let mut next = |below: u64| {
        number = number.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (number >> 33) % below
    };
    let mut clashes = 0;
    for _ in 0..500 {
        let events: Vec<Asked> = (0..6)
            .map(|_| {
                let verb = [cut("a"), cut("b"), delay(None), delay(Some("x")), delay(Some("y"))][next(5) as usize].clone();
                at(next(60), verb, next(3) * 7, next(2) * 4)
            })
            .collect();
        let (short, long) = (overlap(&events), slow(&events));
        assert_eq!(short.map(|p| p.1), long.map(|p| p.1), "{events:?}");
        if let Some((early, late)) = short {
            clashes += 1;
            assert!(overlap(&[events[early].clone(), events[late].clone()]).is_some(), "{events:?}");
        }
    }
    assert!((100..400).contains(&clashes), "the lists show nothing: {clashes} of 500 clash");
}
