use crate::strict;
use mm_types::serial::Run;
use mm_types::{Baud, Count, Time};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::num::NonZeroU32;

/// One thing that a part sends. It holds only what the part decides. When it leaves and arrives is the business of the
/// link: see [`Item`]. So a part cannot give a time, and a link never has to ask whether to believe one.
///
/// The seam for new kinds: a frame, a level, a question, a transmission on air. A link refuses a kind that it cannot
/// carry with [`LinkError::WrongItem`](crate::LinkError::WrongItem).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Offer {
    Bytes(Data),
}

impl Offer {
    /// Bytes for a stream. None at all is allowed, and sends nothing.
    pub fn bytes(data: impl Into<Vec<u8>>) -> Offer {
        Offer::Bytes(Data { data: data.into() })
    }

    /// How much this adds to the counters of a link: for bytes their number.
    pub fn amount(&self) -> u64 {
        match self {
            Offer::Bytes(b) => b.data.len() as u64,
        }
    }
}

/// Bytes, and nothing about their time. A message with a time here is refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Data {
    #[serde(serialize_with = "write_hex", deserialize_with = "read_hex")]
    pub data: Vec<u8>,
}

/// One thing as a link carries it: what the part sent, and the times that the link gave it. It has the same kinds as
/// [`Offer`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Item {
    Bytes(Bytes),
}

/// A piece of a stream of bytes, cut by the link.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Bytes {
    #[serde(serialize_with = "write_hex", deserialize_with = "read_hex")]
    pub data: Vec<u8>,
    /// When each byte was on the wire (rule 5.6).
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub timing: Option<Timing>,
    /// The latest moment at which the next piece can arrive. It is there exactly when more bytes wait behind this piece
    /// without a pause. A simple receiver waits until then before it calls the quiet a pause.
    ///
    /// If losses cut a piece into groups, it stands only on the last group that is left.
    #[serde(rename = "next_by_ns", default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub next_by: Option<Time>,
}

impl Bytes {
    /// A piece as a link hands it over.
    pub fn new(data: Vec<u8>, timing: Option<Timing>, next_by: Option<Time>) -> Bytes {
        Bytes { data, timing, next_by }
    }
}

/// Where a piece lies in its unbroken run of bytes. Byte `i` of the piece starts at `run().byte(first + i)`.
///
/// In a delivery the times are those at the receiver, with the delay. In a [`Sent`](crate::Sent) and a `tx` record they
/// are those at the sender.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Timing {
    /// When the first byte of the run starts.
    #[serde(rename = "run_ns")]
    pub start: Time,
    /// The number of this piece's first byte in the run, from 0.
    pub first: Count,
    /// The length of one byte on the wire. In half bits, because 1.5 stop bits exist.
    pub half_bits: NonZeroU32,
    pub baud: Baud,
}

impl Timing {
    pub fn new(run: Run, first: Count) -> Timing {
        Timing { start: run.start, first, half_bits: run.half_bits, baud: run.baud }
    }

    pub fn run(&self) -> Run {
        Run { start: self.start, half_bits: self.half_bits, baud: self.baud }
    }
}

fn write_hex<S: Serializer>(data: &[u8], s: S) -> Result<S::Ok, S::Error> {
    const DIGITS: [char; 16] = ['0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f'];
    let text: String = data.iter().flat_map(|b| [DIGITS[usize::from(b >> 4)], DIGITS[usize::from(b & 15)]]).collect();
    s.serialize_str(&text)
}

fn read_hex<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
    fn digit(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            _ => None,
        }
    }
    let text = String::deserialize(d)?;
    let pairs = text.as_bytes().chunks(2).map(|pair| match pair {
        [high, low] => Some(digit(*high)? << 4 | digit(*low)?),
        _ => None,
    });
    pairs.collect::<Option<Vec<u8>>>().ok_or_else(|| D::Error::custom("bytes are written as pairs of the digits 0-9 and a-f"))
}
