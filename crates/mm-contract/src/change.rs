//! What can change during a run: the changes themselves, the events that cause them, and where events come from.
//!
//! There are three levels, and each has its own words:
//!
//! | Level | Type | Example |
//! |---|---|---|
//! | What somebody asked for, in the words of the project file | [`Asked`] with a [`Verb`] | "set can.disturbed to 5 % for 10 s" |
//! | One thing that happens at one moment | [`Event`] with a [`Does`] | "at 60 s the link can gets disturbed = 0.05", and at 70 s the undo |
//! | What the link or the part is told | [`LinkChange`], [`Change`] | `Set { key: disturbed, .. }` |
//!
//! **A new fault of a link type is a new key in its definition and one branch in its own code.** Nothing in this file changes, and
//! neither does the engine.

use crate::{PortName, System, Value, WrittenEvent, strict};
use mm_types::{Count, Time};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// What a link is told: see [`Link::change`](crate::Link::change).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum LinkChange {
    /// A condition, a setting or a fault of the link type gets a new value.
    ///
    /// `from`: only what this sender sends. None: for all. If a value was given for all and another one for one sender, the link uses
    /// the one that came last for that sender.
    Set {
        key: String,
        value: Value,
        #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
        from: Option<Sender>,
    },
    /// The link is cut. What this means for what is on its way is a rule of the link type.
    Cut,
    /// It is whole again.
    Restore,
    /// One end is plugged in or pulled out.
    Plug { port: PortName, inside: bool },
    /// The part at this port gets or loses its power.
    Power { port: PortName, on: bool },
    /// A value of a port on this link, such as `answer_delay`.
    PortValue { port: PortName, key: String, value: Value },
}

/// Whose items a value of a link counts for.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Sender {
    Port(PortName),
    /// One side of a service. No link of milestone 3 has sides: they refuse it.
    Side(String),
}

/// What was asked for cannot be done. One plain sentence for the user, which names the thing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeError(String);

impl ChangeError {
    pub fn new(sentence: impl Into<String>) -> ChangeError {
        ChangeError(sentence.into())
    }
}
impl fmt::Display for ChangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for ChangeError {}

/// What a part is told about itself, in [`Start::changes`](crate::Start::changes) and [`Advance::changes`](crate::Advance::changes).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum Change {
    Part(PartChange),
    /// A port of this part, by its own name (`can`, not `left/drive.can`).
    Port {
        port: String,
        change: PortChange,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum PartChange {
    /// A setting that may change in a run. A part must not keep a copy that it forgets to renew.
    Setting { key: String, value: Value },
    /// A fault that the part's type declares.
    Fault { key: String, value: Value },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum PortChange {
    /// Somebody pulled the plug or put it back. **A real device often does not notice.** A part that acts on this says so in its
    /// documentation; what a device can notice comes as [`What::Up`](crate::What::Up) or a level.
    Plug {
        inside: bool,
    },
    Value {
        key: String,
        value: Value,
    },
}

/// One event in the words of the project file, with full names. From the file, a script, a click or the generated scenario: all have
/// this form, so what a person did can be written into the file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Asked {
    /// None: as soon as possible. Every event of [`System::events`](crate::System::events) has a moment.
    #[serde(rename = "at_ns", default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub at: Option<Time>,
    pub by: By,
    pub verb: Verb,
    /// The same event as a person writes it in the project file, with units, `for`, `over` and `from`, and **without `at`:**
    /// `{"set": "can.disturbed", "to": "5%", "for": "10s"}`. The names are full. With `at` in front it is a line for `events` of a scenario
    /// that does the same. So a recording alone is enough to write these lines: a [`Value`] says neither percent nor milliseconds.
    ///
    /// Whoever makes the event gives it: the checker from the file and from what a script or a person asks (it takes `at` out),
    /// `mm-scenario` for the generated scenario. Nobody computes with it: `verb`, `lasts` and `over` count. Never empty.
    #[serde(deserialize_with = "strict::words")]
    pub written: WrittenEvent,
    /// `for`: after this long the thing goes back to what it was when the event was applied. Longer than `over`.
    #[serde(rename = "for_ns", default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub lasts: Option<Time>,
    /// The value goes to its goal in 100 equal steps in this time. Only with [`Verb::Set`] and a number.
    #[serde(rename = "over_ns", default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub over: Option<Time>,
}

impl Asked {
    /// Without `for` and `over`.
    pub fn new(at: Option<Time>, by: By, verb: Verb, written: WrittenEvent) -> Asked {
        Asked { at, by, verb, written, lasts: None, over: None }
    }
}

/// Who asked for an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum By {
    /// The project file.
    Scenario,
    /// A program of the project, while the run goes on.
    Script,
    /// A person, by a click or a call.
    Hand,
    /// The scenario that breaks every link.
    Generated,
}

