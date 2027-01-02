//! Rule tests of the USB cable of version 1: it carries bytes in both directions, without a limit of the rate, and they arrive after the smallest delay, 1,000 ns
//! here, and the condition `delay`. Everything else about USB is not modelled. What a cut, a plug and the power mean is said in the documentation of
//! `mm_contract::Link` for every cable whose ports notice a cut.
//!
//! How the link cuts the bytes into pieces is its own matter: the checks look at the bytes that arrive at a port in one instant.

mod m4_tools;

use m4_tools::forms::*;
use m4_tools::*;
use mm_contract::{ChangeError, LinkChange, LinkFacts, PortName, Value};
use mm_types::{Seed, Time};
use std::collections::BTreeMap;
use std::sync::Arc;

fn cable(make: Make) -> Plan {
    let ends = vec![(port("laptop.usb"), plain_end()), (port("radio.usb"), plain_end())];
    let spec = link_spec("cable", "usb-wire", 1000, ends.iter().map(|(name, _)| name.clone()).collect());
    Plan { make, spec, ends, places: None, seed: 1 }
}
fn laptop(at: u64, data: &[u8]) -> (u64, Do) {
    offer(at, "laptop.usb", bytes_offer(data))
}
fn radio_sends(at: u64, data: &[u8]) -> (u64, Do) {
    offer(at, "radio.usb", bytes_offer(data))
}
/// The bytes that arrive at a port, together for each instant.
fn bytes(said: &Traffic, name: &str) -> Vec<(u64, Vec<u8>)> {
    let mut all: Vec<(u64, Vec<u8>)> = vec![];
    for (at, d) in said.rx.iter().filter(|(_, d)| d.to == port(name)) {
        let Some(Item::Bytes { data, .. }) = &d.item else { continue };
        match all.last_mut().filter(|(last, _)| last == at) {
            Some((_, before)) => before.extend(data),
            None => all.push((*at, data.clone())),
        }
    }
    all
}

fn what_a_usb_cable_is(make: Make) {
    let facts = cable(make).link().facts();
    assert_eq!((facts.smallest_delay_ns, facts.keeps_order, facts.ports_notice_cut, facts.sends_again), (1000, true, true, false));
    let refused = |words: &str, change: &dyn Fn(&mut Plan)| {
        let mut plan = cable(make);
        change(&mut plan);
        plan.is_refused(words);
    };
    refused("", &|plan| plan.spec.sends_again = true);
    refused("colour", &|plan| drop(plan.spec.conditions.insert("colour".into(), whole(1))));
    refused("", &|plan| plan.ends[0].1 = radio(433, None, &[]));
    refused("", &|plan| {
        plan.ends.push((port("hub.usb"), plain_end()));
        plan.spec.ends.push(port("hub.usb"));
    });
    // Its definition always gives a length. It changes nothing
    let mut plan = cable(make);
    plan.spec.settings.insert("length".into(), exact("5"));
    assert_eq!(bytes(&plan.run(&[laptop(0, &[1])], S), "radio.usb"), [(1000, vec![1])]);
}

fn what_can_change(make: Make) {
    let plan = cable(make);
    takes_the_common_changes(&plan, "radio.usb");
    let delay = |value: Value| plan.takes(&LinkChange::Set { key: "delay".into(), value, from: None });
    assert!(delay(whole(0)) && delay(whole(5)) && !delay(whole(-1)) && !delay(text("long")));
}

/// 4,096 bytes need no time of their own. The two directions know nothing of each other. Each byte is counted.
fn bytes_arrive_together(make: Make) {
    let long: Vec<u8> = (0..4096).map(|k| (k % 251) as u8).collect();
    let said = cable(make).run(&[laptop(5, &long), laptop(5, &[1, 2]), radio_sends(5, &[3]), laptop(6, &[4])], S);
    let together = [&long[..], &[1, 2]].concat();
    assert_eq!((bytes(&said, "radio.usb"), bytes(&said, "laptop.usb")), (vec![(1005, together), (1006, vec![4])], vec![(1005, vec![3])]));
    assert_eq!((said.end(), said.only(&["says", "drop"]).len()), ([4100, 0, 0, 0], 0));
    let said = cable(make).run(&[offer(0, "radio.usb", air_offer(&[1], 5))], S);
    assert_eq!((said.only(&["fault"]), said.end()), (vec!["0 fault radio.usb"], [0, 0, 0, 0]));
}

