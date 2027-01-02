//! The messages between the engine and a part. One message of the engine gets exactly one answer.
//!
//! Every message names its part, because one process can serve several of them.

use crate::{CONTRACT, Change, CrashKind, Item, MessageSpec, Offer, PartId, Payload, PortSpec, Value, strict};
use mm_types::{Count, Seed, Time};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Engine to part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToPart {
    Start(Start),
    Advance(Advance),
    Stop(Stop),
}

impl ToPart {
    pub fn part(&self) -> PartId {
        match self {
            ToPart::Start(m) => m.part,
            ToPart::Advance(m) => m.part,
            ToPart::Stop(m) => m.part,
        }
    }
}

/// Part to engine, as it travels from another process. In the engine's process a [`Turn`](crate::Turn) or a [`Refuse`] says the same.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FromPart {
    /// The answer to `start` and `advance`.
    Done(Done),
    /// Only as the answer to `start`.
    Refuse(Refuse),
    /// The answer to `stop`.
    Stopped(Stopped),
}

impl FromPart {
    pub fn part(&self) -> PartId {
        match self {
            FromPart::Done(m) => m.part,
            FromPart::Refuse(m) => m.part,
            FromPart::Stopped(m) => m.part,
        }
    }
}

/// The part begins. At its first start that is time 0; after a restart or a `power_on` it is later. What it sends in its answer has the time
/// [`at`](Start::at).
///
/// **There is one mechanism for all beginnings:** the host makes the part new, so nothing of an earlier life is left in memory, and nobody can
/// forget to clear a field.
///
/// `settings`, `ports` and faults are those **of the beginning of the run**. What has changed since then stands in `changes`, so one piece of code
/// for a change is enough.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Start {
    /// [`CONTRACT`]. A part that knows another number refuses.
    pub contract: u32,
    pub part: PartId,
    /// It is this time now.
    #[serde(rename = "at_ns")]
    pub at: Time,
    /// 0 at the first start, then one more with each. Luck depends on it: see [`Seed::for_life`].
    pub life: Count,
    /// The full name, `robot3/gps`.
    pub name: String,
    /// The name of the behaviour in its library.
    pub behaviour: String,
    /// The project's seed. The only source of luck: see [`Seed::for_life`].
    pub seed: Seed,
    #[serde(deserialize_with = "strict::map")]
    pub settings: BTreeMap<String, Value>,
    /// Every port of the part, connected or not, and [`PortSpec::line`] too for one without a link.
    #[serde(deserialize_with = "strict::map")]
    pub ports: BTreeMap<String, PortSpec>,
    #[serde(deserialize_with = "strict::map")]
    pub messages: BTreeMap<String, MessageSpec>,
    /// The part's rhythm starts this long after `at` (rule 10.4).
    #[serde(rename = "start_offset_ns")]
    pub start_offset: Time,
    /// As in [`Advance::until`].
    #[serde(rename = "until_ns")]
    pub until: Time,
    /// As in [`Advance::echo`].
    #[serde(deserialize_with = "strict::map")]
    pub echo: BTreeMap<String, Count>,
    /// What the user loaded into this part.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub payload: Option<Payload>,
    /// What the engine has to tell the part before it does anything, in this order: at the first start the events of time 0, because a part
    /// gets no `advance` at 0; at a later one everything that is **different now** from the beginning of the run, each thing once, in the order
    /// in which it was last changed. The beginning is what [`Present`](crate::Present) says; a plug begins inside. A plug that was pulled and is inside again is not in it, and neither is a value that `for` has set back.
    /// Left out if empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<Change>,
}

impl Start {
    /// The first start, at 0. Without settings, ports, messages, echo, payload and changes, and with the start offset 0.
    pub fn new(part: PartId, name: impl Into<String>, behaviour: impl Into<String>, seed: Seed, until: Time) -> Start {
        Start {
            contract: CONTRACT,
            part,
            at: Time::ZERO,
            life: Count::ZERO,
            name: name.into(),
            behaviour: behaviour.into(),
            seed,
            settings: BTreeMap::new(),
            ports: BTreeMap::new(),
            messages: BTreeMap::new(),
            start_offset: Time::ZERO,
            until,
            echo: BTreeMap::new(),
            payload: None,
            changes: vec![],
        }
    }
}

