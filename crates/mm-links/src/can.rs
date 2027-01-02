//! A CAN bus: every port hears every frame, and the lowest identifier goes first. Classic data frames with 11 bits of identifier.
//!
//! - **Time on the bus** (one division for each moment, rule 5.1): S bits with the stuff bits of this very content, see
//!   [`stuffed_bits`](mm_types::can::stuffed_bits), then 10 more, then a pause of 3. A receiver takes the frame one bit before its end (Bosch,
//!   CAN specification 2.0, part 5), so it arrives after S + 9 bits and the smallest delay. The bus is free after S + 13, and never before the arrival.
//! - **Who is next,** when the bus gets free: the lowest identifier. The bus itself cannot decide between two ports with the same one, so
//!   MechMesh takes the frame that was offered first and then the name of the port, and counts it in `same_identifier`.
//! - **Nothing is lost on the way.** A port sends a frame again until somebody has taken it: after a disturbed attempt (fault `disturbed`, one draw for
//!   each attempt, S + 20 bits), or when no listener is left, also by a cut or by the plug of the sender. That takes the same time, because then the
//!   sender misses the acknowledge. So does a frame whose sender loses its power in the middle, and that one is lost.
//!   A frame that never arrives was dropped in its port.
//! - **`resent`** counts each attempt that begins again, whatever made the one before it fail. An attempt that only waits is not counted.
//! - **Listeners** are the ports with the same bit rate whose plug is inside and that have power. A frame begins only if there is one. One that
//!   goes away in the middle has a lost arrival if another one has taken the frame, also if it is back before the end: nobody can take a frame
//!   without its beginning. Who listens is fixed when the frame begins: a port that comes after that gets nothing, also before the first bit can
//!   have reached it. A listener that loses its power and has it again before the first bit reaches it still takes the frame; its plug must be
//!   inside from the begin on.
//! - **The queue of a port** holds its waiting frames and the one on the bus until that one has arrived. With `replace` a frame throws away
//!   what waits in the same port with the same identifier, but never the one on the bus.
//! - **Cut:** all ports are alone; frames wait. **A port unplugged:** its frames wait too, and what it offers then is dropped. **Without
//!   power:** what waits is dropped, and the frame on the bus is lost with an arrival that says so.
//!
//! The setting `length` is accepted and changes nothing: the smallest delay of the link type stands for the way along the wires.
//!
//! Not modelled: what a port with another bit rate does to the frames of the others, error counters and bus off, the attempts of a port that is alone,
//! two frames with the same identifier that destroy each other, a bus cut into two halves that go on, termination.

use crate::common::{self, Contact, Words, number};
use mm_contract::{
    Can, ChangeError, Counters, Delivery, Dropped, Item, Leg, Line, Link, LinkChange, LinkError, LinkFacts, LinkSpec, Offer, OfferedCan, PortName, PortSpec, Report, Sent, Value,
    Why,
};
use mm_types::can::{PAUSE_BITS, TAIL_BITS, stuffed_bits};
use mm_types::{BitRate, Count, Decimal, Seed, Share, Time, TooLate, span};
use std::collections::{BTreeMap, VecDeque};

/// What a damaged attempt takes after its S bits. A choice: all receivers find a wrong check sum. Then 2 bits (end of the check sum, acknowledge), 7 for
/// the error flags, which overlap (Bosch 6.1 and 6.2), 8 for the error delimiter and 3 for the pause.
const DAMAGED_BITS: u64 = 20;
/// The time over which `load` is taken.
const SECOND: u64 = 1_000_000_000;

/// As [`make`](crate::make).
pub fn make(spec: &LinkSpec, ends: &[(PortName, PortSpec)], seed: &Seed) -> Result<Box<dyn Link>, String> {
    Ok(Box::new(Bus::new(spec, ends, seed)?))
}

struct Bus {
    /// `the CAN bus motors`, for sentences.
    link: String,
    /// The full name of the link, for the luck.
    name: String,
    seed: Seed,
    smallest: u64,
    cut: bool,
    /// In the order of their names.
    nodes: Vec<Node>,
    waiting: Vec<Frame>,
    wire: Option<OnWire>,
    /// From when on the next frame can begin.
    free: Time,
    /// When a waiting frame may be able to begin. Decided anew in each `decide`.
    decides: Option<Time>,
    load: Load,
    drops: Vec<Dropped>,
    count: u64,
    delivered: u64,
    lost: u64,
    resent: u64,
    same_identifier: u64,
}

