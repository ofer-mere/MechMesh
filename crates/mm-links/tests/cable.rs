//! The serial cable alone, through the trait `Link`. Written from `docs/design/exact-rules.md` (rules 1, 5, 10.7) and from the
//! documentation of `mm-contract`, before the cable existed.
//!
//! **Whoever writes the cable may delete `#[ignore]` lines here and nothing else.** If a test looks wrong, the text of its
//! source decides, not the cable.
//!
//! Each test begins with its source. The cable is called only in the way that the six steps in the documentation of `Link`
//! describe: see [`Wire::run`].

use mm_contract::*;
use mm_types::serial::Run;
use mm_types::{Baud, Count, ExactDecimal, Seed, Share, Time};
use std::num::NonZeroU32;

/// The shortest delay of the cable in most tests: 1 us.
const DELAY: u64 = 1000;

fn t(ns: u64) -> Time {
    Time::new(ns).unwrap()
}
fn port(name: &str) -> PortName {
    PortName::try_from(name.to_string()).unwrap()
}
fn share(text: &str) -> Value {
    Value::from(ExactDecimal::parse(text).unwrap())
}

/// Byte `n` of an unbroken run from 0 starts at this moment: rule 5.1, in half bits (rule 5.2). Written out here on purpose, so
/// that it does not come from the code that the cable uses.
fn byte(n: u64, half_bits: u64, baud: u64) -> u64 {
    u64::try_from(u128::from(n) * u128::from(half_bits) * 1_000_000_000 / (2 * u128::from(baud))).unwrap()
}

// ---- a cable and its traffic -------------------------------------------------------------------------------------------------

#[derive(Clone)]
struct Plug {
    baud: u64,
    data_bits: u8,
    parity: Parity,
    half_stop_bits: u8,
    longest_piece_ns: u32,
}

/// 8 data bits, no parity, 1 stop bit. The limit of 1 ms is the one of rule 5.5 without a protocol.
const PLAIN: Plug = Plug { baud: 115_200, data_bits: 8, parity: Parity::None, half_stop_bits: 2, longest_piece_ns: 1_000_000 };
/// Half of the 1.75 ms of silence that end a Modbus message: 10 bytes.
const TEN: Plug = Plug { longest_piece_ns: 875_000, ..PLAIN };
const SLOW: Plug = Plug { baud: 9600, ..PLAIN };

/// The cable `cable` between `a.uart` and `b.uart`, as a project would describe it.
#[derive(Clone)]
struct Wire {
    plugs: [Plug; 2],
    name: &'static str,
    behaviour: &'static str,
    seed: u64,
    conditions: Vec<(&'static str, Value)>,
}

fn wire(plug: Plug) -> Wire {
    Wire { plugs: [plug.clone(), plug], name: "cable", behaviour: "serial-wire", seed: 1, conditions: vec![] }
}

/// Bytes that a port sends at a moment.
type Offers<'a> = &'a [(u64, &'a str, &'a [u8])];

impl Wire {
    fn with(mut self, condition: &'static str, value: Value) -> Wire {
        self.conditions.push((condition, value));
        self
    }

    fn make(&self) -> Result<Box<dyn Link>, String> {
        let names = [port("a.uart"), port("b.uart")];
        let mut spec = LinkSpec::new(self.name, "core/serial-cable", self.behaviour, Count::new(DELAY).unwrap(), names.to_vec());
        spec.conditions = self.conditions.iter().map(|(name, value)| (name.to_string(), value.clone())).collect();
        let ends: Vec<(PortName, PortSpec)> = names
            .into_iter()
            .zip(&self.plugs)
            .map(|(name, p)| {
                let line = SerialLine::new(p.baud, p.data_bits, p.parity, p.half_stop_bits, Count::from(p.longest_piece_ns)).unwrap();
                (name, PortSpec::new("uart", true, Some(Line::Serial(line))))
            })
            .collect();
        mm_links::make(&spec, &ends, &Seed::from(self.seed))
    }

    /// Offers all this and plays the engine until nothing is left, by the six steps of `Link`. Offers must stand in the order of
    /// their times; those of one moment are offered in the order in which they stand.
    fn run(&self, offers: Offers) -> Traffic {
        self.run_until(offers, u64::MAX)
    }

