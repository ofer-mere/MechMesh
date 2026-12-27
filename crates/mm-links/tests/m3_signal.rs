//! Rule tests of the signal wire (`signal-wire` with two ends, `signal-net` with more): rules 2 and 10 of `docs/design/exact-rules.md`, and the
//! documentation of `Link` and `Level`. The smallest delay is 1,000 ns. `button.out` drives; `drive.stop` and, on a net, `lamp.in` read.
//!
//! A level that a driver sends comes as an arrival (`1000 high`), one that the wire makes by itself as a report (`1000 says low`).

mod m3_kit;
use m3_kit as kit;

use kit::*;
use mm_contract::*;
use mm_types::{Seed, Time};

const S: u64 = 1_000_000_000;
const MS: u64 = 1_000_000;

const HIGH: Offer = Offer::Level(Level::High);
const LOW: Offer = Offer::Level(Level::Low);
const OPEN: Offer = Offer::Level(Level::Open);
const DOWN: Option<Pull> = Some(Pull::Down);
const UP: Option<Pull> = Some(Pull::Up);

fn pin(name: &str, role: PinRole, pull: Option<Pull>) -> (PortName, PortSpec) {
    let mut line = SignalLine::new(role);
    line.pull = pull;
    (port(name), PortSpec::new("gpio", true, Some(Line::Signal(line))))
}
fn wire(make: Make, pull: Option<Pull>) -> Plan {
    net(make, "signal-wire", vec![pin("button.out", PinRole::Output, None), pin("drive.stop", PinRole::Input, pull)])
}
fn net<'a>(make: Make<'a>, behaviour: &str, ends: Vec<(PortName, PortSpec)>) -> Plan<'a> {
    let spec = LinkSpec::new("wire", "core/signal-wire", behaviour, count(1000), ends.iter().map(|(name, _)| name.clone()).collect());
    Plan { make, spec, ends, seed: 1 }
}
fn press(at: u64, level: Offer) -> (u64, Do) {
    offer(at, "button.out", level)
}

fn what_a_wire_is(make: Make) {
    let facts = wire(make, DOWN).link().facts();
    assert_eq!((facts.smallest_delay_ns, facts.keeps_order, facts.ports_notice_cut, facts.sends_again), (1000, true, false, false));
    let refused = |change: &dyn Fn(&mut Plan)| {
        let mut plan = wire(make, DOWN);
        change(&mut plan);
        assert!(plan.made().is_err_and(|sentence| !sentence.is_empty()));
    };
    refused(&|plan| plan.spec.sends_again = true);
    refused(&|plan| drop(plan.spec.conditions.insert("loss".into(), share("0.1"))));
    refused(&|plan| drop(plan.spec.settings.insert("colour".into(), whole(1))));
    refused(&|plan| plan.ends[0].1 = PortSpec::new("can", true, None));
    // "A second driver is refused before the run"
    refused(&|plan| plan.ends[1] = pin("drive.stop", PinRole::Output, None));
}

fn what_can_change(make: Make) {
    let plan = wire(make, DOWN);
    takes_the_common_changes(&plan, "drive.stop");
    let delay = |value| plan.takes(&LinkChange::Set { key: "delay".into(), value, from: None });
    assert!(delay(whole(0)) && delay(whole(MS as i64)) && !delay(whole(-1)) && !delay(Value::Switch(true)));
}

/// "A driver's first level arrives one delay later", with every time that the records hold. At time 0 nobody is told anything.
fn a_level_arrives_one_delay_later(make: Make) {
    let said = wire(make, DOWN).run(&[press(5, HIGH)], S);
    let (from, to) = (port("button.out"), port("drive.stop"));
    assert_eq!(said.tx, [(5, Sent::new(count(0), from.clone(), Item::Level(Level::High), vec![Leg::new(to.clone(), t(1005))]))]);
    assert_eq!(said.rx, [(1005, Delivery::new(count(0), from, to, t(5), vec![Item::Level(Level::High)], vec![]))]);
    assert_eq!((said.lines.len(), said.end()), (2, (1, 0, 0)));
    for start in [cut(0), plug(0, "button.out", false), power(0, "button.out", false)] {
        assert_eq!(wire(make, DOWN).run(&[start], S).lines.len(), 0, "at the beginning every reader sees its own pull, and nothing changed");
    }
}

