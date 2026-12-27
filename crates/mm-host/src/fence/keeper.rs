//! The keeper: it stands beside a program, answers what a list of calls cannot answer, counts, and leaves nothing behind.
//!
//! It is the parent of the process that builds the walls, and takes over every process below that loses its own parent. **Two ties hold it to its starter:** the
//! connection, and the number of its own parent, which changes when the starter dies. Linux could also send it a signal then, but that signal could only kill it, and it
//! could not end what stands below it any more.

use super::connection::{framed, receive, send};
use super::kernel::{Question, Reply, answer, next_question, still_waits};
use super::walls::{START_LIMIT, connection, not_started, only_the_engine, wanted};
use super::{Ended, How, KeeperLimits, MissingCall, NOT_STARTED, News, NotStarted, RefusedSignal, Role, Started, Wall, WhyEnded, below};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use rustix::net::{RecvFlags, SendFlags};
use rustix::process::{Pid, PidfdFlags, Signal, WaitOptions, WaitStatus, pidfd_open, set_child_subreaper, setsid};
use std::io::Write;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::{CommandExt, parent_id};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Four times a second it counts and looks for its starter.
const ROUND: Duration = Duration::from_millis(250);
/// So long it tries to end what is left below it.
const LAST_LIMIT: Duration = Duration::from_secs(10);
/// So many refused signals are told one by one.
const SIGNALS_TOLD: u64 = 20;

pub(super) fn serve() -> u8 {
    let starter = parent_id();
    let Ok(line) = connection() else { return only_the_engine() };
    let (keeper, news) = match begin(&line, starter) {
        Ok(begun) => begun,
        Err(why) => {
            let _ = send(&line, &News::NotStarted(why), &[]);
            return NOT_STARTED;
        }
    };
    let limits = keeper.limits.clone();
    keeper.keep(line, Out::new(&limits), news)
}

/// Start the process that builds the walls, and wait until they stand.
fn begin(line: &UnixStream, starter: u32) -> Result<(Keeper, Started), NotStarted> {
    let (start, given) = wanted(line)?;
    start.policy.check(true).map_err(|why| not_started(Wall::Policy, why))?;
    let failed = |e: std::io::Error| not_started(Wall::Session, format!("the keeper beside the program could not be started: {e}"));
    // Without a session of its own, Ctrl-C in the user's terminal would end the keeper before the engine has ended the run
    setsid().map_err(|e| not_started(Wall::Session, format!("the keeper gets no session of its own: {e}")))?;
    set_child_subreaper(Some(Pid::INIT)).map_err(|e| failed(e.into()))?;

    let (mine, its) = UnixStream::pair().map_err(failed)?;
    mine.set_read_timeout(Some(START_LIMIT)).map_err(failed)?;
    mine.set_write_timeout(Some(START_LIMIT)).map_err(failed)?;
    // This very program, also if its file was replaced meanwhile
    let mut command = Command::new("/proc/self/exe");
    command.arg0("mechmesh").args(Role::BelowKeeper.arguments()).stdin(Stdio::from(OwnedFd::from(its))).stdout(Stdio::null());
    let program = command.spawn().map_err(failed)?.id();
    // `Command` holds the other end of the pair until here
    drop(command);
    let handle = pidfd_open(Pid::from_raw(program as i32).unwrap_or(Pid::INIT), PidfdFlags::empty()).map_err(|e| failed(e.into()))?;
    let mut keeper = Keeper { program, handle, starter, limits: start.policy.keeper.clone(), questions: None, walls: Some(mine), seen: Seen::default(), how: None };
    match keeper.hand_over(&start, given) {
        Ok(news) => Ok((keeper, news)),
        Err(why) => {
            keeper.end_all();
            Err(why)
        }
    }
}

struct Keeper {
    program: u32,
    handle: OwnedFd,
    /// The process that has started this one.
    starter: u32,
    limits: KeeperLimits,
    /// The line on which the calls come that the walls do not answer.
    questions: Option<OwnedFd>,
    /// The connection to the process that builds the walls. It closes when that process becomes the program.
    walls: Option<UnixStream>,
    seen: Seen,
    how: Option<How>,
}

#[derive(Default)]
struct Seen {
    missing: Vec<(i32, u64)>,
    missing_in_all: u64,
    refused: u64,
    sent: u64,
    most_processes: u64,
}

