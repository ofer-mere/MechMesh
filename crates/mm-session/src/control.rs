//! The control interface: what a client says, and what it is told.
//!
//! ```text
//! reader ── calls ──> control ── what a run is asked ──> the run (it alone calls the engine)
//!    │                   │                                 │
//!    └────── answers ────┴──────> what waits (live) <──────┘ ──> writer
//! ```
//!
//! Nothing here waits for the client but the reader, and it waits only while 100 answers lie unread. The end of the input ends the run: it is stopped, with
//! a last line in its recording. The streams are given from outside, so a socket can take their place.

use crate::conduct::{Ask, Begin, Client, Rest, conduct};
use crate::lines::{
    Answer, CONTROL, Call, CallLine, Code, Fault, Files, HelloAnswer, Outcome, Phase, Reason, Reply, Speed, StartCall, State, TrustAnswer, TrustStart, TrustState, What, read_call,
};
use crate::live::Live;
use crate::look::{Look, files, look};
use crate::run::{Begun, begin};
use crate::{CannotStart, Drive, How, Lists, Report, Wishes, prepare};
use mm_check::{Checker, Places};
use mm_contract::{Counters, EndReason, LifeKind, Verdict};
use mm_engine::RunError;
use mm_host::{Store, Trust, UserSaidYes};
use mm_types::{Count, Time};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// The longest line of a client. Every call is far shorter. A longer line is thrown away while it is read.
const LONGEST_LINE: usize = 1024 * 1024;
/// How many calls may lie between two threads.
const MOST_CALLS: usize = 100;
/// After the client is gone: how long the run may take to end, and then how long the last lines may take. The app ends this program 2 s
/// after it has closed the input, so both together stay below that. The numbers are a choice.
const RUN_ENDS_IN: Duration = Duration::from_millis(1400);
const LINES_END_IN: Duration = Duration::from_millis(300);
/// The findings and sentences that one answer tells.
const SENTENCES: usize = 20;

/// The project that clients ask about, and what a run of it needs.
#[derive(Clone)]
pub struct Served {
    pub project: PathBuf,
    pub places: Places,
    pub lists: Lists,
    /// The version of the program.
    pub program: String,
}

enum Told {
    Call(CallLine),
    /// The client is gone.
    End,
}

/// Serves one client until its input ends or its output breaks. A run that is going on then is stopped.
///
/// It returns also when a part hangs, at most 1.7 s after the end. The caller has to end the program then: that ends every thread, and with it every
/// part in a process of its own.
pub fn serve(served: Served, from: impl Read + Send + 'static, to: impl Write + Send + 'static) {
    let live = Arc::new(Live::default());
    let (calls, told) = sync_channel(MOST_CALLS);
    let (gone, is_gone) = channel();
    let (written, is_written) = channel();
    let (ended, is_ended) = channel();

    let (place, broken, is_gone_too) = (live.clone(), calls.clone(), gone.clone());
    thread::spawn(move || {
        if place.write_to(to).is_err() {
            place.close();
            let _ = is_gone_too.send(());
            let _ = broken.send(Told::End);
        }
        let _ = written.send(());
    });
    let place = live.clone();
    thread::spawn(move || {
        read(BufReader::new(from), &place, &calls);
        let _ = gone.send(());
        let _ = calls.send(Told::End);
    });
    let place = live.clone();
    let temporary = Temporary::default();
    let of_the_run = temporary.clone();
    thread::spawn(move || {
        Control { served, live: place, run: None, temporary: of_the_run }.all(&told);
        let _ = ended.send(());
    });

    let _ = is_gone.recv();
    let _ = is_ended.recv_timeout(RUN_ENDS_IN);
    live.close();
    let _ = is_written.recv_timeout(LINES_END_IN);
    // A run that ended has removed its folder. This is for one that is left behind, whose part hangs and can still write there
    if let Some(folder) = temporary.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
        (0..3).any(|_| std::fs::remove_dir_all(folder).is_ok() || !folder.exists());
    }
}

/// The folder for temporary files of the last run that began.
type Temporary = Arc<Mutex<Option<PathBuf>>>;

