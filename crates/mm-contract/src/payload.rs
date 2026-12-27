//! What a user loads into a part, as far as the engine carries it: today the list of a stand-in computer and a map of registers.

use crate::{Data, Level, OfferedCan, strict};
use mm_types::{Count, ExactDecimal, Time};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// It reaches the part in [`Start::payload`](crate::Start::payload). A behaviour that needs a payload refuses to start without it, and one that
/// has no use for the payload it gets refuses too.
///
/// **These types accept more than makes sense:** a period of 0, falling moments, a register of 0 bytes or of more than 8, an entry for a port of
/// another kind. The checker finds all of these. A behaviour that gets one all the same refuses to start, with a sentence
/// ([`Refuse`](crate::Refuse)): it never loops and never panics.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum Payload {
    /// Traffic only, not the user's code. The names of the entries are those of the project.
    StandIn {
        #[serde(deserialize_with = "strict::map")]
        entries: BTreeMap<String, StandInEntry>,
    },
    Registers(Registers),
}

/// One line of a stand-in's list. If several are due at one moment, they go in the order of their names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct StandInEntry {
    /// The part's own name of the port.
    pub port: String,
    /// None: this entry sends nothing by itself. No entry of milestone 3 is like this.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub when: Option<When>,
    pub does: StandInDoes,
}

impl StandInEntry {
    pub fn new(port: impl Into<String>, when: Option<When>, does: StandInDoes) -> StandInEntry {
        StandInEntry { port: port.into(), when, does }
    }
}

/// **All times count from the moment at which the part wakes:** [`Start::at`](crate::Start::at) + [`Start::start_offset`](crate::Start::start_offset),
/// as every other rhythm of a part, also after a restart. The times of a scenario count from 0. So with a start offset the two are
/// different clocks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum When {
    /// First at `from`, then each `period` later, as long as the moment is before `until`. **With `until` not later than `from` this entry
    /// sends nothing.** That is no fault of the part; the checker reports it to the user as an error. `period` is more than 0: see [`Payload`].
    Every {
        #[serde(rename = "period_ns")]
        period: Time,
        #[serde(rename = "from_ns")]
        from: Time,
        #[serde(rename = "until_ns", default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
        until: Option<Time>,
    },
    /// Once at each of these moments, rising.
    #[serde(rename = "at_ns")]
    At(Vec<Time>),
}

/// What an entry sends. The same data as in an [`Offer`](crate::Offer), but the stand-in counts the number of a request itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum StandInDoes {
    Bytes(Data),
    Can(OfferedCan),
    Ethernet { frame: Data },
    Request { address: u16, write: Data, read: u32 },
    Level(Level),
}

/// A device that is only a map of registers. The words are those of the key `registers` in a definition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Registers {
    /// The part's own names of the ports over which it is read.
    pub over: Vec<String>,
    pub byte_order: ByteOrder,
    /// How many addresses the device goes on after each byte that is read, and after each that is written.
    pub reads: Step,
    pub writes: Step,
    /// How many bytes one address is long, highest first: 1 to 4.
    pub bytes_per_address: u8,
    /// What the device does with an address that no register has.
    pub unmapped: Unmapped,
    #[serde(deserialize_with = "strict::map")]
    pub map: BTreeMap<String, Register>,
}

impl Registers {
    /// One byte for an address, addresses count up, and an unknown address is refused: the defaults of the format.
    pub fn new(over: Vec<String>, byte_order: ByteOrder, map: BTreeMap<String, Register>) -> Registers {
        Registers { over, byte_order, reads: Step::Next, writes: Step::Next, bytes_per_address: 1, unmapped: Unmapped::Refuse, map }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum ByteOrder {
    LowByteFirst,
    HighByteFirst,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Step {
    /// The next address.
    Next,
    /// It stays at the same address.
    One,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Unmapped {
    /// Reads as zero, and a write is ignored.
    Zero,
    /// The byte is refused.
    Refuse,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Register {
    pub address: u32,
    /// In bytes.
    pub size: u8,
    pub signed: bool,
    pub access: Access,
    /// What it holds after a start, as the raw number. At most 2^53, so a register of 8 bytes cannot have every value here.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub reset: Option<Count>,
    /// The value is the raw number times this.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub scale: Option<ExactDecimal>,
    /// Where its value comes from. None: from `reset` and what was written.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub from: Option<ValueFrom>,
}

impl Register {
    /// Without a sign, a reset value, a scale and a source.
    pub fn new(address: u32, size: u8, access: Access) -> Register {
        Register { address, size, signed: false, access, reset: None, scale: None, from: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Access {
    Read,
    Write,
    ReadWrite,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ValueFrom {
    /// The part's setting of this name, as it is now.
    Setting(String),
    /// The behaviour gives it.
    Code,
}
