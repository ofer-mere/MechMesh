//! A network cable between two sockets. The two directions know nothing of each other.
//!
//! - **Time on the wire** (one division for each frame, rule 5.1): 8 bytes in front, the frame filled up to 60 bytes, 4 bytes of check sum. Then the
//!   port is busy for 12 more byte times. The speed is the lower one of the two sockets, and `rate_limit` lowers it.
//! - A frame keeps the values that hold when the port gets it, also if it waits there: loss, delay and speed (rule 2). So its whole way is
//!   known at once.
//! - **Lost by luck:** one draw for each frame. It is sent all the same, and uses its place in the queue and its time on the wire.
//! - **Cut:** what is on its way is lost, with an `rx` that says so when it would have arrived; what waits in a port or is offered during the cut is
//!   a drop. The plug of a port: the same for what this port sends, and what is on its way to it is lost, also if the plug is back in
//!   time. What the other port sends meanwhile gets the wire and is lost at the end of it.
//! - **A socket that gets its power** takes a frame only if the first bit reaches it later. Nobody sends again what it missed.
//! - Both plugs notice when the cable stops to work, and when it works again: a cut, a plug, or the power of the other end.
//! - Nothing overtakes, also when the delay gets shorter.
//!
//! The setting `length` is accepted and changes nothing: the smallest delay of the link type stands for the way along the cable.
//!
//! Not modelled: how two sockets agree on a speed (the time without a link after plugging in), damaged frames, pause frames, and frames
//! above 1514 bytes.

use crate::common::{self, Contact, Words, number};
use mm_contract::{
    ChangeError, Counters, Data, Delivery, Dropped, Ethernet, Item, LONGEST_ETHERNET_FRAME, Leg, Line, Link, LinkChange, LinkError, LinkFacts, LinkSpec, Offer, PortName, PortSpec,
    Report, Sent, Value, What, Why,
};
use mm_types::{BitRate, Count, Seed, Share, Time, TooLate, span};
use std::collections::{BTreeMap, VecDeque};

/// The bytes before a frame, which no part sees (RFC 5180, appendix A.1).
const IN_FRONT: u64 = 8;
/// The quiet time behind a frame, in bytes (the same place).
const PAUSE: u64 = 12;
/// 14 bytes in front and at least 46 of content (RFC 894). A shorter frame is filled up.
const SHORTEST: u64 = 60;
const CHECK_SUM: u64 = 4;

/// As [`make`](crate::make).
pub fn make(spec: &LinkSpec, ends: &[(PortName, PortSpec)], seed: &Seed) -> Result<Box<dyn Link>, String> {
    Ok(Box::new(Cable::new(spec, ends, seed)?))
}

struct Cable {
    /// `the network cable uplink`, for sentences.
    link: String,
    /// The full name of the link, for the luck.
    name: String,
    seed: Seed,
    smallest: u64,
    /// The lower one of the two sockets.
    rate: BitRate,
    cut: bool,
    /// In the order of their names. What end 0 sends goes to end 1, and the other way round.
    ends: [End; 2],
    drops: Vec<Dropped>,
    count: u64,
    delivered: u64,
    lost: u64,
}

/// One socket, with everything that it sends.
struct End {
    name: PortName,
    contact: Contact,
    /// How many bytes of frames may wait, the one on the wire included.
    room: Option<u64>,
    /// For what this end sends from now on.
    delay: u64,
    loss: Share,
    limit: Option<BitRate>,
    /// How many frames this end has offered: the count for the luck.
    offered: u64,
    /// Frames that wait for the wire. Their times are known.
    waiting: VecDeque<Frame>,
    /// Frames that have the wire or have left it.
    going: VecDeque<Frame>,
    /// The end and the length of each frame that has not left the port.
    places: VecDeque<(Time, u64)>,
    /// The sum of these lengths.
    taken: u64,
    /// When the port is free after the last frame that has begun, and after the last one that waits.
    begun_until: Time,
    free: Time,
    dropped: u64,
    says: Words,
}

struct Frame {
    n: Count,
    offered: Time,
    data: Data,
    on_wire: OnWire,
    arrives: Time,
    lost: bool,
}

/// The times of a frame at the sender.
struct OnWire {
    starts: Time,
    ends: Time,
    /// When the next one can begin.
    free: Time,
}

