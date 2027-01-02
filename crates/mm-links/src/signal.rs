//! A wire that carries a level: one pin drives it, one or more read it. `signal-wire` with two ends, `signal-net` with more.
//!
//! - **The link says what a reader sees.** A driver that puts nothing on the wire, a cut, a plug that is out and a driver without power all
//!   give the reader's own pull: high, low, or `open` if it has none. So no part can forget what a broken wire does.
//! - A level that the driver sends comes to a reader as an arrival, one that the wire makes by itself as a report. A report comes only if
//!   the reader sees another level than before, and always after its own power or plug came back.
//! - **A reader that comes back** (its plug, its power) is told after one smallest delay what has arrived at its end of the wire, and not what the
//!   driver drives by now. A level that is still on its way comes at its own moment: as an arrival after a power loss, and from the wire itself if
//!   the plug was out, because then the arrival is lost.
//! - Every offered level is sent, also an unchanged one. Of two in one instant the first has a `tx` and is lost.
//! - Cut, or the plug of the driver pulled: a level that is on its way is lost, with an `rx` that says so. The plug of a reader: the same for
//!   this reader alone, also if the plug is back before the level would have arrived, and the same for what the wire was about to say. **What the driver drives is not forgotten:** the reader sees
//!   it after the repair, also if it changed meanwhile.
//! - The driver without power: a level that is on its way arrives, and the pull follows it. A driver that starts again drives nothing until it
//!   sends a level.
//! - The order stays also when the delay gets shorter, for levels and for what the wire says by itself.
//!
//! **A cut and its repair in one instant make a slow wire faster:** the word of the wire about the repair comes after the smallest delay, also if a
//! longer `delay` is set.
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
    /// What has arrived at the far end of the wire, whether somebody reads it there or not. Open: nothing drives it.
    far: Level,
    /// What will come there without an arrival, by rising time. Never two for one moment.
    far_will_be: VecDeque<(Time, Level)>,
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
    /// What it sees now, or saw last.
    sees: Level,
    /// It sees what is at the far end. Not from its plug or its power going until the wire has told it how things are.
    follows: bool,
    /// In this instant a level reached its end that it does not get as an arrival, because its plug was out when that level was on its way.
    missed: bool,
    /// When the wire will tell it how things are, by rising time. Never two for one moment.
    words: VecDeque<Word>,
}

struct Word {
    at: Time,
    inside: bool,
    /// Also if the reader sees nothing new.
    always: bool,
}

/// A level on its way. They are in the order of time.
struct Going {
    n: Count,
    sent_at: Time,
    level: Level,
    arrives: Time,
    /// It does not reach the far end.
    gone: bool,
    /// For each reader: its plug was out, so it does not get this one.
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

    /// The plug or the power came or went. `always`: it came.
    fn changed(&mut self, at: Time, always: bool) {
        self.follows = false;
        let inside = self.contact.inside;
        match self.words.back_mut() {
            Some(last) if last.at == at => (last.inside, last.always) = (inside, last.always || always),
            _ => self.words.push_back(Word { at, inside, always }),
        }
    }