/// The verbs of the project file. They are written here with `_`: `power_off`, `plug_in`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum Verb {
    Set {
        on: Target,
        to: Value,
    },
    Cut {
        link: String,
    },
    Restore {
        link: String,
    },
    PowerOff {
        part: String,
    },
    PowerOn {
        part: String,
    },
    /// Off and on in one moment. Always a cold start: nothing that the part held in memory is left.
    Restart {
        part: String,
    },
    Unplug {
        port: PortName,
    },
    PlugIn {
        port: PortName,
    },
    /// A line for the recording. It changes nothing.
    Note {
        text: String,
    },
}

/// What [`Verb::Set`] sets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum Target {
    /// A condition, a setting or a fault of a link. `from`: as in [`LinkChange::Set`].
    Link {
        link: String,
        key: String,
        #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
        from: Option<Sender>,
    },
    Setting {
        part: String,
        key: String,
    },
    Fault {
        part: String,
        key: String,
    },
    Port {
        port: PortName,
        key: String,
    },
}

/// One thing that happens at one moment.
///
/// The engine applies it in step 1 of the instant `at`, before the links deliver, and writes it as an
/// [`EventRecord`](crate::EventRecord). One [`Asked`] gives one or more events: with `for` also the undo, with `over` up to 100 steps
/// and none at its own moment.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Event {
    pub at: Time,
    pub by: By,
    /// That of the [`AskedRecord`] it comes from.
    pub number: Count,
    pub phase: Phase,
    pub does: Does,
}

