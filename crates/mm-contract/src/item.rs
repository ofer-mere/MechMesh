use crate::strict;
use mm_types::serial::Run;
use mm_types::{Baud, Count, Time};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::num::NonZeroU32;

/// One thing that a part sends. It holds only what the part decides. When it leaves and arrives is the business of the
/// link: see [`Item`]. So a part cannot give a time, and a link never has to ask whether to believe one.
///
/// Adding a kind (a transmission on air) is one more case here and in [`Item`]. A link refuses a kind that it cannot
/// carry with [`LinkError::AtFault`](crate::LinkError::AtFault).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Offer {
    Bytes(Data),
    /// A frame for a bus on which every port hears every frame.
    Can(OfferedCan),
    Ethernet(OfferedEthernet),
    /// What a pin puts on its wire from now on. The same level again is allowed and changes nothing.
    Level(Level),
    /// A part asks a device something.
    Request(OfferedRequest),
    /// A device says what came of a request. It must be sent in the turn in which the request arrived.
    Response(OfferedResponse),
}

impl Offer {
    /// Bytes for a stream. None at all is allowed, and sends nothing.
    pub fn bytes(data: impl Into<Vec<u8>>) -> Offer {
        Offer::Bytes(Data { data: data.into() })
    }

    /// A level.
    pub fn level(level: Level) -> Offer {
        Offer::Level(level)
    }

    /// An Ethernet frame from its destination to the end of what it carries.
    pub fn ethernet(frame: impl Into<Vec<u8>>) -> Offer {
        Offer::Ethernet(OfferedEthernet { frame: Data::new(frame) })
    }

    /// How much this adds to the counters of a link: for bytes their number, for a frame, a level and a request 1. For a response 0,
    /// because the whole exchange was counted with its request.
    pub fn amount(&self) -> u64 {
        match self {
            Offer::Bytes(b) => b.data.len() as u64,
            Offer::Can(_) | Offer::Ethernet(_) | Offer::Level(_) | Offer::Request(_) => 1,
            Offer::Response(_) => 0,
        }
    }
}

/// Bytes, and nothing about their time. A message with a time here is refused. Also the content of frames, requests and responses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Data {
    #[serde(serialize_with = "write_hex", deserialize_with = "read_hex")]
    pub data: Vec<u8>,
}

impl Data {
    pub fn new(data: impl Into<Vec<u8>>) -> Data {
        Data { data: data.into() }
    }
}

/// One thing as a link carries it: what the part sent, and the times that the link gave it. It has the same kinds as
/// [`Offer`], and one more: [`Item::Report`].
///
/// In a [`Sent`](crate::Sent) and a `tx` record the times are those at the sender. In a [`Delivery`](crate::Delivery) and an arrival they are
/// those at the receiver.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Item {
    Bytes(Bytes),
    Can(Can),
    Ethernet(Ethernet),
    /// It arrives at the moment at which the reader sees it, and has no other time.
    Level(Level),
    Request(Request),
    Response(Response),
    /// What the link itself says. Only among the arrivals of a part: a link never gives it as [`Sent`](crate::Sent) or
    /// [`Delivery`](crate::Delivery), but with [`Link::report`](crate::Link::report).
    Report(What),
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

/// A CAN frame as a part sends it.
///
/// **This type does not judge.** The link does: an identifier that is too large, more than 8 bytes, or a kind of frame that it cannot carry
/// yet (`extended`, `remote`) is a fault of the sender: [`LinkError::AtFault`](crate::LinkError::AtFault).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct OfferedCan {
    pub id: u32,
    /// An identifier of 29 bits in place of 11.
    pub extended: bool,
    /// A frame that asks for data and carries none.
    pub remote: bool,
    pub data: Data,
    /// Throw away what still waits in this port with the same identifier. A frame that is on the wire is never replaced.
    pub replace: bool,
}

impl OfferedCan {
    /// A data frame with a short identifier that replaces nothing.
    pub fn new(id: u32, data: impl Into<Vec<u8>>) -> OfferedCan {
        OfferedCan { id, extended: false, remote: false, data: Data::new(data), replace: false }
    }
}

/// A CAN frame on the bus.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Can {
    pub id: u32,
    pub extended: bool,
    pub remote: bool,
    pub data: Data,
    /// The first bit on the wire.
    #[serde(rename = "starts_ns")]
    pub starts: Time,
    /// The end of the last bit of the frame, the pause after it not included.
    ///
    /// **A frame arrives one bit before its own `ends`:** a receiver takes it as valid at the last but one bit of its end. An example at
    /// 500 kbit/s with a delay of 1 us, for a frame of 119 bits that starts at 1 ms: it arrives after 118 bits, at 1 ms + 118 * 2,000 + 1,000 =
    /// 1,237,000 ns. In the arrival `ends` has the delay too, and is 1 ms + 119 * 2,000 + 1,000 = 1,239,000 ns. So `ends` can lie in the
    /// future of the part that reads it.
    #[serde(rename = "ends_ns")]
    pub ends: Time,
}

impl Can {
    pub fn new(frame: OfferedCan, starts: Time, ends: Time) -> Can {
        let OfferedCan { id, extended, remote, data, .. } = frame;
        Can { id, extended, remote, data, starts, ends }
    }
}

/// The longest [`OfferedEthernet::frame`]: 14 bytes in front and 1500 bytes of content. A longer one is a fault of the sender.
pub const LONGEST_ETHERNET_FRAME: usize = 1514;

/// An Ethernet frame as a part sends it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct OfferedEthernet {
    /// Destination, source, type, content. No preamble, no check sum, and not filled up: the link counts these in its times.
    pub frame: Data,
}

