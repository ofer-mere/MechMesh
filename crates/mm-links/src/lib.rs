//! MechMesh: the built-in links, by the name of their behaviour.
//!
//! This crate knows nothing about parts, files or processes. A new kind of link is one more module that implements
//! [`Link`] and one more name in [`make`].

#![forbid(unsafe_code)]

use mm_contract::{Link, LinkSpec, PortName, PortSpec};
use mm_types::Seed;

/// Makes the link that `spec` describes. `ends` are the ports of [`LinkSpec::ends`], in that order, with their facts.
/// The error is a sentence for the user that says what of this link cannot be run.
pub fn make(spec: &LinkSpec, ends: &[(PortName, PortSpec)], seed: &Seed) -> Result<Box<dyn Link>, String> {
    let _ = (spec, ends, seed);
    todo!("M1-W2")
}