struct Node {
    name: PortName,
    contact: Contact,
    rate: BitRate,
    room: u64,
    disturbed: Share,
    /// How often this port has begun a frame: the count for the luck.
    attempts: u64,
    dropped: u64,
    says: Words,
}

struct Frame {
    n: Count,
    from: usize,
    offered: Time,
    frame: OfferedCan,
    attempt: u32,
}

struct OnWire {
    frame: Frame,
    times: Times,
    /// The bus finds the frame damaged.
    damaged: bool,
    /// The sender lost its power in the middle.
    broken: bool,
    /// The sender lost its power behind its last bit, so there is no port any more in which the frame could wait again.
    orphan: bool,
    /// The listeners at the begin.
    to: Vec<usize>,
    /// Those of them whose plug was out since then.
    pulled: Vec<usize>,
}

impl OnWire {
    /// When this attempt is decided.
    fn next(&self) -> Time {
        if self.damaged && !self.broken { self.times.free_damaged } else { self.times.arrives }
    }
}

#[derive(Clone, Copy)]
struct Times {
    starts: Time,
    ends: Time,
    arrives: Time,
    free: Time,
    free_damaged: Time,
}

impl Times {
    fn new(starts: Time, stuffed: u64, rate: BitRate, smallest: u64) -> Result<Times, TooLate> {
        let after = |bits: u64| starts.after(span(stuffed + bits, rate)?);
        let tail = u64::from(TAIL_BITS);
        let arrives = after(tail - 1)?.after(smallest)?;
        Ok(Times { starts, ends: after(tail)?, arrives, free: after(tail + u64::from(PAUSE_BITS))?.max(arrives), free_damaged: after(DAMAGED_BITS)? })
    }

    /// Behind the end of every run.
    fn never(starts: Time) -> Times {
        Times { starts, ends: Time::MAX, arrives: Time::MAX, free: Time::MAX, free_damaged: Time::MAX }
    }
}

/// For how long the bus was not free, in each second. It keeps two seconds and no more.
struct Load {
    /// The second and the busy nanoseconds in it.
    seconds: VecDeque<(u64, u64)>,
    /// The last frame. It may still go on.
    last: (Time, Time),
}

impl Load {
    fn new() -> Load {
        Load { seconds: VecDeque::new(), last: (Time::ZERO, Time::ZERO) }
    }

    /// The bus is busy from now on, until `to`.
    fn begins(&mut self, now: Time, to: Time) {
        let (mut from, end) = (self.last.0.ns(), self.last.1.ns());
        while from < end {
            let second = from / SECOND;
            let until = end.min((second + 1) * SECOND);
            match self.seconds.back_mut() {
                Some((last, sum)) if *last == second => *sum += until - from,
                _ => self.seconds.push_back((second, until - from)),
            }
            from = until;
        }
        self.seconds.retain(|s| s.0 + 1 >= now.ns() / SECOND);
        self.last = (now, to);
    }

    /// The share of the last whole second, or of the time since 0 as long as there is none.
    fn at(&self, t: Time) -> Decimal {
        let second = t.ns() / SECOND;
        let (from, to) = if second == 0 { (0, t.ns()) } else { ((second - 1) * SECOND, second * SECOND) };
        let before: u64 = self.seconds.iter().filter(|s| s.0 == from / SECOND).map(|s| s.1).sum();
        let last = self.last.1.ns().min(to).saturating_sub(self.last.0.ns().max(from));
        Decimal::from(before + last) / Decimal::from((to - from).max(1))
    }
}