/// A delay holds for what is sent after it was set. A cable keeps the order: what is sent later does not arrive earlier.
fn a_delay(make: Make) {
    let mut plan = cable(make);
    plan.spec.conditions.insert("delay".into(), whole(MS as i64));
    let said = plan.run(&[laptop(0, &[1]), set(10, "delay", whole(0)), laptop(10, &[2]), radio_sends(10, &[3]), laptop(2 * MS, &[4])], S);
    assert_eq!(bytes(&said, "radio.usb"), [(MS + 1000, vec![1, 2]), (2 * MS + 1000, vec![4])]);
    assert_eq!(bytes(&said, "laptop.usb"), [(1010, vec![3])]);
}

/// What is on its way at a cut is lost, also what would arrive in that instant; nothing comes back by itself. Both ends notice it one smallest delay later, and
/// the repair too. A second cut is no news.
fn a_cut(make: Make) {
    for (at, good) in [(1, 0), (1000, 0), (1001, 2)] {
        let said = cable(make).run(&[laptop(0, &[1, 2]), cut(at), cut(at + 1), laptop(5000, &[3]), restore(9000), laptop(10_000, &[4])], S);
        let mut expected = vec![(11_000, vec![4])];
        if good > 0 {
            expected.insert(0, (1000, vec![1, 2]));
        }
        assert_eq!((bytes(&said, "radio.usb"), said.end()), (expected, [good + 1, 3 - good, 0, 0]));
        let told = |at: u64, what: &str| ["laptop", "radio"].map(|name| format!("{at} says {name}.usb {what}"));
        assert_eq!(said.only(&["says"]), [told(at + 1000, "down"), told(10_000, "up")].concat());
    }
}

/// The output `up` tells of the cable itself: a cut makes it false at once, a pulled plug does not.
fn whether_it_is_up(make: Make) {
    let up = |at: u64| look(at, &["up"]);
    let said = cable(make).run(&[up(0), cut(10), up(10), restore(20), up(20), plug(30, "radio.usb", false), up(30)], S);
    assert_eq!(said.only(&["shows"]), ["0 shows up=true", "10 shows up=false", "20 shows up=true", "30 shows up=true"]);
}

/// A plug that is pulled is noticed at both ends. So is a part that loses its power, but by the other end only: nobody is told who has no power.
fn an_end_goes_away(make: Make) {
    let said = cable(make).run(&[laptop(0, &[1]), plug(1000, "radio.usb", false), laptop(3000, &[2]), plug(5000, "radio.usb", true), laptop(6000, &[3])], S);
    assert_eq!((bytes(&said, "radio.usb"), said.end()), (vec![(7000, vec![3])], [1, 2, 0, 0]));
    assert_eq!(said.only(&["says"]), ["2000 says laptop.usb down", "2000 says radio.usb down", "6000 says laptop.usb up", "6000 says radio.usb up"]);
    let said = cable(make).run(&[laptop(0, &[1]), power(1000, "radio.usb", false), laptop(3000, &[2]), power(5000, "radio.usb", true), laptop(6000, &[3])], S);
    assert_eq!((bytes(&said, "radio.usb"), said.end()), (vec![(7000, vec![3])], [1, 2, 0, 0]));
    assert_eq!(said.only(&["says"]), ["2000 says laptop.usb down", "6000 says laptop.usb up", "6000 says radio.usb up"]);
}

m4_checks![what_a_usb_cable_is, what_can_change, bytes_arrive_together, a_delay, a_cut, whether_it_is_up, an_end_goes_away];

