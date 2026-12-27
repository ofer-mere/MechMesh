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
//!
//! **Only behaviours that are compiled into the program run without a question.** Everything else needs a [`Permit`], and
//! only [`Store::permits`] makes one, after the user has said yes.

#![forbid(unsafe_code)]

mod child;
mod fingerprint;
mod group;
mod inside;
mod router;
#[cfg(test)]
mod testing;
mod trust;
pub mod wire;

pub use child::{ChildHost, Limits, Program, python_version};
pub use inside::{InProcess, Make, serve};
pub use router::Router;
pub use trust::{Launch, NoPermit, Permit, Starts, Store, TRUSTING_MEANS, Trust, UserSaidYes};
