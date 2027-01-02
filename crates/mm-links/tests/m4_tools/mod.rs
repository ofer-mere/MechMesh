//! What the rule tests of radios and services share: a driver that calls a link by the six steps in the documentation of `mm_contract::Link`, with the
//! questions of step 3; it writes down what the link says as short lines, and tries a set of checks on right and wrong links.
//!
//! **A check is a function that gets a maker of links.** The same check runs on the real links, once they are built, and today on a small link that
//! lives beside the tests: the right one must pass every check, so no check asks for the impossible, and each wrong one must fail the checks that are
//! named for it, so no check is empty.
//!
//! ```text
//! t tx n from data > who@planned, .. too far who, ..      t drop n from why          t fault port     (the offer or the question was `AtFault`)
//! t rx n from>to data @sent_at                            t asks port question: yes | no | sending
//! t rx n from>to lost why + why @sent_at                  t shows name=value         t no place port         t says port up | down
//! ```
#![allow(dead_code)]

pub mod forms;

use forms::*;
use mm_contract::{LinkChange, PortName, Sender, Value};
use mm_types::{ExactDecimal, Seed, Time};
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

pub type Check = fn(Make);

pub const S: u64 = 1_000_000_000;
pub const MS: u64 = 1_000_000;
pub const US: u64 = 1_000;

pub fn t(ns: u64) -> Time {
    Time::new(ns).unwrap()
}
pub fn port(name: &str) -> PortName {
    PortName::try_from(name.to_string()).unwrap()
}
pub fn exact(text: &str) -> Value {
    Value::Decimal(ExactDecimal::parse(text).unwrap())
}
pub fn whole(n: i64) -> Value {
    Value::Whole(n.try_into().unwrap())
}
pub fn text(s: &str) -> Value {
    Value::Text(s.into())
}
/// Takes out what `f` says, and keeps the rest in its order.
pub fn take_if<T>(list: &mut Vec<T>, f: impl Fn(&T) -> bool) -> Vec<T> {
    let (out, rest) = std::mem::take(list).into_iter().partition(f);
    *list = rest;
    out
}

// ---- Places ---------------------------------------------------------------------------------------------------------------------------------

pub const METRE: i64 = 1_000_000_000;

/// Each port on a straight way between points, `(time, place)`; before the first and after the last it stands still. `until`: a later moment is not
/// known, as with a source that has not reached it.
#[derive(Clone, Debug, Default)]
pub struct Ways {
    pub ways: BTreeMap<String, Vec<(u64, [i64; 3])>>,
    pub until: Option<u64>,
}
impl Places for Ways {
    fn place(&self, port: &PortName, at: Time) -> Result<[i64; 3], String> {
        let way = self.ways.get(&port.to_string()).ok_or("this body is nowhere")?;
        if self.until.is_some_and(|until| at.ns() > until) {
            return Err("this moment is not reached yet".into());
        }
        let at = at.ns();
        let after = way.iter().position(|(time, _)| *time > at).unwrap_or(way.len());
        if after == 0 || after == way.len() {
            return Ok(way[after.saturating_sub(1)].1);
        }
        let ((t0, p0), (t1, p1)) = (way[after - 1], way[after]);
        let between = |i: usize| p0[i] as i128 + (p1[i] as i128 - p0[i] as i128) * (at - t0) as i128 / (t1 - t0) as i128;
        Ok([0, 1, 2].map(|i| between(i) as i64))
    }
}
/// Everybody stands still.
pub fn places(list: &[(&str, [i64; 3])]) -> Ways {
    Ways { ways: list.iter().map(|(name, place)| (name.to_string(), vec![(0, *place)])).collect(), until: None }
}