/// It is now this time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Advance {
    pub part: PartId,
    #[serde(rename = "time_ns")]
    pub time: Time,
    /// What an event changed at this moment, in the order of the events. **A part looks at them before its arrivals and before its own rhythm.**
    /// Left out if empty. A part that has nothing to do with a change ignores it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<Change>,
    /// What reached a port now: first what other parts sent, in the order of rule 13.4, then what the links themselves say
    /// ([`Item::Report`]), in the order of the ports.
    pub arrivals: Vec<Arrival>,
    /// The first moment that the part may not reach: every `at` of the answer lies before it. And no `at` lies before now,
    /// however wide the window is (rule 13.5).
    #[serde(rename = "until_ns")]
    pub until: Time,
    /// Name of a port to nanoseconds. After a send at `s` on that port, no later entry may have an `at` of
    /// `s + echo` or more (rule 13.5). Later means later in time, whatever the order of the list, and it holds for every kind
    /// of entry.
    #[serde(deserialize_with = "strict::map")]
    pub echo: BTreeMap<String, Count>,
}

impl Advance {
    /// Without changes.
    pub fn new(part: PartId, time: Time, arrivals: Vec<Arrival>, until: Time, echo: BTreeMap<String, Count>) -> Advance {
        Advance { part, time, changes: vec![], arrivals, until, echo }
    }
}

/// Something reached a port of the part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Arrival {
    pub port: String,
    pub item: Item,
}

impl Arrival {
    pub fn new(port: impl Into<String>, item: Item) -> Arrival {
        Arrival { port: port.into(), item }
    }
}

/// The run is over.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Stop {
    pub part: PartId,
    pub reason: StopReason,
}

impl Stop {
    pub fn new(part: PartId, reason: StopReason) -> Stop {
        Stop { part, reason }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    Finished,
    Stopped,
    Failed,
}

/// What a part did in one turn. Every entry has its own time (rule 14.6), because a part may run ahead one day.
/// In this contract each `at` equals the time of the turn.
///
/// **An answer that breaks the contract is not used at all,** also not its good entries. What the engine still held from
/// earlier answers of this part is dropped, and the part is ended from this instant. **Every other crash drops it too:** a
/// program that died does not write later. That includes held entries for this very instant.
///
/// **An answer with an error carries nothing else:** empty lists, and `only_on_arrival` as `next`. One that carries more
/// breaks the contract, in the engine's process as well as through a pipe. Its part counts as crashed with the kind
/// `broke-contract`, not with the kind in its error. The reader refuses such an answer. In the engine's process
/// [`ReplyKind::of`](crate::ReplyKind::of) finds it, and every host uses that.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "DoneAsRead")]
#[non_exhaustive]
pub struct Done {
    pub part: PartId,
    /// In sending order.
    pub sent: Vec<Sending>,
    /// Always given, so that "I forgot" is not "never".
    pub next: Next,
    /// Only those that changed. The same output twice for one moment breaks the contract. If an earlier answer already gave a
    /// value for this moment, the newer answer wins.
    pub outputs: Vec<Output>,
    /// What the part printed.
    pub text: Vec<TimedText>,
    /// Lines for the recording.
    pub notes: Vec<TimedText>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<PartError>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DoneAsRead {
    part: PartId,
    sent: Vec<Sending>,
    next: Next,
    outputs: Vec<Output>,
    text: Vec<TimedText>,
    notes: Vec<TimedText>,
    #[serde(default, deserialize_with = "strict::given")]
    error: Option<PartError>,
}

/// An answer with an error and something beside it.
pub(crate) struct ErrorNotAlone;

impl fmt::Display for ErrorNotAlone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an answer with an error must carry nothing else: empty lists, and only_on_arrival as next")
    }
}

impl TryFrom<DoneAsRead> for Done {
    type Error = ErrorNotAlone;
    fn try_from(d: DoneAsRead) -> Result<Done, ErrorNotAlone> {
        let DoneAsRead { part, sent, next, outputs, text, notes, error } = d;
        let done = Done { part, sent, next, outputs, text, notes, error };
        if done.error_is_alone() { Ok(done) } else { Err(ErrorNotAlone) }
    }
}

impl Done {
    /// An answer that sends and says nothing.
    pub fn new(part: PartId, next: Next) -> Done {
        Done { part, sent: vec![], next, outputs: vec![], text: vec![], notes: vec![], error: None }
    }