impl Event {
    pub fn new(at: Time, by: By, number: Count, phase: Phase, does: Does) -> Event {
        Event { at, by, number, phase, does }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Phase {
    /// The event itself.
    Do,
    /// A step of `over`, 1 to 100. Step 100 is exactly the goal.
    Step(#[serde(deserialize_with = "strict::step")] u8),
    /// The end of `for`. One event can have several: when a value for all senders of a link goes back, each sender that had a value of its own
    /// gets that back too. The value for all comes first, then the senders by their names.
    Undo,
}

/// What an [`Event`] does. [`Verb::does`] says which verb does what.
///
/// What it means for the links is computed by [`Does::for_links`]: the engine and whoever asks [`Link::can_change`](crate::Link::can_change)
/// before the run use the same function.
///
/// | Case | What the engine does in step 1 | In step 3 of the same instant |
/// |---|---|---|
/// | `Link` | [`Link::change`](crate::Link::change) | |
/// | `Port` | `Link::change` with [`LinkChange::Plug`] or [`LinkChange::PortValue`], if a link ends at the port | the part gets [`Change::Port`] |
/// | `Part` | For each port that [`PartSpec::link_settings`](crate::PartSpec::link_settings) names for a setting: `Link::change` with `PortValue` | the part gets [`Change::Part`] |
/// | `Power`, off | `LinkChange::Power { on: false }` for each port with a link | the part is not called, now or later, until it gets power again. The host is told nothing |
/// | `Power`, on | `LinkChange::Power { on: true }` for each port with a link | the part gets a new [`Start`](crate::Start) with the time now and the next `life`. That is all that the host hears: see [`Host::exchange`](crate::Host::exchange) |
/// | `Restart` | first all of `Power` off, then all of `Power` on | as after `Power` on. Also for a part that has crashed. A part without power: the links get both all the same, and the first changes nothing |
/// | `Note` | nothing, only the record | |
///
/// The order of the ports of a part is that of their names.
///
/// **`Power` on for a part that has power changes nothing, and neither does `Power` off for one that has none.** No link hears of it, and no
/// part is started. This is also so for a part that has crashed and has power: `Restart` is the verb for that. The event is recorded all the
/// same, as it was asked.
///
/// **A port that gets its power at `t` takes nothing that arrives at `t`,** after `Power` on and after `Restart`. A `start` cannot carry an
/// arrival, and nobody acts twice in one instant. Nor does it take an item that had begun to reach it before. The link sees to it: see
/// [`Link::change`](crate::Link::change). The engine relies on it.
///
/// A part that is off, has crashed or has no behaviour gets no change. If it starts again, [`Start::changes`](crate::Start::changes) tells it what holds now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum Does {
    Link { link: String, change: LinkChange },
    Part { part: String, change: PartChange },
    Port { port: PortName, change: PortChange },
    Power { part: String, on: bool },
    Restart { part: String },
    Note { text: String },
}

impl Does {
    /// The changes that the links get, in the order in which the engine applies them, each with the place of its link in
    /// [`System::links`]. Ports without a link are not in it.
    ///
    /// It looks only at the system as it was at the beginning. Whether a part has power now is the engine's own knowledge: for a `Power` that
    /// changes nothing it does not call this.
    pub fn for_links(&self, system: &System) -> Vec<(usize, LinkChange)> {
        let link_of = |port: &PortName| system.links.iter().position(|l| l.ends.contains(port));
        let power = |part: &str, on: bool| {
            let ports = system.parts.iter().find(|p| p.name == part).into_iter().flat_map(|p| p.ports.keys());
            let ports = ports.filter_map(|port| PortName::new(part, port).ok());
            ports.filter_map(|port| Some((link_of(&port)?, LinkChange::Power { port, on }))).collect::<Vec<_>>()
        };
        match self {
            Does::Link { link, change } => system.links.iter().position(|l| l.name == *link).map(|l| (l, change.clone())).into_iter().collect(),
            Does::Port { port, change } => {
                let change = match change.clone() {
                    PortChange::Plug { inside } => LinkChange::Plug { port: port.clone(), inside },
                    PortChange::Value { key, value } => LinkChange::PortValue { port: port.clone(), key, value },
                };
                link_of(port).map(|l| (l, change)).into_iter().collect()
            }
            Does::Part { part, change: PartChange::Setting { key, value } } => {
                let ports = system.parts.iter().find(|p| p.name == *part).and_then(|p| p.link_settings.get(key));
                let mut ports: Vec<&PortName> = ports.into_iter().flatten().collect();
                ports.sort_unstable();
                ports.into_iter().filter_map(|port| Some((link_of(port)?, LinkChange::PortValue { port: port.clone(), key: key.clone(), value: value.clone() }))).collect()
            }
            Does::Power { part, on } => power(part, *on),
            Does::Restart { part } => [power(part, false), power(part, true)].concat(),
            Does::Part { change: PartChange::Fault { .. }, .. } | Does::Note { .. } => vec![],
        }
    }
}

impl Verb {
    /// The full name of what it changes: `can.disturbed`, `left.can.answer_delay`; for a cut the link, for power the part, for a plug the port, and for a
    /// note its text.
    pub fn name(&self) -> String {
        match self {
            Verb::Set { on, .. } => match on {
                Target::Link { link: thing, key, .. } | Target::Setting { part: thing, key } | Target::Fault { part: thing, key } => format!("{thing}.{key}"),
                Target::Port { port, key } => format!("{port}.{key}"),
            },
            Verb::Cut { link } | Verb::Restore { link } => link.clone(),
            Verb::PowerOff { part } | Verb::PowerOn { part } | Verb::Restart { part } => part.clone(),
            Verb::Unplug { port } | Verb::PlugIn { port } => port.to_string(),
            Verb::Note { text } => text.clone(),
        }
    }

    /// The word of the project file.
    pub fn word(&self) -> &'static str {
        match self {
            Verb::Set { .. } => "set",
            Verb::Cut { .. } => "cut",
            Verb::Restore { .. } => "restore",
            Verb::PowerOff { .. } => "power_off",
            Verb::PowerOn { .. } => "power_on",
            Verb::Restart { .. } => "restart",
            Verb::Unplug { .. } => "unplug",
            Verb::PlugIn { .. } => "plug_in",
            Verb::Note { .. } => "note",
        }
    }

    /// The place among the events of one moment: by the full name of what is changed, then by the word of the verb, then by the sender for which a value
    /// counts. One for all senders comes first, then they follow by their names as they are written.
    ///
    /// [`System::events`] has this order, and the events get their numbers in it. Whoever needs the order takes it from here, so that there is only one.
    pub fn order(&self) -> (String, &'static str, Option<String>) {
        let sender = match self {
            Verb::Set { on: Target::Link { from, .. }, .. } => from.as_ref(),
            _ => None,
        };
        let sender = sender.map(|sender| match sender {
            Sender::Port(port) => port.to_string(),
            Sender::Side(side) => side.clone(),
        });
        (self.name(), self.word(), sender)
    }

    /// What this verb does at its moment. The one place that says it, for events of the file, of a script and by hand.
    /// With `over` only step 100 does exactly this.
    pub fn does(&self) -> Does {
        match self.clone() {
            Verb::Set { on, to: value } => match on {
                Target::Link { link, key, from } => Does::Link { link, change: LinkChange::Set { key, value, from } },
                Target::Setting { part, key } => Does::Part { part, change: PartChange::Setting { key, value } },
                Target::Fault { part, key } => Does::Part { part, change: PartChange::Fault { key, value } },
                Target::Port { port, key } => Does::Port { port, change: PortChange::Value { key, value } },
            },
            Verb::Cut { link } => Does::Link { link, change: LinkChange::Cut },
            Verb::Restore { link } => Does::Link { link, change: LinkChange::Restore },
            Verb::PowerOff { part } => Does::Power { part, on: false },
            Verb::PowerOn { part } => Does::Power { part, on: true },
            Verb::Restart { part } => Does::Restart { part },
            Verb::Unplug { port } => Does::Port { port, change: PortChange::Plug { inside: false } },
            Verb::PlugIn { port } => Does::Port { port, change: PortChange::Plug { inside: true } },
            Verb::Note { text } => Does::Note { text },
        }
    }
}

/// What the recording says about one event that was asked for: see [`Record::Asked`](crate::Record::Asked).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct AskedRecord {
    /// Its moment. With `over` nothing changes yet at this moment, and the record is there all the same.
    #[serde(rename = "time_ns")]
    pub time: Time,
    pub by: By,
    /// Counts the events of a run in the order in which their moments come, from 0. Those that begin in one instant get their numbers in
    /// the order of [`Verb::order`], and not in the order in which they were asked for: so a click keeps its number when its line is written
    /// into the project file. Every [`EventRecord`](crate::EventRecord) of it has the same number.
    pub number: Count,
    pub verb: Verb,
    /// As in [`Asked::written`]. The line for the project file is this and `at` with [`time`](AskedRecord::time) in whole nanoseconds.
    #[serde(deserialize_with = "strict::words")]
    pub written: WrittenEvent,
    #[serde(rename = "for_ns", default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub lasts: Option<Time>,
    #[serde(rename = "over_ns", default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub over: Option<Time>,
}

