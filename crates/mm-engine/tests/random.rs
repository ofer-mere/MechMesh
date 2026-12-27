//! 1000 random systems, each in three orders, against a second reading of the rules: what must have arrived, what was a tie
//! and what the links must have counted is computed here from the `tx` and `rx` records alone. Then a few cases that the
//! rule tests leave out.

#[allow(dead_code)]
mod common;

use common::*;
use mm_contract::*;
use mm_engine::{CannotRun, Engine, Finish, Order, RunError, strict_window};
use mm_types::{Count, Time};
use std::collections::{BTreeMap, BTreeSet};

/// Numbers that look random and are the same in every run of the test (SplitMix64).
#[derive(Clone)]
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn one_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }
}

/// How far a part may run ahead in half of the systems.
const AHEAD: u64 = 25;

/// What it does hangs on everything that it ever heard, also on the order of it. So one swap changes the rest of the run.
fn chatty(seed: u64, ports: Vec<String>, ahead: u64) -> Behaviour {
    let mut n = Numbers(seed);
    Box::new(move |message| {
        let (part, now) = match message {
            ToPart::Start(s) => (s.part, 0),
            ToPart::Advance(a) => {
                for arrival in &a.arrivals {
                    let Item::Bytes(bytes) = &arrival.item else { panic!("only bytes") };
                    for byte in arrival.port.bytes().chain(bytes.data.iter().copied()) {
                        n.0 = n.0.rotate_left(5).wrapping_mul(31) ^ u64::from(byte);
                    }
                }
                (a.part, a.time.ns())
            }
            ToPart::Stop(_) => return ReplyKind::Stopped,
        };
        if n.one_in(150) {
            return ReplyKind::of(Done::failed(part, PartError::new(t(now), CrashKind::try_from("Oops".to_string()).unwrap(), "")));
        }
        let mut done = Done::new(part, if n.one_in(4) { Next::OnlyOnArrival } else { Next::Wake(t(now + 1 + n.below(12))) });
        for _ in 0..n.below(4) {
            let (at, port) = (now + n.below(ahead), &ports[n.below(ports.len() as u64) as usize]);
            let bytes: Vec<u8> = (0..3 * n.below(2)).map(|_| b'a' + n.below(26) as u8).collect();
            done.sent.push(Sending::new(port.clone(), t(at), Offer::bytes(bytes)));
        }
        if n.one_in(3) {
            done.outputs.push(Output::new(t(now + n.below(ahead)), "v", Value::from(n.below(100) as u32)));
        }
        if n.one_in(5) {
            done.notes.push(TimedText::new(t(now + n.below(ahead)), "n"));
        }
        ReplyKind::of(done)
    })
}

fn random_net(seed: u64) -> Net {
    let mut n = Numbers(seed);
    let ahead = if n.one_in(2) { AHEAD } else { 1 };
    let mut net = Net::new(100 + n.below(100));
    let mut free: Vec<String> = vec![];
    for name in ["b", "a10", "a2", "c", "a"].iter().take(2 + n.below(4) as usize) {
        let ports: Vec<String> = ["y", "x", "x1"].iter().take(1 + n.below(3) as usize).map(|p| p.to_string()).collect();
        let list: Vec<&str> = ports.iter().map(String::as_str).collect();
        free.extend(ports.iter().map(|p| format!("{name}.{p}")));
        net = if n.one_in(8) { net.silent(name, &list) } else { net.part(name, &list, chatty(n.next(), ports.clone(), ahead)) };
    }
    for name in ["w2", "w10", "w1"] {
        let mut ends = vec![];
        while !free.is_empty() && ends.len() < 2 + n.below(3) as usize {
            ends.push(free.swap_remove(n.below(free.len() as u64) as usize));
        }
        if ends.len() < 2 {
            continue;
        }
        let list: Vec<&str> = ends.iter().map(String::as_str).collect();
        let mut link = if n.one_in(2) { hub(&list, 1 + n.below(6)) } else { pipe(&list, 1 + n.below(6)) };
        link.to_all = n.one_in(2);
        link.closes_backwards = n.one_in(2);
        link.hands_over_backwards = n.one_in(2);
        for number in 0..200 {
            match n.below(6) {
                0 => drop(link.loses.insert(number, vec![0, 1, 2])),
                1 => drop(link.loses.insert(number, vec![1])),
                _ => (),
            }
        }
        net = net.link(name, link);
    }
    if ahead > 1 {
        // No echo: then these parts would have to look at what they sent before. It has a test of its own
        net.window = Some(wide_window(&net.system, ahead, 1000));
    }
    net.sorted()
}

