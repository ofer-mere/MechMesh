//! The stand-in computer, behaviour `stand-in`. The source is the documentation of `Payload::StandIn`, `When` and `Response`.
//!
//! **The names,** all given by the contract or fixed here: ports as they come in `Start::ports`; outputs `<port>.sent`, `<port>.received`,
//! `<port>.errors` (whole numbers) and `<port>.level` (the text `high`, `low` or `open`) for a pin. No settings, no faults.
//!
//! Ruled on 27 December 2026: `sent` and `received` count as the counters of a link do, bytes for a serial port and
//! items for the others; an answer to a request counts 1 as received; what a link says by itself does not. The level of a pin that drives is the
//! one that it put on its wire last, `open` before the first; that of a pin that reads is what it sees, first its pull, `open` without one.

mod m3_rig;

use m3_rig::*;
use mm_contract::*;
use mm_types::{BitRate, Count, Time};
use std::collections::BTreeMap;

const PORTS: [&str; 6] = ["can0", "eth0", "gpio1", "gpio2", "i2c1", "uart0"];

/// A computer with one port of each kind. `gpio1` drives, `gpio2` reads with a pull up. The clock of `i2c1` is 100 kHz, so 11 periods are 110 us.
fn computer(entries: &[(&str, StandInEntry)]) -> Start {
    let mut s = start("stand-in");
    let rate = |r| BitRate::new(r).unwrap();
    let mut reads = SignalLine::new(PinRole::Input);
    reads.pull = Some(Pull::Up);
    for (name, class, line) in [
        ("can0", "can", Some(Line::Can(CanLine::new(rate(500_000), Count::from(15))))),
        ("eth0", "1000base-t", Some(Line::Ethernet(EthernetLine::new(rate(1_000_000_000), "02:00:00:00:00:01")))),
        ("gpio1", "gpio", Some(Line::Signal(SignalLine::new(PinRole::Output)))),
        ("gpio2", "gpio", Some(Line::Signal(reads))),
        ("i2c1", "i2c", Some(Line::I2c(I2cLine::controller(rate(100_000))))),
        ("uart0", "uart", None),
    ] {
        s.ports.insert(name.into(), PortSpec::new(class, true, line));
    }
    s.payload = Some(Payload::StandIn { entries: entries.iter().map(|(n, e)| (n.to_string(), e.clone())).collect() });
    s
}

fn every(period: u64, from: u64, until: Option<u64>) -> Option<When> {
    Some(When::Every { period: t(period), from: t(from), until: until.map(t) })
}

fn at(moments: &[u64]) -> Option<When> {
    Some(When::At(moments.iter().map(|m| t(*m)).collect()))
}

fn can(id: u32, when: Option<When>) -> StandInEntry {
    StandInEntry::new("can0", when, StandInDoes::Can(OfferedCan::new(id, [1, 0x10, 0x0E])))
}

fn look(when: Option<When>) -> StandInEntry {
    StandInEntry::new("i2c1", when, StandInDoes::Request { address: 0x68, write: Data::new([0x3B]), read: 14 })
}

/// (moment, identifier) of every CAN frame.
fn frames(log: &Log) -> Vec<(u64, u32)> {
    log.sent.iter().filter_map(|(at, _, offer)| if let Offer::Can(f) = offer { Some((*at, f.id)) } else { None }).collect()
}

/// An example: `left` each 10 ms until 6 s, `halt` from 6 s on. The last `left` is at 5.990 s and the first `halt` at 6 s: no gap,
/// and never both at once. `left` begins at 0, so it is sent 600 times.
fn until_and_from(make: Make) {
    let log = play(make(), &computer(&[("left", can(513, every(10 * MS, 0, Some(6 * S)))), ("halt", can(514, every(10 * MS, 6 * S, None)))]), &[], 6100 * MS);
    let sent = frames(&log);
    let expected: Vec<_> = (0..=610).map(|k| (k * 10 * MS, if k < 600 { 513 } else { 514 })).collect();
    assert_eq!(sent, expected);
    log.is("can0.sent", 6100 * MS, whole(611));
}

/// Beat k is counted from the beginning. `until` in the middle of a period, and an `until` that is not later than `from`: nothing, and no fault.
fn the_end_of_an_entry(make: Make) {
    let log = play(make(), &computer(&[("a", can(1, every(3 * MS, MS, Some(8 * MS))))]), &[], S);
    assert_eq!(frames(&log), [(MS, 1), (4 * MS, 1), (7 * MS, 1)]);
    for until in [2 * MS, MS] {
        let log = play(make(), &computer(&[("a", can(1, every(MS, 2 * MS, Some(until))))]), &[], S);
        assert_eq!(frames(&log), []);
    }
    // An entry without a time sends nothing by itself
    let log = play(make(), &computer(&[("a", can(1, None))]), &[], S);
    assert_eq!(frames(&log), []);
}

