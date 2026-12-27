//! The records of a recording. One record is one line of JSON.
//!
//! A recording holds simulated time only, and nothing about the PC: no folder, no pause, no speed, no way of running
//! parts. Of an error it holds only the type.
//!
//! **The order of the records of one instant:** by step, and inside a step by kind:
//!
//! | Step | Records, in this order |
//! |---|---|
//! | 1 | all `asked`, by `number`; all `event`, in the order in which they were applied; all `drop` |
//! | 2 | all `rx`, all `report`, all `tie`, all `drop` |
//! | 3 | all `part`, all `life` |
//! | 4 | all `no_link`; all `life` of parts that sent something their link cannot carry; all `tx`; all `drop` |
//! | after the last instant | all `test`, in the order in which the tests were given; then `end` |
//!
//! Inside a kind, if nothing else stands there, by the name of the link or part. Then: several `rx` of one link by `n`, then by the name of the
//! receiving port; several `report` of one link by the receiving port, then in the order in which the link gave them; several `tie` of one
//! part in the order of its arrivals; several `tx` and several `drop` of one link by `n`. It never depends on the order in which the engine
//! visits anything.

use crate::{AskedRecord, By, CONTRACT, Counters, Does, Dropped, Event, Item, Leg, Offer, Phase, PortName, RECORDING, Report, Sent, System, TestRecord, Value, What, Why, strict};
use mm_types::{Count, Time};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Where a recording goes: a file, memory, a live window. The seam for other forms of file.
pub trait Sink: Send {
    fn put(&mut self, record: &Record) -> Result<(), SinkError>;

    /// Everything so far is safe. The engine calls it at the first instant at or after each full simulated second, and at the end;
    /// the session at a pause and after a step. The engine calls it there after it has written the records of that instant. After it,
    /// every record written so far is safe, also those of this instant. It may call it more often.
    fn flush(&mut self) -> Result<(), SinkError>;
}

impl<S: Sink + ?Sized> Sink for Box<S> {
    fn put(&mut self, record: &Record) -> Result<(), SinkError> {
        (**self).put(record)
    }
    fn flush(&mut self) -> Result<(), SinkError> {
        (**self).flush()
    }
}

/// The recording cannot be written. This ends the run as failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SinkError {
    /// With the reason in words.
    CannotWrite(String),
}