impl Keeper {
    /// The start with its descriptors goes on to the walls. This process keeps none of them.
    fn hand_over(&mut self, start: &super::Start, given: Vec<OwnedFd>) -> Result<Started, NotStarted> {
        let Some(walls) = &self.walls else { return Err(not_started(Wall::Connection, "the walls are gone")) };
        let beside: Vec<_> = given.iter().map(AsFd::as_fd).collect();
        send(walls, start, &beside).map_err(|e| not_started(Wall::Connection, format!("the start could not be handed on: {e}")))?;
        drop(given);
        match receive::<News>(walls) {
            Ok(Some((News::Started(news), mut line))) => {
                self.questions = line.pop();
                Ok(news)
            }
            Ok(Some((News::NotStarted(why), _))) => Err(why),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                Err(not_started(Wall::Time, "the walls were not built in time; perhaps the list of calls misses one that the start itself needs"))
            }
            other => Err(not_started(Wall::Connection, format!("the walls did not say that they stand: {:?}", other.map(|_| ())))),
        }
    }

    fn keep(mut self, line: UnixStream, mut out: Out, news: Started) -> u8 {
        let mut started = Some(news);
        let mut round = Instant::now();
        let why = loop {
            match self.wait(&line, &out, round.saturating_duration_since(Instant::now())) {
                Err(_) => break Some(WhyEnded::KeeperFailed),
                Ok(what) => {
                    if what.starter && gone(&line) {
                        break Some(WhyEnded::ConnectionClosed);
                    }
                    if what.walls {
                        match self.walls.as_ref().map(receive::<News>) {
                            // The walls stood, and the program could not be started after all
                            Some(Ok(Some((News::NotStarted(why), _)))) => {
                                self.end_all();
                                let _ = send(&line, &News::NotStarted(why), &[]);
                                return NOT_STARTED;
                            }
                            // Closed by the start of the program
                            _ => {
                                self.walls = None;
                                if let Some(news) = started.take() {
                                    out.put(&News::Started(news), true);
                                }
                            }
                        }
                    }
                    if what.question {
                        self.question(&mut out);
                    }
                    if what.no_more_questions {
                        self.questions = None;
                    }
                }
            }
            let some = self.collect();
            if self.how.is_some() || !some {
                break None;
            }
            if let Some(why) = self.too_much() {
                break Some(why);
            }
            if Instant::now() >= round {
                round = Instant::now() + ROUND;
                let processes = below::all().len() as u64;
                self.seen.most_processes = self.seen.most_processes.max(processes);
                if self.limits.processes.is_some_and(|most| processes > most) {
                    break Some(WhyEnded::TooManyProcesses(processes));
                }
                if parent_id() != self.starter {
                    break Some(WhyEnded::StarterGone);
                }
            }
            out.flush(&line);
        };
        if let Some(news) = started.take() {
            out.put(&News::Started(news), true);
        }
        let ended = self.end(why, out.left_out);
        out.put(&News::Ended(ended.clone()), true);
        out.last(&line);
        match ended.how {
            How::Exit(code) => code as u8,
            How::Signal(signal) => 128u8.saturating_add(signal as u8),
            How::Unknown => 1,
        }
    }

    fn wait(&self, line: &UnixStream, out: &Out, most: Duration) -> Result<Happened, Errno> {
        let write = if out.bytes.is_empty() { PollFlags::empty() } else { PollFlags::OUT };
        let mut all = vec![PollFd::new(line, PollFlags::IN | write), PollFd::new(&self.handle, PollFlags::IN)];
        let walls = self.walls.as_ref().map(|w| {
            all.push(PollFd::new(w, PollFlags::IN));
            all.len() - 1
        });
        let questions = self.questions.as_ref().map(|q| {
            all.push(PollFd::new(q, PollFlags::IN));
            all.len() - 1
        });
        match poll(&mut all, Some(&Timespec { tv_sec: most.as_secs() as i64, tv_nsec: most.subsec_nanos().into() })) {
            Ok(_) | Err(Errno::INTR) => {}
            Err(e) => return Err(e),
        }
        let is = |at: Option<usize>, what: PollFlags| at.is_some_and(|at| all[at].revents().intersects(what));
        let read = PollFlags::IN | PollFlags::HUP | PollFlags::ERR;
        Ok(Happened {
            starter: is(Some(0), read),
            walls: is(walls, read),
            question: is(questions, PollFlags::IN),
            no_more_questions: is(questions, PollFlags::HUP | PollFlags::ERR),
        })
    }

    /// One call that waits for an answer.
    fn question(&mut self, out: &mut Out) {
        let Some(line) = &self.questions else { return };
        // An error here: the asker is gone already
        let Ok(q) = next_question(line.as_fd()) else { return };
        let reply = if super::filter::name_of(q.call) == "kill" { self.kill(&q, out) } else { self.missing(&q, out) };
        if let Some(line) = &self.questions {
            let _ = answer(line.as_fd(), q.id, reply);
        }
    }

    /// The numbers came by value. Linux looks at the low 32 bits, and so does this.
    fn kill(&mut self, q: &Question, out: &mut Out) -> Reply {
        let (to, signal) = (q.arguments[0] as i32, q.arguments[1] as i32);
        let Some(line) = &self.questions else { return Reply::Error(Errno::PERM.raw_os_error()) };
        if to == q.process && to > 0 {
            // A signal to itself, perhaps "stop": that must come from the call itself, or the call is broken off and made again
            self.seen.sent += 1;
            return Reply::CarryOut;
        }
        match below::signal(to, signal, || still_waits(line.as_fd(), q.id)) {
            Ok(()) => {
                self.seen.sent += 1;
                Reply::Done
            }
            Err(e) => {
                if e == Errno::PERM {
                    self.seen.refused += 1;
                    if self.seen.refused <= SIGNALS_TOLD {
                        out.put(&News::RefusedSignal(RefusedSignal { signal, to, by_the_program: q.process as u32 == self.program }), false);
                    }
                }
                Reply::Error(e.raw_os_error())
            }
        }
    }

    fn missing(&mut self, q: &Question, out: &mut Out) -> Reply {
        self.seen.missing_in_all += 1;
        match self.seen.missing.iter_mut().find(|(call, _)| *call == q.call) {
            Some((_, times)) => *times += 1,
            None => {
                self.seen.missing.push((q.call, 1));
                let arguments = [q.arguments[0], q.arguments[1], q.arguments[2]];
                out.put(&News::MissingCall(MissingCall { call: super::filter::name_of(q.call), arguments, by_the_program: q.process as u32 == self.program }), false);
            }
        }
        Reply::Error(Errno::NOSYS.raw_os_error())
    }

    fn too_much(&self) -> Option<WhyEnded> {
        if self.limits.missing_calls.is_some_and(|most| self.seen.missing_in_all > most) {
            return Some(WhyEnded::TooManyMissingCalls);
        }
        self.limits.refused_signals.is_some_and(|most| self.seen.refused > most).then_some(WhyEnded::TooManyRefusedSignals)
    }

    /// Take in every process that has ended. `false`: there is none left at all.
    fn collect(&mut self) -> bool {
        loop {
            match rustix::process::wait(WaitOptions::NOHANG) {
                Ok(Some((process, status))) if process.as_raw_nonzero().get() as u32 == self.program => self.how = Some(how(status)),
                Ok(Some(_)) | Err(Errno::INTR) => {}
                Ok(None) => return true,
                Err(_) => return false,
            }
        }
    }

    /// End everything below this process. How many were ended after the program, and how many could not be.
    fn end_all(&mut self) -> (u64, u64) {
        let until = Instant::now() + LAST_LIMIT;
        let mut ended = vec![];
        loop {
            let there = below::all();
            for process in there.iter().filter(|p| below::signal(**p as i32, Signal::KILL.as_raw(), || true).is_ok()) {
                if *process != self.program && !ended.contains(process) {
                    ended.push(*process);
                }
            }
            if !self.collect() {
                return (ended.len() as u64, 0);
            }
            if Instant::now() >= until {
                return (ended.len() as u64, there.len() as u64);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn end(&mut self, why: Option<WhyEnded>, news_left_out: u64) -> Ended {
        let (ended_after_it, left) = self.end_all();
        Ended {
            how: self.how.unwrap_or(How::Unknown),
            ended_by_keeper: why,
            missing_calls: self.seen.missing.iter().map(|(call, times)| (super::filter::name_of(*call), *times)).collect(),
            refused_signals: self.seen.refused,
            sent_signals: self.seen.sent,
            most_processes: self.seen.most_processes,
            ended_after_it,
            left,
            news_left_out,
        }
    }
}

struct Happened {
    starter: bool,
    walls: bool,
    question: bool,
    no_more_questions: bool,
}

fn how(status: WaitStatus) -> How {
    match (status.exit_status(), status.terminating_signal()) {
        (Some(code), _) => How::Exit(code),
        (_, Some(signal)) => How::Signal(signal),
        _ => How::Unknown,
    }
}

/// Has the starter closed the connection? Something that it says is not expected and is thrown away.
fn gone(line: &UnixStream) -> bool {
    let mut bytes = [0u8; 256];
    match rustix::net::recv(line, &mut bytes[..], RecvFlags::DONTWAIT) {
        Ok((_, n)) => n == 0,
        Err(Errno::AGAIN | Errno::INTR) => false,
        Err(_) => true,
    }
}

/// News on their way. The keeper never waits for a starter that does not read: they stay here, and here is room for [`KeeperLimits::news_bytes`].
struct Out {
    bytes: Vec<u8>,
    room: u64,
    left_out: u64,
}

impl Out {
    fn new(limits: &KeeperLimits) -> Out {
        Out { bytes: vec![], room: limits.news_bytes.unwrap_or(u64::MAX), left_out: 0 }
    }

    fn put(&mut self, news: &News, always: bool) {
        let Ok(bytes) = framed(news) else { return };
        if !always {
            let Some(room) = self.room.checked_sub(bytes.len() as u64) else {
                self.left_out += 1;
                return;
            };
            self.room = room;
        }
        self.bytes.extend(bytes);
    }

    /// As much as goes without waiting.
    fn flush(&mut self, line: &UnixStream) {
        while !self.bytes.is_empty() {
            match rustix::net::send(line, &self.bytes, SendFlags::DONTWAIT | SendFlags::NOSIGNAL) {
                Ok(n) => drop(self.bytes.drain(..n)),
                Err(_) => return,
            }
        }
    }

    fn last(&mut self, mut line: &UnixStream) {
        let _ = line.write_all(&self.bytes);
    }
}
