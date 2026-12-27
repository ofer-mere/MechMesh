//! Rules 4 and 12 of `docs/design/exact-rules.md` with their own numbers, on a link with given times: a question needs 0.2 ms until the device has
//! understood it, and the answer 0.3 ms more. These rules need only what the engine can do already, so they run today.

mod m3_kit;
use m3_kit as kit;

use kit::{Act, Body, Given, Net, Runs, Shared, Tape, at, count, port, t, take_if};
use mm_contract::*;
use mm_engine::*;
use mm_types::{Count, Time};
use std::collections::BTreeMap;
use std::sync::Arc;

const MS: u64 = 1_000_000;

#[derive(Clone, Copy, PartialEq)]
enum Wrong {
    Nothing,
    /// The device takes its value when the question starts.
    ValueAtTheStart,
    /// The device takes its value at the end of the exchange.
    ValueAtTheEnd,
    /// All exchanges at once.
    NoWaiting,
    /// Who came last goes first.
    LastNameFirst,
}

struct Exchange {
    n: u64,
    asked: Time,
    from: PortName,
    request: OfferedRequest,
    starts: u64,
    answer: Option<OfferedResponse>,
}

/// The engine, ended with `finish`: there are no tests in these runs.
struct Plain(Engine<Tape>);
impl Runs for Plain {
    fn set_events(&mut self, _: Box<dyn EventSource>, _: &Present) {
        unreachable!()
    }
    fn look_at(&mut self, _: &[Time]) {
        unreachable!()
    }
    fn act(&mut self, _: Asked) -> Result<Time, ChangeError> {
        unreachable!()
    }
    fn link_outputs(&self) -> BTreeMap<String, BTreeMap<String, Value>> {
        unreachable!()
    }
    fn powered(&self) -> BTreeMap<String, bool> {
        unreachable!()
    }
    fn next_time(&self) -> Option<Time> {
        self.0.next_time()
    }
    fn step(&mut self) -> Result<Progress, Box<StepError>> {
        self.0.step()
    }
    fn finish_with(self: Box<Self>, how: Finish, _: Vec<TestRecord>) -> Result<Summary, RunError> {
        self.0.finish(how).map(|end| end.summary).map_err(|end| end.error)
    }
}
fn the_engine(given: Given) -> Box<dyn Runs> {
    let Given { system, links, host, tape, window, order } = given;
    Box::new(Plain(Engine::new(&system, links, host, tape, window, order).unwrap()))
}

/// One device, the last of the ends, and any number of askers.
struct Questions {
    wrong: Wrong,
    device: PortName,
    waiting: Vec<Exchange>,
    going: Vec<Exchange>,
    n: u64,
    ended: u64,
}

impl Questions {
    /// When the device hears the question, counted from its start. The whole exchange takes 0.5 ms.
    fn heard_after(&self) -> u64 {
        match self.wrong {
            Wrong::ValueAtTheStart => 1,
            Wrong::ValueAtTheEnd => 5 * MS / 10 - 1,
            _ => 2 * MS / 10,
        }
    }
    fn ends(e: &Exchange) -> u64 {
        e.starts + 5 * MS / 10
    }
}

