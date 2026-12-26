//! MechMesh: the clock.
//!
//! The engine decides which instant comes next, who acts in it and in which order, and what is written down about it. It
//! never waits and never looks at a real clock: whoever calls [`Engine::step`] decides when. It knows nothing about
//! files, processes or any concrete link or part.
//!
//! An *instant* is the earliest of: a wake time of a part, the next moment of a link, the time of a held entry, and the
//! end of the run. The end is always an instant.

#![forbid(unsafe_code)]

use mm_contract::{Counters, EndReason, Host, LifeRecord, Link, LinkError, PartId, Sink, SinkError, System, Value};
use mm_types::Time;
use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;

/// One run of a system.
///
/// `S` is the kind of recording. A test uses its own sink type and gets it back from [`Engine::finish`] to read it.
pub struct Engine<S: Sink = Box<dyn Sink>> {
    sink: PhantomData<S>,
}

impl<S: Sink> Engine<S> {
    /// `links` stands in the order of [`System::links`].
    pub fn new(system: &System, links: Vec<Box<dyn Link>>, host: Box<dyn Host>, sink: S, window: WindowFn, order: Order) -> Result<Engine<S>, CannotRun> {
        let _ = (system, links, host, sink, window, order);
        todo!("M1-W2")
    }

    /// The moment of the next instant: time 0 first. None after the end, and after an error.
    pub fn next_time(&self) -> Option<Time> {
        todo!("M1-W2")
    }

    /// Works through one instant completely. After an error only [`Engine::finish`] makes sense.
    pub fn step(&mut self) -> Result<Progress, RunError> {
        todo!("M1-W2")
    }

    /// Makes the recording safe up to here: at a pause, and after a step by hand.
    pub fn flush(&mut self) -> Result<(), RunError> {
        todo!("M1-W2")
    }

    /// Sends `stop` to all parts, writes the last line, and gives the sink back.
    pub fn finish(self, how: Finish) -> Result<Finished<S>, RunError> {
        let _ = how;
        todo!("M1-W2")
    }

    /// The engine without its sorting by name. A control: a test that still passes with it proves nothing.
    #[doc(hidden)]
    pub fn unsorted_for_tests(self) -> Self {
        todo!("M1-W2")
    }
}

/// How far a part may go in one turn.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Window {
    /// The first moment that the part may not reach.
    pub until: Time,
    /// Name of a port to nanoseconds: see [`Advance::echo`](mm_contract::Advance::echo). Every connected port stands here.
    pub echo: BTreeMap<String, u64>,
}

impl Window {
    pub fn new(until: Time, echo: BTreeMap<String, u64>) -> Window {
        Window { until, echo }
    }
}

/// The one place that answers "how far may this part go now?". The engine is given it and checks every entry against the answer.
pub type WindowFn = Box<dyn Fn(Time, PartId) -> Window + Send>;

/// The window of milestone 1: nobody runs ahead. `until` is now + 1 ns, and `echo` is 1 ns for every connected port.
pub fn strict_window(system: &System) -> WindowFn {
    let echo: Vec<BTreeMap<String, u64>> = system.parts.iter().map(|p| p.ports.iter().filter(|(_, port)| port.connected).map(|(name, _)| (name.clone(), 1)).collect()).collect();
    Box::new(move |now, part| {
        // `after` cannot fail here: a run ends hours before the last moment that can be written
        let until = now.after(1).unwrap_or(Time::MAX);
        Window::new(until, usize::try_from(part.0).ok().and_then(|n| echo.get(n)).cloned().unwrap_or_default())
    })
}

/// In which order the engine calls parts, and visits links in steps 2 and 4. It must not change any recording; tests run
/// the same project in several orders to show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    ByName,
    Reversed,
    /// Another order in each instant, computed from this number.
    Shuffled(u64),
}

/// What happened in one instant, for a client that shows the run.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Progress {
    pub time: Time,
    /// The counters of every link, by its name.
    pub links: BTreeMap<String, Counters>,
    /// The outputs that changed: name of the part, name of the output, value.
    pub outputs: BTreeMap<String, BTreeMap<String, Value>>,
    /// The parts that crashed in this instant.
    pub lives: Vec<Life>,
}

