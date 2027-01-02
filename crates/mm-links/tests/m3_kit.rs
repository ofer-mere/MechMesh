//! What the rule tests of milestone 3 share: a driver that calls a link by the six steps in the documentation of `Link`, writes down what the
//! link says as short lines, and tries a set of checks on right and wrong links.
//!
//! **A check is a function that gets a maker of links.** The same check runs on the real links (`mm_links::make`, waiting for the package that
//! builds them) and today on a small link that lives beside the tests: the right one must pass every check, so no check asks for the impossible,
//! and each wrong one must fail the checks that are named for it, so no check is empty.
//!
//! What the lines say (`t` is the instant, `n` the number of the item, `a` the attempt):
//!
//! ```text
//! t tx n.a from item            t drop n from why         t fault port         (the offer was `AtFault`)
//! t rx n from>to item @sent_at  t says port what          t shows name=value   (asked for with `Do::Look`)
//! ```
#![allow(dead_code)]

use mm_contract::*;
use mm_types::{Count, ExactDecimal, Seed, Time};
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};

pub type Made = Result<Box<dyn Link>, String>;
pub type Make<'a> = &'a dyn Fn(&LinkSpec, &[(PortName, PortSpec)], &Seed) -> Made;
pub type Check = fn(Make);

pub fn t(ns: u64) -> Time {
    Time::new(ns).unwrap()
}
pub fn count(n: u64) -> Count {
    Count::new(n).unwrap()
}
/// Takes out what `f` says, and keeps the rest in its order.
pub fn take_if<T>(list: &mut Vec<T>, f: impl Fn(&T) -> bool) -> Vec<T> {
    let (out, rest) = std::mem::take(list).into_iter().partition(f);
    *list = rest;
    out
}

pub fn port(name: &str) -> PortName {
    PortName::try_from(name.to_string()).unwrap()
}
pub fn share(text: &str) -> Value {
    Value::Decimal(ExactDecimal::parse(text).unwrap())
}
pub fn whole(n: i64) -> Value {
    Value::Whole(n.try_into().unwrap())
}

// ---- What happens to a link ---------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum Do {
    Offer(PortName, Offer),
    Change(LinkChange),
    /// Outputs of the link to write down after this instant; `count` stands for the counters, `delivered/lost/in_flight`.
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
pub fn set_from(at: u64, key: &str, value: Value, from: &str) -> (u64, Do) {
    change(at, LinkChange::Set { key: key.into(), value, from: Some(Sender::Port(port(from))) })
}
pub fn look(at: u64, names: &[&'static str]) -> (u64, Do) {
    (at, Do::Look(names.to_vec()))
}

/// What a device does in the turn in which this arrives.
pub type Device<'a> = &'a dyn Fn(u64, &Delivery) -> Option<Offer>;

pub fn nobody(_: u64, _: &Delivery) -> Option<Offer> {
    None
}

// ---- What a link said ---------------------------------------------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct Traffic {
    pub tx: Vec<(u64, Sent)>,
    pub rx: Vec<(u64, Delivery)>,
    pub drops: Vec<(u64, Dropped)>,
    pub lines: Vec<String>,
    pub counters: Counters,
}

pub fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

fn status(status: Status) -> &'static str {
    match status {
        Status::Ok => "ok",
        Status::NoAddress => "no_address",
        Status::DeviceSilent => "device_silent",
        Status::RefusedByte => "refused_byte",
        Status::BusStuck => "bus_stuck",
        Status::QueueFull => "queue_full",
        _ => "?",
    }
}

fn level(level: Level) -> &'static str {
    match level {
        Level::High => "high",
        Level::Low => "low",
        Level::Open => "open",
        _ => "?",
    }
}

pub fn item(item: &Item) -> String {
    match item {
        Item::Bytes(b) => format!("bytes {}", hex(&b.data)),
        Item::Can(f) => format!("can {:x}:{}", f.id, hex(&f.data.data)),
        // The length, and the first byte to tell frames apart
        Item::Ethernet(f) => format!("frame {}:{:02x}", f.frame.data.len(), f.frame.data.first().copied().unwrap_or(0)),
        Item::Level(l) => level(*l).into(),
        Item::Request(r) => format!("asks {} {:x}:{} read {}", r.id.get(), r.address, hex(&r.write.data), r.read),
        Item::Response(r) => format!("answers {} {}:{}", r.id.get(), status(r.status), hex(&r.data.data)),
        Item::Report(_) => panic!("a link gives a report with `report` and never as an item"),
        _ => panic!("a kind of item that no rule of milestone 3 knows"),
    }
}

