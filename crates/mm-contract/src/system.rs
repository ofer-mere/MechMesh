use crate::{Asked, BodySpec, Payload, PortName, Value, strict};
use mm_types::serial::BadBaud;
use mm_types::serial::half_bits;
use mm_types::{Baud, BitRate, Count, ExactDecimal, Seed, Time, span};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::num::NonZeroU32;

/// The largest start offset in milestone 1: 10 ms. It is a choice, not a fact about devices.
pub const LARGEST_START_OFFSET_NS: u32 = 10_000_000;

/// How long a script takes to act if the project does not say it: 1 ms. It is a choice, not a fact about people or programs.
pub const SCRIPT_REACTION_NS: u64 = 1_000_000;

/// The project as it runs. Plain data: the session builds it, the engine reads it, and it stands in the `run` record.
///
/// It holds no folder of the user and nothing about the PC, so that equal projects give equal recordings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct System {
    /// Every body of the project, sorted by name. The engine does nothing with them: they stand here so that two runs with different
    /// paths have different recordings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bodies: Vec<BodySpec>,
    /// The last moment, at most [`LONGEST_RUN`](mm_types::LONGEST_RUN). It is worked through completely (rule 10.5).
    #[serde(deserialize_with = "strict::end")]
    pub end: Time,
    /// What the project file or the generated scenario asks for, with full names and always with a moment. The order: by moment, then by the
    /// full name of the thing that is changed (`can.disturbed`, `left.can.answer_delay`; for a cut the link, for power the part, for a plug the
    /// port, for a note its text), then by the word of the verb, then by the sender for which a value counts: one for all senders first, then by
    /// its name ([`Verb::order`](crate::Verb::order)). The engine does not read this list: its events come from an [`EventSource`](crate::EventSource) that was made from it. What a script or
    /// a person asks for during the run is not here, but in the `asked` records.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<Asked>,
    /// The parts that may crash without making the run fail (`expect_crash` of the scenario), as [`PartSpec::name`]
    /// writes them. They *may*: a run in which none of them crashes passes too. The engine reads this for its verdict.
    #[serde(deserialize_with = "strict::names")]
    pub expect_crash: BTreeSet<String>,
    pub largest_start_offset_ns: Count,
    /// Sorted by name.
    pub links: Vec<LinkSpec>,
    /// Sorted by name.
    pub parts: Vec<PartSpec>,
    pub project: String,
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub scenario: Option<String>,
    /// `time.script_reaction` of the project, at least 1 ns: what a script asks for takes effect this long after the instant of which it was
    /// told, see [`EventSource::add`](crate::EventSource::add). Left out if it is [`SCRIPT_REACTION_NS`]. A hand action does not wait for it.
    #[serde(rename = "script_reaction_ns", default = "script_reaction", deserialize_with = "strict::above_zero", skip_serializing_if = "is_script_reaction")]
    pub script_reaction: Time,
    pub seed: Seed,
}

fn script_reaction() -> Time {
    Time::new(SCRIPT_REACTION_NS).unwrap_or(Time::MAX)
}

fn is_script_reaction(t: &Time) -> bool {
    *t == script_reaction()
}

