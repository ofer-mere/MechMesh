//! Seeded luck: rule 1 of the exact rules.
//!
//! Nothing here is "the next random number". Each number is computed from what it is about: the seed, the link, the
//! decision, the sender and the count of the item. So the order in which things are decided cannot change it.
//! A change of the method is a new format, and then the first field of the text changes too.

use crate::time::ExactDecimal;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;

const METHOD: &str = "mechmesh-luck-1";

/// The seed of a project: a whole number of any length, as decimal text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Seed(String);

/// Not a whole number in plain decimal digits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadSeed(String);

impl fmt::Display for BadSeed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the seed {:?} is not a whole number in decimal digits, without zeros in front", self.0)
    }
}
impl std::error::Error for BadSeed {}

impl TryFrom<String> for Seed {
    type Error = BadSeed;
    fn try_from(text: String) -> Result<Seed, BadSeed> {
        let digits = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
        if digits && (text == "0" || !text.starts_with('0')) { Ok(Seed(text)) } else { Err(BadSeed(text)) }
    }
}
impl From<Seed> for String {
    fn from(s: Seed) -> String {
        s.0
    }
}
impl From<u64> for Seed {
    fn from(n: u64) -> Seed {
        Seed(n.to_string())
    }
}

/// The name of a part's draw holds something else than `a-z`, `0-9` and `_`. A line feed in it would shift the fields of the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadDrawName(String);

impl fmt::Display for BadDrawName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} cannot name a random number. Use only a-z, 0-9 and _", self.0)
    }
}
impl std::error::Error for BadDrawName {}

impl Seed {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The number for one decision of a link about one item.
    ///
    /// `from` is the sending port, `robot3/gps.uart`. `count` is the sender's own count from 0; on a serial link it counts
    /// bytes. `to` is the receiving port, and it is given only where each receiver has its own luck.
    /// The names come from a checked project and hold no line feed.
    pub fn for_link(&self, link: &str, decision: &str, from: &str, count: u64, to: Option<&str>) -> Draw {
        let mut text = format!("{METHOD}\n{}\n{link}\n{decision}\n{from}\n{count}", self.0);
        if let Some(to) = to {
            text.push('\n');
            text.push_str(to);
        }
        Draw::of(&text)
    }

    /// The number of a part's own draw `name`, for example `noise`, in its first life; `count` goes up from 0 for each name.
    pub fn for_part(&self, part: &str, name: &str, count: u64) -> Result<Draw, BadDrawName> {
        self.for_life(part, 0, name, count)
    }

    /// The same for a part that was started again: `life` is 0 at the first start and goes up by 1 with each further one. A part that is
    /// started again has other luck, not the same once more. In the text of rule 1 the part is then `component/<part>#<life>`.
    ///
    /// The start offset of a part always comes from its first life: a restart does not change its rhythm.
    pub fn for_life(&self, part: &str, life: u64, name: &str, count: u64) -> Result<Draw, BadDrawName> {
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
            return Err(BadDrawName(name.into()));
        }
        let life = if life == 0 { String::new() } else { format!("#{life}") };
        Ok(Draw::of(&format!("{METHOD}\n{}\ncomponent/{part}{life}\n{name}\n\n{count}", self.0)))
    }
}

/// One random number, evenly spread over all 64-bit numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Draw(u64);

impl Draw {
    fn of(text: &str) -> Draw {
        let hash = Sha256::digest(text.as_bytes());
        Draw(hash.iter().take(8).fold(0, |n, byte| n << 8 | u64::from(*byte)))
    }

    pub fn number(self) -> u64 {
        self.0
    }

    /// Does it happen, if it happens to this share of all items?
    pub fn hits(self, share: Share) -> bool {
        u128::from(self.0) < share.threshold
    }

    /// A whole number from 0 to `limit` - 1 (0 if the limit is 0): `floor(N * limit / 2^64)`.
    pub fn below(self, limit: u64) -> u64 {
        ((u128::from(self.0) * u128::from(limit)) >> 64) as u64
    }
}

/// A share from 0 to 1, for example a loss of 0.05, ready to be compared exactly with a [`Draw`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Share {
    /// `floor(share * 2^64)`. It is 2^64 for a share of 1, so it needs more than 64 bits.
    threshold: u128,
}

