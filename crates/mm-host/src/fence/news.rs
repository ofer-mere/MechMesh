//! What the starter sends to the fence, and what comes back. **Whoever starts something in the fence needs only this file and [`Fenced`](super::Fenced).**
//!
//! Each message is JSON with its length before it. The order of what comes back:
//!
//! 1. one [`News::Started`] or one [`News::NotStarted`]; after `NotStarted` nothing more comes;
//! 2. only with a keeper: any number of [`News::MissingCall`] and [`News::RefusedSignal`], as they happen;
//! 3. only with a keeper: one [`News::Ended`], when nothing is left below the keeper, or after 10 s with the names of what could not be ended. Without a
//!    keeper the connection closes at the start of the program, and the end of the program is seen on the process itself.
//!
//! A keeper is two processes, and each cleans up if the other one is ended from outside. If the connection closes without `Ended`, it was the one that the
//! starter knows, and the other one is at work. Only if both are ended in the same moment may processes be left that the program had started.

use super::{Policy, Program};
use serde::{Deserialize, Serialize};
use std::fmt;

/// The first and only message to the fence. The descriptors of [`Policy::descriptors`] travel beside it, in the same order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    pub policy: Policy,
    pub program: Program,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum News {
    Started(Started),
    NotStarted(NotStarted),
    MissingCall(MissingCall),
    RefusedSignal(RefusedSignal),
    Ended(Ended),
}

/// All walls stand, and the program runs inside them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    /// The process number of the program. With a keeper it is not that of the process that you started.
    pub process: u32,
    /// The version of Landlock that builds the file wall on this PC; 0 if the policy has no file wall. From version 6 on it
    /// can also refuse signals and hidden sockets.
    pub landlock: u32,
    /// What is weaker than the policy wished, and may be. To be told to the user once.
    pub notes: Vec<Note>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Note {
    /// The hard core limit of the PC is 0 already. If the program crashes, the PC may keep a crash file.
    CrashFilesPossible,
    /// Memory is placed at random addresses: the PC did not allow to switch that off.
    PlacingStaysRandom,
    /// The limit on processes counts all programs of the user: the PC gives the program no count of its own.
    ProcessesOfUserCounted,
    /// Linux does not limit the processes of an administrator. Only the keeper counts them, a few times a second.
    ProcessesOnlyCounted,
    /// The policy names no limit on processes, so this one holds: [`MOST_PROCESSES`](super::MOST_PROCESSES).
    UsualLimitOfProcesses(u64),
}

impl fmt::Display for Note {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Note::UsualLimitOfProcesses(most) => {
                return write!(f, "no limit on processes is set for this program, so the usual one holds: {most} at one time");
            }
            Note::CrashFilesPossible => {
                "this PC forbids MechMesh to switch crash files off (its core limit is 0 already); if the program crashes, your system may store a file of its memory"
            }
            Note::PlacingStaysRandom => "this PC does not let MechMesh place memory at fixed addresses",
            Note::ProcessesOfUserCounted => {
                "this PC does not let MechMesh count the processes of this program alone; programs that you start while it runs use up its limit on processes too"
            }
            Note::ProcessesOnlyCounted => {
                "MechMesh runs as administrator (root), and Linux does not limit the processes of root; a program that copies itself without end is found and ended only after a moment"
            }
        })
    }
}

/// Nothing of the program has run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotStarted {
    /// What could not be built or done.
    pub wall: Wall,
    /// A sentence for the user.
    pub why: String,
}

impl fmt::Display for NotStarted {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.why)
    }
}

impl std::error::Error for NotStarted {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Wall {
    /// The policy contradicts itself, or names a call that Linux does not have. A mistake of MechMesh, not of the PC.
    Policy,
    /// The connection between starter and fence: nothing came in time, or not what was expected.
    Connection,
    CoreLimit,
    Session,
    Descriptors,
    /// Landlock is missing or switched off, or a path of the policy does not exist.
    Files,
    /// The PC cannot filter calls, or cannot ask a keeper.
    Calls,
    Limits,
    /// The walls stood, and the program's file could not be started.
    Program,
    /// The start took longer than the time that it may take.
    Time,
}

/// The program made a call for which the policy has no answer, or that it gives to the keeper. Sent once for each call; [`Ended::missing_calls`] counts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissingCall {
    /// The name, or `call 512` for a number that has none here.
    pub call: String,
    /// The first three arguments as they came. Some are addresses.
    pub arguments: [u64; 3],
    /// `true`: the program itself; `false`: another process below it.
    pub by_the_program: bool,
}

/// The program tried to send a signal to a process that does not stand below the keeper. Only the first 20 are sent; [`Ended::refused_signals`] counts all.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefusedSignal {
    pub signal: i32,
    /// The process number that it aimed at.
    pub to: i32,
    pub by_the_program: bool,
}

/// The life of the program is over, and the keeper has ended everything below it. The last message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    /// How the program ended.
    pub how: How,
    /// Set if the keeper ended it, and why. `None`: it ended by itself, or by a signal of somebody else.
    pub ended_by_keeper: Option<WhyEnded>,
    /// Every call that was missing, with how often it was made.
    pub missing_calls: Vec<(String, u64)>,
    /// `kill`s that the keeper refused. What the list of calls refuses by itself is not seen by anybody and not counted.
    pub refused_signals: u64,
    /// `kill`s that the keeper carried out, or let a process carry out on itself.
    pub sent_signals: u64,
    /// The most processes below the keeper that one of its counts found.
    pub most_processes: u64,
    /// Processes that still ran after the program had ended, and that the keeper ended.
    pub ended_after_it: u64,
    /// Processes that could not be ended within 10 s, because they hang in Linux itself. More than 0 means that something still runs: say so.
    /// The keeper stays beside them and ends when they are gone, so its process can outlive this report.
    pub left: u64,
    /// The first 20 of them.
    pub left_over: Vec<LeftOver>,
    /// News that were not sent because of [`KeeperLimits::news_bytes`](super::KeeperLimits::news_bytes).
    pub news_left_out: u64,
}

/// A process that could not be ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOver {
    pub process: u32,
    /// As Linux shows it: the first 15 letters of the program's file, unless the process has given itself another name.
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum How {
    Exit(i32),
    Signal(i32),
    /// Linux did not say it.
    Unknown,
}

/// Why the keeper ended the program. The first three mean that the program broke the rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WhyEnded {
    TooManyMissingCalls,
    TooManyRefusedSignals,
    /// With the number that was counted.
    TooManyProcesses(u64),
    /// The starter closed the connection: the normal way to end a program.
    ConnectionClosed,
    /// The process that started the keeper is gone, though somebody still holds the connection.
    StarterGone,
    /// The keeper could not go on with its own work, or was ended from outside. What it had counted is lost then.
    KeeperFailed,
}
