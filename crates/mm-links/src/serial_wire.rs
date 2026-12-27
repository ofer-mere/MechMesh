//! `serial-wire`: a cable between two serial ports, one queue of bytes for each direction.
//!
//! - A byte starts when it is offered, or when the byte before it ends. If both are the same moment, the run of bytes goes
//!   on (rules 5.1 and 5.4).
//! - A piece is closed at the end of the byte that fills the longest piece, or at the end of the last byte that waits. The
//!   cable asks to be woken then. All offers of that instant come before its decision, so it knows whether more bytes
//!   follow, and the end of a write does not end a piece (rule 5.3).
//! - Each byte has its own luck, with its own count (rule 1.5).
//!
//! The setting `length` is accepted and changes nothing: the smallest delay of the link type stands for the way along the wire.
//! The definition of the link says so to the user, under `not_modelled`.

use mm_contract::{Bytes, Counters, Delivery, Item, Leg, Line, Link, LinkError, LinkFacts, LinkSpec, Offer, PortName, PortSpec, Sent, SerialLine, Timing, Value};
use mm_types::serial::{Run, longest_piece};
use mm_types::{Count, LONGEST_RUN, Seed, Share, Time, TooLate};
use std::collections::VecDeque;

pub struct SerialWire {
    name: String,
    seed: Seed,
    /// The longest piece, in bytes.
    longest: u64,
    delay: u64,
    loss: Share,
    /// In the order of the names of the sending ports.
    ways: [Way; 2],
    /// How many pieces were closed, in both directions together.
    pieces: u64,
    delivered: u64,
    lost: u64,
}

/// One direction.
struct Way {
    from: PortName,
    to: PortName,
    /// The written form of `from`, for the luck.
    sender: String,
    /// The bytes that are in no closed piece yet.
    waiting: VecDeque<u8>,
    /// The unbroken run that the waiting bytes belong to, with the times at the sender. While no byte waits, its start
    /// means nothing.
    run: Run,
    /// The number of the first waiting byte in that run.
    first: u64,
    /// When the next piece is closed. None: no byte waits.
    closes: Option<Time>,
    /// How many bytes this port has sent in closed pieces: the count for the luck of the next one. It never starts again.
    count: u64,
    /// What is on its way. The delay is the same for all, so it is in the order of time.
    going: VecDeque<Going>,
}

struct Going {
    arrives: Time,
    /// In bytes, with the lost ones.
    length: u64,
    delivery: Delivery,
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
        if let Some(unknown) = spec.settings.keys().find(|k| *k != "length") {
            return Err(format!("MechMesh cannot run the setting {unknown:?} of the serial cable {name} yet"));
        }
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
            waiting: VecDeque::new(),
            run: Run { start: Time::ZERO, half_bits: line.half_bits(), baud: line.baud() },
            first: 0,
            closes: None,
            count: 0,
            going: VecDeque::new(),
        };
        let (first, second) = if a < b { (a, b) } else { (b, a) };
        Ok(SerialWire { name: name.clone(), seed: seed.clone(), longest, delay, loss, ways: [way(first, second), way(second, first)], pieces: 0, delivered: 0, lost: 0 })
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

impl Way {
    /// The byte behind the next piece.
    fn end(&self, longest: u64) -> u64 {
        self.first + longest.min(self.waiting.len() as u64)
    }

    fn plan(&mut self, longest: u64) {
        self.closes = if self.waiting.is_empty() { None } else { Some(seen(self.run.byte(self.end(longest)))) };
    }
}

impl Link for SerialWire {
    fn facts(&self) -> LinkFacts {
        LinkFacts::new(self.delay)
    }

    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        let way = self.ways.iter_mut().find(|w| w.from == *from).ok_or_else(|| LinkError::NotMyPort(from.clone()))?;
        let Offer::Bytes(bytes) = item else {
            return Err(LinkError::AtFault { port: from.clone(), why: "sent something that is not bytes, and a serial cable carries only bytes".into() });
        };
        if bytes.data.is_empty() {
            return Ok(());
        }
        // While a byte waits the wire is not quiet: the last one ends now or later, or its piece would be closed
        let (run, first) = if way.waiting.is_empty() { (Run { start: at, ..way.run }, 0) } else { (way.run, way.first) };
        let (waiting, new) = (way.waiting.len() as u64, bytes.data.len() as u64);
        let fits = |run: Run, first, bytes| last_word(first, bytes, self.longest).and_then(|last| run.byte(last)?.after(self.delay));
        if let Err(late) = fits(run, first, waiting + new) {
            // On a quiet wire these bytes would have been in time: what waits before them is the reason, and not the moment or the delay
            let fault = waiting > self.longest && fits(Run { start: at, ..run }, 0, new).is_ok();
            let why = || format!("sends faster than the cable {} carries: {waiting} bytes wait already", self.name);
            return Err(if fault { LinkError::AtFault { port: from.clone(), why: why() } } else { late.into() });
        }
        (way.run, way.first) = (run, first);
        way.waiting.extend(&bytes.data);
        way.plan(self.longest);
        Ok(())
    }

    fn decide(&mut self, t: Time, out: &mut Vec<Sent>) {
        for way in self.ways.iter_mut().filter(|w| w.closes == Some(t)) {
            let (first, end, n) = (way.first, way.end(self.longest), bounded(self.pieces));
            let length = end - first;
            let data: Vec<u8> = way.waiting.drain(..length as usize).collect();
            let more = !way.waiting.is_empty();
            let here = way.run;
            let there = Run { start: seen(here.start.after(self.delay)), ..here };
            let next_by = |run: Run| more.then(|| seen(run.next_by(end, self.longest)));
            let is_lost = |i: &u32| self.seed.for_link(&self.name, "loss", &way.sender, way.count + u64::from(*i), None).hits(self.loss);
            let lost: Vec<u32> = if self.loss == Share::NONE { vec![] } else { (0..length as u32).filter(is_lost).collect() };

            let arrives = seen(there.byte(end));
            let items = groups(&data, &lost, there, first, next_by(there));
            let delivery = Delivery::new(n, way.from.clone(), way.to.clone(), seen(here.byte(first)), items, lost);
            let sent = Item::Bytes(Bytes::new(data, Some(Timing::new(here, bounded(first))), next_by(here)));
            out.push(Sent::new(n, way.from.clone(), sent, vec![Leg::new(way.to.clone(), arrives)]));
            way.going.push_back(Going { arrives, length, delivery });
            way.count += length;
            way.first = end;
            way.plan(self.longest);
            self.pieces += 1;
        }
    }

    fn next(&self) -> Option<Time> {
        self.ways.iter().flat_map(|w| [w.closes, w.going.front().map(|g| g.arrives)]).flatten().min()
    }

    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>) {
        for way in &mut self.ways {
            while way.going.front().is_some_and(|g| g.arrives == t) {
                let Some(Going { length, delivery, .. }) = way.going.pop_front() else { break };
                let lost = delivery.lost.len() as u64;
                self.lost += lost;
                self.delivered += length - lost;
                out.push(delivery);
            }
        }
    }

    fn counters(&self) -> Counters {
        let in_flight = self.ways.iter().map(|w| w.waiting.len() as u64 + w.going.iter().map(|g| g.length).sum::<u64>()).sum();
        Counters::new(bounded(self.delivered), bounded(self.lost), bounded(in_flight)).expect("there are fewer bytes than nanoseconds")
    }
}