// ---- What happens to a link -------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum Do {
    /// Step 1.
    Change(LinkChange),
    /// Step 3: what the part sets with its question, and the question.
    Ask(PortName, Vec<(&'static str, Value)>, AirQuestion),
    /// Step 4. What one port does in one instant stays in the order of the list.
    Offer(PortName, Offer),
    /// Step 4: the part changes its own port in its answer.
    Turns(PortName, &'static str, Value),
    /// Outputs to write down after this instant; `count` stands for the counters, `delivered/lost/passed_by/in_flight`.
    Look(Vec<&'static str>),
}

pub fn offer(at: u64, from: &str, item: Offer) -> (u64, Do) {
    (at, Do::Offer(port(from), item))
}
pub fn change(at: u64, change: LinkChange) -> (u64, Do) {
    (at, Do::Change(change))
}
pub fn cut(at: u64) -> (u64, Do) {
    change(at, LinkChange::Cut)
}
pub fn restore(at: u64) -> (u64, Do) {
    change(at, LinkChange::Restore)
}
pub fn plug(at: u64, name: &str, inside: bool) -> (u64, Do) {
    change(at, LinkChange::Plug { port: port(name), inside })
}
pub fn power(at: u64, name: &str, on: bool) -> (u64, Do) {
    change(at, LinkChange::Power { port: port(name), on })
}
pub fn set(at: u64, key: &str, value: Value) -> (u64, Do) {
    change(at, LinkChange::Set { key: key.into(), value, from: None })
}
pub fn set_from(at: u64, key: &str, value: Value, from: Sender) -> (u64, Do) {
    change(at, LinkChange::Set { key: key.into(), value, from: Some(from) })
}
/// A scenario changes a value of a port.
pub fn port_value(at: u64, name: &str, key: &str, value: Value) -> (u64, Do) {
    change(at, LinkChange::PortValue { port: port(name), key: key.into(), value })
}
/// The part changes a value of its own port, in its answer.
pub fn turns(at: u64, name: &str, key: &'static str, value: Value) -> (u64, Do) {
    (at, Do::Turns(port(name), key, value))
}
pub fn asks(at: u64, name: &str, question: AirQuestion) -> (u64, Do) {
    (at, Do::Ask(port(name), vec![], question))
}
pub fn sets_and_asks(at: u64, name: &str, key: &'static str, value: Value, question: AirQuestion) -> (u64, Do) {
    (at, Do::Ask(port(name), vec![(key, value)], question))
}
pub fn look(at: u64, names: &[&'static str]) -> (u64, Do) {
    (at, Do::Look(names.to_vec()))
}

// ---- What a link said -----------------------------------------------------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct Traffic {
    pub tx: Vec<(u64, Sent)>,
    pub rx: Vec<(u64, Delivery)>,
    pub lines: Vec<String>,
    pub counters: Counters,
}

pub fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}
/// Long data as its length and its first byte, `1028:07`.
fn short(data: &[u8]) -> String {
    if data.len() <= 8 { hex(data) } else { format!("{}:{:02x}", data.len(), data[0]) }
}
fn item(item: &Item) -> String {
    match item {
        Item::Bytes { data, .. } => short(data),
        Item::Air { data, .. } => short(&data.data),
        Item::Packet { data, from, .. } => format!("{} of {from}", short(&data.data)),
    }
}
fn why(why: &Why) -> &'static str {
    match why {
        Why::QueueFull => "queue_full",
        Why::Cut => "cut",
        Why::NoPower => "no_power",
        Why::Loss => "loss",
        Why::NotListening => "not_listening",
        Why::OwnSending => "own_sending",
        Why::Collision => "collision",
        Why::SenderStopped => "sender_stopped",
        Why::NoSuchEnd => "no_such_end",
        Why::SetDifferently => "set_differently",
        Why::TooFar => "too_far",
    }
}
/// Numbers are compared by their size: 1, 1.0 and 1e0 are one value.
fn value(value: &Value) -> String {
    match value {
        Value::Whole(n) => n.get().to_string(),
        Value::Decimal(d) => d.get().normalize().to_string(),
        Value::Number(n) => n.get().to_string(),
        Value::Text(s) => s.clone(),
        Value::Switch(b) => b.to_string(),
    }
}

impl Traffic {
    /// The lines of these kinds, the second word, in the order in which they came.
    pub fn only(&self, kinds: &[&str]) -> Vec<&str> {
        self.lines.iter().map(String::as_str).filter(|line| line.split(' ').nth(1).is_some_and(|kind| kinds.contains(&kind))).collect()
    }
    /// What came of everything that reached this port: `1010001000 07` or `1010001000 lost collision`.
    pub fn at(&self, name: &str) -> Vec<String> {
        let here = self.rx.iter().filter(|(_, d)| d.to.to_string() == name);
        here.map(|(now, d)| d.item.as_ref().map_or_else(|| format!("{now} lost {}", reasons(&d.why)), |i| format!("{now} {}", item(i)))).collect()
    }
    /// Delivered, lost, passed by, in flight, after everything.
    pub fn end(&self) -> [u64; 4] {
        let c = &self.counters;
        [c.delivered, c.lost, c.passed_by, c.in_flight]
    }
}
fn reasons(list: &[Why]) -> String {
    list.iter().map(why).collect::<Vec<_>>().join(" + ")
}

// ---- The driver ------------------------------------------------------------------------------------------------------------------------------

/// The engine asks the parts in the order of their names. The other two orders never happen; a link promises that the result does not depend on it.
#[derive(Clone, Copy, PartialEq)]
enum Order {
    Names,
    Backwards,
    Turned,
}
fn in_order(mut acts: Vec<(PortName, Do)>, order: Order) -> Vec<(PortName, Do)> {
    // What one port does stays in the order in which its part gave it
    acts.sort_by_key(|(from, _)| from.to_string());
    match order {
        Order::Names => {}
        Order::Backwards => acts.sort_by_key(|(from, _)| std::cmp::Reverse(from.to_string())),
        Order::Turned => {
            let first = acts.first().map(|(from, _)| from.clone());
            let of_first = take_if(&mut acts, |(from, _)| Some(from) == first.as_ref());
            acts.extend(of_first);
        }
    }
    acts
}

/// Runs a link over a list of what happens, up to `end` and including it.
fn drive(mut link: Box<dyn Link>, list: &[(u64, Do)], end: u64, order: Order) -> Traffic {
    let mut said = Traffic::default();
    let mut list: Vec<(u64, Do)> = list.to_vec();
    list.sort_by_key(|(at, _)| *at);
    let mut instants = 0;
    fn drops(link: &mut dyn Link, now: u64, said: &mut Traffic) {
        let mut out = vec![];
        link.drops(t(now), &mut out);
        said.lines.extend(out.iter().map(|d| format!("{now} drop {} {} {}", d.n, d.from, why(&d.why))));
    }
    fn part_sets(link: &mut dyn Link, now: u64, from: &PortName, key: &str, value: &Value) {
        let change = LinkChange::PortValue { port: from.clone(), key: key.into(), value: value.clone() };
        link.can_change(&change).unwrap_or_else(|e| panic!("{change:?} is refused: {e}"));
        link.change(t(now), &change).unwrap();
    }
    loop {
        let (planned, wanted) = (list.first().map(|(at, _)| *at), link.next().map(Time::ns));
        let Some(now) = planned.into_iter().chain(wanted).min().filter(|now| *now <= end) else { break };
        let here = list.iter().take_while(|(at, _)| *at == now).count();
        let (mut questions, mut acts, mut looks, mut changed) = (vec![], vec![], vec![], false);
        for (_, what) in list.drain(..here) {
            match what {
                // Step 1
                Do::Change(c) => {
                    changed = true;
                    link.can_change(&c).unwrap_or_else(|e| panic!("{c:?} is refused: {e}"));
                    link.change(t(now), &c).unwrap_or_else(|e| panic!("{c:?} was accepted by `can_change` and is refused by `change`: {e}"));
                    drops(&mut *link, now, &mut said);
                }
                Do::Ask(ref from, ..) => questions.push((from.clone(), what)),
                Do::Offer(ref from, _) | Do::Turns(ref from, ..) => acts.push((from.clone(), what)),
                Do::Look(names) => looks.extend(names),
            }
        }
        // A moment of looking is no instant for the link
        if changed || !questions.is_empty() || !acts.is_empty() || wanted == Some(now) {
            // Step 2
            let due = changed || link.next() == Some(t(now));
            if due {
                let mut out = vec![];
                link.deliver(t(now), &mut out);
                out.sort_by_key(|d| (d.n, d.to.to_string()));
                for d in out {
                    assert!(d.sent_at < t(now), "an arrival is later than its offer: {d:?}");
                    assert_eq!(d.item.is_none(), !d.why.is_empty(), "either something arrives or a reason is given: {d:?}");
                    let words = d.item.as_ref().map_or_else(|| format!("lost {}", reasons(&d.why)), item);
                    said.lines.push(format!("{now} rx {} {}>{} {words} @{}", d.n, d.from, d.to, d.sent_at.ns()));
                    said.rx.push((now, d));
                }
                let mut out = vec![];
                link.report(t(now), &mut out);
                assert!(out.is_empty() || link.facts().ports_notice_cut, "this kind of link says nothing by itself");
                out.sort_by_key(|(to, _)| to.to_string());
                said.lines.extend(out.iter().map(|(to, up)| format!("{now} says {to} {}", if *up { "up" } else { "down" })));
                drops(&mut *link, now, &mut said);
            }
            // Step 3: every question is answered before the first offer of this instant
            for (from, what) in in_order(questions, order) {
                let Do::Ask(_, sets, question) = what else { unreachable!() };
                sets.iter().for_each(|(key, value)| part_sets(&mut *link, now, &from, key, value));
                let words = match question {
                    AirQuestion::Energy => "energy",
                    AirQuestion::Frame => "frame",
                };
                said.lines.push(match link.ask(t(now), &from, question) {
                    Ok(AnswerIs::Yes(true)) => format!("{now} asks {from} {words}: yes"),
                    Ok(AnswerIs::Yes(false)) => format!("{now} asks {from} {words}: no"),
                    Ok(AnswerIs::YouAreSending) => format!("{now} asks {from} {words}: sending"),
                    Err(LinkError::AtFault { port, .. }) => format!("{now} fault {port}"),
                    Err(LinkError::NoPlace { port, .. }) => format!("{now} no place {port}"),
                });
            }
            // Step 4
            let mut offered = false;
            for (from, what) in in_order(acts, order) {
                match what {
                    Do::Turns(_, key, value) => part_sets(&mut *link, now, &from, key, &value),
                    Do::Offer(_, item) => {
                        offered = true;
                        match link.offer(t(now), &from, &item) {
                            Ok(()) => {}
                            Err(LinkError::AtFault { port, why }) => {
                                assert!(port == from && !why.is_empty(), "{port} is named for what {from} sent, with a sentence");
                                said.lines.push(format!("{now} fault {port}"));
                            }
                            Err(LinkError::NoPlace { port, why }) => {
                                assert!(!why.is_empty());
                                said.lines.push(format!("{now} no place {port}"));
                                // This ends the run
                                said.counters = link.counters();
                                return said;
                            }
                        }
                    }
                    _ => unreachable!(),
                }
            }
            if due || offered {
                let mut out = vec![];
                link.decide(t(now), &mut out);
                out.sort_by_key(|s| s.n);
                for s in out {
                    let legs: Vec<String> = s.legs.iter().map(|(to, planned)| format!("{to}@{}", planned.ns())).collect();
                    let far: Vec<String> = s.too_far.iter().map(PortName::to_string).collect();
                    let far = if far.is_empty() { String::new() } else { format!(" too far {}", far.join(", ")) };
                    said.lines.push(format!("{now} tx {} {} {} > {}{far}", s.n, s.from, item(&s.item), legs.join(", ")));
                    said.tx.push((now, s));
                }
                drops(&mut *link, now, &mut said);
            }
        }
        assert!(link.next().is_none_or(|next| next > t(now)), "the link wants a moment that is not later than {now}");
        let c = link.counters();
        assert_eq!(c.sent, c.delivered + c.lost + c.passed_by + c.in_flight, "at {now}: {c:?}");
        if !looks.is_empty() {
            let mut shown = BTreeMap::new();
            link.outputs(t(now), &mut shown);
            let show = |name: &&str| match *name {
                "count" => format!("count={}/{}/{}/{}", c.delivered, c.lost, c.passed_by, c.in_flight),
                name => format!("{name}={}", shown.get(name).map_or("missing".into(), value)),
            };
            said.lines.push(format!("{now} shows {}", looks.iter().map(show).collect::<Vec<_>>().join(" ")));
        }
        instants += 1;
        assert!(instants < 1_000_000, "the link does not come to an end");
    }
    said.counters = link.counters();
    said
}

/// A link and its ends, to be made again for every run.
pub struct Plan<'a> {
    pub make: Make<'a>,
    pub spec: LinkSpec,
    pub ends: Vec<(PortName, PortSpec)>,
    pub places: Option<Ways>,
    pub seed: u64,
}

