use crate::number::{Exact, at, seconds};
use mm_contract::{Asked, AskedRecord, By, ChangeError, Event, EventSource, Phase, PortName, Present, Sender, Target, Value, Verb, overlap};
use mm_types::{Count, Time};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// The list of events of the project makes no sense: two that change one thing at once, `over` on something that is no number, `for` that is not
/// longer than `over`, a target that [`Present`] does not have, an event without a moment. The checker finds all of these before, with the
/// place in the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadSchedule(pub String);

impl fmt::Display for BadSchedule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for BadSchedule {}

/// All events of a run, in the order of their moments: those of the file or of the generated scenario, and those that a script or a person adds.
///
/// It knows the present value of everything in [`Present`], because every change goes through it. The rules:
///
/// 1. **The value to go back to is read when the event is applied,** after the undos of that instant.
/// 2. **`over`:** step k of 100 is at `at + floor(k * over / 100)` with the value `v0 + (v1 - v0) * k / 100`. A decimal number stays exact, a whole one
///    is rounded to the nearest, half away from zero. Step 100 is exactly the goal. At `at` itself nothing changes yet: a step whose moment is `at` is left out. Of several steps in one
///    nanosecond only the last one counts.
/// 3. **`for`:** at `at + for` the thing goes back in one jump. For a cut, a loss of power and a pulled plug the undo is the opposite event, and
///    nothing if the thing was already like that before. `power_on` of a part that has power and `power_off` of one that has none change
///    nothing, also for a part that has crashed; they are still given as asked. If a value is set for all senders and some of them had one of
///    their own, each of these gets its own back too, as an undo of the same event.
/// 4. **Inside one instant:** first all undos, then steps and new events, each group by the full name of what it changes (the text
///    `can.disturbed`, `left.can.answer_delay`; for a cut the link, for power the part, for a plug the port), then by number. The events that are
///    asked for with one moment get their numbers in the order of [`System::events`](mm_contract::System::events), wherever they come from. So
///    what a person did has the same numbers when it is written into the project file.
/// 5. An event whose moment lies after the end does nothing: see [`Schedule::too_late`].
/// 6. **An event that is added** is accepted exactly if [`overlap`](mm_contract::overlap) finds nothing in the list of all events, past and
///    future, with this one in it, and if the rest of it makes sense. Else the sentence says what is in the way: "can.disturbed is changed until 70 s
///    by the event at 60 s". An event of a script takes effect the reaction time after the instant of which it was told, or later if it says so.
pub struct Schedule {
    /// What everything that can be set is now. A value for one sender stands here only if it came after the last one for all.
    now: BTreeMap<Thing, BTreeMap<Option<Sender>, Value>>,
    /// Which links are cut, parts are without power and plugs are out now.
    down: BTreeSet<Thing>,
    /// Every event that was asked for, past and future, each with its moment.
    asked: Vec<Asked>,
    /// The number of each of them in the recording, as soon as its moment has come.
    numbers: Vec<Count>,
    next_number: Count,
    /// When each of them begins. Nothing in here clashes, so for one sender no two overlap.
    begins: BTreeMap<Thing, BTreeMap<Option<Sender>, BTreeMap<u64, usize>>>,
    will: BTreeMap<u64, Vec<Will>>,
    end: Time,
    script_reaction: Time,
}

/// One thing that will happen. The number is a position in `asked`.
enum Will {
    Begin(usize),
    /// The steps of `over` that are left, from this one on.
    Step(usize, Slope, u8),
    /// More than one only for a value for all senders, if some of them had one of their own.
    Undo(usize, Vec<Verb>),
}

struct Slope {
    begin: u64,
    over: u64,
    from: Value,
    to: Value,
}

/// What an event changes, without the sender. Two events that change different things never clash.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Thing {
    Cut(String),
    Power(String),
    Plug(PortName),
    Link(String, String),
    Setting(String, String),
    Fault(String, String),
    Port(PortName, String),
}

