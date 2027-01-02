//! MechMesh: the clock.
//!
//! The engine decides which instant comes next, who acts in it and in which order, and what is written down about it. It
//! never waits and never looks at a real clock: whoever calls [`Engine::step`] decides when. It knows nothing about
//! files, processes or any concrete link or part.
//!
//! An *instant* is the earliest of: a wake time of a part, the next moment of a link, the time of a held entry, the next event, a moment at which
//! somebody wants to look, and the end of the run. The end is always an instant.
//!
//! | Step of an instant | What happens |
//! |---|---|
//! | 1 | Events are applied: links and parts are changed, parts lose or get power |
//! | 2 | Links deliver, and say what they have to say by themselves |
//! | 3 | Parts act |
//! | 4 | Links get what the parts sent, and decide |

#![forbid(unsafe_code)]

mod check;
mod held;
mod order;
mod run;

use mm_contract::{
    Asked, AskedRecord, ChangeError, Counters, EndReason, EventRecord, EventSource, Host, LifeRecord, Link, LinkError, PartId, PortName, Present, Sink, SinkError, System,
    TestRecord, Value, Verdict,
};
use mm_types::{Count, Time};
use std::collections::BTreeMap;
use std::fmt;

/// One run of a system.
///
/// `S` is the kind of recording. A test uses its own sink type and gets it back from [`Engine::finish`] to read it.
pub struct Engine<S: Sink = Box<dyn Sink>> {
    run: run::Run<S>,
}

impl<S: Sink> Engine<S> {
    /// `links` stands in the order of [`System::links`]. A system that does not hold together is refused with
    /// [`CannotRun::BadSystem`].
    pub fn new(system: &System, links: Vec<Box<dyn Link>>, host: Box<dyn Host>, sink: S, window: WindowFn, order: Order) -> Result<Engine<S>, CannotRun> {
        Ok(Engine { run: run::Run::new(system, links, host, sink, window, order)? })
    }

    /// Where the events of this run come from. Before the first [`step`](Engine::step), at most once. Without it nothing changes in this run by
    /// itself, and [`act`](Engine::act) refuses.
    ///
    /// The caller has asked [`Link::can_change`] for every event of the project before it gave the links away: a refusal later, in the middle of
    /// the run, is a fault in MechMesh and ends it with [`LinkError::ChangeRefused`].
    ///
    /// `present`: the value that everything has at the beginning, the same that the source got. The engine needs it for
    /// [`Start::changes`](mm_contract::Start::changes) of a later start. A target that is not in it always counts as changed, once an event has
    /// set it.
    pub fn set_events(&mut self, events: Box<dyn EventSource>, present: &Present) {
        self.run.set_events(events, present);
    }

    /// Moments at which there is an instant, also if nothing else happens then, so that somebody can look at the values. They change no
    /// recording, and nothing in the recording shows them. May be called more than once, also during the run; a moment that is over or lies
    /// after the end does nothing. **A look moment never enters [`Advance::until`](mm_contract::Advance::until):** a part cannot notice that
    /// somebody looks.
    pub fn look_at(&mut self, moments: &[Time]) {
        self.run.look_at(moments);
    }

    /// Somebody asks for an event now, between two instants: a person or a script. The answer is the moment at which it takes effect, which is
    /// later than the last finished instant; before the first instant it can be 0. Or it is one sentence that says why not, and then nothing has
    /// happened and the run goes on.
    ///
    /// A moment after the end of the run is refused with "the run is over then". What a given `asked.at` means for a person and for a script
    /// says [`EventSource::add`].
    ///
    /// It asks [`Link::can_change`] first, for each change that [`Does::for_links`](mm_contract::Does::for_links) gives, then [`EventSource::add`]. It refuses names of links, parts and ports that this system does not have. It
    /// never waits: [`next_time`](Engine::next_time) can be earlier after it.
    ///
    /// **This is the only method that can change a recording.** In a run that is paced by real time the caller gives `asked.at`: the simulated
    /// moment that the user sees now.
    pub fn act(&mut self, asked: Asked) -> Result<Time, ChangeError> {
        self.run.act(asked)
    }

    /// The outputs of every link as they are now, by its name: see [`Link::outputs`]. A link without outputs stands there with an empty map. Like
    /// [`counters`](Engine::counters) they are put together at each call.
    pub fn link_outputs(&self) -> BTreeMap<String, BTreeMap<String, Value>> {
        self.run.link_outputs()
    }

