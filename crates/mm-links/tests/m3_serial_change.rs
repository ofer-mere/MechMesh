//! Rule tests of a serial cable that changes during a run: rules 1, 2, 5 and 10, and the documentation of `Link::change`. What a cable does without
//! changes is tested in `cable.rs`.
//!
//! 115,200 bit/s with 10 bits for a byte: byte k of a row that begins at 0 starts at floor(k * 86,805.55..). Pieces are 10 bytes long, so the first
//! three end at 868,055, 1,736,111 and 2,604,166, and arrive 1,000 later. In the long rows byte k has the value k.

mod m3_kit;
use m3_kit as kit;

use kit::*;
use mm_contract::*;
use mm_types::{Baud, ExactDecimal, Seed, Share, Time, serial::Run};

const S: u64 = 1_000_000_000;
const MS: u64 = 1_000_000;

fn cable(make: Make) -> Plan {
    let line = SerialLine::new(115_200, 8, Parity::None, 2, count(875_000)).unwrap();
    let ends: Vec<_> = ["a.uart", "b.uart"].map(|name| (port(name), PortSpec::new("uart", true, Some(Line::Serial(line.clone()))))).to_vec();
    let spec = LinkSpec::new("cable", "core/serial-cable", "serial-wire", count(1000), ends.iter().map(|(name, _)| name.clone()).collect());
    Plan { make, spec, ends, seed: 1 }
}
fn row(n: u8) -> Offer {
    Offer::bytes((0..n).collect::<Vec<_>>())
}
/// All bytes that reached a port.
fn got(said: &Traffic, name: &str) -> Vec<u8> {
    let items = said.rx.iter().filter(|(_, d)| d.to == port(name)).flat_map(|(_, d)| &d.items);
    items.flat_map(|item| if let Item::Bytes(b) = item { b.data.clone() } else { panic!("a serial cable carries bytes") }).collect()
}
/// Every byte has a `tx` and an `rx`, also a lost one, and nothing is dropped.
fn nothing_is_dropped(said: &Traffic) {
    let sent: usize = said.tx.iter().map(|(_, s)| if let Item::Bytes(b) = &s.item { b.data.len() } else { 0 }).sum();
    let lost: usize = said.rx.iter().map(|(_, d)| d.lost.len()).sum();
    assert_eq!((said.only(&["drop"]).len(), sent as u64, lost as u64), (0, said.counters.sent.get(), said.counters.lost.get()));
}

fn what_can_change(make: Make) {
    let plan = cable(make);
    takes_the_common_changes(&plan, "a.uart");
    let set = |key: &str, value: Value, from: Option<Sender>| plan.takes(&LinkChange::Set { key: key.into(), value, from });
    assert!(set("delay", whole(0), None) && set("delay", whole(5), Some(Sender::Port(port("a.uart")))) && !set("delay", whole(-1), None));
    assert!(set("loss", share("0"), None) && set("loss", share("1"), None) && !set("loss", share("1.01"), None) && !set("loss", Value::Switch(true), None));
    assert!(!set("loss", share("0.5"), Some(Sender::Side("left".into()))));
}

/// Rule 2: at a cut "what has not arrived is lost, including the rest of a chunk", and after a repair "nothing comes back, new items pass", where a
/// byte counts as offered when its first bit starts. 100 bytes from 0 on, cut at 1.738 ms (20 have arrived, at 1,737,111), repaired at 4 ms: byte 46
/// started at 3,993,055 and is lost, byte 47 starts at 4,079,861. A cable that throws the whole write away delivers 20; one that holds the bytes back
/// delivers all.
fn a_cut_inside_a_row_of_bytes(make: Make) {
    let said = cable(make).run(&[offer(0, "a.uart", row(100)), cut(1_738_000), look(2 * MS, &["up"]), restore(4 * MS), look(S, &["up"])], S);
    assert_eq!(got(&said, "b.uart"), (0..20).chain(47..100).collect::<Vec<u8>>());
    assert_eq!((said.end(), said.only(&["shows"])), ((73, 27, 0), vec!["2000000 shows up=false", "1000000000 shows up=true"]));
    nothing_is_dropped(&said);
}