impl System {
    /// A system without parts, links and expected crashes, with the largest start offset of [`LARGEST_START_OFFSET_NS`] and the script reaction
    /// of [`SCRIPT_REACTION_NS`].
    pub fn new(project: impl Into<String>, seed: Seed, end: Time) -> System {
        System {
            bodies: vec![],
            end,
            events: vec![],
            expect_crash: BTreeSet::new(),
            largest_start_offset_ns: LARGEST_START_OFFSET_NS.into(),
            links: vec![],
            parts: vec![],
            project: project.into(),
            scenario: None,
            script_reaction: script_reaction(),
            seed,
        }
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
    /// None: the part has only ports, and is silent in a run. It gets no message at all, also no `start` and no `stop`.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub behaviour: Option<BehaviourRef>,
    /// Its type, `core/line-sensor`.
    pub kind: String,
    /// Settings that a link must hear too, with the ports whose links hear them: see [`Does`](crate::Does). Empty in milestone 3.
    #[serde(default, deserialize_with = "strict::map", skip_serializing_if = "BTreeMap::is_empty")]
    pub link_settings: BTreeMap<String, Vec<PortName>>,
    #[serde(deserialize_with = "strict::map")]
    pub messages: BTreeMap<String, MessageSpec>,
    /// The full name, `robot3/gps`.
    pub name: String,
    /// What the user loads into it. It goes into every `start` of this part.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub payload: Option<Payload>,
    #[serde(deserialize_with = "strict::map")]
    pub ports: BTreeMap<String, PortSpec>,
    /// False: it has no power at the beginning. It gets no `start` at 0, and its links are told before anything is sent. Left out if true.
    #[serde(default = "strict::yes", skip_serializing_if = "strict::is_true")]
    pub powered: bool,
    #[serde(deserialize_with = "strict::map")]
    pub settings: BTreeMap<String, Value>,
    /// Its rhythm starts this long after 0 (rule 10.4).
    pub start_offset: Time,
}

impl PartSpec {
    /// With power, and without everything else.
    pub fn new(name: impl Into<String>, kind: impl Into<String>, behaviour: Option<BehaviourRef>) -> PartSpec {
        PartSpec {
            behaviour,
            kind: kind.into(),
            link_settings: BTreeMap::new(),
            messages: BTreeMap::new(),
            name: name.into(),
            payload: None,
            ports: BTreeMap::new(),
            powered: true,
            settings: BTreeMap::new(),
            start_offset: Time::ZERO,
        }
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
    /// Whether a link ends here. [`LinkSpec::ends`] decides this, and the mark repeats it for the part. The engine refuses a
    /// system in which the two differ.
    pub connected: bool,
    /// What only this kind of port has. It is here **whether a link ends at the port or not:** the side of the part needs the clock of a port
    /// without a link, see [`Line::unanswered`]. None: the kind has no such facts, or the project and the definitions do not give them.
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

/// The facts that only one kind of port has. The seam for radios and all others.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Line {
    Serial(SerialLine),
    Can(CanLine),
    Ethernet(EthernetLine),
    I2c(I2cLine),
    Signal(SignalLine),
}

/// How a request ends to which nobody answers, counted from the moment at which it was asked. From [`Line::unanswered`].
///
/// **Who uses it.** A link, for "no such device" and for a second request of one port. And the side of the part, for a port that no link joins
/// or whose plug is out: then no link says anything, and the part ends the request itself, with its own wake. Both take the times from
/// here, so a part cannot tell an unconnected port from a bus without devices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Unanswered {
    /// [`Status::NoAddress`](crate::Status::NoAddress) comes this long after the request, or after the plug was pulled if the request waited
    /// then or was on the bus. Never 0, at least 1 ns: a part that asks again at once would never leave the instant.
    pub no_address: Time,
    /// [`Status::QueueFull`](crate::Status::QueueFull) comes this long after a second request of one port while the first one has not ended.
    pub queue_full: Time,
}

impl Line {
    /// None: this kind of port cannot ask, it is not the one that asks, or nobody gave it a clock. A part that asks there all the same is at
    /// fault.
    ///
    /// I2C: 11 periods of the port's clock (start, eight bits, the missing answer, stop), and 1 us.
    pub fn unanswered(&self) -> Option<Unanswered> {
        match self {
            Line::I2c(I2cLine { role: BusRole::Controller, clock: Some(clock), .. }) => {
                // Only a clock above 11 GHz gives 0 here
                let periods = span(11, *clock).and_then(|ns| Time::new(ns.max(1)));
                Some(Unanswered { no_address: periods.unwrap_or(Time::MAX), queue_full: Time::new(1_000).unwrap_or(Time::MAX) })
            }
            _ => None,
        }
    }
}

/// The settings of a CAN port.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct CanLine {
    pub bitrate: BitRate,
    /// How many frames can wait in this port, the one on the wire included.
    pub longest_queue: Count,
}

impl CanLine {
    pub fn new(bitrate: BitRate, longest_queue: Count) -> CanLine {
        CanLine { bitrate, longest_queue }
    }
}