fn on_wire(starts: Time, length: u64, rate: BitRate) -> Result<OnWire, TooLate> {
    let bytes = IN_FRONT + length.max(SHORTEST) + CHECK_SUM;
    Ok(OnWire { starts, ends: starts.after(span(8 * bytes, rate)?)?, free: starts.after(span(8 * (bytes + PAUSE), rate)?)? })
}

/// The value of `rate_limit`. None: above every speed that a socket can have.
fn limit(value: &Value) -> Result<Option<BitRate>, String> {
    let Value::Decimal(rate) = value else { return Err("a speed must be given as an exact decimal, in bits a second".into()) };
    let rate = rate.get();
    if rate <= 0.into() {
        return Err("nothing could ever leave; to stop a link, cut it".into());
    }
    if !rate.fract().is_zero() {
        return Err("a speed must be a whole number of bits a second".into());
    }
    Ok(u64::try_from(rate).ok().and_then(|rate| BitRate::new(rate).ok()))
}

impl End {
    fn takes(&mut self, key: &str, value: &Value, smallest: u64) -> Result<bool, String> {
        match key {
            "delay" => self.delay = common::delay(value, smallest)?,
            "loss" => self.loss = common::share(value)?,
            "rate_limit" => self.limit = limit(value)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// How many bytes stand in this port at `t`.
    fn places_at(&mut self, t: Time) -> u64 {
        while let Some((_, length)) = self.places.front().filter(|p| p.0 <= t) {
            self.taken -= length;
            self.places.pop_front();
        }
        self.taken
    }

    /// Everything that is on its way is lost.
    fn lose(&mut self) {
        self.going.iter_mut().for_each(|f| f.lost = true);
    }

    /// Takes out what has not begun to leave.
    fn clear(&mut self) -> Vec<Count> {
        for _ in &self.waiting {
            self.taken -= self.places.pop_back().map_or(0, |p| p.1);
        }
        self.free = self.begun_until;
        self.waiting.drain(..).map(|f| f.n).collect()
    }
}

impl Cable {
    fn new(spec: &LinkSpec, ends: &[(PortName, PortSpec)], seed: &Seed) -> Result<Cable, String> {
        let link = format!("the network cable {}", spec.name);
        common::refuse_the_unknown(spec, &link, &["length"])?;
        let [a, b] = ends else { return Err(format!("{link} must join two ports, not {}", ends.len())) };
        if a.0 == b.0 {
            return Err(format!("{link} joins {} to itself", a.0));
        }
        let line = |(name, port): &(PortName, PortSpec)| match &port.line {
            Some(Line::Ethernet(line)) => Ok(line.clone()),
            _ => Err(format!("{link} ends at {name}, which has no network settings")),
        };
        let (rate, smallest) = (line(a)?.rate.min(line(b)?.rate), spec.smallest_delay_ns.get());
        let end = |port: &(PortName, PortSpec)| -> Result<End, String> {
            let mut end = End {
                name: port.0.clone(),
                contact: Contact::new(),
                room: line(port)?.queue_bytes.map(Count::get),
                delay: 0,
                loss: Share::NONE,
                limit: None,
                offered: 0,
                waiting: VecDeque::new(),
                going: VecDeque::new(),
                places: VecDeque::new(),
                taken: 0,
                begun_until: Time::ZERO,
                free: Time::ZERO,
                dropped: 0,
                says: Words::new(),
            };
            end.takes("delay", &0_u32.into(), smallest).map_err(|why| common::bad(&link, "delay", &why))?;
            common::conditions(spec, &link, |key, value| end.takes(key, value, smallest))?;
            Ok(end)
        };
        let (a, b) = if a.0 < b.0 { (a, b) } else { (b, a) };
        let ends = [end(a)?, end(b)?];
        Ok(Cable { name: spec.name.clone(), seed: seed.clone(), smallest, rate, cut: false, ends, drops: vec![], count: 0, delivered: 0, lost: 0, link })
    }

    fn end(&self, port: &PortName) -> Option<usize> {
        self.ends.iter().position(|e| e.name == *port)
    }

    /// Whether the plugs show that the cable works.
    fn up(&self) -> bool {
        !self.cut && self.ends.iter().all(|e| e.contact.there())
    }

    fn tell(&mut self, now: Time, end: usize, up: bool) {
        let end = &mut self.ends[end];
        if end.contact.powered() {
            end.says.add(now, self.smallest, What::Up(up));
        }
    }

    fn drop(&mut self, end: usize, n: Count, why: Why) {
        self.lost += 1;
        self.drops.push(Dropped::new(n, self.ends[end].name.clone(), why));
    }

    fn drop_what_waits(&mut self, end: usize, why: Why) {
        for n in self.ends[end].clear() {
            self.drop(end, n, why);
        }
    }

    fn plan(&self, end: usize, at: Time, starts: Time, length: u64) -> Result<(OnWire, Time), TooLate> {
        let from = &self.ends[end];
        let on_wire = on_wire(starts, length, from.limit.map_or(self.rate, |limit| limit.min(self.rate)))?;
        let arrives = on_wire.ends.after(self.smallest + from.delay)?;
        // What this port says about a full queue must have a time too
        at.after(self.smallest)?;
        Ok((on_wire, arrives))
    }
}

impl Link for Cable {
    fn facts(&self) -> LinkFacts {
        let mut facts = LinkFacts::new(self.smallest + self.ends[0].delay.min(self.ends[1].delay));
        facts.ports_notice_cut = true;
        facts
    }

    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        let i = self.end(from).ok_or_else(|| LinkError::NotMyPort(from.clone()))?;
        let fault = |why: String| Err(LinkError::AtFault { port: from.clone(), why });
        let Offer::Ethernet(frame) = item else { return fault("sent something that is not a network frame, and a network cable carries only frames".into()) };
        let length = frame.frame.data.len();
        if length > LONGEST_ETHERNET_FRAME {
            return fault(format!("sent a frame of {length} bytes, and the longest one has {LONGEST_ETHERNET_FRAME}"));
        }
        let length = length as u64;
        let starts = self.ends[i].free.max(at);
        let taken = self.ends[i].places_at(at) + length;
        let good = !self.cut && self.ends[i].contact.there();
        let full = self.ends[i].room.is_some_and(|room| taken > room);
        // Alone on the wire this frame may be in time when it is not behind all the others
        let planned = match self.plan(i, at, if good && !full { starts } else { at }, length) {
            Ok(planned) => planned,
            Err(_) if starts > at && self.plan(i, at, at, length).is_ok() => {
                return fault(format!("sends faster than the cable carries: {} frames wait already", self.ends[i].waiting.len()));
            }
            Err(late) => return Err(late.into()),
        };

        let n = number(self.count);
        self.count += 1;
        let end = &mut self.ends[i];
        let lost = end.loss != Share::NONE && self.seed.for_link(&self.name, "loss", &from.to_string(), end.offered, None).hits(end.loss);
        end.offered += 1;
        if !good {
            let why = if end.contact.powered() { Why::Cut } else { Why::NoPower };
            self.drop(i, n, why);
        } else if full {
            end.dropped += 1;
            end.says.refused(at, self.smallest);
            self.drop(i, n, Why::QueueFull);
        } else {
            let (on_wire, arrives) = planned;
            // Nothing overtakes on a cable. What broke off when the port lost its power does not hold up the next frame
            let before = end.waiting.back().or(end.going.iter().rev().find(|f| !f.lost));
            let arrives = before.map_or(arrives, |f| arrives.max(f.arrives));
            end.places.push_back((on_wire.ends, length));
            end.taken = taken;
            end.free = on_wire.free;
            end.waiting.push_back(Frame { n, offered: at, data: frame.frame.clone(), on_wire, arrives, lost });
        }
        Ok(())
    }

    fn decide(&mut self, t: Time, out: &mut Vec<Sent>) {
        for i in 0..2 {
            let to = self.ends[1 - i].name.clone();
            let somebody = self.ends[1 - i].contact.inside;
            let end = &mut self.ends[i];
            while end.waiting.front().is_some_and(|f| f.on_wire.starts == t) {
                let Some(mut frame) = end.waiting.pop_front() else { break };
                frame.lost |= !somebody;
                end.begun_until = frame.on_wire.free;
                let item = Item::Ethernet(Ethernet::new(frame.data.clone(), t, frame.on_wire.ends));
                out.push(Sent::new(frame.n, end.name.clone(), item, vec![Leg::new(to.clone(), frame.arrives)]));
                let place = end.going.partition_point(|f| f.arrives <= frame.arrives);
                end.going.insert(place, frame);
            }
        }
    }

    fn next(&self) -> Option<Time> {
        let of = |e: &End| [e.waiting.front().map(|f| f.on_wire.starts), e.going.front().map(|f| f.arrives), e.says.next()];
        self.ends.iter().flat_map(of).flatten().min()
    }

    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>) {
        for i in 0..2 {
            while self.ends[i].going.front().is_some_and(|f| f.arrives == t) {
                let Some(Frame { n, offered, data, on_wire, lost, .. }) = self.ends[i].going.pop_front() else { break };
                let (from, to) = (&self.ends[i], &self.ends[1 - i]);
                // As long on the wire at the receiver as at the sender. The arrival is not before the end, so there is room
                let starts = on_wire.starts.after(t.ns() - on_wire.ends.ns()).unwrap_or(t);
                let (items, lost) = if lost || !to.contact.hears(starts) {
                    self.lost += 1;
                    (vec![], vec![0])
                } else {
                    self.delivered += 1;
                    (vec![Item::Ethernet(Ethernet::new(data, starts, t))], vec![])
                };
                out.push(Delivery::new(n, from.name.clone(), to.name.clone(), offered, items, lost));
            }
        }
    }

