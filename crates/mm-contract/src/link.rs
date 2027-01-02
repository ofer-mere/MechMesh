use crate::{ChangeError, Item, LinkChange, Offer, PortName, Value, What};
use mm_types::{Count, Time, TooLarge, TooLate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::num::NonZeroU64;

/// One link of the project: a cable, later a bus, the air, a service.
///
/// **What the engine does.** This is complete: a link can rely on it, and a test link must be called like this.
///
/// 1. Before the run it reads [`facts`](Link::facts) once. Then, still before the first instant, a part that has no power at the beginning
///    is told with [`change(0, Power { on: false })`](Link::change), once for each of its ports, parts and ports in the order of their
///    names. This comes before the events of time 0, and [`drops(0)`](Link::drops) follows each of them as after every change.
/// 2. In step 1 of an instant `t` a link gets one [`change`](Link::change) for each event of `t` that concerns it, in the order of the
///    events; one event that changes several ports of a link gives one for each, in the order of [`Does::for_links`](crate::Does::for_links).
///    After each of them the engine asks [`drops`](Link::drops). Then it reads [`next`](Link::next) of every link. The link is
///    *due* if the answer is `t`, **or if it was changed at `t`.**
/// 3. A link that is due gets [`deliver(t)`](Link::deliver), once. No other link does. This is also so when nothing arrives
///    and the link only wants to decide: then it adds nothing.
///    Directly after its `deliver` the same link gets [`report(t)`](Link::report) and [`drops(t)`](Link::drops), once each. A link that is
///    not due gets neither.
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
///    Directly after its `decide` the same link gets [`drops(t)`](Link::drops), once.
/// 6. Now `next` is None or later than `t`. If not, the engine ends the run with [`LinkError::NotLater`].
///
/// After an instant anybody may read [`counters`](Link::counters) and [`outputs`](Link::outputs), any number of times.
///
/// **Two times for a port.** A link may also state, with [`times`](Link::times), how early it can answer a port and how early the other ports
/// can notice what that port did. These are promises for the whole run. A link that states none is taken as before.
///
/// So each of `deliver`, `report` and `decide` is called at most once in an instant, with rising times, and only for a time that the link
/// asked for, at which it was changed, or (`decide` alone) at which it got an offer. `next` may be read at any moment, and changes only
/// through `change`, `offer`, `deliver` and `decide`. What it answers between `deliver(t)` and `decide(t)` means nothing. A new link may already want a moment, also 0.
/// Moments after the end of the run never come. [`counters`](Link::counters) may be read between any two calls, also after an
/// error.
///
/// **After an error nothing else is called on this link:** no further offer, no `decide`, no `deliver`. The links that have not
/// failed still get all their offers, and `decide` if it is their turn, also when another link has failed before. Then the run
/// ends. It names the link whose name comes first among all that failed in this instant, in whatever step.
///
/// **What a link promises.** An arrival is later than its offer. The result does not depend on the order of offers from
/// different ports. The same is true for [`report`](Link::report): nobody hears an effect of an instant inside that instant (rule 15.1).
/// Luck comes only from [`Seed::for_link`](mm_types::Seed::for_link). A link knows nothing about parts.
///
/// **A port without a link.** What a part sends on a port that is not connected never comes to a link. The engine counts
/// and records it as lost at once: see [`NoLinkRecord`](crate::NoLinkRecord). A request ends there all the same: the side of the part ends it, see
/// [`Response`](crate::Response) and [`Line::unanswered`](crate::Line::unanswered).
///
/// **`decide` keeps this form when radio links come** (milestone 4). An air link will get a read-only view of where the
/// bodies are when it is made, as one more argument of `make`. Where a position comes from is a seam of its own.
///
/// **A choice, to be known.** `n`, the number of a piece, counts the pieces of a link in the order in which `decide`
/// closes them. When both directions of a cable close a piece in one instant, `n` is given in the order of the names of
/// the sending ports.
pub trait Link: Send {
    fn facts(&self) -> LinkFacts;

    /// The two promises about this port: see [`PortTimes`]. The answer is the same for the whole run.
    ///
    /// None: the link makes no promise of its own, or the port is not on this link. The engine then uses its general rule (the
    /// smallest delay).
    fn times(&self, port: &PortName) -> Option<PortTimes> {
        let _ = port;
        None
    }

    /// A part sent this at `at`, which is now. Nothing is decided here, but the item counts as sent and in flight from now on.
    /// The link already checks that everything it will say about this item has a time that can be written, so that `decide`
    /// cannot fail. An item without bytes is accepted and leaves nothing behind.
    ///
    /// **An item that this link cannot carry** (another kind, a frame that is too long, a second driver on a wire) is
    /// [`LinkError::AtFault`]. Then nothing of it is counted or kept. The engine ends the part that sent it as `broke-contract`: what the part
    /// sent before it in the same turn stands, and so do the outputs, notes and texts of that turn, which are already recorded; its later
    /// sendings and its wake are thrown away. The part gets no further turn, the run goes on, and it is judged as failed, as for every
    /// crash. Every other error ends the run.
    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError>;

    /// All parts have spoken at `t`. Adds what is now closed and on its way, or nothing.
    ///
    /// **The legs and the end of an item are those of an attempt that succeeds.** If the attempt fails and the port sends again, there is no `rx`
    /// for it: the next `tx` with the same `n` says it, or a [`Dropped`] if the port gives the item up. If the port does not send again, an `rx`
    /// that is lost follows at the planned moment.
    ///
    /// The response of a device has no `tx`: it is an `rx` with the `n` of its request.
    fn decide(&mut self, t: Time, out: &mut Vec<Sent>);

    /// The next moment at which something arrives or must be decided. None: nothing until an offer comes.
    fn next(&self) -> Option<Time>;

    /// Adds what arrives at `t`, or would have arrived, or nothing.
    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>);

    fn counters(&self) -> Counters;

    /// Something about this link changes at `t`: it is cut, one of its values gets another value, an end is unplugged or loses its power.
    ///
    /// **Where it is called.** In step 1 of an instant, before anything arrives; and at time 0 before the first instant, for parts without
    /// power. The link is then due at `t` (see point 2 above), so `deliver(t)`, `report(t)` and `drops(t)` follow in step 2, and `decide(t)` in
    /// step 4. From milestone 4 on also in steps 3 and 4, when a part changes its own port. Then the link is **not** due again in this instant:
    /// `deliver` and `report` of `t` are over. What the change means for items on their way is the link's own rule, and what follows from it
    /// happens at a later moment or in the `decide` of `t`, if there is one. In milestone 3 the engine calls it in step 1 only.
    ///
    /// **What the change means for items** (rule 2). What is already on the wire keeps its time when a delay changes. What is on the wire at a
    /// cut is lost, or goes back into its port if [`LinkFacts::sends_again`] is true. Each link type says the rest in its own documentation.
    ///
    /// **After `Plug { inside: true }` and `Power { on: true }`** the link tells that port its present state one smallest delay later, with
    /// [`report`](Link::report): [`What::Up`] if [`LinkFacts::ports_notice_cut`], and [`What::Level`] with what a reader sees, also if it is
    /// what it was before. Else a part that was started again would keep a wrong picture for ever. What a reader sees is what has arrived at its
    /// end of the wire. A level that is still on its way comes at its own moment: as a [`Delivery`], or, if the plug was out and that one is lost,
    /// as a report.
    ///
    /// **What happens at the end of a driver takes the whole way along the wire,** with its `delay`: what it drives after a repair or after its plug is
    /// back, and the pull after its plug or its power is gone. Nothing overtakes, so levels that had left before arrive before that. A cut works on
    /// every reader after the smallest delay.
    ///
    /// **After `Plug { inside: false }`** that port is told as after a cut, one smallest delay later: `Up(false)` where plugs notice; on a
    /// wire a reader gets the level of its pull, if it saw another level before. A port without power is told nothing.
    ///
    /// Where plugs notice, the other ends are told too: `Up(false)` when one end goes away (its plug or its power), `Up(true)` when all are
    /// back and the cable is whole. **At time 0 nobody is told:** a part begins with its own pull and with `Up`.
    ///
    /// **`Plug { inside: false }` at a port that asks:** its request that waits or is on the bus counts as lost, and the link says nothing
    /// about it, now or later. The side of the part ends it: see [`Response`](crate::Response). Only the `QueueFull` of a request that was
    /// refused before still comes, at its time. **The port stays busy until the side of the part has ended that request,** also if the plug is back
    /// before, and the same after a request that was asked with the plug out: the link refuses another one until then, with
    /// [`Why::QueueFull`]. A request that was refused makes no port busy, and a loss of power frees it.
    ///
    /// **What a port whose plug is out offers,** of whatever kind, counts as sent and lost, and is recorded with the reason [`Why::Cut`] as a
    /// [`Dropped`]; bytes on a serial cable as a `tx` and an `rx` in which all are lost. It is no [`NoLinkRecord`](crate::NoLinkRecord): that is
    /// for a port that no link joins.
    ///
    /// `Power { on: false }`: what waits in this port and had not begun to leave is dropped with [`Why::NoPower`] and counts as lost, its pins
    /// are open, and a request to it ends as `DeviceSilent`. What arrives there from now on is lost.
    ///
    /// **What a port has on the wire when it loses its power at `t`.** An item whose last bit had left the port before `t` (a piece of bytes, a
    /// frame, a level) arrives as usual. What was being sent at `t` breaks off, also if its last bit leaves exactly at `t`: nothing of it is
    /// delivered, no part of a frame, no byte of the piece and no broken byte, and all of it counts as lost, with an `rx` that says so at the
    /// moment at which it would have arrived. It is never sent again. A request of this port is broken off: see [`drops`](Link::drops). In
    /// short: what waited is lost, what was on the wire is lost, what had left completely arrives. This is so for every kind of link, because
    /// MechMesh models no electrical faults. Only the record differs: on a serial cable bytes that waited get a `tx` and an `rx` too.
    ///
    /// `Power { on: true }` at `t`: **until the end of the instant `t` the port still counts as one without power.** What arrives there at `t` is
    /// lost and counted as lost: a [`Delivery`] without items. A sending of the part at `t`, in the answer to its `start`, is taken as from every
    /// port with power.
    ///
    /// **Who gets an item:** a port that had power without a break from before the moment at which the item's first bit reached it until the item
    /// arrived. Who missed the beginning cannot have the rest: a receiver knows a frame is good only by a check sum over all of it. So a port that is
    /// started again inside a frame has lost it, and one that is started again while the frame is still far away takes it. Only on a CAN bus the
    /// listeners are fixed when the frame begins. On a serial cable this counts for the first bit of each byte, never for that of the piece; but a byte
    /// arrives when its piece arrives, so a power loss before that loses it too. A level on a wire has no length, so only its arrival counts. If the link
    /// sends again by itself and nobody else got the frame, the attempt has failed. Else it is a [`Delivery`] without items.
    ///
    /// **What is on its way to a port when its plug is pulled is lost there,** also if the plug is back before it would have arrived. Its plug must be
    /// inside without a break from the sending on.
    ///
    /// The same state twice (a second `Cut`, a plug that is inside already) is allowed, changes nothing, and nobody is told anything.
    ///
    /// **It never refuses what [`can_change`](Link::can_change) accepted.** A refusal here is a fault in MechMesh and ends the run with
    /// [`LinkError::ChangeRefused`].
    ///
    /// The default refuses everything, with a sentence.
    fn change(&mut self, t: Time, change: &LinkChange) -> Result<(), ChangeError> {
        let _ = t;
        self.can_change(change)
    }

    /// Would [`change`](Link::change) accept this? It changes nothing.
    ///
    /// **The answer depends only on the port, the key and the value,** never on the time and never on the state of the link. So it can be asked
    /// before the run for every event of the project, and during the run for an event that a person or a script asks for. The sentence of
    /// a refusal goes to the user. What to ask for one event says [`Does::for_links`](crate::Does::for_links).
    ///
    /// **With `over` only the goal is asked.** The value where it begins is one that the link has already, and a link that takes two numbers for
    /// a key takes every number between them.
    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError> {
        let _ = change;
        Err(ChangeError::new("this kind of link cannot be changed during a run"))
    }

    /// Adds what the link itself says at `t`, or nothing. In any order: the engine sorts by the receiving port, and several for one port stay
    /// in the order given here.
    ///
    /// It has no sender, so it is no [`Delivery`]: a plug that notices a cut, the level that a pull gives after an unplugging, the end of a
    /// request to a device that is not there. The part gets it among its arrivals as [`Item::Report`], after all deliveries of this instant.
    /// It is written as a [`ReportRecord`](crate::ReportRecord), and no counter counts it.
    ///
    /// A report about something that was offered or changed at `t` comes at `t` + the smallest delay or later, and until then
    /// [`next`](Link::next) knows about it.
    fn report(&mut self, t: Time, out: &mut Vec<Report>) {
        let _ = (t, out);
    }

    /// Adds the items that were given up since the last call without having arrived anywhere, each once. Called after `change`, after
    /// `deliver` and after `decide`, always with the time of now. It gives them back in the order of `n`.
    ///
    /// Two kinds of items have no `rx` and will have none: one that was never on the wire, which has no `tx` either, and one that went back
    /// into its port after an attempt that failed and is given up there. That one has a `tx` with the same `n` for each attempt. Each counts as lost in [`counters`](Link::counters) from now on. A serial cable gives none: what it loses has an
    /// `rx` that says so.
    ///
    /// **A third kind: a request that was on the bus** when its asker was unplugged ([`Why::Cut`]) or lost its power ([`Why::NoPower`]). It has
    /// a `tx` with the same `n`, and also an `rx` if the device had got it already; the end of its exchange is what will never come. One that
    /// still waited is dropped with the same reason and has no `tx`.
    fn drops(&mut self, t: Time, out: &mut Vec<Dropped>) {
        let _ = (t, out);
    }

    /// Puts the values that this kind of link shows into `out`, as they are at `t`, which is the instant that was finished last or a later
    /// moment before [`next`](Link::next). For tests, the app and the report. The names are those of its definition. Never a name of a counter.
    /// It does not go into the recording.
    ///
    /// **A value of one port has the key `<full name of the port>.<name>`:** `left/drive.can.dropped`. A value of the whole link has its name
    /// alone. No name of a definition has a dot, so the two cannot be mixed up.
    ///
    /// **`up`:** a kind of link that can be cut or stuck gives a switch with this name: false while it is so, else true. That is every kind that
    /// takes [`LinkChange::Cut`]. A link without this output counts as up.
    fn outputs(&self, t: Time, out: &mut BTreeMap<String, Value>) {
        let _ = (t, out);
    }
}