    /// The same, up to and with the moment `end`.
    fn run_until(&self, offers: Offers, end: u64) -> Traffic {
        let mut link = self.make().unwrap();
        let mut traffic = Traffic::default();
        let (mut left, mut offered) = (offers, 0);
        loop {
            // An instant is the earliest of what the link wants and what somebody sends
            let wanted = link.next();
            let Some(now) = wanted.into_iter().chain(left.first().map(|(at, ..)| t(*at))).min() else { break };
            if now.ns() > end {
                break;
            }
            let due = wanted == Some(now);
            if due {
                let mut out = vec![];
                link.deliver(now, &mut out);
                traffic.rx.extend(out.into_iter().map(|d| (now.ns(), d)));
            }
            let mut got_an_offer = false;
            while let Some((at, from, bytes)) = left.first().filter(|(at, ..)| t(*at) == now) {
                link.offer(t(*at), &port(from), &Offer::bytes(*bytes)).unwrap();
                offered += bytes.len() as u64;
                assert_eq!(link.counters().sent.get(), offered, "a byte counts as sent from its offer on");
                (left, got_an_offer) = (&left[1..], true);
            }
            if due || got_an_offer {
                let mut out = vec![];
                link.decide(now, &mut out);
                traffic.tx.extend(out.into_iter().map(|s| (now.ns(), s)));
            }
            assert!(link.next().is_none_or(|next| next > now), "step 6: the cable wants a moment that is not later than {}", now.ns());
            let c = link.counters();
            assert_eq!(c.sent.get(), c.delivered.get() + c.lost.get() + c.in_flight.get());
            // Rule 10.7: lost and delivered are counted when it would have arrived, so they are what `deliver` has said so far
            assert_eq!((c.delivered.get(), c.lost.get()), (traffic.bytes_arrived(), traffic.bytes_lost()), "at {}", now.ns());
            traffic.instants += 1;
            assert!(traffic.instants < 1_000_000, "the cable does not come to an end");
        }
        traffic.counters = link.counters();
        traffic
    }
}

/// What a cable said, each with the moment at which it said so.
#[derive(Debug, Default, PartialEq)]
struct Traffic {
    tx: Vec<(u64, Sent)>,
    rx: Vec<(u64, Delivery)>,
    counters: Counters,
    instants: usize,
}

fn bytes(item: &Item) -> &Bytes {
    let Item::Bytes(bytes) = item else { panic!("a serial cable carries bytes") };
    bytes
}

/// A piece without its bytes: the moment, how many bytes, the start of its run, its first byte in the run, `next_by`.
type Piece = (u64, usize, u64, u64, Option<u64>);

fn piece(at: u64, item: &Item) -> Piece {
    let b = bytes(item);
    let timing = b.timing.expect("a cable gives the time of every byte");
    (at, b.data.len(), timing.start.ns(), timing.first.get(), b.next_by.map(Time::ns))
}

impl Traffic {
    fn bytes_arrived(&self) -> u64 {
        self.rx.iter().flat_map(|(_, d)| &d.items).map(|item| bytes(item).data.len() as u64).sum()
    }
    fn bytes_lost(&self) -> u64 {
        self.rx.iter().map(|(_, d)| d.lost.len() as u64).sum()
    }
    /// The pieces that this port sent, with the times at the sender.
    fn sent_by(&self, from: &str) -> Vec<Piece> {
        self.tx.iter().filter(|(_, s)| s.from == port(from)).map(|(at, s)| piece(*at, &s.item)).collect()
    }
    /// The items that came from this port, with the times at the receiver.
    fn arrived_from(&self, from: &str) -> Vec<Piece> {
        self.rx.iter().filter(|(_, d)| d.from == port(from)).flat_map(|(at, d)| d.items.iter().map(|item| piece(*at, item))).collect()
    }
    /// How long the pieces of a port are.
    fn lengths(&self, from: &str) -> Vec<usize> {
        self.sent_by(from).iter().map(|p| p.1).collect()
    }
    /// The places of the lost bytes in everything that this port sent.
    fn lost_from(&self, from: &str) -> Vec<usize> {
        let mut before = 0;
        let mut lost = vec![];
        for (_, s) in self.tx.iter().filter(|(_, s)| s.from == port(from)) {
            let d = &self.rx.iter().find(|(_, d)| d.n == s.n).expect("this piece arrived").1;
            lost.extend(d.lost.iter().map(|i| before + *i as usize));
            before += bytes(&s.item).data.len();
        }
        lost
    }
}

/// `n` bytes that are not all the same.
fn some(n: usize) -> Vec<u8> {
    (0..n).map(|i| u8::try_from(i % 251).unwrap()).collect()
}

// ---- Rule 5: pieces of bytes, and rounding ---------------------------------------------------------------------------------------

/// Rule 5, test, and rule 5.2 for the half stop bit; `expected.md` 5a; the numbers with 1.5 stop bits from the design's review. An
/// engine that adds up a rounded byte time gets 86,805,000 or 86,806,000.
#[test]
fn a_thousand_bytes_end_at_the_exact_moment() {
    let formats = [
        (PLAIN, 20, 86_805_555),
        (Plug { half_stop_bits: 3, ..PLAIN }, 21, 91_145_833),
        // A parity bit is one bit more: 1000 * 22 * 10^9 / 230400
        (Plug { parity: Parity::Even, ..PLAIN }, 22, 95_486_111),
        (Plug { data_bits: 7, parity: Parity::Odd, half_stop_bits: 4, ..PLAIN }, 22, 95_486_111),
    ];
    for (plug, half_bits, end) in formats {
        let traffic = wire(plug).run(&[(0, "a.uart", &some(1000))]);
        assert_eq!(traffic.tx.last().unwrap().0, end);
        assert_eq!(traffic.rx.last().unwrap().0, end + DELAY);
        // Every piece ends exactly at the end of its last byte, and not only the last piece
        let mut n = 0;
        for (at, length, run, first, _) in traffic.sent_by("a.uart") {
            assert_eq!((run, first), (0, n), "one unbroken run");
            n += length as u64;
            assert_eq!(at, byte(n, half_bits, 115_200));
        }
        assert_eq!(n, 1000);
        // Nothing is changed or left out on the way
        let arrived: Vec<u8> = traffic.rx.iter().flat_map(|(_, d)| &d.items).flat_map(|item| bytes(item).data.clone()).collect();
        assert_eq!(arrived, some(1000));
    }
}

/// Rule 5.3 and 5.4; `expected.md` 5b: "next byte 0 ns after the end: same run and same chunk; 1 ns after: a new chunk". Three
/// bytes at 115200 end at 260,416 ns.
#[test]
fn a_pause_is_more_than_0_ns() {
    let two_writes = |second: u64| wire(PLAIN).run(&[(0, "a.uart", b"abc"), (second, "a.uart", b"def")]);
    let together = two_writes(260_416);
    assert_eq!(together.sent_by("a.uart"), [(520_833, 6, 0, 0, None)]);
    assert_eq!(bytes(&together.tx[0].1.item).data, b"abcdef");
    // The second run begins at its own offer, so it ends at 260,417 + 260,416
    assert_eq!(two_writes(260_417).sent_by("a.uart"), [(260_416, 3, 0, 0, None), (520_833, 3, 260_417, 0, None)]);
}

/// Rule 5.3: "The end of a write does not end a chunk"; design section 3, the cable, point 1: a byte starts "when the byte before it
/// ends". So it does not matter how the bytes were written, as long as the wire never falls quiet.
#[test]
fn the_end_of_a_write_does_not_end_a_piece() {
    let data = some(25);
    let at_once = wire(TEN).run(&[(0, "a.uart", &data)]);
    assert_eq!(at_once.lengths("a.uart"), [10, 10, 5]);
    let written: [Offers; 3] = [
        // All in the first instant
        &[(0, "a.uart", &data[..1]), (0, "a.uart", &data[1..7]), (0, "a.uart", &data[7..])],
        // While the bytes before still leave: 25 bytes need 2,170,138 ns
        &[(0, "a.uart", &data[..12]), (1, "a.uart", &data[12..13]), (900_000, "a.uart", &data[13..])],
        // Each exactly at the end of the one before: 3, 10 and 11 bytes. The second is also the end of the longest piece
        &[(0, "a.uart", &data[..3]), (260_416, "a.uart", &data[3..10]), (868_055, "a.uart", &data[10..11]), (954_861, "a.uart", &data[11..])],
    ];
    for offers in written {
        let traffic = wire(TEN).run(offers);
        assert_eq!((traffic.tx, traffic.rx), (at_once.tx.clone(), at_once.rx.clone()));
    }
}

/// Rule 5.5; `expected.md` 5c; design 2b: `max(1, floor(longest_piece_ns * 2 * baud / (half_bits * 10^9)))`.
#[test]
fn the_longest_piece() {
    let longest = |plug: Plug| wire(plug).run(&[(0, "a.uart", &some(40))]).lengths("a.uart")[0];
    assert_eq!(longest(SLOW), 1, "9600 bit/s: one byte needs more than 1 ms, and a piece has at least one");
    assert_eq!(longest(TEN), 10, "115200 bit/s with Modbus's 1.75 ms of silence");
    assert_eq!(longest(PLAIN), 11, "115200 bit/s without a protocol");
    // 10 bytes need 868,055.55 ns
    assert_eq!(longest(Plug { longest_piece_ns: 868_055, ..PLAIN }), 9);
    assert_eq!(longest(Plug { longest_piece_ns: 868_056, ..PLAIN }), 10);
    assert_eq!(longest(Plug { longest_piece_ns: 0, ..PLAIN }), 1);
}

/// `SerialLine::longest_piece_ns`: "On a cable the smaller one of the two ends counts, for both directions." A choice.
#[test]
fn the_smaller_limit_of_both_ends_counts() {
    for plugs in [[TEN, PLAIN], [PLAIN, TEN]] {
        let cable = Wire { plugs, ..wire(PLAIN) };
        let traffic = cable.run(&[(0, "a.uart", &some(25)), (0, "b.uart", &some(25))]);
        assert_eq!((traffic.lengths("a.uart"), traffic.lengths("b.uart")), (vec![10, 10, 5], vec![10, 10, 5]));
    }
}

/// Design 2.3, "for the tests": 25 bytes at 115200 in pieces of 10 over 1 us. In a `Sent` "the times are those at the sender".
/// `Delivery::sent_at`: when the first bit of the first byte started. `Leg::planned`: when the cable expects it to arrive.
#[test]
fn when_the_next_piece_can_arrive() {
    let traffic = wire(TEN).run(&[(0, "a.uart", &some(25))]);
    let arrived = [(869_055, 10, 1000, 0, Some(1_737_111)), (1_737_111, 10, 1000, 10, Some(2_605_166)), (2_171_138, 5, 1000, 20, None)];
    assert_eq!(traffic.arrived_from("a.uart"), arrived);
    let sent = [(868_055, 10, 0, 0, Some(1_736_111)), (1_736_111, 10, 0, 10, Some(2_604_166)), (2_170_138, 5, 0, 20, None)];
    assert_eq!(traffic.sent_by("a.uart"), sent);
    assert_eq!(traffic.rx.iter().map(|(_, d)| d.sent_at.ns()).collect::<Vec<_>>(), [0, 868_055, 1_736_111]);
    for ((_, s), planned) in traffic.tx.iter().zip([869_055, 1_737_111, 2_171_138]) {
        assert_eq!((&s.from, &s.legs), (&port("a.uart"), &vec![Leg::new(port("b.uart"), t(planned))]));
    }
}

/// Design 2.3: "the first byte of a line at 9600 bit/s, offered at time 0, as the receiver gets it over a cable with 1 us of delay".
#[test]
fn the_example_of_the_design() {
    let traffic = wire(SLOW).run(&[(0, "a.uart", b"data")]);
    let run = Run { start: t(1000), half_bits: NonZeroU32::new(20).unwrap(), baud: Baud::new(9600).unwrap() };
    let item = Item::Bytes(Bytes::new(vec![0x64], Some(Timing::new(run, Count::ZERO)), Some(t(2_084_333))));
    let expected = Delivery::new(Count::ZERO, port("a.uart"), port("b.uart"), t(0), vec![item], vec![]);
    assert_eq!(traffic.rx[0], (1_042_666, expected));
}

/// `Bytes::next_by`: "there exactly when more bytes wait behind this piece without a pause". Ten bytes fill a longest piece, which
/// ends at 868,055 ns; only in that instant is it known whether more follow (design section 3, the cable, point 2).
#[test]
fn next_by_only_when_bytes_wait() {
    let ten = some(10);
    assert_eq!(wire(TEN).run(&[(0, "a.uart", &ten)]).sent_by("a.uart"), [(868_055, 10, 0, 0, None)]);
    let then = |at: u64| wire(TEN).run(&[(0, "a.uart", &ten), (at, "a.uart", b"x")]).sent_by("a.uart");
    // Eleven bytes end at 954,861 ns, one byte lasts 86,805 ns
    assert_eq!(then(868_055), [(868_055, 10, 0, 0, Some(1_736_111)), (954_861, 1, 0, 10, None)]);
    assert_eq!(then(868_056), [(868_055, 10, 0, 0, None), (954_861, 1, 868_056, 0, None)]);
    // Nobody knows yet what the other port will do: its bytes are no reason to wait
    let other = wire(TEN).run(&[(0, "a.uart", &ten), (0, "b.uart", &some(20))]);
    assert_eq!(other.sent_by("a.uart"), [(868_055, 10, 0, 0, None)]);
}

// ---- Two directions ------------------------------------------------------------------------------------------------------------------

/// The documentation of `Link`: "When both directions of a cable close a piece in one instant, `n` is given in the order of the names
/// of the sending ports", and "the result does not depend on the order of offers from different ports".
#[test]
fn pieces_of_both_directions_are_numbered_by_name() {
    let (a, b) = ((0, "a.uart", &b"from a"[..]), (0, "b.uart", &b"from b"[..]));
    let traffic = wire(PLAIN).run(&[b, a]);
    let numbers: Vec<(u64, String)> = traffic.tx.iter().map(|(_, s)| (s.n.get(), s.from.to_string())).collect();
    assert_eq!(numbers, [(0, "a.uart".to_string()), (1, "b.uart".to_string())]);
    assert_eq!(traffic, wire(PLAIN).run(&[a, b]));
    // Else in the order of time: `b` closes first here
    let traffic = wire(PLAIN).run(&[(0, "b.uart", b"x"), (1, "a.uart", b"y")]);
    assert_eq!(traffic.tx.iter().map(|(_, s)| (s.n.get(), s.from.port(), s.from.part())).collect::<Vec<_>>(), [(0, "uart", "b"), (1, "uart", "a")]);
}

/// Design section 3, the cable: "one queue of bytes per direction". Traffic of one side changes nothing for the other.
#[test]
fn the_two_directions_do_not_disturb_each_other() {
    let lossy = || wire(TEN).with("loss", share("0.3"));
    let (long, late) = (some(37), some(23));
    let a = [(0, "a.uart", &long[..]), (5_000_000, "a.uart", &late[..])];
    let b = [(400_000, "b.uart", &late[..]), (4_900_000, "b.uart", &long[..])];
    let both = lossy().run(&[a[0], b[0], b[1], a[1]]);
    for (name, alone) in [("a.uart", lossy().run(&a)), ("b.uart", lossy().run(&b))] {
        assert_eq!(both.sent_by(name), alone.sent_by(name));
        assert_eq!(both.arrived_from(name), alone.arrived_from(name));
        assert_eq!(both.lost_from(name), alone.lost_from(name));
    }
}

// ---- Delay and counters -----------------------------------------------------------------------------------------------------------------

/// Design section 3, the cable, point 5: the smallest delay of the link type plus the condition `delay`. Several pieces can be on
/// their way at once. `LinkFacts`: "the shortest time from offer to arrival that the delay alone gives".
#[test]
fn the_delay_moves_every_arrival() {
    let slow = wire(TEN).with("delay", Value::from(100_000_000));
    assert_eq!(slow.make().unwrap().facts(), LinkFacts::new(100_001_000));
    assert_eq!(wire(TEN).make().unwrap().facts(), LinkFacts::new(1000));
    let traffic = slow.run(&[(0, "a.uart", &some(25))]);
    let later = 100_001_000;
    let arrived = [(later + 868_055, 10, later, 0, Some(later + 1_736_111)), (later + 1_736_111, 10, later, 10, Some(later + 2_604_166)), (later + 2_170_138, 5, later, 20, None)];
    assert_eq!(traffic.arrived_from("a.uart"), arrived);
    assert_eq!(traffic.sent_by("a.uart"), wire(TEN).run(&[(0, "a.uart", &some(25))]).sent_by("a.uart"), "the sender sees nothing of it");
}

/// Rule 10.7 and design section 3, the cable, point 6: in bytes; what has not arrived, "also one that still waits for the wire", is in
/// flight; "that is also so for an item that is already drawn as lost".
#[test]
fn the_counters_at_every_stage() {
    let count = |n: u32| Count::from(n);
    for (loss, delivered, lost) in [("0", 1, 0), ("1", 0, 1)] {
        let cable = wire(SLOW).with("loss", share(loss));
        // Bytes at 9600 end at 1,041,666 and 2,083,333 ns and arrive 1000 ns later. The 25 ns are before any of this
        let stages = [(25, 0), (1_041_666, 0), (1_042_665, 0), (1_042_666, 1), (2_084_332, 1), (2_084_333, 2)];
        for (at, arrived) in stages {
            let c = cable.run_until(&[(0, "a.uart", b"ab")], at).counters;
            assert_eq!(c, Counters::new(count(arrived * delivered), count(arrived * lost), count(2 - arrived)).unwrap(), "loss {loss} at {at}");
        }
    }
}

/// `Link::offer`: "An item without bytes is accepted and leaves nothing behind."
#[test]
fn an_offer_without_bytes_leaves_nothing_behind() {
    let traffic = wire(PLAIN).run(&[(5, "a.uart", b"")]);
    assert_eq!((traffic.tx.len(), traffic.rx.len(), traffic.counters), (0, 0, Counters::default()));
    // It does not fill a pause either: three bytes end at 260,416
    let with = wire(PLAIN).run(&[(0, "a.uart", b"abc"), (260_416, "a.uart", b""), (260_417, "a.uart", b"def")]);
    let without = wire(PLAIN).run(&[(0, "a.uart", b"abc"), (260_417, "a.uart", b"def")]);
    assert_eq!((with.tx, with.rx, with.counters), (without.tx, without.rx, without.counters));
}

// ---- Rule 1: loss --------------------------------------------------------------------------------------------------------------------------

/// Which of the first 1000 bytes of a port get lost at 5 %, by rule 1.3, 1.7 and 1.8: seed 1, link `cable`, decision `loss`. Computed
/// with the SHA-256 of Python's own library, not with the code of this project.
const LOST_FROM_A: [usize; 44] = [
    35, 42, 54, 82, 93, 109, 111, 136, 147, 156, 196, 208, 328, 334, 337, 349, 429, 455, 510, 513, 514, 519, 528, 559, 597, 638, 703, 741, 750, 759, 770, 777, 789, 800, 829, 843,
    875, 893, 897, 939, 946, 956, 957, 998,
];
const LOST_FROM_B: [usize; 55] = [
    42, 59, 69, 70, 87, 94, 95, 106, 148, 163, 200, 201, 280, 288, 295, 296, 318, 321, 334, 351, 412, 415, 430, 451, 454, 456, 465, 469, 471, 476, 516, 555, 584, 611, 663, 676,
    680, 713, 719, 740, 760, 774, 852, 866, 898, 903, 908, 938, 954, 957, 969, 973, 981, 985, 998,
];

/// Rule 1, table, with its four numbers, and the three of design section 3; `expected.md` 1d and design section 9: the threshold for
/// 5 %. It runs already, because the arithmetic of rule 1 exists.
#[test]
fn the_numbers_of_rule_1() {
    let seed = Seed::from(1);
    let air = |count, to| seed.for_link("air", "loss", "a.r", count, to).number();
    assert_eq!([air(0, None), air(1, None)], [13_092_691_089_538_144_399, 7_777_106_258_274_551_419]);
    assert_eq!([air(0, Some("c.r")), air(1, Some("c.r"))], [5_034_225_625_077_965_958, 10_403_891_273_322_975_762]);
    let own = |part, draw, count| seed.for_part(part, draw, count).unwrap().number();
    assert_eq!(own("gps", "start_offset", 0), 4_470_327_418_856_133_984);
    assert_eq!([own("robot1/gps", "noise", 0), own("robot1/gps", "noise", 1)], [327_401_321_996_458_404, 2_094_298_707_309_195_568]);
    let five = Share::new(ExactDecimal::parse("0.05").unwrap()).unwrap();
    assert_eq!(five.threshold(), 922_337_203_685_477_580);
    // The two lists below follow from these numbers
    for (from, lost) in [("a.uart", &LOST_FROM_A[..]), ("b.uart", &LOST_FROM_B[..])] {
        let hit: Vec<usize> = (0..1000).filter(|i| seed.for_link("cable", "loss", from, *i as u64, None).hits(five)).collect();
        assert_eq!(hit, lost);
    }
}

/// Rule 1.5, "the count is per byte, not per chunk"; `expected.md` 1c: the same bytes are lost with pieces of 1, 7 and 11 bytes. And rule
/// 1.3: the port that sends is part of the luck.
#[test]
fn the_same_bytes_are_lost_however_they_are_cut() {
    // 7 bytes need 607,638.9 ns
    for (longest_piece_ns, length) in [(1, 1), (607_639, 7), (1_000_000, 11)] {
        let cable = wire(Plug { longest_piece_ns, ..PLAIN }).with("loss", share("0.05"));
        let traffic = cable.run(&[(0, "a.uart", &some(1000)), (0, "b.uart", &some(1000))]);
        assert_eq!(traffic.lengths("a.uart")[0], length);
        assert_eq!(traffic.lost_from("a.uart"), LOST_FROM_A);
        assert_eq!(traffic.lost_from("b.uart"), LOST_FROM_B);
        assert_eq!((traffic.counters.lost.get(), traffic.counters.delivered.get()), (99, 1901));
    }
}

/// Rule 1.4 and 1.5: the count belongs to the sender and goes on over pauses and writes.
#[test]
fn the_count_goes_on_after_a_pause() {
    let data = some(1000);
    let traffic = wire(PLAIN).with("loss", share("0.05")).run(&[(0, "a.uart", &data[..40]), (10_000_000, "a.uart", &data[40..41]), (20_000_000, "a.uart", &data[41..])]);
    assert_eq!(traffic.lost_from("a.uart"), LOST_FROM_A);
}

/// Rule 1.3: seed and name of the link are part of the luck. **Control** for the tests above: another seed or name loses other bytes.
#[test]
fn another_seed_and_another_name_lose_other_bytes() {
    let first_five = |cable: Wire| cable.with("loss", share("0.05")).run(&[(0, "a.uart", &some(1000))]).lost_from("a.uart")[..5].to_vec();
    assert_eq!(first_five(wire(PLAIN)), LOST_FROM_A[..5]);
    assert_eq!(first_five(Wire { seed: 2, ..wire(PLAIN) }), [6, 42, 45, 68, 81]);
    assert_eq!(first_five(Wire { name: "wire", ..wire(PLAIN) }), [25, 45, 50, 61, 76]);
}

/// `expected.md` 1d: "Loss 0: nothing lost; loss 1: all lost, 100,000 draws each". Without the condition nothing is lost.
#[test]
fn loss_0_loses_nothing_and_loss_1_loses_all() {
    let data = some(100_000);
    let counters = |cable: Wire| {
        let c = cable.run(&[(0, "a.uart", &data)]).counters;
        [c.sent, c.delivered, c.lost, c.in_flight].map(Count::get)
    };
    assert_eq!(counters(wire(PLAIN)), [100_000, 100_000, 0, 0]);
    assert_eq!(counters(wire(PLAIN).with("loss", share("0"))), [100_000, 100_000, 0, 0]);
    assert_eq!(counters(wire(PLAIN).with("loss", share("1"))), [100_000, 0, 100_000, 0]);
}

/// Design section 3, the cable, point 4: "a piece with lost bytes arrives as several items, one for each group that is left, all at the
/// arrival time of the piece". Every byte keeps its time (rule 5.6). A `Sent` still holds all bytes. `Bytes::next_by`: "If losses cut a
/// piece into groups, it stands only on the last group that is left."
#[test]
fn what_is_left_of_a_piece_with_losses() {
    // At 30 % seed 1 loses the bytes 1, 8, 12, 15, 22 and 23 of the first 25 from `a.uart`
    let data = some(25);
    let traffic = wire(TEN).with("loss", share("0.3")).run(&[(0, "a.uart", &data)]);
    let groups: Vec<(u64, Vec<u8>, u64, u64)> = traffic
        .rx
        .iter()
        .flat_map(|(at, d)| d.items.iter().map(|item| (*at, bytes(item).data.clone(), bytes(item).timing.unwrap())))
        .map(|(at, data, timing)| (at, data, timing.start.ns(), timing.first.get()))
        .collect();
    let group = |at: u64, first: u8, last: u8| (at, (first..=last).collect::<Vec<u8>>(), 1000, u64::from(first));
    let expected = [
        group(869_055, 0, 0),
        group(869_055, 2, 7),
        group(869_055, 9, 9),
        group(1_737_111, 10, 11),
        group(1_737_111, 13, 14),
        group(1_737_111, 16, 19),
        group(2_171_138, 20, 21),
        group(2_171_138, 24, 24),
    ];
    assert_eq!(groups, expected);
    assert_eq!(traffic.rx.iter().map(|(_, d)| d.lost.clone()).collect::<Vec<_>>(), [vec![1, 8], vec![2, 5], vec![2, 3]]);
    assert_eq!(traffic.tx.iter().map(|(_, s)| bytes(&s.item).data.clone()).collect::<Vec<_>>(), [&data[..10], &data[10..20], &data[20..]]);
    let next_by = |traffic: &Traffic| traffic.arrived_from("a.uart").iter().map(|p| p.4).collect::<Vec<_>>();
    // The same moments as without losses: `when_the_next_piece_can_arrive`
    assert_eq!(next_by(&traffic), [None, None, Some(1_737_111), None, None, Some(2_605_166), None, None]);
    // Pieces of 9 bytes: the last byte of the first piece, 8, is lost. The next piece ends with byte 17, at 1,562,500 ns
    let nine = wire(Plug { longest_piece_ns: 868_055, ..PLAIN }).with("loss", share("0.3")).run(&[(0, "a.uart", &data[..12])]);
    assert_eq!(nine.lengths("a.uart"), [9, 3]);
    assert_eq!(next_by(&nine), [None, Some(1_563_500), None]);
}

/// `Delivery::sent_at`: "when the first bit of the first byte started on the wire, also if that byte was lost". `Delivery::items`:
/// "Empty: all was lost." `next_by_ns`: the piece behind it is announced also then, in the `Sent`.
#[test]
fn a_lost_first_byte_does_not_move_the_piece() {
    // At 30 % seed 1 loses the byte 0 from `b.uart`, and not the byte 1
    let traffic = wire(PLAIN).with("loss", share("0.3")).run(&[(700, "b.uart", b"xy")]);
    let (at, d) = &traffic.rx[0];
    // Two bytes last 173,611 ns
    assert_eq!((*at, d.sent_at, &d.lost), (700 + 173_611 + DELAY, t(700), &vec![0]));
    assert_eq!(traffic.arrived_from("b.uart"), [(700 + 173_611 + DELAY, 1, 700 + DELAY, 1, None)]);

    let traffic = wire(TEN).with("loss", share("1")).run(&[(0, "a.uart", &some(11))]);
    let all: Vec<(u64, u64, usize, Vec<u32>)> = traffic.rx.iter().map(|(at, d)| (*at, d.sent_at.ns(), d.items.len(), d.lost.clone())).collect();
    assert_eq!(all, [(869_055, 0, 0, (0..10).collect()), (955_861, 868_055, 0, vec![0])]);
    assert_eq!(traffic.sent_by("a.uart")[0].4, Some(1_736_111));
}

// ---- What a cable refuses --------------------------------------------------------------------------------------------------------------------

/// `LinkError::NotMyPort`: "the port does not belong to this link".
#[test]
fn a_port_that_is_not_on_the_cable_is_refused() {
    for name in ["c.uart", "a.usb"] {
        let mut link = wire(PLAIN).make().unwrap();
        assert_eq!(link.offer(t(0), &port(name), &Offer::bytes(*b"x")), Err(LinkError::NotMyPort(port(name))));
    }
}

/// `Link::offer`: it "already checks that everything it will say about this item has a time that can be written, so that `decide` cannot
/// fail". That is the arrival, and also `next_by`, which lies a longest piece later.
#[test]
fn what_would_come_after_the_last_moment_is_refused() {
    let last = Time::MAX.ns();
    let offer = |at: u64, n: usize| {
        let mut link = wire(TEN).make().unwrap();
        link.offer(t(at), &port("a.uart"), &Offer::bytes(some(n)))
    };
    // One byte: it arrives exactly at the last moment, and 1 ns after it
    assert_eq!(offer(last - DELAY - 86_805, 1), Ok(()));
    assert_eq!(offer(last - DELAY - 86_804, 1), Err(LinkError::TooLate));
    // Eleven bytes would arrive in time, but the first piece must say that the next one can come until byte 20 ends
    assert_eq!(offer(last - DELAY - 1_736_111, 11), Ok(()));
    assert_eq!(offer(last - DELAY - 1_736_110, 11), Err(LinkError::TooLate));
    // What waits before it counts too: ten bytes, and then one more
    let mut link = wire(PLAIN).make().unwrap();
    let at = t(last - DELAY - 868_055);
    assert_eq!(link.offer(at, &port("a.uart"), &Offer::bytes(some(10))), Ok(()));
    assert_eq!(link.offer(at, &port("a.uart"), &Offer::bytes(*b"x")), Err(LinkError::TooLate));
}

/// A sender that is faster than its cable for so long that the end of the queue has no time any more. The moment is not to blame, so the
/// sentence names the port and how much waits.
#[test]
fn a_queue_without_an_end_names_its_sender() {
    let last = Time::MAX.ns();
    let mut link = wire(PLAIN).make().unwrap();
    // 1000 bytes end just in time. More of them do not
    let at = t(last - DELAY - 90_000_000);
    assert_eq!(link.offer(at, &port("a.uart"), &Offer::bytes(some(1000))), Ok(()));
    let Err(LinkError::AtFault { port: from, why }) = link.offer(at, &port("a.uart"), &Offer::bytes(some(1000))) else { panic!("it was taken") };
    assert!(from == port("a.uart") && why.contains("faster than the cable") && why.contains("1000 bytes wait"), "{why}");
    // The other direction has a queue of its own
    assert_eq!(link.offer(at, &port("b.uart"), &Offer::bytes(*b"x")), Ok(()));
    // Bytes that would come too late on a quiet wire too say nothing about the speed
    assert_eq!(link.offer(at, &port("a.uart"), &Offer::bytes(some(2000))), Err(LinkError::TooLate));
}

/// `mm_links::make`: the error "says what of this link cannot be run"; design section 3, "refused before the first instant, never
/// ignored": the condition `corrupt`, and "two different speeds or line formats on one cable". A share is 0 to 1 (`mm_types::Share`).
/// Of the six conditions of the format this cable knows `delay` and `loss`. Any other one is refused, also one that nobody knows.
#[test]
fn a_cable_that_cannot_be_simulated_is_not_made() {
    let refused = |cable: Wire, what: &str| match cable.make() {
        Ok(_) => panic!("{what} was accepted"),
        Err(sentence) => assert!(!sentence.is_empty(), "{what}"),
    };
    let ends = |a: Plug, b: Plug| Wire { plugs: [a, b], ..wire(PLAIN) };
    refused(ends(PLAIN, SLOW), "two speeds");
    refused(ends(PLAIN, Plug { half_stop_bits: 4, ..PLAIN }), "two numbers of stop bits");
    // Both bytes have 11 bits, but the formats are different
    refused(ends(Plug { parity: Parity::Even, ..PLAIN }, Plug { half_stop_bits: 4, ..PLAIN }), "two formats of one length");
    refused(ends(Plug { parity: Parity::Even, ..PLAIN }, Plug { parity: Parity::Odd, ..PLAIN }), "two parities");
    refused(wire(PLAIN).with("corrupt", share("0.01")), "corrupt");
    refused(wire(PLAIN).with("jitter", Value::from(5_000_000)), "jitter");
    refused(wire(PLAIN).with("rate_limit", share("1000")), "rate_limit");
    refused(wire(PLAIN).with("queue", Value::from(10)), "queue");
    refused(wire(PLAIN).with("no_such_condition", Value::from(1)), "a condition that does not exist");
    refused(wire(PLAIN).with("loss", share("1.5")), "a loss above 1");
    refused(wire(PLAIN).with("loss", Value::from("0.1")), "a loss as text");
    refused(wire(PLAIN).with("delay", Value::try_from(-1_i64).unwrap()), "a negative delay");
    refused(Wire { behaviour: "no-such-link", ..wire(PLAIN) }, "an unknown behaviour");
    // The control: without the mistake each of these is made
    assert!(ends(PLAIN, PLAIN).make().is_ok());
    assert!(wire(PLAIN).with("loss", share("0.1")).with("delay", Value::from(1)).make().is_ok());
}
