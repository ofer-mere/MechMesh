use crate::message::ErrorNotAlone;
use crate::{CrashKind, Done, PartId, Refuse, ToPart};

/// How parts are run: in this process, in a child process, later on a simulated computer. The engine cannot tell the
/// difference, and no recording shows it.
///
/// A host knows real time and its limits. It does not know links, the order of steps, or what a message means.
pub trait Host: Send {
    /// One reply for each message, in any order: the engine sorts them. Returns when all are there. Parts of one batch may
    /// compute at the same time.
    ///
    /// A part that has crashed or gave no answer gets no more messages.
    ///
    /// **The same faulty part gives the same record, however it is run.** A `done` with an error and something beside it breaks
    /// the contract: the reply is [`ReplyKind::Crashed`] with [`CrashKind::BrokeContract`]. Through a pipe the reader refuses
    /// such an answer, as it does every other that breaks the contract. A part in the engine's process has no reader, so its
    /// host turns each answer into a reply with [`ReplyKind::of`], and never with [`ReplyKind::Done`] itself.
    ///
    /// **Dropping a host ends everything that it started.** The engine relies on this when a run ends without `stop`.
    fn exchange(&mut self, batch: Vec<ToPart>) -> Vec<Reply>;
}

/// What came of one message to one part.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Reply {
    pub part: PartId,
    pub what: ReplyKind,
}

impl Reply {
    pub fn new(part: PartId, what: ReplyKind) -> Reply {
        Reply { part, what }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplyKind {
    /// Also with [`Done::error`] given: the part itself says that it crashed. A [`Done::part`] that is not the part that was
    /// asked is a fault of the part, not of the host: `broke-contract`.
    Done(Done),
    /// Only as the answer to `start`. As the answer to `advance` it is a fault of the part: `broke-contract`.
    Refuse(Refuse),
    /// Only as the answer to `stop`. As any other answer it is a fault of the part: `broke-contract`.
    Stopped,
    /// The host noticed that the part is gone or broke the contract. `text` is for the report.
    Crashed { kind: CrashKind, text: String },
    /// Nothing came within the limit in real time, and only that. The run stops. `text` is for the report: the end of what the part wrote to
    /// standard error, or empty.
    NoAnswer { text: String },
    /// The engine's own message to this part is longer than a message may be, so it was never sent. It is no fault of the part, and
    /// nothing was waited for. The run stops. `text` names the message, its length and the limit, for the report.
    MessageTooLong { text: String },
}

impl ReplyKind {
    /// The reply for an answer of a part. An answer with an error and something beside it has broken the contract.
    pub fn of(done: Done) -> ReplyKind {
        match done.error() {
            Some(error) if !done.error_is_alone() => ReplyKind::Crashed { kind: CrashKind::BrokeContract, text: format!("{ErrorNotAlone}\n{}", error.text) },
            _ => ReplyKind::Done(done),
        }
    }
}
