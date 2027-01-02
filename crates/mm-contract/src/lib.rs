//! MechMesh: what the engine, a part, a link, a host and a recording say to each other.
//!
//! Everything here is plain data, six interfaces and two rules about events ([`overlap`], [`order_of`]). Nothing here runs. This crate knows nothing about the project
//! file, the engine's loop or how a message travels.
//!
//! | Seam | Interface |
//! |---|---|
//! | Kind of link | [`Link`] |
//! | Kind of part | [`Part`], or any program that speaks [`ToPart`] and [`FromPart`] |
//! | Kind of port | [`Line`] in a port's facts |
//! | Kind of item | [`Offer`] as a part sends it, [`Item`] as a link carries it |
//! | What a link says by itself | [`What`] in a [`Report`] |
//! | What can change in a run | [`LinkChange`] for a link, [`Change`] for a part |
//! | Where events come from | [`EventSource`] |
//! | What moves a body | [`Moves`] |
//! | What a user loads into a part | [`Payload`] |
//! | How a part is run | [`Host`] |
//! | Where a recording goes | [`Sink`] |
//!
//! **Adding a field is an addition.** Every struct of this crate is `#[non_exhaustive]`: other crates build it with its
//! `new` and then set the fields that may be left out. **Adding a kind:** [`Offer`], [`Item`] and [`Line`] are `#[non_exhaustive]`
//! too, so a link or a part must already say what it does with a kind that it does not know. So are [`Record`] and all enums about changes,
//! events, bodies, payloads and tests: whoever reads them must have an answer for a case that comes later, and "refuse it with a sentence" is
//! one. **A few enums are closed on purpose,** because a new case must be looked at in every place that uses them, and the compiler finds
//! these places: [`ToPart`], [`FromPart`], [`ReplyKind`], [`Next`], [`LifeKind`], [`CrashKind`], [`Verdict`], [`EndReason`], [`LinkError`],
//! [`Value`], [`Code`], [`StopReason`], [`Parity`], [`ToScript`] and [`FromScript`].
//!
//! **No name of a kind of bus stands in the engine.** It passes items, reports and changes on and reads none of them. The names are here, in
//! the links, in the parts and in the checker.
//!
//! **The written form** is serde's default form, and unknown fields are refused. The other enum forms of serde (`tag`,
//! `untagged`, `flatten`) fail with floating numbers in this workspace; `tests/messages.rs` shows it. So there are no
//! floating numbers in the contract and the recording at all: see [`Value`]. A field that may be missing is left out
//! and never `null`. A name given twice in a map is refused. Both sides refuse fields that they do not know, so
//! **every added field raises [`CONTRACT`]**.

#![forbid(unsafe_code)]

mod body;
mod change;
mod host;
mod item;
mod link;
mod message;
mod names;
mod part;
mod payload;
mod record;
mod script;
mod strict;
mod system;
mod test;
mod value;

pub use body::{BodySpec, Moves, PathPoint, Pose};
pub use change::{
    Asked, AskedRecord, By, Change, ChangeError, Does, Event, EventSource, LinkChange, PartChange, Phase, PortChange, Present, Sender, Target, Verb, order_of, overlap,
};
pub use host::{Host, Reply, ReplyKind};
pub use item::{
    Bytes, Can, Data, Ethernet, Item, LONGEST_ETHERNET_FRAME, Level, Offer, OfferedCan, OfferedEthernet, OfferedRequest, OfferedResponse, Request, Response, Status, Timing, What,
};
pub use link::{Counters, Delivery, Dropped, Leg, Link, LinkError, LinkFacts, Report, Sent, Why};
pub use message::{Advance, Arrival, Done, FromPart, Next, Numbered, Output, PartError, Refuse, Sending, Start, Stop, StopReason, Stopped, TimedText, ToPart};
pub use names::{BadPortName, PartId, PortName};
pub use part::{Part, Turn};
pub use payload::{Access, ByteOrder, Payload, Register, Registers, StandInDoes, StandInEntry, Step, Unmapped, ValueFrom, When};
pub use record::{
    BadExceptionName, CrashKind, DropRecord, EndReason, EndRecord, EventRecord, ExceptionName, LifeKind, LifeRecord, NoLinkRecord, PartRecord, Record, ReportRecord, RunRecord,
    RxRecord, Sink, SinkError, TiePlace, TieRecord, TxRecord, Verdict,
};
pub use script::{FromScript, RefusedEvent, ScriptDone, ScriptEnd, ScriptError, ScriptLook, ScriptRefused, ScriptStart, ToScript, WrittenEvent};
pub use system::{
    BadLine, BehaviourRef, BreakTest, BusRole, CanLine, Code, EthernetLine, I2cLine, LARGEST_START_OFFSET_NS, Line, LinkSpec, MessageSpec, Parity, PartSpec, PinRole, PortSpec,
    Pull, Rises, SCRIPT_REACTION_NS, SerialLine, SignalLine, Slow, StopsAt, System, Unanswered,
};
pub use test::{Compare, How, Looked, Must, TestRecord, TestResult, TestSpec, Unit};
pub use value::{BadNumber, BadWhole, Number, Value, Whole};

/// The number of the contract between engine and part. Every change of a field raises it, also an added one.
pub const CONTRACT: u32 = 1;

/// The number of the form of a recording.
pub const RECORDING: u32 = 1;