impl Thing {
    /// With the sender for whom it counts. None: it changes nothing.
    fn of(verb: &Verb) -> Option<(Thing, Option<Sender>)> {
        let thing = match verb {
            Verb::Set { on, .. } => return Thing::set_by(on),
            Verb::Cut { link } | Verb::Restore { link } => Thing::Cut(link.clone()),
            Verb::PowerOff { part } | Verb::PowerOn { part } | Verb::Restart { part } => Thing::Power(part.clone()),
            Verb::Unplug { port } | Verb::PlugIn { port } => Thing::Plug(port.clone()),
            _ => return None,
        };
        Some((thing, None))
    }

    fn set_by(on: &Target) -> Option<(Thing, Option<Sender>)> {
        Some(match on.clone() {
            Target::Link { link, key, from } => (Thing::Link(link, key), from),
            Target::Setting { part, key } => (Thing::Setting(part, key), None),
            Target::Fault { part, key } => (Thing::Fault(part, key), None),
            Target::Port { port, key } => (Thing::Port(port, key), None),
            _ => return None,
        })
    }

    /// The full name, which decides the order inside an instant.
    fn name(&self) -> String {
        match self {
            Thing::Cut(name) | Thing::Power(name) => name.clone(),
            Thing::Plug(port) => port.to_string(),
            Thing::Link(name, key) | Thing::Setting(name, key) | Thing::Fault(name, key) => format!("{name}.{key}"),
            Thing::Port(port, key) => format!("{port}.{key}"),
        }
    }

    /// For a sentence.
    fn in_words(&self) -> String {
        match self {
            Thing::Cut(link) => format!("the cut of {link}"),
            Thing::Power(part) => format!("the power of {part}"),
            Thing::Plug(port) => format!("the plug of {port}"),
            _ => self.name(),
        }
    }
}

/// The full name of what it changes; for a note its text.
fn name(verb: &Verb) -> String {
    match (Thing::of(verb), verb) {
        (Some((thing, _)), _) => thing.name(),
        (None, Verb::Note { text }) => text.clone(),
        _ => String::new(),
    }
}

/// The word of the project file.
fn word(verb: &Verb) -> &'static str {
    match verb {
        Verb::Set { .. } => "set",
        Verb::Cut { .. } => "cut",
        Verb::Restore { .. } => "restore",
        Verb::PowerOff { .. } => "power_off",
        Verb::PowerOn { .. } => "power_on",
        Verb::Restart { .. } => "restart",
        Verb::Unplug { .. } => "unplug",
        Verb::PlugIn { .. } => "plug_in",
        _ => "note",
    }
}

/// The order of the events of one moment in [`System::events`](mm_contract::System::events). They get their numbers in this order, wherever they come
/// from: so what a person did gets the same numbers when it is written into the project file.
pub fn order(verb: &Verb) -> (String, &'static str, Option<Sender>) {
    (name(verb), word(verb), Thing::of(verb).and_then(|(_, from)| from))
}

/// `from + (to - from) * k / 100`. Between two whole numbers it is the nearest whole one.
fn on_the_way(slope: &Slope, k: u8) -> Value {
    let (from, to) = (&slope.from, &slope.to);
    if k == 100 {
        return to.clone();
    }
    let (Some(a), Some(b)) = (Exact::of(from), Exact::of(to)) else { return to.clone() };
    let between = a.hundredths(100 - k).plus(&b.hundredths(k));
    let value = if matches!((from, to), (Value::Whole(_), Value::Whole(_))) { between.whole() } else { between.nearest_decimal().or_else(|| between.floating()) };
    // Never the other: what lies between two numbers that can be written can be written too
    value.unwrap_or_else(|| to.clone())
}

impl Slope {
    fn moment(&self, k: u8) -> u64 {
        // Both factors are small enough: the time is at most 2^53
        self.begin + u64::from(k) * self.over / 100
    }
}

/// The moment at which it goes back, or the one of its last step. None: it has only one moment.
fn until(event: &Asked) -> Option<u64> {
    Some(event.at?.ns() + event.lasts.or(event.over)?.ns())
}

/// The sentence about an event that others must keep clear of.
fn in_the_way(event: &Asked) -> String {
    let what = Thing::of(&event.verb).map(|(thing, _)| thing.in_words()).unwrap_or_default();
    let until = until(event).map(|ns| format!(" until {}", seconds(ns))).unwrap_or_default();
    format!("{what} is changed{until} by the event at {}", at(event.at.unwrap_or_default()))
}