/// A share below 0 or above 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadShare(ExactDecimal);

impl fmt::Display for BadShare {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a share must lie between 0 and 1, and {} does not", self.0)
    }
}
impl std::error::Error for BadShare {}

impl Share {
    pub const NONE: Share = Share { threshold: 0 };

    pub fn new(share: ExactDecimal) -> Result<Share, BadShare> {
        let (digits, places) = share.parts();
        let whole = 10u128.pow(places);
        let digits = u128::try_from(digits).ok().filter(|d| *d <= whole).ok_or(BadShare(share))?;
        // Long division, one bit after the other: digits * 2^64 does not fit into 128 bits.
        let (mut threshold, mut rest) = (digits / whole, digits % whole);
        for _ in 0..64 {
            rest *= 2;
            threshold = threshold * 2 + rest / whole;
            rest %= whole;
        }
        Ok(Share { threshold })
    }

    /// `floor(share * 2^64)`: a draw below it is hit.
    pub fn threshold(self) -> u128 {
        self.threshold
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn share(t: &str) -> Share {
        Share::new(ExactDecimal::parse(t).unwrap()).unwrap()
    }

    #[test]
    fn the_numbers_of_rule_1() {
        let seed = Seed::from(1);
        let n = |count, to| seed.for_link("air", "loss", "a.r", count, to).number();
        assert_eq!([n(0, None), n(1, None)], [13092691089538144399, 7777106258274551419]);
        assert_eq!([n(0, Some("c.r")), n(1, Some("c.r"))], [5034225625077965958, 10403891273322975762]);
        assert_ne!(Seed::from(2).for_link("air", "loss", "a.r", 0, None).number(), n(0, None));
    }

    #[test]
    fn the_numbers_of_parts() {
        let seed = Seed::from(1);
        let n = |part, name, count| seed.for_part(part, name, count).unwrap().number();
        assert_eq!(n("gps", "start_offset", 0), 4470327418856133984);
        assert_eq!([n("robot1/gps", "noise", 0), n("robot1/gps", "noise", 1)], [327401321996458404, 2094298707309195568]);
        for bad in ["", "a\nb", "Noise", "a b", "a-b", "\u{e4}"] {
            assert!(seed.for_part("gps", bad, 0).is_err(), "{bad:?}");
        }
    }

    /// The numbers were computed with sha256sum from the text of rule 1.
    #[test]
    fn each_life_has_its_own_luck() {
        let seed = Seed::from(1);
        let n = |life| seed.for_life("robot1/gps", life, "noise", 0).unwrap().number();
        assert_eq!(n(0), seed.for_part("robot1/gps", "noise", 0).unwrap().number());
        assert_eq!([n(1), n(2)], [13113280969472065891, 16641151597701496287]);
    }

    #[test]
    fn shares_are_compared_exactly() {
        assert_eq!(share("0.05").threshold(), 922337203685477580);
        assert_eq!([share("0").threshold(), share("0.5").threshold(), share("1").threshold()], [0, 1 << 63, 1 << 64]);
        assert_eq!(share("0.9999999999999999999999999999").threshold(), (1 << 64) - 1);
        let (edge, below) = (Draw(922337203685477580), Draw(922337203685477579));
        assert_eq!([edge.hits(share("0.05")), below.hits(share("0.05"))], [false, true]);
        assert_eq!([Draw(0).hits(share("0")), Draw(u64::MAX).hits(share("1"))], [false, true]);
        for bad in ["-0.1", "1.0000000001", "5"] {
            assert!(Share::new(ExactDecimal::parse(bad).unwrap()).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_draw_below_a_limit() {
        // The start offset of design section 3, with a largest offset of 10 ms
        assert_eq!(Draw(4470327418856133984).below(10_000_000), 2_423_369);
        assert_eq!([Draw(u64::MAX).below(10), Draw(0).below(10), Draw(5).below(0)], [9, 0, 0]);
    }

    #[test]
    fn a_seed_is_plain_digits() {
        assert!(Seed::try_from("123456789012345678901234567890".to_string()).is_ok());
        for bad in ["", "-1", "01", "1.0", "1\n", "0x1"] {
            assert!(Seed::try_from(bad.to_string()).is_err(), "{bad:?}");
        }
    }
}