// ---- A small cable, right or wrong in one way ----------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    BytesTakeTime,
    OneDirection,
    CountsItems,
    Overtakes,
    DelayInstead,
    DeadCut,
    SendsAgain,
    ToldAtOnce,
    TellsTwice,
    TellsNobody,
    TellsTheDead,
    DeadEndsHear,
    AlwaysUp,
    UpWithThePlug,
    MadeOfAnything,
    TakesAnyChange,
    TakesAnyOffer,
}
struct Piece {
    n: u64,
    from: usize,
    at: u64,
    arrives: u64,
    data: Vec<u8>,
    told: bool,
}
struct Cable {
    wrong: Wrong,
    names: [PortName; 2],
    plugged: [bool; 2],
    power: [bool; 2],
    cut: bool,
    delay: u64,
    last: [u64; 2],
    pieces: Vec<Piece>,
    offered: u64,
    counters: Counters,
    drops: Vec<Dropped>,
    says: Vec<(u64, PortName, bool)>,
}
fn usb(wrong: Wrong, spec: &LinkSpec, ends: &[(PortName, PortSpec)]) -> Made {
    let known = |(key, _): &(&String, &Value)| ["delay", "length"].contains(&key.as_str());
    let strict = wrong != Wrong::MadeOfAnything;
    if let Some((key, _)) = spec.settings.iter().chain(&spec.conditions).find(|given| !known(given) && strict) {
        return Err(format!("{key} is unknown"));
    }
    if strict && (spec.sends_again || ends.len() != 2 || ends.iter().any(|(_, facts)| facts.line.is_some())) {
        return Err("this cable joins two USB ports and sends nothing again".into());
    }
    let delay = if let Some(Value::Whole(n)) = spec.conditions.get("delay") { n.get() as u64 } else { 0 };
    Ok(Box::new(Cable {
        wrong,
        names: [ends[0].0.clone(), ends[1].0.clone()],
        plugged: [true; 2],
        power: [true; 2],
        cut: false,
        delay,
        last: [0; 2],
        pieces: vec![],
        offered: 0,
        counters: Counters::default(),
        drops: vec![],
        says: vec![],
    }))
}
impl Cable {
    fn is(&self, name: &PortName) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }
    fn whole(&self) -> bool {
        !self.cut && self.plugged == [true; 2] && self.power == [true; 2]
    }
    fn amount(&self, data: &[u8]) -> u64 {
        if self.wrong == Wrong::CountsItems { 1 } else { data.len() as u64 }
    }
}
impl Link for Cable {
    fn facts(&self) -> LinkFacts {
        let mut facts = LinkFacts::new(1000);
        facts.ports_notice_cut = true;
        facts
    }
    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        let i = self.is(from).unwrap();
        let Offer::Bytes(data) = item else {
            return if self.wrong == Wrong::TakesAnyOffer { Ok(()) } else { Err(LinkError::AtFault { port: from.clone(), why: "sends what is no bytes".into() }) };
        };
        let amount = self.amount(&data.data);
        let n = self.offered;
        self.offered += 1;
        self.counters.sent += amount;
        if !self.whole() && self.wrong != Wrong::DeadCut && self.wrong != Wrong::DeadEndsHear {
            self.counters.lost += amount;
            self.drops.push(Dropped { n, from: from.clone(), why: Why::Cut });
            return Ok(());
        }
        self.counters.in_flight += amount;
        let line = if self.wrong == Wrong::OneDirection { 0 } else { i };
        let way = if self.wrong == Wrong::DelayInstead { self.delay.max(1000) } else { 1000 + self.delay };
        let time = if self.wrong == Wrong::BytesTakeTime { amount * 20 } else { 0 };
        let arrives = (at.ns() + way + time).max(if self.wrong == Wrong::Overtakes { 0 } else { self.last[line] });
        self.last[line] = arrives;
        self.pieces.push(Piece { n, from: i, at: at.ns(), arrives, data: data.data.clone(), told: false });
        Ok(())
    }
    fn decide(&mut self, _: Time, out: &mut Vec<Sent>) {
        for p in self.pieces.iter_mut().filter(|p| !p.told) {
            p.told = true;
            let item = Item::Bytes { data: p.data.clone(), starts: t(p.at), ends: t(p.at) };
            out.push(Sent { n: p.n, from: self.names[p.from].clone(), item, legs: vec![(self.names[1 - p.from].clone(), t(p.arrives))], too_far: vec![] });
        }
    }
    fn next(&self) -> Option<Time> {
        self.pieces.iter().map(|p| p.arrives).chain(self.says.iter().map(|s| s.0)).min().map(t)
    }
    fn deliver(&mut self, at: Time, out: &mut Vec<Delivery>) {
        for p in take_if(&mut self.pieces, |p| p.arrives == at.ns()) {
            let amount = self.amount(&p.data);
            self.counters.in_flight -= amount;
            self.counters.delivered += amount;
            let item = Some(Item::Bytes { data: p.data, starts: at, ends: at });
            out.push(Delivery { n: p.n, from: self.names[p.from].clone(), to: self.names[1 - p.from].clone(), sent_at: t(p.at), item, why: vec![] });
        }
    }
    fn counters(&self) -> Counters {
        self.counters
    }
    fn change(&mut self, at: Time, change: &LinkChange) -> Result<(), ChangeError> {
        self.can_change(change)?;
        let before = self.whole();
        match change {
            LinkChange::Cut => self.cut = true,
            LinkChange::Restore => self.cut = false,
            LinkChange::Plug { port, inside } => {
                if let Some(i) = self.is(port) {
                    self.plugged[i] = *inside;
                }
            }
            LinkChange::Power { port, on } => {
                if let Some(i) = self.is(port) {
                    self.power[i] = *on;
                }
            }
            LinkChange::Set { value: Value::Whole(n), .. } => self.delay = n.get().max(0) as u64,
            _ => {}
        }
        let now = self.whole();
        if (before != now || self.wrong == Wrong::TellsTwice) && self.wrong != Wrong::TellsNobody {
            let later = if self.wrong == Wrong::ToldAtOnce { 1 } else { 1000 };
            for i in 0..2 {
                if self.power[i] || self.wrong == Wrong::TellsTheDead {
                    self.says.push((at.ns() + later, self.names[i].clone(), now));
                }
            }
        }
        if !now && self.wrong != Wrong::DeadCut && !(self.wrong == Wrong::DeadEndsHear && !self.cut) {
            let gone = std::mem::take(&mut self.pieces);
            for p in gone {
                if self.wrong == Wrong::SendsAgain {
                    self.pieces.push(Piece { arrives: 10_000, ..p });
                    continue;
                }
                let amount = self.amount(&p.data);
                self.counters.in_flight -= amount;
                self.counters.lost += amount;
                self.drops.push(Dropped { n: p.n, from: self.names[p.from].clone(), why: Why::Cut });
            }
            self.last = [0; 2];
        }
        Ok(())
    }
    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError> {
        let good = match change {
            LinkChange::Cut | LinkChange::Restore => true,
            LinkChange::Plug { port, .. } | LinkChange::Power { port, .. } => self.is(port).is_some(),
            LinkChange::Set { key, value: Value::Whole(n), from: None } => key == "delay" && n.get() >= 0,
            _ => false,
        };
        if good || self.wrong == Wrong::TakesAnyChange { Ok(()) } else { Err(ChangeError::new("this cable cannot do that")) }
    }
    fn report(&mut self, at: Time, out: &mut Vec<(PortName, bool)>) {
        out.extend(take_if(&mut self.says, |s| s.0 == at.ns()).into_iter().map(|(_, name, up)| (name, up)));
    }
    fn drops(&mut self, _: Time, out: &mut Vec<Dropped>) {
        out.append(&mut self.drops);
    }
    fn outputs(&self, _: Time, out: &mut BTreeMap<String, Value>) {
        out.insert("up".into(), Value::Switch(if self.wrong == Wrong::UpWithThePlug { self.whole() } else { !self.cut || self.wrong == Wrong::AlwaysUp }));
    }
    fn ask(&self, _: Time, port: &PortName, _: AirQuestion) -> Result<AnswerIs, LinkError> {
        Err(LinkError::AtFault { port: port.clone(), why: "asks a cable".into() })
    }
    fn reach(&self, _: Time) -> Option<Reach> {
        None
    }
}