    /// Whether each part has power now, by its name. A part that has crashed has power.
    pub fn powered(&self) -> BTreeMap<String, bool> {
        self.run.powered()
    }

    /// The moment of the next instant: time 0 first. None after the end, and after an error that ended the run.
    pub fn next_time(&self) -> Option<Time> {
        self.run.next_time()
    }

    /// Works through one instant completely.
    ///
    /// Every error but [`RunError::WrongState`] ends the run: nothing more happens in it, and only [`Engine::counters`] and
    /// [`Engine::finish`] make sense. The error carries the [`Progress`] of the unfinished instant.
    ///
    /// **Which records of an instant are written if it ends in an error:**
    ///
    /// | Error | `rx`, `tie` | `part`, `life` | `no_link`, `tx` |
    /// |---|---|---|---|
    /// | [`RunError::Refused`], [`RunError::NoAnswer`], [`RunError::MessageTooLong`] | all | all: see below | none |
    /// | [`RunError::Link`] | all | all | none |
    /// | [`RunError::Link`] with [`LinkError::ChangeRefused`], and every other error in step 1 | none | none | none |
    /// | [`RunError::BadHost`] | all | none | none |
    /// | [`RunError::Sink`] | those before the one that could not be written | the same | the same |
    ///
    /// `report` goes as `rx`. The `drop` records of steps 1 and 2 are always written, those of step 4 go as `tx`.
    ///
    /// **A change that a link refuses in step 1** ends the run at once: no link delivers any more in this instant and no part acts. All `asked` of
    /// the instant are written, and each `event` up to the one that was refused.
    ///
    /// **A part that sends what its link cannot carry** ([`LinkError::AtFault`]) ends, and the run goes on: see [`Link::offer`]. "Before it" and
    /// "later" there mean the order of the offers: by the port, then the sending order. All later sendings of the part in this instant are thrown
    /// away, whatever link they were for, and [`Summary::dropped`] counts them with everything else that the part still held. The one that is at
    /// fault is not counted: it was never sent.
    ///
    /// **After a refusal or a missing answer** the `part` and `life` records of every part that did answer in this instant
    /// are written, and a `life` record for each part that refused or gave no answer: first all `part`, then all `life`, each
    /// in the order of the names. Then the run ends. What the parts sent in this instant goes to no link and is counted nowhere. All these lives, with
    /// their texts, and the changed outputs are in the `Progress`; the error itself names the first part, by name, that
    /// refused or gave no answer.
    ///
    /// **Step 4: the engine offers to all links first, and only then lets any link decide.** The order of the offers is a promise
    /// to each link by itself: see [`Link`]. Which link gets its offers first is free. A link that has failed gets nothing more.
    /// Every other link still gets all its offers, and still decides if it is its turn. If two links fail in one instant, the error names the one whose name comes first, whatever the
    /// step in which each failed.
    ///
    /// The records of step 4 are written only when every link has taken its offers, has decided, and wants a later
    /// moment. So one link that fails leaves no `tx` of that instant, also not of another link. What was sent into open ports
    /// in that instant is not recorded and not counted: the count in [`EndRecord::no_link`](mm_contract::EndRecord::no_link) is
    /// always the sum of the `no_link` records.
    ///
    /// **A link that delivers something at time 0** has a fault, because every arrival is later than its offer. This is
    /// [`LinkError::NotLater`]. The delivery is neither recorded nor counted: such a link has the counters 0.
    pub fn step(&mut self) -> Result<Progress, Box<StepError>> {
        self.run.step()
    }

    /// The counters of every link as they are now, by its name. They are put together at each call: ask for them as often as
    /// somebody looks, not at every instant.
    pub fn counters(&self) -> BTreeMap<String, Counters> {
        self.run.counters()
    }

    /// Makes the recording safe up to here: at a pause, and after a step by hand. An error ends the run. [`Engine::step`] does it by
    /// itself at the first instant at or after each full simulated second, after the records of that instant. After an error that
    /// ended the run it answers [`RunError::WrongState`].
    pub fn flush(&mut self) -> Result<(), RunError> {
        self.run.flush()
    }

