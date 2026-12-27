//! Parts in processes of their own.

use crate::group::Guard;
use crate::inside::{Outputs, PARENT, checked, engine_said_too_much, listed};
use crate::trust::Permit;
use crate::wire::{self, WireError};
use mm_contract::{CrashKind, FromPart, Host, Numbered, PartId, Refuse, Reply, ReplyKind, ToPart};
use mm_types::Count;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError, channel, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// How much of a part's standard error is kept: the last 64 KiB. The number is a choice.
const KEPT_ERRORS: usize = 64 * 1024;
/// How long a part that was asked to end, or whose connection is closed, may take before it is ended. A choice.
const TO_END: Duration = Duration::from_secs(1);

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
    Python { permit: Permit, helper: PathBuf },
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
        Ok(Program(Kind::Python { permit, helper: helper()? }))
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
                command.arg(helper.join(RUN_PART)).arg(permit.launch().file());
                Ok(command)
            }
        }
    }
}

const RUN_PART: &str = "run_part.py";

/// The folder with [`RUN_PART`]: `python/` beside this program's own file. A program built for development also takes the one of its
/// repository. Never the current folder, never a variable of the environment, never a folder of a project.
fn helper() -> Result<PathBuf, String> {
    let program = std::env::current_exe().and_then(|p| p.canonicalize()).map_err(|e| format!("MechMesh does not find its own program: {e}"))?;
    let beside = program.parent().unwrap_or(Path::new("/")).join("python");
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../python");
    let mut places = vec![beside.clone()];
    if cfg!(debug_assertions) {
        places.push(repository);
    }
    let found = places.iter().find(|folder| folder.join(RUN_PART).is_file()).and_then(|folder| folder.canonicalize().ok());
    found.ok_or_else(|| format!("the Python helper of MechMesh is missing: there is no {}", beside.join(RUN_PART).display()))
}

