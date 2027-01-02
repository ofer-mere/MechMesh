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
pub fn stuffed_bits(id: u32, data: &[u8]) -> Result<u32, BadFrame> {
    if id > LARGEST_ID {
        return Err(BadFrame::Id(id));
    }
    if data.len() > 8 {
        return Err(BadFrame::Length(data.len()));
    }
    // Start bit 0, identifier 11, remote request and two reserved bits 0, length 4: 19 bits, the first one highest. At most 98 in all
    let mut bits = u128::from(id) << 7 | data.len() as u128;
    let mut count = 19;
    for byte in data {
        bits = bits << 8 | u128::from(*byte);
        count += 8;
    }
    bits = bits << 15 | u128::from(check_sum(bits, count));
    count += 15;

    let (mut inserted, mut last, mut row) = (0, None, 0);
    for bit in (0..count).rev().map(|i| bits >> i & 1 == 1) {
        row = if last == Some(bit) { row + 1 } else { 1 };
        last = Some(bit);
        if row == 5 {
            // The inserted bit is the first one of the next row
            inserted += 1;
            (last, row) = (Some(!bit), 1);
        }
    }
    Ok(count + inserted)
}

/// The check sum over the last `count` of these bits, before any bit is inserted (Bosch, part 3.1.1, "CRC sequence"): the generator is
/// x^15 + x^14 + x^10 + x^8 + x^7 + x^4 + x^3 + 1, 0x4599 without its highest bit.
fn check_sum(bits: u128, count: u32) -> u16 {
    (0..count).rev().fold(0, |sum: u16, i| {
        let next = (bits >> i & 1 == 1) != (sum >> 14 & 1 == 1);
        (sum << 1 & 0x7FFF) ^ if next { 0x4599 } else { 0 }
    })
}
