//! A script of the project: a program that asks for events, or that judges a recording.
//!
//! **The same fence as for a part:** only with a [`Permit`], in a cleaned environment, in a process group of its own that ends with the run, and
//! with limits in real time and in bytes. What a message means is not the business of this crate.
//!
//! Our Python helper runs the file of the project, as it does for a part. It is started in an empty folder as
//!
//! | For | Words after the interpreter | It answers |
//! |---|---|---|
//! | [`Script`] | `run_script.py <the script>` | Each [`ToScript`] with a [`FromScript`], both in a [`Numbered`] envelope, counted from 0 |
//! | [`judge`] | `run_check.py <the script> <the recording>`, both complete paths | Once, with the number 0, in the same envelope: `"passed"`, `{"failed": "<the text of the assertion>"}` or `{"invalid": "<the full text of the error>"}` |
//!
//! Each message has the form of `wire.rs`: 4 bytes of length and JSON. So whatever a script prints must not go to standard output, as at a part.

use crate::process::{Fence, Lost, Running, TO_END, helper, joined};
use crate::wire;
use crate::{Limits, Permit};
use mm_contract::{CrashKind, FromScript, Numbered, RefusedEvent, ScriptDone, ScriptEnd, ScriptLook, ScriptRefused, ScriptStart, ToScript};
use mm_types::Time;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

/// The most events in one answer.
pub const EVENTS_IN_ONE_ANSWER: usize = 1000;

/// The most events that a script may ask for in a run. The session counts them.
pub const EVENTS_IN_A_RUN: usize = 100_000;

/// The longest answer in bytes.
pub const LONGEST_ANSWER: usize = 1 << 20;

/// A program of the project in its fence: the one of a [`Script`] or of [`judge`].
struct Fenced<A: DeserializeOwned + Send + 'static> {
    /// None: it has ended, or was ended.
    running: Option<Running<A>>,
    fence: Fence,
}

impl<A: DeserializeOwned + Send + 'static> Fenced<A> {
    /// The error is a sentence.
    fn start(permit: &Permit, above: &Path, ours: &str, more: &[&OsStr]) -> Result<Fenced<A>, String> {
        let helper = helper(ours)?;
        permit.still_true()?;
        let mut command = Command::new(permit.interpreter());
        command.arg(helper).arg(permit.launch().file()).args(more);
        let mut fence = Fence::new(above)?;
        let running = fence.start(command, "script", LONGEST_ANSWER)?;
        Ok(Fenced { running: Some(running), fence })
    }

    /// Ends it with everything that it has started. Gives the end of its standard error, with its status if it ended by itself.
    fn end(&mut self, wait: Duration) -> (String, String) {
        let (status, errors) = self.fence.end(self.running.take().into_iter().collect(), wait).pop().unwrap_or_default();
        (status.map(|s| s.to_string()).unwrap_or_default(), errors)
    }

    /// It said something wrong, or nothing at all, and is ended.
    fn failed(&mut self, why: Option<Lost>) -> ScriptFailure {
        let (kind, why) = match why {
            None => return ScriptFailure::NoAnswer { text: self.end(Duration::ZERO).1 },
            Some(Lost::BrokeContract(why)) => (CrashKind::BrokeContract, joined(&why, &self.end(Duration::ZERO).1)),
            Some(Lost::Ended(why)) => {
                // Its output is closed. A moment later its status is known
                let (status, errors) = self.end(TO_END);
                (CrashKind::Ended, joined(&format!("the program of this script ended{why} ({status})"), &errors))
            }
        };
        ScriptFailure::Crashed { kind, text: why }
    }
}

impl<A: DeserializeOwned + Send + 'static> Drop for Fenced<A> {
    fn drop(&mut self) {
        self.end(Duration::ZERO);
    }
}

/// A program that asks for events while the run goes on. It is a process of its own for the whole run.
///
/// What the script asks for takes effect after [`ScriptStart::script_reaction`], in simulated time. How long the program really takes changes
/// nothing: every call waits for the answer, at most as long as [`Limits`] allows: `start` for the first, `turn` for the others, and `stop` for
/// the last. An error ends the script, with everything that it has started: nothing more may be called but [`Script::end`], and the run fails.
///
/// The order of the calls: [`start`](Script::start) before the first instant; after an instant that the script waits for [`look`](Script::look);
/// directly after an answer with events that were refused [`refused`](Script::refused), whose answer can again hold events;
/// [`end`](Script::end) once. A script that is dropped without it is ended at once.
pub struct Script {
    program: Fenced<FromScript>,
    limits: Limits,
}

/// Why a script cannot go on. All of these make the run fail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptFailure {
    /// With the full text for the report.
    Crashed { kind: CrashKind, text: String },
    /// Nothing came within the limit. With the end of what it wrote to standard error.
    NoAnswer { text: String },
}