/// `at` is a list of moments. All times count from the start of the part plus its start offset, also after a later start.
fn from_when_the_times_count(make: Make) {
    let list = [("a", can(1, at(&[0, S, 2 * S]))), ("b", can(2, every(S, S / 2, Some(2 * S))))];
    let expected = [(0, 1), (S / 2, 2), (S, 1), (3 * S / 2, 2), (2 * S, 1)];
    let mut s = computer(&list);
    assert_eq!(frames(&play(make(), &s, &[], 5 * S)), expected);
    s.start_offset = t(3 * MS);
    assert_eq!(frames(&play(make(), &s, &[], 5 * S)), expected.map(|(at, id)| (at + 3 * MS, id)));
    (s.at, s.life) = (t(5 * S), Count::from(1));
    assert_eq!(frames(&play(make(), &s, &[], 10 * S)), expected.map(|(at, id)| (at + 5 * S + 3 * MS, id)));
}

/// What is due at one moment goes in the order of the names of the entries, not of their identifiers or ports.
fn the_order_of_one_moment(make: Make) {
    let list = [("c", can(1, at(&[S]))), ("a", can(3, every(S, 0, None))), ("b", can(2, at(&[S])))];
    let log = play(make(), &computer(&list), &[], S);
    assert_eq!(frames(&log), [(0, 3), (S, 3), (S, 2), (S, 1)]);
}

/// Every kind goes out as it was written. `replace` is off unless the entry says it.
fn what_is_sent(make: Make) {
    let mut newest = OfferedCan::new(7, [9]);
    newest.replace = true;
    let once = || at(&[S]);
    let list = [
        ("a", StandInEntry::new("uart0", once(), StandInDoes::Bytes(Data::new(*b"start\n")))),
        ("b", can(513, once())),
        ("c", StandInEntry::new("can0", once(), StandInDoes::Can(newest.clone()))),
        ("d", StandInEntry::new("eth0", once(), StandInDoes::Ethernet { frame: Data::new([5; 60]) })),
        ("e", StandInEntry::new("gpio1", once(), StandInDoes::Level(Level::High))),
        ("f", look(once())),
    ];
    let log = play(make(), &computer(&list), &[], S);
    let sent = log.sent_at(S);
    let Offer::Request(r) = sent[5].1 else { panic!("{sent:?}") };
    assert_eq!((r.address, &r.write.data[..], r.read), (0x68, &[0x3B][..], 14));
    let expected = [
        ("uart0", Offer::bytes(*b"start\n")),
        ("can0", Offer::Can(OfferedCan::new(513, [1, 0x10, 0x0E]))),
        ("can0", Offer::Can(newest)),
        ("eth0", Offer::ethernet([5; 60])),
        ("gpio1", Offer::level(Level::High)),
    ];
    assert_eq!(sent[..5].iter().map(|(p, o)| (*p, (*o).clone())).collect::<Vec<_>>(), expected);
    let counts = ["uart0", "can0", "eth0", "gpio1", "i2c1"].map(|p| log.value(&format!("{p}.sent"), S).cloned());
    assert_eq!(counts, [6, 2, 1, 1, 1].map(|n| Some(whole(n))));
}

/// It counts what arrives, per port, and does nothing else with it. All counters are there from the beginning, with 0.
fn what_arrives(make: Make) {
    let frame = Item::Can(Can::new(OfferedCan::new(5, [1]), t(S - 145 * US), t(S + 2 * US)));
    let net = Item::Ethernet(Ethernet::new(Data::new([1; 60]), t(S - 10 * US), t(S - US)));
    let feed = [
        item(S, "can0", frame.clone()),
        item(S, "can0", frame),
        item(S, "eth0", net),
        item(2 * S, "uart0", Item::Bytes(Bytes::new(b"abc".to_vec(), None, None))),
        item(3 * S, "can0", Item::Report(What::QueueFull { count: Count::from(3) })),
        item(3 * S, "eth0", Item::Report(What::Up(false))),
    ];
    let log = play(make(), &computer(&[]), &feed, 4 * S);
    for port in PORTS {
        for what in ["sent", "received", "errors"] {
            log.is(&format!("{port}.{what}"), 0, whole(0));
        }
    }
    assert_eq!(log.changes("can0.received"), [(0, whole(0)), (S, whole(2))]);
    assert_eq!(log.changes("eth0.received"), [(0, whole(0)), (S, whole(1))]);
    assert_eq!(log.changes("uart0.received"), [(0, whole(0)), (2 * S, whole(3))]);
    assert_eq!(log.changes("can0.errors"), [(0, whole(0)), (3 * S, whole(3))]);
    assert_eq!(log.changes("eth0.errors"), [(0, whole(0))]);
    assert_eq!(log.sent, []);
}