    /// Ends the run as [`finish`](Engine::finish) does, and judges it with the results of its tests. They are written before the last line, in the
    /// order given here.
    ///
    /// **Two more rows for the table of [`finish`](Engine::finish),** after "`Failed` with `Crashed`" and before `Stopped`:
    ///
    /// | What the engine saw | `how` | Reason in `stop` | The last line, and [`Summary::verdict`] |
    /// |---|---|---|---|
    /// | A test failed | any | `finished`, or `stopped` before the end | `Failed` with `TestFailed` |
    /// | No test failed, and one was invalid | any | the same | `Failed` with `TestInvalid` |
    ///
    /// The engine does not know what a test is: it counts results.
    pub fn finish_with(self, how: Finish, tests: Vec<TestRecord>) -> Result<Finished<S>, NotFinished<S>> {
        self.run.finish_with(how, tests)
    }

    /// Ends the run: sends `stop`, writes the last line, flushes the sink and gives it back.
    ///
    /// **The caller says only how the run came to its end. The engine finds the verdict.** The first row that fits counts:
    ///
    /// | What the engine saw | `how` | Reason in `stop` | The last line, and [`Summary::verdict`] |
    /// |---|---|---|---|
    /// | [`RunError::Refused`], [`NoAnswer`](RunError::NoAnswer), [`MessageTooLong`](RunError::MessageTooLong), [`Link`](RunError::Link) | any | `failed` | `Failed` with `Refused`, `NoAnswer`, `MessageTooLong`, `LinkFailed` |
    /// | [`RunError::Sink`] | any | `failed` | None is written. [`NotFinished`] with this error |
    /// | [`RunError::BadHost`] | any | `stop` is not sent | None is written. [`NotFinished`] with this error |
    /// | The end is not worked through | `AtEnd` | `failed` | None is written. [`NotFinished`] with [`RunError::WrongState`] |
    /// | A part crashed that [`System::expect_crash`] does not name | any | `finished`, or `stopped` before the end | `Failed` with `Crashed` |
    /// | The end is not worked through | `Stopped` | `stopped` | `Stopped` |
    /// | The end is worked through | any | `finished` | `Passed` |
    ///
    /// So a crash is never hidden, also not by a user who stops the run after it. A run that stops early never says
    /// `passed`. A `Stopped` that comes after the end changes nothing any more.
    ///
    /// - An expected crash that did not happen changes nothing. A refusal and a missing answer cannot be expected.
    /// - An earlier [`RunError::WrongState`] from [`Engine::step`] or [`Engine::flush`] is a mistake of the caller. It changes nothing here.
    /// - `stop` goes to every part that got a `start`, has power, and has not crashed, refused or failed to answer. What comes back changes
    ///   neither the recording nor the verdict.
    /// - The time in the last line is that of the last instant, also if an error ended the run in the middle of it. It is 0 if
    ///   the run never began.
    /// - An entry whose time has not come when the run ends is not offered and not recorded. [`Summary::held`] says how many there were,
    ///   and [`Summary::dropped`] how many were dropped because their part crashed, broke the contract, lost its
    ///   power or was started again.
    /// - If the last line cannot be written or flushed, the answer is [`NotFinished`] with [`RunError::Sink`].
    pub fn finish(self, how: Finish) -> Result<Finished<S>, NotFinished<S>> {
        self.run.finish(how)
    }

    /// The engine without its sorting by name. A control: a test that still passes with it proves nothing. It offers and writes in
    /// the order in which [`Order`] makes it call parts and visit links, also the `tx` of several links.
    #[doc(hidden)]
    pub fn unsorted_for_tests(mut self) -> Self {
        self.run.stop_sorting();
        self
    }
}

/// How far a part may go in one turn.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Window {
    /// The first moment that the part may not reach.
    pub until: Time,
    /// Name of a port to nanoseconds: see [`Advance::echo`](mm_contract::Advance::echo). Every connected port stands here.
    pub echo: BTreeMap<String, Count>,
}

impl Window {
    pub fn new(until: Time, echo: BTreeMap<String, Count>) -> Window {
        Window { until, echo }
    }
}

/// The one place that answers "how far may this part go now?". The engine is given it and checks every entry against the answer.
pub type WindowFn = Box<dyn Fn(Time, PartId) -> Window + Send>;

/// The window of milestone 1: nobody runs ahead. `until` is now + 1 ns, and `echo` is 1 ns for every connected port.
pub fn strict_window(system: &System) -> WindowFn {
    let one = Count::from(1);
    let echo: Vec<BTreeMap<String, Count>> =
        system.parts.iter().map(|p| p.ports.iter().filter(|(_, port)| port.connected).map(|(name, _)| (name.clone(), one)).collect()).collect();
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

/// An instant that was not finished.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct StepError {
    pub error: RunError,
    /// What happened in this instant until then: a crash beside a part that gave no answer, or every refusal at time 0. After
    /// [`RunError::WrongState`] there was no instant: it is empty, with the time of the last one.
    pub progress: Progress,
}