/// A cut has both directions, and it loses what would arrive in its own instant (step 1 comes before step 2): one byte of `b` arrives at 87,805.
fn a_cut_in_the_instant_of_an_arrival(make: Make) {
    for (at, arrived) in [(87_805, 0), (87_806, 1)] {
        let said = cable(make).run(&[offer(0, "b.uart", row(1)), cut(at), offer(MS, "b.uart", row(5)), restore(2 * MS)], S);
        assert_eq!((got(&said, "a.uart").len(), said.end()), (arrived, (arrived as u64, 6 - arrived as u64, 0)));
        nothing_is_dropped(&said);
    }
}

/// Rule 2, point 1: "for loss a byte counts as offered when its first bit starts on the wire". Loss 100 % from 2 ms (byte 23 started at 1,996,527) to
/// 3 ms (byte 34 at 2,951,388): bytes 24 to 34 are lost. With the value at the moment of the write none is lost; with the value at the end of a piece
/// bytes 20 to 29 are.
fn the_loss_changes_inside_a_row(make: Make) {
    let said = cable(make).run(&[offer(0, "a.uart", row(100)), set(2 * MS, "loss", share("1")), set(3 * MS, "loss", share("0"))], S);
    assert_eq!(got(&said, "b.uart"), (0..24).chain(35..100).collect::<Vec<u8>>());
    assert_eq!(said.end(), (89, 11, 0));
}

/// Rule 1, points 4 and 5: the count is per byte, and it goes up also when loss is 0 % and when the cable is cut. One byte each ms, loss one half from
/// 5 ms on, cut from 9.5 to 12.5 ms.
fn luck_counts_every_byte(make: Make) {
    let half = Share::new(ExactDecimal::parse("0.5").unwrap()).unwrap();
    for seed in 1..=3 {
        let mut list: Vec<_> = (0..40).map(|k| offer(u64::from(k) * MS, "a.uart", Offer::bytes([k]))).collect();
        list.extend([set(5 * MS, "loss", share("0.5")), cut(9 * MS + MS / 2), restore(12 * MS + MS / 2)]);
        let said = Plan { seed, ..cable(make) }.run(&list, S);
        let lost = |k: &u8| (*k >= 5 && Seed::from(seed).for_link("cable", "loss", "a.uart", (*k).into(), None).hits(half)) || (10..13).contains(k);
        assert_eq!(got(&said, "b.uart"), (0..40).filter(|k| !lost(k)).collect::<Vec<u8>>());
    }
}

/// The test of rule 2 with the wire's own times: one byte at 0.95 s with 100 ms of delay, one at 1.00 s, when the delay becomes 10 ms. Both arrive at
/// 0.95 s + 86,805 + 1,000 + 100 ms = 1,050,087,805, in their order. In place of the change: a loss of 100 % loses only the second byte, a cut both.
fn the_delay_changes(make: Make) {
    let run = |what| cable(make).run(&[set(0, "delay", whole(100 * MS as i64)), offer(950 * MS, "a.uart", Offer::bytes([1])), what, offer(S, "a.uart", Offer::bytes([2]))], 2 * S);
    let said = run(set(S, "delay", whole(10 * MS as i64)));
    let at: Vec<_> = said.rx.iter().map(|(at, _)| *at).collect();
    assert!((at.first(), at.last()) == (Some(&1_050_087_805), Some(&1_050_087_805)), "{at:?}");
    assert_eq!(got(&said, "b.uart"), [1, 2]);
    assert_eq!(got(&run(set(S, "loss", share("1"))), "b.uart"), [1]);
    assert_eq!(got(&run(cut(S)), "b.uart"), [0; 0]);
}

