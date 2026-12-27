//! 1000 random cables and their traffic, against a second reading of rules 1 and 5 that thinks in whole runs of bytes and
//! not in queues. The cable is called by the six steps in the documentation of `Link`.

use mm_contract::*;
use mm_types::{Count, ExactDecimal, LONGEST_RUN, Seed, Share, Time};
use std::collections::BTreeMap;

/// Numbers that look random and are the same in every run of the test (SplitMix64).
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
}

fn t(ns: u64) -> Time {
    Time::new(ns).unwrap()
}
fn port(name: &str) -> PortName {
    PortName::try_from(name.to_string()).unwrap()
}
fn data(item: &Item) -> &Bytes {
    let Item::Bytes(bytes) = item else { panic!("a serial cable carries bytes") };
    bytes
}

const PORTS: [&str; 2] = ["a.uart", "b.uart"];

struct Cable {
    baud: u64,
    half_stop_bits: u8,
    limits: [u32; 2],
    delay: u32,
    loss: &'static str,
    seed: u64,
}

impl Cable {
    fn half_bits(&self) -> u64 {
        18 + u64::from(self.half_stop_bits)
    }
    /// When byte `n` of a run from `start` on begins (rules 5.1 and 5.2).
    fn byte(&self, start: u64, n: u64) -> u64 {
        start + u64::try_from(u128::from(n) * u128::from(self.half_bits()) * 1_000_000_000 / (2 * u128::from(self.baud))).unwrap()
    }
    /// Rule 5.5: the smaller limit counts, in whole bytes, and at least one.
    fn longest(&self) -> u64 {
        let limit = u64::from(self.limits[0].min(self.limits[1]));
        (limit * 2 * self.baud / (self.half_bits() * 1_000_000_000)).max(1)
    }
    fn make(&self) -> Box<dyn Link> {
        let mut spec = LinkSpec::new("cable", "core/serial-cable", "serial-wire", Count::from(1000), PORTS.map(port).to_vec());
        spec.conditions.insert("delay".into(), Value::from(self.delay));
        spec.conditions.insert("loss".into(), Value::from(ExactDecimal::parse(self.loss).unwrap()));
        let end = |(name, limit): (&str, u32)| {
            let line = SerialLine::new(self.baud, 8, Parity::None, self.half_stop_bits, Count::from(limit)).unwrap();
            (port(name), PortSpec::new("uart", true, Some(Line::Serial(line))))
        };
        let ends: Vec<_> = PORTS.into_iter().zip(self.limits).map(end).collect();
        mm_links::make(&spec, &ends, &Seed::from(self.seed)).unwrap()
    }
}

/// One write: the moment, 0 or 1 for the port, the bytes.
type Write = (u64, usize, Vec<u8>);

/// A piece as the rules want it.
#[derive(Debug, PartialEq)]
struct Piece {
    closed: u64,
    arrives: u64,
    run: u64,
    first: u64,
    data: Vec<u8>,
    next_by: Option<u64>,
    lost: Vec<u32>,
}

/// All pieces of one port. Bytes that follow each other without a pause are one run, whatever writes they came from. A run is
/// cut into pieces of the longest length, and the last one is what is left.
fn pieces(cable: &Cable, from: usize, writes: &[Write]) -> Vec<Piece> {
    let mut runs: Vec<(u64, Vec<u8>)> = vec![];
    for (at, _, bytes) in writes.iter().filter(|w| w.1 == from && !w.2.is_empty()) {
        match runs.last_mut() {
            Some((start, run)) if *at <= cable.byte(*start, run.len() as u64) => run.extend(bytes),
            _ => runs.push((*at, bytes.clone())),
        }
    }
    let (longest, share, seed) = (cable.longest(), Share::new(ExactDecimal::parse(cable.loss).unwrap()).unwrap(), Seed::from(cable.seed));
    let (mut pieces, mut count) = (vec![], 0);
    for (run, bytes) in runs {
        for (i, chunk) in bytes.chunks(longest as usize).enumerate() {
            let first = i as u64 * longest;
            let end = first + chunk.len() as u64;
            let closed = cable.byte(run, end);
            let lost = (0..chunk.len() as u32).filter(|j| seed.for_link("cable", "loss", PORTS[from], count + u64::from(*j), None).hits(share)).collect();
            count += chunk.len() as u64;
            let next_by = (end < bytes.len() as u64).then(|| cable.byte(run, end + longest));
            pieces.push(Piece { closed, arrives: closed + 1000 + u64::from(cable.delay), run, first, data: chunk.to_vec(), next_by, lost });
        }
    }
    pieces
}