impl StepError {
    pub fn new(error: RunError, progress: Progress) -> StepError {
        StepError { error, progress }
    }
}

impl fmt::Display for StepError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.fmt(f)
    }
}
impl std::error::Error for StepError {}

/// What happened in one instant, for a client that shows the run. The counters are not here: see [`Engine::counters`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Progress {
    pub time: Time,
    /// The outputs that changed: name of the part, name of the output, value.
    pub outputs: BTreeMap<String, BTreeMap<String, Value>>,
    /// The parts that crashed, refused or gave no answer in this instant, in the order of their names.
    pub lives: Vec<Life>,
    /// The events whose moment was this instant, as they are recorded.
    pub asked: Vec<AskedRecord>,
    /// What was changed in this instant, as it is recorded.
    pub events: Vec<EventRecord>,
    /// Everything that arrived in this instant, for the delay of each link. An item that was lost is not here.
    pub arrivals: Vec<Arrived>,
    /// Something was written into the recording in this instant, or a part sent something in it, also if the link writes it down only later. Nothing at
    /// all, as an empty write, is not sent. False: somebody only woke up or wanted to look, and nobody who reads the recording sees this instant.
    pub happened: bool,
}

impl Progress {
    /// An instant in which nothing changed that a client can see.
    pub fn new(time: Time) -> Progress {
        Progress { time, outputs: BTreeMap::new(), lives: vec![], asked: vec![], events: vec![], arrivals: vec![], happened: false }
    }
}

/// One item reached one port. Its delay is the time of the instant minus `sent_at`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Arrived {
    /// The position of the link in [`System::links`].
    pub link: usize,
    /// As in [`Delivery::sent_at`](mm_contract::Delivery::sent_at). **For bytes the delay counts from the first bit of the piece on the wire,**
    /// not from the moment at which the part sent it. For a frame it counts from the moment at which the port got it, so its waiting counts.
    pub sent_at: Time,
}

impl Arrived {
    pub fn new(link: usize, sent_at: Time) -> Arrived {
        Arrived { link, sent_at }
    }
}

/// A part is gone. The record is what the recording holds; the full text is for the report only.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Life {
    pub record: LifeRecord,
    pub text: String,
}

impl Life {
    pub fn new(record: LifeRecord, text: impl Into<String>) -> Life {
        Life { record, text: text.into() }
    }
}

/// How a run came to its end. It is no verdict: see the table at [`Engine::finish`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finish {
    /// There is no further instant: the end was worked through, or an error ended the run.
    AtEnd,
    /// The user stopped it.
    Stopped,
}

/// What is left of a run whose recording has its last line.
#[derive(Debug)]
#[non_exhaustive]
pub struct Finished<S> {
    pub summary: Summary,
    pub sink: S,
}