    /// The part has crashed.
    pub fn failed(part: PartId, error: PartError) -> Done {
        Done { error: Some(error), ..Done::new(part, Next::OnlyOnArrival) }
    }

    /// The one place that knows the rule of an answer with an error.
    pub(crate) fn error_is_alone(&self) -> bool {
        self.error.is_none() || (self.next == Next::OnlyOnArrival && self.sent.is_empty() && self.outputs.is_empty() && self.text.is_empty() && self.notes.is_empty())
    }

    /// Given: the part has crashed and is not called again. Its time must be that of the turn: see [`PartError::at`].
    pub fn error(&self) -> Option<&PartError> {
        self.error.as_ref()
    }
}

/// When the part wants its next turn. An arrival and a change always give it one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Next {
    /// At this moment, which must be later than now.
    #[serde(rename = "wake_ns")]
    Wake(Time),
    OnlyOnArrival,
}

/// One item that a part sends, on a port that it has.
///
/// A port that the part does not have breaks the contract. **A port that is not connected is no error of the part:** a
/// real device writes into an open plug too. The item is lost at once: see [`NoLinkRecord`](crate::NoLinkRecord).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Sending {
    pub port: String,
    #[serde(rename = "at_ns")]
    pub at: Time,
    pub item: Offer,
}

impl Sending {
    pub fn new(port: impl Into<String>, at: Time, item: Offer) -> Sending {
        Sending { port: port.into(), at, item }
    }
}

/// An output that changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Output {
    #[serde(rename = "at_ns")]
    pub at: Time,
    pub name: String,
    pub value: Value,
}

impl Output {
    pub fn new(at: Time, name: impl Into<String>, value: Value) -> Output {
        Output { at, name: name.into(), value }
    }
}

/// A line of text with its time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct TimedText {
    #[serde(rename = "at_ns")]
    pub at: Time,
    pub text: String,
}

impl TimedText {
    pub fn new(at: Time, text: impl Into<String>) -> TimedText {
        TimedText { at, text: text.into() }
    }
}

/// Why a part crashed. Only `kind` goes into the recording; `text` can hold folders of the user and goes to the report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct PartError {
    /// The time of the turn. A crash is told in the turn at which it is due. An error with any other time breaks the contract at the
    /// instant of the answer, also with a later time that [`Advance::until`] would allow.
    ///
    /// The host of a program that runs ahead gives what was written up to the crash first, and the crash at its own turn. That is
    /// the work of the host, not of the engine.
    #[serde(rename = "at_ns")]
    pub at: Time,
    pub kind: CrashKind,
    /// The full text, and what the part printed in this turn.
    pub text: String,
}

impl PartError {
    pub fn new(at: Time, kind: CrashKind, text: impl Into<String>) -> PartError {
        PartError { at, kind, text: text.into() }
    }
}

/// The part cannot run like this. The run ends in the instant of the `start`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Refuse {
    pub part: PartId,
    /// A sentence for the user. It goes to the report and not into the recording.
    pub reason: String,
}

impl Refuse {
    pub fn new(part: PartId, reason: impl Into<String>) -> Refuse {
        Refuse { part, reason: reason.into() }
    }
}

/// The part has ended its work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Stopped {
    pub part: PartId,
}

impl Stopped {
    pub fn new(part: PartId) -> Stopped {
        Stopped { part }
    }
}

/// One message as it travels through a pipe, with its number. Both directions have this form:
/// `{"turn":7,"message":{"advance":{...}}}` and `{"turn":7,"message":{"done":{...}}}`.
///
/// The host numbers what it sends to one part: `start` has the number 0, and each further message one more. **An answer carries the number
/// of the message that it answers.** So a second answer that comes late is never taken for the answer to the next message: an answer
/// with another number breaks the contract. A part that is started again is a new program, and its numbers begin at 0 again.
///
/// Only hosts and helpers see the number. The engine, a [`Part`](crate::Part) in its process and every record do without it, because a
/// function call cannot be answered twice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Numbered<M> {
    pub turn: Count,
    pub message: M,
}

impl<M> Numbered<M> {
    pub fn new(turn: Count, message: M) -> Numbered<M> {
        Numbered { turn, message }
    }
}
