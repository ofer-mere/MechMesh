//! The block `stand-in`: a computer that only follows a written list ([`Payload::StandIn`](mm_contract::Payload::StandIn)). **Traffic only, not
//! the user's code.** The list has no conditions, no variables and no expressions, and the only thing that this block does with what arrives is to
//! count it. Whoever needs more writes a part.
//!
//! **The list:** all times count from the moment at which the part wakes, its start plus its start offset. What is due at one moment goes in the
//! order of the names of the entries. Each thing goes out as it was written; `replace` is off unless the entry says it.
//!
//! **Outputs, for each port:** `<port>.sent` and `<port>.received` (bytes for a stream, else items; an answer to a request is one, a report of the
//! link none), `<port>.errors` (ends of requests that are not `Ok`, and frames that the port did not take), and for a pin `<port>.level`
//! (`high`, `low`, `open`): what it drives, `open` before its first word, or what it reads, first its own pull.
//!
//! **Requests:** exactly one may be under way at a port. On a port without a link, or whose plug is out, a request is still sent, and this part ends
//! it itself at the times of [`Line::unanswered`]: `NoAddress`, or `QueueFull` if another one had not ended. When the plug is pulled, the one that
//! the link had ends as `NoAddress` so long after the pull. Until such a request has ended the port is busy, also if the plug is back: then the link
//! refuses the next one. A request that was refused never makes a port busy.

use crate::common::{Shown, advanced, count, started};
use crate::cyclic::Cyclic;
use mm_contract::{
    Advance, Arrival, BusRole, Change, Done, Item, Level, Line, Next, Offer, OfferedRequest, Part, PartId, Payload, PinRole, PortChange, PortSpec, Pull, Refuse, Sending,
    StandInDoes, StandInEntry, Start, Status, Turn, Unanswered, What, When,
};
use mm_types::{Count, Time};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct StandIn {
    /// In the order of their names.
    entries: Vec<Entry>,
    ports: BTreeMap<String, Port>,
    /// The number of the last request.
    number: u32,
    shown: Shown,
}

struct Entry {
    port: String,
    times: Times,
    does: StandInDoes,
}

/// When an entry is due.
enum Times {
    Every(Cyclic),
    /// What is left, the last one first.
    At(Vec<Time>),
    Never,
}

struct Port {
    connected: bool,
    /// Plugs are inside at the beginning.
    inside: bool,
    unanswered: Option<Unanswered>,
    sent: u64,
    received: u64,
    errors: u64,
    pin: Option<Pin>,
    /// The requests that have not ended.
    asked: Vec<Asked>,
}

struct Pin {
    reads: bool,
    level: Level,
}

struct Asked {
    id: Count,
    end: End,
}

/// Who ends a request.
#[derive(Clone, Copy, PartialEq)]
enum End {
    /// The link, or the device behind it.
    Link,
    /// The link, which refused it because it had another one. A pulled plug changes nothing about that.
    Refused,
    /// This part, at this moment: nobody was there.
    Here(Time),
    /// This part, at this moment: it was refused, because the port had another one.
    RefusedHere(Time),
}

impl End {
    /// The moment, if this part ends it.
    fn here(self) -> Option<Time> {
        match self {
            End::Here(at) | End::RefusedHere(at) => Some(at),
            End::Link | End::Refused => None,
        }
    }
}

/// `t` plus so many nanoseconds. None: no run gets there.
fn after(t: Time, more: Time) -> Option<Time> {
    t.after(more.ns()).ok()
}

