//! Milestone 7: a link may state two times for each of its ports, how early it can answer the port itself and how early others
//! can notice what the port did. These tests were written before the code, from the rules alone.
//!
//! The links here are made up. What the real ones state is tested with them, by the same `promises::check`.

mod common {
    pub mod promises;
}

use common::promises::{Broken, Earliest, Step, check};
use mm_contract::{ChangeError, Counters, Delivery, Item, Level, Link, LinkChange, LinkError, LinkFacts, Offer, PortName, PortTimes, Report, Sent, Value, What};
use mm_types::time::{Count, Time};

use std::num::NonZeroU64;

fn port(name: &str) -> PortName {
    PortName::new(name, "pin").unwrap()
}

fn times(echo_ns: u64, ahead_ns: u64) -> PortTimes {
    PortTimes::new(NonZeroU64::new(echo_ns).unwrap(), NonZeroU64::new(ahead_ns).unwrap())
}

// ---------------------------------------------------------------------------------------------------------------------------
// What the question answers

/// A link that was written before the question existed: only what every link must have.
struct Older;

impl Link for Older {
    fn facts(&self) -> LinkFacts {
        LinkFacts::new(1_000)
    }
    fn offer(&mut self, _: Time, _: &PortName, _: &Offer) -> Result<(), LinkError> {
        Ok(())
    }
    fn decide(&mut self, _: Time, _: &mut Vec<Sent>) {}
    fn next(&self) -> Option<Time> {
        None
    }
    fn deliver(&mut self, _: Time, _: &mut Vec<Delivery>) {}
    fn counters(&self) -> Counters {
        Counters::new(Count::ZERO, Count::ZERO, Count::ZERO).unwrap()
    }
}

#[test]
fn a_link_that_says_nothing_answers_none() {
    let link: Box<dyn Link> = Box::new(Older);
    for name in ["a", "b", "nobody"] {
        assert_eq!(link.times(&port(name)), None, "port {name}");
    }
}

#[test]
fn each_port_gets_its_own_answer() {
    let link: Box<dyn Link> = Box::new(Made::new(Fault::None));
    assert_eq!(link.times(&port("a")), Some(times(5_000, 2_000)));
    assert_eq!(link.times(&port("b")), Some(times(3_000, 7_000)));
    assert_eq!(link.times(&port("quiet")), None, "a port of this link for which it promises nothing");
    assert_eq!(link.times(&port("nobody")), None, "a port that is not on this link");
}

/// Two numbers of the same type are easily exchanged.
#[test]
fn the_first_number_is_the_echo() {
    let t = times(5, 2);
    assert_eq!((t.echo_ns.get(), t.ahead_ns.get()), (5, 2));
    assert_ne!(t, times(2, 5));
    let copy = t;
    assert_eq!(copy, t);
}

/// A time of 0 cannot be written. The types alone say so: both fields and both arguments are `NonZeroU64`, and this does not compile
/// with any other type. That the struct cannot be written out by another crate, past `new`, is its `#[non_exhaustive]`; a test cannot
/// show that.
#[test]
fn a_time_of_zero_cannot_be_written() {
    let make: fn(NonZeroU64, NonZeroU64) -> PortTimes = PortTimes::new;
    let one = NonZeroU64::new(1).unwrap();
    let PortTimes { echo_ns, ahead_ns, .. } = make(one, one);
    let both: [NonZeroU64; 2] = [echo_ns, ahead_ns];
    assert_eq!(both, [one, one]);
}

// ---------------------------------------------------------------------------------------------------------------------------
// The check of the promises, on a link that keeps them and on links that do not

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    /// The answer to an item comes 1 ns too early.
    EchoEarly,
    /// Another port hears an item 1 ns too early.
    OtherEarly,
    /// Only after a change of the port's own setting: the answer comes 1 ns too early.
    ChangeEchoEarly,
    /// Only after a change of the port's own setting: another port notices it 1 ns too early.
    ChangeOtherEarly,
    /// The promises hold until the link was cut and repaired.
    EarlyAfterCut,
    /// States other times after the first item.
    OtherAnswer,
    /// Never comes to rest.
    Restless,
}

