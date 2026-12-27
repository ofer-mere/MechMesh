//! The switch, behaviour `ethernet-switch`.
//!
//! **The names:** ports as they come in `Start::ports`; settings `forget_after` (a time) and `table_size` (a whole number); output `dropped` (a whole
//! number). The values here are invented for the tests. The usual ones, 300 s and 1024, stand in the definition.
//!
//! Ruled on 27 December 2026: it forwards only to ports on which a link ends. A port that is unplugged still gets the frame, and the link loses it. A frame to a free socket would be an entry `no_link`
//! in the recording for each frame.

mod m3_rig;

use m3_rig::*;
use mm_contract::*;
use mm_types::{BitRate, Count};
use std::collections::BTreeMap;

const ALL: [u8; 6] = [0xFF; 6];
/// Stations. Their first byte is even, so none of them is a group.
const A: [u8; 6] = [2, 0, 0, 0, 0, 0xA];
const B: [u8; 6] = [2, 0, 0, 0, 0, 0xB];
const C: [u8; 6] = [2, 0, 0, 0, 0, 0xC];
const D: [u8; 6] = [2, 0, 0, 0, 0, 0xD];

fn switch(ports: &[&str]) -> Start {
    let mut s = start("ethernet-switch");
    s.settings.insert("forget_after".into(), whole(300 * S as i64));
    s.settings.insert("table_size".into(), whole(1024));
    for port in ports {
        let line = EthernetLine::new(BitRate::new(1_000_000_000).unwrap(), "02:00:00:00:00:01");
        s.ports.insert((*port).into(), PortSpec::new("1000base-t", true, Some(Line::Ethernet(line))));
    }
    s
}

fn data(to: [u8; 6], from: [u8; 6]) -> Vec<u8> {
    [&to[..], &from, &[0x88, 0xB5], b"what it carries"].concat()
}

/// A frame reaches this port.
fn frame(at: u64, port: &str, to: [u8; 6], from: [u8; 6]) -> (u64, In) {
    item(at, port, Item::Ethernet(Ethernet::new(Data::new(data(to, from)), t(at - 9 * US), t(at - US))))
}

/// The ports to which it sent in this instant, in its order. All must carry this frame, unchanged.
#[track_caller]
fn went_to(log: &Log, at: u64, to: [u8; 6], from: [u8; 6]) -> Vec<String> {
    let sent = log.sent_at(at);
    for (_, offer) in &sent {
        assert_eq!(**offer, Offer::ethernet(data(to, from)));
    }
    sent.into_iter().map(|(port, _)| port.into()).collect()
}

/// It learns from the source of each frame. An unknown station: all other ports. A known one: only its port, and nowhere if that is where the frame
/// came from. In the instant of the arrival.
fn learning(make: Make) {
    let feed = [frame(S, "p1", B, A), frame(2 * S, "p2", A, B), frame(3 * S, "p1", B, A), frame(4 * S, "p2", B, C), frame(5 * S, "p3", C, D)];
    let log = play(make(), &switch(&["p1", "p2", "p3"]), &feed, 10 * S);
    assert_eq!(went_to(&log, S, B, A), ["p2", "p3"], "nobody has heard B yet");
    assert_eq!(went_to(&log, 2 * S, A, B), ["p1"]);
    assert_eq!(went_to(&log, 3 * S, B, A), ["p2"]);
    assert_eq!(went_to(&log, 4 * S, B, C), [""; 0], "B is behind the port on which the frame came");
    assert_eq!(went_to(&log, 5 * S, C, D), ["p2"], "C was learned from a frame that went nowhere");
    assert_eq!(log.sent.len(), 5, "nothing is sent at another moment");
}

/// Broadcast and multicast (the lowest bit of the first byte is 1) go to all other ports, in the order of the names: p10 comes before p2.
fn groups(make: Make) {
    let group = [0x01, 0, 0x5E, 0, 0, 1];
    let feed = [frame(S, "p2", ALL, A), frame(2 * S, "p2", group, A), frame(3 * S, "p1", ALL, B)];
    let log = play(make(), &switch(&["p1", "p2", "p3", "p10"]), &feed, 10 * S);
    assert_eq!(went_to(&log, S, ALL, A), ["p1", "p10", "p3"]);
    assert_eq!(went_to(&log, 2 * S, group, A), ["p1", "p10", "p3"]);
    assert_eq!(went_to(&log, 3 * S, ALL, B), ["p10", "p2", "p3"]);
}