/// `<port>.level` exists for pins only. An input begins with its own pull and then follows the wire, whoever says it; an output shows what it
/// drives.
fn levels(make: Make) {
    let lamp = StandInEntry::new("gpio1", at(&[S]), StandInDoes::Level(Level::High));
    let feed = [level(S, "gpio2", Level::Low), item(2 * S, "gpio2", Item::Report(What::Level(Level::High)))];
    let log = play(make(), &computer(&[("lamp", lamp)]), &feed, 3 * S);
    assert_eq!(log.changes("gpio2.level"), [(0, "high".into()), (S, "low".into()), (2 * S, "high".into())]);
    assert_eq!(log.changes("gpio1.level"), [(0, "open".into()), (S, "high".into())]);
    assert!(PORTS.iter().all(|p| p.starts_with("gpio") || log.value(&format!("{p}.level"), 3 * S).is_none()));
    log.is("gpio2.received", 3 * S, whole(1));
    // The other two beginnings of a pin that reads
    for (pull, first) in [(Some(Pull::Down), "low"), (None, "open")] {
        let mut s = computer(&[]);
        let mut line = SignalLine::new(PinRole::Input);
        line.pull = pull;
        s.ports.insert("gpio2".into(), PortSpec::new("gpio", true, Some(Line::Signal(line))));
        let log = play(make(), &s, &[level(S, "gpio2", Level::High)], 2 * S);
        assert_eq!(log.changes("gpio2.level"), [(0, first.into()), (S, "high".into())]);
    }
}

fn response(at: u64, log_id: u32, status: Status) -> (u64, In) {
    let data = if status == Status::Ok { vec![0; 14] } else { vec![] };
    item(at, "i2c1", Item::Response(Response::new(OfferedResponse::new(Count::from(log_id), status, data), t(at - 100 * US), t(at))))
}

fn ids(log: &Log) -> Vec<u32> {
    let ids = log.sent.iter().map(|(.., offer)| if let Offer::Request(r) = offer { r.id.get() as u32 } else { panic!("{offer:?}") });
    ids.collect()
}

/// Every end that is not `Ok` counts in `errors`, whoever says it. Each request has a number of its own, so that its end can be told apart.
fn ends_of_requests(make: Make) {
    let s = computer(&[("look", look(every(S, 0, None)))]);
    let numbers = ids(&play(make(), &s, &[], 9 * S));
    let mut unique = numbers.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), 10, "{numbers:?}");
    let end = |k: usize, status| response(k as u64 * S + 500 * US, numbers[k], status);
    let link = |k: usize, status| item(k as u64 * S + 500 * US, "i2c1", Item::Report(What::Response { id: Count::from(numbers[k]), status }));
    let feed = [end(0, Status::Ok), end(1, Status::RefusedByte), link(2, Status::NoAddress), link(3, Status::DeviceSilent), end(4, Status::Ok), link(5, Status::BusStuck)];
    let log = play(make(), &s, &feed, 5900 * MS);
    let errors: Vec<_> = [(0, 0), (S + 500 * US, 1), (2 * S + 500 * US, 2), (3 * S + 500 * US, 3), (5 * S + 500 * US, 4)].map(|(at, n)| (at, whole(n))).to_vec();
    assert_eq!(log.changes("i2c1.errors"), errors);
    assert_eq!(log.changes("i2c1.received"), [(0, whole(0)), (500 * US, whole(1)), (S + 500 * US, whole(2)), (4 * S + 500 * US, whole(3))]);
}

fn errors(log: &Log) -> Vec<(u64, i64)> {
    log.changes("i2c1.errors").into_iter().map(|(at, v)| (at, if let Value::Whole(n) = v { n.into() } else { panic!("{v:?}") })).collect()
}

/// On a port without a link a request is still sent, and the part ends it itself: 11 periods of 100 kHz later. A second one that is asked while the
/// first has not ended gets `QueueFull` 1 us later, as on a bus. After an end the next one is a first one again.
fn a_port_without_a_link(make: Make) {
    let list = [("one", look(at(&[S, 2 * S]))), ("two", look(at(&[S + 50 * US])))];
    let mut s = computer(&list);
    s.ports.get_mut("i2c1").unwrap().connected = false;
    let log = play(make(), &s, &[], 3 * S);
    assert_eq!(log.sent.iter().map(|(at, ..)| *at).collect::<Vec<_>>(), [S, S + 50 * US, 2 * S]);
    assert_eq!(errors(&log), [(0, 0), (S + 51 * US, 1), (S + 110 * US, 2), (2 * S + 110 * US, 3)]);
    log.is("i2c1.sent", 3 * S, whole(3));
    log.is("i2c1.received", 3 * S, whole(0));
}