impl Schedule {
    /// `events`: [`System::events`](mm_contract::System::events), each with a moment. `end`: the last moment of the run.
    /// `script_reaction`: [`System::script_reaction`](mm_contract::System::script_reaction).
    pub fn new(events: Vec<Asked>, present: Present, end: Time, script_reaction: Time) -> Result<Schedule, BadSchedule> {
        let mut schedule = Schedule {
            now: BTreeMap::new(),
            down: present.off.into_iter().map(Thing::Power).collect(),
            asked: vec![],
            numbers: vec![],
            next_number: Count::ZERO,
            begins: BTreeMap::new(),
            will: BTreeMap::new(),
            end,
            script_reaction,
        };
        for (target, value) in present.values {
            if let Some((thing, from)) = Thing::set_by(&target) {
                schedule.now.entry(thing).or_default().insert(from, value);
            }
        }
        for event in &events {
            schedule.makes_sense(event).map_err(BadSchedule)?;
            if event.at.is_none() {
                return Err(BadSchedule(format!("an event for {} has no moment", name(&event.verb))));
            }
        }
        if let Some((earlier, later)) = overlap(&events) {
            let (why, later) = (in_the_way(&events[earlier]), events[later].at.unwrap_or_default());
            return Err(BadSchedule(format!("{why}, and the event at {} changes it too", at(later))));
        }
        events.into_iter().for_each(|event| schedule.put(event));
        Ok(schedule)
    }

    /// The events of the file whose moment lies after the end, for the report.
    pub fn too_late(&self) -> Vec<Asked> {
        self.asked.iter().filter(|event| event.at.is_some_and(|at| at > self.end)).cloned().collect()
    }

    /// What is wrong with this event, whatever the others are.
    fn makes_sense(&self, event: &Asked) -> Result<(), String> {
        let what = name(&event.verb);
        if let Verb::Set { on, to } = &event.verb {
            let value = self.value(on).ok_or_else(|| format!("there is no {what} that can be set"))?;
            if event.over.is_some() && (Exact::of(&value).is_none() || Exact::of(to).is_none()) {
                return Err(format!("{what} is no number, so it cannot change step by step with 'over'"));
            }
        } else if event.over.is_some() {
            return Err(format!("'over' belongs to 'set', not to '{}'", word(&event.verb)));
        }
        if event.lasts.is_some() && matches!(word(&event.verb), "restart" | "note") {
            return Err(format!("'for' has no meaning with '{}'", word(&event.verb)));
        }
        for (key, time) in [("for", event.lasts), ("over", event.over)] {
            if time == Some(Time::ZERO) {
                return Err(format!("'{key}' must be more than 0 for {what}"));
            }
        }
        match (event.lasts, event.over) {
            (Some(lasts), Some(over)) if lasts <= over => {
                Err(format!("for {what}, 'for: {}' must be longer than 'over: {}', because the change is undone after 'for'", at(lasts), at(over)))
            }
            _ => Ok(()),
        }
    }

    /// What it is now. For one sender: its own value, or else the one for all.
    fn value(&self, on: &Target) -> Option<Value> {
        let (thing, from) = Thing::set_by(on)?;
        let values = self.now.get(&thing)?;
        values.get(&from).or_else(|| values.get(&None)).cloned()
    }

    fn put(&mut self, event: Asked) {
        let (number, at) = (self.asked.len(), event.at.unwrap_or_default().ns());
        if let Some((thing, from)) = Thing::of(&event.verb) {
            self.begins.entry(thing).or_default().entry(from).or_default().insert(at, number);
        }
        self.plan(at, Will::Begin(number));
        self.asked.push(event);
        self.numbers.push(Count::ZERO);
    }

    fn plan(&mut self, at: u64, will: Will) {
        if at <= self.end.ns() {
            self.will.entry(at).or_default().push(will);
        }
    }