/// `Level`: "a level that is offered again unchanged is sent and delivered like any other. Of two levels that one port offers in one instant the
/// first is sent and lost, and the second arrives." Each has a `tx` of its own, the first an `rx` that is lost for each reader, and it is no drop.
fn the_same_level_and_two_levels(make: Make) {
    let said = wire(make, DOWN).run(&[press(0, HIGH), press(MS, HIGH), look(2 * MS, &["count"]), press(3 * MS, LOW), press(3 * MS, OPEN), press(3 * MS, HIGH)], S);
    assert_eq!(said.heard("drive.stop"), ["1000 high", "1001000 high", "3001000 high"]);
    assert_eq!((said.only(&["shows"]), said.end()), (vec!["2000000 shows count=2/0/0"], (3, 2, 0)));
    let said = two_readers(make).run(&[press(5, LOW), press(5, HIGH)], S);
    let expected = [
        "5 tx 0.0 button.out low",
        "5 tx 1.0 button.out high",
        "1005 rx 0 button.out>drive.stop lost @5",
        "1005 rx 0 button.out>lamp.in lost @5",
        "1005 rx 1 button.out>drive.stop high @5",
        "1005 rx 1 button.out>lamp.in high @5",
    ];
    assert_eq!((said.lines.iter().map(String::as_str).collect::<Vec<_>>(), said.end()), (expected.to_vec(), (1, 1, 0)));
}

/// A net with `drive.stop`, pulled down, and `lamp.in`, pulled up.
fn two_readers(make: Make) -> Plan {
    net(make, "signal-net", vec![pin("button.out", PinRole::Output, None), pin("drive.stop", PinRole::Input, DOWN), pin("lamp.in", PinRole::Input, UP)])
}

/// `changes`: "how often what a reader sees became another level, summed over all readers, counted at the moment at which the reader sees it. The
/// pull at time 0 is no change." The drive begins with low and the lamp with high.
fn changes_are_what_the_readers_see(make: Make) {
    let list = [press(0, HIGH), press(MS, OPEN), press(2 * MS, HIGH), press(3 * MS, HIGH), cut(4 * MS), restore(5 * MS), press(6 * MS, LOW)];
    // Who sees something new: the drive high | the drive low | the drive high | nobody | the drive low, by the cut | the drive high | both low
    let sums = [(0, 0), (999, 0), (1000, 1), (1_000_999, 1), (1_001_000, 2), (2_001_000, 3), (3_001_000, 3), (4_000_999, 3), (4_001_000, 4), (5_001_000, 5), (6_001_000, 7)];
    let looks: Vec<_> = sums.iter().map(|(at, _)| look(*at, &["changes"])).collect();
    let said = two_readers(make).run(&[&list[..], &looks[..]].concat(), S);
    assert_eq!(said.only(&["shows"]), sums.map(|(at, sum)| format!("{at} shows changes={sum}")));
}

/// "The level that a port is told again after its power or its plug came back counts only if it differs." At 1 ms the reader is off and sees high
/// again at 2.001 ms; then the button opens while it is off, and it sees low. Of two levels in one instant only the second is seen.
fn changes_after_the_power_came_back(make: Make) {
    let after = |list: &[(u64, Do)]| {
        let said = wire(make, DOWN).run(&[list, &[look(9 * MS, &["changes"])]].concat(), S);
        said.only(&["shows"])[0].rsplit_once('=').unwrap().1.parse::<u32>().unwrap()
    };
    let same = [press(0, HIGH), power(MS, "drive.stop", false), power(2 * MS, "drive.stop", true)];
    assert_eq!(after(&same), 1);
    assert_eq!(after(&[&same[..], &[power(3 * MS, "drive.stop", false), press(4 * MS, LOW), power(5 * MS, "drive.stop", true)]].concat()), 2);
    // Low is what the pull gives already, with the plug and without it
    assert_eq!(after(&[press(0, LOW), plug(MS, "drive.stop", false), plug(2 * MS, "drive.stop", true)]), 0);
    // High, the pull, and high again
    assert_eq!(after(&[press(0, HIGH), plug(MS, "drive.stop", false), plug(2 * MS, "drive.stop", true)]), 3);
    assert_eq!([after(&[press(0, HIGH), press(0, LOW)]), after(&[press(0, LOW), press(0, HIGH)])], [0, 1]);
}