impl AskedRecord {
    /// `asked` at its moment. What `asked.at` says does not count.
    pub fn new(time: Time, number: Count, asked: Asked) -> AskedRecord {
        AskedRecord { time, by: asked.by, number, verb: asked.verb, written: asked.written, lasts: asked.lasts, over: asked.over }
    }
}

/// What everything that can be changed is at the beginning of the run. Plain data without a written form: the checker makes it, the session
/// hands it to the source of the events.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Present {
    /// The start value of **every** key that an event may change: settings and faults of parts, conditions and faults of links, port values.
    /// Whether an event of the file names the key or not, because a person or a script may ask for it later. **Also where the project does not
    /// set it:** then it is the default of the definition. With `from: None` for the keys of links. `for` needs it to know what to go back to,
    /// and `over` where to begin.
    pub values: Vec<(Target, Value)>,
    /// The full names of the parts that have no power at the beginning.
    pub off: BTreeSet<String>,
}

impl Present {
    /// Every part has power.
    pub fn new(values: Vec<(Target, Value)>) -> Present {
        Present { values, off: BTreeSet::new() }
    }
}

/// Where events come from. The engine knows nothing of files, scripts and clicks: it asks this.
///
/// **What the engine does, in step 1 of an instant `t`:**
///
/// 1. An instant happens at every moment that [`next`](EventSource::next) gives, also if nothing else happens then.
/// 2. If `next` is `t`, it calls [`take(t)`](EventSource::take) once. Now `next` must be None or later than `t`.
/// 3. It writes all of `asked` in the given order, then applies the events of `out` in the given order and writes each of them.
///
/// The order inside one instant is the business of the source (rule 8): all undos first, then steps and new events, each group in the
/// order of the full names of what they change. The engine takes it as given and never sorts.
///
/// Events after the end of the run are never taken. One of the file stays without effect; one that is asked for during the run is refused.
pub trait EventSource: Send {
    /// The next moment at which something happens. No part may run ahead of it (rule 14).
    fn next(&self) -> Option<Time>;

