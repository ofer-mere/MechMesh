//! The control interface, version 0, as Rust types: one JSON object on each line, as `proto/control.schema.json` describes it.
//!
//! What cannot be said there cannot be built here either: a run has a verdict exactly when it has ended, and a start has a scenario or a
//! duration. The sources of a line (a pipe today, a socket later) are not known here.
//!
//! **No `untagged` and no `flatten` for reading.** With the features of `serde_json` in this workspace they fail as soon as a number is not
//! whole. Where the interface allows two forms, this file looks at the data itself.

use crate::forms::ReportFile;
use mm_check::actions::Actions;
use mm_contract::{Counters, CrashKind, EndReason, EventRecord, LifeKind, PortName, RxRecord, TxRecord, Value, Verdict, WrittenEvent};
use mm_types::{Count, LONGEST_RUN, Time};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

/// The version of this interface.
pub const CONTROL: u32 = 0;

// ---- how fast ------------------------------------------------------------------------------------------------------------------

/// How fast simulated time shall go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Speed {
    /// As fast as possible.
    Max,
    Times(Times),
}

/// Simulated seconds in one real second, from 0.0001 to 1000. 1 is real time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Times(f64);

impl Times {
    pub fn get(self) -> f64 {
        self.0
    }
}

impl Speed {
    pub const REAL_TIME: Speed = Speed::Times(Times(1.0));

    pub fn times(n: f64) -> Result<Speed, BadSpeed> {
        if (0.0001..=1000.0).contains(&n) { Ok(Speed::Times(Times(n))) } else { Err(BadSpeed) }
    }
}

/// Not a [`Speed`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadSpeed;

impl fmt::Display for BadSpeed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a speed is a number from 0.0001 to 1000 (1 is real time), or max")
    }
}
impl std::error::Error for BadSpeed {}

impl FromStr for Speed {
    type Err = BadSpeed;
    fn from_str(text: &str) -> Result<Speed, BadSpeed> {
        match text {
            "max" => Ok(Speed::Max),
            _ if text.bytes().all(|b| b.is_ascii_digit() || b == b'.') => Speed::times(text.parse().map_err(|_| BadSpeed)?),
            _ => Err(BadSpeed),
        }
    }
}

impl fmt::Display for Speed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Speed::Max => f.write_str("max"),
            Speed::Times(n) => n.0.fmt(f),
        }
    }
}

impl Serialize for Speed {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Speed::Max => s.serialize_str("max"),
            Speed::Times(n) => number::serialize(&n.0, s),
        }
    }
}
impl<'de> Deserialize<'de> for Speed {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Speed, D::Error> {
        match Json::deserialize(d)? {
            Json::String(word) if word == "max" => Ok(Speed::Max),
            Json::Number(n) => n.as_f64().ok_or(BadSpeed).and_then(Speed::times).map_err(D::Error::custom),
            _ => Err(D::Error::custom(BadSpeed)),
        }
    }
}

/// A number that need not be whole. A whole one is written without `.0`.
mod number {
    use super::*;

    pub fn serialize<S: Serializer>(n: &f64, s: S) -> Result<S::Ok, S::Error> {
        // Below 2^53 this turns no number into another one
        if n.fract() == 0.0 && (0.0..9e15).contains(n) { s.serialize_u64(*n as u64) } else { s.serialize_f64(*n) }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
        let n = Json::deserialize(d)?.as_f64().filter(|n| n.is_finite() && *n >= 0.0);
        n.ok_or_else(|| D::Error::custom("this must be a number, 0 or more"))
    }
}

/// A field that may be missing, but not `null`.
pub(crate) fn given<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

// ---- calls ---------------------------------------------------------------------------------------------------------------------