impl fmt::Display for SinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SinkError::CannotWrite(why) => write!(f, "the recording cannot be written: {why}"),
        }
    }
}
impl std::error::Error for SinkError {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Record {
    /// The first line.
    Run(RunRecord),
    /// Step 1: an event was asked for, by the file, a script or a person. In the words of the project file.
    Asked(AskedRecord),
    /// Step 1: something was changed.
    Event(EventRecord),
    /// Step 2: an item arrived, or would have arrived.
    Rx(RxRecord),
    /// Step 2: a link said something by itself to a port.
    Report(ReportRecord),
    /// Step 2: arrivals at one part were simultaneous, and a name decided their order (rule 8.4).
    Tie(TieRecord),
    /// Step 3: what a part put out, printed or noted. If it did nothing of this, there is no record.
    Part(PartRecord),
    /// Step 3: a part is gone. In step 4, if it sent something that its link cannot carry.
    Life(LifeRecord),
    /// Step 4: a part sent something on a port that is not connected. It is lost.
    NoLink(NoLinkRecord),
    /// Step 4: an item is closed and on its way.
    Tx(TxRecord),
    /// Step 1, 2 or 4: a link gave up an item that will never arrive.
    Drop(DropRecord),
    /// After the last instant: how a test went.
    Test(TestRecord),
    /// The last line. Without it the run did not finish.
    End(EndRecord),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct RunRecord {
    /// [`RECORDING`].
    pub recording: u32,
    /// The version of MechMesh.
    pub program: String,
    /// [`CONTRACT`].
    pub contract: u32,
    pub system: System,
}

impl RunRecord {
    /// With the numbers and the version of this program.
    pub fn new(system: System) -> RunRecord {
        RunRecord { recording: RECORDING, program: env!("CARGO_PKG_VERSION").into(), contract: CONTRACT, system }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct RxRecord {
    #[serde(rename = "time_ns")]
    pub time: Time,
    pub link: String,
    /// That of its `tx`. The bytes are not written again.
    pub n: Count,
    pub to: PortName,
    /// Positions in the piece, from 0.
    pub lost: Vec<u32>,
}

impl RxRecord {
    pub fn new(time: Time, link: impl Into<String>, n: Count, to: PortName, lost: Vec<u32>) -> RxRecord {
        RxRecord { time, link: link.into(), n, to, lost }
    }
}

/// Arrivals at one part in one instant that were sent at the same moment, so that a name had to decide their order.
///
/// - It holds only arrivals whose `sent_at` is equal. Two such groups at one part give two records.
/// - A piece that was lost completely is no arrival, and is in no tie.
/// - Arrivals at a part that has crashed in an earlier instant give no record, and neither do arrivals at a part without a
///   behaviour: nobody was handed anything. Their `rx` records are written all the same.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct TieRecord {
    #[serde(rename = "time_ns")]
    pub time: Time,
    pub part: String,
    /// The simultaneous arrivals in the order in which the part got them.
    pub order: Vec<TiePlace>,
}

impl TieRecord {
    pub fn new(time: Time, part: impl Into<String>, order: Vec<TiePlace>) -> TieRecord {
        TieRecord { time, part: part.into(), order }
    }
}

/// One arrival in a [`TieRecord`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct TiePlace {
    pub to: PortName,
    pub from: PortName,
}

impl TiePlace {
    pub fn new(to: PortName, from: PortName) -> TiePlace {
        TiePlace { to, from }
    }
}

/// What is empty is left out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct PartRecord {
    #[serde(rename = "time_ns")]
    pub time: Time,
    pub name: String,
    #[serde(default, deserialize_with = "strict::map", skip_serializing_if = "BTreeMap::is_empty")]
    pub outputs: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub text: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl PartRecord {
    pub fn new(time: Time, name: impl Into<String>) -> PartRecord {
        PartRecord { time, name: name.into(), outputs: BTreeMap::new(), text: vec![], notes: vec![] }
    }
}

/// Its written form has `what` as one word, and `kind` beside it exactly when that word is `crashed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "WrittenLife", into = "WrittenLife")]
#[non_exhaustive]
pub struct LifeRecord {
    pub time: Time,
    pub name: String,
    pub what: LifeKind,
}

impl LifeRecord {
    pub fn new(time: Time, name: impl Into<String>, what: LifeKind) -> LifeRecord {
        LifeRecord { time, name: name.into(), what }
    }
}

/// How a part went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LifeKind {
    Crashed(CrashKind),
    Refused,
    /// It gave no answer within the limit in real time.
    NoAnswer,
    /// What the engine had to tell it was longer than a message may be: see [`ReplyKind::MessageTooLong`](crate::ReplyKind::MessageTooLong).
    MessageTooLong,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenLife {
    #[serde(rename = "time_ns")]
    time: Time,
    name: String,
    what: LifeWord,
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    kind: Option<CrashKind>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum LifeWord {
    Crashed,
    Refused,
    NoAnswer,
    MessageTooLong,
}

impl From<LifeRecord> for WrittenLife {
    fn from(LifeRecord { time, name, what }: LifeRecord) -> WrittenLife {
        let (what, kind) = match what {
            LifeKind::Crashed(kind) => (LifeWord::Crashed, Some(kind)),
            LifeKind::Refused => (LifeWord::Refused, None),
            LifeKind::NoAnswer => (LifeWord::NoAnswer, None),
            LifeKind::MessageTooLong => (LifeWord::MessageTooLong, None),
        };
        WrittenLife { time, name, what, kind }
    }
}
impl TryFrom<WrittenLife> for LifeRecord {
    type Error = &'static str;
    fn try_from(WrittenLife { time, name, what, kind }: WrittenLife) -> Result<LifeRecord, &'static str> {
        let what = match (what, kind) {
            (LifeWord::Crashed, Some(kind)) => LifeKind::Crashed(kind),
            (LifeWord::Refused, None) => LifeKind::Refused,
            (LifeWord::NoAnswer, None) => LifeKind::NoAnswer,
            (LifeWord::MessageTooLong, None) => LifeKind::MessageTooLong,
            _ => return Err("`kind` must be given exactly when the part crashed"),
        };
        Ok(LifeRecord { time, name, what })
    }
}

/// How a part crashed. Its written form is one word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum CrashKind {
    /// A panic in a built-in part.
    Panic,
    /// Its process ended.
    Ended,
    /// It sent something that the contract does not allow: see [`Done`](crate::Done) and [`ReplyKind`](crate::ReplyKind).
    BrokeContract,
    /// The type of a Python exception, `ValueError`.
    Exception(ExceptionName),
}

/// Letters, digits and `_`, 1 to 64 of them. A letter is one of `A-Z` and `a-z`, a digit one of `0-9`.
///
/// Whoever makes one takes the class's own short name (`type(e).__name__` in Python), not the qualified one. **Each character
/// that is not a letter, a digit or `_` becomes `_`; then the name is cut at 64 characters; then `panic` becomes `panic_` and `ended`
/// becomes `ended_`,** because these two words mean the other cases of [`CrashKind`]. Examples are in
/// `proto/samples/m1/exception-names.json`. The reader does none of this: it refuses, so `a.B` in an answer breaks the contract.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExceptionName(String);

/// Not an [`ExceptionName`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadExceptionName(String);

impl fmt::Display for BadExceptionName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} is not the type of an error: 1 to 64 letters, digits and _", self.0)
    }
}
impl std::error::Error for BadExceptionName {}

