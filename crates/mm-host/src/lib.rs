//! MechMesh: running parts, in this process or in a child, with limits in real time.
//!
//! This is the only crate that starts a process, and the home of the trust store. It knows nothing about links, the order
//! of steps or what a message means.
//!
//! | Host | Runs |
//! |---|---|
//! | [`InProcess`] | Built-in parts, in this process |
//! | [`ChildHost`] | One process for each part: a built-in one, or a file of a library written in Python |
//! | [`Router`] | Sends each message to the host of its part |
//! | [`Script`], [`judge`] | A program of the project that asks for events, or that judges a recording. It is no part |
//! | [`fence`] | Starts a program inside walls that Linux enforces, with a keeper beside it if wanted |
//!
//! **Only behaviours that are compiled into the program run without a question.** Everything else needs a [`Permit`], and
//! only [`Store::permits`] makes one, after the user has said yes.

#![deny(unsafe_code)] // One module may: `fence::kernel`. The architecture test names it

mod child;
pub mod fence;
mod fingerprint;
mod group;
mod inside;
mod process;
mod router;
mod script;
#[cfg(test)]
mod testing;
mod trust;
pub mod wire;

pub use child::{ChildHost, Limits, Program, python_version};
pub use inside::{InProcess, Make, Outputs, serve};
pub use router::Router;
pub use script::{EVENTS_IN_A_RUN, EVENTS_IN_ONE_ANSWER, Judged, LONGEST_ANSWER, Script, ScriptFailure, judge};
pub use trust::{Launch, NoPermit, Permit, Starts, Store, TRUSTING_MEANS, Trust, UserSaidYes};
