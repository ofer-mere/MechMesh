//! Processes of a project: how one is started, spoken to and ended. Parts and scripts share all of it.

use crate::group::Guard;
use crate::inside::PARENT;
use crate::wire::{self, WireError};
use mm_contract::Numbered;
use mm_types::Count;
use serde::de::DeserializeOwned;
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError, channel, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// How much of a part's standard error is kept: the last 64 KiB. The number is a choice.
const KEPT_ERRORS: usize = 64 * 1024;
/// How long a part that was asked to end, or whose connection is closed, may take before it is ended. A choice.
pub(crate) const TO_END: Duration = Duration::from_secs(1);

/// This file of our Python helper, in the folder `python/` beside this program's own file. A program built for development also takes the one of its
/// repository. Never the current folder, never a variable of the environment, never a folder of a project.
pub(crate) fn helper(file: &str) -> Result<PathBuf, String> {
    let program = std::env::current_exe().and_then(|p| p.canonicalize()).map_err(|e| format!("MechMesh does not find its own program: {e}"))?;
    let beside = program.parent().unwrap_or(Path::new("/")).join("python");
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../python");
    let mut places = vec![beside.clone()];
    if cfg!(debug_assertions) {
        places.push(repository);
    }
    let found = places.iter().map(|folder| folder.join(file)).find(|path| path.is_file()).and_then(|path| path.canonicalize().ok());
    found.ok_or_else(|| format!("the Python helper of MechMesh is missing: there is no {}", beside.join(file).display()))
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
pub(crate) fn environment() -> Vec<(&'static str, OsString)> {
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

/// Waits for a process until this moment, then ends it. It is collected in every case, so no dead process stays in the
/// list of the system.
pub(crate) fn end_by(child: &mut Child, by: Instant) -> Option<ExitStatus> {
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

/// The one place that starts a program of a project, or a part of our own in a process: in an empty folder that is made for it, with the
/// environment of [`environment`], in a process group of its own. And the one place that ends it, with everything that it has started.
pub(crate) struct Fence {
    // The order of these fields matters: whoever has the fence ends the children first, then the guard and the thread that started them end, then
    // the folder goes
    guard: Guard,
    starter: Starter,
    folder: RunFolder,
}

impl Fence {
    /// `above` is a folder that exists. The folder of the run is made in it.
    pub(crate) fn new(above: &Path) -> Result<Fence, String> {
        let starter = Starter::new().map_err(|e| format!("no thread can be started: {e}"))?;
        let folder = RunFolder::new(above)?;
        let guard = Guard::new(&folder.0).map_err(|e| format!("the program that ends parts cannot be started: {e}"))?;
        Ok(Fence { guard, starter, folder })
    }

    pub(crate) fn folder(&self) -> &Path {
        &self.folder.0
    }

    /// Starts this program in a new folder with this name.
    pub(crate) fn start<A: DeserializeOwned + Send + 'static>(&mut self, mut command: Command, folder: &str, longest: usize) -> Result<Running<A>, String> {
        let failed = |e: io::Error| format!("its program cannot be started: {e}");
        let folder = self.folder.0.join(folder);
        std::fs::create_dir(&folder).map_err(failed)?;
        command.current_dir(folder).env_clear().envs(environment()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let child = self.starter.start(command).map_err(failed)?;
        self.guard.watch(&child);
        Running::new(child, longest).map_err(failed)
    }

    /// Ends these together, so that many take the time of one: they have so long to end by themselves. **The only place that waits for the end of
    /// a child.** Gives the status of each and the end of its standard error.
    pub(crate) fn end<A: DeserializeOwned + Send + 'static>(&mut self, mut ending: Vec<Running<A>>, wait: Duration) -> Vec<(Option<ExitStatus>, String)> {
        ending.iter_mut().for_each(Running::close);
        if !ending.is_empty() {
            let mut leaders: Vec<&mut Child> = ending.iter_mut().map(|r| &mut r.child).collect();
            self.guard.end(&mut leaders, Instant::now() + wait);
        }
        ending.into_iter().map(Running::collect).collect()
    }
}

type Started = io::Result<Child>;

/// The one thread that starts all children of a [`Fence`]. It lives as long as the fence.
///
/// **Why:** Linux sends the parent-death signal when the *thread* that started a child ends, not when its process does. A child that was
/// started from a short-lived thread would be killed in the middle of the run. With a thread of its own, the fence may be made, used and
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
pub(crate) enum Lost {
    /// Its standard output is closed, perhaps in the middle of a message. With what follows "its program ended": nothing, or a colon and more.
    Ended(String),
    BrokeContract(String),
}

/// A child process that answers messages with `A`, and its three threads: one writes, one reads answers, one drains standard error. So neither a child that
/// reads nothing nor one that floods an output can block the engine.
///
/// The threads end by themselves when the pipes close. Nobody waits for them without a limit, because a process that the part started
/// itself can hold a pipe open.
pub(crate) struct Running<A> {
    child: Child,
    to: Option<Sender<Vec<u8>>>,
    /// Holds one answer. A child that sends more than it was asked for waits, and takes no memory here.
    from: Receiver<Result<Numbered<A>, Lost>>,
    errors: Arc<Mutex<Vec<u8>>>,
    errors_end: Receiver<()>,
    /// Messages that have no answer yet.
    open: usize,
    /// How many messages it has got: the number of the next one.
    turns: u64,
}

impl<A: DeserializeOwned + Send + 'static> Running<A> {
    /// `longest`: the most bytes that one answer may have.
    fn new(mut child: Child, longest: usize) -> io::Result<Running<A>> {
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
            spawn("writes to a child", write),
            spawn("reads from a child", move || read_answers(&mut stdout, longest, &answers)),
            spawn("errors of a child", move || {
                keep_the_end(stderr, &kept);
                drop(errors_open);
            }),
        ];
        match threads.into_iter().find_map(Result::err) {
            Some(e) => Err(end_after(child, e)),
            None => Ok(Running { child, to: Some(to), from, errors, errors_end, open: 0, turns: 0 }),
        }
    }

    /// The number of the next message.
    pub(crate) fn turn(&self) -> Count {
        number(self.turns)
    }

    /// Hands a message over. Nothing may wait here before: an answer without a question would be taken for the next one.
    pub(crate) fn send(&mut self, message: Vec<u8>) -> Result<(), Lost> {
        if self.open == 0 {
            match self.from.try_recv() {
                Err(TryRecvError::Empty) => {}
                Ok(Ok(_)) => return Err(Lost::BrokeContract("it sent more than one answer".into())),
                Ok(Err(lost)) => return Err(lost),
                Err(TryRecvError::Disconnected) => return Err(Lost::Ended(String::new())),
            }
        }
        self.open += 1;
        self.turns += 1;
        // If the child is gone, the reader says so
        let _ = self.to.as_ref().map(|to| to.send(message));
        Ok(())
    }

    /// The answer to the last message. `Err(None)`: nothing came until this moment.
    pub(crate) fn answer(&mut self, by: Instant) -> Result<A, Option<Lost>> {
        self.open = self.open.saturating_sub(1);
        let answer = match self.from.recv_timeout(by.saturating_duration_since(Instant::now())) {
            Ok(Ok(answer)) => answer,
            Ok(Err(lost)) => return Err(Some(lost)),
            Err(RecvTimeoutError::Disconnected) => return Err(Some(Lost::Ended(String::new()))),
            Err(RecvTimeoutError::Timeout) => return Err(None),
        };
        let asked = number(self.turns.saturating_sub(1));
        if answer.turn != asked {
            let why = format!("it answered the message number {}, and the engine waits for the answer to number {}", answer.turn.get(), asked.get());
            return Err(Some(Lost::BrokeContract(why)));
        }
        Ok(answer.message)
    }

    /// It gets no more messages, and sees the end of its input.
    pub(crate) fn close(&mut self) {
        self.to = None;
    }

    /// Collects the process, which has ended or was ended. Gives its status and the end of its standard error.
    fn collect(mut self) -> (Option<ExitStatus>, String) {
        let status = self.child.wait().ok();
        let _ = self.errors_end.recv_timeout(Duration::from_millis(500));
        let kept = self.errors.lock().unwrap_or_else(PoisonError::into_inner);
        (status, String::from_utf8_lossy(&kept).into_owned())
    }
}

pub(crate) fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
    thread::Builder::new().name(name.into()).spawn(work).map(|_| ())
}

fn end_after(mut child: Child, error: io::Error) -> io::Error {
    end_by(&mut child, Instant::now());
    error
}

fn read_answers<A: DeserializeOwned>(from: &mut impl Read, longest: usize, to: &SyncSender<Result<Numbered<A>, Lost>>) {
    loop {
        let answer = match wire::read_up_to::<Numbered<A>>(from, longest) {
            Ok(Some(answer)) => Ok(answer),
            Ok(None) => Err(Lost::Ended(String::new())),
            Err(e @ (WireError::CutOff | WireError::Pipe(_))) => Err(Lost::Ended(format!(": {e}"))),
            Err(WireError::TooLong(length)) => Err(Lost::BrokeContract(wire::too_long(length, longest))),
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
}

impl Drop for RunFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The number of a message. No run has 2^53 of them.
fn number(turns: u64) -> Count {
    Count::new(turns).unwrap_or(Count::MAX)
}

pub(crate) fn joined(why: &str, errors: &str) -> String {
    if errors.is_empty() { why.into() } else { format!("{why}\n{errors}") }
}