/// Something that a link says by itself to one port.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Report {
    pub to: PortName,
    pub what: What,
}

impl Report {
    pub fn new(to: PortName, what: What) -> Report {
        Report { to, what }
    }
}

/// An item that a link gave up: see [`Link::drops`]. It counts as lost.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Dropped {
    /// The number that it would have had, or that it has, on this link. No other item ever gets it.
    pub n: Count,
    pub from: PortName,
    pub why: Why,
}

impl Dropped {
    pub fn new(n: Count, from: PortName, why: Why) -> Dropped {
        Dropped { n, from, why }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Why {
    /// Too much was waiting in the port. The new item was not taken.
    QueueFull,
    /// The sender gave a newer one in its place.
    Replaced,
    /// It was offered while the link was cut or the plug was out. Or it is a request that had not ended when its asker was unplugged.
    Cut,
    /// The port lost its power, or has none. It waited there, or it is a request that had not ended.
    NoPower,
    /// Lost by luck, before it was on the wire. No link of milestone 3 gives it: what a cable loses by luck was sent, so it has a `tx` and an `rx`
    /// that says so.
    Loss,
}

/// What the engine must know about a link before the run. These facts hold for the whole link; times that differ from port to port stand
/// in [`PortTimes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct LinkFacts {
    /// The shortest time from offer to arrival that the delay alone gives. 0 is refused before the run (rule 6), here and in
    /// [`LinkSpec::smallest_delay_ns`](crate::LinkSpec::smallest_delay_ns).
    pub smallest_delay_ns: u64,
    /// What was sent first arrives first, also when the delay changes in between. True for every cable.
    pub keeps_order: bool,
    /// The ports get [`What::Up`] when the link is cut or repaired.
    pub ports_notice_cut: bool,
    /// The ports send again by themselves what was lost by a cut, so a cut loses the transmission and not the item. A copy of
    /// [`LinkSpec::sends_again`](crate::LinkSpec::sends_again). A kind of link that does not do what the definition says refuses to be made.
    pub sends_again: bool,
}

impl LinkFacts {
    /// A link that keeps the order, whose ports notice nothing and send nothing again.
    pub fn new(smallest_delay_ns: u64) -> LinkFacts {
        LinkFacts { smallest_delay_ns, keeps_order: true, ports_notice_cut: false, sends_again: false }
    }
}

/// Two promises of a link about one of its ports. They hold for the whole run, whatever changes in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PortTimes {
    /// This port does something at s: it offers an item, or changes its own setting. Nothing that the link itself sends back
    /// to this port because of it comes before s + `echo_ns`. An answer that comes back through another part is not in it:
    /// the engine adds those ways itself.
    pub echo_ns: NonZeroU64,
    /// The same, for what any other port of this link notices of it.
    pub ahead_ns: NonZeroU64,
}