/// "An unplugged reader hears its pull as a level only if that changes the level it had": no record for an unchanged one. Its plug back in is told
/// always.
fn an_unplugged_reader(make: Make) {
    let list = |level: &Offer| [press(0, level.clone()), plug(MS, "drive.stop", false), plug(2 * MS, "drive.stop", true)];
    let heard = |pull, level| wire(make, pull).run(&list(&level), S).heard("drive.stop");
    assert_eq!(heard(DOWN, HIGH), ["1000 high", "1001000 says low", "2001000 says high"]);
    assert_eq!(heard(DOWN, LOW), ["1000 low", "2001000 says low"]);
    assert_eq!(heard(UP, HIGH), ["1000 high", "2001000 says high"]);
    assert_eq!(heard(None, LOW), ["1000 low", "1001000 says open", "2001000 says low"]);
    // The other reader of a net sees no difference
    let said = two_readers(make).run(&list(&HIGH), S);
    assert_eq!((said.heard("drive.stop").len(), said.heard("lamp.in")), (3, vec!["1000 high".to_string()]));
}

/// "`open`, a cut, an unplugged driver or a driver without power give the reader's own `pull`": press, cut, unplug and power off look the same.
/// `down` is low, `up` is high (then the button that closes to high never stops a drive that stops at low), and without a pull it is open.
fn four_ways_to_open_a_wire(make: Make) {
    for (pull, sees) in [(DOWN, "low"), (UP, "high"), (None, "open")] {
        // A closed contact, wired so that the opening can be seen
        let closed = if pull == UP { LOW } else { HIGH };
        let plan = wire(make, pull);
        let after = |what: (u64, Do)| plan.run(&[press(0, closed.clone()), what], S).heard("drive.stop")[1..].to_vec();
        assert_eq!(after(press(MS, OPEN)), [format!("1001000 {sees}")]);
        for what in [cut(MS), plug(MS, "button.out", false), power(MS, "button.out", false)] {
            assert_eq!(after(what), [format!("1001000 says {sees}")]);
        }
    }
}

/// "A reader gets a level only when what it sees changes": the wire carried low already, and a pull down gives low.
fn a_cut_that_changes_nothing(make: Make) {
    let said = wire(make, DOWN).run(&[press(0, LOW), cut(MS), restore(2 * MS), plug(3 * MS, "button.out", false)], S);
    assert_eq!(said.heard("drive.stop"), ["1000 low"]);
}

/// After a repair the reader sees what the driver holds now, also if that came during the cut, where it was lost (`drop`, no `tx`).
fn the_wire_is_whole_again(make: Make) {
    let said = wire(make, None).run(&[press(0, HIGH), cut(MS), look(MS, &["up"]), restore(2 * MS), look(2 * MS, &["up"])], S);
    assert_eq!(said.heard("drive.stop"), ["1000 high", "1001000 says open", "2001000 says high"]);
    assert_eq!(said.only(&["shows"]), ["1000000 shows up=false", "2000000 shows up=true"]);
    for (off, on) in [(cut(MS), restore(3 * MS)), (plug(MS, "button.out", false), plug(3 * MS, "button.out", true))] {
        let said = wire(make, None).run(&[press(0, HIGH), off, press(2 * MS, LOW), on], S);
        assert_eq!(said.heard("drive.stop"), ["1000 high", "1001000 says open", "3001000 says low"]);
        assert_eq!((said.only(&["drop"]), said.tx.len(), said.end()), (vec!["2000000 drop 1 button.out cut"], 1, (1, 1, 0)));
    }
}

/// `Power { on: false }`: "its pins are open". A driver that starts again drives nothing until it sends a level.
fn a_driver_starts_again(make: Make) {
    let said = wire(make, DOWN).run(&[press(0, HIGH), power(MS, "button.out", false), power(2 * MS, "button.out", true), press(3 * MS, HIGH)], S);
    assert_eq!(said.heard("drive.stop"), ["1000 high", "1001000 says low", "3001000 high"]);
}