    /// What will undo this, as things are now. Nothing if everything is already so.
    fn undo_of(&self, verb: &Verb) -> Vec<Verb> {
        let Some((thing, _)) = Thing::of(verb) else { return vec![] };
        let (changes, opposite) = match verb {
            Verb::Set { on, .. } => {
                let back = |on: Target, to: Value| Verb::Set { on, to };
                let mut undo: Vec<Verb> = self.value(on).map(|value| back(on.clone(), value)).into_iter().collect();
                if let Target::Link { link, key, from: None } = on {
                    // It counts for those too who have a value of their own, so each of them gets it back
                    let own = self.now.get(&thing).into_iter().flatten().filter(|(from, _)| from.is_some());
                    undo.extend(own.map(|(from, value)| back(Target::Link { link: link.clone(), key: key.clone(), from: from.clone() }, value.clone())));
                }
                return undo;
            }
            Verb::Cut { link } => (!self.down.contains(&thing), Verb::Restore { link: link.clone() }),
            Verb::Restore { link } => (self.down.contains(&thing), Verb::Cut { link: link.clone() }),
            Verb::PowerOff { part } => (!self.down.contains(&thing), Verb::PowerOn { part: part.clone() }),
            Verb::PowerOn { part } => (self.down.contains(&thing), Verb::PowerOff { part: part.clone() }),
            Verb::Unplug { port } => (!self.down.contains(&thing), Verb::PlugIn { port: port.clone() }),
            Verb::PlugIn { port } => (self.down.contains(&thing), Verb::Unplug { port: port.clone() }),
            _ => return vec![],
        };
        if changes { vec![opposite] } else { vec![] }
    }

    /// Remembers what this does.
    fn apply(&mut self, verb: &Verb) {
        let Some((thing, from)) = Thing::of(verb) else { return };
        match verb {
            Verb::Set { to, .. } => {
                let values = self.now.entry(thing).or_default();
                if from.is_none() {
                    values.clear();
                }
                values.insert(from, to.clone());
            }
            Verb::Cut { .. } | Verb::PowerOff { .. } | Verb::Unplug { .. } => {
                self.down.insert(thing);
            }
            _ => {
                self.down.remove(&thing);
            }
        }
    }

    fn event(&self, now: Time, number: usize, phase: Phase, verb: &Verb) -> Event {
        Event::new(now, self.asked[number].by, self.numbers[number], phase, verb.does())
    }

    /// The step that is due, and the plan for the next one.
    fn step(&mut self, now: Time, number: usize, slope: Slope, mut k: u8, out: &mut Vec<Event>) {
        while k < 100 && slope.moment(k + 1) == now.ns() {
            k += 1;
        }
        if let Verb::Set { on, .. } = &self.asked[number].verb {
            let verb = Verb::Set { on: on.clone(), to: on_the_way(&slope, k) };
            self.apply(&verb);
            out.push(self.event(now, number, Phase::Step(k), &verb));
        }
        if k < 100 {
            self.plan(slope.moment(k + 1), Will::Step(number, slope, k + 1));
        }
    }

    fn begin(&mut self, now: Time, number: usize, out: &mut Vec<Event>) {
        let Asked { verb, lasts, over, .. } = self.asked[number].clone();
        if let Some(lasts) = lasts {
            let undo = self.undo_of(&verb);
            if !undo.is_empty() {
                self.plan(now.ns() + lasts.ns(), Will::Undo(number, undo));
            }
        }
        match (&verb, over) {
            (Verb::Set { on, to }, Some(over)) => {
                // Nothing changes at this moment
                let slope = Slope { begin: now.ns(), over: over.ns(), from: self.value(on).unwrap_or_else(|| to.clone()), to: to.clone() };
                let first = (1..100).find(|k| slope.moment(*k) > now.ns()).unwrap_or(100);
                self.plan(slope.moment(first), Will::Step(number, slope, first));
            }
            _ => {
                self.apply(&verb);
                out.push(self.event(now, number, Phase::Do, &verb));
            }
        }
    }

