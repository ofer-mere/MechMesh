//! How many bits a CAN frame has on the wire, and which of two frames wins the bus. Only classic frames: with a short identifier (11 bits) or a long
//! one (29 bits), with data or as a remote frame, which has none and asks for some.

use std::fmt;

/// The bits after the check sum, which are never stuffed: end of the check sum 1, acknowledge 2, end of frame 7. The pause of
/// [`PAUSE_BITS`] is not among them.
pub const TAIL_BITS: u32 = 10;

/// The bits after a frame in which the bus is not free yet.
pub const PAUSE_BITS: u32 = 3;

/// The largest identifier of 11 bits.
pub const LARGEST_ID: u32 = 0x7FF;

/// The largest identifier of 29 bits.
pub const LARGEST_LONG_ID: u32 = 0x1FFF_FFFF;

/// Everything of a classic CAN frame that stands before its data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CanHead {
    /// At most [`LARGEST_ID`], or [`LARGEST_LONG_ID`] if the frame is `long`.
    pub id: u32,
    /// The identifier has 29 bits, not 11. 0x123 with 11 bits and 0x123 with 29 bits are two different identifiers.
    pub long: bool,
    /// The frame carries no data and asks for some.
    pub remote: bool,
    /// How many bytes a remote frame asks for, 0 to 8. 0 in a frame with data: its length is that of its data.
    pub asks: u8,
}

impl CanHead {
    fn check(&self) -> Result<(), BadFrame> {
        match self {
            CanHead { id, long: false, .. } if *id > LARGEST_ID => Err(BadFrame::Id(*id)),
            CanHead { id, long: true, .. } if *id > LARGEST_LONG_ID => Err(BadFrame::LongId(*id)),
            CanHead { remote: false, asks: 1.., .. } => Err(BadFrame::AsksWithData(self.asks)),
            CanHead { asks: 9.., .. } => Err(BadFrame::Asks(self.asks)),
            _ => Ok(()),
        }
    }
}

/// What cannot be a classic CAN frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadFrame {
    /// Above [`LARGEST_ID`].
    Id(u32),
    /// Above [`LARGEST_LONG_ID`].
    LongId(u32),
    /// More than 8 bytes.
    Length(usize),
    /// A remote frame with so many bytes of data.
    RemoteWithData(usize),
    /// A remote frame that asks for more than 8 bytes.
    Asks(u8),
    /// A frame that is no remote frame and asks for bytes: it would have two lengths.
    AsksWithData(u8),
}

impl fmt::Display for BadFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BadFrame::Id(id) => write!(f, "the identifier {id} is larger than {LARGEST_ID}, the largest one of 11 bits"),
            BadFrame::LongId(id) => write!(f, "the identifier {id} is larger than {LARGEST_LONG_ID}, the largest one of 29 bits"),
            BadFrame::Length(n) => write!(f, "a CAN frame carries at most 8 bytes, not {n}"),
            BadFrame::RemoteWithData(n) => write!(f, "a remote CAN frame asks for data and carries none, but this one has {n} bytes"),
            BadFrame::Asks(n) => write!(f, "a remote CAN frame can ask for at most 8 bytes, not {n}"),
            BadFrame::AsksWithData(n) => write!(f, "only a remote CAN frame asks for bytes. This one is none and asks for {n}"),
        }
    }
}
impl std::error::Error for BadFrame {}

/// [`stuffed_bits_of`] for a frame with data and an identifier of 11 bits.
pub fn stuffed_bits(id: u32, data: &[u8]) -> Result<u32, BadFrame> {
    stuffed_bits_of(&CanHead { id, long: false, remote: false, asks: 0 }, data)
}

/// The bits from the start bit to the end of the check sum, **with the stuff bits** that this content needs. It is computed bit by bit,
/// because after five equal bits a sender adds one of the other kind, and that depends on the content and on its check sum.
///
/// `data` is empty for a remote frame: the length that it asks for is on the wire, and no data.
///
/// The whole frame has [`TAIL_BITS`] more, and the bus is free again [`PAUSE_BITS`] after that.
pub fn stuffed_bits_of(head: &CanHead, data: &[u8]) -> Result<u32, BadFrame> {
    head.check()?;
    if head.remote && !data.is_empty() {
        return Err(BadFrame::RemoteWithData(data.len()));
    }
    if data.len() > 8 {
        return Err(BadFrame::Length(data.len()));
    }
    let (id, remote) = (u128::from(head.id), u128::from(head.remote));
    let length = if head.remote { u128::from(head.asks) } else { data.len() as u128 };
    // The first bit is the highest one. At most 118 in all
    let (mut bits, mut count) = if head.long {
        // Start bit 0, the first 11 bits of the identifier, 1, 1 for the long kind, the other 18, remote, two bits 0, length 4
        ((id >> 18) << 27 | 0b11 << 25 | (id & 0x3_FFFF) << 7 | remote << 6 | length, 39)
    } else {
        // Start bit 0, identifier 11, remote, 0 for the short kind, one bit 0, length 4
        (id << 7 | remote << 6 | length, 19)
    };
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

/// The place of a frame among those that begin at the same time: the lowest number wins the bus. Two frames with the same number do not notice each
/// other before the bits that follow.
///
/// It holds the bits that decide, in the order in which they are sent, because a 0 wins over a 1. With the same first 11 bits a short frame with
/// data comes before a short remote frame, and both come before every long one. The length that a remote frame asks for is sent later and does not count.
pub fn rank(head: &CanHead) -> Result<u32, BadFrame> {
    head.check()?;
    let (id, remote) = (head.id, u32::from(head.remote));
    // 32 bits. A short frame fills the lower ones with 0
    Ok(if head.long { (id >> 18) << 21 | 0b11 << 19 | (id & 0x3_FFFF) << 1 | remote } else { id << 21 | remote << 20 })
}

/// The check sum over the last `count` of these bits, before any bit is inserted (Bosch, part 3.1.1, "CRC sequence"): the generator is
/// x^15 + x^14 + x^10 + x^8 + x^7 + x^4 + x^3 + 1, 0x4599 without its highest bit.
fn check_sum(bits: u128, count: u32) -> u16 {
    (0..count).rev().fold(0, |sum: u16, i| {
        let next = (bits >> i & 1 == 1) != (sum >> 14 & 1 == 1);
        (sum << 1 & 0x7FFF) ^ if next { 0x4599 } else { 0 }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A person reads which of the six mistakes it is.
    #[test]
    fn each_mistake_has_its_own_sentence() {
        let head = CanHead { id: 1, long: false, remote: false, asks: 0 };
        for (head, data, sentence) in [
            (CanHead { id: 2048, ..head }, &[][..], "the identifier 2048 is larger than 2047, the largest one of 11 bits"),
            (CanHead { id: 1 << 29, long: true, ..head }, &[], "the identifier 536870912 is larger than 536870911, the largest one of 29 bits"),
            (head, &[0; 9], "a CAN frame carries at most 8 bytes, not 9"),
            (CanHead { remote: true, asks: 9, ..head }, &[], "a remote CAN frame can ask for at most 8 bytes, not 9"),
            (CanHead { remote: true, asks: 1, ..head }, &[0], "a remote CAN frame asks for data and carries none, but this one has 1 bytes"),
            (CanHead { asks: 1, ..head }, &[0], "only a remote CAN frame asks for bytes. This one is none and asks for 1"),
        ] {
            assert_eq!(stuffed_bits_of(&head, data).unwrap_err().to_string(), sentence);
        }
    }
}