/// One line of a client.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CallLine {
    pub id: Count,
    pub call: Call,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Call {
    Hello {
        version: u32,
    },
    /// The user says yes to what `hello` listed. Only the user's own client sends this.
    Trust {
        ask: String,
    },
    Start(StartCall),
    Pause {},
    Resume {},
    Stop {},
    Step(Step),
    Speed {
        speed: Speed,
    },
    State {},
    WatchLink {
        link: String,
        limit: Limit,
    },
    UnwatchLink {
        link: String,
    },
    /// Something is to happen now, in the words of the project file. The only call that changes a recording.
    Act(WrittenEvent),
    /// What can be done to each thing.
    Actions {},
    /// The report of a run that has ended.
    Report {},
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "WrittenStart", into = "WrittenStart")]
pub struct StartCall {
    pub what: What,
    pub speed: Speed,
    /// Wait before the first instant.
    pub paused: bool,
    /// Where the recording and the report go. None: nothing is stored.
    pub out: Option<String>,
}

/// What a run runs, and so how long.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Scenario(String),
    Duration(Time),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenStart {
    #[serde(default, deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    scenario: Option<String>,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    duration_ns: Option<Time>,
    speed: Speed,
    paused: bool,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    out: Option<String>,
}

impl TryFrom<WrittenStart> for StartCall {
    type Error = &'static str;
    fn try_from(w: WrittenStart) -> Result<StartCall, &'static str> {
        let what = match (w.scenario, w.duration_ns) {
            (Some(name), None) => What::Scenario(name),
            (None, Some(length)) if length <= LONGEST_RUN => What::Duration(length),
            (None, Some(_)) => return Err("a run can last at most 104 days"),
            _ => return Err("a start needs either `scenario` or `duration_ns`"),
        };
        Ok(StartCall { what, speed: w.speed, paused: w.paused, out: w.out })
    }
}
impl From<StartCall> for WrittenStart {
    fn from(StartCall { what, speed, paused, out }: StartCall) -> WrittenStart {
        let (scenario, duration_ns) = match what {
            What::Scenario(name) => (Some(name), None),
            What::Duration(length) => (None, Some(length)),
        };
        WrittenStart { scenario, duration_ns, speed, paused, out }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// Work through the next instant.
    Instant(True),
    /// Work through all instants up to and with this moment.
    ToNs(Time),
}

/// The word `true`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "bool", into = "bool")]
pub struct True;

impl TryFrom<bool> for True {
    type Error = &'static str;
    fn try_from(b: bool) -> Result<True, &'static str> {
        if b { Ok(True) } else { Err("this must be true") }
    }
}
impl From<True> for bool {
    fn from(True: True) -> bool {
        true
    }
}

/// At most this many records of one link in one real second: 1 to 1,000,000.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct Limit(u32);

impl Limit {
    pub fn get(self) -> u32 {
        self.0
    }
}
impl TryFrom<u32> for Limit {
    type Error = &'static str;
    fn try_from(n: u32) -> Result<Limit, &'static str> {
        if (1..=1_000_000).contains(&n) { Ok(Limit(n)) } else { Err("a limit is a whole number from 1 to 1000000") }
    }
}
impl From<Limit> for u32 {
    fn from(n: Limit) -> u32 {
        n.0
    }
}

// ---- answers -------------------------------------------------------------------------------------------------------------------