/// `Link::change`, what a port has on the wire when it loses its power: a piece whose last bit left before `t` arrives as usual, "what was being sent at
/// `t` breaks off, also if its last bit leaves exactly at `t`: no byte of the piece", and what waited is lost. 25 bytes, pieces of 10: the first
/// one ends at 868,055. All 25 get their `tx` and `rx`.
fn the_sender_loses_its_power(make: Make) {
    for (at, arrived) in [(868_054, 0), (868_055, 0), (868_056, 10), (1_700_000, 10), (1_736_112, 20)] {
        let list = [offer(0, "a.uart", row(25)), power(at, "a.uart", false), power(S / 2, "a.uart", true), offer(S / 2, "a.uart", Offer::bytes([99]))];
        let said = cable(make).run(&list, S);
        assert_eq!(got(&said, "b.uart"), (0..arrived).chain([99]).collect::<Vec<u8>>(), "power lost at {at}");
        assert_eq!(said.end(), (u64::from(arrived) + 1, 25 - u64::from(arrived), 0));
        nothing_is_dropped(&said);
    }
}

/// A port gets a byte only if it had power without a break from the moment before its first bit reached it until it arrived. One byte of 0: its first
/// bit is at `b` at 1,000, and it arrives at 87,805. Power at 999 takes it; at 1,000, the very moment of the first bit, it is too late.
fn the_receiver_gets_its_power(make: Make) {
    for (at, arrived) in [(999, 1), (1000, 0), (87_804, 0), (87_805, 0)] {
        let said = cable(make).run(&[offer(0, "a.uart", row(1)), power(at, "b.uart", false), power(at, "b.uart", true)], S);
        assert_eq!((got(&said, "b.uart").len(), said.end()), (arrived, (arrived as u64, 1 - arrived as u64, 0)));
        nothing_is_dropped(&said);
    }
    let said = cable(make).run(&[power(0, "b.uart", false), offer(0, "a.uart", row(3)), offer(0, "b.uart", row(4))], S);
    assert_eq!(got(&said, "b.uart").len(), 0);
}

/// Byte by byte: bytes whose first bit came before the power are lost, and the later ones of the same piece arrive. Byte k is at `b` from
/// floor(k * 86,805.55..) + 1,000 on: byte 3 from 261,416, byte 4 from 348,222, byte 11 from 955,861, byte 12 from 1,042,666. The first piece arrives at
/// 869,055, in one `rx` with its lost bytes.
fn a_restart_inside_a_piece(make: Make) {
    for (off, on, first) in [(300_000, 300_000, 4), (100_000, 300_000, 4), (261_415, 261_415, 3), (261_416, 261_416, 4), (868_000, 868_000, 10)] {
        let said = cable(make).run(&[offer(0, "a.uart", row(10)), power(off, "b.uart", false), power(on, "b.uart", true)], S);
        assert_eq!(got(&said, "b.uart"), (first..10).collect::<Vec<u8>>(), "without power from {off} to {on}");
        assert_eq!((said.rx.len(), said.rx[0].0, &said.rx[0].1.lost), (1, 869_055, &(0..u32::from(first)).collect()));
        assert_eq!(said.end(), (10 - u64::from(first), u64::from(first), 0));
        nothing_is_dropped(&said);
    }
    // In the second of three pieces. The first one has arrived long ago
    let said = cable(make).run(&[offer(0, "a.uart", row(25)), power(MS, "b.uart", false), power(MS, "b.uart", true)], S);
    assert_eq!((got(&said, "b.uart"), said.end()), ((0..10).chain(12..25).collect::<Vec<u8>>(), (23, 2, 0)));
}

