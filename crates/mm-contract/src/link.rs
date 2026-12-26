use crate::{Item, Offer, PortName};
use mm_types::{Count, Time, TooLarge, TooLate};
use serde::{Deserialize, Serialize};
use std::fmt;

/// One link of the project: a cable, later a bus, the air, a service.
///
/// **What the engine does.** This is complete: a link can rely on it, and a test link must be called like this.
///
/// 1. Before the run it reads [`facts`](Link::facts) once.
/// 2. At the start of an instant `t` it reads [`next`](Link::next) of every link. The link is *due* if the answer is `t`.
/// 3. A link that is due gets [`deliver(t)`](Link::deliver), once. No other link does. This is also so when nothing arrives
///    and the link only wants to decide: then it adds nothing.
/// 4. Then the parts act, and the link gets one [`offer`](Link::offer) for each item that was sent to it with the time `t`.
///    **The offers come in the order (sender's full name, sending order).** An item that the engine held until `t` takes its
///    place among the others: the sender's name decides, and for one sender the held item was sent first. All links get their
///    offers before any link decides. So the counters of a link never depend on the order in which links are visited, also
///    not when another link fails.
///
///    The sender's full name is the [`PortName`], compared by its written text (rule 8.2). So two items of one part on two
///    ports of this link come in the order of the names of the ports, whatever the order of the list in the part's answer.
/// 5. Then a link that is due, or got an offer at `t`, gets [`decide(t)`](Link::decide), once, after all offers of `t` to all
///    links. No other link does.
/// 6. Now `next` is None or later than `t`. If not, the engine ends the run with [`LinkError::NotLater`].
///
/// So each of `deliver` and `decide` is called at most once in an instant, with rising times, and never for a time that the
/// link did not ask for or get an offer at. `next` may be read at any moment, and changes only through `offer`, `deliver` and
/// `decide`. What it answers between `deliver(t)` and `decide(t)` means nothing. A new link may already want a moment, also 0.
/// Moments after the end of the run never come. [`counters`](Link::counters) may be read between any two calls, also after an
/// error.
///
/// **After an error nothing else is called on this link:** no further offer, no `decide`, no `deliver`. The links that have not
/// failed still get all their offers, and `decide` if it is their turn, also when another link has failed before. Then the run
/// ends. It names the link whose name comes first among all that failed in this instant, in whatever step.
///
/// **What a link promises.** An arrival is later than its offer. The result does not depend on the order of offers from
/// different ports. Luck comes only from [`Seed::for_link`](mm_types::Seed::for_link). A link knows nothing about parts.
///
/// **A port without a link.** What a part sends on a port that is not connected never comes to a link. The engine counts
/// and records it as lost at once: see [`NoLinkRecord`](crate::NoLinkRecord).
///
/// **`decide` keeps this form when radio links come** (milestone 4). An air link will get a read-only view of where the
/// bodies are when it is made, as one more argument of `make`. Where a position comes from is a seam of its own.
///
/// **A choice, to be known.** `n`, the number of a piece, counts the pieces of a link in the order in which `decide`
/// closes them. When both directions of a cable close a piece in one instant, `n` is given in the order of the names of
/// the sending ports.
pub trait Link: Send {
    fn facts(&self) -> LinkFacts;

    /// A part sent this at `at`, which is now. Nothing is decided here, but the item counts as sent and in flight from now on.
    /// The link already checks that everything it will say about this item has a time that can be written, so that `decide`
    /// cannot fail. An item without bytes is accepted and leaves nothing behind.
    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError>;

    /// All parts have spoken at `t`. Adds what is now closed and on its way, or nothing.
    fn decide(&mut self, t: Time, out: &mut Vec<Sent>);

    /// The next moment at which something arrives or must be decided. None: nothing until an offer comes.
    fn next(&self) -> Option<Time>;

    /// Adds what arrives at `t`, or would have arrived, or nothing.
    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>);

    fn counters(&self) -> Counters;
}

/// What the engine must know about a link before the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct LinkFacts {
    /// The shortest time from offer to arrival that the delay alone gives. 0 is refused before the run (rule 6), here and in
    /// [`LinkSpec::smallest_delay_ns`](crate::LinkSpec::smallest_delay_ns).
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
    pub n: Count,
    pub from: PortName,
    /// With the times at the sender, without the delay.
    pub item: Item,
    pub legs: Vec<Leg>,
}

impl Sent {
    pub fn new(n: Count, from: PortName, item: Item, legs: Vec<Leg>) -> Sent {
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
    pub n: Count,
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
    pub fn new(n: Count, from: PortName, to: PortName, sent_at: Time, items: Vec<Item>, lost: Vec<u32>) -> Delivery {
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
    pub delivered: Count,
    pub in_flight: Count,
    pub lost: Count,
    pub sent: Count,
}

impl Counters {
    /// `sent` is the sum of the three. No serial cable gets to the limit: the longest run at the highest speed is less than
    /// a third of it, in both directions together.
    pub fn new(delivered: Count, lost: Count, in_flight: Count) -> Result<Counters, TooLarge> {
        Ok(Counters { delivered, in_flight, lost, sent: delivered.plus(lost.get())?.plus(in_flight.get())? })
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
    /// After `decide` the link asked for a moment that is not later than now. Only the engine says this. It is a fault in the
    /// link, and without this error the run would stand still.
    NotLater,
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LinkError::NotMyPort(p) => write!(f, "{p} is not joined to this link"),
            LinkError::WrongItem(p) => write!(f, "{p} sent something that this link cannot carry"),
            LinkError::TooLate => TooLate.fmt(f),
            LinkError::NotLater => f.write_str("this is a fault in MechMesh, not in the project: the link asks for a moment that is not later than now"),
        }
    }
}
impl std::error::Error for LinkError {}
impl From<TooLate> for LinkError {
    fn from(_: TooLate) -> LinkError {
        LinkError::TooLate
    }
}