/// The settings of an Ethernet socket. Nobody reads `address`, `prefix` and `gateway` in milestone 3.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct EthernetLine {
    pub rate: BitRate,
    /// How many bytes of frames can wait in this socket, the one on the wire included until its last bit has left. Exactly this many are
    /// allowed. Counted is the frame as the part gave it. None: no limit.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub queue_bytes: Option<Count>,
    /// Six pairs of the digits 0-9 and a-f with `:` between them: `02:1b:00:3c:4d:5e`. The checker judges it, this type does not.
    pub mac: String,
    /// An IP address as text, without the prefix: `192.168.0.7`.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// 0 to 32.
    #[serde(default, deserialize_with = "strict::prefix", skip_serializing_if = "Option::is_none")]
    pub prefix: Option<u8>,
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub gateway: Option<String>,
}

impl EthernetLine {
    /// Without a limit of the queue and without an address.
    pub fn new(rate: BitRate, mac: impl Into<String>) -> EthernetLine {
        EthernetLine { rate, queue_bytes: None, mac: mac.into(), address: None, prefix: None, gateway: None }
    }
}

/// The settings of a port on a bus of requests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct I2cLine {
    pub role: BusRole,
    /// The address of a device, 7 bits. A controller has none.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub address: Option<u16>,
    /// The clock that a controller gives. A device has none: it takes that of the asker.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub clock: Option<BitRate>,
    /// This device makes every asker wait this long, on top of [`OfferedResponse::hold_ns`](crate::OfferedResponse::hold_ns). An event can
    /// change it: the link gets [`LinkChange::PortValue`](crate::LinkChange::PortValue) with the key `answer_delay`.
    pub answer_delay_ns: Count,
}

impl I2cLine {
    pub fn controller(clock: BitRate) -> I2cLine {
        I2cLine { role: BusRole::Controller, address: None, clock: Some(clock), answer_delay_ns: Count::ZERO }
    }

    pub fn target(address: u16) -> I2cLine {
        I2cLine { role: BusRole::Target, address: Some(address), clock: None, answer_delay_ns: Count::ZERO }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum BusRole {
    /// It asks.
    Controller,
    /// It is asked.
    Target,
}

/// The settings of a pin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct SignalLine {
    pub role: PinRole,
    /// What a reader sees when nothing drives the wire. None: it sees [`Level::Open`](crate::Level::Open).
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub pull: Option<Pull>,
    /// This input stops something, and at this level.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub stops_at: Option<StopsAt>,
}

impl SignalLine {
    /// Without a pull, and it stops nothing.
    pub fn new(role: PinRole) -> SignalLine {
        SignalLine { role, pull: None, stops_at: None }
    }
}

/// The program that builds the system has already decided what a pin with the role `both` does in this run, so there is no third case.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum PinRole {
    Output,
    Input,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Pull {
    Up,
    Down,
}

/// The level at which an input stops something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum StopsAt {
    High,
    Low,
}

/// The settings of a serial port. Its fields are private, so a port with impossible settings cannot exist: neither built
/// nor read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SerialLineAsRead")]
pub struct SerialLine {
    baud: Baud,
    data_bits: u8,
    parity: Parity,
    half_stop_bits: u8,
    longest_piece_ns: Count,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SerialLineAsRead {
    baud: u64,
    data_bits: u8,
    parity: Parity,
    half_stop_bits: u8,
    longest_piece_ns: Count,
}

impl TryFrom<SerialLineAsRead> for SerialLine {
    type Error = BadLine;
    fn try_from(l: SerialLineAsRead) -> Result<SerialLine, BadLine> {
        SerialLine::new(l.baud, l.data_bits, l.parity, l.half_stop_bits, l.longest_piece_ns)
    }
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
    /// 0, or above 10^9 bit/s.
    Speed(BadBaud),
    DataBits(u8),
    StopBits(u8),
}

impl fmt::Display for BadLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BadLine::Speed(e) => e.fmt(f),
            BadLine::DataBits(n) => write!(f, "a serial port has 5 to 9 data bits, not {n}"),
            BadLine::StopBits(n) => write!(f, "a serial port has 1, 1.5 or 2 stop bits, not {}", f32::from(*n) / 2.0),
        }
    }
}
impl std::error::Error for BadLine {}

