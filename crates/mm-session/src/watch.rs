//! What the session looks at after an instant: the values for tests, and the delays of every link.
//!
//! **When it looks.** At the end of an instant in which something happened ([`Progress::happened`]), at each whole multiple of [`EVERY_NS`] from 0 on, at
//! the corners of the paths, at the end, and at the moments that a test asks for, which count for that test alone. It does not look at the end of an
//! instant in which a part only woke up. So a result rests only on what the recording holds and on fixed moments. These moments show in no recording.
//!
//! The engine does not know what a test is. It hands out what happened, and this file puts the values together that a test can ask for:
//! outputs of parts and links, counters, delays, power and positions.
//!
//! **Delays.** They are computed here once, for all kinds of links. The delay of one arrival is the time of its instant minus
//! [`Arrived::sent_at`](mm_engine::Arrived::sent_at): for bytes the first bit of the piece on the wire, for a frame the moment at which the port got it.
//! Every receiver counts for itself, and everything from 0 to now.

use crate::lines::{Gone, LifeWord, LinkState, PartState};
use mm_contract::{AskedRecord, Counters, Does, LinkSpec, Looked, PortChange, PortName, Sink, System, TestRecord, TestSpec, Value, Whole};
use mm_engine::{Engine, Life, Progress};
use mm_scenario::{Breaking, Generated, Judge, Quiet, TestOutcome, Values};
use mm_types::{Decimal, Time};
use mm_world::Bodies;
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

/// What moves without a record, as a body on its path or the load of a bus, is looked at so often: 100 ms. A choice of MechMesh.
const EVERY_NS: u64 = 100_000_000;
const DELAY_MEAN: &str = "delay_mean";
const DELAY_MAX: &str = "delay_max";
const DELIVERED_RATIO: &str = "delivered_ratio";

/// What a run is for.
pub(crate) enum Pass {
    /// Its tests are judged.
    Judged,
    /// The first pass before every link is broken: it only measures.
    Quiet,
    /// Every link is broken, one after the other.
    Breaking(Generated),
}

/// Who looks at a run.
enum Looker {
    Nobody,
    Judge(Judge),
    Quiet(Quiet),
    Breaking(Breaking),
}

/// What is collected during a run, beside its recording.
pub(crate) struct Watch {
    looker: Looker,
    /// Moments of the whole run: the corners of the paths, and its end.
    of_the_run: BTreeSet<Time>,
    bodies: Option<Bodies>,
    /// Name of a link to its place in [`System::links`].
    links: BTreeMap<String, usize>,
    /// A port on a link, and the name of that link.
    ports: BTreeMap<PortName, String>,
    delays: Vec<Delay>,
    outputs: BTreeMap<String, BTreeMap<String, Value>>,
    asked: Vec<AskedRecord>,
    /// The parts that are gone, and the ports whose plug is out. What a window shows follows from these, never from news that it can miss.
    gone: BTreeMap<String, Gone>,
    unplugged: BTreeSet<PortName>,
    /// The last instant that was finished.
    until: Option<Time>,
}

/// What a run left behind for its report.
#[derive(Default)]
pub(crate) struct Seen {
    pub tests: Vec<TestOutcome>,
    /// Every event that began.
    pub asked: Vec<AskedRecord>,
    /// The last instant that was finished. None: not one was.
    pub until: Option<Time>,
    /// How each link was at the end.
    pub links: BTreeMap<String, LinkState>,
    /// What the first pass saw.
    pub quiet: Option<Quiet>,
}

/// The delays of everything that arrived on one link.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Delay {
    count: u64,
    sum: u128,
    max: u64,
}

impl Delay {
    fn add(&mut self, ns: u64) {
        self.count += 1;
        self.sum += u128::from(ns);
        self.max = self.max.max(ns);
    }

    /// To the nearest nanosecond, half away from zero. None: nothing has arrived.
    fn mean(&self) -> Option<Value> {
        let count = u128::from(self.count);
        ns((self.sum + count / 2).checked_div(count)?)
    }

    fn max(&self) -> Option<Value> {
        (self.count > 0).then(|| ns(self.max.into())).flatten()
    }
}

