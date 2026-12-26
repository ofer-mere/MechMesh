use crate::{Advance, Done, Refuse, Start};

/// The behaviour of a part, in the engine's process. The same data travels as messages to a part in another process, so
/// both can be tested with the same cases.
///
/// A part learns the time only from its messages. It never reads the clock of the PC, and its only luck is
/// [`Seed::for_part`](mm_types::Seed::for_part).
pub trait Part: Send {
    /// Time 0. A part whose rhythm has the offset 0 acts here for the first time.
    fn start(&mut self, start: &Start) -> Result<Turn, Refuse>;

    /// Something arrived, or the part asked to be woken now.
    fn advance(&mut self, advance: &Advance) -> Turn;

    /// The run is over. After a crash this is not called.
    fn stop(&mut self) {}
}

/// How a part ends its turn. Milestone 4 adds a question to a link ("is somebody sending?"), after which the turn goes on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Turn {
    Done(Done),
}