/// The port that hears it, the moment of sending, the port that sent it, the number, the groups of bytes that are left.
type Heard = (PortName, u64, PortName, u64, Vec<Vec<u8>>);

/// What the rules say about a recording, from its `tx` and `rx` lines and the `life` lines.
#[derive(Default)]
struct Oracle {
    /// Link and number: the sender, the moment, the bytes.
    sent: BTreeMap<(String, u64), (PortName, u64, Vec<u8>)>,
    /// Link: delivered, lost, sent.
    counted: BTreeMap<String, (u64, u64, u64)>,
    crashed: BTreeMap<String, u64>,
    seen: usize,
    heard: Vec<Heard>,
    ties: Vec<Record>,
    turns: BTreeMap<String, Vec<(u64, Vec<String>)>>,
}

impl Oracle {
    /// Reads the records of one more instant.
    fn read(&mut self, records: &[Record], silent: &BTreeSet<String>) {
        let mut now = 0;
        self.heard.clear();
        for record in &records[self.seen..] {
            match record {
                Record::Rx(r) => {
                    now = r.time.ns();
                    let (from, at, bytes) = self.sent[&(r.link.clone(), r.n.get())].clone();
                    let lost: Vec<usize> = r.lost.iter().map(|i| *i as usize).collect();
                    let counted = self.counted.entry(r.link.clone()).or_default();
                    counted.0 += (bytes.len() - lost.len()) as u64;
                    counted.1 += r.lost.len() as u64;
                    let mut groups = vec![vec![]];
                    for (i, byte) in bytes.iter().enumerate() {
                        if lost.contains(&i) { groups.push(vec![]) } else { groups.last_mut().unwrap().push(*byte) }
                    }
                    groups.retain(|g| !g.is_empty());
                    let gone = silent.contains(r.to.part()) || self.crashed.get(r.to.part()).is_some_and(|at| *at < now);
                    if !groups.is_empty() && !gone {
                        self.heard.push((r.to.clone(), at, from, r.n.get(), groups));
                    }
                }
                Record::Tx(r) => {
                    let Item::Bytes(bytes) = &r.item else { panic!("only bytes") };
                    self.counted.entry(r.link.clone()).or_default().2 += (bytes.data.len() * r.legs.len()) as u64;
                    self.sent.insert((r.link.clone(), r.n.get()), (r.from.clone(), r.time.ns(), bytes.data.clone()));
                }
                Record::Life(r) => drop(self.crashed.insert(r.name.clone(), r.time.ns())),
                _ => (),
            }
        }
        self.seen = records.len();
        // Rule 13.4: when it was sent, the port that hears it, the port that sent it, the number
        self.heard.sort_by(|a, b| (a.0.part(), a.1, &a.0, &a.2, a.3).cmp(&(b.0.part(), b.1, &b.0, &b.2, b.3)));
        let mut groups: BTreeMap<(String, u64), Vec<(PortName, PortName)>> = BTreeMap::new();
        for (to, at, from, _, items) in &self.heard {
            groups.entry((to.part().to_string(), *at)).or_default().push((to.clone(), from.clone()));
            let turns = self.turns.entry(to.part().to_string()).or_default();
            if turns.last().is_none_or(|(at, _)| *at != now) {
                turns.push((now, vec![]));
            }
            turns.last_mut().unwrap().1.extend(items.iter().map(|b| format!("{}:{}", to.port(), String::from_utf8(b.clone()).unwrap())));
        }
        for ((part, _), group) in groups {
            if group.iter().collect::<BTreeSet<_>>().len() > 1 {
                self.ties.push(Record::Tie(TieRecord::new(t(now), part, group.into_iter().map(|(to, from)| TiePlace::new(to, from)).collect())));
            }
        }
    }
}