impl Plan<'_> {
    pub fn made(&self) -> Made {
        let places = self.places.clone().map(|ways| Arc::new(ways) as Arc<dyn Places>);
        (self.make)(&self.spec, &self.ends, &Seed::from(self.seed), places)
    }
    pub fn link(&self) -> Box<dyn Link> {
        self.made().unwrap_or_else(|e| panic!("this link cannot be made: {e}"))
    }
    /// It cannot be made, and the sentence says one of these words.
    pub fn is_refused(&self, words: &str) {
        let sentence = self.made().err().unwrap_or_else(|| panic!("a link that should be refused is made ({words})"));
        assert!(sentence.contains(words), "{sentence:?} does not name {words:?}");
    }
    /// All that is said until the end. The parts ask and send in three orders. Only `n` may differ then: it counts the offers, and the engine always
    /// gives them in the order of the names.
    pub fn run(&self, list: &[(u64, Do)], end: u64) -> Traffic {
        let without_n = |said: &Traffic| {
            let line = |line: &String| {
                let mut words: Vec<&str> = line.split(' ').collect();
                if ["tx", "rx", "drop"].contains(&words[1]) {
                    words[2] = "";
                }
                words.join(" ")
            };
            let mut lines: Vec<String> = said.lines.iter().map(line).collect();
            lines.sort();
            lines
        };
        let by_name = drive(self.link(), list, end, Order::Names);
        for order in [Order::Backwards, Order::Turned] {
            assert_eq!(without_n(&by_name), without_n(&drive(self.link(), list, end, order)), "the order in which the parts are served changes the result");
        }
        by_name
    }
    /// What `can_change` answers; `change` must agree.
    pub fn takes(&self, what: &LinkChange) -> bool {
        let new = self.link().can_change(what);
        if let Err(e) = &new {
            assert!(!e.to_string().is_empty(), "a refusal has a sentence");
        }
        assert_eq!(self.link().change(t(5), what).is_ok(), new.is_ok(), "{what:?}: `change` and `can_change` do not agree");
        new.is_ok()
    }
}

