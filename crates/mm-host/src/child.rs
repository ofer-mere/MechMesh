//! Parts in processes of their own.

use crate::inside::{Outputs, checked, engine_said_too_much, listed};
use crate::process::{Fence, Lost, Running, TO_END, end_by, environment, helper, joined, spawn};
use crate::trust::Permit;
use crate::wire::{self, WireError};
use mm_contract::{CrashKind, FromPart, Host, Numbered, PartId, Refuse, Reply, ReplyKind, ToPart};
use mm_types::Count;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

/// How long a part may think, in real time. After that it counts as "gave no answer", and the run stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// For the answer to `start`. The program itself has to start in this time too.
    pub start: Duration,
    /// For the answer to `advance`: `freeze_limit` of the project.
    pub turn: Duration,
    /// For the answer to `stop`. What comes back there changes nothing any more.
    pub stop: Duration,
}

impl Default for Limits {
    /// 60, 30 and 5 seconds. All three are choices.
    fn default() -> Limits {
        Limits { start: Duration::from_secs(60), turn: Duration::from_secs(30), stop: Duration::from_secs(5) }
    }
}

/// What a child process runs. There is no way to name any other program.
#[derive(Clone, Debug)]
pub struct Program(Kind);

#[derive(Clone, Debug)]
enum Kind {
    BuiltIn(String),
    /// `helper`: our own file that runs the file of the part.
    Python {
        permit: Permit,
        helper: PathBuf,
    },
}

impl Program {
    /// A behaviour that is compiled into this program: it starts itself again as `<itself> part-host <behaviour>`, and that
    /// command must call [`serve`](crate::serve).
    pub fn built_in(behaviour: impl Into<String>) -> Program {
        Program(Kind::BuiltIn(behaviour.into()))
    }

    /// A file of a library, started by its launch line. The file, its folder and the interpreter come from the permit alone.
    ///
    /// The program that runs the file is `run_part.py` in the folder `python/` that came with this program. Nobody can name another one.
    pub fn python(permit: Permit) -> Result<Program, String> {
        Ok(Program(Kind::Python { permit, helper: helper("run_part.py")? }))
    }

    /// A list of words, never a line for a shell.
    fn command(&self) -> Result<Command, String> {
        match &self.0 {
            Kind::BuiltIn(behaviour) => {
                let mut command = Command::new(std::env::current_exe().map_err(|e| format!("MechMesh does not find its own program: {e}"))?);
                command.arg("part-host").arg(behaviour);
                Ok(command)
            }
            Kind::Python { permit, helper } => {
                permit.still_true()?;
                let mut command = Command::new(permit.interpreter());
                command.arg(helper).arg(permit.launch().file());
                Ok(command)
            }
        }
    }
}

/// The version of Python behind a permit, `3.12.3`, for the report. It starts the interpreter, and nothing of the project.
pub fn python_version(permit: &Permit) -> Result<String, String> {
    permit.still_true()?;
    let failed = |why: String| format!("{} does not tell its version: {why}", permit.interpreter().display());
    let mut command = Command::new(permit.interpreter());
    // -I and -S: nothing of the current folder, the environment or installed packages is loaded
    command.args(["-I", "-S", "-c", "import platform; print(platform.python_version())"]).env_clear().envs(environment());
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| failed(e.to_string()))?;
    let status = end_by(&mut child, Instant::now() + Duration::from_secs(10));
    let (told, said) = channel();
    if let Some(out) = child.stdout.take().filter(|_| status.is_some_and(|s| s.success())) {
        // An interpreter that is a script can leave a program behind that holds the output open. So one line is read, and not to the end
        let read = move || {
            let mut said = String::new();
            let _ = told.send(BufReader::new(out.take(100)).read_line(&mut said).map(|_| said));
        };
        spawn("reads the version of Python", read).map_err(|e| failed(e.to_string()))?;
    }
    let said = said.recv_timeout(Duration::from_secs(2)).unwrap_or_else(|_| Ok(String::new())).map_err(|e| failed(e.to_string()))?;
    if said.trim().is_empty() { Err(failed("no answer".into())) } else { Ok(said.trim().into()) }
}