/// One system in one order, checked after every instant.
fn checked_run(seed: u64, order: Order, backwards: bool) -> (Outcome, Oracle) {
    let net = random_net(seed);
    let silent = net.system.parts.iter().filter(|p| p.behaviour.is_none()).map(|p| p.name.clone()).collect();
    let mut run = net.start(order, backwards).unwrap();
    let mut oracle = Oracle::default();
    while run.engine.next_time().is_some() {
        run.step().unwrap();
        oracle.read(&run.tape.0.lock().unwrap().records, &silent);
        for (link, c) in run.engine.counters() {
            let (delivered, lost, sent) = oracle.counted.get(&link).copied().unwrap_or_default();
            assert_eq!((c.sent.get(), c.delivered.get(), c.lost.get()), (sent, delivered, lost), "seed {seed}, {order:?}, {link}, {:?}", run.steps.last());
            assert_eq!(c.in_flight.get(), sent - delivered - lost);
        }
    }
    (run.finish(Finish::AtEnd), oracle)
}

/// Rule 7.2: "sent = delivered + lost + in flight" at every instant, and rule 13.4 with its `tie` records.
#[test]
fn a_thousand_random_systems() {
    let (mut ties, mut crashes, mut dropped, mut held, mut lost, mut open, mut instants) = (0, 0, 0, 0, 0, 0, 0);
    for seed in 0..1000 {
        let runs = [(Order::ByName, false), (Order::Reversed, seed % 2 == 0), (Order::Shuffled(seed), seed % 3 == 0)].map(|(order, b)| checked_run(seed, order, b));
        let [(first, oracle), others @ ..] = &runs;
        let recorded: Vec<&Record> = first.records.iter().filter(|r| matches!(r, Record::Tie(_))).collect();
        assert_eq!(recorded, oracle.ties.iter().collect::<Vec<_>>(), "seed {seed}");
        for (run, oracle) in &runs {
            // Every part that got any message, so that one that is handed too much is seen too
            for part in run.heard.iter().map(|(name, _)| name).collect::<BTreeSet<_>>() {
                let turns: Vec<_> = run.turns(part).into_iter().filter(|(_, arrivals)| !arrivals.is_empty()).collect();
                assert_eq!(&turns, oracle.turns.get(part).unwrap_or(&vec![]), "seed {seed}, {part}");
            }
        }
        let summary = &first.end.as_ref().unwrap().summary;
        for (other, _) in others {
            assert_eq!(other.records, first.records, "seed {seed}");
            let other = &other.end.as_ref().unwrap().summary;
            assert_eq!(other, summary);
        }
        ties += recorded.len();
        crashes += oracle.crashed.len();
        lost += oracle.counted.values().map(|c| c.1).sum::<u64>();
        open += summary.no_link.len();
        (dropped, held, instants) = (dropped + summary.dropped.get(), held + summary.held.get(), instants + summary.instants.get());
    }
    // The random systems must contain what they are for
    let seen = [ties as u64, crashes as u64, dropped, held, lost, open as u64, instants / 10];
    assert!(seen.iter().all(|n| *n > 200), "{seen:?}");
}

/// An engine that sorts nothing must be seen by the random systems too.
#[test]
fn random_systems_find_an_engine_that_sorts_nothing() {
    let lines = |seed, order| {
        let mut run = random_net(seed).start(order, false).unwrap();
        run.engine = run.engine.unsorted_for_tests();
        run.run_to_the_end(Finish::AtEnd).lines
    };
    let found = (0..100).filter(|seed| lines(*seed, Order::ByName) != lines(*seed, Order::Reversed)).count();
    assert!(found > 50, "only {found} of 100");
}

