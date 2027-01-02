//! `serial-wire`: a cable between two serial ports, one queue of bytes for each direction.
//!
//! - A byte starts when it is offered, or when the byte before it ends. If both are the same moment, the run of bytes goes
//!   on (rules 5.1 and 5.4).
//! - A piece is closed at the end of the byte that fills the longest piece, or at the end of the last byte that waits. The
//!   cable asks to be woken then. All offers of that instant come before its decision, so it knows whether more bytes
//!   follow, and the end of a write does not end a piece (rule 5.3).
//! - Each byte has its own luck, with its own count (rule 1.5).
//! - What can change during a run stands in `serial_change.rs`.
//!
//! The setting `length` is accepted and changes nothing: the smallest delay of the link type stands for the way along the wire.
//! The definition of the link says so to the user, under `not_modelled`.

use crate::common::{self, Contact};
use mm_contract::{
    Bytes, ChangeError, Counters, Delivery, Item, Leg, Line, Link, LinkChange, LinkError, LinkFacts, LinkSpec, Offer, PortName, PortSpec, Sent, SerialLine, Timing, Value,
};
use mm_types::serial::{Run, longest_piece};
use mm_types::{Count, LONGEST_RUN, Seed, Share, Time, TooLate};
use std::collections::{BTreeMap, VecDeque};

pub struct SerialWire {
    /// `the serial cable gps_wire`, for sentences.
    pub(crate) link: String,
    name: String,
    seed: Seed,
    /// The longest piece, in bytes.
    longest: u64,
    /// The delay without the condition `delay`.
    pub(crate) smallest: u64,
    pub(crate) cut: bool,
    /// The port that sends on the way with the same place.
    pub(crate) contacts: [Contact; 2],
    /// In the order of the names of the sending ports.
    pub(crate) ways: [Way; 2],
    /// How many pieces were closed, in both directions together.
    pieces: u64,
    delivered: u64,
    lost: u64,
}

/// One direction.
pub(crate) struct Way {
    pub from: PortName,
    to: PortName,
    /// The written form of `from`, for the luck.
    sender: String,
    /// The bytes that are in no closed piece yet.
    row: Row,
    /// The bytes that waited when the port lost its power. Nobody gets them, but each still has its `tx` and its `rx`.
    dead: Vec<Row>,
    /// How many bytes this port has offered: the count for the luck of the next one. It never starts again.
    offered: u64,
    /// The delay of the next piece that begins, with the smallest one.
    pub delay: u64,
    /// What happens to a byte that starts at this moment or later. The first one counts for all bytes before the second one too.
    losses: VecDeque<(Time, Loss)>,
    /// When the cable broke last. What had started before is lost.
    pub broken_at: Time,
    /// When the last piece arrives that did not lose its sender. Nothing overtakes it.
    last: Time,
    /// What is on its way, in the order of time.
    pub going: VecDeque<Going>,
}

#[derive(Clone, Copy)]
pub(crate) struct Loss {
    pub share: Share,
    pub whole: bool,
}

/// Bytes that wait, and the unbroken run that they belong to.
struct Row {
    waiting: VecDeque<u8>,
    /// With the times at the sender. While no byte waits, its start means nothing.
    run: Run,
    /// The number of the first waiting byte in that run.
    first: u64,
    /// The count of the first waiting byte, for the luck.
    count: u64,
    /// The delay of the piece that has begun.
    delay: u64,
    /// When the next piece is closed. None: no byte waits.
    closes: Option<Time>,
}

pub(crate) struct Going {
    n: Count,
    arrives: Time,
    sent_at: Time,
    /// With the lost ones.
    data: Vec<u8>,
    /// With the times at the receiver.
    run: Run,
    /// The number of the first byte in that run.
    first: u64,
    next_by: Option<Time>,
    /// The places of the lost ones, rising.
    lost: Vec<u32>,
}

