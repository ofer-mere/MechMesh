use crate::{PortName, Value, strict};
use mm_types::serial::half_bits;
use mm_types::{ExactDecimal, Seed, Time};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::num::{NonZeroU32, NonZeroU64};

/// The largest start offset in milestone 1: 10 ms. It is a choice, not a fact about devices.
pub const LARGEST_START_OFFSET_NS: u64 = 10_000_000;

/// The project as it runs. Plain data: the session builds it, the engine reads it, and it stands in the `run` record.
///
/// It holds no folder of the user and nothing about the PC, so that equal projects give equal recordings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct System {
    /// The last moment. It is worked through completely (rule 10.5).
    pub end: Time,
    pub largest_start_offset_ns: u64,
    /// Sorted by name.
    pub links: Vec<LinkSpec>,
    /// Sorted by name.
    pub parts: Vec<PartSpec>,
    pub project: String,
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub scenario: Option<String>,
    pub seed: Seed,
}

impl System {
    /// A system without parts and links, with the largest start offset of [`LARGEST_START_OFFSET_NS`].
    pub fn new(project: impl Into<String>, seed: Seed, end: Time) -> System {
        System { end, largest_start_offset_ns: LARGEST_START_OFFSET_NS, links: vec![], parts: vec![], project: project.into(), scenario: None, seed }
    }

    /// The facts of a port, by its full name.
    pub fn port(&self, name: &PortName) -> Option<&PortSpec> {
        self.parts.iter().find(|p| p.name == name.part())?.ports.get(name.port())
    }
}

/// One part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct PartSpec {
    /// None: the part has only ports, and is silent in a run.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub behaviour: Option<BehaviourRef>,
    /// Its type, `core/line-sensor`.
    pub kind: String,
    #[serde(deserialize_with = "strict::map")]
    pub messages: BTreeMap<String, MessageSpec>,
    /// The full name, `robot3/gps`.
    pub name: String,
    #[serde(deserialize_with = "strict::map")]
    pub ports: BTreeMap<String, PortSpec>,
    #[serde(deserialize_with = "strict::map")]
    pub settings: BTreeMap<String, Value>,
    /// Its rhythm starts this long after 0 (rule 10.4).
    pub start_offset: Time,
}

impl PartSpec {
    pub fn new(name: impl Into<String>, kind: impl Into<String>, behaviour: Option<BehaviourRef>) -> PartSpec {
        PartSpec { behaviour, kind: kind.into(), messages: BTreeMap::new(), name: name.into(), ports: BTreeMap::new(), settings: BTreeMap::new(), start_offset: Time::ZERO }
    }
}

/// Which code a part runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct BehaviourRef {
    pub code: Code,
    pub library: String,
    pub name: String,
}

impl BehaviourRef {
    pub fn new(library: impl Into<String>, name: impl Into<String>, code: Code) -> BehaviourRef {
        BehaviourRef { code, library: library.into(), name: name.into() }
    }
}

/// Where the code of a behaviour comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Code {
    /// Compiled into the program.
    BuiltIn,
    /// Files of a library. The fingerprint covers all files of the behaviour's folder, as 64 hexadecimal digits.
    Files { sha256: String },
}

/// What a part says over a port.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct MessageSpec {
    pub port: String,
    pub protocol: String,
    /// Name of a message to its rate, in messages a second.
    #[serde(deserialize_with = "strict::map")]
    pub sends: BTreeMap<String, ExactDecimal>,
}

impl MessageSpec {
    pub fn new(port: impl Into<String>, protocol: impl Into<String>) -> MessageSpec {
        MessageSpec { port: port.into(), protocol: protocol.into(), sends: BTreeMap::new() }
    }
}

/// The facts of one port.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct PortSpec {
    /// The kind of port in the project file, `uart`.
    pub class: String,
    pub connected: bool,
    /// What only this kind of port has.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub line: Option<Line>,
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
}

impl PortSpec {
    pub fn new(class: impl Into<String>, connected: bool, line: Option<Line>) -> PortSpec {
        PortSpec { class: class.into(), connected, line, protocol: None }
    }
}

/// The facts that only one kind of port has. The seam for CAN, I2C, signals and radios.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Line {
    Serial(SerialLine),
}

/// The settings of a serial port.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct SerialLine {
    pub baud: NonZeroU64,
    pub data_bits: u8,
    pub parity: Parity,
    /// 2, 3 or 4: one, one and a half, or two stop bits.
    pub half_stop_bits: u8,
    /// This port's own limit (rule 5.5). On a cable the smaller one of the two ends counts, for both directions.
    pub longest_piece_ns: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Parity {
    None,
    Even,
    Odd,
}

/// A serial port cannot have these settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadLine {
    NoSpeed,
    DataBits(u8),
    StopBits(u8),
}

impl fmt::Display for BadLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BadLine::NoSpeed => f.write_str("a serial port needs a speed above 0"),
            BadLine::DataBits(n) => write!(f, "a serial port has 5 to 9 data bits, not {n}"),
            BadLine::StopBits(n) => write!(f, "a serial port has 1, 1.5 or 2 stop bits, not {}", f32::from(*n) / 2.0),
        }
    }
}
impl std::error::Error for BadLine {}

impl SerialLine {
    pub fn new(baud: u64, data_bits: u8, parity: Parity, half_stop_bits: u8, longest_piece_ns: u64) -> Result<SerialLine, BadLine> {
        let baud = NonZeroU64::new(baud).ok_or(BadLine::NoSpeed)?;
        if !(5..=9).contains(&data_bits) {
            return Err(BadLine::DataBits(data_bits));
        }
        if !(2..=4).contains(&half_stop_bits) {
            return Err(BadLine::StopBits(half_stop_bits));
        }
        Ok(SerialLine { baud, data_bits, parity, half_stop_bits, longest_piece_ns })
    }

    /// The length of one byte on the wire.
    pub fn half_bits(&self) -> NonZeroU32 {
        half_bits(self.data_bits, self.parity != Parity::None, self.half_stop_bits)
    }
}

/// One link.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct LinkSpec {
    /// The name in the list of built-in links, `serial-wire`.
    pub behaviour: String,
    /// `delay`, `loss` and so on, as the project sets them.
    #[serde(deserialize_with = "strict::map")]
    pub conditions: BTreeMap<String, Value>,
    /// The facts of each port are found with [`System::port`].
    pub ends: Vec<PortName>,
    /// Its type, `core/serial-cable`.
    pub kind: String,
    /// The full name.
    pub name: String,
    #[serde(deserialize_with = "strict::map")]
    pub settings: BTreeMap<String, Value>,
    /// The delay of the link type, before the condition `delay`.
    pub smallest_delay_ns: u64,
}

impl LinkSpec {
    pub fn new(name: impl Into<String>, kind: impl Into<String>, behaviour: impl Into<String>, smallest_delay_ns: u64, ends: Vec<PortName>) -> LinkSpec {
        LinkSpec { behaviour: behaviour.into(), conditions: BTreeMap::new(), ends, kind: kind.into(), name: name.into(), settings: BTreeMap::new(), smallest_delay_ns }
    }
}