    /// Everything of the instant `t`. `asked`: what was asked for with this very moment, numbers rising. `out`: what happens now.
    fn take(&mut self, t: Time, asked: &mut Vec<AskedRecord>, out: &mut Vec<Event>);

    /// Somebody asks for an event while the run goes on. The answer is its moment, or the sentence that says what is in the way: it is
    /// accepted exactly if a scenario with this event written into it would still be right.
    ///
    /// `after`: the last instant that is over. The moment is later than that. An `asked.at` that is not later is refused. Before the first
    /// instant `after` is None, and then the moment can be 0. Two events without `at` on one thing: the second takes effect 1 ns after
    /// the first.
    ///
    /// **For [`By::Script`] the earliest moment is `after` + [`System::script_reaction`](crate::System::script_reaction),** 1 ms if the project does
    /// not say it, where `after` is the instant of which the script was told. Without `asked.at` the event takes effect then, and an
    /// earlier `asked.at` is refused. So the recording is the same also if a part runs ahead of the script. If `after` is None, the script has
    /// seen nothing, and the earliest moment is 0. **For [`By::Hand`] there is no such time:** the earliest moment is the first one after `after`.
    ///
    /// **For [`By::Hand`] a given `asked.at` is the earliest moment:** if another event is in the way at just that moment, the source moves this
    /// one later in steps of 1 ns until nothing clashes at one moment. So two quick clicks with the same simulated time both count. What lasts
    /// longer than a moment (`for`, `over`) is still in the way, and then it is refused. **For [`By::Script`] a given `asked.at` is exact,** and
    /// any clash is refused.
    ///
    /// **A moment after the end of the run is refused** with "the run is over then", and no [`AskedRecord`] is made of it.
    ///
    /// **Before this the engine has asked [`Link::can_change`](crate::Link::can_change).** The source does not know what a link can do.
    fn add(&mut self, asked: Asked, after: Option<Time>) -> Result<Time, ChangeError>;

    /// A part changed a value of its own port. The source needs it to know what a later `for` goes back to. Nobody calls it in milestone 3.
    fn now_is(&mut self, port: &PortName, key: &str, value: &Value);
}

