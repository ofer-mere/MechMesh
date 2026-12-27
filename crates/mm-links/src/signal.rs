//! A wire that carries a level: one pin drives it, one or more read it. `signal-wire` with two ends, `signal-net` with more.
//!
//! - **The link says what a reader sees.** A driver that puts nothing on the wire, a cut, a plug that is out and a driver without power all
//!   give the reader's own pull: high, low, or `open` if it has none. So no part can forget what a broken wire does.
//! - A level that the driver sends comes to a reader as an arrival, one that the wire makes by itself as a report. A report comes only if
//!   the reader sees another level than before, and always after its own power or plug came back.
//! - Every offered level is sent, also an unchanged one. Of two in one instant the first has a `tx` and is lost.
//! - Cut, or the plug of the driver pulled: a level that is on its way is lost, with an `rx` that says so. The plug of a reader: the same for
//!   this reader alone, also if the plug is back before the level would have arrived. **What the driver drives is not forgotten:** the reader sees
//!   it after the repair, also if it changed meanwhile.
//! - The driver without power: a level that is on its way arrives, and the pull follows it. A driver that starts again drives nothing until it
//!   sends a level.
//! - The order stays also when the delay gets shorter, for levels and for what the wire says by itself.
//!
//! Not modelled: bounce, voltage, and the time that a level needs to rise.

use crate::common::{self, Contact, number};
use mm_contract::{
    ChangeError, Counters, Delivery, Dropped, Item, Leg, Level, Line, Link, LinkChange, LinkError, LinkFacts, LinkSpec, Offer, PinRole, PortName, PortSpec, Pull, Report, Sent,
    Value, What, Why,
};
use mm_types::{Count, Seed, Time};
use std::collections::{BTreeMap, VecDeque};

/// As [`make`](crate::make). Nothing on a wire is decided by luck.
pub fn make(spec: &LinkSpec, ends: &[(PortName, PortSpec)], _seed: &Seed) -> Result<Box<dyn Link>, String> {
    Ok(Box::new(Wire::new(spec, ends)?))
}

struct Wire {
    /// `the signal wire stop_line`, for sentences.
    link: String,
    smallest: u64,
    /// On top of the smallest delay.
    delay: u64,
    cut: bool,
    driver: PortName,
    contact: Contact,
    /// What the driver puts on the wire, also while the wire is cut.
    drives: Level,
    /// In the order of their names.
    readers: Vec<Reader>,
    /// Levels of this instant.
    offered: Vec<(Count, Level)>,
    going: VecDeque<Going>,
    drops: Vec<Dropped>,
    /// How many levels were offered.
    count: u64,
    delivered: u64,
    lost: u64,
    changes: u64,
}

struct Reader {
    name: PortName,
    contact: Contact,
    /// What it sees when nothing is on the wire.
    pull: Level,
    /// What it sees now.
    sees: Level,
    /// What the wire will say to it, by rising time. Never two for one moment.
    says: VecDeque<(Time, Level)>,
}

/// A level on its way. They are in the order of time.
struct Going {
    n: Count,
    sent_at: Time,
    level: Level,
    arrives: Time,
    /// For each reader: it will not get this one.
    lost: Vec<bool>,
}

impl Reader {
    fn seen(&self, level: Level) -> Level {
        if level == Level::Open { self.pull } else { level }
    }

    /// This reader sees this from now on. 1 if it is something else than before.
    fn look(&mut self, level: Level) -> u64 {
        u64::from(std::mem::replace(&mut self.sees, level) != level)
    }
}