/// One line for a client: the answer to one call. A line without an id could not be read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "WrittenAnswer", into = "WrittenAnswer")]
pub enum Answer {
    Ok(Count, Reply),
    Error(Option<Count>, Fault),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenAnswer {
    id: Option<Count>,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    ok: Option<Reply>,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    error: Option<Fault>,
}

impl TryFrom<WrittenAnswer> for Answer {
    type Error = &'static str;
    fn try_from(w: WrittenAnswer) -> Result<Answer, &'static str> {
        match (w.id, w.ok, w.error) {
            (Some(id), Some(ok), None) => Ok(Answer::Ok(id, ok)),
            (id, None, Some(fault)) => Ok(Answer::Error(id, fault)),
            (None, Some(_), None) => Err("an answer with `ok` needs an id"),
            _ => Err("an answer needs either `ok` or `error`"),
        }
    }
}
impl From<Answer> for WrittenAnswer {
    fn from(answer: Answer) -> WrittenAnswer {
        match answer {
            Answer::Ok(id, ok) => WrittenAnswer { id: Some(id), ok: Some(ok), error: None },
            Answer::Error(id, fault) => WrittenAnswer { id, ok: None, error: Some(fault) },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Reply {
    Hello(Box<HelloAnswer>),
    State(Box<State>),
    Watched(Watched),
    Started(Started),
    Acted(Acted),
    Actions(Box<Actions>),
    Report(Box<ReportFile>),
    Nothing {},
}

/// One field of each form tells which it is: the first that no form before it has.
impl<'de> Deserialize<'de> for Reply {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Reply, D::Error> {
        let data = Json::deserialize(d)?;
        let has = |name: &str| data.get(name).is_some();
        let form = data.get("form").and_then(Json::as_str);
        let read = if form == Some("actions-1") {
            serde_json::from_value(data).map(Reply::Actions)
        } else if form == Some("report-1") {
            serde_json::from_value(data).map(Reply::Report)
        } else if has("paths") {
            serde_json::from_value(data).map(Reply::Started)
        } else if has("at_ns") {
            serde_json::from_value(data).map(Reply::Acted)
        } else if has("program") {
            serde_json::from_value(data).map(Reply::Hello)
        } else if has("phase") {
            serde_json::from_value(data).map(Reply::State)
        } else if has("records") {
            serde_json::from_value(data).map(Reply::Watched)
        } else if data.as_object().is_some_and(serde_json::Map::is_empty) {
            Ok(Reply::Nothing {})
        } else {
            return Err(D::Error::custom("no call has an answer like this"));
        };
        read.map_err(D::Error::custom)
    }
}

/// Why a call was not done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fault {
    pub code: Code,
    /// A sentence for the user.
    pub text: String,
}

impl Fault {
    pub fn new(code: Code, text: impl Into<String>) -> Fault {
        Fault { code, text: text.into() }
    }
}

/// The fixed words for programs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Code {
    /// The line is no call, or no call that this version knows.
    NotReadable,
    LineTooLong,
    /// The client speaks another version of this interface.
    Version,
    /// The project cannot be read, has errors, or needs something that this version cannot do.
    CannotRun,
    NoSuchScenario,
    NotTrusted,
    /// The list of what would start is another one than the user was shown.
    TrustChanged,
    /// The trust mark cannot be written.
    CannotTrust,
    /// A run is going on.
    AlreadyStarted,
    NotStarted,
    NotPaused,
    NoSuchLink,
    /// The event cannot happen: the sentence says why. Nothing has changed.
    CannotAct,
    /// There is no report yet: no run has ended.
    NoReport,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HelloAnswer {
    /// The version of MechMesh.
    pub program: String,
    /// [`CONTROL`].
    pub control: u32,
    pub project: String,
    /// In the order of the project file.
    pub scenarios: Vec<Scenario>,
    pub trust: TrustAnswer,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub name: String,
    #[serde(rename = "duration_ns")]
    pub duration: Time,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustAnswer {
    pub state: TrustState,
    /// Given exactly when the state is `needed`.
    #[serde(default, deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub ask: Option<String>,
    pub folder: String,
    pub starts: Vec<TrustStart>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TrustState {
    NotNeeded,
    Needed,
    Given,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustStart {
    pub folder: String,
    pub launch: String,
    pub interpreter: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Watched {
    /// The last records of the link, the oldest first.
    pub records: Vec<LinkRecord>,
}

/// What happened on a link: a line of the recording as it is written there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkRecord {
    Tx(TxRecord),
    Rx(RxRecord),
}

/// The answer to `start`, if a body follows a written path.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Started {
    /// For drawing: name of a body to 1 to 1,000 points of its path.
    pub paths: BTreeMap<String, Vec<Place>>,
    /// The sentence that must stay visible: the bodies follow written paths, and do not react to the drives.
    pub about_paths: String,
}

/// East, north and up in metres, and the direction (yaw) in degrees: finite numbers, rounded for drawing only. Nothing computes with them.
pub type Place = [f64; 4];

/// The answer to `act`: the moment at which the event takes effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Acted {
    #[serde(rename = "at_ns")]
    pub at: Time,
}

// ---- the state of a run ----------------------------------------------------------------------------------------------------------

/// Name of a file of the project to its fingerprint, as in the form `files-1`. None: there is no such file.
pub type Files = BTreeMap<String, Option<String>>;
/// Full name of a part to its outputs.
pub type Outputs = BTreeMap<String, BTreeMap<String, Value>>;

/// How a link is now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "WrittenLinkState", into = "WrittenLinkState")]
pub struct LinkState {
    pub counters: Counters,
    /// The link's output with the name `up` if it has one, else true. So a cut cable that cannot say it is `true` here.
    pub up: bool,
    /// What the engine and the session measure at this link: `Engine::link_outputs`, the delays and the share that arrived. A value of one port
    /// has the key `<full name of the port>.<name>`.
    pub outputs: BTreeMap<String, Value>,
}

impl From<Counters> for LinkState {
    /// A link that works, and has no outputs.
    fn from(counters: Counters) -> LinkState {
        LinkState { counters, up: true, outputs: BTreeMap::new() }
    }
}

/// The form without a level more, so that a client of milestone 1 reads the counters as before.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenLinkState {
    delivered: Count,
    in_flight: Count,
    lost: Count,
    sent: Count,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    up: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    outputs: BTreeMap<String, Value>,
}

fn yes() -> bool {
    true
}
fn is_true(it: &bool) -> bool {
    *it
}

impl From<WrittenLinkState> for LinkState {
    fn from(w: WrittenLinkState) -> LinkState {
        let mut counters = Counters::default();
        (counters.delivered, counters.in_flight, counters.lost, counters.sent) = (w.delivered, w.in_flight, w.lost, w.sent);
        LinkState { counters, up: w.up, outputs: w.outputs }
    }
}
impl From<LinkState> for WrittenLinkState {
    fn from(LinkState { counters: c, up, outputs }: LinkState) -> WrittenLinkState {
        WrittenLinkState { delivered: c.delivered, in_flight: c.in_flight, lost: c.lost, sent: c.sent, up, outputs }
    }
}

/// How a part is now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "WrittenPart", into = "WrittenPart")]
pub enum PartState {
    /// It has power, and it is not gone.
    On,
    /// It was switched off, and is silent.
    Off,
    /// It crashed, refused or gave no answer. It has power, and stays gone until it is started again or loses its power.
    Gone(Gone),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gone {
    pub what: LifeWord,
    /// The moment of its `life` record.
    #[serde(rename = "time_ns")]
    pub time: Time,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenPart {
    powered: bool,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    gone: Option<Gone>,
}

impl TryFrom<WrittenPart> for PartState {
    type Error = &'static str;
    fn try_from(w: WrittenPart) -> Result<PartState, &'static str> {
        match (w.powered, w.gone) {
            (true, None) => Ok(PartState::On),
            (false, None) => Ok(PartState::Off),
            (true, Some(gone)) => Ok(PartState::Gone(gone)),
            (false, Some(_)) => Err("`gone` is given only for a part that has power"),
        }
    }
}
impl From<PartState> for WrittenPart {
    fn from(part: PartState) -> WrittenPart {
        let gone = if let PartState::Gone(gone) = part { Some(gone) } else { None };
        WrittenPart { powered: part != PartState::Off, gone }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "WrittenState", into = "WrittenState")]
pub struct State {
    /// The files of the project as they were read.
    pub project: Files,
    pub phase: Phase,
    /// The last instant that was worked through.
    pub time: Time,
    /// None before the start.
    pub end: Option<Time>,
    /// The wanted speed.
    pub speed: Speed,
    /// The measured speed. 0 while nothing moves.
    pub real_speed: f64,
    pub links: BTreeMap<String, LinkState>,
    /// A part that is not here has power and is not gone.
    pub parts: BTreeMap<String, PartState>,
    /// The ports whose plug is out.
    pub unplugged: BTreeSet<PortName>,
    /// Where each body is at `time`. Empty without bodies and before the start.
    pub bodies: BTreeMap<String, Place>,
    pub outputs: Outputs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Ready,
    Running,
    Paused,
    Ended(Outcome),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Passed,
    Stopped,
    /// With the reason as one word and as a sentence.
    Failed(Option<Reason>, Option<String>),
}

impl Outcome {
    pub fn of(verdict: Verdict, text: Option<String>) -> Outcome {
        match verdict {
            Verdict::Passed => Outcome::Passed,
            Verdict::Stopped => Outcome::Stopped,
            Verdict::Failed(why) => Outcome::Failed(Some(Reason::from(why)), text),
        }
    }
}

/// Why a run failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    Crashed,
    Refused,
    NoAnswer,
    MessageTooLong,
    LinkFailed,
    /// Nothing else failed, but a test did.
    TestFailed,
    /// Nothing failed, but a test showed nothing.
    TestInvalid,
    /// The recording cannot be written. It has no last line.
    CannotRecord,
    /// A fault in MechMesh. The recording has no last line.
    InternalFault,
}

impl From<EndReason> for Reason {
    fn from(why: EndReason) -> Reason {
        match why {
            EndReason::Crashed => Reason::Crashed,
            EndReason::Refused => Reason::Refused,
            EndReason::NoAnswer => Reason::NoAnswer,
            EndReason::MessageTooLong => Reason::MessageTooLong,
            EndReason::LinkFailed => Reason::LinkFailed,
            EndReason::TestFailed => Reason::TestFailed,
            EndReason::TestInvalid => Reason::TestInvalid,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenState {
    project: Files,
    phase: PhaseWord,
    #[serde(rename = "time_ns")]
    time: Time,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    end_ns: Option<Time>,
    speed: Speed,
    #[serde(with = "number")]
    real_speed: f64,
    links: BTreeMap<String, LinkState>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    parts: BTreeMap<String, PartState>,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    unplugged: Option<Vec<PortName>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    bodies: BTreeMap<String, Place>,
    outputs: Outputs,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    verdict: Option<VerdictWord>,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    reason: Option<Reason>,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PhaseWord {
    Ready,
    Running,
    Paused,
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerdictWord {
    Passed,
    Failed,
    Stopped,
}

impl TryFrom<WrittenState> for State {
    type Error = &'static str;
    fn try_from(w: WrittenState) -> Result<State, &'static str> {
        if w.end_ns.is_some_and(|end| end > LONGEST_RUN) {
            return Err("a run can last at most 104 days");
        }
        let out = w.unplugged.as_ref().map_or(0, Vec::len);
        let unplugged: BTreeSet<PortName> = w.unplugged.iter().flatten().cloned().collect();
        if unplugged.len() != out || w.unplugged.is_some() && out == 0 {
            return Err("`unplugged` names each port once, and is left out when there is none");
        }
        let outcome = match (w.verdict, w.reason, w.text) {
            (None, None, None) => None,
            (Some(VerdictWord::Passed), None, None) => Some(Outcome::Passed),
            (Some(VerdictWord::Stopped), None, None) => Some(Outcome::Stopped),
            (Some(VerdictWord::Failed), reason, text) => Some(Outcome::Failed(reason, text)),
            _ => return Err("`reason` and `text` are given only with the verdict `failed`"),
        };
        let phase = match (w.phase, outcome) {
            (PhaseWord::Ready, None) => Phase::Ready,
            (PhaseWord::Running, None) => Phase::Running,
            (PhaseWord::Paused, None) => Phase::Paused,
            (PhaseWord::Ended, Some(outcome)) => Phase::Ended(outcome),
            _ => return Err("`verdict` is given exactly when the phase is `ended`"),
        };
        Ok(State {
            project: w.project,
            phase,
            time: w.time,
            end: w.end_ns,
            speed: w.speed,
            real_speed: w.real_speed,
            links: w.links,
            parts: w.parts,
            unplugged,
            bodies: w.bodies,
            outputs: w.outputs,
        })
    }
}
impl From<State> for WrittenState {
    fn from(s: State) -> WrittenState {
        let (phase, outcome) = match s.phase {
            Phase::Ready => (PhaseWord::Ready, None),
            Phase::Running => (PhaseWord::Running, None),
            Phase::Paused => (PhaseWord::Paused, None),
            Phase::Ended(outcome) => (PhaseWord::Ended, Some(outcome)),
        };
        let (verdict, reason, text) = match outcome {
            None => (None, None, None),
            Some(Outcome::Passed) => (Some(VerdictWord::Passed), None, None),
            Some(Outcome::Stopped) => (Some(VerdictWord::Stopped), None, None),
            Some(Outcome::Failed(reason, text)) => (Some(VerdictWord::Failed), reason, text),
        };
        WrittenState {
            project: s.project,
            phase,
            time: s.time,
            end_ns: s.end,
            speed: s.speed,
            real_speed: s.real_speed,
            links: s.links,
            parts: s.parts,
            unplugged: Some(s.unplugged.into_iter().collect::<Vec<_>>()).filter(|out| !out.is_empty()),
            bodies: s.bodies,
            outputs: s.outputs,
            verdict,
            reason,
            text,
        }
    }
}

// ---- events --------------------------------------------------------------------------------------------------------------------

/// One line for a client that no call asked for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventLine {
    pub event: Event,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    State(Box<State>),
    Traffic(Traffic),
    Life(LifeEvent),
    Text(TextEvent),
    Happened(Happened),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Traffic {
    pub link: String,
    pub records: Vec<LinkRecord>,
    /// How many were left out between the last event of this link and the first of `records`.
    pub skipped: Count,
}

/// A part is gone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "WrittenLife", into = "WrittenLife")]
pub struct LifeEvent {
    pub part: String,
    pub time: Time,
    pub what: LifeKind,
    /// The full text, which the recording does not hold.
    pub text: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenLife {
    part: String,
    time_ns: Time,
    what: LifeWord,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    kind: Option<CrashKind>,
    text: String,
}

/// How a part went, in one word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LifeWord {
    Crashed,
    Refused,
    NoAnswer,
    MessageTooLong,
}

impl LifeWord {
    pub fn of(what: &LifeKind) -> LifeWord {
        match what {
            LifeKind::Crashed(_) => LifeWord::Crashed,
            LifeKind::Refused => LifeWord::Refused,
            LifeKind::NoAnswer => LifeWord::NoAnswer,
            LifeKind::MessageTooLong => LifeWord::MessageTooLong,
        }
    }
}

impl TryFrom<WrittenLife> for LifeEvent {
    type Error = &'static str;
    fn try_from(w: WrittenLife) -> Result<LifeEvent, &'static str> {
        let what = match (w.what, w.kind) {
            (LifeWord::Crashed, Some(kind)) => LifeKind::Crashed(kind),
            (LifeWord::Refused, None) => LifeKind::Refused,
            (LifeWord::NoAnswer, None) => LifeKind::NoAnswer,
            (LifeWord::MessageTooLong, None) => LifeKind::MessageTooLong,
            _ => return Err("`kind` is given exactly when the part crashed"),
        };
        Ok(LifeEvent { part: w.part, time: w.time_ns, what, text: w.text })
    }
}
impl From<LifeEvent> for WrittenLife {
    fn from(l: LifeEvent) -> WrittenLife {
        let (what, kind) = (LifeWord::of(&l.what), if let LifeKind::Crashed(kind) = l.what { Some(kind) } else { None });
        WrittenLife { part: l.part, time_ns: l.time, what, kind, text: l.text }
    }
}

/// Something was changed in the run, by the scenario, a script or a hand.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Happened {
    pub events: Vec<EventRecord>,
    /// How many were left out between the last event of this kind and the first of `events`.
    pub skipped: Count,
}

/// A part printed something.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextEvent {
    pub part: String,
    #[serde(rename = "time_ns")]
    pub time: Time,
    pub text: String,
    /// How many texts were left out between the last event of this kind and this one, of all parts together.
    pub skipped: Count,
}

// ---- reading and writing a line ------------------------------------------------------------------------------------------------

/// A call, or the answer that says why this line is none. The id is given back whenever it can be read.
pub fn read_call(line: &[u8]) -> Result<CallLine, Answer> {
    serde_json::from_slice(line).map_err(|why| {
        let id = serde_json::from_slice::<Json>(line).ok().and_then(|data| Count::new(data.get("id")?.as_u64()?).ok());
        Answer::Error(id, Fault::new(Code::NotReadable, format!("This line is not a call that this version knows: {}", cut(&why.to_string(), 300))))
    })
}

/// One line with its line feed.
pub fn write_line(what: &impl Serialize) -> Result<Vec<u8>, serde_json::Error> {
    let mut line = serde_json::to_vec(what)?; // a line feed inside a text is written as \n
    line.push(b'\n');
    Ok(line)
}

/// The first letters of a text. If something is left out, the text says so.
pub fn cut(text: &str, letters: usize) -> String {
    match text.char_indices().nth(letters) {
        Some((at, _)) => format!("{}... ({} more letters)", &text[..at], text[at..].chars().count()),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::de::DeserializeOwned;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn samples(folder: &str) -> Vec<(String, String)> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../proto/samples/m1/control").join(folder);
        let name = |p: &Path| format!("{folder}/{}", p.file_name().unwrap().to_str().unwrap());
        let mut all: Vec<_> = fs::read_dir(path).unwrap().map(|e| e.unwrap().path()).map(|p| (name(&p), fs::read_to_string(&p).unwrap())).collect();
        all.sort();
        assert!(all.len() > 4, "{folder}");
        all
    }

    fn good<T: DeserializeOwned + Serialize + PartialEq + fmt::Debug>(folder: &str) {
        for (name, text) in samples(folder) {
            let read: T = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
            let written = write_line(&read).unwrap();
            let data = |bytes: &[u8]| serde_json::from_slice::<Json>(bytes).unwrap();
            assert_eq!(data(&written), data(text.as_bytes()), "{name}");
            assert_eq!(serde_json::from_slice::<T>(&written).unwrap(), read, "{name}");
        }
    }

    /// Each bad sample with a word of the reason for which Rust must refuse it.
    fn bad<T: DeserializeOwned + fmt::Debug>(folder: &str, reasons: &[(&str, &str)]) {
        let all = samples(folder);
        assert_eq!(all.len(), reasons.len(), "each bad sample has a reason here");
        for ((name, text), (file, word)) in all.iter().zip(reasons) {
            assert_eq!(*name, format!("{folder}/{file}.json"));
            let why = serde_json::from_str::<T>(text).expect_err(name).to_string();
            assert!(why.contains(word), "{name}: {why}");
        }
    }

    /// What the schema says and no sample shows.
    #[test]
    fn plugs_that_are_out() {
        let read = |out: &str| {
            let text = format!(r#"{{"project":{{}},"phase":"paused","time_ns":5,"speed":1,"real_speed":0,"links":{{}},"outputs":{{}},"unplugged":{out}}}"#);
            serde_json::from_str::<State>(&text).map(|state| state.unplugged.len()).map_err(|why| why.to_string())
        };
        assert_eq!(read(r#"["b.x","a.x"]"#), Ok(2));
        for wrong in ["[]", r#"["a.x","a.x"]"#] {
            assert!(read(wrong).is_err_and(|why| why.contains("`unplugged`")), "{wrong}");
        }
    }

    #[test]
    fn the_good_samples() {
        good::<CallLine>("call/good");
        good::<Answer>("answer/good");
        good::<EventLine>("event/good");
    }

    #[test]
    fn the_bad_samples() {
        let days = "104 days";
        bad::<CallLine>(
            "call/bad",
            &[
                ("no-id", "missing field `id`"),
                ("pause-with-a-field", "unknown field `now`"),
                ("speed-in-words", "0.0001 to 1000"),
                ("speed-zero", "0.0001 to 1000"),
                ("start-longer-than-104-days", days),
                ("start-with-scenario-and-duration", "either `scenario` or"),
                ("start-without-an-end", "either `scenario` or"),
                ("step-in-both-ways", "expected value"),
                ("unknown-call", "unknown variant `dance`"),
            ],
        );
        bad::<Answer>(
            "answer/bad",
            &[
                ("error-without-text", "missing field `text`"),
                ("ok-and-error", "unknown variant `a`"),
                ("ok-without-id", "needs an id"),
                ("project-as-one-fingerprint", "expected a map"),
                ("watched-with-a-part-record", "unknown variant `part`"),
            ],
        );
        bad::<EventLine>(
            "event/bad",
            &[
                ("crash-without-its-kind", "exactly when the part crashed"),
                ("state-longer-than-104-days", days),
                ("state-passed-with-a-reason", "only with the verdict"),
                ("state-reason-without-a-verdict", "only with the verdict"),
                ("traffic-without-skipped", "missing field `skipped`"),
                ("unknown-event", "unknown variant `party`"),
                ("unknown-phase", "unknown variant `asleep`"),
            ],
        );
    }

    /// The sample for this has a code that no engine gives, so it is refused for that already.
    #[test]
    fn an_answer_is_one_thing() {
        let why = |text: &str| serde_json::from_str::<Answer>(text).unwrap_err().to_string();
        let error = r#""error":{"code":"version","text":"t"}"#;
        assert!(why(&format!(r#"{{"id":1,"ok":{{}},{error}}}"#)).contains("either `ok` or `error`"));
        assert!(why(r#"{"id":1}"#).contains("either `ok` or `error`"));
        assert!(serde_json::from_str::<Answer>(&format!(r#"{{"id":1,{error}}}"#)).is_ok());
    }

    #[test]
    fn a_line_that_is_no_call_is_answered_with_its_id() {
        let id = |line: &str| match read_call(line.as_bytes()) {
            Err(Answer::Error(id, fault)) if fault.code == Code::NotReadable => id.map(Count::get),
            other => panic!("{line}: {other:?}"),
        };
        for line in ["", " ", "x", "[]", "7", "null", "{\"id\":-1,\"call\":{\"pause\":{}}}", "{\"id\":1.5}", "{\"id\":9007199254740993,\"call\":{\"pause\":{}}}", "{\"id\":7"] {
            assert_eq!(id(line), None, "{line}");
        }
        for line in ["{\"id\":7}", "{\"id\":7,\"call\":{\"dance\":{}}}", "{\"id\":7,\"call\":{\"pause\":{},\"stop\":{}}}", "{\"id\":7,\"call\":{\"step\":{\"instant\":false}}}"] {
            assert_eq!(id(line), Some(7), "{line}");
        }
        assert_eq!(id(&format!("{{\"id\":7,\"call\":{{\"start\":{{\"scenario\":\"a\",\"paused\":true,\"speed\":1e{}}}}}}}", "9".repeat(400))), Some(7));
        assert!(read_call(&[b'"', 0xff, b'"']).is_err());
        assert!(read_call(b"{\"id\":7,\"call\":{\"pause\":{}}}\r").is_ok());
        // A stranger's name does not come back at full length
        let long = read_call(format!("{{\"id\":7,\"call\":{{\"{}\":{{}}}}}}", "a".repeat(100_000)).as_bytes()).unwrap_err();
        assert!(write_line(&long).unwrap().len() < 1000);
    }

    #[test]
    fn speeds() {
        for (text, speed) in [("max", Some(Speed::Max)), ("1", Some(Speed::REAL_TIME)), ("0.0001", Speed::times(0.0001).ok()), ("1000", Speed::times(1000.0).ok())] {
            assert_eq!(text.parse().ok(), speed);
            assert_eq!(speed.unwrap().to_string(), text);
        }
        for bad in ["", "0", "-1", "1001", "0.00009", "nan", "inf", "Max", "+1", " 1", "1x", "1e400"] {
            assert_eq!(bad.parse::<Speed>(), Err(BadSpeed), "{bad}");
        }
    }
}