/// "An item whose last bit had left the port before `t` (.., a level) arrives as usual": the driver loses its power while the level is on its way.
/// The pull follows one delay after the loss.
fn a_level_on_its_way_when_the_driver_dies(make: Make) {
    let said = wire(make, DOWN).run(&[press(0, HIGH), power(500, "button.out", false)], S);
    assert_eq!((said.heard("drive.stop"), said.end()), (vec!["1000 high".to_string(), "1500 says low".into()], (1, 0, 0)));
}

/// `Link::change`: the port that gets its power or its plug is told what it sees one smallest delay later, "also if it is what it was before". What
/// arrives without power, or in the instant in which the power comes, is lost.
fn a_reader_starts_again(make: Make) {
    let plan = wire(make, DOWN);
    let said = plan.run(&[press(0, HIGH), power(MS, "drive.stop", false), power(MS, "drive.stop", true)], S);
    assert_eq!(said.heard("drive.stop"), ["1000 high", "1001000 says high"]);
    let said = plan.run(&[press(0, HIGH), power(MS, "drive.stop", false), press(2 * MS - 1000, LOW), power(2 * MS, "drive.stop", true)], S);
    assert_eq!((said.heard("drive.stop"), said.end()), (vec!["1000 high".to_string(), "2001000 says low".into()], (1, 1, 0)));
    assert_eq!(said.only(&["rx"])[1], "2000000 rx 1 button.out>drive.stop lost @1999000");
}

/// Rule 2: the delay changes to 0 at 0.5 ms. The first level keeps its time, 1 ms + 1,000, and the second, which would come at 501,000, does not
/// overtake it. A cut loses what is on its way, with an `rx` that says so when it would have arrived; the reader, which saw low all the time, hears
/// nothing of it and counts no change, but sees the driver after the repair.
fn a_delay_changes_and_a_cut_on_the_way(make: Make) {
    let slow = set(0, "delay", whole(MS as i64));
    let said = wire(make, DOWN).run(&[slow.clone(), press(0, HIGH), set(MS / 2, "delay", whole(0)), press(MS / 2, LOW)], S);
    assert_eq!(said.heard("drive.stop"), ["1001000 high", "1001000 low"]);
    let list = [slow, press(0, HIGH), cut(MS / 2), look(MS / 2, &["count"]), set(2 * MS, "delay", whole(0)), look(2 * MS, &["count", "changes"]), restore(3 * MS)];
    let said = wire(make, DOWN).run(&list, S);
    assert_eq!((said.heard("drive.stop"), said.end()), (vec!["3001000 says high".to_string()], (0, 1, 0)));
    let lost = ["500000 shows count=0/0/1", "1001000 rx 0 button.out>drive.stop lost @0", "2000000 shows count=0/1/0 changes=0"];
    assert_eq!(said.only(&["rx", "drop", "shows"]), lost);
}

/// "One driver, any number of readers", each with its own pull. One level is one unit, delivered if one reader got it.
fn a_net_with_two_readers(make: Make) {
    let plan = two_readers(make);
    let said = plan.run(&[press(0, HIGH), press(MS, OPEN), press(2 * MS, HIGH), cut(3 * MS)], S);
    assert_eq!(said.heard("drive.stop"), ["1000 high", "1001000 low", "2001000 high", "3001000 says low"]);
    // The lamp sees high all the time. Every level of the driver arrives there; the cut changes nothing for it
    assert_eq!(said.heard("lamp.in"), ["1000 high", "1001000 high", "2001000 high"]);
    assert_eq!(said.end(), (3, 0, 0));
    let said = plan.run(&[power(0, "lamp.in", false), press(MS, HIGH)], S);
    assert_eq!((said.heard("drive.stop"), said.end()), (vec!["1001000 high".to_string()], (1, 0, 0)));
}

