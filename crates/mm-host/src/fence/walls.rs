//! The form that builds the walls around itself and becomes the program.

use super::connection::{receive, send};
use super::policy::{CoreLimitForbidden, Files, Limits, May, Placing};
use super::{NOT_STARTED, News, NotStarted, Note, Policy, Role, Start, Started, Wall};
use landlock::{
    ABI, Access, AccessFs, AccessNet, BitFlags, CompatLevel, Compatible, LandlockStatus, PathBeneath, PathFd, Ruleset, RulesetAttr, RulesetCreatedAttr, RulesetError,
    RulesetStatus, Scope,
};
use rustix::io::Errno;
use rustix::process::{Resource, Rlimit, Signal, getrlimit, set_parent_process_death_signal, setrlimit, setsid};
use serde::{Deserialize, Serialize};
use std::fmt::Display;
use std::fs::{self, File};
use std::io::{self, stdin};
use std::os::fd::{AsFd, AsRawFd, IntoRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::time::Duration;

/// So long may a start wait for the other side. A choice: much longer than any start on a busy PC, and short enough for a user who waits.
pub(super) const START_LIMIT: Duration = Duration::from_secs(20);

/// Set the core limit to exactly 1 byte, for this process and all that it starts. Linux then neither writes a crash file nor calls the program of
/// the PC that collects crashes; with 0 that program is called all the same. Measured on Linux 5.15 to 6.18.
///
/// `false`: the hard limit is 0 already, and only an administrator can raise it.
pub(super) fn no_crash_file() -> bool {
    setrlimit(Resource::Core, Rlimit { current: Some(1), maximum: Some(1) }).is_ok()
}

/// How Linux counts the processes of a program that stands beside a keeper.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Counted {
    /// Alone, in a user name space of its own.
    Alone,
    /// Together with everything else of the user.
    WithTheUser,
    /// Not at all: this process belongs to the administrator of the PC.
    NotAtAll,
}

/// The first words of a keeper to the walls.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct First {
    pub(super) counted: Counted,
    pub(super) more_of_user: Option<u64>,
}

impl Counted {
    /// What to try first. Linux exempts the user 0 of the PC itself, not the 0 of a container that runs with the rights of a normal user.
    pub(super) fn best() -> Counted {
        if !rustix::process::getuid().is_root() {
            return Counted::Alone;
        }
        let map = fs::read_to_string("/proc/self/uid_map").unwrap_or_default();
        let outside = map.split_whitespace().nth(1);
        if outside.is_some_and(|o| o != "0") { Counted::WithTheUser } else { Counted::NotAtAll }
    }
}

/// So many processes and threads more than the limit are let in. The keeper ends a program only when it sees more than the limit, so Linux must not stop it there.
pub(super) const MARGIN: u64 = 4;

/// Nothing that the engine had open may be open here. `closed` is what came of closing it.
pub(super) fn all_closed(closed: io::Result<()>) -> Result<(), NotStarted> {
    closed.map_err(|e| {
        not_started(
            Wall::Descriptors,
            format!(
                "files that MechMesh has open could not be closed for the program, so it could read them ({e}); if MechMesh runs in a container or a sandbox, that one forbids it"
            ),
        )
    })
}

pub(super) fn not_started(wall: Wall, why: impl Display) -> NotStarted {
    NotStarted { wall, why: why.to_string() }
}