impl Times {
    fn new(when: Option<&When>, begin: Time) -> Result<Times, String> {
        Ok(match when {
            None => Times::Never,
            Some(When::Every { period, from, until }) => {
                // An end that no run reaches is none
                let until = until.and_then(|until| after(begin, until));
                match after(begin, *from) {
                    Some(from) => Times::Every(Cyclic::new(from, *period, until).ok_or("a period of 0 is not possible")?),
                    None if *period > Time::ZERO => Times::Never,
                    None => return Err("a period of 0 is not possible".into()),
                }
            }
            Some(When::At(moments)) => {
                if !moments.is_sorted_by(|a, b| a < b) {
                    return Err("its moments must rise".into());
                }
                Times::At(moments.iter().rev().filter_map(|moment| after(begin, *moment)).collect())
            }
            Some(other) => return Err(format!("this version does not have the time {other:?}")),
        })
    }

    fn next(&self) -> Option<Time> {
        match self {
            Times::Every(cyclic) => cyclic.next(),
            Times::At(left) => left.last().copied(),
            Times::Never => None,
        }
    }

    /// Is it due now?
    fn take(&mut self, now: Time) -> bool {
        match self {
            Times::Every(cyclic) => cyclic.take(now),
            Times::At(left) => left.last().is_some_and(|moment| *moment <= now) && left.pop() == Some(now),
            Times::Never => false,
        }
    }
}

impl Port {
    fn new(spec: &PortSpec) -> Port {
        let pin = match &spec.line {
            Some(Line::Signal(line)) => Some(Pin {
                reads: line.role == PinRole::Input,
                level: match line.pull {
                    Some(Pull::Up) => Level::High,
                    Some(Pull::Down) => Level::Low,
                    _ => Level::Open,
                },
            }),
            _ => None,
        };
        let unanswered = spec.line.as_ref().and_then(Line::unanswered);
        Port { connected: spec.connected, inside: true, unanswered, sent: 0, received: 0, errors: 0, pin, asked: vec![] }
    }

    fn plug(&mut self, inside: bool, now: Time) {
        self.inside = inside;
        if let (false, Some(times)) = (inside, self.unanswered) {
            for asked in self.asked.iter_mut().filter(|asked| asked.end == End::Link) {
                // Later than every run: it has no end that anybody sees
                asked.end = End::Here(after(now, times.no_address).unwrap_or(Time::MAX));
            }
        }
    }

    /// Who will end a request that is asked now, after what is due now has ended.
    fn end_of_the_next(&self, now: Time) -> End {
        let busy = self.asked.iter().any(|asked| matches!(asked.end, End::Link | End::Here(_)));
        let at = |wait| after(now, wait).unwrap_or(Time::MAX);
        match (self.unanswered.filter(|_| !(self.connected && self.inside)), busy) {
            (Some(times), false) => End::Here(at(times.no_address)),
            (Some(times), true) => End::RefusedHere(at(times.queue_full)),
            (None, false) => End::Link,
            (None, true) => End::Refused,
        }
    }

    /// The link or a device says how a request ended. False: no such request waits for a word from there.
    fn ended(&mut self, id: Count, status: Status) -> bool {
        let Some(place) = self.asked.iter().position(|asked| asked.id == id && asked.end.here().is_none()) else { return false };
        self.asked.remove(place);
        self.errors += u64::from(status != Status::Ok);
        true
    }

    fn end_what_is_due(&mut self, now: Time) {
        let before = self.asked.len();
        self.asked.retain(|asked| asked.end.here().is_none_or(|at| at > now));
        self.errors += (before - self.asked.len()) as u64;
    }

    /// What it sees, whoever says it. A pin that drives shows its own word.
    fn sees(&mut self, level: Level) {
        if let Some(pin) = self.pin.as_mut().filter(|pin| pin.reads) {
            pin.level = level;
        }
    }

    fn receive(&mut self, item: &Item) {
        match item {
            Item::Bytes(bytes) => self.received += bytes.data.len() as u64,
            Item::Response(response) => self.received += u64::from(self.ended(response.id, response.status)),
            Item::Report(What::Response { id, status }) => {
                self.ended(*id, *status);
            }
            Item::Report(What::QueueFull { count }) => self.errors += count.get(),
            Item::Report(What::Level(level)) => self.sees(*level),
            Item::Report(_) => {}
            Item::Level(level) => {
                self.sees(*level);
                self.received += 1;
            }
            _ => self.received += 1,
        }
    }
}