    /// What the wire tells this reader at `t`, if there is something to tell.
    fn told(&mut self, t: Time, far: Level) -> Option<Level> {
        let (missed, mut always) = (std::mem::take(&mut self.missed), false);
        while let Some(word) = self.words.front().filter(|w| w.at <= t) {
            self.follows = word.inside;
            always = word.always;
            if !word.inside && (always || self.sees != self.pull) {
                self.words.pop_front();
                return Some(self.pull);
            }
            self.words.pop_front();
        }
        let level = self.seen(far);
        (self.contact.powered() && (self.follows || missed) && (always || self.sees != level)).then_some(level)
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
                PinRole::Input => readers.push(Reader { name: name.clone(), contact: Contact::new(), pull, sees: pull, follows: true, missed: false, words: VecDeque::new() }),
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
            far: Level::Open,
            far_will_be: VecDeque::new(),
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

    /// After every change: what is on the wire now comes to the far end too, if the last level on its way there is another one.
    fn settle(&mut self, now: Time) {
        let level = if !self.cut && self.contact.there() { self.drives } else { Level::Open };
        let arrival = self.going.iter().rev().find(|g| !g.gone).map(|g| (g.arrives, g.level));
        let said = self.far_will_be.back().copied();
        // In one instant what arrives comes first
        let last = if arrival.map(|a| a.0) > said.map(|s| s.0) { arrival } else { said };
        let (end, will_be) = last.unwrap_or((Time::ZERO, self.far));
        // A moment that cannot be written lies behind the end of every run
        let Ok(at) = now.after(self.smallest) else { return };
        if will_be == level {
            return;
        }
        // It is the last word
        let at = at.max(end);
        match self.far_will_be.back_mut() {
            Some(same) if same.0 == at => same.1 = level,
            _ => self.far_will_be.push_back((at, level)),
        }
    }

    /// Everything that is on its way is lost, for all readers or for one.
    fn lose(&mut self, reader: Option<usize>) {
        for going in &mut self.going {
            match reader {
                Some(reader) => going.lost[reader] = true,
                None => going.gone = true,
            }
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
            let lost = self.readers.iter().map(|r| !r.contact.inside).collect();
            self.going.push_back(Going { n, sent_at: t, level, arrives, gone: n != last, lost });
        }
        // What the wire would say then or later is older than this level, so it must not be the last word
        let level = self.drives;
        self.far_will_be.iter_mut().filter(|s| s.0 >= arrives).for_each(|s| s.1 = level);
    }

    fn next(&self) -> Option<Time> {
        let words = self.readers.iter().filter_map(|r| r.words.front().map(|w| w.at));
        words.chain(self.far_will_be.front().map(|s| s.0)).chain(self.going.front().map(|g| g.arrives)).min()
    }

    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>) {
        while self.going.front().is_some_and(|g| g.arrives == t) {
            let Some(going) = self.going.pop_front() else { break };
            if !going.gone {
                self.far = going.level;
            }
            // Who came back in this very instant hears nothing in it, only the word of the wire later
            let told_at = t.after(self.smallest).unwrap_or(Time::MAX);
            let mut got = false;
            for (reader, lost) in self.readers.iter_mut().zip(going.lost) {
                reader.missed = lost && !going.gone && reader.contact.there() && reader.words.back().is_none_or(|w| w.at < told_at);
                let (items, lost) = if going.gone || lost || !reader.contact.hears(t) {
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
        while let Some((_, level)) = self.far_will_be.front().copied().filter(|s| s.0 <= t) {
            self.far = level;
            self.far_will_be.pop_front();
        }
        for reader in &mut self.readers {
            if let Some(level) = reader.told(t, self.far) {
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
        // A moment that cannot be written lies behind the end of every run
        let told_at = t.after(self.smallest).unwrap_or(Time::MAX);
        match change {
            LinkChange::Cut if !self.cut => {
                self.cut = true;
                self.lose(None);
            }
            LinkChange::Restore => self.cut = false,
            LinkChange::Set { value, .. } => self.delay = common::delay(value, self.smallest).map_err(ChangeError::new)?,
            LinkChange::Plug { port, inside } => match self.readers.iter().position(|r| r.name == *port) {
                Some(i) => {
                    let reader = &mut self.readers[i];
                    if reader.contact.plug(*inside) {
                        if reader.contact.powered() {
                            reader.changed(told_at, *inside);
                        }
                        self.lose(Some(i));
                    }
                }
                None => {
                    if self.contact.plug(*inside) {
                        self.lose(None);
                    }
                }
            },
            LinkChange::Power { port, on } => match self.readers.iter_mut().find(|r| r.name == *port) {
                Some(reader) => {
                    if reader.contact.power(t, *on) {
                        reader.words.clear();
                        reader.follows = false;
                        if *on {
                            reader.changed(told_at, true);
                        }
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
        self.settle(t);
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
        assert_eq!(said, ["1000 b.in high", "6000 b.in says low", "10000 b.in low"]);
    }

    /// Cut again before the word of the first repair has come, while a lower level is on its way: the reader ends with its pull.
    #[test]
    fn a_second_cut_soon_after_a_repair() {
        let (cut, restore) = (|| Do::Change(LinkChange::Cut), || Do::Change(LinkChange::Restore));
        let said = heard(vec![(0, drive(Level::High)), (5000, cut()), (9000, restore()), (9100, drive(Level::Low)), (9200, cut())]);
        assert_eq!(said, ["1000 b.in high", "6000 b.in says low", "10000 b.in says high", "10100 b.in lost", "10200 b.in says low"]);
    }

    /// A level that was on its way when the plug of the reader was pulled is lost, also if the plug is back. The wire tells it when it
    /// would have arrived, and before that only what the reader can see.
    #[test]
    fn the_plug_of_the_reader_while_a_level_is_on_its_way() {
        let said = heard(vec![(0, set("delay", 5000_u32.into())), (0, drive(Level::High)), (100, plug("b.in", false)), (200, plug("b.in", true))]);
        assert_eq!(said, ["1200 b.in says low", "6000 b.in lost", "6000 b.in says high"]);
        // Back just before it would have arrived: told then, and once more by the word of the wire. In the very instant is too late
        let back = |on| heard(vec![(0, set("delay", 5000_u32.into())), (0, drive(Level::High)), (100, plug("b.in", false)), (on, plug("b.in", true))]);
        assert_eq!(back(5999), ["6000 b.in lost", "6000 b.in says high", "6999 b.in says high"]);
        assert_eq!(back(6000), ["6000 b.in lost", "7000 b.in says high"]);
        // A level that was sent while the plug was out reaches nobody, and later changes do not make the wire say it again
        let said = heard(vec![(0, plug("b.in", false)), (10, drive(Level::High)), (5000, set("delay", 7_u32.into()))]);
        assert_eq!(said, ["1010 b.in lost"]);
        // Out again, or cut, before it would have arrived: nobody tells it
        let out = || vec![(0, set("delay", 5000_u32.into())), (0, drive(Level::High)), (100, plug("b.in", false)), (200, plug("b.in", true))];
        for change in [plug("b.in", false), Do::Change(LinkChange::Cut), plug("a.out", false)] {
            let mut list = out();
            list.push((3000, change));
            assert_eq!(heard(list), ["1200 b.in says low", "6000 b.in lost"]);
        }
    }

    /// A reader that starts again sees what has arrived at its end, and the level on its way arrives by itself.
    #[test]
    fn the_reader_starts_again_while_a_level_is_on_its_way() {
        let list = |off, on| vec![(0, set("delay", 5000_u32.into())), (0, drive(Level::High)), (off, power("b.in", false)), (on, power("b.in", true))];
        assert_eq!(heard(list(100, 200)), ["1200 b.in says low", "6000 b.in high"]);
        // The arrival comes before the word, which says the same then
        assert_eq!(heard(list(100, 5500)), ["6000 b.in high", "6500 b.in says high"]);
        // A level has no length: power in the very instant of the arrival is too late, one nanosecond earlier is not
        assert_eq!(heard(list(100, 5999)), ["6000 b.in high", "6999 b.in says high"]);
        assert_eq!(heard(list(100, 6000)), ["6000 b.in lost", "7000 b.in says high"]);
        // The level before the one on its way is what it is told
        let mut two = list(7000, 7100);
        two.insert(2, (6500, drive(Level::Low)));
        assert_eq!(heard(two), ["6000 b.in high", "8100 b.in says high", "12500 b.in low"]);
    }
}