impl Going {
    pub fn lose(&mut self) {
        self.lose_where(|_| true);
    }

    /// Loses each byte whose first bit reaches the receiver at such a moment.
    fn lose_where(&mut self, lost: impl Fn(Time) -> bool) {
        let before = std::mem::take(&mut self.lost);
        let starts = |i: u32| seen(self.run.byte(self.first + u64::from(i)));
        // A place in a piece fits into 32 bits: see `longest`
        self.lost = (0..self.data.len() as u32).filter(|i| before.binary_search(i).is_ok() || lost(starts(*i))).collect();
    }
}

impl SerialWire {
    pub fn new(spec: &LinkSpec, ends: &[(PortName, PortSpec)], seed: &Seed) -> Result<SerialWire, String> {
        let name = &spec.name;
        let [(a, a_port), (b, b_port)] = ends else {
            return Err(format!("the serial cable {name} must join two ports, not {}", ends.len()));
        };
        if a == b {
            return Err(format!("the serial cable {name} joins {a} to itself"));
        }
        let (line, other) = (serial_line(name, a, a_port)?, serial_line(name, b, b_port)?);
        let format = |l: &SerialLine| (l.baud(), l.data_bits(), l.parity(), l.half_stop_bits());
        if format(line) != format(other) {
            return Err(format!("MechMesh cannot run the serial cable {name} yet: its two ports are set differently. {a} has {}; {b} has {}", in_words(line), in_words(other)));
        }
        // Nothing that a project sets is ignored without a word
        common::refuse_the_unknown(spec, &format!("the serial cable {name}"), &["length"])?;
        let (mut delay, mut loss) = (spec.smallest_delay_ns.get(), Share::NONE);
        for (condition, value) in &spec.conditions {
            let bad = |why: &str| format!("the condition {condition:?} of the serial cable {name} cannot be used: {why}");
            match (condition.as_str(), value) {
                // Both are at most 2^53, so the sum has room
                ("delay", Value::Whole(ns)) => delay += u64::try_from(ns.get()).map_err(|_| bad("a delay cannot be below 0"))?,
                ("delay", _) => return Err(bad("a delay must be a whole number of nanoseconds")),
                ("loss", Value::Decimal(share)) => loss = Share::new(*share).map_err(|e| bad(&e.to_string()))?,
                // It is not cut: this is how every run without the word is
                ("cut", Value::Switch(false)) => {}
                ("loss", _) => return Err(bad("a loss must be given as an exact decimal, also 0 and 1")),
                _ => return Err(format!("MechMesh cannot run the condition {condition:?} of the serial cable {name} yet")),
            }
        }
        if delay > LONGEST_RUN.ns() {
            return Err(format!("the delay of the serial cable {name} is {delay} ns, which is longer than the longest run"));
        }
        // The smaller limit of the two ends counts, for both directions. Places in a piece are written as `u32`
        let limit = line.longest_piece_ns().min(other.longest_piece_ns()).get();
        let longest = longest_piece(limit, line.half_bits(), line.baud()).min(u32::MAX.into());
        let way = |from: &PortName, to: &PortName| Way {
            from: from.clone(),
            to: to.clone(),
            sender: from.to_string(),
            row: Row::new(Run { start: Time::ZERO, half_bits: line.half_bits(), baud: line.baud() }),
            dead: vec![],
            offered: 0,
            delay,
            losses: VecDeque::from([(Time::ZERO, Loss { share: loss, whole: true })]),
            broken_at: Time::ZERO,
            last: Time::ZERO,
            going: VecDeque::new(),
        };
        let (first, second) = if a < b { (a, b) } else { (b, a) };
        Ok(SerialWire {
            link: format!("the serial cable {name}"),
            name: name.clone(),
            seed: seed.clone(),
            longest,
            smallest: spec.smallest_delay_ns.get(),
            cut: false,
            contacts: [Contact::new(), Contact::new()],
            ways: [way(first, second), way(second, first)],
            pieces: 0,
            delivered: 0,
            lost: 0,
        })
    }
}