impl Bus {
    fn new(spec: &LinkSpec, ends: &[(PortName, PortSpec)], seed: &Seed) -> Result<Bus, String> {
        let link = format!("the CAN bus {}", spec.name);
        if !spec.sends_again {
            return Err(format!("MechMesh cannot run {link}: its definition does not say that the ports send again what a cut destroys, and on a CAN bus they do"));
        }
        common::unknown_settings(spec, &link, &["length"])?;
        common::conditions(spec, &link, |_, _| Ok(false))?;
        let node = |(name, port): &(PortName, PortSpec)| match &port.line {
            Some(Line::Can(line)) => Ok(Node {
                name: name.clone(),
                contact: Contact::new(),
                rate: line.bitrate,
                room: line.longest_queue.get(),
                disturbed: Share::NONE,
                attempts: 0,
                dropped: 0,
                says: Words::new(),
            }),
            _ => Err(format!("{link} ends at {name}, which has no CAN settings")),
        };
        let mut nodes = ends.iter().map(node).collect::<Result<Vec<_>, _>>()?;
        nodes.sort_by(|a, b| a.name.cmp(&b.name));
        if let Some(twice) = nodes.windows(2).find(|pair| pair[0].name == pair[1].name) {
            return Err(format!("{link} joins {} twice", twice[0].name));
        }
        Ok(Bus {
            link,
            name: spec.name.clone(),
            seed: seed.clone(),
            smallest: spec.smallest_delay_ns.get(),
            cut: false,
            nodes,
            waiting: vec![],
            wire: None,
            free: Time::ZERO,
            decides: None,
            load: Load::new(),
            drops: vec![],
            count: 0,
            delivered: 0,
            lost: 0,
            resent: 0,
            same_identifier: 0,
        })
    }

    fn node(&self, port: &PortName) -> Option<usize> {
        self.nodes.iter().position(|n| n.name == *port)
    }

    fn listeners(&self, from: usize, t: Time) -> impl Iterator<Item = usize> + '_ {
        let rate = self.nodes[from].rate;
        self.nodes.iter().enumerate().filter(move |(i, n)| *i != from && n.rate == rate && n.contact.hears(t)).map(|(i, _)| i)
    }

    /// Could this frame begin at `t`, if the bus is free?
    fn ready(&self, frame: &Frame, t: Time) -> bool {
        self.nodes[frame.from].contact.there() && self.listeners(frame.from, t).next().is_some()
    }

    fn give_up(&mut self, n: Count, from: usize, why: Why) {
        self.lost += 1;
        self.drops.push(Dropped::new(n, self.nodes[from].name.clone(), why));
    }

    fn busy_until(&mut self, free: Time) {
        self.free = free;
        self.load.last.1 = free;
    }

    /// Nobody has acknowledged this attempt, so the sender signals an error: the bus is busy as after a damaged one. The frame waits in its port again.
    fn nobody_took(&mut self, wire: OnWire) {
        self.busy_until(wire.times.free_damaged);
        if wire.orphan {
            self.give_up(wire.frame.n, wire.frame.from, Why::NoPower);
        } else {
            self.again(wire.frame);
        }
    }

    fn again(&mut self, mut frame: Frame) {
        frame.attempt = frame.attempt.saturating_add(1);
        self.waiting.push(frame);
    }

    /// The sender is alone in the middle of its frame.
    fn break_off(&mut self) {
        if let Some(wire) = self.wire.take_if(|w| !w.broken) {
            self.nobody_took(wire);
        }
    }

    fn power_off(&mut self, t: Time, node: usize) {
        let mut gone: Vec<Count> = self.waiting.iter().filter(|f| f.from == node).map(|f| f.n).collect();
        self.waiting.retain(|f| f.from != node);
        // An attempt that all others have seen as damaged already is nothing on its way any more
        let failed = self.wire.take_if(|w| w.frame.from == node && w.damaged && !w.broken && w.times.arrives < t);
        gone.extend(failed.map(|w| w.frame.n));
        for n in gone {
            self.give_up(n, node, Why::NoPower);
        }
        if let Some(wire) = self.wire.as_mut().filter(|w| w.frame.from == node && !w.broken) {
            wire.broken = wire.damaged || wire.times.ends >= t;
            wire.orphan = !wire.broken;
            if wire.broken {
                // All others see a frame that breaks off
                let free = wire.times.free_damaged;
                self.busy_until(free);
            }
        }
        self.nodes[node].says.forget();
    }
}

impl Link for Bus {
    fn facts(&self) -> LinkFacts {
        let mut facts = LinkFacts::new(self.smallest);
        facts.sends_again = true;
        facts
    }

    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        let i = self.node(from).ok_or_else(|| LinkError::NotMyPort(from.clone()))?;
        let fault = |why: String| Err(LinkError::AtFault { port: from.clone(), why });
        let Offer::Can(frame) = item else { return fault("sent something that is not a CAN frame, and a CAN bus carries only these".into()) };
        if frame.extended {
            return fault("sent a frame with an identifier of 29 bits, and MechMesh has only those of 11 bits yet".into());
        }
        if frame.remote {
            return fault("sent a frame that asks for data (a remote frame), and MechMesh has only frames with data yet".into());
        }
        let stuffed = match stuffed_bits(frame.id, &frame.data.data) {
            Ok(bits) => bits.into(),
            Err(why) => return fault(format!("sent a frame that no classic CAN bus carries: {why}")),
        };
        // If it has to wait, a moment that cannot be written lies behind the end of every run
        Times::new(at, stuffed, self.nodes[i].rate, self.smallest)?;

