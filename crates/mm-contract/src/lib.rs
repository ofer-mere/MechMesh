//! MechMesh: what the engine, a part, a link, a host and a recording say to each other.
//!
//! Everything here is plain data and five interfaces. Nothing here runs. This crate knows nothing about the project
//! file, the engine's loop or how a message travels.
//!
//! | Seam | Interface |
//! |---|---|
//! | Kind of link | [`Link`] |
//! | Kind of part | [`Part`], or any program that speaks [`ToPart`] and [`FromPart`] |
//! | Kind of port | [`Line`] in a port's facts |
//! | Kind of item | [`Offer`] as a part sends it, [`Item`] as a link carries it |
//! | How a part is run | [`Host`] |
//! | Where a recording goes | [`Sink`] |
//!
//! **Adding a field is an addition.** Every struct of this crate is `#[non_exhaustive]`: other crates build it with its
//! `new` and then set the fields that may be left out. **Adding a kind:** [`Offer`], [`Item`] and [`Line`] are `#[non_exhaustive]`
//! too, so a link or a part must already say what it does with a kind that it does not know. All other enums are closed
//! on purpose: a new case must be looked at in every place that uses them, and the compiler finds these places.
//!
//! **The written form** is serde's default form, and unknown fields are refused. The other enum forms of serde (`tag`,
//! `untagged`, `flatten`) fail with floating numbers in this workspace; `tests/messages.rs` shows it. So there are no
//! floating numbers in the contract and the recording at all: see [`Value`]. A field that may be missing is left out
//! and never `null`. A name given twice in a map is refused. Both sides refuse fields that they do not know, so
//! **every added field raises [`CONTRACT`]**.

#![forbid(unsafe_code)]

mod host;
mod item;
mod link;
mod message;
mod names;
mod part;
mod record;
mod strict;
mod system;
mod value;

pub use host::{Host, Reply, ReplyKind};
pub use item::{Bytes, Data, Item, Offer, Timing};
pub use link::{Counters, Delivery, Leg, Link, LinkError, LinkFacts, Sent};
pub use message::{Advance, Arrival, Done, FromPart, Next, Output, PartError, Refuse, Sending, Start, Stop, StopReason, Stopped, TimedText, ToPart};
pub use names::{BadPortName, PartId, PortName};
pub use part::{Part, Turn};
pub use record::{
    BadExceptionName, CrashKind, EndReason, EndRecord, ExceptionName, LifeKind, LifeRecord, NoLinkRecord, PartRecord, Record, RunRecord, RxRecord, Sink, SinkError, TiePlace,
    TieRecord, TxRecord, Verdict,
};
pub use system::{BadLine, BehaviourRef, Code, LARGEST_START_OFFSET_NS, Line, LinkSpec, MessageSpec, Parity, PartSpec, PortSpec, SerialLine, System};
pub use value::{BadNumber, BadWhole, Number, Value, Whole};

/// The number of the contract between engine and part. 0 means: it may change with every version of MechMesh.
pub const CONTRACT: u32 = 0;

/// The number of the form of a recording.
pub const RECORDING: u32 = 0;
