//! [`Progress::happened`]: the engine says of each instant whether something happened in it.

mod m3_kit;
use m3_kit as kit;

use kit::{Act, Net, Shared, at, count, note, port, send, t, take_if, wire};
use mm_contract::*;
use mm_types::{Count, Time};
use std::sync::Arc;

/// Its record of what was sent comes 3 ns after the sending, as a serial cable writes its piece when the piece is over. It arrives 7 ns later.
#[derive(Clone, Default)]
struct WritesLate {
    offered: Vec<(Time, PortName, Data)>,
    going: Vec<(Time, Delivery)>,
    delivered: u64,
}

impl Link for WritesLate {
    fn facts(&self) -> LinkFacts {
        LinkFacts::new(10)
    }
    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        let Offer::Bytes(bytes) = item else { panic!() };
        if !bytes.data.is_empty() {
            self.offered.push((at, from.clone(), bytes.clone()));
        }
        Ok(())
    }
    fn decide(&mut self, now: Time, out: &mut Vec<Sent>) {
        for (at, from, bytes) in take_if(&mut self.offered, |(at, ..)| at.ns() + 3 == now.ns()) {
            let (to, arrives, item) = (port("b.in"), t(now.ns() + 7), Item::Bytes(Bytes::new(bytes.data, None, None)));
            out.push(Sent::new(Count::ZERO, from.clone(), item.clone(), vec![Leg::new(to.clone(), arrives)]));
            self.going.push((arrives, Delivery::new(Count::ZERO, from, to, at, vec![item], vec![])));
        }
    }
    fn next(&self) -> Option<Time> {
        self.offered.iter().map(|(at, ..)| t(at.ns() + 3)).chain(self.going.iter().map(|(at, _)| *at)).min()
    }
    fn deliver(&mut self, now: Time, out: &mut Vec<Delivery>) {
        let arrived = take_if(&mut self.going, |(at, _)| *at == now);
        self.delivered += arrived.len() as u64;
        out.extend(arrived.into_iter().map(|(_, delivery)| delivery));
    }
    fn counters(&self) -> Counters {
        Counters::new(count(self.delivered), Count::ZERO, count((self.offered.len() + self.going.len()) as u64)).unwrap()
    }
}

/// True: a record was written, or a part sent something. False: a part only woke up, sent nothing at all, or somebody wanted to look.
#[test]
fn what_happened_and_what_did_not() {
    let plan = vec![
        (5, vec![Act::SendAt(50, "open", Offer::bytes(*b"z"))]),
        (10, vec![send("out", "")]),
        (20, vec![send("out", "x")]),
        (35, vec![send("open", "")]),
        (40, vec![Act::Put("level", 1)]),
        (46, vec![send("open", "y")]),
        (55, vec![]),
    ];
    let net = Net::new(60).part("a", &["open", "out"], at(plan)).part("b", &["in"], kit::quiet()).ahead(100).events(vec![(42, note("hello"))]);
    let net = net.link("late", ["a.out", "b.in"].map(port).to_vec(), 10, Shared::default(), Box::new(|| Box::<WritesLate>::default()));
    let (said, ()) = net.run_with(&kit::the_engine, |going| going.runs.look_at(&[33].map(t)));
    let seen: Vec<(u64, bool)> = said.steps.iter().map(|step| (step.time.ns(), step.happened)).collect();
    let all = [
        (0, false),
        (5, false),
        (10, false),
        (20, true),
        (23, true),
        (30, true),
        (33, false),
        (35, false),
        (40, true),
        (42, true),
        (46, true),
        (50, true),
        (55, false),
        (60, false),
    ];
    assert_eq!(seen, all);
    // At 20 nothing was written: only the sending says it
    assert!(said.at(20).is_empty() && !said.at(23).is_empty(), "{:?}", said.lines);
}

/// A crash is a record too, also in the instant with which the run ends by an error.
#[test]
fn an_instant_that_was_not_finished() {
    let crash = Arc::new(|turn: &kit::Turn, _: &mut u32| if turn.now == 7 { vec![Act::Crash] } else { vec![Act::Wake(7)] });
    let net = Net::new(20).part("a", &["out"], crash).part("b", &["in"], kit::quiet()).wire("w", wire(&["a.out", "b.in"], 5));
    let said = net.run(&kit::the_engine);
    assert_eq!(said.steps.iter().map(|step| (step.time.ns(), step.happened)).collect::<Vec<_>>(), [(0, false), (7, true), (20, false)]);
}