/// Does this thing fit the port? The words for the sentence if not.
fn fits(does: &StandInDoes, line: Option<&Line>) -> Result<(), &'static str> {
    match (does, line) {
        // A serial port may have no facts: its speed was not given
        (StandInDoes::Bytes(_), None | Some(Line::Serial(_))) | (StandInDoes::Can(_), Some(Line::Can(_))) | (StandInDoes::Ethernet { .. }, Some(Line::Ethernet(_))) => Ok(()),
        (StandInDoes::Level(_), Some(Line::Signal(line))) if line.role == PinRole::Output => Ok(()),
        (StandInDoes::Request { .. }, Some(Line::I2c(line))) if line.role == BusRole::Controller && line.clock.is_some() => Ok(()),
        (StandInDoes::Bytes(_), _) => Err("bytes, and this is no port for a stream of bytes"),
        (StandInDoes::Can(_), _) => Err("a CAN frame, and this is no CAN port"),
        (StandInDoes::Ethernet { .. }, _) => Err("an Ethernet frame, and this is no Ethernet port"),
        (StandInDoes::Level(_), _) => Err("a level, and this is no pin that drives"),
        (StandInDoes::Request { .. }, _) => Err("a request, and this is no controller of a bus with a clock"),
        _ => Err("something that this version does not have"),
    }
}

impl Entry {
    fn new(entry: &StandInEntry, start: &Start, begin: Time) -> Result<Entry, String> {
        let port = start.ports.get(&entry.port).ok_or_else(|| format!("this part has no port {}", entry.port))?;
        fits(&entry.does, port.line.as_ref()).map_err(|why| format!("on the port {} it sends {why}", entry.port))?;
        Ok(Entry { port: entry.port.clone(), times: Times::new(entry.when.as_ref(), begin)?, does: entry.does.clone() })
    }
}

impl StandIn {
    fn begin(&mut self, start: &Start) -> Result<Done, String> {
        let Some(Payload::StandIn { entries }) = &start.payload else {
            return Err("this part needs the list of a stand-in, and it did not get one".into());
        };
        let begin = after(start.at, start.start_offset).ok_or("its start offset lies after the longest possible run")?;
        for (name, entry) in entries {
            self.entries.push(Entry::new(entry, start, begin).map_err(|why| format!("the entry {name}: {why}"))?);
        }
        self.ports = start.ports.iter().map(|(name, spec)| (name.clone(), Port::new(spec))).collect();
        self.change(&start.changes, start.at);
        Ok(self.turn(start.part, start.at))
    }

    fn change(&mut self, changes: &[Change], now: Time) {
        for change in changes {
            if let Change::Port { port, change: PortChange::Plug { inside } } = change {
                if let Some(port) = self.ports.get_mut(port) {
                    port.plug(*inside, now);
                }
            }
        }
    }

    /// First the ends that are due, then the list: what is asked in the instant in which another request ends is a first one again.
    fn turn(&mut self, part: PartId, now: Time) -> Done {
        let mut done = Done::new(part, Next::OnlyOnArrival);
        for port in self.ports.values_mut() {
            port.end_what_is_due(now);
        }
        for Entry { port: name, times, does } in &mut self.entries {
            if !times.take(now) {
                continue;
            }
            // The start looked whether the port is there
            let Some(port) = self.ports.get_mut(name) else { continue };
            let offer = match does {
                StandInDoes::Bytes(data) => Offer::Bytes(data.clone()),
                StandInDoes::Can(frame) => Offer::Can(frame.clone()),
                StandInDoes::Ethernet { frame } => Offer::ethernet(&*frame.data),
                StandInDoes::Level(level) => {
                    if let Some(pin) = &mut port.pin {
                        pin.level = *level;
                    }
                    Offer::level(*level)
                }
                StandInDoes::Request { address, write, read } => {
                    self.number = self.number.wrapping_add(1);
                    let id = Count::from(self.number);
                    port.asked.push(Asked { id, end: port.end_of_the_next(now) });
                    Offer::Request(OfferedRequest::new(id, *address, &*write.data, *read))
                }
                _ => continue,
            };
            port.sent += offer.amount();
            done.sent.push(Sending::new(&**name, now, offer));
        }
        self.say(&mut done, now);
        let ends = self.ports.values().flat_map(|port| &port.asked).filter_map(|asked| asked.end.here());
        if let Some(wake) = self.entries.iter().filter_map(|entry| entry.times.next()).chain(ends).min() {
            done.next = Next::Wake(wake);
        }
        done
    }