/// Runs each part in a child process of its own. All parts of one batch compute at the same time.
///
/// - A child starts with its part's `start`, from a list of words, in an empty folder made for this run, with the environment of the table
///   at `environment` in `process.rs`, and on Unix in a process group of its own, so that Ctrl-C reaches the engine and not the parts.
/// - **All children start from one thread that lives as long as this host.** Linux's parent-death signal follows the thread.
/// - **A second `start` begins a new life:** whatever still runs for the part is ended first, with everything that it has started, and then the
///   same program starts again, in a new process and a new empty folder. The trust mark must still be there.
/// - A part that crashed, broke the contract, refused, was stopped or gave no answer is ended at once. Dropping the host ends all others.
/// - **With a part ends everything that it has started,** unless that has left the part's process group on purpose. See `group.rs`.
///
/// If the engine's process is killed, a second small program notices it and ends the groups of all parts. The parts themselves
/// notice it too: the Python helper by the parent-death signal, and [`serve`](crate::serve) by watching its parent.
/// That program removes the folder of the run too. On systems without it, the folder stays behind then.
pub struct ChildHost {
    running: BTreeMap<PartId, Running<FromPart>>,
    fence: Fence,
    /// With how often each was started.
    programs: BTreeMap<PartId, (Program, u64)>,
    limits: Limits,
    outputs: Outputs,
}

impl ChildHost {
    /// `above` is a folder that exists, for example that for temporary files. The folder of the run is made in it.
    pub fn new(programs: impl IntoIterator<Item = (PartId, Program)>, limits: Limits, above: &Path) -> Result<ChildHost, String> {
        let programs = programs.into_iter().map(|(part, program)| (part, (program, 0))).collect();
        Ok(ChildHost { running: BTreeMap::new(), fence: Fence::new(above)?, programs, limits, outputs: Outputs::new() })
    }

    /// From now on these parts put out only what is listed here.
    pub fn with_outputs(mut self, outputs: Outputs) -> ChildHost {
        self.outputs = outputs;
        self
    }

    /// The folder that was made for this run. It goes with the host. A program that ends while the host still waits for a part removes it itself.
    pub fn folder(&self) -> &Path {
        self.fence.folder()
    }

    fn start(&mut self, part: PartId) -> Result<(), String> {
        let (program, starts) = self.programs.get_mut(&part).ok_or("it has no program")?;
        // A new folder for each life: something that has left the group of the old one could still write into that one
        let folder = |n: u64| if n == 0 { part.0.to_string() } else { format!("{}-{n}", part.0) };
        if *starts > 0 {
            let _ = std::fs::remove_dir_all(self.fence.folder().join(folder(*starts - 1)));
        }
        let name = folder(*starts);
        *starts += 1;
        let running = self.fence.start(program.command()?, &name, wire::LONGEST)?;
        self.running.insert(part, running);
        Ok(())
    }

    /// Hands a message over and says until when its answer must be there. An error is the reply.
    fn send(&mut self, message: &ToPart) -> Result<Instant, Box<ReplyKind>> {
        let part = message.part();
        let limit = match message {
            ToPart::Start(_) => self.limits.start,
            ToPart::Advance(_) => self.limits.turn,
            ToPart::Stop(_) => self.limits.stop,
        };
        let turn = self.running.get(&part).map_or(Count::ZERO, Running::turn);
        let bytes = wire::encode(&Numbered::new(turn, message)).map_err(|e| {
            self.end(part, Duration::ZERO);
            if let WireError::TooLong(length) = e { engine_said_too_much(message, length) } else { ReplyKind::NoAnswer { text: e.to_string() } }
        })?;
        if matches!(message, ToPart::Start(_)) {
            self.start(part).map_err(|why| ReplyKind::Refuse(Refuse::new(part, why)))?;
        }
        let Some(running) = self.running.get_mut(&part) else {
            return Err(Box::new(ReplyKind::Crashed { kind: CrashKind::Ended, text: "this part is not running".into() }));
        };
        running.send(bytes).map_err(|lost| self.lost(part, lost))?;
        Ok(Instant::now() + limit)
    }