impl Script {
    /// Starts the program and sends it the first message. `above`: as in [`ChildHost::new`](crate::ChildHost::new).
    pub fn start(permit: &Permit, limits: Limits, above: &Path, start: ScriptStart) -> Result<(Script, ScriptDone), ScriptFailure> {
        let program = Fenced::start(permit, above, "run_script.py", &[]).map_err(|text| ScriptFailure::Crashed { kind: CrashKind::Ended, text })?;
        let mut script = Script { program, limits };
        let done = script.ask(&ToScript::Start(start), None, limits.start)?;
        Ok((script, done))
    }

    pub fn look(&mut self, look: ScriptLook) -> Result<ScriptDone, ScriptFailure> {
        let time = look.time;
        self.ask(&ToScript::Look(look), Some(time), self.limits.turn)
    }

    pub fn refused(&mut self, time: Time, refused: Vec<RefusedEvent>) -> Result<ScriptDone, ScriptFailure> {
        self.ask(&ToScript::Refused(ScriptRefused::new(time, refused)), Some(time), self.limits.turn)
    }

    /// The run is over. It waits a moment for the program to end, then ends it with everything that it started. Nothing that goes wrong here
    /// changes the run.
    pub fn end(mut self, time: Time) {
        let answered = self.say(&ToScript::End(ScriptEnd::new(time)), self.limits.stop).is_ok();
        self.program.end(if answered { TO_END } else { Duration::ZERO });
    }

    fn say(&mut self, message: &ToScript, limit: Duration) -> Result<FromScript, ScriptFailure> {
        let Some(running) = &mut self.program.running else {
            return Err(ScriptFailure::Crashed { kind: CrashKind::Ended, text: "this script is not running".into() });
        };
        let why = match wire::encode(&Numbered::new(running.turn(), message)) {
            // Our own message. The script has done nothing wrong, and it cannot go on all the same
            Err(e) => {
                self.program.end(Duration::ZERO);
                return Err(ScriptFailure::NoAnswer { text: format!("MechMesh's message to this script was not sent: {e}") });
            }
            Ok(bytes) => match running.send(bytes) {
                Err(lost) => Some(lost),
                Ok(()) => match running.answer(Instant::now() + limit) {
                    Ok(answer) => return Ok(answer),
                    Err(why) => why,
                },
            },
        };
        Err(self.program.failed(why))
    }

    /// `now`: the instant that the script is told about. Before the first one there is none.
    fn ask(&mut self, message: &ToScript, now: Option<Time>, limit: Duration) -> Result<ScriptDone, ScriptFailure> {
        let why = match self.say(message, limit)? {
            FromScript::Done(done) if done.events.len() > EVENTS_IN_ONE_ANSWER => {
                format!("it asked for {} events in one answer, and at most {EVENTS_IN_ONE_ANSWER} are allowed", done.events.len())
            }
            FromScript::Done(done) => match done.wake.filter(|wake| now.is_some_and(|now| *wake <= now)) {
                Some(wake) => format!("it wants to look at {} ns, and that is over", wake.ns()),
                None => return Ok(done),
            },
            FromScript::Failed(error) => {
                self.program.end(Duration::ZERO);
                return Err(ScriptFailure::Crashed { kind: error.kind, text: error.text });
            }
            FromScript::Ended => "it said that it has ended, and nobody asked it to".into(),
        };
        Err(self.program.failed(Some(Lost::BrokeContract(why))))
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

/// The one answer of `run_check.py`.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Verdict {
    Passed,
    Failed(String),
    Invalid(String),
}

/// Runs a program of the project once over a finished recording, which it can only read. **It knows what the recording holds:** the outputs of the
/// parts, what went over each link, and the counters of the `end` record. An output of a link (`load`, `up`) is not in it: a test of the project
/// file looks at that during the run. `limits` is the time for the whole program: that for a start and for one turn together.
///
/// **It passes only if our helper says so,** and not if the program ends with 0: a script that leaves early has judged nothing. "Only read" is
/// what the helper offers. The program has the rights of the user, as every program that the user said yes to.
pub fn judge(permit: &Permit, limits: Limits, above: &Path, recording: &Path) -> Judged {
    let by = Instant::now() + limits.start + limits.turn;
    let recording = match recording.canonicalize() {
        Ok(recording) => recording,
        Err(e) => return Judged::Invalid(format!("there is no recording {}: {e}", recording.display())),
    };
    let mut program = match Fenced::<Verdict>::start(permit, above, "run_check.py", &[recording.as_os_str()]) {
        Ok(program) => program,
        Err(why) => return Judged::Invalid(why),
    };
    let answer = program.running.as_mut().map(|running| {
        running.close(); // it is asked nothing
        running.answer(by)
    });
    match answer {
        Some(Ok(verdict)) => {
            program.end(TO_END);
            match verdict {
                Verdict::Passed => Judged::Passed,
                Verdict::Failed(why) => Judged::Failed(why),
                Verdict::Invalid(why) => Judged::Invalid(why),
            }
        }
        Some(Err(why)) => Judged::Invalid(match program.failed(why) {
            ScriptFailure::Crashed { text, .. } => text,
            ScriptFailure::NoAnswer { text } => joined(&format!("it did not end within {} s", (limits.start + limits.turn).as_secs_f32()), &text),
        }),
        None => Judged::Invalid("this script is not running".into()),
    }
}