/// Hands on every call until the input ends. A line that is no call is answered here.
fn read(mut from: impl BufRead, live: &Live, calls: &SyncSender<Told>) {
    while let Some(line) = next_line(&mut from) {
        if !live.room() {
            return;
        }
        let call = line.ok_or_else(|| Answer::Error(None, Fault::new(Code::LineTooLong, "This line is longer than 1 MiB, so nobody read it.")));
        match call.and_then(|line| read_call(&line)) {
            Ok(call) => {
                if calls.send(Told::Call(call)).is_err() {
                    return;
                }
            }
            Err(answer) => live.answer(answer),
        }
    }
}

/// The next line without its line feed. `Some(None)`: it was too long. None: the input has ended, also by an error.
fn next_line(from: &mut impl BufRead) -> Option<Option<Vec<u8>>> {
    let mut line = Some(vec![]);
    let mut any = false;
    loop {
        let piece = match from.fill_buf() {
            Ok(piece) => piece,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        };
        if piece.is_empty() {
            return any.then_some(line);
        }
        any = true;
        let end = piece.iter().position(|b| *b == b'\n');
        let text = &piece[..end.unwrap_or(piece.len())];
        line = line.filter(|line| line.len() + text.len() <= LONGEST_LINE).map(|mut line| {
            line.extend_from_slice(text);
            line
        });
        let used = end.map_or(piece.len(), |end| end + 1);
        from.consume(used);
        if end.is_some() {
            return Some(line);
        }
    }
}

struct Control {
    served: Served,
    live: Arc<Live>,
    run: Option<Running>,
    temporary: Temporary,
}

struct Running {
    asks: SyncSender<(Count, Ask)>,
    ended: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

impl Running {
    /// Nobody asks any more: that stops the run.
    fn close(self) {
        drop(self.asks);
        let _ = self.thread.join();
    }
}

impl Control {
    fn all(mut self, told: &Receiver<Told>) {
        while let Ok(Told::Call(CallLine { id, call })) = told.recv() {
            if let Some(answer) = self.call(id, call) {
                self.live.answer(match answer {
                    Ok(reply) => Answer::Ok(id, reply),
                    Err(fault) => Answer::Error(Some(id), fault),
                });
            }
        }
        if let Some(run) = self.run.take() {
            run.close();
        }
    }

    /// None: the run answers.
    fn call(&mut self, id: Count, call: Call) -> Option<Result<Reply, Fault>> {
        let ask = match call {
            Call::Hello { version } => return Some(self.hello(version)),
            Call::Trust { ask } => return Some(self.trust(&ask)),
            Call::Start(start) => return self.start(id, start).err().map(Err),
            Call::State {} => Ask::State,
            Call::Pause {} => Ask::Pause,
            Call::Resume {} => Ask::Resume,
            Call::Stop {} => Ask::Stop,
            Call::Step(step) => Ask::Step(step),
            Call::Speed { speed } => Ask::Speed(speed),
            Call::WatchLink { link, limit } => Ask::Watch { link, limit },
            Call::UnwatchLink { link } => Ask::Unwatch { link },
            // The packages of the control interface and of the report write these three
            Call::Act(_) | Call::Actions {} | Call::Report {} => return Some(Err(Fault::new(Code::NotReadable, "This version cannot do that yet."))),
        };
        match &self.run {
            Some(run) if run.asks.send((id, ask.clone())).is_ok() => None,
            _ if ask == Ask::State => Some(Ok(Reply::State(Box::new(self.ready())))),
            _ => Some(Err(Fault::new(Code::NotStarted, "No run has started yet."))),
        }
    }

    fn look(&self) -> Result<Look, Fault> {
        look(&self.served.project, &self.served.places, &self.served.lists).map_err(|why| cannot(&why))
    }

    fn hello(&self, version: u32) -> Result<Reply, Fault> {
        if version != CONTROL {
            return Err(Fault::new(Code::Version, format!("This program speaks version {CONTROL} of the control interface, and the client asked for version {version}.")));
        }
        let look = self.look()?;
        let starts = &look.starts;
        let state = match Store::of_the_user().and_then(|store| store.trust(starts)) {
            _ if starts.launches().is_empty() => TrustState::NotNeeded,
            Ok(Trust::NotNeeded) => TrustState::NotNeeded,
            Ok(Trust::Needed) => TrustState::Needed,
            Ok(Trust::Given) => TrustState::Given,
            Err(why) => return Err(Fault::new(Code::CannotTrust, why)),
        };
        let interpreter = shown(starts.interpreter().unwrap_or(Path::new("")));
        let trust = TrustAnswer {
            state,
            ask: (state == TrustState::Needed).then(|| starts.ask()),
            folder: shown(starts.project()),
            starts: starts.launches().iter().map(|l| TrustStart { folder: shown(l.folder()), launch: l.line().into(), interpreter: interpreter.clone() }).collect(),
        };
        Ok(Reply::Hello(Box::new(HelloAnswer { program: self.served.program.clone(), control: CONTROL, project: look.project, scenarios: look.scenarios, trust })))
    }