impl SerialLine {
    pub fn new(baud: u64, data_bits: u8, parity: Parity, half_stop_bits: u8, longest_piece_ns: Count) -> Result<SerialLine, BadLine> {
        let baud = Baud::new(baud).map_err(BadLine::Speed)?;
        if !(5..=9).contains(&data_bits) {
            return Err(BadLine::DataBits(data_bits));
        }
        if !(2..=4).contains(&half_stop_bits) {
            return Err(BadLine::StopBits(half_stop_bits));
        }
        Ok(SerialLine { baud, data_bits, parity, half_stop_bits, longest_piece_ns })
    }

    pub fn baud(&self) -> Baud {
        self.baud
    }

    /// 5 to 9.
    pub fn data_bits(&self) -> u8 {
        self.data_bits
    }

    pub fn parity(&self) -> Parity {
        self.parity
    }

    /// 2, 3 or 4: one, one and a half, or two stop bits.
    pub fn half_stop_bits(&self) -> u8 {
        self.half_stop_bits
    }

    /// This port's own limit (rule 5.5). On a cable the smaller one of the two ends counts, for both directions.
    pub fn longest_piece_ns(&self) -> Count {
        self.longest_piece_ns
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
    /// How the generated scenario breaks this link and what it looks at. From the definition of the link type; only `mm-scenario` reads it.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub break_test: Option<BreakTest>,
    /// `delay`, `loss` and so on, as the project sets them.
    #[serde(deserialize_with = "strict::map")]
    pub conditions: BTreeMap<String, Value>,
    /// Who is on this link. This list decides it, and [`PortSpec::connected`] must agree: the engine refuses a system in
    /// which the two differ. The facts of each port are found with [`System::port`].
    pub ends: Vec<PortName>,
    /// Its type, `core/serial-cable`.
    pub kind: String,
    /// The full name.
    pub name: String,
    /// Its ports send again by themselves what was lost by a cut. From the definition of the link type, which is the only source: the
    /// link gives it back in [`LinkFacts::sends_again`](crate::LinkFacts::sends_again), or is refused if it does not do it. Left out if false.
    #[serde(default, skip_serializing_if = "strict::is_false")]
    pub sends_again: bool,
    #[serde(deserialize_with = "strict::map")]
    pub settings: BTreeMap<String, Value>,
    /// The delay of the link type, before the condition `delay`. 0 is refused before the run, whatever the condition adds.
    pub smallest_delay_ns: Count,
}

impl LinkSpec {
    pub fn new(name: impl Into<String>, kind: impl Into<String>, behaviour: impl Into<String>, smallest_delay_ns: Count, ends: Vec<PortName>) -> LinkSpec {
        LinkSpec {
            behaviour: behaviour.into(),
            break_test: None,
            conditions: BTreeMap::new(),
            ends,
            kind: kind.into(),
            name: name.into(),
            sends_again: false,
            settings: BTreeMap::new(),
            smallest_delay_ns,
        }
    }
}

/// How the generated scenario breaks a link of this type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct BreakTest {
    /// None: this type cannot be slowed, and that part of the test is left out.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub slow: Option<Slow>,
    /// A counter or an output of the link that only rises.
    pub shows: String,
    pub rises: Rises,
}

impl BreakTest {
    /// Without a way to slow it, and `shows` rises while the link works.
    pub fn new(shows: impl Into<String>) -> BreakTest {
        BreakTest { slow: None, shows: shows.into(), rises: Rises::WhileWorking }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum Slow {
    /// A condition or a fault of the link. `written`: `to` as the definition writes it, `5%`. It becomes the word `to` in
    /// [`Asked::written`](crate::Asked::written) of the generated event.
    Set { key: String, to: Value, written: String },
    /// A port value. `ports`: every port of this link that can have it, by the definitions, in the order of their names. Whoever makes the
    /// [`System`] fills it, because nothing else in here says which ports they are. Empty: this link cannot be slowed.
    EachPort { key: String, to: Value, written: String, ports: Vec<PortName> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Rises {
    WhileWorking,
    /// A wire that says nothing by itself, but whose cut and repair a reader sees.
    AtCutAndRepair,
}