/// A made-up link with three ports. What a port offers comes to both others, and the link answers the sender by itself. A change of
/// its `pull` does the same. Port `a` states an echo of 5 us and a look-ahead of 2 us, port `b` 3 us and 7 us, and the port `quiet`
/// nothing at all: it is answered after 1 ns. Everything comes exactly when it is stated, or 1 ns before with a fault.
struct Made {
    fault: Fault,
    cut_once: bool,
    offers: u64,
    now: Time,
    offered: Vec<(PortName, Level)>,
    waiting: Vec<(Time, PortName, Option<PortName>)>, // when, to whom, and from whom if it is an item
}

const PORTS: [&str; 3] = ["a", "b", "quiet"];

impl Made {
    fn new(fault: Fault) -> Made {
        Made { fault, cut_once: false, offers: 0, now: Time::ZERO, offered: Vec::new(), waiting: Vec::new() }
    }

    fn cause(&mut self, t: Time, by: &PortName, item: bool) {
        let (echo, ahead) = match by.part() {
            "a" => (5_000, 2_000),
            "b" => (3_000, 7_000),
            _ => (1, 1),
        };
        let early = |faults: &[Fault]| u64::from(faults.contains(&self.fault) || (self.fault == Fault::EarlyAfterCut && self.cut_once));
        let echo = echo - early(&[if item { Fault::EchoEarly } else { Fault::ChangeEchoEarly }]);
        let ahead = ahead - early(&[if item { Fault::OtherEarly } else { Fault::ChangeOtherEarly }]);
        for name in PORTS {
            let to = port(name);
            let after = if to == *by { echo } else { ahead };
            let from = (item && to != *by).then(|| by.clone());
            self.waiting.push((t.after(after).unwrap(), to, from));
        }
    }
}

impl Link for Made {
    fn facts(&self) -> LinkFacts {
        LinkFacts::new(1)
    }
    fn times(&self, port: &PortName) -> Option<PortTimes> {
        match port.part() {
            "a" if self.fault == Fault::OtherAnswer && self.offers > 0 => Some(times(4_000, 2_000)),
            "a" => Some(times(5_000, 2_000)),
            "b" => Some(times(3_000, 7_000)),
            _ => None,
        }
    }
    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        let Offer::Level(level) = item else {
            return Err(LinkError::AtFault { port: from.clone(), why: "sent no level".into() });
        };
        if !PORTS.contains(&from.part()) {
            return Err(LinkError::NotMyPort(from.clone()));
        }
        self.now = at;
        self.offers += 1;
        self.offered.push((from.clone(), *level));
        Ok(())
    }
    fn decide(&mut self, t: Time, _: &mut Vec<Sent>) {
        self.now = t;
        for (from, _) in std::mem::take(&mut self.offered) {
            self.cause(t, &from, true);
        }
    }
    fn next(&self) -> Option<Time> {
        let first = self.waiting.iter().map(|w| w.0).min();
        if self.fault == Fault::Restless && first.is_none() { self.now.after(1_000).ok() } else { first }
    }
    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>) {
        self.now = t;
        for (at, to, from) in &self.waiting {
            if let (true, Some(from)) = (*at == t, from) {
                out.push(Delivery::new(Count::ZERO, from.clone(), to.clone(), t, vec![Item::Level(Level::High)], Vec::new()));
            }
        }
        self.waiting.retain(|(at, _, from)| *at != t || from.is_none());
    }
    fn report(&mut self, t: Time, out: &mut Vec<Report>) {
        out.extend(self.waiting.iter().filter(|w| w.0 == t).map(|w| Report::new(w.1.clone(), What::Level(Level::High))));
        self.waiting.retain(|w| w.0 != t);
    }
    fn counters(&self) -> Counters {
        Counters::new(Count::ZERO, Count::ZERO, Count::ZERO).unwrap()
    }
    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError> {
        match change {
            LinkChange::PortValue { key, .. } if key == "pull" => Ok(()),
            LinkChange::Cut | LinkChange::Restore => Ok(()),
            _ => Err(ChangeError::new("This link has no such setting.")),
        }
    }
    fn change(&mut self, t: Time, change: &LinkChange) -> Result<(), ChangeError> {
        self.can_change(change)?;
        self.now = t;
        match change {
            LinkChange::PortValue { port, .. } => self.cause(t, port, false),
            // A cut is told after 1 ns, sooner than every promise. No port did it, so that breaks none.
            _ => {
                self.cut_once = true;
                self.waiting.extend(PORTS.map(|name| (t.after(1).unwrap(), port(name), None)));
            }
        }
        Ok(())
    }
}