    /// The user was shown the list that belongs to `ask` and said yes to it. The list is made anew from the disk: the yes counts only if it is still the same.
    fn trust(&self, ask: &str) -> Result<Reply, Fault> {
        let starts = self.look()?.starts;
        if starts.ask() != ask {
            return Err(Fault::new(Code::TrustChanged, "What this project would start has changed since you were asked. Look at the list again."));
        }
        let store = Store::of_the_user().map_err(|why| Fault::new(Code::CannotTrust, why))?;
        store.give(&starts, ask, UserSaidYes::to_the_question()).map_err(|why| Fault::new(Code::CannotTrust, why))?;
        Ok(Reply::Nothing {})
    }

    /// The state before any run.
    fn ready(&self) -> State {
        State {
            project: files(&self.served.project),
            phase: Phase::Ready,
            time: Time::ZERO,
            end: None,
            speed: self.look().ok().and_then(|look| look.pace).unwrap_or(Speed::Max),
            real_speed: 0.0,
            links: BTreeMap::new(),
            parts: BTreeMap::new(),
            bodies: BTreeMap::new(),
            outputs: BTreeMap::new(),
        }
    }

    /// The thread of the run gives the answer, if there is a run.
    fn start(&mut self, id: Count, start: StartCall) -> Result<(), Fault> {
        if self.run.as_ref().is_some_and(|run| !run.ended.load(Ordering::SeqCst)) {
            return Err(Fault::new(Code::AlreadyStarted, "A run is going on. Stop it first."));
        }
        if let Some(old) = self.run.take() {
            old.close();
        }
        let (asks, asked) = sync_channel(MOST_CALLS);
        let (begun, has_begun) = channel();
        let ended = Arc::new(AtomicBool::new(false));
        let (served, live, over, temporary) = (self.served.clone(), self.live.clone(), ended.clone(), self.temporary.clone());
        let thread = thread::spawn(move || {
            let run = match ready_to_run(&served, &start, &live) {
                Ok(run) => run,
                Err(fault) => return drop(begun.send(Err(fault))),
            };
            temporary.lock().unwrap_or_else(PoisonError::into_inner).clone_from(&run.1.temporary);
            one_run(id, start.paused, run, &live, &asked, &begun, &over);
        });
        match has_begun.recv() {
            Ok(Ok(())) => {
                self.run = Some(Running { asks, ended, thread });
                Ok(())
            }
            Ok(Err(fault)) => Err(fault),
            Err(_) => Err(fault_of_ours()),
        }
    }
}

fn fault_of_ours() -> Fault {
    Fault::new(Code::CannotRun, "This is a fault in MechMesh, not in the project: the run ended while it was prepared.")
}

/// The thread of one run: it works through the instants and answers until the next run.
fn one_run(id: Count, paused: bool, run: (Files, Begun), live: &Live, asks: &Receiver<(Count, Ask)>, begun: &Sender<Result<(), Fault>>, ended: &AtomicBool) {
    let (project, Begun { engine, speed, about, .. }) = run;
    let (end, links) = (about.system.end, about.system.links.iter().map(|l| (l.name.clone(), Counters::default().into())).collect());
    live.answer(Answer::Ok(id, Reply::Nothing {}));
    let _ = begun.send(Ok(()));
    let known = State {
        project: project.clone(),
        phase: Phase::Running,
        time: Time::ZERO,
        end: Some(end),
        speed,
        real_speed: 0.0,
        links,
        parts: BTreeMap::new(),
        bodies: BTreeMap::new(),
        outputs: BTreeMap::new(),
    };
    // The last sentence of a panic goes to the error output by itself
    let done = catch_unwind(AssertUnwindSafe(|| {
        let client = Client { live, project };
        let (driven, rest) = conduct(engine, Begin { end, speed, paused }, asks, Some(client));
        let report = about.report(&driven);
        (outcome(&driven, &report), rest)
    }));
    let (outcome, rest) = done.unwrap_or_else(|_| {
        let text = "This is a fault in MechMesh, not in the project: the run broke off.";
        (Outcome::Failed(Some(Reason::InternalFault), Some(text.into())), Rest::without_a_run(live, known))
    });
    // The recording and the report are complete before anybody hears of the end
    ended.store(true, Ordering::SeqCst);
    rest.serve(outcome, asks);
}

/// The fingerprints that belong to the files as they were read, and the engine.
fn ready_to_run(served: &Served, start: &StartCall, live: &Arc<Live>) -> Result<(Files, Begun), Fault> {
    if let Some(out) = start.out.as_ref().filter(|out| !Path::new(out).is_absolute()) {
        // Below which folder it would lie, only whoever started this program knows
        return Err(Fault::new(Code::CannotRun, format!("The folder for the recording must be a full path, and {:?} is not one.", crate::lines::cut(out, 200))));
    }
    let (scenario, end) = match &start.what {
        What::Scenario(name) => (Some(name.clone()), None),
        What::Duration(length) => (None, Some(*length)),
    };
    let wishes = Wishes { scenario, end };
    let mut before = files(&served.project);
    for _ in 0..3 {
        let mut checker = Checker::new(served.places.clone());
        if let Some(name) = &wishes.scenario {
            let known = checker.system(&served.project).ok().and_then(|c| c.system).is_none_or(|flat| flat.project.map("scenarios").contains_key(name));
            if !known {
                return Err(Fault::new(Code::NoSuchScenario, format!("The project has no scenario {}.", crate::lines::cut(name, 200))));
            }
        }
        let prepared = prepare(&served.project, &mut checker, &wishes, &served.lists).map_err(|why| cannot(&why))?;
        let after = files(&served.project);
        if before != after {
            before = after;
            continue;
        }
        live.begin(prepared.system.links.iter().map(|link| link.name.clone()));
        let how = How { speed: Some(start.speed), out: start.out.as_ref().map(PathBuf::from), ..How::new() };
        return begin(prepared, &how, &served.lists, Some(live.clone())).map(|run| (after, run)).map_err(|why| cannot(&why));
    }
    Err(Fault::new(Code::CannotRun, "The files of the project change all the time, so there is no run of them."))
}

fn outcome<S>(driven: &Drive<S>, report: &Report) -> Outcome {
    let error = driven.error.as_ref().map(ToString::to_string);
    if let Some(why) = &report.not_stored {
        return Outcome::Failed(Some(Reason::CannotRecord), Some(error.map_or_else(|| why.clone(), |error| format!("{error}. And {why}"))));
    }
    match (report.verdict, &driven.error) {
        (Some(verdict @ Verdict::Failed(EndReason::Crashed)), None) => {
            let part = driven.lives.iter().rev().find(|life| matches!(life.record.what, LifeKind::Crashed(_))).map_or("", |life| &life.record.name);
            Outcome::of(verdict, Some(format!("The part {part} crashed, and nothing in the project expects that.")))
        }
        (Some(verdict), _) => Outcome::of(verdict, error),
        (None, Some(RunError::Sink(_))) => Outcome::Failed(Some(Reason::CannotRecord), error),
        (None, _) => Outcome::Failed(Some(Reason::InternalFault), error),
    }
}

/// A path as the user reads it: on Windows without the mark that a resolved path carries there.
fn shown(path: &Path) -> String {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\") {
        Some(usual) if usual.as_bytes().get(1) == Some(&b':') => usual.to_string(),
        _ => text,
    }
}

fn cannot(why: &CannotStart) -> Fault {
    let code = if let CannotStart::NotTrusted(_) = why { Code::NotTrusted } else { Code::CannotRun };
    let mut lines: Vec<String> = match why {
        CannotStart::Findings(report) => std::iter::once(why.to_string()).chain(report.items().iter().map(ToString::to_string)).collect(),
        CannotStart::NotYet(sentences) => sentences.clone(),
        CannotStart::NoProject(_) | CannotStart::NotTrusted(_) | CannotStart::Pc(_) => vec![why.to_string()],
    };
    let more = lines.len().saturating_sub(SENTENCES);
    lines.truncate(SENTENCES);
    if more > 0 {
        lines.push(format!("and {more} more"));
    }
    Fault::new(code, crate::live::shorter(&lines.join("\n")))
}