/// "Reached it", not "was sent". With 5 ms of delay the three bytes of 0 are at `b` from 5,001,000, 5,087,805 and 5,174,611 on, and the piece, which ends
/// at 260,416, arrives at 5,261,416.
fn a_restart_while_the_bytes_are_far_away(make: Make) {
    for (off, on, arrive) in
        [(MS, 2 * MS, 0..3), (0, 2 * MS, 0..3), (MS, 5_000_999, 0..3), (MS, 5_001_000, 1..3), (5_100_000, 5_100_000, 2..3), (5_200_000, 5_200_000, 3..3), (5_261_416, 6 * MS, 3..3)]
    {
        let said = cable(make).run(&[set(0, "delay", whole(5 * MS as i64)), offer(0, "a.uart", row(3)), power(off, "b.uart", false), power(on, "b.uart", true)], S);
        assert_eq!(got(&said, "b.uart"), arrive.collect::<Vec<u8>>(), "without power from {off} to {on}");
        assert_eq!(said.rx[0].0, 5_261_416);
        nothing_is_dropped(&said);
    }
}

/// "What is on its way to a port when its plug is pulled is lost there, also if the plug is back in time." The plug is out from 300,000 to 400,000: bytes 0
/// to 3 were on their way, byte 4 starts at 347,222, when nobody is there, and byte 5 at 434,027.
fn the_plug_of_the_receiver_is_back_in_time(make: Make) {
    let said = cable(make).run(&[offer(0, "a.uart", row(10)), plug(300_000, "b.uart", false), plug(400_000, "b.uart", true)], S);
    assert_eq!((got(&said, "b.uart"), said.end()), ((5..10).collect::<Vec<u8>>(), (5, 5, 0)));
    let list = [set(0, "delay", whole(5 * MS as i64)), offer(0, "a.uart", row(3)), plug(MS, "b.uart", false), plug(2 * MS, "b.uart", true)];
    assert_eq!(cable(make).run(&list, S).end(), (0, 3, 0));
}

/// "The plug of the receiver must be in without a break from the sending to the arrival", byte by byte. With 5 ms of delay the plug is back long before the
/// first bit of any byte is there. Out from 300,000 to 400,000: bytes 0 to 3 were on their way, and byte 4 is sent at 347,222, while the plug is out. Byte 5
/// is sent at 434,027, and it arrives.
fn bytes_are_sent_while_the_plug_is_out(make: Make) {
    let list = [set(0, "delay", whole(5 * MS as i64)), offer(0, "a.uart", row(10)), plug(300_000, "b.uart", false), plug(400_000, "b.uart", true)];
    let said = cable(make).run(&list, S);
    assert_eq!((got(&said, "b.uart"), said.end()), ((5..10).collect::<Vec<u8>>(), (5, 5, 0)));
    nothing_is_dropped(&said);
}

/// "What a port whose plug is out offers counts as sent and lost; bytes on a serial cable as a `tx` and an `rx` in which all are lost." The other end
/// loses what it sends too, because nobody is there.
fn a_plug_is_out(make: Make) {
    let said =
        cable(make).run(&[plug(0, "a.uart", false), offer(MS, "a.uart", row(3)), offer(MS, "b.uart", row(4)), plug(2 * MS, "a.uart", true), offer(2 * MS, "a.uart", row(2))], S);
    assert_eq!((got(&said, "a.uart").len(), got(&said, "b.uart"), said.end()), (0, vec![0, 1], (2, 7, 0)));
    nothing_is_dropped(&said);
}

/// "The same state twice changes nothing."
fn the_same_state_twice(make: Make) {
    let plan = cable(make);
    let once = [offer(0, "a.uart", row(100)), cut(1_738_000), restore(4 * MS), plug(6 * MS, "b.uart", false), plug(7 * MS, "b.uart", true)];
    let twice: Vec<_> = once.iter().flat_map(|what| if matches!(what.1, Do::Change(_)) { vec![what.clone(), (what.0 + 5, what.1.clone())] } else { vec![what.clone()] }).collect();
    assert_eq!(got(&plan.run(&once, S), "b.uart"), got(&plan.run(&twice, S), "b.uart"));
    let not_new = [offer(0, "a.uart", row(100)), restore(MS), plug(MS, "b.uart", true), power(MS, "a.uart", true)];
    assert_eq!(got(&plan.run(&not_new, S), "b.uart").len(), 100);
}