impl ExceptionName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl TryFrom<String> for ExceptionName {
    type Error = BadExceptionName;
    fn try_from(name: String) -> Result<ExceptionName, BadExceptionName> {
        let allowed = (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if allowed && name != "panic" && name != "ended" { Ok(ExceptionName(name)) } else { Err(BadExceptionName(name)) }
    }
}

impl TryFrom<String> for CrashKind {
    type Error = BadExceptionName;
    fn try_from(word: String) -> Result<CrashKind, BadExceptionName> {
        Ok(match word.as_str() {
            "panic" => CrashKind::Panic,
            "ended" => CrashKind::Ended,
            "broke-contract" => CrashKind::BrokeContract,
            _ => CrashKind::Exception(ExceptionName::try_from(word)?),
        })
    }
}
impl From<CrashKind> for String {
    fn from(k: CrashKind) -> String {
        k.to_string()
    }
}
impl fmt::Display for CrashKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            CrashKind::Panic => "panic",
            CrashKind::Ended => "ended",
            CrashKind::BrokeContract => "broke-contract",
            CrashKind::Exception(name) => name.as_str(),
        })
    }
}

/// A part sent something on a port that no link joins. A port with a link whose plug is out is another thing: the link records what is lost
/// there, see [`Link::change`](crate::Link::change). Nobody carries what this record names, so it is lost at once. The run goes on, and the
/// verdict does not change.
///
/// It is written in step 4, in the instant of its `at`, before every `tx` of that instant, in the order (full name of the
/// port, sending order). An item without bytes gives no record. Its [`amount`](Offer::amount) is counted in
/// [`EndRecord::no_link`].
///
/// **A choice, to be known:** it has a record of its own, because `tx` and `rx` belong to a link, and here is none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct NoLinkRecord {
    #[serde(rename = "time_ns")]
    pub time: Time,
    pub from: PortName,
    pub item: Offer,
}

impl NoLinkRecord {
    pub fn new(time: Time, from: PortName, item: Offer) -> NoLinkRecord {
        NoLinkRecord { time, from, item }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct TxRecord {
    /// The moment at which the link closed the item. For bytes: the end of the piece on the wire. For a frame, a level and a request: when it
    /// got the wire, so its end stands in the item.
    #[serde(rename = "time_ns")]
    pub time: Time,
    pub link: String,
    pub n: Count,
    pub from: PortName,
    pub item: Item,
    pub legs: Vec<Leg>,
    /// As in [`Sent::attempt`]. Left out if 0.
    #[serde(default, skip_serializing_if = "strict::is_zero")]
    pub attempt: u32,
    /// As in [`Sent::tied_with`]. Left out if empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tied_with: Vec<PortName>,
}

impl TxRecord {
    /// The first attempt, and no name decided anything.
    pub fn new(time: Time, link: impl Into<String>, n: Count, from: PortName, item: Item, legs: Vec<Leg>) -> TxRecord {
        TxRecord { time, link: link.into(), n, from, item, legs, attempt: 0, tied_with: vec![] }
    }

    /// Everything that the link said.
    pub fn of(time: Time, link: impl Into<String>, sent: Sent) -> TxRecord {
        let Sent { n, from, item, legs, attempt, tied_with } = sent;
        TxRecord { time, link: link.into(), n, from, item, legs, attempt, tied_with }
    }
}

/// Something was changed: see [`Event`]. Its written form has the change with its value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct EventRecord {
    #[serde(rename = "time_ns")]
    pub time: Time,
    pub by: By,
    /// That of its [`AskedRecord`].
    pub number: Count,
    pub phase: Phase,
    pub does: Does,
}

impl EventRecord {
    pub fn new(event: Event) -> EventRecord {
        let Event { at, by, number, phase, does } = event;
        EventRecord { time: at, by, number, phase, does }
    }
}

/// A link said something by itself: see [`Report`].
///
/// It is written also if the part at the port has crashed or has no behaviour, and nobody was told.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ReportRecord {
    #[serde(rename = "time_ns")]
    pub time: Time,
    pub link: String,
    pub to: PortName,
    pub what: What,
}