/// An Ethernet frame on a cable. The link does not read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Ethernet {
    pub frame: Data,
    /// The first bit on the wire, that of the preamble.
    #[serde(rename = "starts_ns")]
    pub starts: Time,
    /// The end of the last bit of the check sum.
    #[serde(rename = "ends_ns")]
    pub ends: Time,
}

impl Ethernet {
    pub fn new(frame: Data, starts: Time, ends: Time) -> Ethernet {
        Ethernet { frame, starts, ends }
    }
}

/// What a pin puts on a wire, or sees there.
///
/// A level that is offered again unchanged is sent and delivered like any other. Of two levels that one port offers in one instant the first
/// is sent and lost, and the second arrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Level {
    High,
    Low,
    /// A driver puts nothing on the wire. A reader sees this only if it has no pull of its own.
    Open,
}

/// A question to a device on a bus of requests: first `write` goes to the device, then `read` bytes come back. Either can be empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct OfferedRequest {
    /// The asker's own number. It comes back with the end of the request, as [`Response`] or as [`What::Response`]. The link does not read it.
    pub id: Count,
    /// The device, without the bit for reading and writing.
    pub address: u16,
    pub write: Data,
    pub read: u32,
}

impl OfferedRequest {
    pub fn new(id: Count, address: u16, write: impl Into<Vec<u8>>, read: u32) -> OfferedRequest {
        OfferedRequest { id, address, write: Data::new(write), read }
    }
}

/// A request as the device gets it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Request {
    pub id: Count,
    pub address: u16,
    pub write: Data,
    pub read: u32,
    /// The begin of the exchange on the wire.
    #[serde(rename = "starts_ns")]
    pub starts: Time,
    /// The moment at which the device has understood it: the moment of this arrival. The exchange itself goes on.
    #[serde(rename = "ends_ns")]
    pub ends: Time,
}

impl Request {
    pub fn new(request: OfferedRequest, starts: Time, ends: Time) -> Request {
        let OfferedRequest { id, address, write, read } = request;
        Request { id, address, write, read, starts, ends }
    }
}

/// What a device says to a request. It must be sent on the port and in the turn of the request, with its `id`. A device that sends none stays
/// silent, and the link ends the request as [`Status::DeviceSilent`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct OfferedResponse {
    pub id: Count,
    /// [`Status::Ok`] or [`Status::RefusedByte`]. The other words belong to the link: a device that says one of them is at fault,
    /// [`LinkError::AtFault`](crate::LinkError::AtFault).
    pub status: Status,
    /// With `Ok` exactly as many bytes as the request reads, with `RefusedByte` none. Another number is a fault of the device too.
    pub data: Data,
    /// How long the device makes the asker wait. The exchange gets longer by exactly this.
    pub hold_ns: Count,
}

impl OfferedResponse {
    /// Without waiting.
    pub fn new(id: Count, status: Status, data: impl Into<Vec<u8>>) -> OfferedResponse {
        OfferedResponse { id, status, data: Data::new(data), hold_ns: Count::ZERO }
    }
}

/// The end of a request, as the asker gets it from a device. If the link ends the request, a [`What::Response`] comes instead. **Exactly one of
/// the two comes for every request** of a port that a link joins and whose plug is inside.
///
/// **For all others the side of the part ends the request itself,** as [`Status::NoAddress`] or [`Status::QueueFull`], at the times of
/// [`Line::unanswered`](crate::Line::unanswered), with its own wake: on a port without a link; on one whose plug is out; and for a request
/// that waited or was on the bus when the plug was pulled. The link says nothing about these.
///
/// **An end that is already set stays,** whoever set it, and comes at its time also if the plug is pulled meanwhile: the `NoAddress` or
/// `QueueFull` of the part's side, and the `QueueFull` of the link for a second request. The plug adds no second end and takes none away.
/// The side of the part knows which request of its port the link refuses: the one that it sends while another one has not ended, also if that one
/// is ended by the side of the part and the plug is back. A request that was refused itself does not count.
///
/// So for the author of a part a request always ends exactly once, and never in the instant in which it was asked. Only a part that loses its
/// power hears nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Response {
    pub id: Count,
    pub status: Status,
    pub data: Data,
    /// The begin of the whole exchange.
    #[serde(rename = "starts_ns")]
    pub starts: Time,
    /// Its end.
    #[serde(rename = "ends_ns")]
    pub ends: Time,
}

impl Response {
    pub fn new(response: OfferedResponse, starts: Time, ends: Time) -> Response {
        let OfferedResponse { id, status, data, .. } = response;
        Response { id, status, data, starts, ends }
    }
}

/// How a request ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Status {
    Ok,
    /// From the link: no device has this address.
    NoAddress,
    /// From the link: the device is there but says nothing, because it has crashed, has no power or was cut off.
    DeviceSilent,
    /// From the device: it does not take a byte that was written, or it cannot give one that was asked for.
    RefusedByte,
    /// From the link: the wires are blocked or cut.
    BusStuck,
    /// From the link, or from the side of the part: this port has a request that has not ended, so this one was never sent.
    QueueFull,
}

/// What a link says by itself. It has no sender, so it is no delivery, and no counter counts it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum What {
    /// The plug notices that the link works, or does not work any more. Only from links with
    /// [`LinkFacts::ports_notice_cut`](crate::LinkFacts::ports_notice_cut). At time 0 it is up, and nobody says so.
    Up(bool),
    /// In this instant the port did not take this many frames, because too many were waiting there: one report for each port and instant, with
    /// the sum. A refused request has no such report: each ends by itself with [`What::Response`] and [`Status::QueueFull`].
    QueueFull { count: Count },
    /// What the pin sees now, because the wire changed and not a driver: the pull after a cut, for example.
    Level(Level),
    /// A request ended without a word from a device.
    Response { id: Count, status: Status },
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