        let n = number(self.count);
        self.count += 1;
        if !self.nodes[i].contact.there() {
            let why = if self.nodes[i].contact.powered() { Why::Cut } else { Why::NoPower };
            self.give_up(n, i, why);
            return Ok(());
        }
        if frame.replace {
            let old: Vec<Count> = self.waiting.iter().filter(|f| f.from == i && f.frame.id == frame.id).map(|f| f.n).collect();
            self.waiting.retain(|f| f.from != i || f.frame.id != frame.id);
            for old in old {
                self.give_up(old, i, Why::Replaced);
            }
        }
        let taken = self.waiting.iter().chain(self.wire.as_ref().map(|w| &w.frame)).filter(|f| f.from == i).count() as u64;
        if taken >= self.nodes[i].room {
            self.nodes[i].dropped += 1;
            self.nodes[i].says.refused(at, self.smallest);
            self.give_up(n, i, Why::QueueFull);
        } else {
            self.waiting.push(Frame { n, from: i, offered: at, frame: frame.clone(), attempt: 0 });
        }
        Ok(())
    }

    fn decide(&mut self, t: Time, out: &mut Vec<Sent>) {
        self.decides = None;
        if self.cut || self.wire.is_some() || self.waiting.is_empty() {
            return;
        }
        if self.free > t {
            self.decides = Some(self.free);
            return;
        }
        let claim = |f: &Frame| (f.frame.id, f.offered);
        let ready = |f: &&Frame| self.ready(f, t);
        // The nodes stand in the order of their names; within one port the older frame goes first
        let Some(first) = self.waiting.iter().filter(ready).min_by_key(|f| (claim(f), f.from, f.n)) else {
            // A port that gets its power now hears from the next nanosecond on
            self.decides = t.after(1).ok().filter(|next| self.waiting.iter().any(|f| self.ready(f, *next)));
            return;
        };
        let others = || self.waiting.iter().filter(ready).filter(|f| f.from != first.from && f.frame.id == first.frame.id);
        let mut tied: Vec<usize> = others().filter(|f| f.offered == first.offered).map(|f| f.from).collect();
        tied.sort_unstable();
        tied.dedup();
        self.same_identifier += u64::from(others().next().is_some());
        let n = first.n;
        let Some(place) = self.waiting.iter().position(|f| f.n == n) else { return };
        let frame = self.waiting.remove(place);
        self.resent += u64::from(frame.attempt > 0);

        let to: Vec<usize> = self.listeners(frame.from, t).collect();
        let node = &mut self.nodes[frame.from];
        let damaged = node.disturbed != Share::NONE && self.seed.for_link(&self.name, "disturbed", &node.name.to_string(), node.attempts, None).hits(node.disturbed);
        node.attempts += 1;
        let times = stuffed_bits(frame.frame.id, &frame.frame.data.data).ok().and_then(|s| Times::new(t, s.into(), node.rate, self.smallest).ok());
        let times = times.unwrap_or(Times::never(t));
        self.free = if damaged { times.free_damaged } else { times.free };
        self.load.begins(t, self.free);

        let item = Item::Can(Can::new(frame.frame.clone(), t, times.ends));
        let legs = to.iter().map(|i| Leg::new(self.nodes[*i].name.clone(), times.arrives)).collect();
        let mut sent = Sent::new(frame.n, self.nodes[frame.from].name.clone(), item, legs);
        sent.attempt = frame.attempt;
        sent.tied_with = tied.into_iter().map(|i| self.nodes[i].name.clone()).collect();
        out.push(sent);
        self.wire = Some(OnWire { frame, times, damaged, broken: false, orphan: false, to, pulled: vec![] });
    }

    fn next(&self) -> Option<Time> {
        self.nodes.iter().map(|n| n.says.next()).chain([self.decides, self.wire.as_ref().map(OnWire::next)]).flatten().min()
    }

    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>) {
        let Some(wire) = self.wire.take_if(|w| w.next() == t) else { return };
        if wire.damaged && !wire.broken {
            return self.again(wire.frame);
        }
        let late = |moment: Time| moment.after(self.smallest).unwrap_or(Time::MAX);
        let first_bit = late(wire.times.starts);
        let takes = |i: &usize| !wire.broken && !wire.pulled.contains(i) && self.nodes[*i].contact.hears(first_bit);
        let taken: Vec<bool> = wire.to.iter().map(takes).collect();
        if !wire.broken && !taken.contains(&true) {
            return self.nobody_took(wire);
        }
        let OnWire { frame, times, broken, to, .. } = wire;
        for (i, taken) in to.into_iter().zip(taken) {
            let (items, lost) = if taken { (vec![Item::Can(Can::new(frame.frame.clone(), first_bit, late(times.ends)))], vec![]) } else { (vec![], vec![0]) };
            out.push(Delivery::new(frame.n, self.nodes[frame.from].name.clone(), self.nodes[i].name.clone(), frame.offered, items, lost));
        }
        *(if broken { &mut self.lost } else { &mut self.delivered }) += 1;
    }

    fn report(&mut self, t: Time, out: &mut Vec<Report>) {
        for node in &mut self.nodes {
            node.says.say(t, &node.name, out);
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
        match change {
            LinkChange::Cut => {
                if !std::mem::replace(&mut self.cut, true) {
                    self.break_off();
                }
            }
            LinkChange::Restore => self.cut = false,
            LinkChange::Plug { port, inside } => {
                if let Some(out) = self.node(port).filter(|i| self.nodes[*i].contact.plug(*inside) && !inside) {
                    match &mut self.wire {
                        Some(wire) if wire.frame.from == out => self.break_off(),
                        Some(wire) => wire.pulled.push(out),
                        None => {}
                    }
                }
            }
            LinkChange::Power { port, on } => {
                if let Some(node) = self.node(port).filter(|i| self.nodes[*i].contact.power(t, *on) && !on) {
                    self.power_off(t, node);
                }
            }
            LinkChange::Set { value, from, .. } => {
                let share = common::share(value).map_err(ChangeError::new)?;
                let from = common::sender(&self.link, from.as_ref())?;
                self.nodes.iter_mut().filter(|n| from.is_none_or(|from| n.name == *from)).for_each(|n| n.disturbed = share);
            }
            _ => {}
        }
        Ok(())
    }

    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError> {
        let known = |port: &PortName| self.node(port).map(|_| ()).ok_or_else(|| common::no_such_port(&self.link, port));
        match change {
            LinkChange::Cut | LinkChange::Restore => Ok(()),
            LinkChange::Plug { port, .. } | LinkChange::Power { port, .. } => known(port),
            LinkChange::Set { key, value, from } if key == "disturbed" => {
                common::sender(&self.link, from.as_ref())?.map_or(Ok(()), known)?;
                common::share(value).map(|_| ()).map_err(|why| ChangeError::new(common::bad(&self.link, key, &why)))
            }
            LinkChange::Set { key, .. } | LinkChange::PortValue { key, .. } => Err(common::no_such_key(&self.link, key)),
            _ => Err(ChangeError::new(format!("{} cannot be changed in this way", self.link))),
        }
    }

    fn outputs(&self, t: Time, out: &mut BTreeMap<String, Value>) {
        out.insert("up".into(), Value::Switch(!self.cut));
        out.insert("load".into(), Value::Decimal(self.load.at(t).into()));
        out.insert("resent".into(), common::whole(self.resent));
        out.insert("same_identifier".into(), common::whole(self.same_identifier));
        for node in &self.nodes {
            out.insert(format!("{}.dropped", node.name), common::whole(node.dropped));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::{Do, make, play, plug, power, set};
    use mm_contract::CanLine;

    fn bus(names: &[&'static str]) -> Box<dyn Link> {
        let ends: Vec<_> = names.iter().map(|n| (*n, PortSpec::new("can", true, Some(Line::Can(CanLine::new(BitRate::new(500_000).unwrap(), number(10))))))).collect();
        make("can-bus", |spec| spec.sends_again = true, &ends)
    }

    fn frame(from: &'static str, id: u32) -> Do {
        Do::Offer(from, Offer::Can(OfferedCan::new(id, [])))
    }

    fn run(list: Vec<(u64, Do)>) -> Vec<String> {
        play(&mut *bus(&["a.can", "b.can", "c.can"]), list, |_| None, SECOND)
    }

    /// What was being sent at the power loss is never sent again, whatever comes after it.
    #[test]
    fn a_frame_without_a_sender_does_not_come_back() {
        let lost = |list: Vec<(u64, Do)>| {
            let lines = run(list);
            assert_eq!(lines.len(), 2, "{lines:?}");
            assert!(lines.iter().all(|l| l.ends_with("lost")), "{lines:?}");
        };
        let later =
            |what| vec![(0, frame("a.can", 0x123)), (20_000, power("a.can", false)), (30_000, what), (40_000, Do::Change(LinkChange::Restore)), (50_000, power("a.can", true))];
        lost(later(Do::Change(LinkChange::Cut)));
        lost(later(plug("a.can", false)));
        // The same for an attempt that would have failed
        let mut list = later(Do::Change(LinkChange::Restore));
        list.insert(0, (0, set("disturbed", Value::Decimal(Decimal::ONE.into()))));
        lost(list);
    }

    /// The error frame runs already, so all others know that nothing came.
    #[test]
    fn the_sender_loses_its_power_behind_a_failed_attempt() {
        let mut link = bus(&["a.can", "b.can"]);
        let all = set("disturbed", Value::Decimal(Decimal::ONE.into()));
        // 0x123 without data has at least 34 bits: the arrival would be at 43 bits and 1 us or a little later, the end of the failure at 54 or later
        let lines = play(&mut *link, vec![(0, all), (0, frame("a.can", 0x123)), (104_000, power("a.can", false))], |_| None, SECOND);
        assert_eq!((lines, link.counters().lost.get(), link.counters().in_flight.get()), (vec![], 1, 0));
    }

    /// 35 bits with the stuff bits at 500 kbit/s: the sender is gone at 20,000, and the next frame begins at 110,000, after 55 bits, as after every failure.
    #[test]
    fn the_sender_loses_its_power_in_the_middle() {
        let mut link = bus(&["a.can", "b.can", "c.can"]);
        let list = vec![(0, frame("a.can", 0x123)), (10_000, frame("b.can", 0x124)), (20_000, power("a.can", false))];
        let lines = play(&mut *link, list, |_| None, SECOND);
        let alone = run(vec![(110_000, frame("b.can", 0x124))]);
        assert_eq!((&lines[..2], lines.last(), lines.len()), (&["89000 b.can lost".into(), "89000 c.can lost".into()][..], alone.last(), 3));
        assert_eq!((link.counters().delivered.get(), link.counters().lost.get()), (1, 1));
    }

    /// The last bit has left, and then the sender loses its power and has it again. Nobody took the frame, and it does not come back from before the start.
    /// Here the way along the wires is longer than the end of a frame.
    #[test]
    fn a_frame_does_not_come_back_after_a_restart_of_its_sender() {
        let can = || PortSpec::new("can", true, Some(Line::Can(CanLine::new(BitRate::new(500_000).unwrap(), number(10)))));
        let set_up = |spec: &mut LinkSpec| (spec.sends_again, spec.smallest_delay_ns) = (true, 10_000_u32.into());
        let away = |last: u64| {
            let mut link = make("can-bus", set_up, &[("a.can", can()), ("b.can", can())]);
            let list =
                vec![(0, frame("a.can", 0x123)), (20_000, plug("b.can", false)), (21_000, plug("b.can", true)), (last, power("a.can", false)), (last + 1000, power("a.can", true))];
            let lines = play(&mut *link, list, |_| None, SECOND);
            (lines, link.counters().lost.get(), link.counters().in_flight.get())
        };
        // The arrival is at 98,000, after 44 bits and 10,000
        assert_eq!(away(92_000), (vec![], 1, 0));
        // In the middle: lost with an arrival that says so
        assert_eq!(away(50_000), (vec!["98000 b.can lost".into()], 1, 0));
    }

    /// 35 bits with the stuff bits at 1 Mbit/s, and 5 us along the wires: the last bit leaves at 45,000 and the frame arrives at 49,000.
    fn long_way(list: Vec<(u64, Do)>) -> (Vec<String>, u64, u64) {
        let can = || PortSpec::new("can", true, Some(Line::Can(CanLine::new(BitRate::new(1_000_000).unwrap(), number(10)))));
        let set_up = |spec: &mut LinkSpec| (spec.sends_again, spec.smallest_delay_ns) = (true, 5000_u32.into());
        let mut link = make("can-bus", set_up, &[("a.can", can()), ("b.can", can())]);
        let lines = play(&mut *link, [(0, frame("a.can", 0x123))].into_iter().chain(list).collect(), |_| None, SECOND);
        (lines, link.counters().delivered.get(), link.counters().lost.get())
    }

    /// The sender is gone in the middle, back behind the last bit, and gone again: the frame stays broken.
    #[test]
    fn a_broken_frame_stays_broken_when_its_sender_dies_again() {
        let off_on_off = vec![(20_000, power("a.can", false)), (46_000, power("a.can", true)), (48_000, power("a.can", false))];
        assert_eq!(long_way(off_on_off), (vec!["49000 b.can lost".into()], 0, 1));
    }

    /// In the very instant in which the last bit leaves, the sender is still in the middle. One nanosecond later the frame is whole.
    #[test]
    fn the_sender_loses_its_power_as_the_last_bit_leaves() {
        assert_eq!(long_way(vec![(45_000, power("a.can", false))]), (vec!["49000 b.can lost".into()], 0, 1));
        assert_eq!(long_way(vec![(45_001, power("a.can", false))]), (vec!["49000 b.can 123".into()], 1, 0));
    }

    /// A bus that also counts what anybody can count in the recording: each `tx` with an `attempt` of 1 or higher.
    struct Counted<'a>(Box<dyn Link>, &'a mut u64);

    impl Link for Counted<'_> {
        fn facts(&self) -> LinkFacts {
            self.0.facts()
        }
        fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
            self.0.offer(at, from, item)
        }
        fn decide(&mut self, t: Time, out: &mut Vec<Sent>) {
            self.0.decide(t, out);
            *self.1 += out.iter().filter(|sent| sent.attempt > 0).count() as u64;
        }
        fn next(&self) -> Option<Time> {
            self.0.next()
        }
        fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>) {
            self.0.deliver(t, out);
        }
        fn report(&mut self, t: Time, out: &mut Vec<Report>) {
            self.0.report(t, out);
        }
        fn drops(&mut self, t: Time, out: &mut Vec<Dropped>) {
            self.0.drops(t, out);
        }
        fn counters(&self) -> Counters {
            self.0.counters()
        }
        fn change(&mut self, t: Time, change: &LinkChange) -> Result<(), ChangeError> {
            self.0.change(t, change)
        }
        fn outputs(&self, t: Time, out: &mut BTreeMap<String, Value>) {
            self.0.outputs(t, out);
        }
    }

    /// Offers, noise, cuts, plugs and power in any order: at the end `resent` is what the recording shows.
    #[test]
    fn resent_is_the_number_of_attempts_that_began_again() {
        const PORTS: [&str; 3] = ["a.can", "b.can", "c.can"];
        let mut all = 0;
        for run in 0..2000_u64 {
            let mut state = run;
            let mut below = move |n: u64| {
                state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                (state >> 33) % n
            };
            let mut at = 0;
            let list = (0..30)
                .map(|_| {
                    at += below(60_000);
                    let port = PORTS[below(3) as usize];
                    let what = match below(8) {
                        0..=2 => frame(port, 0x100 + below(3) as u32),
                        3 => set("disturbed", Value::Decimal(Decimal::new(below(3) as i64 * 5, 1).into())),
                        4 => Do::Change(if below(3) == 0 { LinkChange::Cut } else { LinkChange::Restore }),
                        5 => plug(port, below(3) > 0),
                        _ => power(port, below(3) > 0),
                    };
                    (at, what)
                })
                .collect();
            let mut counted = 0;
            let mut link = Counted(bus(&PORTS), &mut counted);
            play(&mut link, list, |_| None, at + 2_000_000);
            let mut out = BTreeMap::new();
            link.outputs(Time::new(at + 2_000_000).unwrap(), &mut out);
            assert_eq!(out["resent"], common::whole(*link.1), "run {run}");
            all += counted;
        }
        assert!(all > 1000, "only {all} attempts began again, so these runs show too little");
    }

    /// An attempt that nobody took counts in the load with all of its 55 bits, and the next one with 48.
    #[test]
    fn the_load_of_an_attempt_that_nobody_took() {
        let mut link = bus(&["a.can", "b.can"]);
        let list = vec![(0, frame("a.can", 0x123)), (20_000, plug("b.can", false)), (30_000, plug("b.can", true))];
        assert_eq!(play(&mut *link, list, |_| None, 2 * SECOND).len(), 1);
        let mut out = BTreeMap::new();
        link.outputs(Time::new(SECOND).unwrap(), &mut out);
        assert_eq!(out["load"], Value::Decimal(Decimal::new(206, 6).into()));
    }

    /// Also the brief of milestone 3: a million frames, and the bus keeps nothing of them.
    #[test]
    fn nothing_grows_with_the_length_of_a_run() {
        let mut bus = Bus::new(
            &{
                let mut spec = LinkSpec::new("link", "core/link", "can-bus", 1000_u32.into(), vec![]);
                spec.sends_again = true;
                spec
            },
            &["a.can", "b.can"].map(|n| (crate::play::port(n), PortSpec::new("can", true, Some(Line::Can(CanLine::new(BitRate::new(1_000_000).unwrap(), number(4))))))),
            &Seed::from(1),
        )
        .unwrap();
        let a = crate::play::port("a.can");
        let mut t = Time::ZERO;
        let (mut sent, mut arrived) = (vec![], vec![]);
        for i in 0..1_000_000_u32 {
            bus.offer(t, &a, &Offer::Can(OfferedCan::new(i % 0x800, []))).unwrap();
            bus.decide(t, &mut sent);
            t = bus.next().unwrap();
            bus.deliver(t, &mut arrived);
            bus.decide(t, &mut sent);
            t = bus.free;
            assert_eq!((sent.len(), arrived.len()), (1, 1));
            sent.clear();
            arrived.clear();
        }
        assert_eq!(bus.delivered, 1_000_000);
        assert!(bus.load.seconds.len() <= 3 && bus.load.seconds.capacity() <= 8);
        assert!(bus.waiting.capacity() <= 8 && bus.drops.capacity() == 0);
        assert_eq!(bus.load.at(t), Decimal::ONE);
    }

    /// Power or plug, gone and back inside one frame: the frame is not taken. Alone, it is sent again; beside another listener it is lost here only.
    #[test]
    fn a_listener_that_was_away_inside_the_frame() {
        for away in [power, plug] {
            let list = |off, on| vec![(0, frame("a.can", 0x123)), (off, away("b.can", false)), (on, away("b.can", true))];
            let alone = play(&mut *bus(&["a.can", "b.can"]), list(20_000, 30_000), |_| None, SECOND);
            let whole = play(&mut *bus(&["a.can", "b.can"]), vec![(0, frame("a.can", 0x123))], |_| None, SECOND);
            // 35 bits with the stuff bits: the arrival after 44 bits and 1 us, the next attempt after 55
            assert_eq!((whole, alone), (vec!["89000 b.can 123".into()], vec!["199000 b.can 123".to_string()]));
            let beside = run(list(20_000, 30_000));
            assert_eq!(beside.iter().map(|l| l.split_once(' ').unwrap().1).collect::<Vec<_>>(), ["b.can lost", "c.can 123"]);
        }
        // Who listens is fixed at the begin, here at 50,000: power one nanosecond before is in time. Later, also before the first bit is there, is not,
        // and who was away at the begin has no lost arrival either. A listener can start again before the first bit is there; its plug may not go out
        let list = |away: fn(&str, bool) -> Do, off, on| vec![(off, away("b.can", false)), (on, away("b.can", true)), (50_000, frame("a.can", 0x123))];
        let late = |away: fn(&str, bool) -> Do, off, on| vec![(off, away("b.can", false)), (50_000, frame("a.can", 0x123)), (on, away("b.can", true))];
        for away in [power as fn(&str, bool) -> Do, plug] {
            assert_eq!(run(list(away, 100, 49_999)), ["139000 b.can 123", "139000 c.can 123"]);
            assert_eq!(run(late(away, 100, 50_500)), ["139000 c.can 123"]);
        }
        for (away, back, b) in [(power as fn(&str, bool) -> Do, 50_999, "123"), (power, 51_000, "lost"), (plug, 50_500, "lost")] {
            let inside = vec![(50_000, frame("a.can", 0x123)), (50_100, away("b.can", false)), (back, away("b.can", true))];
            assert_eq!(run(inside), [format!("139000 b.can {b}"), "139000 c.can 123".into()]);
        }
    }
}