impl Link for Questions {
    fn facts(&self) -> LinkFacts {
        LinkFacts::new(1)
    }
    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        match item {
            Offer::Request(request) => {
                self.waiting.push(Exchange { n: self.n, asked: at, from: from.clone(), request: request.clone(), starts: 0, answer: None });
                self.n += 1;
            }
            Offer::Response(answer) => {
                let heard = self.heard_after();
                let exchange = self.going.iter_mut().find(|e| e.answer.is_none() && e.starts + heard == at.ns());
                exchange.unwrap().answer = Some(answer.clone());
            }
            _ => panic!("nobody sends this"),
        }
        Ok(())
    }
    fn decide(&mut self, now: Time, out: &mut Vec<Sent>) {
        self.waiting.sort_by(|a, b| (a.request.address, a.asked, &a.from).cmp(&(b.request.address, b.asked, &b.from)));
        if self.wrong == Wrong::LastNameFirst {
            self.waiting.reverse();
        }
        while !self.waiting.is_empty() && (self.going.is_empty() || self.wrong == Wrong::NoWaiting) {
            let mut e = self.waiting.remove(0);
            e.starts = now.ns();
            let heard = t(e.starts + self.heard_after());
            let item = Item::Request(Request::new(e.request.clone(), now, heard));
            out.push(Sent::new(count(e.n), e.from.clone(), item, vec![Leg::new(self.device.clone(), heard)]));
            self.going.push(e);
        }
    }
    fn next(&self) -> Option<Time> {
        self.going.iter().map(|e| if e.answer.is_none() { e.starts + self.heard_after() } else { Questions::ends(e) }).min().map(t)
    }
    fn deliver(&mut self, now: Time, out: &mut Vec<Delivery>) {
        let heard = self.heard_after();
        for e in self.going.iter().filter(|e| e.starts + heard == now.ns()) {
            let item = Item::Request(Request::new(e.request.clone(), t(e.starts), now));
            out.push(Delivery::new(count(e.n), e.from.clone(), self.device.clone(), e.asked, vec![item], vec![]));
        }
        for e in take_if(&mut self.going, |e| Questions::ends(e) == now.ns()) {
            self.ended += 1;
            let item = Item::Response(Response::new(e.answer.unwrap(), t(e.starts), now));
            out.push(Delivery::new(count(e.n), self.device.clone(), e.from, t(e.starts + heard), vec![item], vec![]));
        }
    }
    fn counters(&self) -> Counters {
        Counters::new(count(self.ended), Count::ZERO, count(self.n - self.ended)).unwrap()
    }
}

/// A system with these askers, each with one question at the moment `at_`, and a device that answers with what `gives` makes of the time and of the
/// number of questions so far.
fn system(wrong: Wrong, askers: &'static [&'static str], at_: u64, gives: fn(u64, u32) -> u64) -> Net {
    let device: Body = Arc::new(move |turn, asked| {
        let requests = turn.arrivals.iter().filter_map(|x| if let Item::Request(r) = &x.item { Some(r) } else { None });
        let answer = |r: &Request| {
            *asked += 1;
            Act::Send("bus", Offer::Response(OfferedResponse::new(r.id, Status::Ok, gives(turn.now, *asked).to_string())))
        };
        requests.map(answer).collect()
    });
    let ask = || Act::Send("bus", Offer::Request(OfferedRequest::new(count(1), 0x40, [0], 1)));
    let net = askers.iter().fold(Net::new(at_ + 10 * MS), |net, name| net.part(name, &["bus"], at(vec![(at_, vec![ask()])])));
    let ends: Vec<_> = askers.iter().chain(&["device"]).map(|name| port(&format!("{name}.bus"))).collect();
    let make = {
        let device = ends.last().unwrap().clone();
        Box::new(move || Box::new(Questions { wrong, device: device.clone(), waiting: vec![], going: vec![], n: 0, ended: 0 }) as Box<dyn Link>)
    };
    net.part("device", &["bus"], device).link("wire", ends, 1, Shared::default(), make).without_a_source()
}

/// Rule 4: a value that rises by 1 degree per ms, given in thousandths of a degree. Asked at 10.0 ms, it is that of 10.2 ms, and it is there at
/// 10.5 ms. A device that takes it at the start gives 10.0, one that takes it at the end 10.4 or 10.5.
fn rule_4(wrong: Wrong) -> bool {
    let said = system(wrong, &["a"], 10 * MS, |now, _| now / 1000).run(&the_engine);
    said.told("a") == ["0 a start life=0", "10000000 a", "10500000 a bus:answer1=10200", "stop a Finished"]
}

/// Rule 12: `a` gets 1 at 1.0005 s, `b` gets 2 at 1.0010 s. The kit runs it in normal, reversed and random order. Without waiting `b` has its answer
/// at 1.0005 s too; if who came last goes first, `b` gets 1.
fn rule_12(wrong: Wrong) -> bool {
    let said = system(wrong, &["a", "b"], 1000 * MS, |_, asked| asked.into()).run(&the_engine);
    said.told("a")[2] == "1000500000 a bus:answer1=1" && said.told("b")[2] == "1001000000 b bus:answer1=2"
}

#[test]
fn a_device_gives_its_value_when_it_has_understood() {
    assert!(rule_4(Wrong::Nothing));
    assert!(!rule_4(Wrong::ValueAtTheStart) && !rule_4(Wrong::ValueAtTheEnd));
}

#[test]
fn two_askers_in_one_instant() {
    assert!(rule_12(Wrong::Nothing));
    assert!(!rule_12(Wrong::NoWaiting) && !rule_12(Wrong::LastNameFirst));
}