impl Wire {
    fn new(spec: &LinkSpec, ends: &[(PortName, PortSpec)]) -> Result<Wire, String> {
        let link = format!("the signal wire {}", spec.name);
        common::refuse_the_unknown(spec, &link, &[])?;
        let (mut drivers, mut readers) = (vec![], vec![]);
        for (name, port) in ends {
            let Some(Line::Signal(line)) = &port.line else { return Err(format!("{link} ends at {name}, which has no settings of a pin")) };
            let pull = match line.pull {
                None => Level::Open,
                Some(Pull::Up) => Level::High,
                Some(Pull::Down) => Level::Low,
                Some(_) => return Err(format!("MechMesh cannot run the pull of {name} yet")),
            };
            match line.role {
                PinRole::Output => drivers.push(name.clone()),
                PinRole::Input => readers.push(Reader { name: name.clone(), contact: Contact::new(), pull, sees: pull, says: VecDeque::new() }),
                _ => return Err(format!("MechMesh cannot run {name} on a signal wire yet: it neither drives nor reads")),
            }
        }
        readers.sort_by(|a, b| a.name.cmp(&b.name));
        let driver = match drivers.as_slice() {
            [driver] => driver.clone(),
            [] => return Err(format!("{link} has no pin that drives it, so nothing would ever happen on it")),
            [first, second, ..] => return Err(format!("{link} is driven by {first} and by {second}. Only one pin can drive a wire")),
        };
        if readers.is_empty() {
            return Err(format!("{link} has no pin that reads it"));
        }
        let smallest = spec.smallest_delay_ns.get();
        let mut delay = 0;
        common::delay(&0_u32.into(), smallest).map_err(|why| common::bad(&link, "delay", &why))?;
        common::conditions(spec, &link, |key, value| match key {
            "delay" => common::delay(value, smallest).map(|ns| delay = ns).map(|()| true),
            _ => Ok(false),
        })?;
        Ok(Wire {
            link,
            smallest,
            delay,
            cut: false,
            driver,
            contact: Contact::new(),
            drives: Level::Open,
            readers,
            offered: vec![],
            going: VecDeque::new(),
            drops: vec![],
            count: 0,
            delivered: 0,
            lost: 0,
            changes: 0,
        })
    }

    /// Tells every reader that will see something else than what is on the wire now, and `new` in any case. After every change.
    fn tell(&mut self, now: Time, new: Option<&PortName>) {
        let level = if !self.cut && self.contact.there() { self.drives } else { Level::Open };
        // A moment that cannot be written lies behind the end of every run
        let Ok(at) = now.after(self.smallest) else { return };
        for (i, reader) in self.readers.iter_mut().enumerate() {
            if !reader.contact.powered() {
                continue;
            }
            let level = if reader.contact.inside { reader.seen(level) } else { reader.pull };
            let arrival = self.going.iter().rev().find(|g| !g.lost[i]).map(|g| (g.arrives, reader.seen(g.level)));
            let said = reader.says.back().copied();
            // In one instant what arrives comes first
            let last = if arrival.map(|a| a.0) > said.map(|s| s.0) { arrival } else { said };
            let (end, will_see) = last.unwrap_or((Time::ZERO, reader.sees));
            let at = match (will_see == level, new == Some(&reader.name)) {
                (true, false) => continue,
                (true, true) => at,
                // It is the last word
                (false, _) => at.max(end),
            };
            let place = reader.says.partition_point(|s| s.0 < at);
            match reader.says.get_mut(place) {
                Some(same) if same.0 == at => same.1 = level,
                _ => reader.says.insert(place, (at, level)),
            }
        }
    }

    /// Everything that is on its way is lost, for all readers or for one.
    fn lose(&mut self, reader: Option<usize>) {
        for going in &mut self.going {
            going.lost.iter_mut().enumerate().filter(|(i, _)| reader.is_none_or(|r| r == *i)).for_each(|(_, lost)| *lost = true);
        }
    }
}