/// The complete environment of a child:
///
/// | Variable | Value |
/// |---|---|
/// | `HOME` (on Windows `SystemRoot`) | As it is. Python finds packages there that the user installed |
/// | `PATH` | As it is, without relative and empty entries |
/// | `LC_ALL`, `TZ` | `C.UTF-8`, `UTC`: a part gives the same on every PC |
/// | `PYTHONHASHSEED` | `0`: the order of a set of texts changes from process to process otherwise |
/// | `PYTHONDONTWRITEBYTECODE` | `1`: the folder of the library stays as it is |
/// | `MECHMESH_PARENT` | The number of this process, so that the child can end with it |
///
/// Everything else is gone, also `PYTHONPATH`, `PYTHONSTARTUP`, `PYTHONHOME` and `LD_PRELOAD`.
fn environment() -> Vec<(&'static str, OsString)> {
    let keep = if cfg!(windows) { "SystemRoot" } else { "HOME" };
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(std::env::split_paths(&path).filter(|p| p.is_absolute())).unwrap_or_default();
    let mut all: Vec<_> = std::env::var_os(keep).map(|value| (keep, value)).into_iter().collect();
    all.extend([
        ("PATH", path),
        ("LC_ALL", "C.UTF-8".into()),
        ("TZ", "UTC".into()),
        ("PYTHONHASHSEED", "0".into()),
        ("PYTHONDONTWRITEBYTECODE", "1".into()),
        (PARENT, std::process::id().to_string().into()),
    ]);
    all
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

/// Waits for a process until this moment, then ends it. It is collected in every case, so no dead process stays in the
/// list of the system.
fn end_by(child: &mut Child, by: Instant) -> Option<ExitStatus> {
    while Instant::now() < by {
        match child.try_wait() {
            Ok(None) => thread::sleep(Duration::from_millis(2)),
            Ok(status) => return status,
            Err(_) => break,
        }
    }
    let _ = child.kill();
    child.wait().ok()
}

type Started = io::Result<Child>;

/// The one thread that starts all children of a host. It lives as long as the host.
///
/// **Why:** Linux sends the parent-death signal when the *thread* that started a child ends, not when its process does. A child that was
/// started from a short-lived thread would be killed in the middle of the run. With a thread of its own, the host may be made, used and
/// dropped in any thread.
struct Starter {
    jobs: Option<Sender<(Command, Sender<Started>)>>,
    thread: Option<JoinHandle<()>>,
}

impl Starter {
    fn new() -> io::Result<Starter> {
        let (jobs, orders) = channel::<(Command, Sender<Started>)>();
        let work = move || {
            for (mut command, answer) in orders {
                let _ = answer.send(command.spawn());
            }
        };
        let thread = thread::Builder::new().name("starts parts".into()).spawn(work)?;
        Ok(Starter { jobs: Some(jobs), thread: Some(thread) })
    }

    fn start(&self, command: Command) -> Started {
        let (answer, started) = channel();
        let gone = || io::Error::other("the thread that starts parts is gone");
        self.jobs.as_ref().and_then(|jobs| jobs.send((command, answer)).ok()).ok_or_else(gone)?;
        started.recv().map_err(|_| gone())?
    }
}

impl Drop for Starter {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Why no answer comes from a child any more.
enum Lost {
    /// Its standard output is closed, perhaps in the middle of a message.
    Ended(String),
    BrokeContract(String),
}

/// A child process with its three threads: one writes, one reads answers, one drains standard error. So neither a child that
/// reads nothing nor one that floods an output can block the engine.
///
/// The threads end by themselves when the pipes close. Nobody waits for them without a limit, because a process that the part started
/// itself can hold a pipe open.
struct Running {
    child: Child,
    to: Option<Sender<Vec<u8>>>,
    /// Holds one answer. A child that sends more than it was asked for waits, and takes no memory here.
    from: Receiver<Result<Numbered<FromPart>, Lost>>,
    errors: Arc<Mutex<Vec<u8>>>,
    errors_end: Receiver<()>,
    /// Messages that have no answer yet.
    open: usize,
    /// How many messages it has got: the number of the next one.
    turns: u64,
}

impl Running {
    fn new(mut child: Child) -> io::Result<Running> {
        let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (Some(mut stdin), Some(mut stdout), Some(stderr)) = pipes else { return Err(end_after(child, io::Error::other("a pipe is missing"))) };
        let (to, messages) = channel::<Vec<u8>>();
        let (answers, from) = sync_channel(1);
        let (errors_open, errors_end) = channel::<()>();
        let errors = Arc::new(Mutex::new(vec![]));
        let kept = errors.clone();
        let write = move || {
            for message in messages {
                if stdin.write_all(&message).is_err() {
                    break;
                }
            }
        };
        let threads = [
            spawn("writes to a part", write),
            spawn("reads from a part", move || read_answers(&mut stdout, &answers)),
            spawn("errors of a part", move || {
                keep_the_end(stderr, &kept);
                drop(errors_open);
            }),
        ];
        match threads.into_iter().find_map(Result::err) {
            Some(e) => Err(end_after(child, e)),
            None => Ok(Running { child, to: Some(to), from, errors, errors_end, open: 0, turns: 0 }),
        }
    }

    /// Collects the process, which has ended or was ended. Gives its status and the end of its standard error.
    fn collect(mut self) -> (Option<ExitStatus>, String) {
        let status = self.child.wait().ok();
        let _ = self.errors_end.recv_timeout(Duration::from_millis(500));
        let kept = self.errors.lock().unwrap_or_else(PoisonError::into_inner);
        (status, String::from_utf8_lossy(&kept).into_owned())
    }
}

fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
    thread::Builder::new().name(name.into()).spawn(work).map(|_| ())
}

fn end_after(mut child: Child, error: io::Error) -> io::Error {
    end_by(&mut child, Instant::now());
    error
}

fn read_answers(from: &mut impl Read, to: &SyncSender<Result<Numbered<FromPart>, Lost>>) {
    loop {
        let answer = match wire::read::<Numbered<FromPart>>(from) {
            Ok(Some(answer)) => Ok(answer),
            Ok(None) => Err(Lost::Ended("the program of this part ended".into())),
            Err(e @ (WireError::CutOff | WireError::Pipe(_))) => Err(Lost::Ended(format!("the program of this part ended: {e}"))),
            Err(e) => Err(Lost::BrokeContract(e.to_string())),
        };
        let last = answer.is_err();
        if to.send(answer).is_err() || last {
            return;
        }
    }
}

/// Reads to the end and keeps the last [`KEPT_ERRORS`] bytes.
fn keep_the_end(mut from: impl Read, kept: &Mutex<Vec<u8>>) {
    let mut piece = [0; 8192];
    loop {
        match from.read(&mut piece) {
            Ok(0) => return,
            Ok(n) => {
                let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
                kept.extend_from_slice(&piece[..n]);
                let too_many = kept.len().saturating_sub(KEPT_ERRORS);
                kept.drain(..too_many);
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

/// An empty folder that is made for one run and goes with it.
struct RunFolder(PathBuf);

impl RunFolder {
    fn new(above: &Path) -> Result<RunFolder, String> {
        let failed = |e: io::Error| format!("no folder for the run can be made in {}: {e}", above.display());
        let above = above.canonicalize().map_err(failed)?;
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut make = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
        for n in 0u32.. {
            let folder = above.join(format!("mechmesh-run-{}-{n}", std::process::id()));
            // It must be new: a folder that is there already may belong to somebody else
            match make.create(&folder) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(failed(e)),
                Ok(()) => return Ok(RunFolder(folder)),
            }
        }
        Err(failed(io::ErrorKind::AlreadyExists.into()))
    }

    /// The empty working folder of one part.
    fn of_part(&self, part: PartId) -> io::Result<PathBuf> {
        let folder = self.0.join(part.0.to_string());
        std::fs::create_dir(&folder)?;
        Ok(folder)
    }
}

impl Drop for RunFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs each part in a child process of its own. All parts of one batch compute at the same time.
///
/// - A child starts with its part's `start`, from a list of words, in an empty folder made for this run, with the environment of the table
///   at `environment` in this file, and on Unix in a process group of its own, so that Ctrl-C reaches the engine and not the parts.
/// - **All children start from one thread that lives as long as this host.** Linux's parent-death signal follows the thread.
/// - A part that crashed, broke the contract, refused, was stopped or gave no answer is ended at once. Dropping the host ends all others.
/// - **With a part ends everything that it has started,** unless that has left the part's process group on purpose. See `group.rs`.
///
/// If the engine's process is killed, a second small program notices it and ends the groups of all parts. The parts themselves
/// notice it too: the Python helper by the parent-death signal, and [`serve`](crate::serve) by watching its parent.
/// That program removes the folder of the run too. On systems without it, the folder stays behind then.
pub struct ChildHost {
    // The order of these fields matters: `drop` ends the children, then the guard and the thread that started them end, then the folder goes
    running: BTreeMap<PartId, Running>,
    guard: Guard,
    starter: Starter,
    programs: BTreeMap<PartId, Program>,
    limits: Limits,
    outputs: Outputs,
    folder: RunFolder,
}

impl ChildHost {
    /// `above` is a folder that exists, for example that for temporary files. The folder of the run is made in it.
    pub fn new(programs: impl IntoIterator<Item = (PartId, Program)>, limits: Limits, above: &Path) -> Result<ChildHost, String> {
        let starter = Starter::new().map_err(|e| format!("no thread can be started: {e}"))?;
        let folder = RunFolder::new(above)?;
        let guard = Guard::new(&folder.0).map_err(|e| format!("the program that ends parts cannot be started: {e}"))?;
        Ok(ChildHost { running: BTreeMap::new(), guard, starter, programs: programs.into_iter().collect(), limits, outputs: Outputs::new(), folder })
    }

    /// From now on these parts put out only what is listed here.
    pub fn with_outputs(mut self, outputs: Outputs) -> ChildHost {
        self.outputs = outputs;
        self
    }

    /// The folder that was made for this run. It goes with the host. A program that ends while the host still waits for a part removes it itself.
    pub fn folder(&self) -> &Path {
        &self.folder.0
    }

    /// Each part has one program, and it is used up by its `start`.
    fn start(&mut self, part: PartId) -> Result<(), String> {
        let program = self.programs.remove(&part).ok_or("it has been started before, or it has no program")?;
        let mut command = program.command()?;
        let failed = |e: io::Error| format!("its program cannot be started: {e}");
        command.current_dir(self.folder.of_part(part).map_err(failed)?);
        command.env_clear().envs(environment()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let child = self.starter.start(command).map_err(failed)?;
        self.guard.watch(&child);
        let running = Running::new(child).map_err(failed)?;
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
        let turn = number(self.running.get(&part).map_or(0, |running| running.turns));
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
        if running.open == 0 {
            // Nothing may wait here. An answer without a question would be taken for the next one
            match running.from.try_recv() {
                Err(TryRecvError::Empty) => {}
                Ok(Ok(_)) => return Err(Box::new(self.crashed(part, CrashKind::BrokeContract, "it sent more than one answer".into()))),
                Ok(Err(lost)) => return Err(Box::new(self.lost(part, lost))),
                Err(TryRecvError::Disconnected) => return Err(Box::new(self.lost(part, Lost::Ended("the program of this part ended".into())))),
            }
        }
        running.open += 1;
        running.turns += 1;
        // If the child is gone, the reader says so
        let _ = running.to.as_ref().map(|to| to.send(bytes));
        Ok(Instant::now() + limit)
    }

    fn receive(&mut self, message: &ToPart, by: Instant) -> ReplyKind {
        let part = message.part();
        let Some(running) = self.running.get_mut(&part) else {
            return ReplyKind::Crashed { kind: CrashKind::Ended, text: "this part is not running".into() };
        };
        running.open -= 1;
        let answer = match running.from.recv_timeout(by.saturating_duration_since(Instant::now())) {
            Ok(Ok(answer)) => answer,
            Ok(Err(lost)) => return self.lost(part, lost),
            Err(RecvTimeoutError::Disconnected) => return self.lost(part, Lost::Ended("the program of this part ended".into())),
            Err(RecvTimeoutError::Timeout) => return ReplyKind::NoAnswer { text: self.end(part, Duration::ZERO).1 },
        };
        let asked = number(running.turns - 1);
        if answer.turn != asked {
            let why = format!("it answered the message number {}, and the engine waits for the answer to number {}", answer.turn.get(), asked.get());
            return self.crashed(part, CrashKind::BrokeContract, why);
        }
        match listed(&self.outputs, part, checked(message, answer.message)) {
            ReplyKind::Crashed { kind, text } => self.crashed(part, kind, text),
            reply @ ReplyKind::Stopped => {
                running.to = None; // it ends by itself now. `exchange` collects all that have stopped together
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
                ReplyKind::Crashed { kind: CrashKind::Ended, text: joined(&format!("{why} ({status})"), &errors) }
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

    /// Ends these parts together, so that many take the time of one. The only place that waits for the end of a part.
    fn end_all(&mut self, parts: &[PartId], wait: Duration) -> Vec<(Option<ExitStatus>, String)> {
        let mut ending: Vec<Running> = parts.iter().filter_map(|part| self.running.remove(part)).collect();
        for running in &mut ending {
            running.to = None;
        }
        if !ending.is_empty() {
            let mut leaders: Vec<&mut Child> = ending.iter_mut().map(|r| &mut r.child).collect();
            self.guard.end(&mut leaders, Instant::now() + wait);
        }
        ending.into_iter().map(Running::collect).collect()
    }
}

/// The number of a message. No run has 2^53 of them.
fn number(turns: u64) -> Count {
    Count::new(turns).unwrap_or(Count::MAX)
}

fn joined(why: &str, errors: &str) -> String {
    if errors.is_empty() { why.into() } else { format!("{why}\n{errors}") }
}

impl Host for ChildHost {
    fn exchange(&mut self, batch: Vec<ToPart>) -> Vec<Reply> {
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