/// The connection to the starter: a socket at the standard input. Its place is free for the program then.
pub(super) fn connection() -> io::Result<UnixStream> {
    let line = stdin().as_fd().try_clone_to_owned()?;
    if rustix::net::sockopt::socket_type(&line)? != rustix::net::SocketType::STREAM {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let nothing = File::open("/dev/null")?;
    rustix::stdio::dup2_stdin(&nothing)?;
    let line = UnixStream::from(line);
    line.set_read_timeout(Some(START_LIMIT))?;
    line.set_write_timeout(Some(START_LIMIT))?;
    Ok(line)
}

/// The start as it comes over the connection.
pub(super) fn wanted(from: &UnixStream) -> Result<(Start, Vec<OwnedFd>), NotStarted> {
    match receive::<Start>(from) {
        Ok(Some((start, given))) if given.len() == start.policy.descriptors.len() => Ok((start, given)),
        Ok(Some((start, given))) => {
            let expected = start.policy.descriptors.len();
            Err(not_started(Wall::Connection, format!("the policy names {expected} descriptors, and {} came", given.len())))
        }
        Ok(None) => Err(not_started(Wall::Connection, "the starter closed the connection before it said what to start")),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => Err(not_started(Wall::Time, "the starter did not say in time what to start")),
        Err(e) => Err(not_started(Wall::Connection, format!("the start could not be read: {e}"))),
    }
}

/// Whoever runs the hidden command by hand sees this.
pub(super) fn only_the_engine() -> u8 {
    eprintln!("mechmesh: only MechMesh itself starts this command");
    NOT_STARTED
}

pub(super) fn serve(role: Role, no_crash_file: bool, closed: io::Result<()>) -> u8 {
    let Ok(mut starter) = connection() else { return only_the_engine() };
    let why = match become_program(role, no_crash_file, closed, &mut starter) {
        Err(why) => why,
        Ok(never) => match never {},
    };
    // If the starter is gone, nobody is left to be told
    let _ = send(&starter, &News::NotStarted(why), &[]);
    NOT_STARTED
}

fn become_program(role: Role, no_crash_file: bool, closed: io::Result<()>, starter: &mut UnixStream) -> Result<std::convert::Infallible, NotStarted> {
    let beside_keeper = role == Role::BelowKeeper;
    let counted = if beside_keeper { Some(first(starter)?) } else { None };
    let (Start { policy, program }, given) = wanted(starter)?;
    all_closed(closed)?;
    policy.check(beside_keeper).map_err(|why| not_started(Wall::Policy, why))?;
    let mut notes = vec![];
    match counted {
        None | Some(Counted::Alone) => {}
        Some(Counted::WithTheUser) => notes.push(Note::ProcessesOfUserCounted),
        Some(Counted::NotAtAll) => notes.push(Note::ProcessesOnlyCounted),
    }
    if counted.is_some() && policy.keeper.processes.is_none() {
        notes.push(Note::UsualLimitOfProcesses(policy.keeper.most_processes()));
    }
    if !no_crash_file {
        if policy.core_limit_forbidden == CoreLimitForbidden::Refuse {
            return Err(not_started(Wall::CoreLimit, format!("not started, because {}", Note::CrashFilesPossible)));
        }
        notes.push(Note::CrashFilesPossible);
    }
    let own = std::process::id();
    let filter = policy.calls.as_ref().map(|calls| super::filter::filter(calls, own)).transpose().map_err(|why| not_started(Wall::Policy, why))?;

    if policy.own_session {
        setsid().map_err(|e| not_started(Wall::Session, format!("the program gets no session of its own: {e}")))?;
    }
    // It stays when this process becomes the program. If the starter is dead already, the message below finds nobody and the start ends
    set_parent_process_death_signal(Some(Signal::KILL)).map_err(|e| not_started(Wall::Session, format!("the program cannot be tied to its starter: {e}")))?;
    if policy.placing == Placing::FixedIfPossible && !fix_placing() {
        notes.push(Note::PlacingStaysRandom);
    }
    std::env::set_current_dir(&program.folder).map_err(|e| not_started(Wall::Program, format!("the folder {} cannot be entered: {e}", program.folder.display())))?;
    place(&policy, given, starter)?;

    let mut command = Command::new(&program.file);
    command.args(&program.arguments).env_clear().envs(&program.environment);

    // Before the file wall stands: behind it nothing of other processes can be seen, and the count would be zero
    match counted {
        None => limit_user(policy.limits.more_of_user)?,
        Some(counted) => limit_program(policy.keeper.most_processes(), counted)?,
    }
    let landlock = policy.files.as_ref().map(file_wall).transpose()?.unwrap_or(0);
    limit(&policy.limits)?;
    rustix::thread::set_no_new_privs(true).map_err(|e| not_started(Wall::Calls, format!("Linux does not let this process give up rights: {e}")))?;
    let line = match &filter {
        None => None,
        Some(steps) => super::kernel::filter_this_process(steps, asks(&policy)).map_err(|e| {
            let what = if asks(&policy) { "this PC cannot filter calls to Linux with a keeper" } else { "this PC cannot filter calls to Linux" };
            not_started(Wall::Calls, format!("{what}: {e}"))
        })?,
    };
    // From here on only calls that the policy allows
    let news = News::Started(Started { process: own, landlock, notes });
    let beside: Vec<_> = line.iter().map(|l| l.as_fd()).collect();
    send(starter, &news, &beside).map_err(|e| not_started(Wall::Connection, e))?;
    let error = command.exec();
    Err(not_started(Wall::Program, format!("{} cannot be started: {error}", program.file.display())))
}

/// For a count of its own this process leaves the user name space of the PC here, before anything else: the signal at the parent's end, for example,
/// would be forgotten then. A limit for the whole user must be set before that. Linux takes it over to the new space and holds it there too.
fn first(keeper: &UnixStream) -> Result<Counted, NotStarted> {
    let lost = || not_started(Wall::Connection, "the keeper beside the program did not say how processes are counted");
    let (First { counted, more_of_user }, _) = receive::<First>(keeper).ok().flatten().ok_or_else(lost)?;
    limit_user(more_of_user)?;
    if counted == Counted::Alone {
        let made = nix::sched::unshare(nix::sched::CloneFlags::CLONE_NEWUSER).is_ok();
        send(keeper, &made, &[]).map_err(|_| lost())?;
        // If the numbers cannot be written the keeper ends this process
        receive::<bool>(keeper).ok().flatten().ok_or_else(lost)?;
    }
    Ok(counted)
}

/// Does the list of calls need a keeper?
fn asks(policy: &Policy) -> bool {
    use super::Answer::AskKeeper;
    policy.calls.as_ref().is_some_and(|c| c.unlisted == AskKeeper || c.rows.iter().any(|r| r.answer == AskKeeper))
}

fn fix_placing() -> bool {
    use nix::sys::personality::{Persona, get, set};
    get().and_then(|now| set(now | Persona::ADDR_NO_RANDOMIZE)).is_ok()
}

/// Put every descriptor at its number, and the connection at a place where it is not in the way. It closes when the program starts.
fn place(policy: &Policy, given: Vec<OwnedFd>, starter: &mut UnixStream) -> Result<(), NotStarted> {
    let failed = |e: Errno| not_started(Wall::Descriptors, format!("the descriptors for the program could not be put in their places: {e}"));
    for (fd, number) in given.iter().zip(&policy.descriptors) {
        match rustix::net::sockopt::socket_type(fd) {
            Err(Errno::NOTSOCK) | Ok(rustix::net::SocketType::STREAM) => {}
            Err(e) => return Err(failed(e)),
            Ok(_) => return Err(not_started(Wall::Descriptors, format!("the socket for the number {number} is no stream, and only streams may be handed in"))),
        }
    }
    // First all out of the way, then each to its number, which is free now: this process has closed everything else at its start
    let above = policy.descriptors.iter().max().map_or(3, |m| m + 1).max(3);
    let lift = |fd: &dyn AsFd| rustix::io::fcntl_dupfd_cloexec(fd.as_fd(), above).map_err(failed);
    let lifted: Vec<OwnedFd> = given.iter().map(|fd| lift(fd)).collect::<Result<_, _>>()?;
    *starter = lift(&*starter)?.into();
    drop(given);
    // The file itself is closed again at once: it may stand at a number that is wanted
    let nothing = File::options().read(true).write(true).open("/dev/null").map_err(|e| not_started(Wall::Descriptors, format!("/dev/null cannot be opened: {e}")))?;
    let nothing = lift(&nothing).inspect(|_| drop(nothing))?;
    for number in 0..3 {
        let from = policy.descriptors.iter().position(|n| *n == number).map_or(&nothing, |at| &lifted[at]);
        match number {
            0 => rustix::stdio::dup2_stdin(from),
            1 => rustix::stdio::dup2_stdout(from),
            _ => rustix::stdio::dup2_stderr(from),
        }
        .map_err(failed)?;
    }
    for (fd, number) in lifted.iter().zip(&policy.descriptors).filter(|(_, n)| **n > 2) {
        let there = rustix::io::fcntl_dupfd_cloexec(fd, *number).map_err(failed)?;
        if there.as_raw_fd() != *number {
            return Err(not_started(Wall::Descriptors, format!("the number {number} is taken already")));
        }
        rustix::io::fcntl_setfd(&there, rustix::io::FdFlags::empty()).map_err(failed)?;
        // It is the program's now and stays open
        let _ = there.into_raw_fd();
    }
    Ok(())
}

/// Build the file wall, and give back the version of Landlock on this PC.
///
/// What version 1 can refuse (Linux 5.13) must be refused, or nothing starts. Newer versions refuse more, each where it exists.
fn file_wall(files: &Files) -> Result<u32, NotStarted> {
    let no = |e: RulesetError| {
        not_started(Wall::Files, format!("this PC cannot keep a program away from your files: Landlock, a part of Linux from 5.13 on, is missing or switched off ({e})"))
    };
    let always = AccessFs::from_all(ABI::V1);
    // Version 2 lets a policy allow to move files between folders, which version 1 never allows. Handled here and allowed nowhere: refused by all.
    // Version 3 adds cutting files, version 5 commands to devices
    let newer = AccessFs::from_all(ABI::V5) & !always;
    let mut wall = Ruleset::default().set_compatibility(CompatLevel::HardRequirement).handle_access(always).map_err(no)?;
    wall = wall.set_compatibility(CompatLevel::BestEffort).handle_access(newer).map_err(no)?;
    if files.more_where_possible {
        wall = wall.handle_access(AccessNet::from_all(ABI::V4)).and_then(|w| w.scope(Scope::from_all(ABI::V6))).map_err(no)?;
    }
    let mut wall = wall.create().map_err(no)?;
    for rule in &files.rules {
        let shown = rule.path.display();
        let bad = |why: String| not_started(Wall::Files, why);
        let folder = fs::metadata(&rule.path).map_err(|e| bad(format!("{shown}: {e}")))?.is_dir();
        match rule.may {
            May::ReadAndWrite if folder => return Err(bad(format!("{shown} is a folder, and only one file may be both read and written"))),
            May::Own if !folder => return Err(bad(format!("{shown} is no folder"))),
            _ => {}
        }
        let mut rights = rights(rule.may);
        if !folder {
            rights &= AccessFs::from_file(ABI::V5);
        }
        let path = PathFd::new(&rule.path).map_err(|e| bad(format!("{shown}: {e}")))?;
        wall = wall.add_rule(PathBeneath::new(path, rights)).map_err(|e| bad(format!("{shown}: {e}")))?;
    }
    let state = wall.restrict_self().map_err(no)?;
    match state.landlock {
        LandlockStatus::Available { effective_abi, kernel_abi } if state.ruleset != RulesetStatus::NotEnforced && state.no_new_privs => {
            Ok(kernel_abi.unwrap_or(effective_abi as i32) as u32)
        }
        other => Err(not_started(Wall::Files, format!("the wall around your files is only half built ({other:?}, {:?})", state.ruleset))),
    }
}

fn rights(may: May) -> BitFlags<AccessFs> {
    let read = AccessFs::ReadFile | AccessFs::ReadDir;
    match may {
        May::Read => read,
        May::ReadAndWrite => AccessFs::ReadFile | AccessFs::WriteFile | AccessFs::Truncate,
        May::ReadAndStart => read | AccessFs::Execute,
        May::Own => AccessFs::from_all(ABI::V5) & !(AccessFs::Execute | AccessFs::MakeChar | AccessFs::MakeBlock | AccessFs::IoctlDev | AccessFs::Refer),
    }
}

/// [`Limits::more_of_user`]. This process is among those that exist.
fn limit_user(more: Option<u64>) -> Result<(), NotStarted> {
    more.map_or(Ok(()), |more| lower(PROCESSES, Resource::Nproc, super::below::of_this_user().saturating_add(more)))
}

/// [`KeeperLimits::processes`](super::KeeperLimits::processes), as the limit of Linux. A smaller one that is there already stays.
fn limit_program(most: u64, counted: Counted) -> Result<(), NotStarted> {
    let most = most.saturating_add(MARGIN);
    match counted {
        Counted::Alone => lower(PROCESSES, Resource::Nproc, most),
        // This process becomes the program, which is one of the `most`
        Counted::WithTheUser => lower(PROCESSES, Resource::Nproc, (super::below::of_this_user().saturating_sub(1)).saturating_add(most)),
        Counted::NotAtAll => Ok(()),
    }
}

const PROCESSES: &str = "processes";

fn limit(limits: &Limits) -> Result<(), NotStarted> {
    for (what, which, wanted) in
        [("the length of a written file", Resource::Fsize, limits.written_file), ("memory", Resource::As, limits.memory), ("open files", Resource::Nofile, limits.open_files)]
    {
        if let Some(wanted) = wanted {
            lower(what, which, wanted)?;
        }
    }
    Ok(())
}

/// A user cannot raise a hard limit. A lower one of the PC stays, and is stricter.
fn lower(what: &str, which: Resource, wanted: u64) -> Result<(), NotStarted> {
    let most = getrlimit(which).maximum.map_or(wanted, |m| m.min(wanted));
    setrlimit(which, Rlimit { current: Some(most), maximum: Some(most) }).map_err(|e| not_started(Wall::Limits, format!("the limit for {what} cannot be set: {e}")))
}
