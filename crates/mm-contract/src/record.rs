//! The records of a recording. One record is one line of JSON.
//!
//! A recording holds simulated time only, and nothing about the PC: no folder, no pause, no speed, no way of running
//! parts. Of an error it holds only the type. Inside one instant, records are ordered by step, then by the name of the
//! link or part, then by the order inside it.

use crate::{CONTRACT, Counters, Item, Leg, PortName, RECORDING, System, Value, strict};
use mm_types::Time;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Where a recording goes: a file, memory, a live window. The seam for other forms of file.
pub trait Sink: Send {
    fn put(&mut self, record: &Record) -> Result<(), SinkError>;

    /// Everything so far is safe. The engine calls it at every simulated second and at the end, the session at a pause and after a step.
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
pub enum Record {
    /// The first line.
    Run(RunRecord),
    /// Step 2: an item arrived, or would have arrived.
    Rx(RxRecord),
    /// Step 2: arrivals at one part were simultaneous, and a name decided their order (rule 8.4).
    Tie(TieRecord),
    /// Step 3: what a part put out, printed or noted.
    Part(PartRecord),
    /// Step 3: a part is gone.
    Life(LifeRecord),
    /// Step 4: an item is closed and on its way.
    Tx(TxRecord),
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
    pub n: u64,
    pub to: PortName,
    /// Positions in the piece, from 0.
    pub lost: Vec<u32>,
}

impl RxRecord {
    pub fn new(time: Time, link: impl Into<String>, n: u64, to: PortName, lost: Vec<u32>) -> RxRecord {
        RxRecord { time, link: link.into(), n, to, lost }
    }
}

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct LifeRecord {
    #[serde(rename = "time_ns")]
    pub time: Time,
    pub name: String,
    pub what: LifeKind,
    /// Given exactly when `what` is `crashed`.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub kind: Option<CrashKind>,
}

impl LifeRecord {
    pub fn crashed(time: Time, name: impl Into<String>, kind: CrashKind) -> LifeRecord {
        LifeRecord { time, name: name.into(), what: LifeKind::Crashed, kind: Some(kind) }
    }
    pub fn refused(time: Time, name: impl Into<String>) -> LifeRecord {
        LifeRecord { time, name: name.into(), what: LifeKind::Refused, kind: None }
    }
    pub fn no_answer(time: Time, name: impl Into<String>) -> LifeRecord {
        LifeRecord { time, name: name.into(), what: LifeKind::NoAnswer, kind: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LifeKind {
    Crashed,
    Refused,
    NoAnswer,
}

/// How a part crashed. Its written form is one word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum CrashKind {
    /// A panic in a built-in part.
    Panic,
    /// Its process ended.
    Ended,
    /// It sent something that the contract does not allow.
    BrokeContract,
    /// The type of a Python exception, `ValueError`.
    Exception(ExceptionName),
}

/// Letters, digits and `_`, 1 to 64 of them. `panic` and `ended` are not possible, because these words mean the other cases.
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct TxRecord {
    /// The end of the item on the wire.
    #[serde(rename = "time_ns")]
    pub time: Time,
    pub link: String,
    pub n: u64,
    pub from: PortName,
    pub item: Item,
    pub legs: Vec<Leg>,
}

impl TxRecord {
    pub fn new(time: Time, link: impl Into<String>, n: u64, from: PortName, item: Item, legs: Vec<Leg>) -> TxRecord {
        TxRecord { time, link: link.into(), n, from, item, legs }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct EndRecord {
    #[serde(rename = "time_ns")]
    pub time: Time,
    pub verdict: Verdict,
    /// Given exactly when the verdict is `failed`.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub reason: Option<EndReason>,
    /// The counters of every link, by its name.
    #[serde(deserialize_with = "strict::map")]
    pub links: BTreeMap<String, Counters>,
}

impl EndRecord {
    pub fn new(time: Time, verdict: Verdict, reason: Option<EndReason>, links: BTreeMap<String, Counters>) -> EndRecord {
        EndRecord { time, verdict, reason, links }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Passed,
    Failed,
    /// The user stopped the run before its end.
    Stopped,
}

/// Why a run failed, in one fixed word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EndReason {
    /// A part crashed, and the scenario does not expect it.
    Crashed,
    /// A part refused to start.
    Refused,
    /// A part gave no answer in time.
    NoAnswer,
    /// A link could not go on.
    LinkFailed,
}