type Traffic = (Vec<(u64, Sent)>, Vec<(u64, Delivery)>);

/// Plays the engine. The counters are looked at after every instant.
fn play(cable: &Cable, writes: &[Write], expected: &[Vec<Piece>; 2]) -> Traffic {
    let mut link = cable.make();
    let (mut tx, mut rx, mut left) = (vec![], vec![], writes);
    while let Some(now) = link.next().map(Time::ns).into_iter().chain(left.first().map(|w| w.0)).min() {
        let mut out = vec![];
        let mut decides = link.next() == Some(t(now));
        if decides {
            link.deliver(t(now), &mut out);
            rx.extend(out.into_iter().map(|d| (now, d)));
        }
        while let Some((_, from, bytes)) = left.first().filter(|w| w.0 == now) {
            link.offer(t(now), &port(PORTS[*from]), &Offer::bytes(bytes.clone())).unwrap();
            (left, decides) = (&left[1..], true);
        }
        let mut out = vec![];
        if decides {
            link.decide(t(now), &mut out);
            tx.extend(out.into_iter().map(|s| (now, s)));
        }
        let all: u64 = writes.iter().filter(|w| w.0 <= now).map(|w| w.2.len() as u64).sum();
        let arrived = || expected.iter().flatten().filter(|p| p.arrives <= now);
        let lost: u64 = arrived().map(|p| p.lost.len() as u64).sum();
        let delivered = arrived().map(|p| p.data.len() as u64).sum::<u64>() - lost;
        let c = link.counters();
        assert_eq!((c.sent.get(), c.delivered.get(), c.lost.get(), c.in_flight.get()), (all, delivered, lost, all - delivered - lost), "at {now}");
        assert!(link.next().is_none_or(|next| next.ns() > now));
    }
    (tx, rx)
}

#[test]
fn a_thousand_random_cables() {
    let (mut at_the_end, mut while_leaving, mut gone, mut parts) = (0, 0, 0, 0);
    for seed in 0..1000 {
        let mut n = Numbers(seed);
        let pick = |n: &mut Numbers, list: &[u32]| list[n.below(list.len() as u64) as usize];
        let cable = Cable {
            baud: pick(&mut n, &[9600, 115_200, 400_000, 3_000_000]).into(),
            half_stop_bits: 2 + n.below(3) as u8,
            limits: [0, 1].map(|_| pick(&mut n, &[1000, 30_000, 100_000, 875_000, 1_000_000])),
            delay: pick(&mut n, &[0, 1, 77_777, 5_000_000]),
            loss: ["0", "0.1", "0.5", "1"][n.below(4) as usize],
            seed,
        };
        // Each port writes on its own: now and then exactly when its last byte ends, 1 ns before or after it, or far from it
        let mut writes: Vec<Write> = vec![];
        for from in [0, 1] {
            let (mut at, mut run, mut in_run) = (n.below(50_000), 0, 0);
            for _ in 0..n.below(12) {
                let bytes: Vec<u8> = (0..n.below(if n.0 % 2 == 0 { 5 } else { 60 })).map(|_| n.next() as u8).collect();
                if in_run == 0 || at > cable.byte(run, in_run) {
                    (run, in_run) = (at, 0);
                }
                in_run += bytes.len() as u64;
                writes.push((at, from, bytes));
                let end = cable.byte(run, in_run);
                at = match n.below(5) {
                    0 => end,
                    1 => at.max(end.saturating_sub(1)),
                    2 => end + 1,
                    3 => at + n.below(end - at + 1),
                    _ => end + n.below(2_000_000),
                };
                at_the_end += u32::from(at == end && in_run > 0);
                while_leaving += u32::from(at < end);
            }
        }
        writes.sort_by_key(|w| w.0);
        let expected = [0, 1].map(|from| pieces(&cable, from, &writes));
        let (tx, rx) = play(&cable, &writes, &expected);

        // The numbers: by the moment of closing, then by the name of the sender
        let mut order: Vec<(u64, usize, &Piece)> = [0, 1].into_iter().flat_map(|from| expected[from].iter().map(move |p| (p.closed, from, p))).collect();
        order.sort_by_key(|(at, from, _)| (*at, *from));
        assert_eq!((tx.len(), rx.len()), (order.len(), order.len()), "seed {seed}");
        let rx: BTreeMap<u64, &(u64, Delivery)> = rx.iter().map(|d| (d.1.n.get(), d)).collect();
        for (i, (closed, from, p)) in order.into_iter().enumerate() {
            let (me, other) = (port(PORTS[from]), port(PORTS[1 - from]));
            let (at, s) = &tx[i];
            let (b, timing) = (data(&s.item), data(&s.item).timing.unwrap());
            assert_eq!((*at, s.n.get(), &s.from, &b.data), (closed, i as u64, &me, &p.data), "seed {seed}");
            assert_eq!((timing.start.ns(), timing.first.get(), b.next_by.map(Time::ns)), (p.run, p.first, p.next_by), "seed {seed}");
            assert_eq!(s.legs, [Leg::new(other.clone(), t(p.arrives))]);

            let way = p.arrives - p.closed;
            let (at, d) = rx[&(i as u64)];
            assert_eq!((*at, &d.from, &d.to, d.sent_at.ns(), &d.lost), (p.arrives, &me, &other, cable.byte(p.run, p.first), &p.lost), "seed {seed}");
            // Every byte that is left has its own time, and stands in one item with the byte before it if that is left too
            let mut left = vec![];
            for item in &d.items {
                let (b, timing) = (data(item), data(item).timing.unwrap());
                assert_eq!(timing.start.ns(), p.run + way);
                left.push((0..b.data.len()).map(|j| (timing.first.get() + j as u64, b.data[j])).collect::<Vec<_>>());
            }
            let kept: Vec<(u64, u8)> = (0u32..).zip(&p.data).filter(|(j, _)| !p.lost.contains(j)).map(|(j, byte)| (p.first + u64::from(j), *byte)).collect();
            let expected: Vec<Vec<(u64, u8)>> = kept.chunk_by(|a, b| a.0 + 1 == b.0).map(<[_]>::to_vec).collect();
            assert_eq!(left, expected, "seed {seed}");
            let announced: Vec<Option<u64>> = d.items.iter().map(|item| data(item).next_by.map(Time::ns)).collect();
            let mut only_last = vec![None; announced.len()];
            if let Some(last) = only_last.last_mut() {
                *last = p.next_by.map(|at| at + way);
            }
            assert_eq!(announced, only_last, "seed {seed}");
            gone += u32::from(d.items.is_empty());
            parts += u32::from(d.items.len() > 1);
        }
    }
    let seen = [at_the_end, while_leaving, gone, parts];
    assert!(seen.iter().all(|n| *n > 500), "{seen:?}");
}