/// Rule 6: the instant D is worked through completely, for a part that wakes there and for one that hears something there.
#[test]
fn a_part_that_wakes_at_the_end_acts_and_its_wake_time_after_it_never_comes() {
    let net = || {
        Net::new(100)
            .part("a", &["uart"], plan(vec![(100, vec![send("uart", "x"), out("v", 1), wake_at(101)])]))
            .part("b", &["uart"], quiet())
            .link("w", pipe(&["a.uart", "b.uart"], 1))
    };
    in_every_order(net, |run| {
        assert_eq!(run.after_run(), ["100 part a v=1", "100 tx w #0 a.uart x -> b.uart@101", "100 end passed w:1=0+0+1"]);
        assert_eq!(run.times(), [0, 100]);
    });
}

/// `Host`: a crash ends only the part. What others send in this instant goes its way, also to the one that is gone.
#[test]
fn a_part_crashes_while_another_sends_to_it() {
    let net = || {
        let a = plan(vec![(100, vec![send("uart", "x")])]);
        Net::new(200).part("a", &["uart"], a).part("b", &["uart"], plan(vec![(100, vec![crash("Oops", "")]), (150, vec![out("v", 1)])])).link("w", pipe(&["a.uart", "b.uart"], 10))
    };
    in_every_order(net, |run| {
        assert_eq!(run.after_run(), ["100 life b crashed Oops", "100 tx w #0 a.uart x -> b.uart@110", "110 rx w #0 b.uart", "200 end failed Crashed w:1=1+0+0"]);
        assert_eq!(run.turns("b"), [(100, vec![])]);
    });
}

/// The time of a crash is that of the turn, also in a wide window. Any other breaks the contract at once.
#[test]
fn a_crash_has_the_time_of_the_turn() {
    for (at, kind) in [(119, "broke-contract"), (120, "Oops"), (121, "broke-contract"), (220, "broke-contract")] {
        let net = || {
            let crash: Do = Box::new(move |done, _| *done = Done::failed(done.part, PartError::new(t(at), CrashKind::try_from("Oops".to_string()).unwrap(), "why")));
            let mut net = Net::new(300).part("a", &[], plan(vec![(100, vec![out_at(110, "v", 1), out_at(130, "v", 2)]), (120, vec![crash])]));
            net.window = Some(wide_window(&net.system, 100, 100));
            net
        };
        in_every_order(net, |run| {
            assert_eq!(run.after_run(), ["110 part a v=1", &format!("120 life a crashed {kind}"), "300 end failed Crashed"]);
            assert_eq!(run.end.as_ref().unwrap().summary.dropped, Count::from(1));
        });
    }
}

/// A refusal in the name of another part is a fault of the one that was asked, like an answer in the name of another.
#[test]
fn a_refusal_with_a_wrong_number() {
    let net = || Net::new(100).part("a", &[], answers_at(0, quiet(), ReplyKind::Refuse(Refuse::new(PartId(7), "why"))));
    in_every_order(net, |run| assert_eq!(run.after_run(), ["0 life a crashed broke-contract", "100 end failed Crashed"]));
}

/// `System`: every port has one cable at most.
#[test]
fn a_port_with_two_links_is_refused() {
    let net = Net::new(100).part("a", &["uart"], quiet()).part("b", &["uart"], quiet()).part("c", &["uart"], quiet());
    let net = net.link("w1", pipe(&["a.uart", "b.uart"], 1)).link("w2", pipe(&["b.uart", "c.uart"], 1));
    let error = net.start(Order::ByName, false).err();
    assert!(matches!(&error, Some(CannotRun::BadSystem(why)) if why.contains("b.uart")), "{error:?}");
}