fn ns(ns: u128) -> Option<Value> {
    i64::try_from(ns).ok().and_then(|ns| Whole::try_from(ns).ok()).map(Value::Whole)
}

/// The share of what was sent that arrived. What is on its way does not count. **Rounded down** to nine digits after the point, so 1 means that nothing
/// at all was lost. None: nothing has arrived and nothing was lost.
fn delivered_ratio(counters: &Counters) -> Option<Value> {
    let (delivered, lost) = (u128::from(counters.delivered.get()), u128::from(counters.lost.get()));
    let billionths = (delivered * 1_000_000_000).checked_div(delivered + lost)?;
    Decimal::try_from_i128_with_scale(i128::try_from(billionths).ok()?, 9).ok().map(|ratio| Value::Decimal(ratio.normalize().into()))
}

impl Watch {
    pub fn new(system: &System, pass: &Pass, tests: &[TestSpec], bodies: Bodies) -> Watch {
        let looker = match pass {
            Pass::Judged if tests.is_empty() => Looker::Nobody,
            Pass::Judged => Looker::Judge(Judge::new(tests.to_vec(), system.end)),
            Pass::Quiet => Looker::Quiet(Quiet::new(system)),
            Pass::Breaking(generated) => Looker::Breaking(Breaking::new(generated.clone())),
        };
        let of_the_run = bodies.corners().into_iter().chain([system.end]).collect();
        Watch::with(&system.links, looker, Some(bodies), of_the_run)
    }

    /// Nobody looks. What every report needs is collected all the same.
    pub fn nobody() -> Watch {
        Watch::with(&[], Looker::Nobody, None, BTreeSet::new())
    }

    fn with(all: &[LinkSpec], looker: Looker, bodies: Option<Bodies>, of_the_run: BTreeSet<Time>) -> Watch {
        let links = all.iter().enumerate().map(|(at, link)| (link.name.clone(), at)).collect();
        let ports = all.iter().flat_map(|link| link.ends.iter().map(|end| (end.clone(), link.name.clone()))).collect();
        let (delays, outputs, gone) = (vec![Delay::default(); all.len()], BTreeMap::new(), BTreeMap::new());
        Watch { looker, of_the_run, bodies, links, ports, delays, outputs, asked: vec![], gone, unplugged: BTreeSet::new(), until: None }
    }

    /// Moments at which there must be an instant, so that somebody can look. Those of [`EVERY_NS`] would be too many: see [`Watch::next_fixed`].
    pub fn moments(&self) -> Vec<Time> {
        let of_the_tests = match &self.looker {
            Looker::Judge(judge) => judge.moments(),
            Looker::Breaking(breaking) => breaking.moments(),
            Looker::Quiet(_) => vec![],
            Looker::Nobody => return vec![],
        };
        of_the_tests.into_iter().chain(self.of_the_run.iter().copied()).collect()
    }

    /// The next fixed moment, if `t` was one. So the engine is asked for one after the other, from 0 on: 0 is always an instant.
    pub fn next_fixed(&self, t: Time) -> Option<Time> {
        let looks = !matches!(self.looker, Looker::Nobody) && t.ns() % EVERY_NS == 0;
        looks.then(|| t.after(EVERY_NS).ok()).flatten()
    }

    /// What happened in an instant, also in one that was not finished.
    pub fn note(&mut self, progress: &Progress) {
        for arrived in &progress.arrivals {
            if let Some(delay) = self.delays.get_mut(arrived.link) {
                delay.add(progress.time.ns().saturating_sub(arrived.sent_at.ns()));
            }
        }
        self.asked.extend(progress.asked.iter().cloned());
        // In an instant the events come first: who begins again in it can be gone again at its end
        for event in &progress.events {
            match &event.does {
                Does::Restart { part } | Does::Power { part, on: false } => drop(self.gone.remove(part)),
                Does::Port { port, change: PortChange::Plug { inside: true } } => drop(self.unplugged.remove(port)),
                Does::Port { port, change: PortChange::Plug { inside: false } } => drop(self.unplugged.insert(port.clone())),
                _ => {}
            }
        }
        let gone = |life: &Life| (life.record.name.clone(), Gone { what: LifeWord::of(&life.record.what), time: life.record.time });
        self.gone.extend(progress.lives.iter().map(gone));
        if let Looker::Judge(_) = self.looker {
            for (part, outputs) in &progress.outputs {
                // Nearly always the part and the output are known already
                let known = match self.outputs.get_mut(part) {
                    Some(known) => known,
                    None => self.outputs.entry(part.clone()).or_default(),
                };
                known.extend(outputs.iter().map(|(name, value)| (name.clone(), value.clone())));
            }
        }
    }

