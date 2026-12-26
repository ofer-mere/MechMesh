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
    /// Also with [`Done::error`] given: the part itself says that it crashed.
    Done(Done),
    Refuse(Refuse),
    Stopped,
    /// The host noticed that the part is gone or broke the contract. `text` is for the report.
    Crashed {
        kind: CrashKind,
        text: String,
    },
    /// Nothing came within the limit in real time. The run stops. `text` is for the report: the end of what the part wrote to
    /// standard error, or empty.
    NoAnswer {
        text: String,
    },
}
