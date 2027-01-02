//! What a started program may do, as plain data. The written form is JSON: every type here can be read and written with `serde`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Everything that the fence has to know about one kind of program. Nothing here names a product or a kind of part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// The files that can be reached; all others cannot. Without it this wall is not built.
    pub files: Option<Files>,
    /// The calls to Linux that are carried out. Without it this wall is not built.
    pub calls: Option<Calls>,
    /// The numbers at which the program finds the descriptors that it is given, in the order in which they are handed over.
    /// 0, 1 and 2 are `/dev/null` unless they stand here. Everything else is closed. A socket must be a stream: through a datagram socket
    /// a program could write to any other one of the PC.
    pub descriptors: Vec<i32>,
    pub limits: Limits,
    /// A session of its own: no signal of a terminal, and `kill(0)` reaches nobody outside. With a keeper it must be `true`.
    pub own_session: bool,
    pub placing: Placing,
    pub core_limit_forbidden: CoreLimitForbidden,
    /// Counts only with a keeper.
    pub keeper: KeeperLimits,
}

/// What to start inside the walls.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Program {
    /// The file, with its whole path. The policy must allow to start it.
    pub file: PathBuf,
    /// Without the name of the program itself.
    pub arguments: Vec<String>,
    /// The whole environment. Nothing is taken over from the PC.
    pub environment: BTreeMap<String, String>,
    /// The working folder.
    pub folder: PathBuf,
}

/// The file wall. A program inside it can also trace only what stands inside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Files {
    pub rules: Vec<PathRule>,
    /// Refuse also what only newer kernels can refuse here: TCP (from Linux 6.7), signals and hidden sockets to programs outside (from 6.12).
    /// Older ones build the wall without it, so no promise may rest on this.
    pub more_where_possible: bool,
}

/// One file, or a folder with everything in it. Links are followed when the wall is built. A path that does not exist stops the start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathRule {
    pub path: PathBuf,
    pub may: May,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum May {
    Read,
    /// One file, not a folder.
    ReadAndWrite,
    ReadAndStart,
    /// A folder in which the program may do everything but start a file or make a device.
    Own,
}

/// The call wall. The rows are read from top to bottom, and the first one that fits answers.
///
/// Four things are built in and stand before all rows. A call of the 32-bit or the x32 table is not permitted. Nobody can change a core limit, or take off
/// the signal that ends the program when its parent ends. And no answer ends a process, because programs that the program starts stand behind the same wall.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Calls {
    pub rows: Vec<Row>,
    /// The answer for a call for which no row fits.
    pub unlisted: Answer,
}

/// One answer for some calls. All conditions must hold.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    /// Names such as `openat`, as Linux writes them for x86-64.
    pub calls: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub when: Vec<Condition>,
    pub answer: Answer,
}

impl Row {
    pub fn new(answer: Answer, calls: &[&str]) -> Row {
        Row { calls: calls.iter().map(|c| c.to_string()).collect(), when: vec![], answer }
    }

    /// And only if this argument is so. The first one is 0.
    pub fn when(mut self, argument: u8, is: Is) -> Row {
        self.when.push(Condition { argument, is });
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Answer {
    /// Linux carries the call out.
    Allowed,
    /// Error `EPERM`.
    NotPermitted,
    /// Error `ENOSYS`, as from a Linux that is older than the call. Libraries then try an older way.
    DoesNotExist,
    /// The keeper decides. A `kill` it carries out itself if the target stands below it; else it is not permitted. For every other
    /// call it writes the name down and answers "does not exist". So a call that is needed and missing is named.
    AskKeeper,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    /// 0 to 5.
    pub argument: u8,
    pub is: Is,
}

/// A look at one argument. A filter sees numbers and never what a pointer points to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Is {
    /// One of these. Only the low 32 bits are compared, because Linux ignores the others in process numbers, flags and commands.
    OneOf(Vec<u32>),
    /// The number of the started program itself, which is known only when the wall is built. Low 32 bits.
    /// A process that the program starts has another number: with this condition on `tgkill`, an `abort()` in it ends by SIGSEGV instead of SIGABRT.
    OwnProcess,
    /// The bits of `mask` are exactly those of `are`; the others do not matter. Low 32 bits.
    Bits { mask: u32, are: u32 },
    /// All 64 bits are zero: a pointer to nothing.
    Nothing,
}

/// Limits of Linux for the program and for everything that it starts. `None`: it keeps what the PC gives.
/// The core limit is no choice: it is always 1 byte, and Linux then makes no crash file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Limits {
    /// Bytes of addresses for each process.
    pub memory: Option<u64>,
    pub open_files: Option<u64>,
    /// The last place in a file that may be written, in bytes. It counts for memory files too.
    pub written_file: Option<u64>,
    /// How many processes and threads the *user* may have more than at the start. Linux counts all programs of the user together, also those that
    /// have nothing to do with the program, so this is only a last net for the PC. [`KeeperLimits::processes`] is the limit of the program itself.
    pub more_of_user: Option<u64>,
}

/// Whether Linux may place memory at random addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Placing {
    Random,
    /// Always at the same addresses, if the PC allows to ask for it. Containers often refuse; then a [`Note`](super::Note) says so.
    FixedIfPossible,
}

/// What to do on a PC whose hard core limit is already 0, so that a normal user cannot set 1. There a crash may still leave a file, if
/// the PC gives crashes to a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CoreLimitForbidden {
    /// The note says it once.
    StartAndSay,
    Refuse,
}

