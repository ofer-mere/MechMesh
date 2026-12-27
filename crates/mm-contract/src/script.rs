//! The messages between the engine's side and a script: a program of the project that asks for events while the run goes on.
//!
//! They travel in the same way as the messages of a part, each in a [`Numbered`](crate::Numbered) envelope, and one message gets exactly one
//! answer. A script is no part: it has no ports, it sees only what a test sees, and nothing that it does takes effect before the reaction time of the
//! project has passed: see [`ScriptStart::script_reaction`].

use crate::{CONTRACT, CrashKind, Value, strict};
use mm_types::Time;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One event in the very words of the project file, each with the text that would stand there: `cut` = `can`, `for` = `2s`, `to` = `5%`. A switch is
/// `true` or `false`, a number is its digits. The call `act` of the control interface has the same form.
///
/// The checker turns it into an [`Asked`](crate::Asked), with the same function that it uses for a scenario, so there is one place that knows the
/// names and the units.
///
/// A script may add `at`: the exact moment. In [`Asked::written`](crate::Asked::written) there is never an `at`.
pub type WrittenEvent = BTreeMap<String, String>;

/// Engine's side to script.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToScript {
    /// The first message, before the first instant.
    Start(ScriptStart),
    /// An instant is over, and something happened that the script waits for.
    Look(ScriptLook),
    /// Directly after an answer: some of its events were refused. The others are taken. The helper raises an error in the script with the sentence.
    Refused(ScriptRefused),
    /// The run is over.
    End(ScriptEnd),
}

/// Script to engine's side.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FromScript {
    /// The answer to everything but `end`.
    Done(ScriptDone),
    /// The script has crashed. That makes the run fail.
    Failed(ScriptError),
    /// The answer to `end`.
    Ended,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ScriptStart {
    /// [`CONTRACT`].
    pub contract: u32,
    /// The name of the scenario.
    pub scenario: String,
    /// The last moment of the run.
    #[serde(rename = "end_ns")]
    pub end: Time,
    /// [`System::script_reaction`](crate::System::script_reaction). Here it is always written: a script has no other place to read it.
    #[serde(rename = "script_reaction_ns", deserialize_with = "strict::above_zero")]
    pub script_reaction: Time,
}

impl ScriptStart {
    pub fn new(scenario: impl Into<String>, end: Time, script_reaction: Time) -> ScriptStart {
        ScriptStart { contract: CONTRACT, scenario: scenario.into(), end, script_reaction }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ScriptLook {
    /// The instant that is over.
    #[serde(rename = "time_ns")]
    pub time: Time,
    /// The values at its end that have changed since the script saw them last, by the names in [`ScriptDone::watch`].
    #[serde(deserialize_with = "strict::map")]
    pub values: BTreeMap<String, Value>,
}

impl ScriptLook {
    pub fn new(time: Time, values: BTreeMap<String, Value>) -> ScriptLook {
        ScriptLook { time, values }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ScriptRefused {
    #[serde(rename = "time_ns")]
    pub time: Time,
    /// At least one.
    pub refused: Vec<RefusedEvent>,
}

impl ScriptRefused {
    pub fn new(time: Time, refused: Vec<RefusedEvent>) -> ScriptRefused {
        ScriptRefused { time, refused }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct RefusedEvent {
    /// Its position in [`ScriptDone::events`], from 0.
    pub event: u32,
    /// The sentence for the user.
    pub why: String,
}

impl RefusedEvent {
    pub fn new(event: u32, why: impl Into<String>) -> RefusedEvent {
        RefusedEvent { event, why: why.into() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ScriptEnd {
    #[serde(rename = "time_ns")]
    pub time: Time,
}

impl ScriptEnd {
    pub fn new(time: Time) -> ScriptEnd {
        ScriptEnd { time }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ScriptDone {
    /// Everything that the script wants to be told about from now on, in the words of a test: `left.position`, `can.sent`. A name that does not
    /// exist fails the script with a sentence.
    pub watch: Vec<String>,
    /// It wants to look after this moment too, also if nothing changed. Later than now.
    #[serde(rename = "wake_ns", default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub wake: Option<Time>,
    /// In the order in which the script asked. Without `at` they take effect [`ScriptStart::script_reaction`] after the instant of which it was
    /// told; an `at` that is earlier than that is refused. What it asks for in the answer to `start` can take effect from 0 on: it has
    /// seen nothing yet. At most 1,000.
    pub events: Vec<WrittenEvent>,
    /// What it printed.
    pub text: Vec<String>,
}

impl ScriptDone {
    /// It asks for nothing.
    pub fn new(watch: Vec<String>) -> ScriptDone {
        ScriptDone { watch, wake: None, events: vec![], text: vec![] }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ScriptError {
    pub kind: CrashKind,
    /// The full text. It goes to the report.
    pub text: String,
}

impl ScriptError {
    pub fn new(kind: CrashKind, text: impl Into<String>) -> ScriptError {
        ScriptError { kind, text: text.into() }
    }
}
