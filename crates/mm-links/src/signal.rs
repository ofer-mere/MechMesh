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
//! - Cut: a level that is on its way is lost, with an `rx` that says so, and the readers see their pull one smallest delay later. The plug of a reader: the same for
//!   this reader alone, also if the plug is back before the level would have arrived. What comes to the far end while its plug is out, nobody tells it
//!   then. **What the driver drives is not forgotten:** the reader sees it after the repair, also if it changed meanwhile.
//! - **What happens at the driver's end takes the whole delay of the wire,** as a level does: what it drives after a repair or after its plug is back,
//!   and the pull after its plug or its power is gone. A level that had left before arrives before the pull. A driver that starts again drives
//!   nothing until it sends a level.
//! - The order stays also when the delay gets shorter, for levels and for what the wire says by itself. A level that a cut took away holds up nothing.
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
    far_will_be: VecDeque<Coming>,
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

struct Coming {
    at: Time,
    level: Level,
    /// A cut works on the readers at this moment. If a later cut loses `level`, which comes along the whole wire, this is what stays.
    cut: bool,
}

struct Word {
    at: Time,
    inside: bool,
    /// Also if the reader sees nothing new.
    always: bool,
    /// Its plug was pulled again before this moment. This was at the far end then, and what came there later it cannot know.
    left: Option<Level>,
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

    /// Plug and power are there, and not only since this instant. `told_at`: when the wire will tell those that came back in it.
    fn was_there(&self, told_at: Time) -> bool {
        self.contact.there() && self.words.back().is_none_or(|w| w.at < told_at)
    }

    /// The plug or the power came or went. `always`: it came. `far`: what is at the far end now.
    fn changed(&mut self, at: Time, always: bool, far: Level) {
        self.follows = false;
        let inside = self.contact.inside;
        if !inside {
            self.words.iter_mut().for_each(|w| w.left = w.left.or(Some(far)));
        }
        match self.words.back_mut() {
            Some(last) if last.at == at => *last = Word { at, inside, always: last.always || always, left: None },
            _ => self.words.push_back(Word { at, inside, always, left: None }),
        }
    }