/// A link that hands something to a port that is not on it has a fault, and the run does not hide it.
#[test]
fn a_delivery_to_a_foreign_port_is_an_error_of_the_link() {
    for order in ORDERS {
        for foreign in ["c.uart", "nobody.uart", "b.none"] {
            let mut link = pipe(&["a.uart", "b.uart"], 10);
            link.hub = Some(port(foreign));
            let net = Net::new(200).part("a", &["uart"], plan(vec![(100, vec![send("uart", "x")])])).part("b", &["uart"], quiet()).part("c", &["uart"], quiet()).link("w", link);
            let run = net.start(order, false).unwrap().run_to_the_end(Finish::AtEnd);
            assert_eq!(run.error.unwrap().error, RunError::Link { link: "w".into(), error: LinkError::NotMyPort(port(foreign)) });
        }
    }
}

/// `Engine::step`: with a link error all `rx`, `tie`, `part` and `life` of the instant are written. `Link`: "the links that have not
/// failed still get all their offers, and `decide` if it is their turn [...] in whatever step".
#[test]
fn an_instant_with_a_foreign_delivery_is_worked_through() {
    let cases = [(Fault::None, "w1", LinkError::NotMyPort(port("e.uart"))), (Fault::Refuses(110, LinkError::TooLate), "w0", LinkError::TooLate)];
    for (fault, name, error) in cases {
        for order in ORDERS {
            let mut w0 = pipe(&["c.uart", "d.uart"], 10);
            w0.fault = fault.clone();
            let mut w1 = pipe(&["a.uart", "b.uart"], 10);
            w1.hub = Some(port("e.uart"));
            let w2 = pipe(&["f.uart", "g.uart"], 10);
            let calls = [&w1, &w2].map(|w| std::sync::Arc::clone(&w.calls));
            let sender = |at| plan(vec![(at, vec![send("uart", "x")])]);
            let mut net = Net::new(200).part("a", &["uart"], sender(100)).part("b", &["uart"], quiet()).part("c", &["uart"], sender(110));
            net = net.part("d", &["uart"], plan(vec![(110, vec![out("v", 1)])])).part("e", &["uart"], quiet());
            net = net.part("f", &["uart"], sender(100)).part("g", &["uart"], on_arrival(vec![out("got", 1)]));
            let run = net.link("w0", w0).link("w1", w1).link("w2", w2).start(order, false).unwrap().run_to_the_end(Finish::AtEnd);
            let lines: Vec<&str> = run.lines.iter().map(String::as_str).filter(|l| l.starts_with("110 ")).collect();
            assert_eq!(lines[..4], ["110 rx w1 #0 e.uart", "110 rx w2 #0 g.uart", "110 part d v=1", "110 part g got=1"], "{order:?}");
            assert!(lines.len() == 5 && lines[4].starts_with("110 end failed LinkFailed"), "{lines:?}");
            assert_eq!(run.error.unwrap().error, RunError::Link { link: name.into(), error: error.clone() });
            // The one that failed decides no more, the healthy one does
            assert_eq!(calls.map(|c| c.lock().unwrap().contains(&Call::Decide(110))), [false, true]);
        }
    }
}

/// A link with a fault: it hands over something at 0, before anybody can have sent anything.
struct Early {
    next: Option<Time>,
}

impl Link for Early {
    fn facts(&self) -> LinkFacts {
        LinkFacts::new(1)
    }
    fn offer(&mut self, _: Time, _: &PortName, _: &Offer) -> Result<(), LinkError> {
        panic!("after an error nothing else is called")
    }
    fn decide(&mut self, _: Time, _: &mut Vec<Sent>) {
        panic!("after an error nothing else is called")
    }
    fn next(&self) -> Option<Time> {
        self.next
    }
    fn deliver(&mut self, now: Time, out: &mut Vec<Delivery>) {
        self.next = None;
        let item = Item::Bytes(Bytes::new(b"x".to_vec(), None, None));
        out.push(Delivery::new(Count::ZERO, port("a.uart"), port("b.uart"), now, vec![item], vec![]));
    }
    fn counters(&self) -> Counters {
        Counters::new(Count::from(1), Count::ZERO, Count::ZERO).unwrap()
    }
}