    /// The instant `t` is over, and it was finished. `happened`: see [`Progress::happened`].
    pub fn look<S: Sink>(&mut self, t: Time, happened: bool, engine: &Engine<S>) {
        self.until = Some(t);
        let for_all = happened || t.ns() % EVERY_NS == 0 || self.of_the_run.contains(&t);
        let mut looker = std::mem::replace(&mut self.looker, Looker::Nobody);
        let now = Now { watch: self, engine, t, counters: OnceCell::new(), links: OnceCell::new(), power: OnceCell::new() };
        match &mut looker {
            Looker::Nobody => {}
            Looker::Judge(judge) if for_all => judge.look(t, &now),
            Looker::Judge(judge) => judge.look_at_ends(t, &now),
            Looker::Quiet(quiet) if for_all => quiet.look(t, &now),
            Looker::Quiet(_) => {}
            Looker::Breaking(breaking) if for_all => breaking.look(t, &now),
            Looker::Breaking(breaking) => breaking.look_at_ends(t, &now),
        }
        self.looker = looker;
    }

    /// How each link is now. Its output `up` stands beside its counters; a link without one works as far as anybody knows.
    pub fn link_states<S: Sink>(&self, engine: &Engine<S>) -> BTreeMap<String, LinkState> {
        let mut outputs = engine.link_outputs();
        let state = |(name, counters): (String, Counters)| {
            let mut outputs = outputs.remove(&name).unwrap_or_default();
            let up = outputs.get("up") != Some(&Value::Switch(false));
            for key in [DELAY_MEAN, DELAY_MAX, DELIVERED_RATIO] {
                outputs.extend(self.measured(&name, key, &counters).map(|value| (key.to_string(), value)));
            }
            (name, LinkState { counters, up, outputs })
        };
        engine.counters().into_iter().map(state).collect()
    }

    /// Every part of which there is something to say.
    pub fn part_states<S: Sink>(&self, engine: &Engine<S>) -> BTreeMap<String, PartState> {
        let off = engine.powered().into_iter().filter(|(_, on)| !on).map(|(part, _)| (part, PartState::Off));
        self.gone.iter().map(|(part, gone)| (part.clone(), PartState::Gone(*gone))).chain(off).collect()
    }

    /// The ports whose plug is out.
    pub fn unplugged(&self) -> &BTreeSet<PortName> {
        &self.unplugged
    }

    fn measured(&self, link: &str, key: &str, counters: &Counters) -> Option<Value> {
        let delay = self.delays.get(*self.links.get(link)?)?;
        match key {
            DELAY_MEAN => delay.mean(),
            DELAY_MAX => delay.max(),
            DELIVERED_RATIO => delivered_ratio(counters),
            _ => None,
        }
    }

    /// The results. The run is over.
    pub fn finish<S: Sink>(mut self, engine: &Engine<S>) -> Seen {
        let links = self.link_states(engine);
        let (mut tests, mut quiet) = (vec![], None);
        match std::mem::replace(&mut self.looker, Looker::Nobody) {
            Looker::Nobody => {}
            Looker::Judge(judge) => tests = judge.finish(vec![]),
            Looker::Breaking(breaking) => tests = breaking.finish(),
            Looker::Quiet(seen) => quiet = Some(seen),
        }
        Seen { tests, asked: self.asked, until: self.until, links, quiet }
    }
}

impl Seen {
    pub fn records(&self) -> Vec<TestRecord> {
        self.tests.iter().map(|test| test.record.clone()).collect()
    }
}