    /// What the wire tells this reader at `t`, if there is something to tell.
    fn told(&mut self, t: Time, far: Level) -> Option<Level> {
        let missed = std::mem::take(&mut self.missed);
        let due = self.words.front().is_some_and(|w| w.at <= t);
        let word = if due { self.words.pop_front() } else { None };
        if let Some(word) = &word {
            self.follows = word.inside && word.left.is_none();
        }
        let level = match &word {
            // What reaches its end in this moment is newer than what the word is about
            _ if missed || self.follows => self.seen(far),
            Some(word) if word.inside => self.seen(word.left.unwrap_or(far)),
            Some(_) => self.pull,
            None => return None,
        };
        (self.contact.powered() && (word.is_some_and(|w| w.always) || self.sees != level)).then_some(level)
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

    /// After every change: what is on the wire now comes to the far end too, if the last level on its way there is another one. Only a cut works
    /// at once and everywhere.
    fn settle(&mut self, now: Time, cut: bool) {
        let level = if !self.cut && self.contact.there() { self.drives } else { Level::Open };
        let arrival = self.going.iter().rev().find(|g| !g.gone).map(|g| (g.arrives, g.level));
        let said = self.far_will_be.back().map(|c| (c.at, c.level));
        // In one instant what arrives comes first
        let last = if arrival.map(|a| a.0) > said.map(|s| s.0) { arrival } else { said };
        let (end, will_be) = last.unwrap_or((Time::ZERO, self.far));
        // A moment that cannot be written lies behind the end of every run
        let Ok(at) = now.after(self.smallest + if cut { 0 } else { self.delay }) else { return };
        if will_be == level {
            return;
        }
        // It is the last word
        let at = at.max(end);
        match self.far_will_be.back_mut() {
            Some(same) if same.at == at => (same.level, same.cut) = (level, same.cut || cut),
            _ => self.far_will_be.push_back(Coming { at, level, cut }),
        }
    }

    /// A moment that cannot be written lies behind the end of every run.
    fn told_at(&self, t: Time) -> Time {
        t.after(self.smallest).unwrap_or(Time::MAX)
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
        // Nothing overtakes on a wire. What a cut has taken away holds up nothing
        let arrives = self.going.iter().rev().find(|g| !g.gone).map_or(arrives, |g| arrives.max(g.arrives));
        let arrives = self.far_will_be.back().map_or(arrives, |c| arrives.max(c.at));
        let first = self.going.partition_point(|g| g.arrives <= arrives);
        for (place, (n, level)) in (first..).zip(std::mem::take(&mut self.offered)) {
            let legs = self.readers.iter().map(|r| Leg::new(r.name.clone(), arrives)).collect();
            out.push(Sent::new(n, self.driver.clone(), Item::Level(level), legs));
            let lost = self.readers.iter().map(|r| !r.contact.inside).collect();
            self.going.insert(place, Going { n, sent_at: t, level, arrives, gone: n != last, lost });
        }
        // What the wire would say in that moment is older than this level, so it must not be the last word
        let level = self.drives;
        self.far_will_be.iter_mut().filter(|c| c.at >= arrives).for_each(|c| c.level = level);
    }

    fn next(&self) -> Option<Time> {
        let words = self.readers.iter().filter_map(|r| r.words.front().map(|w| w.at));
        words.chain(self.far_will_be.front().map(|c| c.at)).chain(self.going.front().map(|g| g.arrives)).min()
    }

    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>) {
        while self.going.front().is_some_and(|g| g.arrives == t) {
            let Some(going) = self.going.pop_front() else { break };
            if !going.gone {
                self.far = going.level;
            }
            // Who came back in this very instant hears nothing in it, only the word of the wire later
            let told_at = self.told_at(t);
            let mut got = false;
            for (reader, lost) in self.readers.iter_mut().zip(going.lost) {
                reader.missed = lost && !going.gone && reader.was_there(told_at);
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
        let told_at = self.told_at(t);
        while self.far_will_be.front().is_some_and(|c| c.at <= t) {
            let Some(coming) = self.far_will_be.pop_front() else { break };
            self.far = coming.level;
            self.readers.iter_mut().for_each(|r| r.missed |= r.was_there(told_at));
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
        let told_at = self.told_at(t);
        match change {
            LinkChange::Cut if !self.cut => {
                self.cut = true;
                self.going.iter_mut().for_each(|g| g.gone = true);
                self.far_will_be.retain(|c| c.cut);
                self.far_will_be.iter_mut().for_each(|c| c.level = Level::Open);
            }
            LinkChange::Restore => self.cut = false,
            LinkChange::Set { value, .. } => self.delay = common::delay(value, self.smallest).map_err(ChangeError::new)?,
            LinkChange::Plug { port, inside } => match self.readers.iter().position(|r| r.name == *port) {
                Some(i) => {
                    let reader = &mut self.readers[i];
                    if reader.contact.plug(*inside) {
                        if reader.contact.powered() {
                            reader.changed(told_at, *inside, self.far);
                        }
                        self.going.iter_mut().for_each(|g| g.lost[i] = true);
                    }
                }
                None => {
                    self.contact.plug(*inside);
                }
            },
            LinkChange::Power { port, on } => match self.readers.iter_mut().find(|r| r.name == *port) {
                Some(reader) => {
                    if reader.contact.power(t, *on) {
                        reader.words.clear();
                        reader.follows = false;
                        if *on {
                            reader.changed(told_at, true, self.far);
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
        self.settle(t, *change == LinkChange::Cut);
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

    /// The pull takes the whole way, behind a level that is still on it: else the reader would see high for ever on a wire that nobody drives. Also
    /// when the delay is shorter by then.
    #[test]
    fn the_pull_follows_the_last_level_of_a_driver_that_goes_away() {
        for away in [power("a.out", false), plug("a.out", false)] {
            let said = heard(vec![(0, set("delay", 5000_u32.into())), (0, drive(Level::High)), (100, away)]);
            assert_eq!(said, ["6000 b.in high", "6100 b.in says low"]);
        }
        let faster = vec![(0, set("delay", 5000_u32.into())), (0, drive(Level::High)), (100, set("delay", 0_u32.into())), (100, power("a.out", false))];
        assert_eq!(heard(faster), ["6000 b.in high", "6000 b.in says low"]);
    }

    /// A cut works after one smallest delay. What the driver drives after the repair takes the whole way, also if both are one instant; and a new level
    /// does not overtake it.
    #[test]
    fn a_repair_of_a_slow_wire() {
        let list = |repair, more: Vec<(u64, Do)>| {
            let begin = vec![(0, set("delay", 5000_u32.into())), (0, drive(Level::High)), (10_000, Do::Change(LinkChange::Cut)), (repair, Do::Change(LinkChange::Restore))];
            heard(begin.into_iter().chain(more).collect())
        };
        assert_eq!(list(12_000, vec![]), ["6000 b.in high", "11000 b.in says low", "18000 b.in says high"]);
        assert_eq!(list(10_000, vec![]), ["6000 b.in high", "11000 b.in says low", "16000 b.in says high"]);
        let faster = vec![(13_000, set("delay", 0_u32.into())), (13_000, drive(Level::Open)), (19_000, drive(Level::High))];
        assert_eq!(list(12_000, faster), ["6000 b.in high", "11000 b.in says low", "18000 b.in low", "20000 b.in high"]);
        // The plug of the driver comes back: the same way
        let pulled = vec![(0, set("delay", 5000_u32.into())), (0, drive(Level::High)), (10_000, plug("a.out", false)), (12_000, plug("a.out", true))];
        assert_eq!(heard(pulled), ["6000 b.in high", "16000 b.in says low", "18000 b.in says high"]);
        // The pull of a driver without power is on its way when the wire is cut: the cut is faster
        let both = vec![(0, set("delay", 5000_u32.into())), (0, drive(Level::High)), (10_000, power("a.out", false)), (11_000, Do::Change(LinkChange::Cut))];
        assert_eq!(heard(both), ["6000 b.in high", "12000 b.in says low"]);
    }

    /// The driver puts another level on the wire in the instant of the repair. It arrives together with the word of the wire, which must not say
    /// what was there before.
    #[test]
    fn a_new_level_in_the_instant_of_the_repair() {
        let said = heard(vec![(0, drive(Level::High)), (5000, Do::Change(LinkChange::Cut)), (9000, Do::Change(LinkChange::Restore)), (9000, drive(Level::Low))]);
        assert_eq!(said, ["1000 b.in high", "6000 b.in says low", "10000 b.in low"]);
    }

    /// Cut again before what the driver drives has come back to the reader, and a lower level behind it: both are lost.
    #[test]
    fn a_second_cut_soon_after_a_repair() {
        let (cut, restore) = (|| Do::Change(LinkChange::Cut), || Do::Change(LinkChange::Restore));
        let said = heard(vec![(0, drive(Level::High)), (5000, cut()), (9000, restore()), (9100, drive(Level::Low)), (9200, cut())]);
        assert_eq!(said, ["1000 b.in high", "6000 b.in says low", "10100 b.in lost"]);
    }

    /// A part that starts again knows nothing, so the wire tells it what it sees, also if that is what it saw last. A plug pulled in the same instant
    /// takes that word away neither before nor behind.
    #[test]
    fn the_power_comes_and_the_plug_goes_in_one_instant() {
        let (on, out) = (|| power("b.in", true), || plug("b.in", false));
        for both in [[on(), out()], [out(), on()]] {
            let list = [(5000, power("b.in", false))].into_iter().chain(both.map(|what| (9000, what))).collect();
            assert_eq!(heard(list), ["10000 b.in says low"]);
        }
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
        for change in [plug("b.in", false), Do::Change(LinkChange::Cut)] {
            let mut list = out();
            list.push((3000, change));
            assert_eq!(heard(list), ["1200 b.in says low", "6000 b.in lost"]);
        }
    }

    /// Back for less than one smallest delay and out again: the word of the wire, which is still to come, does not tell what came after that.
    #[test]
    fn the_plug_of_the_reader_is_back_for_a_moment() {
        for away in [power as fn(&str, bool) -> Do, plug] {
            let said = |more: Vec<(u64, Do)>| {
                let begin = vec![(0, set("delay", 5000_u32.into())), (0, drive(Level::High)), (1000, away("b.in", false)), (5200, away("b.in", true)), (5700, plug("b.in", false))];
                heard(begin.into_iter().chain(more).collect()).into_iter().filter(|l| l.contains("high") || l.contains("lost")).collect::<Vec<_>>()
            };
            assert_eq!(said(vec![]), ["6000 b.in lost"]);
            // In and out once more behind the level: its first word still knows nothing of it, and the second one tells it
            let twice = said(vec![(6050, plug("b.in", true)), (6100, plug("b.in", false))]);
            assert_eq!(twice, ["6000 b.in lost", "7050 b.in says high"]);
            // In again after the level has come, and before the first word: told by its own word
            assert_eq!(said(vec![(6100, plug("b.in", true))]), ["6000 b.in lost", "7100 b.in says high"]);
        }
        // The level was there before the plug was out again: that is told, and then the pull
        let list = vec![(0, drive(Level::High)), (5000, plug("b.in", false)), (7000, plug("b.in", true)), (7500, plug("b.in", false))];
        assert_eq!(heard(list), ["1000 b.in high", "6000 b.in says low", "8000 b.in says high", "8500 b.in says low"]);
    }

    /// What the wire says by itself reaches a reader at its moment, also one that is back for less than one smallest delay.
    #[test]
    fn the_wire_speaks_to_a_reader_that_is_just_back() {
        let list = |more: Vec<(u64, Do)>| {
            let begin = vec![(0, drive(Level::High)), (5000, Do::Change(LinkChange::Cut)), (6500, plug("b.in", false))];
            heard(begin.into_iter().chain(more).collect())
        };
        // Repaired at 8000, so the far end has the level at 9000. Back at 8500, its own word comes at 9500
        let said = list(vec![(8000, Do::Change(LinkChange::Restore)), (8500, plug("b.in", true))]);
        assert_eq!(said, ["1000 b.in high", "6000 b.in says low", "9000 b.in says high", "9500 b.in says high"]);
        // The pull for the pulled plug and a level that it missed, both at 6000: the level is the last word
        let list = vec![(0, set("delay", 4000_u32.into())), (1000, drive(Level::High)), (5000, plug("b.in", false)), (5500, plug("b.in", true))];
        assert_eq!(heard(list), ["6000 b.in lost", "6000 b.in says high", "6500 b.in says high"]);
    }

    /// A cut works one smallest delay later, whatever the driver does in that time. What comes to the far end in that same moment does not take its place
    /// for good: a second cut loses that, and the first one stays.
    #[test]
    fn a_second_cut_before_the_first_one_works() {
        let (cut, restore) = (|| Do::Change(LinkChange::Cut), || Do::Change(LinkChange::Restore));
        let list = vec![(0, drive(Level::High)), (8500, cut()), (8500, restore()), (8500, drive(Level::Low)), (9000, cut())];
        assert_eq!(heard(list), ["1000 b.in high", "9500 b.in lost", "9500 b.in says low"]);
        let high = |more: Vec<(u64, Do)>| {
            let begin = vec![(0, drive(Level::High)), (5000, drive(Level::Open)), (8500, cut()), (8500, restore()), (8500, drive(Level::High))];
            heard(begin.into_iter().chain(more).collect())
        };
        assert_eq!(high(vec![]), ["1000 b.in high", "6000 b.in low", "9500 b.in high"]);
        assert_eq!(high(vec![(9000, cut())]), ["1000 b.in high", "6000 b.in low", "9500 b.in lost"]);
        assert_eq!(heard(vec![(0, drive(Level::High)), (8500, cut()), (8500, restore()), (9000, cut())]), ["1000 b.in high", "9500 b.in says low"]);
    }

    /// A level that a cut has taken away keeps its moment in the recording, and the next one does not wait for it.
    #[test]
    fn a_level_that_is_lost_holds_up_nothing() {
        let (cut, restore) = (Do::Change(LinkChange::Cut), Do::Change(LinkChange::Restore));
        let list = vec![
            (0, set("delay", 50_000_u32.into())),
            (0, drive(Level::High)),
            (10_000, cut),
            (20_000, set("delay", 0_u32.into())),
            (20_000, restore),
            (25_000, drive(Level::Low)),
        ];
        assert_eq!(heard(list), ["21000 b.in says high", "26000 b.in low", "51000 b.in lost"]);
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