    fn receive(&mut self, message: &ToPart, by: Instant) -> ReplyKind {
        let part = message.part();
        let Some(running) = self.running.get_mut(&part) else {
            return ReplyKind::Crashed { kind: CrashKind::Ended, text: "this part is not running".into() };
        };
        let answer = match running.answer(by) {
            Ok(answer) => answer,
            Err(Some(lost)) => return self.lost(part, lost),
            Err(None) => return ReplyKind::NoAnswer { text: self.end(part, Duration::ZERO).1 },
        };
        match listed(&self.outputs, part, checked(message, answer)) {
            ReplyKind::Crashed { kind, text } => self.crashed(part, kind, text),
            reply @ ReplyKind::Stopped => {
                running.close(); // it ends by itself now. `exchange` collects all that have stopped together
                reply
            }
            reply => {
                if !matches!(&reply, ReplyKind::Done(done) if done.error().is_none()) {
                    self.end(part, Duration::ZERO);
                }
                reply
            }
        }
    }

    fn lost(&mut self, part: PartId, lost: Lost) -> ReplyKind {
        match lost {
            Lost::BrokeContract(why) => self.crashed(part, CrashKind::BrokeContract, why),
            Lost::Ended(why) => {
                // Its output is closed. A moment later its status is known
                let (status, errors) = self.end(part, TO_END);
                let status = status.map(|s| s.to_string()).unwrap_or_default();
                ReplyKind::Crashed { kind: CrashKind::Ended, text: joined(&format!("the program of this part ended{why} ({status})"), &errors) }
            }
        }
    }

    fn crashed(&mut self, part: PartId, kind: CrashKind, why: String) -> ReplyKind {
        let errors = self.end(part, Duration::ZERO).1;
        ReplyKind::Crashed { kind, text: joined(&why, &errors) }
    }

    fn end(&mut self, part: PartId, wait: Duration) -> (Option<ExitStatus>, String) {
        self.end_all(&[part], wait).pop().unwrap_or_default()
    }

    /// Ends those of these parts that run, together.
    fn end_all(&mut self, parts: &[PartId], wait: Duration) -> Vec<(Option<ExitStatus>, String)> {
        let ending = parts.iter().filter_map(|part| self.running.remove(part)).collect();
        self.fence.end(ending, wait)
    }
}

impl Host for ChildHost {
    fn exchange(&mut self, batch: Vec<ToPart>) -> Vec<Reply> {
        // What still runs for a part that starts again is ended first: its new life must not meet the old one
        let again: Vec<PartId> = batch.iter().filter(|m| matches!(m, ToPart::Start(_))).map(ToPart::part).collect();
        self.end_all(&again, Duration::ZERO);
        let sent: Vec<_> = batch.into_iter().map(|m| (self.send(&m), m)).collect();
        let reply = |(sent, message): (Result<Instant, Box<ReplyKind>>, ToPart)| Reply::new(message.part(), sent.map_or_else(|gone| *gone, |by| self.receive(&message, by)));
        let replies: Vec<Reply> = sent.into_iter().map(reply).collect();
        let stopped: Vec<PartId> = replies.iter().filter(|r| r.what == ReplyKind::Stopped).map(|r| r.part).collect();
        self.end_all(&stopped, TO_END);
        replies
    }
}

impl Drop for ChildHost {
    fn drop(&mut self) {
        let all: Vec<PartId> = self.running.keys().copied().collect();
        self.end_all(&all, TO_END);
    }
}