/// The values at the end of one instant. What costs something is put together only when somebody asks for it, and then once.
struct Now<'n, S: Sink> {
    watch: &'n Watch,
    engine: &'n Engine<S>,
    t: Time,
    counters: OnceCell<BTreeMap<String, Counters>>,
    links: OnceCell<BTreeMap<String, BTreeMap<String, Value>>>,
    power: OnceCell<BTreeMap<String, bool>>,
}

impl<S: Sink> Now<'_, S> {
    fn link(&self, link: &str, value: &str) -> Option<Value> {
        let counters = self.counters.get_or_init(|| self.engine.counters()).get(link)?;
        let count = match value {
            "sent" => counters.sent,
            "delivered" => counters.delivered,
            "lost" => counters.lost,
            "in_flight" => counters.in_flight,
            DELAY_MEAN | DELAY_MAX | DELIVERED_RATIO => return self.watch.measured(link, value, counters),
            _ => return self.output_of_link(link, value),
        };
        ns(count.get().into())
    }

    fn output_of_link(&self, link: &str, value: &str) -> Option<Value> {
        self.links.get_or_init(|| self.engine.link_outputs()).get(link)?.get(value).cloned()
    }

    fn output_of_part(&self, part: &str, output: &str) -> Option<Value> {
        self.watch.outputs.get(part)?.get(output).cloned()
    }
}

impl<S: Sink> Values for Now<'_, S> {
    fn value(&self, at: &Looked) -> Option<Value> {
        match at {
            // The checker knows this name as the switch of the part's power, also if the part has an output with it
            Looked::Part { part, output } if output == "powered" => self.power.get_or_init(|| self.engine.powered()).get(part).map(|on| Value::Switch(*on)),
            Looked::Part { part, output } => self.output_of_part(part, output),
            Looked::Port { port, value } => {
                let of_the_link = self.watch.ports.get(port).and_then(|link| self.output_of_link(link, &format!("{port}.{value}")));
                of_the_link.or_else(|| self.output_of_part(port.part(), &format!("{}.{value}", port.port())))
            }
            Looked::Link { link, value } => self.link(link, value),
            // A place that nobody knows is no value
            Looked::Body { body, value } => self.watch.bodies.as_ref()?.value(body, value, self.t).ok().flatten(),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mm_types::Count;

    fn delay(all: &[u64]) -> Delay {
        let mut delay = Delay::default();
        all.iter().for_each(|ns| delay.add(*ns));
        delay
    }

    #[test]
    fn the_mean_is_rounded_half_away_from_zero() {
        for (all, mean) in [(&[][..], None), (&[7], Some(7u32)), (&[1, 2], Some(2)), (&[1, 1, 2], Some(1)), (&[1, 2, 2], Some(2)), (&[0, 0, 0, 1, 1], Some(0))] {
            assert_eq!(delay(all).mean(), mean.map(Value::from), "{all:?}");
            assert_eq!(delay(all).max(), all.iter().max().map(|max| Value::try_from(i64::try_from(*max).unwrap()).unwrap()), "{all:?}");
        }
        // The sum of many long delays does not fit into 64 bits
        let day = 86_400_000_000_000u64;
        assert_eq!(delay(&vec![100 * day; 3000]).mean(), ns(u128::from(100 * day)));
    }

    #[test]
    fn a_ratio_never_says_that_all_arrived_if_one_was_lost() {
        let ratio = |delivered: u64, lost: u64| {
            let count = |n| Count::new(n).unwrap();
            delivered_ratio(&Counters::new(count(delivered), count(lost), count(5)).unwrap()).map(|value| serde_json::to_string(&value).unwrap())
        };
        assert_eq!(ratio(0, 0), None);
        let decimal = |text: &str| Some(format!("{{\"decimal\":\"{text}\"}}"));
        for (delivered, lost, text) in [(0, 3, "0"), (3, 0, "1"), (1, 1, "0.5"), (2, 1, "0.666666666"), (9_999_999_999, 1, "0.999999999"), (1, 9_999_999_999, "0")] {
            assert_eq!(ratio(delivered, lost), decimal(text), "{delivered} of {}", delivered + lost);
        }
    }
}