fn what(what: &What) -> String {
    match what {
        What::Up(true) => "up".into(),
        What::Up(false) => "down".into(),
        What::QueueFull { count } => format!("queue_full {}", count.get()),
        What::Level(l) => level(*l).into(),
        What::Response { id, status: s } => format!("answers {} {}", id.get(), status(*s)),
        _ => panic!("a report that no rule of milestone 3 knows"),
    }
}

fn why(why: Why) -> &'static str {
    match why {
        Why::QueueFull => "queue_full",
        Why::Replaced => "replaced",
        Why::Cut => "cut",
        Why::NoPower => "no_power",
        Why::Loss => "loss",
        _ => "?",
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
    /// The lines of these kinds (`tx`, `rx`, `says`, `drop`, `fault`, `shows`), in the order in which they came.
    pub fn only(&self, kinds: &[&str]) -> Vec<&str> {
        self.lines.iter().map(String::as_str).filter(|line| line.split(' ').nth(1).is_some_and(|kind| kinds.contains(&kind))).collect()
    }
    /// What reached a port: arrivals with something in them, and what the link says to it. `1000 high`, `1000 says low`.
    pub fn heard(&self, name: &str) -> Vec<String> {
        let words = |line: &String| {
            let words: Vec<&str> = line.split(' ').collect();
            match words[1] {
                "rx" if words[3].ends_with(&format!(">{name}")) && words[4] != "lost" => Some(format!("{} {}", words[0], words[4..words.len() - 1].join(" "))),
                "says" if words[2] == name => Some(format!("{} says {}", words[0], words[3..].join(" "))),
                _ => None,
            }
        };
        self.lines.iter().filter_map(words).collect()
    }
    /// Delivered, lost, in flight, after everything.
    pub fn end(&self) -> (u64, u64, u64) {
        (self.counters.delivered.get(), self.counters.lost.get(), self.counters.in_flight.get())
    }
}

// ---- The driver ------------------------------------------------------------------------------------------------------------------------

fn from(offer: &(PortName, Offer)) -> String {
    offer.0.to_string()
}