checks![
    what_can_change,
    a_cut_inside_a_row_of_bytes,
    a_cut_in_the_instant_of_an_arrival,
    the_loss_changes_inside_a_row,
    luck_counts_every_byte,
    the_delay_changes,
    the_sender_loses_its_power,
    the_receiver_gets_its_power,
    a_restart_inside_a_piece,
    a_restart_while_the_bytes_are_far_away,
    the_plug_of_the_receiver_is_back_in_time,
    bytes_are_sent_while_the_plug_is_out,
    a_plug_is_out,
    the_same_state_twice,
];

// ---- A small cable of our own, right and wrong -----------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    DeadCut,
    CutThrowsTheWriteAway,
    CutHoldsBack,
    CutAfterDeliver,
    LossOfTheWrite,
    LossOfThePiece,
    CountsOnlyDraws,
    Overtakes,
    DelayOfNow,
    HalfAPieceArrives,
    PowerAtOnce,
    PowerAtTheArrival,
    PowerWhenItWasSent,
    PowerForTheWholePiece,
    PlugBackInTime,
    PlugOnlyAtTheArrival,
    HearsWithoutPlug,
    CutTwice,
    TakesAnyChange,
}

struct End {
    name: PortName,
    plugged: bool,
    power: Option<u64>,
    /// When it lost its power last
    died: Option<u64>,
    /// The bytes with the moment at which each starts and the loss at the write
    waiting: Vec<(u8, u64, Share, bool)>,
    run: u64,
    first: u64,
    count: u64,
    going: Vec<Piece>,
}

/// On its way: when it arrives, what arrives, and when each of its bytes started at the sender. It ended at `ends`.
struct Piece {
    arrives: u64,
    ends: u64,
    starts: Vec<u64>,
    what: Delivery,
}

struct Cable {
    wrong: Wrong,
    ends: Vec<End>,
    seed: Seed,
    delay: u64,
    /// Since when which share holds
    loss: Vec<(u64, Share)>,
    cut: bool,
    pieces: u64,
    offered: u64,
    delivered: u64,
    lost: u64,
}

fn byte(run: u64, k: u64) -> u64 {
    Run { start: t(run), half_bits: 20.try_into().unwrap(), baud: Baud::new(115_200).unwrap() }.byte(k).unwrap().ns()
}

fn wrong_cable(wrong: Wrong, ends: &[(PortName, PortSpec)], seed: &Seed) -> Made {
    let end = |(name, _): &(PortName, PortSpec)| End { name: name.clone(), plugged: true, power: Some(0), died: None, waiting: vec![], run: 0, first: 0, count: 0, going: vec![] };
    let loss = vec![(0, Share::NONE)];
    Ok(Box::new(Cable { wrong, ends: ends.iter().map(end).collect(), seed: seed.clone(), delay: 0, loss, cut: false, pieces: 0, offered: 0, delivered: 0, lost: 0 }))
}

impl Cable {
    fn is(&self, name: &PortName) -> Option<usize> {
        self.ends.iter().position(|e| e.name == *name)
    }
    fn whole(&self) -> bool {
        !self.cut && self.ends.iter().all(|e| e.plugged || self.wrong == Wrong::HearsWithoutPlug)
    }
    /// Everything that is on its way, and every byte that has started, is lost.
    fn lose(&mut self, now: u64) {
        for end in &mut self.ends {
            for piece in &mut end.going {
                if piece.arrives >= now + u64::from(self.wrong == Wrong::CutAfterDeliver) {
                    lose_all(&mut piece.what);
                }
            }
            let (all, none) = (self.wrong == Wrong::CutThrowsTheWriteAway, self.wrong == Wrong::CutHoldsBack);
            end.waiting.iter_mut().filter(|w| !none && (all || w.1 < now)).for_each(|w| w.3 = true);
        }
    }
    fn closes(&self, i: usize) -> Option<u64> {
        let end = &self.ends[i];
        (!end.waiting.is_empty()).then(|| byte(end.run, end.first + end.waiting.len().min(10) as u64))
    }
}