    fn say(&mut self, done: &mut Done, now: Time) {
        for (name, port) in &self.ports {
            for (what, n) in [("sent", port.sent), ("received", port.received), ("errors", port.errors)] {
                self.shown.say(done, now, &format!("{name}.{what}"), count(n));
            }
            if let Some(pin) = &port.pin {
                let word = match pin.level {
                    Level::High => "high",
                    Level::Low => "low",
                    _ => "open",
                };
                self.shown.say(done, now, &format!("{name}.level"), word.into());
            }
        }
    }
}

impl Part for StandIn {
    fn start(&mut self, start: &Start) -> Result<Turn, Refuse> {
        *self = StandIn::default();
        let done = self.begin(start);
        started(start, done)
    }

    fn advance(&mut self, advance: &Advance) -> Turn {
        self.change(&advance.changes, advance.time);
        for Arrival { port, item, .. } in &advance.arrivals {
            if let Some(port) = self.ports.get_mut(port) {
                port.receive(item);
            }
        }
        advanced(advance, Ok(self.turn(advance.part, advance.time)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mm_contract::I2cLine;
    use mm_types::BitRate;

    /// 100 kHz: nobody answers after 110,000 ns, and a second request is refused after 1,000.
    fn port() -> Port {
        Port::new(&PortSpec::new("i2c", true, Some(Line::I2c(I2cLine::controller(BitRate::new(100_000).unwrap())))))
    }

    fn asks(port: &mut Port, now: u64) -> End {
        let now = Time::new(now).unwrap();
        port.end_what_is_due(now);
        let end = port.end_of_the_next(now);
        port.asked.push(Asked { id: Count::from(now.ns() as u32), end });
        end
    }

    /// The third request comes after the end of the first one and before the end of the second one, which was refused.
    #[test]
    fn a_refused_request_keeps_no_port_busy() {
        let mut port = port();
        let at = |ns| Time::new(ns).unwrap();
        port.plug(false, Time::ZERO);
        assert!(asks(&mut port, 0) == End::Here(at(110_000)));
        assert!(asks(&mut port, 109_500) == End::RefusedHere(at(110_500)));
        assert!(asks(&mut port, 110_200) == End::Here(at(220_200)));
        port.end_what_is_due(at(220_200));
        assert_eq!((port.errors, port.asked.len()), (3, 0));
    }

    /// The plug is back, but the first request has not ended: the link refuses the next one, and a second pull changes nothing for that.
    #[test]
    fn busy_also_when_the_plug_is_back() {
        let mut port = port();
        let at = |ns| Time::new(ns).unwrap();
        assert!(asks(&mut port, 0) == End::Link);
        port.plug(false, at(10_000));
        port.plug(true, at(20_000));
        assert!(asks(&mut port, 119_999) == End::Refused);
        port.plug(false, at(119_999));
        assert!(port.asked[0].end == End::Here(at(120_000)) && port.asked[1].end == End::Refused);
        port.plug(true, at(119_999));
        assert!(asks(&mut port, 120_000) == End::Link, "free in the instant of the end");
        // The word of the link about the refused one still has its request
        assert!(port.ended(Count::from(119_999_u32), Status::QueueFull));
        assert_eq!((port.errors, port.asked.len()), (2, 1));
    }
}