/// "A second driver on a wire" is a fault, and so is anything that is not a level.
fn who_is_at_fault(make: Make) {
    let said = wire(make, DOWN).run(&[offer(1, "drive.stop", HIGH), offer(2, "button.out", Offer::bytes([1]))], S);
    assert_eq!((said.lines.clone(), said.end()), (vec!["1 fault drive.stop".to_string(), "2 fault button.out".into()], (0, 0, 0)));
}

/// "The same state twice changes nothing, and nobody is told anything."
fn the_same_state_twice(make: Make) {
    let plan = wire(make, None);
    let once = [
        press(0, HIGH),
        cut(MS),
        restore(2 * MS),
        plug(3 * MS, "drive.stop", false),
        plug(4 * MS, "drive.stop", true),
        power(5 * MS, "drive.stop", false),
        power(6 * MS, "drive.stop", true),
    ];
    let twice: Vec<_> = once.iter().flat_map(|what| if matches!(what.1, Do::Change(_)) { vec![what.clone(), (what.0 + 5, what.1.clone())] } else { vec![what.clone()] }).collect();
    assert_eq!(plan.run(&once, S).lines, plan.run(&twice, S).lines);
    let said = plan.run(&[press(0, HIGH), restore(MS), plug(MS, "drive.stop", true), power(MS, "drive.stop", true)], S);
    assert_eq!(said.heard("drive.stop"), ["1000 high"]);
}

checks![
    what_a_wire_is,
    what_can_change,
    a_level_arrives_one_delay_later,
    the_same_level_and_two_levels,
    changes_are_what_the_readers_see,
    changes_after_the_power_came_back,
    an_unplugged_reader,
    four_ways_to_open_a_wire,
    a_cut_that_changes_nothing,
    the_wire_is_whole_again,
    a_driver_starts_again,
    a_level_on_its_way_when_the_driver_dies,
    a_reader_starts_again,
    a_delay_changes_and_a_cut_on_the_way,
    a_net_with_two_readers,
    who_is_at_fault,
    the_same_state_twice,
];

// ---- A small wire of our own, right and wrong ------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    AtOnce,
    OnlyChanges,
    FirstOfTwo,
    FirstIsADrop,
    CountsWhatArrives,
    CountsTheWireOnce,
    CountsWhenItIsSent,
    CountsEveryTelling,
    CountsThePull,
    SilentForTheUnplugged,
    TellsTheUnpluggedAlways,
    CutLeavesNoRx,
    PullIsAlwaysDown,
    KeepsTheLastLevel,
    TellsAlways,
    ForgetsTheDriver,
    DriverKeepsItsLevel,
    BreaksWhatLeft,
    TellsNobodyNew,
    PowerAtOnce,
    Overtakes,
    CountsReaders,
    AnybodyDrives,
    TellsAgain,
    TakesAnyChange,
    MadeOfAnything,
}

struct Pin {
    name: PortName,
    line: SignalLine,
    plugged: bool,
    power: Option<u64>,
    /// What it sees, or will see when everything has arrived
    sees: Level,
    /// What it was told last, or its pull
    had: Level,
}

struct Going {
    n: u64,
    at: u64,
    level: Level,
    arrives: u64,
    lost: bool,
}

struct Wire {
    wrong: Wrong,
    pins: Vec<Pin>,
    driver: usize,
    drives: Level,
    offered: Vec<(u64, u64, Level)>,
    going: Vec<Going>,
    delay: u64,
    cut: bool,
    count: u64,
    delivered: u64,
    lost: u64,
    changes: i64,
    drops: Vec<Dropped>,
    reports: Vec<(u64, Report)>,
}