fn lose_all(d: &mut Delivery) {
    lose_those(d, |_| true);
}
/// Loses the bytes at the places that `gone` names, beside those that are lost already.
fn lose_those(d: &mut Delivery, gone: impl Fn(usize) -> bool) {
    let mut left = d.items.iter().flat_map(|item| if let Item::Bytes(b) = item { b.data.clone() } else { vec![] }).collect::<Vec<_>>().into_iter();
    let n = left.len() + d.lost.len();
    let (mut items, mut lost, mut group) = (vec![], vec![], vec![]);
    for k in 0..n {
        let byte = if d.lost.contains(&(k as u32)) { None } else { left.next() };
        match byte.filter(|_| !gone(k)) {
            Some(byte) => group.push(byte),
            None => {
                lost.push(k as u32);
                items.extend((!group.is_empty()).then(|| Item::Bytes(Bytes::new(std::mem::take(&mut group), None, None))));
            }
        }
    }
    items.extend((!group.is_empty()).then(|| Item::Bytes(Bytes::new(group, None, None))));
    (d.items, d.lost) = (items, lost);
}

impl Link for Cable {
    fn facts(&self) -> LinkFacts {
        LinkFacts::new(1000)
    }
    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        let i = self.is(from).ok_or_else(|| LinkError::NotMyPort(from.clone()))?;
        let Offer::Bytes(bytes) = item else { return Err(LinkError::AtFault { port: from.clone(), why: "sent no bytes".into() }) };
        let share = self.loss.last().unwrap().1;
        let end = &mut self.ends[i];
        if end.waiting.is_empty() {
            (end.run, end.first) = (at.ns(), 0);
        }
        for b in &bytes.data {
            let starts = byte(end.run, end.first + end.waiting.len() as u64);
            end.waiting.push((*b, starts, share, false));
        }
        self.offered += bytes.data.len() as u64;
        Ok(())
    }
    fn decide(&mut self, t: Time, out: &mut Vec<Sent>) {
        let now = t.ns();
        for i in 0..2 {
            if self.closes(i) != Some(now) {
                continue;
            }
            if self.wrong == Wrong::CutHoldsBack && self.cut {
                // Starts the row again a little later
                let end = &mut self.ends[i];
                (end.run, end.first) = (now, 0);
                continue;
            }
            let (whole, to) = (self.whole() || self.wrong == Wrong::DeadCut, self.ends[1 - i].name.clone());
            let share_at = |at: u64| self.loss.iter().rev().find(|(since, _)| *since <= at).unwrap().1;
            let end = &mut self.ends[i];
            let bytes: Vec<_> = end.waiting.drain(..end.waiting.len().min(10)).collect();
            let sent_at = byte(end.run, end.first);
            end.first += bytes.len() as u64;
            let (mut items, mut lost, mut group) = (vec![], vec![], vec![]);
            for (k, (b, starts, old, gone)) in bytes.iter().enumerate() {
                let share = match self.wrong {
                    Wrong::LossOfTheWrite => *old,
                    Wrong::LossOfThePiece => share_at(now),
                    _ => share_at(*starts),
                };
                let hit = self.seed.for_link("cable", "loss", &end.name.to_string(), end.count, None).hits(share);
                end.count += u64::from(self.wrong != Wrong::CountsOnlyDraws || share != Share::NONE);
                if hit || *gone && self.wrong != Wrong::DeadCut || !whole {
                    lost.push(k as u32);
                    items.extend((!group.is_empty()).then(|| Item::Bytes(Bytes::new(std::mem::take(&mut group), None, None))));
                } else {
                    group.push(*b);
                }
            }
            items.extend((!group.is_empty()).then(|| Item::Bytes(Bytes::new(group, None, None))));
            let mut arrives = now + 1000 + self.delay;
            if self.wrong != Wrong::Overtakes {
                arrives = arrives.max(end.going.iter().map(|g| g.arrives).max().unwrap_or(0));
            }
            let n = count(self.pieces);
            self.pieces += 1;
            let sent = Item::Bytes(Bytes::new(bytes.iter().map(|b| b.0).collect(), None, None));
            out.push(Sent::new(n, end.name.clone(), sent, vec![Leg::new(to.clone(), kit::t(arrives))]));
            let what = Delivery::new(n, end.name.clone(), to, kit::t(sent_at), items, lost);
            end.going.push(Piece { arrives, ends: now, starts: bytes.iter().map(|b| b.1).collect(), what });
        }
    }
    fn next(&self) -> Option<Time> {
        (0..2).filter_map(|i| self.closes(i)).chain(self.ends.iter().flat_map(|e| &e.going).map(|g| g.arrives)).min().map(kit::t)
    }
    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>) {
        let now = t.ns();
        for i in 0..2 {
            let (power, wrong) = (self.ends[1 - i].power, self.wrong);
            for Piece { ends, starts, what: mut d, .. } in take_if(&mut self.ends[i].going, |g| g.arrives == now) {
                let later = now - ends;
                // Since when it must have had its power for this byte: before the first bit was there
                let since = |k: usize| match wrong {
                    Wrong::PowerAtOnce => starts[k] + later + 1,
                    Wrong::PowerAtTheArrival => now,
                    Wrong::PowerWhenItWasSent => starts[k],
                    Wrong::PowerForTheWholePiece => starts[0] + later,
                    _ => starts[k] + later,
                };
                lose_those(&mut d, |k| power.is_none_or(|from| from > since(k)));
                let arrived: usize = d.items.iter().map(|item| if let Item::Bytes(b) = item { b.data.len() } else { 0 }).sum();
                (self.delivered, self.lost) = (self.delivered + arrived as u64, self.lost + d.lost.len() as u64);
                out.push(d);
            }
        }
    }
    fn counters(&self) -> Counters {
        Counters::new(count(self.delivered), count(self.lost), count(self.offered - self.delivered - self.lost)).unwrap()
    }
    fn change(&mut self, t: Time, change: &LinkChange) -> Result<(), ChangeError> {
        self.can_change(change)?;
        let now = t.ns();
        match change {
            LinkChange::Cut => {
                self.cut = true;
                if self.wrong != Wrong::DeadCut {
                    self.lose(now);
                }
            }
            LinkChange::Restore => {
                if self.wrong != Wrong::DeadCut && (self.cut || self.wrong == Wrong::CutTwice) {
                    self.lose(now);
                }
                self.cut = false;
            }
            LinkChange::Plug { port, inside } => {
                let i = self.is(port).unwrap();
                if self.wrong == Wrong::PlugOnlyAtTheArrival && *inside {
                    // Only what would have been there by now
                    let late = 1000 + self.delay;
                    self.ends.iter_mut().flat_map(|e| &mut e.waiting).filter(|w| w.1 + late < now).for_each(|w| w.3 = true);
                } else if self.ends[i].plugged != *inside && self.wrong != Wrong::HearsWithoutPlug && self.wrong != Wrong::PlugBackInTime {
                    self.lose(now);
                }
                self.ends[i].plugged = *inside;
            }
            LinkChange::Power { port, on: true } => {
                let i = self.is(port).unwrap();
                self.ends[i].power.get_or_insert(now + 1);
            }
            LinkChange::Power { port, on: false } => {
                let i = self.is(port).unwrap();
                let end = &mut self.ends[i];
                (end.power, end.died) = (None, Some(now));
                let half = self.wrong == Wrong::HalfAPieceArrives;
                end.waiting.iter_mut().filter(|w| !half || w.1 + 86_806 > now).for_each(|w| w.3 = true);
                // A piece that was closed in this very instant is not here yet: step 4 comes later
            }
            LinkChange::Set { key, value: Value::Whole(ns), .. } if key == "delay" => {
                if self.wrong == Wrong::DelayOfNow {
                    let (old, new) = (self.delay, ns.get() as u64);
                    self.ends.iter_mut().flat_map(|e| &mut e.going).for_each(|g| g.arrives = (g.arrives - old + new).max(now));
                }
                self.delay = ns.get() as u64;
            }
            LinkChange::Set { value: Value::Decimal(share), .. } => self.loss.push((now, Share::new(*share).unwrap())),
            _ => unreachable!(),
        }
        Ok(())
    }
    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError> {
        let good = match change {
            LinkChange::Cut | LinkChange::Restore => true,
            LinkChange::Plug { port, .. } | LinkChange::Power { port, .. } => self.is(port).is_some(),
            LinkChange::Set { key, value, from } => {
                let value = match (key.as_str(), value) {
                    ("delay", Value::Whole(ns)) => ns.get() >= 0,
                    ("loss", Value::Decimal(share)) => Share::new(*share).is_ok(),
                    _ => false,
                };
                value && from.as_ref().is_none_or(|from| matches!(from, Sender::Port(p) if self.is(p).is_some()))
            }
            _ => false,
        };
        if good || self.wrong == Wrong::TakesAnyChange { Ok(()) } else { Err(ChangeError::new("no")) }
    }
    fn outputs(&self, _: Time, out: &mut std::collections::BTreeMap<String, Value>) {
        out.insert("up".into(), Value::Switch(!self.cut));
    }
}