fn serial_line<'a>(cable: &str, name: &PortName, port: &'a PortSpec) -> Result<&'a SerialLine, String> {
    match &port.line {
        Some(Line::Serial(line)) => Ok(line),
        _ => Err(format!("the serial cable {cable} ends at {name}, which has no serial settings")),
    }
}

fn in_words(l: &SerialLine) -> String {
    let stop_bits = ["1", "1.5", "2"].get(usize::from(l.half_stop_bits()) - 2).unwrap_or(&"?");
    format!("{} bit/s, {} data bits, parity {}, stop bits {stop_bits}", l.baud().get(), l.data_bits(), format!("{:?}", l.parity()).to_lowercase())
}

/// The byte whose start is the latest moment that the cable will ever name for these bytes: the end of the last one, or
/// what the last full piece announces as [`Bytes::next_by`].
fn last_word(first: u64, waiting: u64, longest: u64) -> Result<u64, TooLate> {
    let bytes = if waiting > longest { waiting.div_ceil(longest).checked_mul(longest).ok_or(TooLate)? } else { waiting };
    first.checked_add(bytes).ok_or(TooLate)
}

/// The bytes that are left, one item for each group between lost ones. `run` has the times at the receiver.
fn groups(data: &[u8], lost: &[u32], run: Run, first: u64, next_by: Option<Time>) -> Vec<Item> {
    let mut groups: Vec<Bytes> = vec![];
    let mut start = 0;
    for end in lost.iter().map(|at| *at as usize).chain([data.len()]) {
        if end > start {
            groups.push(Bytes::new(data[start..end].to_vec(), Some(Timing::new(run, bounded(first + start as u64))), None));
        }
        start = end + 1;
    }
    if let Some(last) = groups.last_mut() {
        last.next_by = next_by;
    }
    groups.into_iter().map(Item::Bytes).collect()
}

/// A byte needs at least 7 ns on the wire, and `offer` refuses what would end after 2^53 ns. So bytes and pieces never get
/// near the largest [`Count`].
fn bounded(n: u64) -> Count {
    Count::new(n).expect("there are fewer bytes than nanoseconds")
}

/// `offer` has already seen that a moment not earlier than this one can be written.
fn seen(moment: Result<Time, TooLate>) -> Time {
    moment.expect("`offer` refuses what comes too late")
}

impl Row {
    fn new(run: Run) -> Row {
        Row { waiting: VecDeque::new(), run, first: 0, count: 0, delay: 0, closes: None }
    }

    /// The byte behind the next piece.
    fn end(&self, longest: u64) -> u64 {
        self.first + longest.min(self.waiting.len() as u64)
    }

    fn plan(&mut self, longest: u64) {
        self.closes = if self.waiting.is_empty() { None } else { Some(seen(self.run.byte(self.end(longest)))) };
    }
}

impl Way {
    /// What happens to a byte that starts now.
    pub fn loss(&self) -> Loss {
        self.losses.back().map_or(Loss { share: Share::NONE, whole: true }, |l| l.1)
    }

    pub fn now_on(&mut self, t: Time, loss: Loss) {
        if self.row.waiting.is_empty() {
            self.losses.clear();
        } else if self.losses.len() > 1 && self.losses.back().is_some_and(|l| l.0 == t) {
            self.losses.pop_back();
        }
        self.losses.push_back((t, loss));
    }

    /// The sender loses its power: what waits is lost, and what it offers later begins a new row at once.
    pub fn die(&mut self) {
        if !self.row.waiting.is_empty() {
            let new = Row::new(self.row.run);
            self.dead.push(std::mem::replace(&mut self.row, new));
            self.losses.drain(..self.losses.len() - 1);
        }
    }

