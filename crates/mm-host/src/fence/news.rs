//! What the starter sends to the fence, and what comes back. **Whoever starts something in the fence needs only this file and [`Fenced`](super::Fenced).**
//!
//! Each message is JSON with its length before it. The order of what comes back:
//!
//! 1. one [`News::Started`] or one [`News::NotStarted`]; after `NotStarted` nothing more comes;
//! 2. only with a keeper: any number of [`News::MissingCall`] and [`News::RefusedSignal`], as they happen;
//! 3. only with a keeper: one [`News::Ended`], when nothing is left below the keeper. Without a keeper the connection closes at the
//!    start of the program, and the end of the program is seen on the process itself.
//!
//! If the connection of a keeper closes without `Ended`, the keeper was ended from outside. The program then gets the signal `SIGKILL` from Linux,
//! but processes that *it* had started may be left.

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
}

impl fmt::Display for Note {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Note::CrashFilesPossible => {
                "this PC forbids MechMesh to switch crash files off (its core limit is 0 already); if the program crashes, your system may store a file of its memory"
            }
            Note::PlacingStaysRandom => "this PC does not let MechMesh place memory at fixed addresses",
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
    /// Processes that could not be ended. More than 0 means that something still runs: say so.
    pub left: u64,
    /// News that were not sent because of [`KeeperLimits::news_bytes`](super::KeeperLimits::news_bytes).
    pub news_left_out: u64,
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
    /// The keeper could not go on with its own work.
    KeeperFailed,
}