#[test]
fn every_check_can_be_passed_and_finds_its_wrong_cable() {
    macro_rules! wrong {
        ($($what:ident: $($check:ident),*;)*) => {
            &[$((stringify!($what), &|_: &LinkSpec, e: &[(PortName, PortSpec)], seed: &Seed| wrong_cable(Wrong::$what, e, seed), &[$(stringify!($check)),*])),*]
        };
    }
    let wrong: &[(&str, Make, &[&str])] = wrong![
        DeadCut: a_cut_inside_a_row_of_bytes, a_cut_in_the_instant_of_an_arrival, the_delay_changes;
        CutThrowsTheWriteAway: a_cut_inside_a_row_of_bytes;
        CutHoldsBack: a_cut_inside_a_row_of_bytes;
        CutAfterDeliver: a_cut_in_the_instant_of_an_arrival;
        LossOfTheWrite: the_loss_changes_inside_a_row;
        LossOfThePiece: the_loss_changes_inside_a_row;
        CountsOnlyDraws: luck_counts_every_byte;
        Overtakes: the_delay_changes;
        DelayOfNow: the_delay_changes;
        HalfAPieceArrives: the_sender_loses_its_power;
        PowerAtOnce: the_receiver_gets_its_power, a_restart_inside_a_piece, a_restart_while_the_bytes_are_far_away;
        PowerAtTheArrival: the_receiver_gets_its_power, a_restart_inside_a_piece, a_restart_while_the_bytes_are_far_away;
        PowerWhenItWasSent: the_receiver_gets_its_power, a_restart_inside_a_piece, a_restart_while_the_bytes_are_far_away;
        PowerForTheWholePiece: a_restart_inside_a_piece, a_restart_while_the_bytes_are_far_away;
        PlugBackInTime: the_plug_of_the_receiver_is_back_in_time;
        PlugOnlyAtTheArrival: bytes_are_sent_while_the_plug_is_out;
        HearsWithoutPlug: a_plug_is_out;
        CutTwice: the_same_state_twice;
        TakesAnyChange: what_can_change;
    ];
    try_checks(CHECKS, &|_, e, seed| wrong_cable(Wrong::Nothing, e, seed), wrong);
}