    /// Which bytes of a piece are lost.
    fn lost(&self, piece: &Piece, decides: impl Fn(u64, Share) -> bool) -> Vec<u32> {
        let every = 0..piece.data.len() as u32;
        if piece.dead {
            return every.collect();
        }
        if self.losses.len() == 1 && self.broken_at <= seen(piece.run.byte(piece.first)) {
            let Loss { share, whole } = self.loss();
            if !whole || share == Share::NONE {
                return if whole { vec![] } else { every.collect() };
            }
        }
        let is_lost = |i: &u32| {
            let starts = seen(piece.run.byte(piece.first + u64::from(*i)));
            let (_, loss) = self.losses.iter().rev().find(|l| l.0 <= starts).unwrap_or(&self.losses[0]);
            starts < self.broken_at || !loss.whole || loss.share != Share::NONE && decides(piece.count + u64::from(*i), loss.share)
        };
        every.filter(is_lost).collect()
    }

    /// The pieces that are closed at `t`: of the bytes without a sender first, then of the others.
    fn close(&mut self, t: Time, longest: u64) -> Vec<Piece> {
        let mut pieces = vec![];
        let rows = self.dead.iter_mut().map(|row| (true, row)).chain([(false, &mut self.row)]);
        for (dead, row) in rows.filter(|(_, row)| row.closes == Some(t)) {
            let (first, end) = (row.first, row.end(longest));
            let data = row.waiting.drain(..(end - first) as usize).collect();
            let more = !row.waiting.is_empty();
            pieces.push(Piece { data, run: row.run, first, end, count: row.count, delay: row.delay, more, dead });
            row.count += end - first;
            row.first = end;
            // The first bit of the next piece starts now
            row.delay = self.delay;
            row.plan(longest);
        }
        self.dead.retain(|row| row.closes.is_some());
        pieces
    }

    /// Forgets what no waiting byte needs any more.
    fn forget(&mut self) {
        let first = if self.row.waiting.is_empty() { Time::MAX } else { seen(self.row.run.byte(self.row.first)) };
        while self.losses.get(1).is_some_and(|l| l.0 <= first) {
            self.losses.pop_front();
        }
    }
}

/// A closed piece.
struct Piece {
    data: Vec<u8>,
    run: Run,
    /// The first byte in the run, and the byte behind the last one.
    first: u64,
    end: u64,
    count: u64,
    delay: u64,
    more: bool,
    dead: bool,
}

/// The moment of an arrival. After a change to a very long delay it may be one that cannot be written: that is behind the end of every run, and so is
/// the last moment of all.
fn later(moment: Time, delay: u64) -> Time {
    moment.after(delay).unwrap_or(Time::MAX)
}