fn item(name: &str) -> Step {
    Step::Offer(port(name), Offer::level(Level::High))
}

/// `LinkChange::PortValue` stands for a change that a part makes at its own port, until the contract has a form for that.
fn pull(name: &str) -> Step {
    Step::Own(port(name), LinkChange::PortValue { port: port(name), key: "pull".into(), value: Value::Text("up".into()) })
}

/// Steps 0 to 7: items, changes, a cut and its repair, and an item and a change again.
fn steps() -> Vec<Step> {
    vec![item("a"), item("b"), pull("a"), pull("b"), Step::Outside(LinkChange::Cut), Step::Outside(LinkChange::Restore), item("b"), pull("a")]
}

const QUIET_NS: u64 = 100_000;

fn broken(fault: Fault) -> Broken {
    check(&mut Made::new(fault), &steps(), QUIET_NS).expect_err("this link breaks a promise")
}

/// What comes exactly at the stated time is not too early.
#[test]
fn a_link_that_keeps_both_promises_passes() {
    let seen = check(&mut Made::new(Fault::None), &steps(), QUIET_NS).unwrap();
    let expected = [(port("a"), 5_000, 2_000), (port("b"), 3_000, 7_000)];
    assert_eq!(seen, expected.map(|(p, echo, ahead)| (p, Earliest { echo_ns: Some(echo), ahead_ns: Some(ahead) })).into());
}

#[test]
fn an_answer_that_comes_too_early_is_found() {
    assert_eq!(broken(Fault::EchoEarly), Broken::EchoTooEarly { step: 0, port: port("a"), after_ns: 4_999, stated_ns: 5_000 });
}

#[test]
fn another_port_that_hears_too_early_is_found() {
    assert_eq!(broken(Fault::OtherEarly), Broken::OtherTooEarly { step: 0, port: port("a"), other: port("b"), after_ns: 1_999, stated_ns: 2_000 });
}

/// Steps 0 and 1 are items and pass. The change of step 2 does not.
#[test]
fn a_promise_that_holds_for_items_only_is_found() {
    assert_eq!(broken(Fault::ChangeEchoEarly), Broken::EchoTooEarly { step: 2, port: port("a"), after_ns: 4_999, stated_ns: 5_000 });
    assert_eq!(broken(Fault::ChangeOtherEarly), Broken::OtherTooEarly { step: 2, port: port("a"), other: port("b"), after_ns: 1_999, stated_ns: 2_000 });
}

/// A promise holds for the whole run, whatever changes in it.
#[test]
fn a_promise_that_ends_with_a_cut_is_found() {
    assert_eq!(broken(Fault::EarlyAfterCut), Broken::EchoTooEarly { step: 6, port: port("b"), after_ns: 2_999, stated_ns: 3_000 });
}

#[test]
fn a_link_that_changes_its_answer_is_found() {
    assert_eq!(broken(Fault::OtherAnswer), Broken::AnswerChanged { step: 0, port: port("a") });
}

/// Port `quiet` is answered after 1 ns, and nothing was promised. So nothing is judged, but what was seen is there.
#[test]
fn without_an_answer_nothing_is_judged() {
    let seen = check(&mut Made::new(Fault::None), &[item("quiet"), pull("quiet")], QUIET_NS).unwrap();
    assert_eq!(seen, [(port("quiet"), Earliest { echo_ns: Some(1), ahead_ns: Some(1) })].into());
    // And a link on which nothing ever comes can be told from one that keeps its promise.
    let seen = check(&mut Older, &[item("a")], QUIET_NS).unwrap();
    assert_eq!(seen, [(port("a"), Earliest::default())].into());
}

/// The check must not pass when it could not look.
#[test]
fn a_check_that_could_not_be_made_fails() {
    assert_eq!(broken(Fault::Restless), Broken::NeverQuiet { step: 0 });
    for wrong in [item("nobody"), Step::Offer(port("a"), Offer::bytes(vec![1])), Step::Outside(LinkChange::Plug { port: port("a"), inside: false })] {
        let found = check(&mut Made::new(Fault::None), &[item("a"), wrong.clone()], QUIET_NS);
        assert!(matches!(found, Err(Broken::Failed { step: 1, .. })), "{wrong:?}: {found:?}");
    }
}