fn wrong_wire(wrong: Wrong, spec: &LinkSpec, ends: &[(PortName, PortSpec)]) -> Made {
    let anything = wrong == Wrong::MadeOfAnything;
    let pin = |(name, facts): &(PortName, PortSpec)| match &facts.line {
        Some(Line::Signal(line)) => Ok(Pin { name: name.clone(), line: line.clone(), plugged: true, power: Some(0), sees: pull(line, wrong), had: pull(line, wrong) }),
        _ => Err("no pin".to_string()),
    };
    let pins: Vec<Pin> = ends.iter().map(pin).collect::<Result<_, _>>()?;
    let drivers = pins.iter().filter(|p| p.line.role == PinRole::Output).count();
    if !anything && (spec.sends_again || !spec.conditions.is_empty() || !spec.settings.is_empty() || drivers != 1) {
        return Err("refused".into());
    }
    let driver = pins.iter().position(|p| p.line.role == PinRole::Output).unwrap();
    let changes = if wrong == Wrong::CountsThePull { pins.len() as i64 - 1 } else { 0 };
    let (offered, going, drops, reports) = (vec![], vec![], vec![], vec![]);
    Ok(Box::new(Wire { wrong, pins, driver, drives: Level::Open, offered, going, delay: 0, cut: false, count: 0, delivered: 0, lost: 0, changes, drops, reports }))
}

fn pull(line: &SignalLine, wrong: Wrong) -> Level {
    match line.pull {
        Some(Pull::Up) if wrong != Wrong::PullIsAlwaysDown => Level::High,
        None => Level::Open,
        _ => Level::Low,
    }
}

impl Wire {
    fn is(&self, name: &PortName) -> Option<usize> {
        self.pins.iter().position(|p| p.name == *name)
    }
    fn seen(&self, i: usize, level: Level) -> Level {
        if level == Level::Open { pull(&self.pins[i].line, self.wrong) } else { level }
    }
    /// What the wire puts on this pin now.
    fn present(&self, i: usize) -> Level {
        let (driver, reader) = (&self.pins[self.driver], &self.pins[i]);
        let whole = !self.cut && driver.plugged && driver.power.is_some() && reader.plugged;
        self.seen(i, if whole { self.drives } else { Level::Open })
    }
    /// After a change: every reader whose view is another one now is told, and `new` in any case.
    fn look(&mut self, now: u64, new: Option<usize>) {
        for i in (0..self.pins.len()).filter(|i| *i != self.driver) {
            let sees = self.present(i);
            if self.wrong == Wrong::SilentForTheUnplugged && !self.pins[i].plugged {
                self.pins[i].sees = sees;
                continue;
            }
            let told = (self.wrong == Wrong::TellsTheUnpluggedAlways && !self.pins[i].plugged)
                || (new == Some(i) && self.wrong != Wrong::TellsNobodyNew)
                || sees != self.pins[i].sees
                || self.wrong == Wrong::TellsAlways;
            if told && self.pins[i].power.is_some() && self.wrong != Wrong::KeepsTheLastLevel {
                self.reports.push((now + 1000, Report::new(self.pins[i].name.clone(), What::Level(sees))));
            }
            self.pins[i].sees = sees;
        }
    }
    fn break_off(&mut self) {
        if self.going.is_empty() {
            return;
        }
        // What is on its way never comes, so the reader still sees what it had
        self.going.iter_mut().for_each(|g| g.lost = true);
        self.pins.iter_mut().for_each(|p| p.sees = p.had);
        if self.wrong == Wrong::CutLeavesNoRx {
            self.lost += std::mem::take(&mut self.going).len() as u64;
        }
    }
    /// This reader sees this now.
    fn shows(&mut self, i: usize, level: Level, again: bool) {
        let first = (0..self.pins.len()).find(|k| *k != self.driver) == Some(i);
        self.changes += i64::from(match self.wrong {
            Wrong::CountsWhenItIsSent => false,
            Wrong::CountsWhatArrives => true,
            Wrong::CountsTheWireOnce => first && self.pins[i].had != level,
            Wrong::CountsEveryTelling => again || self.pins[i].had != level,
            _ => self.pins[i].had != level,
        });
        self.pins[i].had = level;
    }
}

