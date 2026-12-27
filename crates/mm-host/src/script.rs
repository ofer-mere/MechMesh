//! A script of the project: a program that asks for events, or that judges a recording.
//!
//! **The same fence as for a part:** only with a [`Permit`], in a cleaned environment, in a process group of its own that ends with the run, and
//! with limits in real time and in bytes. What a message means is not the business of this crate.

// The signatures come first, the bodies later. This line goes away with the last `todo!`
#![allow(unused_variables, dead_code)]

use crate::{Limits, Permit};
use mm_contract::{CrashKind, RefusedEvent, ScriptDone, ScriptLook, ScriptStart};
use mm_types::Time;
use std::path::Path;

/// The most events in one answer.
pub const EVENTS_IN_ONE_ANSWER: usize = 1000;

/// The most events that a script may ask for in a run. The session counts them.
pub const EVENTS_IN_A_RUN: usize = 100_000;

/// The longest answer in bytes.
pub const LONGEST_ANSWER: usize = 1 << 20;

/// A program that asks for events while the run goes on. It is a process of its own for the whole run.
///
/// What the script asks for takes effect after [`ScriptStart::script_reaction`], in simulated time. How long the program really takes changes
/// nothing: every call waits for the answer, at most as long as [`Limits`] allows. An error ends the script: nothing more may be called but
/// [`Script::end`], and the run fails.
///
/// The order of the calls: [`start`](Script::start) before the first instant; after an instant that the script waits for [`look`](Script::look);
/// directly after an answer with events that were refused [`refused`](Script::refused), whose answer can again hold events;
/// [`end`](Script::end) once.
pub struct Script {
    /// The number of the next message: see [`Numbered`](mm_contract::Numbered).
    turns: u64,
}

/// Why a script cannot go on. All of these make the run fail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptFailure {
    /// With the full text for the report.
    Crashed { kind: CrashKind, text: String },
    /// Nothing came within the limit.
    NoAnswer { text: String },
}

impl Script {
    /// Starts the program and sends it the first message. `above`: as in [`ChildHost::new`](crate::ChildHost::new).
    pub fn start(permit: &Permit, limits: Limits, above: &Path, start: ScriptStart) -> Result<(Script, ScriptDone), ScriptFailure> {
        todo!("milestone 3, the package of the host")
    }

    pub fn look(&mut self, look: ScriptLook) -> Result<ScriptDone, ScriptFailure> {
        todo!("milestone 3, the package of the host")
    }

    pub fn refused(&mut self, time: Time, refused: Vec<RefusedEvent>) -> Result<ScriptDone, ScriptFailure> {
        todo!("milestone 3, the package of the host")
    }

    /// The run is over. It waits a moment for the program to end, then ends it with everything that it started. Nothing that goes wrong here
    /// changes the run.
    pub fn end(self, time: Time) {
        todo!("milestone 3, the package of the host")
    }
}

/// How a program that judges a recording ended.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Judged {
    Passed,
    /// With the text of the failed assertion.
    Failed(String),
    /// Any other end, or no end within the limit.
    Invalid(String),
}

/// Runs a program of the project once over a finished recording, which it can only read. **It knows what the recording holds:** the outputs of the
/// parts, what went over each link, and the counters of the `end` record. An output of a link (`load`, `up`) is not in it: a test of the project
/// file looks at that during the run. `limits` is the time for the whole program.
pub fn judge(permit: &Permit, limits: Limits, above: &Path, recording: &Path) -> Judged {
    todo!("milestone 3, the package of the host")
}