    fn report(&mut self, t: Time, out: &mut Vec<Report>) {
        for end in &mut self.ends {
            end.says.say(t, &end.name, out);
        }
    }

    fn drops(&mut self, _t: Time, out: &mut Vec<Dropped>) {
        self.drops.sort_by_key(|d| d.n);
        out.append(&mut self.drops);
    }

    fn counters(&self) -> Counters {
        let in_flight = self.count - self.delivered - self.lost;
        Counters::new(number(self.delivered), number(self.lost), number(in_flight)).expect("fewer frames than 2^53")
    }

    fn change(&mut self, t: Time, change: &LinkChange) -> Result<(), ChangeError> {
        self.can_change(change)?;
        let was_up = self.up();
        match change {
            LinkChange::Cut | LinkChange::Restore => {
                let cut = *change == LinkChange::Cut;
                if std::mem::replace(&mut self.cut, cut) == cut {
                    return Ok(());
                }
                if cut {
                    for i in 0..2 {
                        self.ends[i].lose();
                        self.drop_what_waits(i, Why::Cut);
                    }
                }
                let up = self.up();
                (0..2).for_each(|i| self.tell(t, i, up));
            }
            LinkChange::Plug { port, inside } => {
                let Some(i) = self.end(port).filter(|i| self.ends[*i].contact.plug(*inside)) else { return Ok(()) };
                if !inside {
                    self.ends.iter_mut().for_each(End::lose);
                    self.drop_what_waits(i, Why::Cut);
                }
                self.tell_both(t, i, *inside, was_up);
            }
            LinkChange::Power { port, on } => {
                let Some(i) = self.end(port).filter(|i| self.ends[*i].contact.power(t, *on)) else { return Ok(()) };
                if !on {
                    self.drop_what_waits(i, Why::NoPower);
                    let end = &mut self.ends[i];
                    // A frame whose last bit leaves in this very instant breaks off too
                    end.going.iter_mut().filter(|f| f.on_wire.ends >= t).for_each(|f| f.lost = true);
                    end.places.clear();
                    end.says.forget();
                    (end.taken, end.begun_until, end.free) = (0, t, t);
                }
                self.tell_both(t, i, *on, was_up);
            }
            LinkChange::Set { key, value, from } => {
                let from = common::sender(&self.link, from.as_ref())?;
                for end in self.ends.iter_mut().filter(|e| from.is_none_or(|from| e.name == *from)) {
                    end.takes(key, value, self.smallest).map_err(ChangeError::new)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError> {
        let known = |port: &PortName| self.end(port).map(|_| ()).ok_or_else(|| common::no_such_port(&self.link, port));
        match change {
            LinkChange::Cut | LinkChange::Restore => Ok(()),
            LinkChange::Plug { port, .. } | LinkChange::Power { port, .. } => known(port),
            LinkChange::Set { key, value, from } => {
                common::sender(&self.link, from.as_ref())?.map_or(Ok(()), known)?;
                let value = match key.as_str() {
                    "delay" => common::delay(value, self.smallest).map(|_| ()),
                    "loss" => common::share(value).map(|_| ()),
                    "rate_limit" => limit(value).map(|_| ()),
                    _ => return Err(common::no_such_key(&self.link, key)),
                };
                value.map_err(|why| ChangeError::new(common::bad(&self.link, key, &why)))
            }
            LinkChange::PortValue { key, .. } => Err(common::no_such_key(&self.link, key)),
            _ => Err(ChangeError::new(format!("{} cannot be changed in this way", self.link))),
        }
    }

    fn outputs(&self, _t: Time, out: &mut BTreeMap<String, Value>) {
        out.insert("up".into(), Value::Switch(!self.cut));
        for end in &self.ends {
            out.insert(format!("{}.dropped", end.name), common::whole(end.dropped));
        }
    }
}

impl Cable {
    /// The plug or the power of one end came or went. This end hears what holds now if it came back, or `down` if its plug went; the other one hears only
    /// what is new.
    fn tell_both(&mut self, t: Time, end: usize, came: bool, was_up: bool) {
        let up = self.up();
        if came || was_up {
            // `tell` says nothing to a port without power
            self.tell(t, end, up);
        }
        if up != was_up {
            self.tell(t, 1 - end, up);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::{Do, make, play, plug, power};
    use mm_contract::EthernetLine;

    fn frame(from: &'static str, first: u8) -> Do {
        let mut data = vec![0; 60];
        data[0] = first;
        Do::Offer(from, Offer::ethernet(data))
    }

    /// 100 Mbit/s: a short frame has 5,760 ns on the wire and arrives after 6,760.
    fn run(delay: u32, list: Vec<(u64, Do)>) -> Vec<String> {
        let line = || PortSpec::new("eth", true, Some(Line::Ethernet(EthernetLine::new(BitRate::new(100_000_000).unwrap(), "02:00:00:00:00:01"))));
        let mut link = make("ethernet-wire", |spec| drop(spec.conditions.insert("delay".into(), delay.into())), &[("a.eth", line()), ("b.eth", line())]);
        play(&mut *link, list, |_| None, 1_000_000_000)
    }

    /// A frame that broke off with its sender does not hold up what the port sends after its restart.
    #[test]
    fn after_a_power_loss_the_port_begins_anew() {
        let shorter = Do::Change(LinkChange::Set { key: "delay".into(), value: 0_u32.into(), from: None });
        let list = vec![(0, frame("a.eth", 1)), (1_000, power("a.eth", false)), (2_000, power("a.eth", true)), (2_000, shorter), (2_000, frame("a.eth", 2))];
        assert_eq!(run(50_000, list), ["2000 b.eth says Up(false)", "3000 a.eth says Up(true)", "3000 b.eth says Up(true)", "8760 b.eth frame 2", "56760 b.eth lost"]);
    }

    /// Both ends see the cable stop, and what was on its way is lost also if the plug is back in time.
    #[test]
    fn a_short_pull_of_the_plug() {
        let list = vec![(0, frame("a.eth", 1)), (1_000, plug("b.eth", false)), (2_000, plug("b.eth", true))];
        let lines = run(0, list);
        assert_eq!(lines.last().map(String::as_str), Some("6760 b.eth lost"));
        assert_eq!(lines.iter().filter(|l| l.contains("Up")).count(), 4);
    }

    /// The first bit reaches the other end at 1,000 ns, or 50,000 later with that delay. Nobody sends again what a socket without power missed.
    #[test]
    fn a_socket_that_starts_inside_a_frame() {
        let last = |delay, on| run(delay, vec![(0, frame("a.eth", 1)), (100, power("b.eth", false)), (on, power("b.eth", true))]).pop().unwrap();
        for (delay, on, end) in [(0, 999, "6760 b.eth frame 1"), (0, 1_000, "6760 b.eth lost"), (50_000, 50_999, "56760 b.eth frame 1"), (50_000, 51_000, "56760 b.eth lost")] {
            assert_eq!(last(delay, on), end);
        }
    }

    /// Without a limit nothing is refused.
    #[test]
    fn a_socket_without_a_limit() {
        let lines = run(0, (0..200).map(|i| (0, frame("a.eth", i))).collect());
        assert!(lines.len() == 200 && lines.iter().enumerate().all(|(i, l)| l.ends_with(&format!("frame {i}"))), "{lines:?}");
    }
}
