//! MechMesh: the built-in links, by the name of their behaviour.
//!
//! This crate knows nothing about parts, files or processes. A new kind of link is one more module that implements
//! [`Link`] and one more name in [`make`].
//!
//! With the feature `test-links` there are links that are wrong on purpose, for tests that must find it. It is off in every program that a user gets.

#![forbid(unsafe_code)]

mod can;
mod common;
#[cfg(feature = "test-links")]
mod dead_cut;
mod ethernet;
mod i2c;
#[cfg(test)]
mod play;
mod serial_change;
mod serial_wire;
mod signal;

use mm_contract::{Link, LinkSpec, PortName, PortSpec};
use mm_types::Seed;
use serial_wire::SerialWire;

/// Makes the link that `spec` describes. `ends` are the ports of [`LinkSpec::ends`], in that order, with their facts.
/// The error is a sentence for the user that says what of this link cannot be run.
///
/// **What `make` must refuse, so that nothing is ignored without a word:** a condition, a setting or a port that this link does not know, a kind of
/// port that it cannot join, and a value of [`LinkSpec::sends_again`] that it does not do.
pub fn make(spec: &LinkSpec, ends: &[(PortName, PortSpec)], seed: &Seed) -> Result<Box<dyn Link>, String> {
    match spec.behaviour.as_str() {
        "serial-wire" => Ok(Box::new(SerialWire::new(spec, ends, seed)?)),
        "can-bus" => can::make(spec, ends, seed),
        "i2c-bus" => i2c::make(spec, ends, seed),
        "signal-wire" | "signal-net" => signal::make(spec, ends, seed),
        "ethernet-wire" => ethernet::make(spec, ends, seed),
        #[cfg(feature = "test-links")]
        "test-dead-cut" => dead_cut::make(spec, ends, seed),
        _ => Err(not_yet(spec)),
    }
}

/// The sentence for a behaviour that this version does not have.
fn not_yet(spec: &LinkSpec) -> String {
    format!("MechMesh cannot run the link {} yet: it has no behaviour with the name {:?}", spec.name, spec.behaviour)
}