/// No byte could arrive in any run. The longest run itself is still a delay.
#[test]
fn a_delay_longer_than_the_longest_run_is_refused() {
    let make = |delay: u64| {
        let mut spec = LinkSpec::new("cable", "core/serial-cable", "serial-wire", Count::new(delay).unwrap(), PORTS.map(port).to_vec());
        spec.conditions.insert("delay".into(), Value::from(0));
        let line = SerialLine::new(9600, 8, Parity::None, 2, Count::from(1_000_000)).unwrap();
        let ends = PORTS.map(|name| (port(name), PortSpec::new("uart", true, Some(Line::Serial(line.clone())))));
        mm_links::make(&spec, &ends, &Seed::from(1)).map(|_| ())
    };
    assert_eq!(make(LONGEST_RUN.ns()), Ok(()));
    assert!(make(LONGEST_RUN.ns() + 1).unwrap_err().contains("longer than the longest run"));
}

/// Two ends with the limits 875 us and 1 ms, 115200 baud: 10 bytes and not 11, in both directions. The second write comes while
/// the first still leaves, the third exactly at the end of the last byte, the fourth 1 ns after it.
#[test]
fn writes_and_pieces_by_hand() {
    let cable = Cable { baud: 115_200, half_stop_bits: 2, limits: [875_000, 1_000_000], delay: 0, loss: "0", seed: 1 };
    // 12 bytes end at 1,041,666 ns, 18 bytes at 1,562,500, 21 bytes at 1,822,916
    let writes = |from| vec![(0, from, vec![1; 12]), (500_000, from, vec![2; 6]), (1_562_500, from, vec![3; 3]), (1_822_917, from, vec![4])];
    for from in [0, 1] {
        let writes = writes(from);
        let expected = [0, 1].map(|p| pieces(&cable, p, &writes));
        let (tx, _) = play(&cable, &writes, &expected);
        let seen: Vec<_> = tx.iter().map(|(at, s)| (*at, data(&s.item).data.len(), data(&s.item).timing.unwrap().start.ns(), data(&s.item).next_by.map(Time::ns))).collect();
        assert_eq!(seen, [(868_055, 10, 0, Some(1_736_111)), (1_736_111, 10, 0, Some(2_604_166)), (1_822_916, 1, 0, None), (1_909_722, 1, 1_822_917, None)]);
    }
}