impl Link for SerialWire {
    /// With the delay as it is now: an event can change it.
    fn facts(&self) -> LinkFacts {
        LinkFacts::new(self.ways[0].delay.min(self.ways[1].delay))
    }

    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        let (way, contact) = self.ways.iter_mut().zip(&self.contacts).find(|(w, _)| w.from == *from).ok_or_else(|| LinkError::NotMyPort(from.clone()))?;
        let Offer::Bytes(bytes) = item else {
            return Err(LinkError::AtFault { port: from.clone(), why: "sent something that is not bytes, and a serial cable carries only bytes".into() });
        };
        if bytes.data.is_empty() {
            return Ok(());
        }
        // While a byte waits the wire is not quiet: the last one ends now or later, or its piece would be closed
        let row = &way.row;
        let new_row = row.waiting.is_empty();
        let (run, first) = if new_row { (Run { start: at, ..row.run }, 0) } else { (row.run, row.first) };
        let (waiting, new) = (row.waiting.len() as u64, bytes.data.len() as u64);
        let fits = |run: Run, first, bytes| last_word(first, bytes, self.longest).and_then(|last| run.byte(last)?.after(way.delay));
        if let Err(late) = fits(run, first, waiting + new) {
            // On a quiet wire these bytes would have been in time: what waits before them is the reason, and not the moment or the delay
            let fault = waiting > self.longest && fits(Run { start: at, ..run }, 0, new).is_ok();
            let why = || format!("sends faster than the cable carries: {waiting} bytes wait already");
            return Err(if fault { LinkError::AtFault { port: from.clone(), why: why() } } else { late.into() });
        }
        if new_row {
            (way.row.count, way.row.delay) = (way.offered, way.delay);
        }
        (way.row.run, way.row.first) = (run, first);
        way.offered += new;
        way.row.waiting.extend(&bytes.data);
        way.row.plan(self.longest);
        if !contact.powered() {
            way.die();
        }
        Ok(())
    }

    fn decide(&mut self, t: Time, out: &mut Vec<Sent>) {
        for way in &mut self.ways {
            for piece in way.close(t, self.longest) {
                let n = bounded(self.pieces);
                self.pieces += 1;
                let lost = way.lost(&piece, |count, share| self.seed.for_link(&self.name, "loss", &way.sender, count, None).hits(share));
                let Piece { data, run: here, first, end, delay, more, dead, .. } = piece;
                let mut arrives = later(t, delay);
                if !dead {
                    arrives = arrives.max(way.last);
                    way.last = arrives;
                }
                // At the receiver everything is later by the same time. `arrives` can be written, so this can be too
                let there = Run { start: later(here.start, arrives.ns() - t.ns()), ..here };
                let next = more.then(|| seen(here.next_by(end, self.longest)));
                // The next piece begins now, so its delay is known
                let next_there = next.map(|next| later(next, way.delay).max(arrives));
                let sent = Item::Bytes(Bytes::new(data.clone(), Some(Timing::new(here, bounded(first))), next));
                out.push(Sent::new(n, way.from.clone(), sent, vec![Leg::new(way.to.clone(), arrives)]));
                let place = way.going.partition_point(|g| g.arrives <= arrives);
                way.going.insert(place, Going { n, arrives, sent_at: seen(here.byte(first)), data, run: there, first, next_by: next_there, lost });
            }
            way.forget();
        }
    }

    fn next(&self) -> Option<Time> {
        let of = |w: &Way| w.dead.iter().chain([&w.row]).filter_map(|r| r.closes).chain(w.going.front().map(|g| g.arrives)).min();
        self.ways.iter().filter_map(of).min()
    }

    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>) {
        for (way, to) in self.ways.iter_mut().zip([&self.contacts[1], &self.contacts[0]]) {
            while way.going.front().is_some_and(|g| g.arrives == t) {
                let Some(mut piece) = way.going.pop_front() else { break };
                // A port that got its power inside the piece has the bytes that began after it
                if !to.hears(seen(piece.run.byte(piece.first))) {
                    piece.lose_where(|starts| !to.hears(starts));
                }
                let Going { n, sent_at, data, run, first, next_by, lost, .. } = piece;
                self.lost += lost.len() as u64;
                self.delivered += (data.len() - lost.len()) as u64;
                out.push(Delivery::new(n, way.from.clone(), way.to.clone(), sent_at, groups(&data, &lost, run, first, next_by), lost));
            }
        }
    }

    fn counters(&self) -> Counters {
        let in_flight = self.ways.iter().map(|w| w.offered).sum::<u64>() - self.delivered - self.lost;
        Counters::new(bounded(self.delivered), bounded(self.lost), bounded(in_flight)).expect("there are fewer bytes than nanoseconds")
    }

    fn change(&mut self, t: Time, change: &LinkChange) -> Result<(), ChangeError> {
        self.apply(t, change)
    }

    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError> {
        self.can_apply(change)
    }

    fn outputs(&self, _t: Time, out: &mut BTreeMap<String, Value>) {
        out.insert("up".into(), Value::Switch(!self.cut));
    }
}