/// A part is gone. The record is what the recording holds; the full text is for the report only.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Life {
    pub record: LifeRecord,
    pub text: String,
}

/// How the caller ends a run. The caller decides, because only it knows which crashes the scenario expects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finish {
    /// Refused with [`RunError::WrongState`] before the end: a run that stops early never says "passed".
    Passed,
    Failed(EndReason),
    /// The user stopped it.
    Stopped,
}

/// What is left of a run.
#[derive(Debug)]
#[non_exhaustive]
pub struct Finished<S> {
    pub summary: Summary,
    pub sink: S,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Summary {
    /// The last instant that was worked through.
    pub time: Time,
    /// The counters of every link, by its name.
    pub links: BTreeMap<String, Counters>,
    pub instants: u64,
}

/// The system cannot be run. Nothing has started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CannotRun {
    /// A link without a delay (rule 6.2).
    NoDelay { link: String },
    /// Longer than [`mm_types::LONGEST_RUN`].
    TooLong,
    /// The caller gave a system that does not hold together: parts or links not in the order of their names, or another number of links.
    BadSystem(String),
    /// The first line of the recording cannot be written.
    Sink(SinkError),
}

impl fmt::Display for CannotRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CannotRun::NoDelay { link } => write!(f, "the link {link} has no delay. Every link needs at least 1 ns"),
            CannotRun::TooLong => f.write_str("a run can last at most 104 days"),
            CannotRun::BadSystem(why) => write!(f, "this is a fault in MechMesh, not in the project: {why}"),
            CannotRun::Sink(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for CannotRun {}

/// The run cannot go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunError {
    /// With the part's sentence.
    Refused {
        part: String,
        reason: String,
    },
    /// A part gave no answer in time.
    NoAnswer {
        part: String,
    },
    Link {
        link: String,
        error: LinkError,
    },
    Sink(SinkError),
    /// The host did not give exactly one fitting reply for each message.
    BadHost(String),
    /// The run was used in the wrong state: [`Finish::Passed`] before its end, or [`Engine::step`] after it.
    WrongState,
}

impl RunError {
    /// The word for the last line of the recording. None if that line cannot be written, or if the caller made a mistake.
    pub fn end_reason(&self) -> Option<EndReason> {
        match self {
            RunError::Refused { .. } => Some(EndReason::Refused),
            RunError::NoAnswer { .. } => Some(EndReason::NoAnswer),
            RunError::Link { .. } => Some(EndReason::LinkFailed),
            RunError::Sink(_) | RunError::BadHost(_) | RunError::WrongState => None,
        }
    }
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RunError::Refused { part, reason } => write!(f, "{part} cannot run: {reason}"),
            RunError::NoAnswer { part } => write!(f, "{part} gave no answer in time"),
            RunError::Link { link, error } => write!(f, "the link {link} cannot go on: {error}"),
            RunError::Sink(e) => e.fmt(f),
            RunError::BadHost(why) => write!(f, "this is a fault in MechMesh, not in the project: {why}"),
            RunError::WrongState => f.write_str("this is a fault in MechMesh, not in the project: the run was used in the wrong state"),
        }
    }
}
impl std::error::Error for RunError {}

#[cfg(test)]
mod tests {
    use super::*;
    use mm_contract::{PartSpec, PortSpec};
    use mm_types::Seed;

    #[test]
    fn the_strict_window() {
        let mut system = System::new("p", Seed::from(1), Time::ZERO);
        let mut part = PartSpec::new("a", "core/x", None);
        part.ports.insert("free".into(), PortSpec::new("uart", false, None));
        part.ports.insert("uart".into(), PortSpec::new("uart", true, None));
        system.parts.push(part);
        let window = strict_window(&system);
        let now = Time::new(5).unwrap();
        assert_eq!(window(now, PartId(0)), Window::new(Time::new(6).unwrap(), BTreeMap::from([("uart".into(), 1)])));
        assert_eq!(window(now, PartId(1)).echo, BTreeMap::new());
    }
}