/// The changes that every kind of link takes, and some that none takes. `name` is a port of the link.
pub fn takes_the_common_changes(plan: &Plan, name: &str) {
    for change in [
        LinkChange::Cut,
        LinkChange::Restore,
        LinkChange::Plug { port: port(name), inside: false },
        LinkChange::Plug { port: port(name), inside: true },
        LinkChange::Power { port: port(name), on: false },
        LinkChange::Power { port: port(name), on: true },
    ] {
        assert!(plan.takes(&change), "{change:?} is refused");
    }
    for change in [
        LinkChange::Plug { port: port("nobody.x"), inside: false },
        LinkChange::Power { port: port("nobody.x"), on: false },
        LinkChange::Set { key: "colour".into(), value: whole(1), from: None },
        LinkChange::PortValue { port: port(name), key: "colour".into(), value: whole(1) },
    ] {
        assert!(!plan.takes(&change), "{change:?} is taken");
    }
}

// ---- Right and wrong links -------------------------------------------------------------------------------------------------------------------

/// `right` passes every check, each of `wrong` fails at least the checks that are named for it, and no check is without a wrong link that fails it.
/// A check whose name begins with `a_thousand` is slow, so it only meets the wrong links that name it.
pub fn try_checks(checks: &[(&'static str, Check)], right: Make, wrong: &[(&str, Make, &[&str])]) {
    let failed: Vec<_> = checks.iter().filter(|(_, check)| catch_unwind(AssertUnwindSafe(|| check(right))).is_err()).map(|(name, _)| name).collect();
    assert!(failed.is_empty(), "the right link fails {failed:?}");
    let mut found = BTreeSet::new();
    for (what, make, named) in wrong {
        let fast = |(name, _): &&(&'static str, Check)| !name.starts_with("a_thousand") || named.contains(name);
        let fails = |(name, check): &(&'static str, Check)| catch_unwind(AssertUnwindSafe(|| check(*make))).is_err().then_some(*name);
        let failed: Vec<&str> = checks.iter().filter(fast).filter_map(fails).collect();
        println!("FOUND {what}: {failed:?}");
        for name in *named {
            assert!(failed.contains(name), "the link with {what:?} passes {name}. It fails only {failed:?}");
        }
        found.extend(failed);
    }
    let empty: Vec<_> = checks.iter().map(|(name, _)| *name).filter(|name| !found.contains(name)).collect();
    assert!(empty.is_empty(), "no wrong link fails {empty:?}");
}

/// One test of the real link for each check, and the list of all checks for the test of the tests.
#[macro_export]
macro_rules! m4_checks {
    ($($name:ident),* $(,)?) => {
        const CHECKS: &[(&'static str, $crate::m4_tools::Check)] = &[$((stringify!($name), $name)),*];
        mod real {
            $(
                #[test]
                #[ignore = "waits for the links of milestone 4"]
                fn $name() {
                    super::$name(&super::m4_tools::forms::real);
                }
            )*
        }
    };
}
