//! Plays the engine for one part. Used by the other files `m3_*.rs` of this folder; it has no test of its own.
//!
//! It calls the part only as the engine does: at the moment for which the part asked, when something arrives, and when an event changes
//! something. **It never calls a part that did not ask.** So a part that forgets to ask for a moment is found out.
#![allow(dead_code, reason = "each test file uses its own part of this")]

use mm_contract::{Advance, Arrival, Change, Done, Item, Level, Next, Offer, Part, PartChange, PartId, Start, Turn, Value};
use mm_types::{ExactDecimal, Seed, Time};

pub const US: u64 = 1_000;
pub const MS: u64 = 1_000_000;
pub const S: u64 = 1_000_000_000;

pub fn t(ns: u64) -> Time {
    Time::new(ns).unwrap()
}

pub fn dec(text: &str) -> Value {
    Value::Decimal(ExactDecimal::parse(text).unwrap())
}

pub fn whole(n: i64) -> Value {
    Value::try_from(n).unwrap()
}

pub const ME: PartId = PartId(3);

/// A first start at 0 without a start offset.
pub fn start(behaviour: &str) -> Start {
    Start::new(ME, "robot2/it", behaviour, Seed::from(1), t(1))
}

/// Something that happens to the part.
#[derive(Clone, Debug)]
pub enum In {
    Item(String, Item),
    Change(Change),
}

pub fn item(at: u64, port: &str, item: Item) -> (u64, In) {
    (at, In::Item(port.into(), item))
}

pub fn level(at: u64, port: &str, level: Level) -> (u64, In) {
    item(at, port, Item::Level(level))
}

pub fn setting(at: u64, key: &str, value: Value) -> (u64, In) {
    (at, In::Change(Change::Part(PartChange::Setting { key: key.into(), value })))
}

pub fn fault(at: u64, key: &str, on: bool) -> (u64, In) {
    (at, In::Change(Change::Part(PartChange::Fault { key: key.into(), value: on.into() })))
}

/// Everything that the part did, with its times.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Log {
    pub outputs: Vec<(u64, String, Value)>,
    pub sent: Vec<(u64, String, Offer)>,
    pub turns: Vec<u64>,
}

impl Log {
    fn add(&mut self, now: u64, turn: Turn) -> Option<u64> {
        let Turn::Done(done) = turn;
        let Done { part, sent, next, outputs, .. } = &done;
        assert_eq!(*part, ME);
        assert!(done.error().is_none(), "at {now}: {:?}", done.error());
        self.turns.push(now);
        for s in sent {
            assert_eq!(s.at.ns(), now, "a sending has the time of its turn");
            self.sent.push((now, s.port.clone(), s.item.clone()));
        }
        for (i, o) in outputs.iter().enumerate() {
            assert_eq!(o.at.ns(), now, "an output has the time of its turn");
            assert!(!outputs[..i].iter().any(|p| p.name == o.name), "at {now} the output {} comes twice", o.name);
            self.outputs.push((now, o.name.clone(), o.value.clone()));
        }
        match next {
            Next::Wake(wake) => {
                assert!(wake.ns() > now, "at {now} it asks for {wake:?}, which is not later");
                Some(wake.ns())
            }
            Next::OnlyOnArrival => None,
        }
    }

    /// The value that a test sees at the end of the instant `at`: the last one that was put out.
    pub fn value(&self, name: &str, at: u64) -> Option<&Value> {
        self.outputs.iter().rfind(|(t, n, _)| *t <= at && n == name).map(|(_, _, v)| v)
    }

    #[track_caller]
    pub fn is(&self, name: &str, at: u64, value: impl Into<Value>) {
        assert_eq!(self.value(name, at), Some(&value.into()), "{name} at {at} ns");
    }

    /// The moments at which the value became another one, with the new value. The first one counts.
    pub fn changes(&self, name: &str) -> Vec<(u64, Value)> {
        let mut out: Vec<(u64, Value)> = vec![];
        for (t, _, v) in self.outputs.iter().filter(|(_, n, _)| n == name) {
            if out.last().is_none_or(|(_, last)| last != v) {
                out.push((*t, v.clone()));
            }
        }
        out
    }

    /// All names that it ever put out, each once, sorted.
    pub fn names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.outputs.iter().map(|(_, n, _)| &**n).collect();
        names.sort_unstable();
        names.dedup();
        names
    }

    pub fn sent_at(&self, at: u64) -> Vec<(&str, &Offer)> {
        self.sent.iter().filter(|(t, ..)| *t == at).map(|(_, p, o)| (&**p, o)).collect()
    }
}

/// Starts the part and goes on up to and with `end`. What happens at one moment comes in the order of `feed`, changes before arrivals.
/// What happens at the start itself must stand in `start.changes`.
pub fn play(mut part: Box<dyn Part>, start: &Start, feed: &[(u64, In)], end: u64) -> Log {
    let mut log = Log::default();
    let begin = start.at.ns();
    let turn = part.start(start).unwrap_or_else(|refuse| panic!("it refuses: {refuse:?}"));
    let mut wake = log.add(begin, turn);
    let mut feed: Vec<_> = feed.to_vec();
    feed.sort_by_key(|(at, _)| *at);
    let mut feed = feed.into_iter().peekable();
    loop {
        let next = feed.peek().map(|(at, _)| *at);
        let Some(now) = [next, wake].into_iter().flatten().min().filter(|now| *now <= end) else { return log };
        assert!(now > begin, "nothing happens in the instant of the start");
        assert!(log.turns.len() < 200_000, "it never comes to an end");
        let (mut changes, mut arrivals) = (vec![], vec![]);
        while let Some((_, what)) = feed.next_if(|(at, _)| *at == now) {
            match what {
                In::Change(c) => changes.push(c),
                In::Item(port, item) => arrivals.push(Arrival::new(port, item)),
            }
        }
        let mut advance = Advance::new(ME, t(now), arrivals, t(now + 1), Default::default());
        advance.changes = changes;
        wake = log.add(now, part.advance(&advance));
    }
}

/// Makes a new part. One function for the real one and for the models of the tests.
pub type Make<'m> = &'m dyn Fn() -> Box<dyn Part>;

/// One rule: it panics if the part breaks it.
pub type Rule = fn(Make);

/// Does the rule find something wrong?
pub fn catches(rule: Rule, make: Make) -> bool {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rule(make))).is_err()
}
