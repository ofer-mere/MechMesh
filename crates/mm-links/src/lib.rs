//! MechMesh: the built-in links, by the name of their behaviour.
//!
//! This crate knows nothing about parts, files or processes. A new kind of link is one more module that implements
//! [`Link`] and one more name in [`make`].

#![forbid(unsafe_code)]

mod serial_wire;

use mm_contract::{Link, LinkSpec, PortName, PortSpec};
use mm_types::Seed;
use serial_wire::SerialWire;

/// Makes the link that `spec` describes. `ends` are the ports of [`LinkSpec::ends`], in that order, with their facts.
/// The error is a sentence for the user that says what of this link cannot be run.
pub fn make(spec: &LinkSpec, ends: &[(PortName, PortSpec)], seed: &Seed) -> Result<Box<dyn Link>, String> {
    match spec.behaviour.as_str() {
        "serial-wire" => Ok(Box::new(SerialWire::new(spec, ends, seed)?)),
        other => Err(format!("MechMesh cannot run the link {} yet: it has no behaviour with the name {other:?}", spec.name)),
    }
}