impl Link for Wire {
    fn facts(&self) -> LinkFacts {
        LinkFacts::new(self.smallest + self.delay)
    }

    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        let fault = |why: &str| Err(LinkError::AtFault { port: from.clone(), why: why.into() });
        if self.readers.iter().any(|r| r.name == *from) {
            return fault("puts something on a wire that another pin drives");
        }
        if self.driver != *from {
            return Err(LinkError::NotMyPort(from.clone()));
        }
        let Offer::Level(level) = item else { return fault("sent something that is not a level, and a signal wire carries only levels") };
        at.after(self.smallest + self.delay)?;
        let n = number(self.count);
        self.count += 1;
        self.drives = *level;
        if self.cut || !self.contact.there() {
            let why = if self.contact.powered() { Why::Cut } else { Why::NoPower };
            self.drops.push(Dropped::new(n, from.clone(), why));
            self.lost += 1;
        } else {
            self.offered.push((n, *level));
        }
        Ok(())
    }

    fn decide(&mut self, t: Time, out: &mut Vec<Sent>) {
        let Some((last, _)) = self.offered.last().copied() else { return };
        // `offer` has seen that this moment can be written
        let arrives = t.after(self.smallest + self.delay).unwrap_or(Time::MAX);
        // Nothing overtakes on a wire
        let arrives = self.going.back().map_or(arrives, |g| arrives.max(g.arrives));
        for (n, level) in std::mem::take(&mut self.offered) {
            let legs = self.readers.iter().map(|r| Leg::new(r.name.clone(), arrives)).collect();
            out.push(Sent::new(n, self.driver.clone(), Item::Level(level), legs));
            let lost = self.readers.iter().map(|r| n != last || !r.contact.inside).collect();
            self.going.push_back(Going { n, sent_at: t, level, arrives, lost });
        }
        // What the wire will say then or later is older than this level, so it must not be the last word
        let level = self.drives;
        for reader in self.readers.iter_mut().filter(|r| r.contact.inside) {
            let level = reader.seen(level);
            reader.says.iter_mut().filter(|s| s.0 >= arrives).for_each(|s| s.1 = level);
        }
    }

    fn next(&self) -> Option<Time> {
        let says = self.readers.iter().filter_map(|r| r.says.front().map(|s| s.0));
        says.chain(self.going.front().map(|g| g.arrives)).min()
    }

    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>) {
        while self.going.front().is_some_and(|g| g.arrives == t) {
            let Some(going) = self.going.pop_front() else { break };
            let mut got = false;
            for (reader, lost) in self.readers.iter_mut().zip(going.lost) {
                let (items, lost) = if lost || !reader.contact.hears(t) {
                    (vec![], vec![0])
                } else {
                    got = true;
                    let level = reader.seen(going.level);
                    self.changes += reader.look(level);
                    (vec![Item::Level(level)], vec![])
                };
                out.push(Delivery::new(going.n, self.driver.clone(), reader.name.clone(), going.sent_at, items, lost));
            }
            *(if got { &mut self.delivered } else { &mut self.lost }) += 1;
        }
    }

    fn report(&mut self, t: Time, out: &mut Vec<Report>) {
        for reader in &mut self.readers {
            if let Some((_, level)) = reader.says.front().copied().filter(|s| s.0 == t) {
                reader.says.pop_front();
                self.changes += reader.look(level);
                out.push(Report::new(reader.name.clone(), What::Level(level)));
            }
        }
    }

    fn counters(&self) -> Counters {
        let in_flight = self.count - self.delivered - self.lost;
        Counters::new(number(self.delivered), number(self.lost), number(in_flight)).expect("fewer levels than 2^53")
    }

    fn change(&mut self, t: Time, change: &LinkChange) -> Result<(), ChangeError> {
        self.can_change(change)?;
        let mut new = None;
        match change {
            LinkChange::Cut if !self.cut => {
                self.cut = true;
                self.lose(None);
            }
            LinkChange::Restore => self.cut = false,
            LinkChange::Set { value, .. } => self.delay = common::delay(value, self.smallest).map_err(ChangeError::new)?,
            LinkChange::Plug { port, inside } => {
                let reader = self.readers.iter().position(|r| r.name == *port);
                let contact = reader.map_or(&mut self.contact, |i| &mut self.readers[i].contact);
                if contact.plug(*inside) {
                    new = reader.and(inside.then_some(port));
                    // On the way out what was coming is lost. On the way in nothing is coming any more
                    self.lose(reader);
                }
            }
            LinkChange::Power { port, on } => match self.readers.iter_mut().find(|r| r.name == *port) {
                Some(reader) => {
                    if reader.contact.power(t, *on) {
                        new = on.then_some(port);
                        reader.says.clear();
                    }
                }
                None => {
                    if self.contact.power(t, *on) {
                        self.drives = Level::Open;
                    }
                }
            },
            _ => {}
        }
        self.tell(t, new);
        Ok(())
    }

    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError> {
        match change {
            LinkChange::Cut | LinkChange::Restore => Ok(()),
            LinkChange::Plug { port, .. } | LinkChange::Power { port, .. } => {
                if self.driver == *port || self.readers.iter().any(|r| r.name == *port) {
                    Ok(())
                } else {
                    Err(common::no_such_port(&self.link, port))
                }
            }
            LinkChange::Set { key, value, from } if key == "delay" => {
                if let Some(port) = common::sender(&self.link, from.as_ref())?.filter(|port| **port != self.driver) {
                    return Err(ChangeError::new(format!("{port} does not drive {}, so a delay cannot count for what it sends", self.link)));
                }
                common::delay(value, self.smallest).map(|_| ()).map_err(|why| ChangeError::new(common::bad(&self.link, key, &why)))
            }
            LinkChange::Set { key, .. } | LinkChange::PortValue { key, .. } => Err(common::no_such_key(&self.link, key)),
            _ => Err(ChangeError::new(format!("{} cannot be changed in this way", self.link))),
        }
    }

    fn drops(&mut self, _t: Time, out: &mut Vec<Dropped>) {
        out.append(&mut self.drops);
    }

    fn outputs(&self, _t: Time, out: &mut BTreeMap<String, Value>) {
        out.insert("up".into(), Value::Switch(!self.cut));
        out.insert("changes".into(), common::whole(self.changes));
    }
}