impl Link for Wire {
    fn facts(&self) -> LinkFacts {
        LinkFacts::new(1000)
    }
    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        let i = self.is(from).ok_or_else(|| LinkError::NotMyPort(from.clone()))?;
        let level = match item {
            Offer::Level(level) if i == self.driver || self.wrong == Wrong::AnybodyDrives => *level,
            _ => return Err(LinkError::AtFault { port: from.clone(), why: "sent what this wire cannot carry".into() }),
        };
        let n = self.count;
        self.count += 1;
        if self.wrong != Wrong::ForgetsTheDriver || !(self.cut || !self.pins[i].plugged) {
            self.drives = level;
        }
        if self.cut || !self.pins[i].plugged {
            self.lost += 1;
            self.drops.push(Dropped::new(count(n), from.clone(), Why::Cut));
        } else {
            self.offered.push((n, at.ns(), level));
        }
        Ok(())
    }
    fn decide(&mut self, t: Time, out: &mut Vec<Sent>) {
        let offered = std::mem::take(&mut self.offered);
        let last = if self.wrong == Wrong::FirstOfTwo { 0 } else { offered.len().saturating_sub(1) };
        for (k, (n, at, level)) in offered.into_iter().enumerate() {
            if k != last && self.wrong == Wrong::FirstIsADrop {
                self.lost += 1;
                self.drops.push(Dropped::new(count(n), self.pins[self.driver].name.clone(), Why::Replaced));
                continue;
            }
            let mut arrives = t.ns() + self.delay + if self.wrong == Wrong::AtOnce { 1 } else { 1000 };
            if self.wrong != Wrong::Overtakes {
                arrives = arrives.max(self.going.iter().map(|g| g.arrives).max().unwrap_or(0));
            }
            if self.wrong == Wrong::OnlyChanges && self.delivered > 0 && self.pins.iter().all(|p| p.sees == level || p.line.role == PinRole::Output) {
                self.delivered += 1;
                continue;
            }
            let legs = (0..self.pins.len()).filter(|i| *i != self.driver).map(|i| Leg::new(self.pins[i].name.clone(), kit::t(arrives))).collect();
            out.push(Sent::new(count(n), self.pins[self.driver].name.clone(), Item::Level(level), legs));
            self.going.push(Going { n, at, level, arrives, lost: k != last });
            if k == last {
                for i in (0..self.pins.len()).filter(|i| *i != self.driver) {
                    let sees = self.seen(i, level);
                    self.changes += i64::from(self.wrong == Wrong::CountsWhenItIsSent && sees != self.pins[i].sees);
                    self.pins[i].sees = sees;
                }
            }
        }
    }
    fn next(&self) -> Option<Time> {
        self.going.iter().map(|g| g.arrives).chain(self.reports.iter().map(|r| r.0)).min().map(kit::t)
    }
    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>) {
        let now = t.ns();
        for g in take_if(&mut self.going, |g| g.arrives == now) {
            let mut got = 0;
            for i in 0..self.pins.len() {
                if i == self.driver {
                    continue;
                }
                let powered = self.pins[i].power.is_some_and(|from| from <= now || self.wrong == Wrong::PowerAtOnce);
                let good = powered && self.pins[i].plugged && !g.lost;
                got += u64::from(good);
                if good {
                    self.shows(i, self.seen(i, g.level), false);
                }
                let (items, lost) = if good { (vec![Item::Level(self.seen(i, g.level))], vec![]) } else { (vec![], vec![0]) };
                out.push(Delivery::new(count(g.n), self.pins[self.driver].name.clone(), self.pins[i].name.clone(), kit::t(g.at), items, lost));
            }
            if self.wrong == Wrong::CountsReaders {
                (self.delivered, self.count) = (self.delivered + got, self.count + got.saturating_sub(1));
            } else {
                *(if got > 0 { &mut self.delivered } else { &mut self.lost }) += 1;
            }
        }
    }
    fn counters(&self) -> Counters {
        Counters::new(count(self.delivered), count(self.lost), count(self.count - self.delivered - self.lost)).unwrap()
    }
    fn change(&mut self, t: Time, change: &LinkChange) -> Result<(), ChangeError> {
        self.can_change(change)?;
        let now = t.ns();
        let mut new = None;
        match change {
            LinkChange::Cut => {
                if !self.cut {
                    self.break_off();
                }
                self.cut = true;
            }
            LinkChange::Restore => self.cut = false,
            LinkChange::Set { value: Value::Whole(ns), .. } => self.delay = ns.get() as u64,
            LinkChange::Plug { port, inside } => {
                let i = self.is(port).unwrap();
                new = (*inside && (!self.pins[i].plugged || self.wrong == Wrong::TellsAgain)).then_some(i);
                self.pins[i].plugged = *inside;
            }
            LinkChange::Power { port, on } => {
                let i = self.is(port).unwrap();
                new = (*on && self.pins[i].power.is_none()).then_some(i);
                self.pins[i].power = on.then(|| self.pins[i].power.unwrap_or(now + 1));
                if i == self.driver && !on && self.wrong != Wrong::DriverKeepsItsLevel {
                    self.drives = Level::Open;
                    if self.wrong == Wrong::BreaksWhatLeft {
                        self.break_off();
                    }
                }
            }
            _ => unreachable!(),
        }
        self.look(now, new);
        Ok(())
    }
    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError> {
        let good = match change {
            LinkChange::Cut | LinkChange::Restore => true,
            LinkChange::Plug { port, .. } | LinkChange::Power { port, .. } => self.is(port).is_some(),
            LinkChange::Set { key, value: Value::Whole(ns), from: None } => key == "delay" && ns.get() >= 0,
            _ => false,
        };
        if good || self.wrong == Wrong::TakesAnyChange { Ok(()) } else { Err(ChangeError::new("no")) }
    }
    fn report(&mut self, t: Time, out: &mut Vec<Report>) {
        for (_, said) in take_if(&mut self.reports, |r| r.0 == t.ns()) {
            let (i, What::Level(level)) = (self.is(&said.to).unwrap(), &said.what) else { unreachable!() };
            self.shows(i, *level, true);
            out.push(said);
        }
    }
    fn drops(&mut self, _: Time, out: &mut Vec<Dropped>) {
        out.append(&mut self.drops);
    }
    fn outputs(&self, _: Time, out: &mut std::collections::BTreeMap<String, Value>) {
        out.insert("up".into(), Value::Switch(!self.cut));
        out.insert("changes".into(), whole(self.changes));
    }
}