/// The first two events that change one thing at the same time, as positions in `events`: first the one that begins earlier. None: all
/// is well. The one function that says so, for the checker, for [`EventSource::add`] and for whoever makes events.
///
/// **One thing** is: a link's cut (`cut`, `restore`); a part's power (`power_off`, `power_on`, `restart`); a port's plug (`unplug`,
/// `plug_in`); one key of a link, a part or a port. A key of a link that is set for one sender and for another one is two things; set for all
/// senders it is the same thing as each of them. A `note` changes nothing.
///
/// **How long an event lasts:** with `for` until just before its last moment, because undos go first; with `over` alone until its last step,
/// that moment included; else only its own moment. Two events on one thing at one moment always clash.
///
/// An event without a moment is left out: give it one first. If several pairs clash, the pair whose later event begins first is given,
/// and among equals the one whose later event comes first in the list.
pub fn overlap(events: &[Asked]) -> Option<(usize, usize)> {
    let mut things: BTreeMap<Thing<'_>, Vec<(Time, usize)>> = BTreeMap::new();
    for (i, event) in events.iter().enumerate() {
        if let (Some(at), Some(thing)) = (event.at, thing(&event.verb)) {
            things.entry(thing).or_default().push((at, i));
        }
    }
    let mut first: Option<(Time, usize, usize)> = None;
    for places in things.values_mut() {
        places.sort_unstable();
        // Those that still last. As long as nothing clashes there is at most one for each sender
        let mut open: Vec<usize> = Vec::new();
        for &(at, later) in places.iter() {
            open.retain(|&i| lasts_past(&events[i], at));
            if let Some(&earlier) = open.iter().find(|&&i| senders_meet(&events[i].verb, &events[later].verb)) {
                if first.is_none_or(|(t, _, l)| (at, later) < (t, l)) {
                    first = Some((at, earlier, later));
                }
                break;
            }
            open.push(later);
        }
    }
    first.map(|(_, earlier, later)| (earlier, later))
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Thing<'a> {
    Cut(&'a str),
    Power(&'a str),
    Plug(&'a PortName),
    LinkKey(&'a str, &'a str),
    Setting(&'a str, &'a str),
    Fault(&'a str, &'a str),
    PortKey(&'a PortName, &'a str),
}

fn thing(verb: &Verb) -> Option<Thing<'_>> {
    Some(match verb {
        Verb::Set { on, .. } => match on {
            Target::Link { link, key, .. } => Thing::LinkKey(link, key),
            Target::Setting { part, key } => Thing::Setting(part, key),
            Target::Fault { part, key } => Thing::Fault(part, key),
            Target::Port { port, key } => Thing::PortKey(port, key),
        },
        Verb::Cut { link } | Verb::Restore { link } => Thing::Cut(link),
        Verb::PowerOff { part } | Verb::PowerOn { part } | Verb::Restart { part } => Thing::Power(part),
        Verb::Unplug { port } | Verb::PlugIn { port } => Thing::Plug(port),
        Verb::Note { .. } => return None,
    })
}

/// Does this event, which begins at `at` or before it, still stand in the way of one that begins at `at`?
fn lasts_past(event: &Asked, at: Time) -> bool {
    let Some(begins) = event.at.map(Time::ns) else { return false };
    let free = match (event.lasts, event.over) {
        (Some(lasts), _) => begins.saturating_add(lasts.ns()),
        (None, Some(over)) => begins.saturating_add(over.ns()).saturating_add(1),
        (None, None) => begins,
    };
    at.ns() == begins || at.ns() < free
}

fn senders_meet(a: &Verb, b: &Verb) -> bool {
    fn from(verb: &Verb) -> Option<&Sender> {
        match verb {
            Verb::Set { on: Target::Link { from, .. }, .. } => from.as_ref(),
            _ => None,
        }
    }
    match (from(a), from(b)) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    }
}