impl PortTimes {
    pub fn new(echo_ns: NonZeroU64, ahead_ns: NonZeroU64) -> PortTimes {
        PortTimes { echo_ns, ahead_ns }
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

/// An item is closed and on its way. It becomes one `tx` record, with the time of the `decide` that gave it. For a frame that is the moment
/// at which it got the wire, not the moment at which it was offered: that one stands in [`Delivery::sent_at`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Sent {
    /// The number of this item on its link, from 0. A link that cuts pieces counts them as it closes them. For frames, levels and requests it
    /// counts the offers, so an item that waits or is given up has its number too.
    pub n: Count,
    pub from: PortName,
    /// With the times at the sender, without the delay.
    pub item: Item,
    pub legs: Vec<Leg>,
    /// How often this item was on the wire before, without success. 0 at the first time. The same `n` then stands in several `tx`.
    pub attempt: u32,
    /// Ports whose items had an equal claim to the wire, so that only a name decided that this one goes first (rule 8.4). Sorted, without
    /// `from`. Empty: nothing was decided by a name.
    pub tied_with: Vec<PortName>,
}

impl Sent {
    /// The first attempt, and no name decided anything.
    pub fn new(n: Count, from: PortName, item: Item, legs: Vec<Leg>) -> Sent {
        Sent { n, from, item, legs, attempt: 0, tied_with: vec![] }
    }
}

/// An item reaches one receiver, or would have reached it.
///
/// Several deliveries to one part in one instant are ordered by `sent_at`; then, if the ports differ, by the receiving
/// port, else by the sender's full name; then by `n` (rule 13.4). The name of the link never decides. **A choice, to be
/// known:** `sent_at` depends on where pieces are cut, so who is first in a tie can depend on the longest piece.
///
/// Arrivals that a link makes by itself (a plug that notices a cut, "nobody there" on a bus of requests) have no sending port and no
/// [`Sent`]. They are no `Delivery` but a [`Report`]: see [`Link::report`].
///
/// **A port without power, or that is unplugged,** gets no delivery with items. If the item was on its way to it, a delivery with `items` empty
/// says that it was lost there.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Delivery {
    /// That of its [`Sent`].
    pub n: Count,
    pub from: PortName,
    pub to: PortName,
    /// For bytes: when the first bit of the first byte started on the wire, also if that byte was lost.
    ///
    /// For a frame, a level and a request: **the moment at which the port got it from its part,** also if it waited there, and also if this was
    /// not its first attempt. So a frame that waited counts as older than one that was sent later. When it got the wire stands in the item
    /// itself (`starts`). For a response: the moment at which the device gave it.
    pub sent_at: Time,
    /// With the times at the receiver. A piece with lost bytes gives one item for each group that is left. Empty: all was lost. For everything
    /// that is not bytes: exactly one item, or none.
    pub items: Vec<Item>,
    /// Positions of the lost bytes in the piece, from 0, rising. For everything that is not bytes: `[0]` if it was lost, else empty.
    pub lost: Vec<u32>,
}