    /// Those events that can clash with one that begins at `at`: for each sender the last one that begins not later, and the first one that
    /// begins not earlier. Nothing in the schedule clashes, so an older one is over, and a later one comes after the first.
    fn neighbours(&self, verb: &Verb, at: u64) -> Vec<usize> {
        let Some((thing, from)) = Thing::of(verb) else { return vec![] };
        let senders = self.begins.get(&thing).into_iter().flatten().filter(|(other, _)| from.is_none() || other.is_none() || **other == from);
        let mut near: Vec<usize> = senders.flat_map(|(_, begins)| [begins.range(..=at).next_back(), begins.range(at..).next()]).flatten().map(|(_, number)| *number).collect();
        near.sort_unstable();
        near.dedup();
        near
    }
}

impl EventSource for Schedule {
    fn next(&self) -> Option<Time> {
        self.will.keys().next().and_then(|ns| Time::new(*ns).ok())
    }

    fn take(&mut self, t: Time, asked: &mut Vec<AskedRecord>, out: &mut Vec<Event>) {
        let (mut undos, mut others, mut begins) = (vec![], vec![], vec![]);
        for will in self.will.remove(&t.ns()).unwrap_or_default() {
            match will {
                Will::Undo(number, verbs) => undos.push((number, verbs)),
                Will::Begin(number) => begins.push(number),
                step => others.push(step),
            }
        }
        begins.sort_by_cached_key(|number| (order(&self.asked[*number].verb), *number));
        for number in begins {
            self.numbers[number] = self.next_number;
            self.next_number = self.next_number.plus(1).unwrap_or(Count::MAX);
            asked.push(AskedRecord::new(t, self.numbers[number], self.asked[number].clone()));
            others.push(Will::Begin(number));
        }
        let place = |number: usize| (name(&self.asked[number].verb), self.numbers[number]);
        undos.sort_by_cached_key(|(number, _)| place(*number));
        others.sort_by_cached_key(|will| match will {
            Will::Begin(number) | Will::Step(number, ..) | Will::Undo(number, _) => place(*number),
        });
        for (number, verbs) in undos {
            for verb in verbs {
                self.apply(&verb);
                out.push(self.event(t, number, Phase::Undo, &verb));
            }
        }
        for will in others {
            match will {
                Will::Begin(number) => self.begin(t, number, out),
                Will::Step(number, slope, k) => self.step(t, number, slope, k, out),
                Will::Undo(..) => {}
            }
        }
    }

    fn add(&mut self, mut asked: Asked, after: Option<Time>) -> Result<Time, ChangeError> {
        let refuse = |why: String| Err(ChangeError::new(why));
        self.makes_sense(&asked).map_err(ChangeError::new)?;
        let script = asked.by == By::Script;
        let wait = if script { self.script_reaction.ns() } else { 1 };
        let first = after.map_or(0, |after| after.ns() + wait);
        let mut moment = asked.at.map_or(first, Time::ns);
        if moment < first {
            let why = if script { "a script cannot change anything earlier than" } else { "the run is past that moment. The first one that is free is" };
            return refuse(format!("{} is too early: {why} {}", seconds(moment), seconds(first)));
        }
        if !(script && asked.at.is_some()) {
            // Two clicks at one moment both count
            let only_at = |number: usize, moment: u64| self.asked[number].at.map(Time::ns) == Some(moment) && until(&self.asked[number]).is_none();
            while moment <= self.end.ns() && self.neighbours(&asked.verb, moment).into_iter().any(|number| only_at(number, moment)) {
                moment += 1;
            }
        }
        let Some(at) = Time::new(moment).ok().filter(|at| *at <= self.end) else { return refuse("the run is over then".into()) };
        asked.at = Some(at);
        let mut near: Vec<Asked> = self.neighbours(&asked.verb, moment).into_iter().map(|number| self.asked[number].clone()).collect();
        near.push(asked.clone());
        if let Some((one, two)) = overlap(&near) {
            let other = &near[if one + 1 == near.len() { two } else { one }];
            return refuse(match until(&asked) {
                Some(until) if other.at > asked.at => {
                    let what = in_the_way(other);
                    format!("{what}, and this one would last until {}", seconds(until))
                }
                _ => in_the_way(other),
            });
        }
        self.put(asked);
        Ok(at)
    }

    fn now_is(&mut self, port: &PortName, key: &str, value: &Value) {
        self.now.insert(Thing::Port(port.clone(), key.into()), BTreeMap::from([(None, value.clone())]));
    }
}