/// When the keeper ends everything. `None`: never for this reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct KeeperLimits {
    /// Calls that were not on the list, in one life.
    pub missing_calls: Option<u64>,
    /// Signals that the keeper refused, in one life.
    pub refused_signals: Option<u64>,
    /// The most processes at one time, [`MOST_PROCESSES`] if it is `None`. A program that may copy itself always has this limit.
    ///
    /// It means two things. **Linux itself refuses** a new process *or thread* of the program above it (a few more are let in, or the keeper could not see that
    /// it was passed), and counts for that the program alone. Where the PC refuses such a count, the user's other programs count too, and a
    /// [`Note`](super::Note) says so. **The keeper ends the program** when it has more *processes*; threads are refused and are no reason to end it.
    pub processes: Option<u64>,
    /// No reason to end: after so many bytes of news before the last report no more are sent, only counted.
    pub news_bytes: Option<u64>,
}

/// The limit on processes of a policy that names none.
pub const MOST_PROCESSES: u64 = 4_096;

impl KeeperLimits {
    pub(super) fn most_processes(&self) -> u64 {
        self.processes.unwrap_or(MOST_PROCESSES)
    }
}

impl Default for KeeperLimits {
    /// The numbers of the design.
    fn default() -> KeeperLimits {
        KeeperLimits { missing_calls: Some(1_000), refused_signals: Some(10_000), processes: Some(MOST_PROCESSES), news_bytes: Some(1_000_000) }
    }
}

/// So many descriptors travel in one message of Linux.
const MOST_DESCRIPTORS: usize = 253;
/// Higher numbers would need another limit of open files than the usual one.
const HIGHEST_DESCRIPTOR: i32 = 511;

impl Policy {
    /// What is wrong with it, whatever the PC. `keeper`: one will stand beside the program.
    pub fn check(&self, keeper: bool) -> Result<(), String> {
        for (at, number) in self.descriptors.iter().enumerate() {
            if !(0..=HIGHEST_DESCRIPTOR).contains(number) {
                return Err(format!("a descriptor cannot stand at the number {number}, only at 0 to {HIGHEST_DESCRIPTOR}"));
            }
            if self.descriptors[..at].contains(number) {
                return Err(format!("two descriptors stand at the number {number}"));
            }
        }
        if self.descriptors.len() > MOST_DESCRIPTORS {
            return Err(format!("{} descriptors, and at most {MOST_DESCRIPTORS} can be handed over", self.descriptors.len()));
        }
        if keeper && !self.own_session {
            return Err("beside a keeper the program needs a session of its own, or it could end the keeper with `kill(0)`".into());
        }
        let Some(calls) = &self.calls else { return Ok(()) };
        let asks = calls.unlisted == Answer::AskKeeper || calls.rows.iter().any(|r| r.answer == Answer::AskKeeper);
        if asks && !keeper {
            return Err("the list of calls asks the keeper, and there is none in this form of start".into());
        }
        if let Some(call) = COPIES.into_iter().find(|call| !keeper && calls.lets_copy(call)) {
            return Err(format!("the program may copy itself with `{call}`, and without a keeper nobody ends the copies when the run is over"));
        }
        for row in &calls.rows {
            for condition in &row.when {
                if condition.argument > 5 {
                    return Err(format!("`{}` has a condition on argument {}, and the last one is 5", row.calls.join(", "), condition.argument));
                }
                if matches!(&condition.is, Is::Bits { mask, are } if are & !mask != 0) {
                    return Err(format!("`{}` has a condition that can never hold: it wants bits that it masks out", row.calls.join(", ")));
                }
            }
        }
        // The fence itself makes these calls after the list has begun to hold. With `ask-keeper` both sides would wait for each other
        for name in NEEDED_BY_THE_FENCE {
            let row = calls.rows.iter().find(|r| r.calls.iter().any(|c| c == name));
            if !row.is_some_and(|r| r.when.is_empty() && r.answer == Answer::Allowed) {
                return Err(format!("the list of calls must allow `{name}` without a condition: the fence needs it for the start itself"));
            }
        }
        Ok(())
    }
}

/// The calls that make a new process.
const COPIES: [&str; 4] = ["fork", "vfork", "clone", "clone3"];
/// With this flag `clone` makes a thread, which ends with its process.
const THREAD: u32 = 0x1_0000;

impl Calls {
    /// Can this call make a new process? Only `clone` has its flags in a number, so only there a condition can say "threads and nothing else".
    fn lets_copy(&self, call: &str) -> bool {
        for row in self.rows.iter().filter(|r| r.calls.iter().any(|c| c == call)) {
            let only_threads = call == "clone" && row.when.iter().any(|c| c.argument == 0 && c.is.always_has(THREAD));
            if row.answer == Answer::Allowed && !only_threads {
                return true;
            }
            if row.when.is_empty() {
                return false;
            }
        }
        self.unlisted == Answer::Allowed
    }
}

impl Is {
    /// Does every number for which this holds have the bit?
    fn always_has(&self, bit: u32) -> bool {
        match self {
            Is::OneOf(values) => values.iter().all(|v| v & bit != 0),
            Is::Bits { mask, are } => mask & are & bit != 0,
            Is::OwnProcess | Is::Nothing => false,
        }
    }
}

/// `sendmsg` says that the walls stand and hands over the line for questions; the others belong to the start of a program.
pub(crate) const NEEDED_BY_THE_FENCE: [&str; 4] = ["sendmsg", "execve", "rt_sigaction", "rt_sigprocmask"];