/// The plug is pulled at 1.00002 s: the request of 1 s ends as `NoAddress` 110 us after **the pull**, not after the request. The second request of
/// 1.0000195 s is one that the link refused before; its end is set and comes from the link. After it a request while the plug is out ends after 110
/// us; and with the plug inside again it is the link that ends it.
fn the_plug_is_pulled(make: Make) {
    let plug = |at, inside| (at, In::Change(Change::Port { port: "i2c1".into(), change: PortChange::Plug { inside } }));
    let list = [("one", look(at(&[S, 2 * S, 4 * S]))), ("two", look(at(&[S + 19_500])))];
    let s = computer(&list);
    let numbers = ids(&play(make(), &s, &[], 5 * S));
    let refused = item(S + 20_500, "i2c1", Item::Report(What::Response { id: Count::from(numbers[1]), status: Status::QueueFull }));
    let log = play(make(), &s, &[plug(S + 20 * US, false), refused, plug(3 * S, true)], 5 * S);
    assert_eq!(errors(&log), [(0, 0), (S + 20_500, 1), (S + 130 * US, 2), (2 * S + 110 * US, 3)]);

    // A plug that is out from the beginning
    let mut s = computer(&[("one", look(at(&[S])))]);
    s.changes = vec![Change::Port { port: "i2c1".into(), change: PortChange::Plug { inside: false } }];
    assert_eq!(errors(&play(make(), &s, &[], 2 * S)), [(0, 0), (S + 110 * US, 1)]);
}

/// A port is busy until its request has ended, and **a refused request never makes it busy**. 100 kHz, so 11 periods are 110 us, and the plug is out from the
/// beginning. The request of 0 ends at 110 us. That of 109.5 us is refused and ends 1 us later, at 110.5 us. That of 110.2 us comes when the first one
/// has ended, so it is a first one again, although the refused one has not ended yet: its end is at 220.2 us.
fn a_refused_request_does_not_make_the_port_busy(make: Make) {
    let mut s = computer(&[("one", look(at(&[0, 109_500, 110_200])))]);
    s.changes = vec![Change::Port { port: "i2c1".into(), change: PortChange::Plug { inside: false } }];
    let log = play(make(), &s, &[], S);
    assert_eq!(log.sent.iter().map(|(at, ..)| *at).collect::<Vec<_>>(), [0, 109_500, 110_200]);
    assert_eq!(errors(&log), [(0, 0), (110 * US, 1), (110_500, 2), (220_200, 3)]);
}

/// The plug is out from the beginning and back at 50 us. The request of 0 keeps its end, which the side of the part has set: 110 us. What is asked before
/// that is refused **by the link**, which also says its end, 1 us later; the side of the part adds none.
fn asked_after_the_plug_is_back(make: Make) {
    let plug = |at, inside| (at, In::Change(Change::Port { port: "i2c1".into(), change: PortChange::Plug { inside } }));
    let computer = |moments: &[u64]| {
        let mut s = computer(&[("one", look(at(moments)))]);
        s.changes = vec![Change::Port { port: "i2c1".into(), change: PortChange::Plug { inside: false } }];
        s
    };
    let refused = |at, id| item(at, "i2c1", Item::Report(What::Response { id: Count::from(id), status: Status::QueueFull }));
    let s = computer(&[0, 60 * US]);
    let numbers = ids(&play(make(), &s, &[], S));
    let log = play(make(), &s, &[plug(50 * US, true), refused(61 * US, numbers[1])], S);
    assert_eq!(errors(&log), [(0, 0), (61 * US, 1), (110 * US, 2)]);
    // With a link that never answers it is seen that the end at 61 us came from the link alone
    assert_eq!(errors(&play(make(), &s, &[plug(50 * US, true)], S)), [(0, 0), (110 * US, 1)]);

    // The third request, of 110.2 us, is on the bus when the plug is pulled again at 110.3 us. So it ends at 220.3 us, and the second one, which the link
    // refused, still at 110.5 us
    let s = computer(&[0, 109_500, 110_200]);
    let numbers = ids(&play(make(), &s, &[], S));
    let log = play(make(), &s, &[plug(50 * US, true), plug(110_300, false), refused(110_500, numbers[1])], S);
    assert_eq!(errors(&log), [(0, 0), (110 * US, 1), (110_500, 2), (220_300, 3)]);
}