impl Delivery {
    pub fn new(n: Count, from: PortName, to: PortName, sent_at: Time, items: Vec<Item>, lost: Vec<u32>) -> Delivery {
        Delivery { n, from, to, sent_at, items, lost }
    }
}

/// What became of everything that was offered to a link: `sent = delivered + lost + in_flight` at every moment.
///
/// The unit is one byte on a serial cable, else one frame, one level or one request with its end. A lost byte counts as lost at the moment at
/// which it would have arrived (rule 10.7).
///
/// - A frame for several receivers is one unit: delivered if at least one of them got it.
/// - A request counts as delivered if a device ended it, also with `refused_byte`, and as lost if the link did.
/// - A frame that waits in its port is in flight. So is one that goes back there after a cut.
/// - An item with [`LinkError::AtFault`] was never sent.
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
    /// The part that sent this is at fault, not the link: a kind of item that the link cannot carry, or one that breaks a rule of
    /// the link, such as a frame that is too long. `port` is the sending port, and `why` ends the sentence "robot/gps.uart ...".
    ///
    /// **This does not end the run.** It ends the part as `broke-contract`: see [`Link::offer`].
    AtFault { port: PortName, why: String },
    /// The item would leave or arrive after the last moment that can be written.
    TooLate,
    /// After `decide` the link asked for a moment that is not later than now. Only the engine says this. It is a fault in the
    /// link, and without this error the run would stand still.
    NotLater,
    /// [`Link::change`] refused what [`Link::can_change`] had accepted. Only the engine says this. It is a fault in the link, and it ends the
    /// run.
    ChangeRefused(ChangeError),
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LinkError::NotMyPort(p) => write!(f, "{p} is not joined to this link"),
            LinkError::AtFault { port, why } => write!(f, "{port} {why}"),
            LinkError::TooLate => TooLate.fmt(f),
            LinkError::NotLater => f.write_str("this is a fault in MechMesh, not in the project: the link asks for a moment that is not later than now"),
            LinkError::ChangeRefused(why) => {
                write!(f, "this is a fault in MechMesh, not in the project: the link refuses a change that it had accepted before: {why}")
            }
        }
    }
}
impl std::error::Error for LinkError {}
impl From<TooLate> for LinkError {
    fn from(_: TooLate) -> LinkError {
        LinkError::TooLate
    }
}