#[test]
fn every_check_can_be_passed_and_finds_its_wrong_link() {
    macro_rules! wrong {
        ($($what:ident: $($check:ident),*;)*) => {
            &[$((stringify!($what), &|s: &LinkSpec, e: &[(PortName, PortSpec)], _: &Seed, _: Option<Arc<dyn Places>>| usb(Wrong::$what, s, e), &[$(stringify!($check)),*])),*]
        };
    }
    let wrong: &[(&str, Make, &[&str])] = wrong![
        BytesTakeTime: bytes_arrive_together;
        OneDirection: a_delay;
        CountsItems: bytes_arrive_together;
        Overtakes: a_delay;
        DelayInstead: a_delay;
        DeadCut: a_cut;
        SendsAgain: a_cut;
        ToldAtOnce: a_cut;
        TellsTwice: a_cut;
        TellsNobody: a_cut, an_end_goes_away;
        TellsTheDead: an_end_goes_away;
        DeadEndsHear: an_end_goes_away;
        AlwaysUp: whether_it_is_up;
        UpWithThePlug: whether_it_is_up;
        MadeOfAnything: what_a_usb_cable_is;
        TakesAnyChange: what_can_change;
        TakesAnyOffer: bytes_arrive_together;
    ];
    try_checks(CHECKS, &|s, e, _, _| usb(Wrong::Nothing, s, e), wrong);
}