#[cfg(test)]
mod tests {
    use crate::play::{self, Do, plug, power, set};
    use mm_contract::{Level, Line, LinkChange, Offer, PinRole, PortSpec, Pull, SignalLine};

    fn heard(list: Vec<(u64, Do)>) -> Vec<String> {
        let mut reads = SignalLine::new(PinRole::Input);
        reads.pull = Some(Pull::Down);
        let pin = |line| PortSpec::new("gpio", true, Some(Line::Signal(line)));
        let mut wire = play::make("signal-wire", |_| (), &[("a.out", pin(SignalLine::new(PinRole::Output))), ("b.in", pin(reads))]);
        play::play(&mut *wire, list, |_| None, 1_000_000_000)
    }
    fn drive(level: Level) -> Do {
        Do::Offer("a.out", Offer::level(level))
    }

    /// The pull must not come before a level that is still on its way: the reader would see high for ever on a wire that nobody drives. It is the
    /// last word, in the instant of the level.
    #[test]
    fn the_pull_follows_the_last_level_of_a_driver_without_power() {
        let said = heard(vec![(0, set("delay", 5000_u32.into())), (0, drive(Level::High)), (100, power("a.out", false))]);
        assert_eq!(said, ["6000 b.in high", "6000 b.in says low"]);
    }

    /// The driver puts another level on the wire in the instant of the repair. It arrives together with the word of the wire, which must not say
    /// what was there before.
    #[test]
    fn a_new_level_in_the_instant_of_the_repair() {
        let said = heard(vec![(0, drive(Level::High)), (5000, Do::Change(LinkChange::Cut)), (9000, Do::Change(LinkChange::Restore)), (9000, drive(Level::Low))]);
        assert_eq!(said, ["1000 b.in high", "6000 b.in says low", "10000 b.in low", "10000 b.in says low"]);
    }

    /// Cut again before the word of the first repair has come, while a lower level is on its way: the reader ends with its pull.
    #[test]
    fn a_second_cut_soon_after_a_repair() {
        let (cut, restore) = (|| Do::Change(LinkChange::Cut), || Do::Change(LinkChange::Restore));
        let said = heard(vec![(0, drive(Level::High)), (5000, cut()), (9000, restore()), (9100, drive(Level::Low)), (9200, cut())]);
        assert_eq!(said, ["1000 b.in high", "6000 b.in says low", "10000 b.in says high", "10100 b.in lost", "10200 b.in says low"]);
    }

    /// A level that was on its way when the plug of the reader was pulled is lost, also if the plug is back. The word of the wire has it.
    #[test]
    fn the_plug_of_the_reader_while_a_level_is_on_its_way() {
        let said = heard(vec![(0, set("delay", 5000_u32.into())), (0, drive(Level::High)), (100, plug("b.in", false)), (200, plug("b.in", true))]);
        assert_eq!(said, ["1200 b.in says high", "6000 b.in lost"]);
        // A level that was sent while the plug was out reaches nobody, and later changes do not make the wire say it again
        let said = heard(vec![(0, plug("b.in", false)), (10, drive(Level::High)), (5000, set("delay", 7_u32.into()))]);
        assert_eq!(said, ["1010 b.in lost"]);
    }
}