#[test]
fn every_check_can_be_passed_and_finds_its_wrong_wire() {
    macro_rules! wrong {
        ($($what:ident: $($check:ident),*;)*) => {
            &[$((stringify!($what), &|s: &LinkSpec, e: &[(PortName, PortSpec)], _: &Seed| wrong_wire(Wrong::$what, s, e), &[$(stringify!($check)),*])),*]
        };
    }
    let wrong: &[(&str, Make, &[&str])] = wrong![
        AtOnce: a_level_arrives_one_delay_later;
        OnlyChanges: the_same_level_and_two_levels;
        FirstOfTwo: the_same_level_and_two_levels, changes_after_the_power_came_back;
        FirstIsADrop: the_same_level_and_two_levels;
        CountsWhatArrives: changes_are_what_the_readers_see, changes_after_the_power_came_back;
        CountsTheWireOnce: changes_are_what_the_readers_see;
        CountsWhenItIsSent: changes_are_what_the_readers_see;
        CountsEveryTelling: changes_after_the_power_came_back;
        CountsThePull: changes_are_what_the_readers_see;
        SilentForTheUnplugged: an_unplugged_reader;
        TellsTheUnpluggedAlways: an_unplugged_reader;
        CutLeavesNoRx: a_delay_changes_and_a_cut_on_the_way;
        PullIsAlwaysDown: four_ways_to_open_a_wire, a_net_with_two_readers;
        KeepsTheLastLevel: four_ways_to_open_a_wire;
        TellsAlways: a_level_arrives_one_delay_later, a_cut_that_changes_nothing;
        ForgetsTheDriver: the_wire_is_whole_again;
        DriverKeepsItsLevel: a_driver_starts_again;
        BreaksWhatLeft: a_level_on_its_way_when_the_driver_dies;
        TellsNobodyNew: a_reader_starts_again;
        PowerAtOnce: a_reader_starts_again;
        Overtakes: a_delay_changes_and_a_cut_on_the_way;
        CountsReaders: a_net_with_two_readers;
        AnybodyDrives: who_is_at_fault;
        TellsAgain: the_same_state_twice;
        TakesAnyChange: what_can_change;
        MadeOfAnything: what_a_wire_is;
    ];
    try_checks(CHECKS, &|s, e, _| wrong_wire(Wrong::Nothing, s, e), wrong);
}
