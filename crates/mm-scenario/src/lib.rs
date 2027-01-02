//! MechMesh: the events of a run, and the tests that look at it.
//!
//! Data in, data out. This crate reads no file, starts no process and does not know the engine: the session gives it values and hands on what it
//! says. It knows no kind of bus either: how a link is broken stands in its definition, as [`BreakTest`](mm_contract::BreakTest).
//!
//! | Module | What it does |
//! |---|---|
//! | `schedule` | [`Schedule`], the [`EventSource`](mm_contract::EventSource) of today: `for`, `over`, and what is asked for during the run |
//! | `judge` | [`Judge`]: looks at values after each instant and gives a result for each test |
//! | `breaking` | The scenario that breaks every link, made from the project |

#![forbid(unsafe_code)]
// The signatures come first, the bodies later. This line goes away with the last `todo!`
#![allow(unused_variables, dead_code)]

mod breaking;
mod judge;
mod number;
mod schedule;

pub use breaking::{Breaking, Generated, NotBroken, Quiet, Stretch, StretchKind, generate};
pub use judge::{Judge, ScriptSaid, TestOutcome, Values};
pub use schedule::{BadSchedule, Schedule};
