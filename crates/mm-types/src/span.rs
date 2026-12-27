//! How long bits take on a wire, in whole nanoseconds.

use crate::time::TooLate;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::num::NonZeroU64;

/// The speed of a bus or a cable in whole bits a second: 1 to 10^12. The upper limit is a choice of MechMesh, not a fact about cables.
///
/// The speed of a serial line is a [`Baud`](crate::Baud), which has a lower limit of its own kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct BitRate(NonZeroU64);

/// 0 bit/s, or more than 10^12.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadBitRate(pub u64);

impl fmt::Display for BadBitRate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bit/s is not a possible speed: it must be from 1 to {} bit/s", self.0, BitRate::LARGEST)
    }
}
impl std::error::Error for BadBitRate {}

impl BitRate {
    pub const LARGEST: u64 = 1_000_000_000_000;

    pub fn new(bits_a_second: u64) -> Result<BitRate, BadBitRate> {
        NonZeroU64::new(bits_a_second).filter(|n| n.get() <= BitRate::LARGEST).map(BitRate).ok_or(BadBitRate(bits_a_second))
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }
}
impl TryFrom<u64> for BitRate {
    type Error = BadBitRate;
    fn try_from(n: u64) -> Result<BitRate, BadBitRate> {
        BitRate::new(n)
    }
}
impl From<BitRate> for u64 {
    fn from(r: BitRate) -> u64 {
        r.get()
    }
}

/// The time of `bits` bits at `rate`, in whole nanoseconds, rounded down: `floor(bits * 10^9 / rate)`.
///
/// **One division, at the end** (rule 5.1). So never add up the times of single bits or bytes: count the bits from one fixed beginning, and
/// ask once. The end of the fifth byte of a row is `begin + span(40, rate)`, not five times `span(8, rate)`.
///
/// 128-bit whole numbers inside, so nothing overflows. An error if the result is larger than the largest [`Time`](crate::Time).
pub fn span(_bits: u64, _rate: BitRate) -> Result<u64, TooLate> {
    todo!("milestone 3, the package of the CAN bus")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_speed_is_from_1_to_the_limit() {
        assert_eq!(BitRate::new(500_000).map(BitRate::get), Ok(500_000));
        assert_eq!(BitRate::new(BitRate::LARGEST).map(BitRate::get), Ok(BitRate::LARGEST));
        assert_eq!([BitRate::new(0), BitRate::new(BitRate::LARGEST + 1)], [Err(BadBitRate(0)), Err(BadBitRate(BitRate::LARGEST + 1))]);
    }
}