/// Runs a link over a list of what happens, up to `end` and including it. `backwards`: the offers of one instant come in the reverse order of
/// the ports. The engine never does that; a link promises that the result does not depend on it.
fn drive(mut link: Box<dyn Link>, list: &[(u64, Do)], device: Device, end: u64, backwards: bool) -> Traffic {
    let mut said = Traffic::default();
    let mut list: Vec<(u64, Do)> = list.to_vec();
    list.sort_by_key(|(at, _)| *at);
    let mut instants = 0;
    // What the engine does before the first instant looks the same to a link as a change at 0
    loop {
        let (planned, wanted) = (list.first().map(|(at, _)| *at), link.next().map(Time::ns));
        let Some(now) = planned.into_iter().chain(wanted).min().filter(|now| *now <= end) else { break };
        let here: Vec<Do> = list.extract(now);
        let (mut offers, mut looks, mut changed) = (vec![], vec![], false);
        let drops = |link: &mut Box<dyn Link>, said: &mut Traffic| {
            let mut out = vec![];
            link.drops(t(now), &mut out);
            assert!(out.is_sorted_by_key(|d| d.n), "drops come in the order of n");
            for d in out {
                said.lines.push(format!("{now} drop {} {} {}", d.n.get(), d.from, why(d.why)));
                said.drops.push((now, d));
            }
        };
        let alone = here.iter().all(|what| matches!(what, Do::Look(_))) && wanted != Some(now);
        for what in here {
            match what {
                Do::Change(c) => {
                    changed = true;
                    link.can_change(&c).unwrap_or_else(|e| panic!("{c:?} is refused: {e}"));
                    link.change(t(now), &c).unwrap_or_else(|e| panic!("{c:?} was accepted by `can_change` and is refused by `change`: {e}"));
                    drops(&mut link, &mut said);
                }
                Do::Offer(from, item) => offers.push((from, item)),
                Do::Look(names) => looks.extend(names),
            }
        }
        // A moment of looking is no instant for the link
        if !alone {
            let due = changed || link.next() == Some(t(now));
            let mut answers = vec![];
            if due {
                let mut out = vec![];
                link.deliver(t(now), &mut out);
                out.sort_by_key(|d| (d.n, d.to.to_string()));
                for d in out {
                    assert!(d.sent_at < t(now), "an arrival is later than its offer: {d:?}");
                    if !matches!(d.items.first(), Some(Item::Bytes(_))) && !d.items.is_empty() {
                        assert!(d.items.len() == 1 && d.lost.is_empty(), "one whole item, or none: {d:?}");
                    }
                    assert!(!d.items.is_empty() || !d.lost.is_empty(), "either something arrives or something is lost: {d:?}");
                    let items: Vec<String> = d.items.iter().map(item).collect();
                    let words = if items.is_empty() { "lost".into() } else { items.join(" + ") };
                    said.lines.push(format!("{now} rx {} {}>{} {words} @{}", d.n.get(), d.from, d.to, d.sent_at.ns()));
                    if !d.items.is_empty() {
                        answers.extend(device(now, &d).map(|answer| (d.to.clone(), answer)));
                    }
                    said.rx.push((now, d));
                }
                let mut out = vec![];
                link.report(t(now), &mut out);
                out.sort_by_key(|r| r.to.to_string());
                said.lines.extend(out.iter().map(|r| format!("{now} says {} {}", r.to, what(&r.what))));
                drops(&mut link, &mut said);
            }
            offers.extend(answers);
            offers.sort_by_key(from);
            if backwards {
                // Two offers of one port stay in the order in which the part gave them
                offers.sort_by_key(|offer| std::cmp::Reverse(from(offer)));
            }
            let offered = !offers.is_empty();
            for (from, item) in offers {
                match link.offer(t(now), &from, &item) {
                    Ok(()) => {}
                    Err(LinkError::AtFault { port, why }) => {
                        assert!(port == from && !why.is_empty(), "{port} is named for what {from} sent, with a sentence");
                        said.lines.push(format!("{now} fault {port}"));
                    }
                    Err(e) => panic!("{from} cannot send {item:?}: {e}"),
                }
            }
            if due || offered {
                let mut out = vec![];
                link.decide(t(now), &mut out);
                for s in out {
                    let ties: String = s.tied_with.iter().map(|p| format!(" tie {p}")).collect();
                    said.lines.push(format!("{now} tx {}.{} {} {}{ties}", s.n.get(), s.attempt, s.from, item(&s.item)));
                    said.tx.push((now, s));
                }
                drops(&mut link, &mut said);
            }
        }
        assert!(link.next().is_none_or(|next| next > t(now)), "step 6: the link wants a moment that is not later than {now}");
        let c = link.counters();
        assert_eq!(c.sent.get(), c.delivered.get() + c.lost.get() + c.in_flight.get());
        if !looks.is_empty() {
            let mut shown = BTreeMap::new();
            link.outputs(t(now), &mut shown);
            let show = |name: &&str| match *name {
                "count" => format!("count={}/{}/{}", c.delivered.get(), c.lost.get(), c.in_flight.get()),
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

trait Extract {
    fn extract(&mut self, now: u64) -> Vec<Do>;
}
impl Extract for Vec<(u64, Do)> {
    fn extract(&mut self, now: u64) -> Vec<Do> {
        let n = self.iter().take_while(|(at, _)| *at == now).count();
        self.drain(..n).map(|(_, what)| what).collect()
    }
}

/// A link and its ends, to be made again for every run.
pub struct Plan<'a> {
    pub make: Make<'a>,
    pub spec: LinkSpec,
    pub ends: Vec<(PortName, PortSpec)>,
    pub seed: u64,
}

impl Plan<'_> {
    pub fn made(&self) -> Made {
        (self.make)(&self.spec, &self.ends, &Seed::from(self.seed))
    }
    pub fn link(&self) -> Box<dyn Link> {
        self.made().unwrap_or_else(|e| panic!("this link cannot be made: {e}"))
    }
    /// All that is said until the end. The offers of one instant come in both orders of the ports. Only `n` may differ then: it counts the
    /// offers, and the engine always gives them in the order of the names.
    pub fn run_with(&self, list: &[(u64, Do)], device: Device, end: u64) -> Traffic {
        let forwards = drive(self.link(), list, device, end, false);
        let backwards = drive(self.link(), list, device, end, true);
        let without_n = |said: &Traffic| {
            let line = |line: &String| {
                let mut words: Vec<&str> = line.split(' ').collect();
                if ["tx", "rx", "drop"].contains(&words[1]) {
                    words[2] = words[2].split_once('.').map_or("", |(_, attempt)| attempt);
                }
                words.join(" ")
            };
            let mut lines: Vec<String> = said.lines.iter().map(line).collect();
            lines.sort();
            lines
        };
        assert_eq!(without_n(&forwards), without_n(&backwards), "the order of the offers of one instant changes the result");
        forwards
    }
    pub fn run(&self, list: &[(u64, Do)], end: u64) -> Traffic {
        self.run_with(list, &nobody, end)
    }
    /// What `can_change` answers. It is asked again after `list`: the answer may not depend on the state of the link.
    pub fn takes(&self, what: &LinkChange) -> bool {
        let new = self.link().can_change(what);
        if let Err(e) = &new {
            assert!(!e.to_string().is_empty(), "a refusal has a sentence");
        }
        let mut link = self.link();
        link.change(t(5), &LinkChange::Cut).unwrap();
        for (name, _) in &self.ends {
            link.change(t(5), &LinkChange::Power { port: name.clone(), on: false }).unwrap();
        }
        assert_eq!(link.can_change(what).is_ok(), new.is_ok(), "{what:?}: the answer depends on the state of the link");
        assert_eq!(self.link().change(t(5), what).is_ok(), new.is_ok(), "{what:?}: `change` and `can_change` do not agree");
        new.is_ok()
    }
}

/// The changes that every kind of link of milestone 3 takes, and some that none takes. `name` is a port of the link.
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

// ---- Right and wrong links -------------------------------------------------------------------------------------------------------------

/// A link that hears of a change only after the arrivals of its instant. "A change by a scenario takes effect in step 1, before links deliver."
pub struct ChangesLast(pub Box<dyn Link>, pub Vec<LinkChange>);

impl Link for ChangesLast {
    fn facts(&self) -> LinkFacts {
        self.0.facts()
    }
    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        self.0.offer(at, from, item)
    }
    fn decide(&mut self, t: Time, out: &mut Vec<Sent>) {
        self.0.decide(t, out);
    }
    fn next(&self) -> Option<Time> {
        self.0.next()
    }
    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>) {
        self.0.deliver(t, out);
        self.1.drain(..).for_each(|change| self.0.change(t, &change).unwrap());
    }
    fn counters(&self) -> Counters {
        self.0.counters()
    }
    fn change(&mut self, _: Time, change: &LinkChange) -> Result<(), ChangeError> {
        self.0.can_change(change)?;
        self.1.push(change.clone());
        Ok(())
    }
    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError> {
        self.0.can_change(change)
    }
    fn report(&mut self, t: Time, out: &mut Vec<Report>) {
        self.0.report(t, out);
    }
    fn drops(&mut self, t: Time, out: &mut Vec<Dropped>) {
        self.0.drops(t, out);
    }
    fn outputs(&self, t: Time, out: &mut BTreeMap<String, Value>) {
        self.0.outputs(t, out);
    }
}

/// `right` passes every check, each of `wrong` fails at least the checks that are named for it, and no check is without a wrong link that fails it.
pub fn try_checks(checks: &[(&'static str, Check)], right: Make, wrong: &[(&str, Make, &[&str])]) {
    let failed: Vec<_> = checks.iter().filter(|(_, check)| catch_unwind(AssertUnwindSafe(|| check(right))).is_err()).map(|(name, _)| name).collect();
    assert!(failed.is_empty(), "the right link fails {failed:?}");
    let mut found = BTreeSet::new();
    for (what, make, named) in wrong {
        let fails = |(name, check): &(&'static str, Check)| catch_unwind(AssertUnwindSafe(|| check(*make))).is_err().then_some(*name);
        let failed: Vec<&str> = checks.iter().filter_map(fails).collect();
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
macro_rules! checks {
    ($($name:ident),* $(,)?) => {
        const CHECKS: &[(&'static str, $crate::kit::Check)] = &[$((stringify!($name), $name)),*];
        mod real {
            $(
                #[test]
                #[ignore = "waits for W4"]
                fn $name() {
                    super::$name(&mm_links::make);
                }
            )*
        }
    };
}
