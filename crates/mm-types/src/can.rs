//! How many bits a CAN frame has on the wire. Only classic frames with a short identifier (11 bits).

use std::fmt;

/// The bits after the check sum, which are never stuffed: end of the check sum 1, acknowledge 2, end of frame 7. The pause of
/// [`PAUSE_BITS`] is not among them.
pub const TAIL_BITS: u32 = 10;

/// The bits after a frame in which the bus is not free yet.
pub const PAUSE_BITS: u32 = 3;

/// The largest identifier of 11 bits.
pub const LARGEST_ID: u32 = 0x7FF;

/// What cannot be a classic CAN data frame with a short identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadFrame {
    /// Above [`LARGEST_ID`].
    Id(u32),
    /// More than 8 bytes.
    Length(usize),
}

impl fmt::Display for BadFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BadFrame::Id(id) => write!(f, "the identifier {id} is larger than {LARGEST_ID}, the largest one of 11 bits"),
            BadFrame::Length(n) => write!(f, "a CAN frame carries at most 8 bytes, not {n}"),
        }
    }
}
impl std::error::Error for BadFrame {}

/// The bits from the start bit to the end of the check sum, **with the stuff bits** that this content needs. It is computed bit by bit,
/// because after five equal bits a sender adds one of the other kind, and that depends on the content and on its check sum.
///
/// The whole frame has [`TAIL_BITS`] more, and the bus is free again [`PAUSE_BITS`] after that.
pub fn stuffed_bits(_id: u32, _data: &[u8]) -> Result<u32, BadFrame> {
    todo!("milestone 3, the package of the CAN bus")
}