/// A run without a last line in its recording: it did not finish, and it never counts as passed.
#[derive(Debug)]
#[non_exhaustive]
pub struct NotFinished<S> {
    /// [`RunError::Sink`], [`RunError::BadHost`] or [`RunError::WrongState`].
    pub error: RunError,
    /// The counters of every link, by its name.
    pub links: BTreeMap<String, Counters>,
    pub sink: S,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Summary {
    /// The same as in the last line of the recording.
    pub verdict: Verdict,
    /// The time in the last line of the recording.
    pub time: Time,
    /// The counters of every link, by its name.
    pub links: BTreeMap<String, Counters>,
    /// As in [`EndRecord::no_link`](mm_contract::EndRecord::no_link).
    pub no_link: BTreeMap<PortName, Count>,
    /// How many instants were worked through completely.
    pub instants: Count,
    /// How many entries of parts (items, outputs, texts and notes) were still held when the run ended, because their time had
    /// not come. They were not offered and not recorded, so the report must say it.
    pub held: Count,
    /// How many held entries were dropped because their part crashed, broke the contract, lost its power or was started again: see [`Done`](mm_contract::Done). They
    /// come from earlier answers, or stood behind an item that a link could not carry; the entries of an answer that breaks the contract were never held, and are not counted. The
    /// report must say this number too. A held value that a newer answer replaces is not counted: it was replaced, not lost.
    pub dropped: Count,
}

impl Summary {
    pub fn new(verdict: Verdict, time: Time, links: BTreeMap<String, Counters>, no_link: BTreeMap<PortName, Count>, instants: Count, held: Count, dropped: Count) -> Summary {
        Summary { verdict, time, links, no_link, instants, held, dropped }
    }
}

/// The system cannot be run. Nothing has started, and nothing is written, also not the first line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CannotRun {
    /// A link without a delay (rule 6.2), in its [`LinkSpec`](mm_contract::LinkSpec) or in its own facts.
    NoDelay { link: String },
    /// Longer than [`mm_types::LONGEST_RUN`].
    TooLong,
    /// The caller gave a system that does not hold together: parts or links not in the order of their names, another number of
    /// links, a name in [`System::expect_crash`] that is no part, a port at which two links end, or a port that is marked as
    /// connected and is on no link, or the other way round. The text names the port.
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
    /// A part gave no answer in time. With the text of [`ReplyKind::NoAnswer`](mm_contract::ReplyKind::NoAnswer), which can
    /// hold folders of the user: for the report and the user, never for the recording.
    NoAnswer {
        part: String,
        text: String,
    },
    /// A message to a part was too long to be sent. It is no fault of the part. With the text of
    /// [`ReplyKind::MessageTooLong`](mm_contract::ReplyKind::MessageTooLong).
    MessageTooLong {
        part: String,
        text: String,
    },
    Link {
        link: String,
        error: LinkError,
    },
    Sink(SinkError),
    /// Somebody who works for the engine broke a promise. The host gave a wrong number of replies, or a reply for a part that was not asked; or the
    /// source of the events gave an event for a thing that is not there, or for a moment that is not now. Everything else that is wrong with an
    /// answer is a fault of the part, which has then broken the contract.
    BadHost(String),
    /// The run was used in the wrong state: [`Finish::AtEnd`] before its end, or [`Engine::step`] after it.
    WrongState,
}