/// A later frame from another port moves the entry.
fn a_station_moves(make: Make) {
    let feed = [frame(S, "p1", ALL, A), frame(2 * S, "p3", ALL, A), frame(3 * S, "p2", A, B)];
    let log = play(make(), &switch(&["p1", "p2", "p3"]), &feed, 10 * S);
    assert_eq!(went_to(&log, 3 * S, A, B), ["p3"]);
}

/// Several frames of one instant are taken in the order in which they come.
fn several_in_one_instant(make: Make) {
    let feed = [frame(S, "p1", ALL, A), frame(S, "p2", A, B), frame(S, "p3", B, C)];
    let log = play(make(), &switch(&["p1", "p2", "p3"]), &feed, 2 * S);
    let sent: Vec<_> = log.sent_at(S).into_iter().map(|(port, offer)| (port, offer.clone())).collect();
    let (one, two, three) = (Offer::ethernet(data(ALL, A)), Offer::ethernet(data(A, B)), Offer::ethernet(data(B, C)));
    assert_eq!(sent, [("p2", one.clone()), ("p3", one), ("p1", two), ("p2", three)]);
}

/// Forgotten after 300 s without a frame **from** it. A frame to it does not count, a frame from it does. An entry counts while its
/// last frame came **less than** `forget_after` ago: heard at 1 s, it is gone at exactly 301 s.
fn forgetting(make: Make) {
    let s = switch(&["p1", "p2", "p3"]);
    let first = frame(S, "p1", ALL, A);
    let log = play(make(), &s, &[first.clone(), frame(200 * S, "p2", A, B), frame(301 * S - 1, "p2", A, B), frame(301 * S + 1, "p2", A, B)], 400 * S);
    assert_eq!(went_to(&log, 301 * S - 1, A, B), ["p1"]);
    assert_eq!(went_to(&log, 301 * S + 1, A, B), ["p1", "p3"]);
    let log = play(make(), &s, &[first.clone(), frame(200 * S, "p1", ALL, A), frame(499 * S, "p2", A, B), frame(501 * S, "p2", A, B)], 600 * S);
    assert_eq!(went_to(&log, 499 * S, A, B), ["p1"]);
    assert_eq!(went_to(&log, 501 * S, A, B), ["p1", "p3"]);
    let log = play(make(), &s, &[first.clone(), frame(200 * S, "p2", A, B), frame(301 * S, "p2", A, B)], 400 * S);
    assert_eq!(went_to(&log, 301 * S, A, B), ["p1", "p3"]);
    let mut s = s;
    s.settings.insert("forget_after".into(), whole(2 * S as i64));
    let log = play(make(), &s, &[first, frame(4 * S, "p2", A, B)], 10 * S);
    assert_eq!(went_to(&log, 4 * S, A, B), ["p1", "p3"], "it is a setting");
}

/// A full table learns nothing new. What it knows stays, can move, and makes room when it is forgotten.
fn a_full_table(make: Make) {
    let mut s = switch(&["p1", "p2", "p3"]);
    s.settings.insert("table_size".into(), whole(2));
    let fill = [frame(S, "p1", ALL, A), frame(100 * S, "p2", ALL, B), frame(101 * S, "p3", ALL, C)];
    let ask = [frame(102 * S, "p1", C, A), frame(103 * S, "p3", B, C), frame(104 * S, "p3", ALL, B), frame(105 * S, "p1", B, A)];
    // A was heard last at 105 s and B at 104 s, so at 410 s both are forgotten
    let later = [frame(410 * S, "p2", ALL, C), frame(411 * S, "p1", C, D)];
    let log = play(make(), &s, &[&fill[..], &ask, &later].concat(), 500 * S);
    assert_eq!(went_to(&log, 102 * S, C, A), ["p2", "p3"], "C found no room");
    assert_eq!(went_to(&log, 103 * S, B, C), ["p2"]);
    assert_eq!(went_to(&log, 105 * S, B, A), ["p3"], "a known station moves also in a full table");
    assert_eq!(went_to(&log, 411 * S, C, D), ["p2"], "two were forgotten, so there was room for C");
}