/// What is asked in the instant in which the older request ends is a request as any other, and it ends like any other. The older one ends at 110 us: by the
/// side of the part because the plug is out, by a device, or by the link. With the plug out the new one ends 110 us later, at 220 us. With the plug inside
/// the side of the part has nothing to do with it until the plug is pulled, at 150 us: then it ends at 260 us.
fn asked_in_the_instant_of_an_end(make: Make) {
    let plug = |at, inside| (at, In::Change(Change::Port { port: "i2c1".into(), change: PortChange::Plug { inside } }));
    let mut s = computer(&[("one", look(at(&[0, 110 * US])))]);
    let numbers = ids(&play(make(), &s, &[], S));
    let by_the_link = item(110 * US, "i2c1", Item::Report(What::Response { id: Count::from(numbers[0]), status: Status::NoAddress }));
    for (end, before) in [(response(110 * US, numbers[0], Status::Ok), vec![]), (by_the_link, vec![(110 * US, 1)])] {
        let after = before.len() as i64 + 1;
        let log = play(make(), &s, &[end, plug(150 * US, false)], S);
        assert_eq!(errors(&log), [&[(0, 0)], &before[..], &[(260 * US, after)]].concat());
    }
    s.changes = vec![Change::Port { port: "i2c1".into(), change: PortChange::Plug { inside: false } }];
    assert_eq!(errors(&play(make(), &s, &[], S)), [(0, 0), (110 * US, 1), (220 * US, 2)]);
    assert_eq!(errors(&play(make(), &s, &[plug(50 * US, true), plug(150 * US, false)], S)), [(0, 0), (110 * US, 1), (260 * US, 2)]);
}

/// The plug moves at 110 us, and in the same instant something is asked. A change comes first in its instant. Pulled then: the request of 0 was still on the
/// bus, so it ends at 220 us, and the new one is refused and ends at 111 us. Put in then: the request of 0 ends at 110 us as its end was set, and the new one
/// belongs to the link, which says nothing here.
fn the_plug_moves_in_the_instant_of_an_end(make: Make) {
    let plug = |at, inside| (at, In::Change(Change::Port { port: "i2c1".into(), change: PortChange::Plug { inside } }));
    let mut s = computer(&[("one", look(at(&[0, 110 * US])))]);
    assert_eq!(errors(&play(make(), &s, &[plug(110 * US, false)], S)), [(0, 0), (111 * US, 1), (220 * US, 2)]);
    s.changes = vec![Change::Port { port: "i2c1".into(), change: PortChange::Plug { inside: false } }];
    assert_eq!(errors(&play(make(), &s, &[plug(110 * US, true)], S)), [(0, 0), (110 * US, 1)]);
}

/// What the types allow and makes no sense is refused at the start. It never loops and never panics.
fn nonsense_is_refused(make: Make) {
    let level = StandInDoes::Level(Level::High);
    let entries = [
        ("a period of 0", can(1, every(0, 0, None))),
        ("falling moments", can(1, at(&[2, 1]))),
        ("a moment twice", can(1, at(&[1, 1]))),
        ("a level on a bus of frames", StandInEntry::new("can0", at(&[1]), level.clone())),
        ("a port that it does not have", StandInEntry::new("can9", at(&[1]), level)),
    ];
    for (what, entry) in entries {
        assert!(make().start(&computer(&[("a", entry)])).is_err(), "{what}");
    }
    let mut s = computer(&[]);
    s.payload = None;
    assert!(make().start(&s).is_err(), "without a payload");
    let map = Registers::new(vec!["i2c1".into()], ByteOrder::HighByteFirst, BTreeMap::new());
    s.payload = Some(Payload::Registers(map));
    assert!(make().start(&s).is_err(), "a payload for another part");
}

mod product {
    use super::*;

    fn real() -> Box<dyn Part> {
        mm_parts::make("stand-in").unwrap()
    }