impl ReportRecord {
    pub fn new(time: Time, link: impl Into<String>, report: Report) -> ReportRecord {
        ReportRecord { time, link: link.into(), to: report.to, what: report.what }
    }
}

/// A link gave up an item: see [`Dropped`]. Most have no `tx`. A frame that had failed attempts, and a request that was broken off on the bus,
/// have one with the same `n`: see [`Link::drops`](crate::Link::drops).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct DropRecord {
    #[serde(rename = "time_ns")]
    pub time: Time,
    pub link: String,
    pub n: Count,
    pub from: PortName,
    pub why: Why,
}

impl DropRecord {
    pub fn new(time: Time, link: impl Into<String>, dropped: Dropped) -> DropRecord {
        DropRecord { time, link: link.into(), n: dropped.n, from: dropped.from, why: dropped.why }
    }
}

/// Its written form has `verdict` as one word, and `reason` beside it exactly when that word is `failed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "WrittenEnd", into = "WrittenEnd")]
#[non_exhaustive]
pub struct EndRecord {
    /// The last instant: also after an error the one in which it happened.
    pub time: Time,
    pub verdict: Verdict,
    /// The counters of every link, by its name.
    pub links: BTreeMap<String, Counters>,
    /// How much was lost at ports that are not connected: see [`NoLinkRecord`]. Only ports that sent something. Left out if
    /// there are none.
    pub no_link: BTreeMap<PortName, Count>,
}

impl EndRecord {
    /// Without anything lost at a port that is not connected.
    pub fn new(time: Time, verdict: Verdict, links: BTreeMap<String, Counters>) -> EndRecord {
        EndRecord { time, verdict, links, no_link: BTreeMap::new() }
    }
}

/// What came of a run. The engine finds it, from what it saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Passed,
    Failed(EndReason),
    /// The user stopped the run before its end, and until then nothing had failed.
    Stopped,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenEnd {
    #[serde(rename = "time_ns")]
    time: Time,
    verdict: VerdictWord,
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    reason: Option<EndReason>,
    #[serde(deserialize_with = "strict::map")]
    links: BTreeMap<String, Counters>,
    #[serde(default, deserialize_with = "strict::map", skip_serializing_if = "BTreeMap::is_empty")]
    no_link: BTreeMap<PortName, Count>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum VerdictWord {
    Passed,
    Failed,
    Stopped,
}

impl From<EndRecord> for WrittenEnd {
    fn from(EndRecord { time, verdict, links, no_link }: EndRecord) -> WrittenEnd {
        let (verdict, reason) = match verdict {
            Verdict::Passed => (VerdictWord::Passed, None),
            Verdict::Failed(reason) => (VerdictWord::Failed, Some(reason)),
            Verdict::Stopped => (VerdictWord::Stopped, None),
        };
        WrittenEnd { time, verdict, reason, links, no_link }
    }
}
impl TryFrom<WrittenEnd> for EndRecord {
    type Error = &'static str;
    fn try_from(WrittenEnd { time, verdict, reason, links, no_link }: WrittenEnd) -> Result<EndRecord, &'static str> {
        let verdict = match (verdict, reason) {
            (VerdictWord::Passed, None) => Verdict::Passed,
            (VerdictWord::Failed, Some(reason)) => Verdict::Failed(reason),
            (VerdictWord::Stopped, None) => Verdict::Stopped,
            _ => return Err("`reason` must be given exactly when the verdict is `failed`"),
        };
        Ok(EndRecord { time, verdict, links, no_link })
    }
}

/// Why a run failed, in one fixed word. If there are several reasons, the one that comes first in time counts, and tests come last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EndReason {
    /// A part crashed, and [`System::expect_crash`] does not name it.
    Crashed,
    /// A part refused to start.
    Refused,
    /// A part gave no answer in time.
    NoAnswer,
    /// A message of the engine to a part was longer than a message may be. It is no fault of the part.
    MessageTooLong,
    /// A link could not go on.
    LinkFailed,
    /// Nothing else failed, but a test of the scenario did.
    TestFailed,
    /// Nothing failed, but at least one test showed nothing: see [`TestResult::Invalid`](crate::TestResult::Invalid).
    TestInvalid,
}