/// Each report of a full queue counts, over all ports, from 0 on.
fn dropped(make: Make) {
    let full = |at, port, n: u32| item(at, port, Item::Report(What::QueueFull { count: Count::from(n) }));
    let log = play(make(), &switch(&["p1", "p2"]), &[full(S, "p2", 3), full(2 * S, "p1", 1), full(2 * S, "p2", 2)], 3 * S);
    assert_eq!(log.changes("dropped"), [(0, whole(0)), (S, whole(3)), (2 * S, whole(6))]);
    assert_eq!(log.names(), ["dropped"]);
    assert_eq!(log.sent, []);
}

/// See the top of this file.
fn a_free_socket_gets_nothing(make: Make) {
    let mut s = switch(&["p1", "p2", "p3"]);
    s.ports.get_mut("p2").unwrap().connected = false;
    let log = play(make(), &s, &[frame(S, "p1", ALL, A)], 2 * S);
    assert_eq!(went_to(&log, S, ALL, A), ["p3"]);
}

mod product {
    use super::*;

    fn real() -> Box<dyn Part> {
        mm_parts::make("ethernet-switch").unwrap()
    }

    #[test]
    #[ignore = "waits for W6"]
    fn learning() {
        super::learning(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn groups() {
        super::groups(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn a_station_moves() {
        super::a_station_moves(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn several_in_one_instant() {
        super::several_in_one_instant(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn forgetting() {
        super::forgetting(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn a_full_table() {
        super::a_full_table(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn dropped() {
        super::dropped(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn a_free_socket_gets_nothing() {
        super::a_free_socket_gets_nothing(&real);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    Hub,
    SendsBack,
    NeverMoves,
    LearnsOnlyWhatItForwards,
    OrderOfNumbers,
    LearnsAtTheEnd,
    NeverForgets,
    AnswersKeepAlive,
    AgeFromTheFirstFrame,
    ForgetsOneMomentLater,
    ThrowsOutTheOldest,
    FullTableIsFrozen,
    CountsReports,
    SendsToFreeSockets,
}

struct Model {
    wrong: Wrong,
    ports: Vec<String>,
    /// Address to port and the last time it was heard.
    table: BTreeMap<[u8; 6], (String, u64)>,
    keep: u64,
    size: usize,
    dropped: i64,
}

impl Model {
    fn learn(&mut self, now: u64, port: &str, from: [u8; 6]) {
        let (keep, wrong) = (self.keep, self.wrong);
        self.table.retain(|_, (_, heard)| wrong == Wrong::NeverForgets || now - *heard < keep + u64::from(wrong == Wrong::ForgetsOneMomentLater));
        let known = self.table.get(&from).cloned();
        if known.is_none() && self.table.len() >= self.size {
            if wrong != Wrong::ThrowsOutTheOldest {
                return;
            }
            let oldest = *self.table.iter().min_by_key(|(_, (_, heard))| *heard).unwrap().0;
            self.table.remove(&oldest);
        }
        if known.is_some() && (wrong == Wrong::NeverMoves || (wrong == Wrong::FullTableIsFrozen && self.table.len() >= self.size)) {
            return;
        }
        let heard = if wrong == Wrong::AgeFromTheFirstFrame { known.map_or(now, |(_, heard)| heard) } else { now };
        self.table.insert(from, (port.into(), heard));
    }
}

impl Part for Model {
    fn start(&mut self, start: &Start) -> Result<Turn, Refuse> {
        let number = |key: &str| if let Value::Whole(w) = &start.settings[key] { i64::from(*w) as u64 } else { panic!() };
        (self.keep, self.size) = (number("forget_after"), number("table_size") as usize);
        self.ports = start.ports.iter().filter(|(_, p)| p.connected || self.wrong == Wrong::SendsToFreeSockets).map(|(name, _)| name.clone()).collect();
        if self.wrong == Wrong::OrderOfNumbers {
            self.ports.sort_by_key(|p| p[1..].parse::<u32>().unwrap());
        }
        let mut done = Done::new(ME, Next::OnlyOnArrival);
        done.outputs.push(Output::new(start.at, "dropped", whole(0)));
        Ok(Turn::Done(done))
    }

    fn advance(&mut self, advance: &Advance) -> Turn {
        let now = advance.time;
        let mut done = Done::new(ME, Next::OnlyOnArrival);
        let mut later = vec![];
        for Arrival { port, item, .. } in &advance.arrivals {
            match item {
                Item::Ethernet(e) => {
                    let to: [u8; 6] = e.frame.data[..6].try_into().unwrap();
                    let from: [u8; 6] = e.frame.data[6..12].try_into().unwrap();
                    let (keep, wrong) = (self.keep, self.wrong);
                    self.table.retain(|_, (_, heard)| wrong == Wrong::NeverForgets || now.ns() - *heard < keep + u64::from(wrong == Wrong::ForgetsOneMomentLater));
                    let place = if wrong == Wrong::Hub { None } else { self.table.get(&to).map(|(p, _)| p.clone()) };
                    if wrong == Wrong::AnswersKeepAlive {
                        if let Some((_, heard)) = self.table.get_mut(&to) {
                            *heard = now.ns();
                        }
                    }
                    let goes: Vec<_> = match &place {
                        Some(p) => self.ports.iter().filter(|q| *q == p && (*q != port || wrong == Wrong::SendsBack)).collect(),
                        None => self.ports.iter().filter(|q| *q != port).collect(),
                    };
                    let nowhere = goes.is_empty();
                    done.sent.extend(goes.into_iter().map(|p| Sending::new(p, now, Offer::ethernet(e.frame.data.clone()))));
                    match wrong {
                        Wrong::LearnsAtTheEnd => later.push((port.clone(), from)),
                        Wrong::LearnsOnlyWhatItForwards if nowhere => {}
                        _ => self.learn(now.ns(), port, from),
                    }
                }
                Item::Report(What::QueueFull { count }) => {
                    self.dropped += if self.wrong == Wrong::CountsReports { 1 } else { count.get() as i64 };
                    done.outputs = vec![Output::new(now, "dropped", whole(self.dropped))];
                }
                _ => {}
            }
        }
        for (port, from) in later {
            self.learn(now.ns(), &port, from);
        }
        Turn::Done(done)
    }
}

fn model(wrong: Wrong) -> impl Fn() -> Box<dyn Part> {
    move || Box::new(Model { wrong, ports: vec![], table: BTreeMap::new(), keep: 0, size: 0, dropped: 0 })
}

const RULES: [Rule; 8] = [learning, groups, a_station_moves, several_in_one_instant, forgetting, a_full_table, dropped, a_free_socket_gets_nothing];

#[test]
fn a_right_switch_passes_and_every_wrong_one_is_caught() {
    for rule in RULES {
        rule(&model(Wrong::Nothing));
    }
    let cases: [(Wrong, Rule); 14] = [
        (Wrong::Hub, learning),
        (Wrong::SendsBack, learning),
        (Wrong::LearnsOnlyWhatItForwards, learning),
        (Wrong::OrderOfNumbers, groups),
        (Wrong::NeverMoves, a_station_moves),
        (Wrong::LearnsAtTheEnd, several_in_one_instant),
        (Wrong::NeverForgets, forgetting),
        (Wrong::AnswersKeepAlive, forgetting),
        (Wrong::AgeFromTheFirstFrame, forgetting),
        (Wrong::ForgetsOneMomentLater, forgetting),
        (Wrong::ThrowsOutTheOldest, a_full_table),
        (Wrong::FullTableIsFrozen, a_full_table),
        (Wrong::CountsReports, dropped),
        (Wrong::SendsToFreeSockets, a_free_socket_gets_nothing),
    ];
    for (wrong, rule) in cases {
        assert!(catches(rule, &model(wrong)), "{wrong:?} was not caught");
    }
}
