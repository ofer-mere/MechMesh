//! The arithmetic of bytes on a serial line: rule 5 of the exact rules.
//!
//! All times are computed in whole numbers from the start of an unbroken run of bytes, with one division at the end.
//! Lengths are counted in half bits, because 1.5 stop bits exist.

use crate::time::{Time, TooLate};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::num::NonZeroU32;

/// Half a bit at 1 baud lasts this long, in nanoseconds.
const HALF_BIT_NS: u128 = 500_000_000;

/// The speed of a serial line in bits a second: 1 to 10^9.
///
/// **The upper limit is a choice**, not a fact about devices. Below it two bytes never start in the same nanosecond, so a
/// cable can always ask to be woken later than now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct Baud(NonZeroU32);

/// Not a speed that can be simulated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadBaud(pub u64);

impl fmt::Display for BadBaud {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a serial port at {} bit/s cannot be simulated. Its speed must be from 1 to {} bit/s", self.0, Baud::LARGEST)
    }
}
impl std::error::Error for BadBaud {}

impl Baud {
    pub const LARGEST: u32 = 1_000_000_000;

    pub fn new(bits_a_second: u64) -> Result<Baud, BadBaud> {
        let speed = u32::try_from(bits_a_second).ok().filter(|b| *b <= Baud::LARGEST).and_then(NonZeroU32::new);
        speed.map(Baud).ok_or(BadBaud(bits_a_second))
    }

    pub const fn get(self) -> u32 {
        self.0.get()
    }
}
impl TryFrom<u64> for Baud {
    type Error = BadBaud;
    fn try_from(bits_a_second: u64) -> Result<Baud, BadBaud> {
        Baud::new(bits_a_second)
    }
}
impl From<Baud> for u64 {
    fn from(b: Baud) -> u64 {
        b.get().into()
    }
}

/// The half bits of one byte on the wire: a start bit, the data bits, the parity bit if there is one, and the stop bits.
pub fn half_bits(data_bits: u8, parity: bool, half_stop_bits: u8) -> NonZeroU32 {
    NonZeroU32::MIN.saturating_add(1 + 2 * (u32::from(data_bits) + u32::from(parity)) + u32::from(half_stop_bits))
}

/// The bytes of an unbroken run: byte `n` starts at `start + floor(n * half_bits * 10^9 / (2 * baud))`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    /// When byte 0 starts. For a receiver this is later by the delay of the link.
    pub start: Time,
    pub half_bits: NonZeroU32,
    pub baud: Baud,
}

impl Run {
    /// When byte `n` starts. That is also when byte `n - 1` ends.
    pub fn byte(&self, n: u64) -> Result<Time, TooLate> {
        self.start.after_wide(u128::from(n) * u128::from(self.half_bits.get()) * HALF_BIT_NS / u128::from(self.baud.get()))
    }

    /// The latest moment at which the next piece can arrive, if more bytes follow without a pause. `end` is the number of
    /// the first byte after this piece, and `longest` is the longest piece in bytes. Its real length is not known yet.
    pub fn next_by(&self, end: u64, longest: u64) -> Result<Time, TooLate> {
        self.byte(end.checked_add(longest).ok_or(TooLate)?)
    }
}

/// The longest piece in bytes that lasts at most `ns` nanoseconds. It is never less than one byte.
pub fn longest_piece(ns: u64, half_bits: NonZeroU32, baud: Baud) -> u64 {
    let bytes = u128::from(ns) * u128::from(baud.get()) / (u128::from(half_bits.get()) * HALF_BIT_NS);
    u64::try_from(bytes).unwrap_or(u64::MAX).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(start: u64, half_bits: u32, baud: u64) -> Run {
        Run { start: Time::new(start).unwrap(), half_bits: half_bits.try_into().unwrap(), baud: Baud::new(baud).unwrap() }
    }

    #[test]
    fn half_bits_of_line_formats() {
        assert_eq!(half_bits(8, false, 2).get(), 20);
        assert_eq!(half_bits(8, false, 3).get(), 21);
        assert_eq!(half_bits(7, true, 4).get(), 22);
    }

    #[test]
    fn a_speed_has_two_limits() {
        assert_eq!([1, 1_000_000_000].map(|b| Baud::new(b).unwrap().get()), [1, 1_000_000_000]);
        for bad in [0, 1_000_000_001, 1 << 32, u64::MAX] {
            assert_eq!(Baud::new(bad), Err(BadBaud(bad)));
        }
        // The shortest byte at the highest speed: every one starts later than the one before
        let run = run(0, half_bits(5, false, 2).get(), 1_000_000_000);
        assert_eq!([0, 1, 2].map(|n| run.byte(n).unwrap().ns()), [0, 7, 14]);
    }

    #[test]
    fn a_thousand_bytes() {
        assert_eq!(run(0, 20, 115_200).byte(1000).unwrap().ns(), 86_805_555);
        assert_eq!(run(0, 21, 115_200).byte(1000).unwrap().ns(), 91_145_833);
    }

    /// Control: engines that add up a rounded byte time get these wrong ends (rule 5, test).
    #[test]
    fn adding_up_rounded_byte_times_is_wrong() {
        let right = run(0, 20, 115_200).byte(1000).unwrap().ns();
        let one = run(0, 20, 115_200).byte(1).unwrap().ns();
        assert_eq!([(0..1000).map(|_| one).sum::<u64>(), (0..1000).map(|_| one + 1).sum()], [86_805_000, 86_806_000]);
        assert!(86_805_000 < right && right < 86_806_000);
    }

    #[test]
    fn when_the_next_piece_can_arrive() {
        // Design 2.3: the first byte at 9600, then pieces of 10 bytes at 115200, both over a delay of 1 us
        assert_eq!(run(1000, 20, 9600).next_by(1, 1).unwrap().ns(), 2_084_333);
        let r = run(1000, 20, 115_200);
        assert_eq!([r.byte(10), r.byte(20), r.byte(25)].map(|t| t.unwrap().ns()), [869_055, 1_737_111, 2_171_138]);
        assert_eq!([r.next_by(10, 10), r.next_by(20, 10)].map(|t| t.unwrap().ns()), [1_737_111, 2_605_166]);
        assert_eq!(r.next_by(1, u64::MAX), Err(TooLate));
        assert_eq!(r.byte(u64::MAX), Err(TooLate));
    }

    #[test]
    fn the_longest_piece() {
        let longest = |ns, half_bits: u32, baud: u64| longest_piece(ns, half_bits.try_into().unwrap(), Baud::new(baud).unwrap());
        assert_eq!(longest(1_000_000, 20, 9600), 1);
        assert_eq!(longest(875_000, 20, 115_200), 10); // half of the 1.75 ms of Modbus
        assert_eq!(longest(1_000_000, 20, 115_200), 11);
        assert_eq!([longest(0, 20, 9600), longest(u64::MAX, 1, 1_000_000_000)], [1, u64::MAX]);
    }
}