struct Listeners;

impl Host for Listeners {
    fn exchange(&mut self, batch: Vec<ToPart>) -> Vec<Reply> {
        let mut behaviour = plan(vec![(0, vec![out("v", 1)])]);
        batch.iter().map(|message| Reply::new(message.part(), behaviour(message))).collect()
    }
}

/// `Link`: "An arrival is later than its offer." Nobody can offer before 0, so what arrives at 0 is a fault of the link. It is not
/// recorded and not counted, and the run does not pass.
#[test]
fn a_delivery_at_time_0_is_an_error_of_the_link() {
    for order in ORDERS {
        let system = Net::new(100).part("a", &["uart"], quiet()).part("b", &["uart"], quiet()).link("w", pipe(&["a.uart", "b.uart"], 1)).system;
        let tape = Memory::default();
        let link = Box::new(Early { next: Some(Time::ZERO) });
        let mut engine = Engine::new(&system, vec![link], Box::new(Listeners), tape.clone(), strict_window(&system), order).unwrap();
        let error = engine.step().unwrap_err();
        assert_eq!(error.error, RunError::Link { link: "w".into(), error: LinkError::NotLater });
        assert_eq!(engine.counters()["w"], Counters::default());
        let summary = engine.finish(Finish::AtEnd).unwrap().summary;
        assert_eq!((summary.verdict, summary.links["w"]), (Verdict::Failed(EndReason::LinkFailed), Counters::default()));
        assert_eq!(tape.lines(), ["run", "0 part a v=1", "0 part b v=1", "0 end failed LinkFailed w:0=0+0+0"]);
    }
}

/// `Advance::echo`: "After a send at `s` on that port, no later entry may have an `at` of `s + echo` or more. Later means later in
/// time, whatever the order of the list". That holds over several answers: an answer to the send could arrive in between.
#[test]
fn echo_closes_the_window_of_later_answers() {
    let first = |dos: Vec<Do>, now, then: Vec<Do>| plan(vec![(20, dos), (now, then)]);
    let cases: [(u64, bool, &dyn Fn() -> Behaviour); 6] = [
        // Sent for 50 and still held: 59 is the last moment
        (30, true, &|| first(vec![send_at(50, "uart", "x")], 30, vec![out_at(59, "v", 1)])),
        (30, false, &|| first(vec![send_at(50, "uart", "x")], 30, vec![out_at(60, "v", 1)])),
        // On its way since 50: an answer can still come at 60
        (55, false, &|| first(vec![send_at(50, "uart", "x"), wake_at(55)], 55, vec![out_at(60, "v", 1)])),
        // From 60 on the part is told what arrives, so nothing is closed any more
        (60, true, &|| first(vec![send_at(50, "uart", "x")], 60, vec![out_at(90, "v", 1)])),
        // The other way round: it had already spoken for 70, and then sends for 40
        (30, true, &|| first(vec![out_at(49, "v", 1)], 30, vec![send_at(40, "uart", "x")])),
        (30, false, &|| first(vec![out_at(70, "v", 1)], 30, vec![send_at(40, "uart", "x")])),
    ];
    for (now, good, a) in cases {
        let net = || {
            let mut net = Net::new(200).part("a", &["uart"], a()).part("b", &["uart"], quiet()).link("w", pipe(&["a.uart", "b.uart"], 10));
            net.window = Some(wide_window(&net.system, 100, 10));
            net
        };
        in_every_order(net, |run| {
            let broken = run.lines.contains(&format!("{now} life a crashed broke-contract"));
            assert_eq!((broken, run.lines.iter().any(|l| l.contains(" part a v=1"))), (!good, good), "{now}: {:#?}", run.lines);
        });
    }
}
