use crate::{Item, PortName};
use mm_types::{Time, TooLate};
use serde::{Deserialize, Serialize};
use std::fmt;

/// One link of the project: a cable, later a bus, the air, a service.
///
/// In each instant the engine calls [`deliver`](Link::deliver), then [`offer`](Link::offer) for everything that was sent
/// now, then [`decide`](Link::decide). It calls a link in every instant for which the link asked with
/// [`next`](Link::next), and in every instant in which something is offered to it.
///
/// **Promises of a link.** An arrival is later than its offer. The result does not depend on the order of the `offer`
/// calls. Luck comes only from [`Seed::for_link`](mm_types::Seed::for_link). A link knows nothing about parts.
///
/// **`decide` keeps this form when radio links come** (milestone 4). An air link will get a read-only view of where the
/// bodies are when it is made, as one more argument of `make`. Where a position comes from is a seam of its own.
///
/// **A choice, to be known.** `n`, the number of a piece, counts the pieces of a link in the order in which `decide`
/// closes them. When both directions of a cable close a piece in one instant, `n` is given in the order of the names of
/// the sending ports.
pub trait Link: Send {
    fn facts(&self) -> LinkFacts;

    /// A part sent this at `at`, which is now. Nothing is decided here. But the link already checks that everything it
    /// will say about this item has a time that can be written, so that `decide` cannot fail.
    fn offer(&mut self, at: Time, from: &PortName, item: &Item) -> Result<(), LinkError>;

    /// All parts have spoken at `t`. Adds what is now closed and on its way.
    fn decide(&mut self, t: Time, out: &mut Vec<Sent>);

    /// When the link wants `deliver` and `decide` next. Later than the last `decide`. None: only after an offer.
    fn next(&self) -> Option<Time>;

    /// Adds what arrives at `t`.
    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>);

    fn counters(&self) -> Counters;
}

/// What the engine must know about a link before the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct LinkFacts {
    /// The shortest time from offer to arrival that the delay alone gives. 0 is refused before the run (rule 6).
    pub smallest_delay_ns: u64,
}

impl LinkFacts {
    pub fn new(smallest_delay_ns: u64) -> LinkFacts {
        LinkFacts { smallest_delay_ns }
    }
}

/// The way of one item to one receiver.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Leg {
    pub to: PortName,
    /// When the link expects it to arrive. What really happened stands in the [`Delivery`].
    #[serde(rename = "planned_ns")]
    pub planned: Time,
}

impl Leg {
    pub fn new(to: PortName, planned: Time) -> Leg {
        Leg { to, planned }
    }
}

/// An item is closed and on its way. It becomes one `tx` record, with the time of the `decide` that gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Sent {
    /// The number of this item on its link, from 0.
    pub n: u64,
    pub from: PortName,
    /// With the times at the sender, without the delay.
    pub item: Item,
    pub legs: Vec<Leg>,
}

impl Sent {
    pub fn new(n: u64, from: PortName, item: Item, legs: Vec<Leg>) -> Sent {
        Sent { n, from, item, legs }
    }
}

/// An item reaches one receiver, or would have reached it.
///
/// Several deliveries to one part in one instant are ordered by `sent_at`; then, if the ports differ, by the receiving
/// port, else by the sender's full name; then by `n` (rule 13.4). The name of the link never decides. **A choice, to be
/// known:** `sent_at` depends on where pieces are cut, so who is first in a tie can depend on the longest piece.
///
/// Arrivals that a link makes by itself (a plug that notices a cut, a delivery report on CAN, "nobody there" on I2C)
/// have no sending port and no [`Sent`]. They are not a `Delivery`: milestone 3 gives them a method and a record of
/// their own.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Delivery {
    /// That of its [`Sent`].
    pub n: u64,
    pub from: PortName,
    pub to: PortName,
    /// When the first bit of the first byte started on the wire, also if that byte was lost. For frames it will be the
    /// moment when the port got the frame.
    pub sent_at: Time,
    /// With the times at the receiver. A piece with lost bytes gives one item for each group that is left. Empty: all was lost.
    pub items: Vec<Item>,
    /// Positions of the lost bytes in the piece, from 0, rising.
    pub lost: Vec<u32>,
}

impl Delivery {
    pub fn new(n: u64, from: PortName, to: PortName, sent_at: Time, items: Vec<Item>, lost: Vec<u32>) -> Delivery {
        Delivery { n, from, to, sent_at, items, lost }
    }
}

/// What became of everything that was offered to a link: `sent = delivered + lost + in_flight` at every moment.
///
/// Bytes on a serial cable. A lost byte counts as lost at the moment at which it would have arrived (rule 10.7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Counters {
    pub delivered: u64,
    pub in_flight: u64,
    pub lost: u64,
    pub sent: u64,
}

impl Counters {
    /// `sent` is the sum of the three.
    pub fn new(delivered: u64, lost: u64, in_flight: u64) -> Counters {
        Counters { delivered, in_flight, lost, sent: delivered + lost + in_flight }
    }
}

/// A link cannot go on. This ends the run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkError {
    /// The port does not belong to this link.
    NotMyPort(PortName),
    /// The link cannot carry this kind of item.
    WrongItem(PortName),
    /// The item would leave or arrive after the last moment that can be written.
    TooLate,
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LinkError::NotMyPort(p) => write!(f, "{p} is not joined to this link"),
            LinkError::WrongItem(p) => write!(f, "{p} sent something that this link cannot carry"),
            LinkError::TooLate => TooLate.fmt(f),
        }
    }
}
impl std::error::Error for LinkError {}
impl From<TooLate> for LinkError {
    fn from(_: TooLate) -> LinkError {
        LinkError::TooLate
    }
}