impl RunError {
    /// The word for the last line of the recording. None if there is no last line after this error.
    pub fn end_reason(&self) -> Option<EndReason> {
        match self {
            RunError::Refused { .. } => Some(EndReason::Refused),
            RunError::NoAnswer { .. } => Some(EndReason::NoAnswer),
            RunError::MessageTooLong { .. } => Some(EndReason::MessageTooLong),
            RunError::Link { .. } => Some(EndReason::LinkFailed),
            RunError::Sink(_) | RunError::BadHost(_) | RunError::WrongState => None,
        }
    }
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RunError::Refused { part, reason } => write!(f, "{part} cannot run: {reason}"),
            RunError::NoAnswer { part, .. } => write!(f, "{part} gave no answer in time"),
            RunError::MessageTooLong { part, text } => write!(f, "{part} could not be told what happened: {text}"),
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
    use mm_contract::{CrashKind, LifeKind, LinkSpec, PartSpec, PortSpec, Record, Reply, ToPart};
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
        assert_eq!(window(now, PartId(0)), Window::new(Time::new(6).unwrap(), BTreeMap::from([("uart".into(), Count::from(1))])));
        assert_eq!(window(now, PartId(1)).echo, BTreeMap::new());
    }

    /// The last line needs a reason exactly for the errors after which there is one: see the table at `finish`.
    #[test]
    fn which_errors_leave_a_last_line() {
        let (part, text) = ("a".to_string(), "File /home/u/x".to_string());
        let hang = RunError::NoAnswer { part: part.clone(), text };
        assert_eq!((hang.end_reason(), hang.to_string()), (Some(EndReason::NoAnswer), "a gave no answer in time".to_string()));
        assert_eq!(RunError::Refused { part, reason: String::new() }.end_reason(), Some(EndReason::Refused));
        assert_eq!(RunError::Link { link: "w".into(), error: LinkError::NotLater }.end_reason(), Some(EndReason::LinkFailed));
        let refused = LinkError::ChangeRefused(ChangeError::new("no"));
        assert_eq!(RunError::Link { link: "w".into(), error: refused }.end_reason(), Some(EndReason::LinkFailed));
        for error in [RunError::Sink(SinkError::CannotWrite(String::new())), RunError::BadHost(String::new()), RunError::WrongState] {
            assert_eq!(error.end_reason(), None);
        }
    }

    struct Nobody;
    impl Host for Nobody {
        fn exchange(&mut self, _: Vec<ToPart>) -> Vec<Reply> {
            vec![]
        }
    }
    impl Sink for Nobody {
        fn put(&mut self, _: &Record) -> Result<(), SinkError> {
            Ok(())
        }
        fn flush(&mut self) -> Result<(), SinkError> {
            Ok(())
        }
    }

    /// Two parts with one port each and a link between them. `a` and `b` say whether the ports are marked as connected.
    fn joined(a: bool, b: bool) -> System {
        let mut system = System::new("p", Seed::from(1), Time::ZERO);
        for (name, connected) in [("a", a), ("b", b)] {
            let mut part = PartSpec::new(name, "core/x", None);
            part.ports.insert("uart".into(), PortSpec::new("uart", connected, None));
            system.parts.push(part);
        }
        let ends = ["a.uart", "b.uart"].map(|p| PortName::try_from(p.to_string()).unwrap()).to_vec();
        system.links.push(LinkSpec::new("w", "core/w", "wire", Count::from(1), ends));
        system
    }

    #[test]
    fn the_ends_of_links_and_the_marks_of_ports_agree() {
        assert!(check::connections(&joined(true, true)).is_ok());
        let mut alone = joined(false, false);
        alone.links.clear();
        assert!(check::connections(&alone).is_ok());
        // All three are found by `new`, before anything starts
        let mut no_link = joined(true, false);
        no_link.links.clear();
        let mut no_port = joined(true, true);
        no_port.parts[1].ports.clear();
        for (system, port, why) in [(joined(true, false), "b.uart", "marked as not connected"), (no_link, "a.uart", "marked as connected"), (no_port, "b.uart", "no such port")] {
            let window = strict_window(&system);
            match Engine::new(&system, vec![], Box::new(Nobody), Nobody, window, Order::ByName) {
                Err(CannotRun::BadSystem(text)) => assert!(text.contains(port) && text.contains(why), "{text}"),
                _ => panic!("{port} was not refused"),
            }
        }
    }

    /// One part crashes while two others give no answer. Everything reaches the caller, with its text.
    #[test]
    fn an_error_carries_what_else_happened() {
        let _: fn(&mut Engine) -> Result<Progress, Box<StepError>> = Engine::step;
        let mut progress = Progress::new(Time::ZERO);
        for (name, what, text) in [("a", LifeKind::Crashed(CrashKind::Panic), "index"), ("b", LifeKind::NoAnswer, "waits"), ("c", LifeKind::NoAnswer, "sleeps")] {
            progress.lives.push(Life::new(LifeRecord::new(Time::ZERO, name, what), text));
        }
        let hang = RunError::NoAnswer { part: "b".into(), text: "waits".into() };
        let end = StepError::new(hang.clone(), progress);
        assert_eq!((&end.error, end.to_string()), (&hang, hang.to_string()));
        assert_eq!(end.progress.lives.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["index", "waits", "sleeps"]);
    }

    /// The rule tests and the session are built against these. The sink comes back in both cases of `finish`.
    #[test]
    fn signatures() {
        type S = Box<dyn Sink>;
        type E = Engine<S>;
        let _: fn(&E) -> BTreeMap<String, Counters> = E::counters;
        let _: fn(E, Finish) -> Result<Finished<S>, NotFinished<S>> = E::finish;
        type Ended = Result<Finished<S>, NotFinished<S>>;
        let _: fn(E, Finish, Vec<TestRecord>) -> Ended = E::finish_with;
        let _: fn(&mut E, Box<dyn EventSource>, &Present) = E::set_events;
        let _: fn(&mut E, &[Time]) = E::look_at;
        let _: fn(&mut E, Asked) -> Result<Time, ChangeError> = E::act;
        let _: fn(&E) -> BTreeMap<String, BTreeMap<String, Value>> = E::link_outputs;
        let _: fn(&E) -> BTreeMap<String, bool> = E::powered;
        let _ = |end: NotFinished<S>| -> (RunError, S) { (end.error, end.sink) };
    }

    /// A client can be tested without an engine, and a caller has no word for a verdict.
    #[test]
    fn what_a_client_gets_can_be_built() {
        let record = LifeRecord::new(Time::ZERO, "a", LifeKind::Refused);
        let mut progress = Progress::new(Time::ZERO);
        progress.lives.push(Life::new(record.clone(), "why"));
        assert_eq!((&progress.lives[0].record, progress.lives[0].text.as_str()), (&record, "why"));
        let all = |how| match how {
            Finish::AtEnd | Finish::Stopped => (),
        };
        all(Finish::AtEnd);
    }
}