    #[test]
    #[ignore = "waits for W6"]
    fn until_and_from() {
        super::until_and_from(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn the_end_of_an_entry() {
        super::the_end_of_an_entry(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn from_when_the_times_count() {
        super::from_when_the_times_count(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn the_order_of_one_moment() {
        super::the_order_of_one_moment(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn what_is_sent() {
        super::what_is_sent(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn what_arrives() {
        super::what_arrives(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn levels() {
        super::levels(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn ends_of_requests() {
        super::ends_of_requests(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn a_port_without_a_link() {
        super::a_port_without_a_link(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn the_plug_is_pulled() {
        super::the_plug_is_pulled(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn a_refused_request_does_not_make_the_port_busy() {
        super::a_refused_request_does_not_make_the_port_busy(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn asked_after_the_plug_is_back() {
        super::asked_after_the_plug_is_back(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn asked_in_the_instant_of_an_end() {
        super::asked_in_the_instant_of_an_end(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn the_plug_moves_in_the_instant_of_an_end() {
        super::the_plug_moves_in_the_instant_of_an_end(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn nonsense_is_refused() {
        super::nonsense_is_refused(&real);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    UntilIncluded,
    FirstAfterOnePeriod,
    RefusesAnEmptyEntry,
    TimesFromZero,
    ForgetsItsOffset,
    OrderOfTheIdentifiers,
    AlwaysReplaces,
    CountsPiecesOfBytes,
    CountsReportsAsOne,
    CountsFromTheFirstArrival,
    IgnoresReportedLevels,
    AnInputBeginsLow,
    OneNumberForAll,
    OnlyResponsesAreErrors,
    NeverEndsARequest,
    EndsAllAfterElevenPeriods,
    CountsFromTheRequest,
    IgnoresThePlug,
    RefusedMakesBusy,
    ThePlugTakesTheEndAway,
    EndsWhatTheLinkRefused,
    ThePullEndsTheOldest,
    RefusesInTheInstantOfAnEnd,
    ChangesLast,
    StartsWithAnything,
}

struct Model {
    wrong: Wrong,
    begin: u64,
    list: Vec<(String, StandInEntry)>,
    /// How many of each entry went out.
    done: Vec<u64>,
    ports: BTreeMap<String, PortSpec>,
    /// Without a link, or the plug is out.
    alone: BTreeMap<String, bool>,
    counts: BTreeMap<String, i64>,
    levels: BTreeMap<String, Level>,
    shown: BTreeMap<String, Value>,
    /// Requests that have not ended.
    open: Vec<Open>,
    /// The ports at which a request ended in this instant
    ended: Vec<String>,
    number: u32,
}

#[derive(Clone)]
struct Open {
    port: String,
    number: u32,
    /// When this side ends it. None: the link or a device does.
    end: Option<u64>,
    /// It came while another one had not ended, so it never got the port.
    refused: bool,
}

impl Model {
    /// The next moment of this entry.
    fn due(&self, i: usize) -> Option<u64> {
        let k = self.done[i];
        let first = u64::from(self.wrong == Wrong::FirstAfterOnePeriod);
        let since = match self.list[i].1.when.as_ref()? {
            When::Every { period, from, until } => {
                let at = from.ns() + (k + first) * period.ns();
                let over = |u: &Time| if self.wrong == Wrong::UntilIncluded { at > u.ns() } else { at >= u.ns() };
                (!until.as_ref().is_some_and(over)).then_some(at)?
            }
            When::At(moments) => moments.get(k as usize)?.ns(),
            _ => panic!(),
        };
        Some(self.begin + since)
    }

    fn count(&mut self, port: &str, what: &str, n: u64) {
        *self.counts.get_mut(&format!("{port}.{what}")).unwrap() += n as i64;
    }

    fn offer(&mut self, now: u64, port: &str, does: &StandInDoes) -> Offer {
        match does {
            StandInDoes::Bytes(d) => Offer::Bytes(d.clone()),
            StandInDoes::Can(f) => {
                let mut f = f.clone();
                f.replace |= self.wrong == Wrong::AlwaysReplaces;
                Offer::Can(f)
            }
            StandInDoes::Ethernet { frame } => Offer::ethernet(frame.data.clone()),
            StandInDoes::Level(level) => {
                self.levels.insert(port.into(), *level);
                Offer::level(*level)
            }
            StandInDoes::Request { address, write, read } => {
                self.number += u32::from(self.wrong != Wrong::OneNumberForAll);
                let times = self.ports[port].line.as_ref().unwrap().unanswered().unwrap();
                let busy = |o: &Open| o.port == port && (!o.refused || self.wrong == Wrong::RefusedMakesBusy);
                let late = self.wrong == Wrong::RefusesInTheInstantOfAnEnd && self.ended.iter().any(|p| p == port);
                let refused = (late || self.open.iter().any(busy)) && self.wrong != Wrong::EndsAllAfterElevenPeriods;
                let after = if refused { times.queue_full } else { times.no_address };
                let mine = self.alone[port] || refused && self.wrong == Wrong::EndsWhatTheLinkRefused;
                let end = (mine && self.wrong != Wrong::NeverEndsARequest).then_some(now + after.ns());
                self.open.push(Open { port: port.into(), number: self.number, end, refused });
                Offer::Request(OfferedRequest::new(Count::from(self.number), *address, write.data.clone(), *read))
            }
            _ => panic!(),
        }
    }

    fn change(&mut self, now: u64, change: &Change) {
        let Change::Port { port, change: PortChange::Plug { inside } } = change else { return };
        if self.wrong == Wrong::IgnoresThePlug {
            return;
        }
        self.alone.insert(port.clone(), !inside);
        let after = self.ports[port].line.as_ref().and_then(|l| l.unanswered()).map_or(0, |u| u.no_address.ns());
        if *inside && self.wrong == Wrong::ThePlugTakesTheEndAway {
            self.open.iter_mut().filter(|o| o.port == *port).for_each(|o| o.end = None);
        }
        // Only one is on the bus or waits for it: the link refused the others, and says so itself
        let on_the_bus = |o: &&mut Open| o.port == *port && (!o.refused || self.wrong == Wrong::ThePullEndsTheOldest);
        if let Some(Open { end: end @ None, .. }) = self.open.iter_mut().find(on_the_bus).filter(|_| !inside) {
            *end = Some(if self.wrong == Wrong::CountsFromTheRequest { now - 20 * US + after } else { now + after });
        }
    }

    fn arrive(&mut self, Arrival { port, item, .. }: &Arrival) {
        match item {
            Item::Bytes(b) => self.count(port, "received", if self.wrong == Wrong::CountsPiecesOfBytes { 1 } else { b.data.len() as u64 }),
            Item::Response(r) => {
                self.count(port, "received", 1);
                self.end(port, r.id, r.status);
            }
            Item::Report(What::Response { id, status }) => {
                let status = if self.wrong == Wrong::OnlyResponsesAreErrors { Status::Ok } else { *status };
                self.end(port, *id, status);
            }
            Item::Report(What::QueueFull { count }) => self.count(port, "errors", if self.wrong == Wrong::CountsReportsAsOne { 1 } else { count.get() }),
            Item::Report(What::Level(level)) => {
                if self.wrong != Wrong::IgnoresReportedLevels {
                    self.levels.insert(port.clone(), *level);
                }
            }
            Item::Report(_) => {}
            other => {
                if let Item::Level(level) = other {
                    self.levels.insert(port.clone(), *level);
                }
                self.count(port, "received", 1);
            }
        }
    }

    fn end(&mut self, port: &str, id: Count, status: Status) {
        self.open.retain(|o| o.port != port || Count::from(o.number) != id);
        self.ended.push(port.into());
        if status != Status::Ok {
            self.count(port, "errors", 1);
        }
    }

    fn turn(&mut self, now: u64) -> Turn {
        let mut done = Done::new(ME, Next::OnlyOnArrival);
        let over: Vec<_> = self.open.iter().filter(|o| o.end == Some(now)).cloned().collect();
        for Open { port, number, .. } in over {
            self.end(&port, Count::from(number), Status::NoAddress);
        }
        for i in 0..self.list.len() {
            if self.due(i) == Some(now) {
                self.done[i] += 1;
                let (_, entry) = self.list[i].clone();
                let offer = self.offer(now, &entry.port, &entry.does);
                let amount = if self.wrong == Wrong::CountsPiecesOfBytes { 1 } else { offer.amount() };
                self.count(&entry.port, "sent", amount);
                done.sent.push(Sending::new(entry.port, t(now), offer));
            }
        }
        self.ended.clear();
        let mut values: Vec<_> = self.counts.iter().map(|(n, c)| (n.clone(), whole(*c))).collect();
        values.extend(self.levels.iter().map(|(p, l)| (format!("{p}.level"), format!("{l:?}").to_lowercase().into())));
        for (name, value) in values {
            if self.shown.get(&name) != Some(&value) && !(self.wrong == Wrong::CountsFromTheFirstArrival && value == whole(0)) {
                self.shown.insert(name.clone(), value.clone());
                done.outputs.push(Output::new(t(now), name, value));
            }
        }
        let wakes = (0..self.list.len()).filter_map(|i| self.due(i)).chain(self.open.iter().filter_map(|o| o.end));
        if let Some(wake) = wakes.min() {
            done.next = Next::Wake(t(wake));
        }
        Turn::Done(done)
    }
}

impl Part for Model {
    fn start(&mut self, start: &Start) -> Result<Turn, Refuse> {
        let refuse = || Refuse::new(ME, "this list makes no sense");
        self.ports = start.ports.clone();
        let sound = |e: &StandInEntry| {
            let time = match &e.when {
                Some(When::Every { period, .. }) => period.ns() > 0,
                Some(When::At(moments)) => moments.windows(2).all(|w| w[0] < w[1]),
                _ => true,
            };
            let kind = match e.does {
                StandInDoes::Can(_) => "can",
                StandInDoes::Level(_) => "gpio",
                _ => return time,
            };
            time && start.ports.get(&e.port).is_some_and(|p| p.class == kind)
        };
        match &start.payload {
            Some(Payload::StandIn { entries }) if entries.values().all(sound) => self.list = entries.clone().into_iter().collect(),
            _ if self.wrong == Wrong::StartsWithAnything => {}
            _ => return Err(refuse()),
        }
        let empty = |e: &StandInEntry| matches!(&e.when, Some(When::Every { from, until: Some(until), .. }) if until <= from);
        if self.wrong == Wrong::RefusesAnEmptyEntry && self.list.iter().any(|(_, e)| empty(e)) {
            return Err(refuse());
        }
        if self.wrong == Wrong::OrderOfTheIdentifiers {
            self.list.sort_by_key(|(_, e)| if let StandInDoes::Can(f) = &e.does { f.id } else { 0 });
        }
        self.done = vec![0; self.list.len()];
        self.begin = if self.wrong == Wrong::TimesFromZero { 0 } else { start.at.ns() } + if self.wrong == Wrong::ForgetsItsOffset { 0 } else { start.start_offset.ns() };
        while self.wrong == Wrong::TimesFromZero && (0..self.list.len()).any(|i| self.due(i).is_some_and(|d| d < start.at.ns())) {
            (0..self.list.len()).for_each(|i| self.done[i] += u64::from(self.due(i).is_some_and(|d| d < start.at.ns())));
        }
        for (name, port) in &start.ports {
            self.alone.insert(name.clone(), !port.connected);
            for what in ["sent", "received", "errors"] {
                self.counts.insert(format!("{name}.{what}"), 0);
            }
            if let Some(Line::Signal(line)) = &port.line {
                let level = match line.pull {
                    Some(Pull::Up) => Level::High,
                    Some(_) => Level::Low,
                    None if self.wrong == Wrong::AnInputBeginsLow && line.role == PinRole::Input => Level::Low,
                    None => Level::Open,
                };
                self.levels.insert(name.clone(), level);
            }
        }
        start.changes.iter().for_each(|c| self.change(start.at.ns(), c));
        Ok(self.turn(start.at.ns()))
    }

    fn advance(&mut self, advance: &Advance) -> Turn {
        let (now, last) = (advance.time.ns(), self.wrong == Wrong::ChangesLast);
        advance.changes.iter().filter(|_| !last).for_each(|c| self.change(now, c));
        advance.arrivals.iter().for_each(|a| self.arrive(a));
        let turn = self.turn(now);
        advance.changes.iter().filter(|_| last).for_each(|c| self.change(now, c));
        turn
    }
}

fn model(wrong: Wrong) -> impl Fn() -> Box<dyn Part> {
    move || {
        Box::new(Model {
            wrong,
            begin: 0,
            list: vec![],
            done: vec![],
            ports: BTreeMap::new(),
            alone: BTreeMap::new(),
            counts: BTreeMap::new(),
            levels: BTreeMap::new(),
            shown: BTreeMap::new(),
            open: vec![],
            ended: vec![],
            number: 0,
        })
    }
}

const RULES: [Rule; 15] = [
    until_and_from,
    the_end_of_an_entry,
    from_when_the_times_count,
    the_order_of_one_moment,
    what_is_sent,
    what_arrives,
    levels,
    ends_of_requests,
    a_port_without_a_link,
    the_plug_is_pulled,
    a_refused_request_does_not_make_the_port_busy,
    asked_after_the_plug_is_back,
    asked_in_the_instant_of_an_end,
    the_plug_moves_in_the_instant_of_an_end,
    nonsense_is_refused,
];

#[test]
fn a_right_stand_in_passes_and_every_wrong_one_is_caught() {
    for rule in RULES {
        rule(&model(Wrong::Nothing));
    }
    let cases: [(Wrong, Rule); 26] = [
        (Wrong::UntilIncluded, until_and_from),
        (Wrong::FirstAfterOnePeriod, until_and_from),
        (Wrong::RefusesAnEmptyEntry, the_end_of_an_entry),
        (Wrong::TimesFromZero, from_when_the_times_count),
        (Wrong::ForgetsItsOffset, from_when_the_times_count),
        (Wrong::OrderOfTheIdentifiers, the_order_of_one_moment),
        (Wrong::AlwaysReplaces, what_is_sent),
        (Wrong::CountsPiecesOfBytes, what_is_sent),
        (Wrong::CountsReportsAsOne, what_arrives),
        (Wrong::CountsFromTheFirstArrival, what_arrives),
        (Wrong::IgnoresReportedLevels, levels),
        (Wrong::AnInputBeginsLow, levels),
        (Wrong::OneNumberForAll, ends_of_requests),
        (Wrong::OnlyResponsesAreErrors, ends_of_requests),
        (Wrong::NeverEndsARequest, a_port_without_a_link),
        (Wrong::EndsAllAfterElevenPeriods, a_port_without_a_link),
        (Wrong::CountsFromTheRequest, the_plug_is_pulled),
        (Wrong::IgnoresThePlug, the_plug_is_pulled),
        (Wrong::RefusedMakesBusy, a_refused_request_does_not_make_the_port_busy),
        (Wrong::RefusedMakesBusy, asked_after_the_plug_is_back),
        (Wrong::ThePlugTakesTheEndAway, asked_after_the_plug_is_back),
        (Wrong::EndsWhatTheLinkRefused, asked_after_the_plug_is_back),
        (Wrong::ThePullEndsTheOldest, asked_after_the_plug_is_back),
        (Wrong::RefusesInTheInstantOfAnEnd, asked_in_the_instant_of_an_end),
        (Wrong::ChangesLast, the_plug_moves_in_the_instant_of_an_end),
        (Wrong::StartsWithAnything, nonsense_is_refused),
    ];
    for (wrong, rule) in cases {
        assert!(catches(rule, &model(wrong)), "{wrong:?} was not caught");
    }
}
