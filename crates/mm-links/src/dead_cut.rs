//! A link that is wrong on purpose: it says that it was cut and carries on. The test that breaks every link must find it. Only with the feature `test-links`.
//!
//! Not built yet: the module and its line in [`make`](crate::make) are here so that each kind of link is made in a file of its own.

use mm_contract::{Link, LinkSpec, PortName, PortSpec};
use mm_types::Seed;

/// As [`make`](crate::make).
pub fn make(spec: &LinkSpec, _ends: &[(PortName, PortSpec)], _seed: &Seed) -> Result<Box<dyn Link>, String> {
    Err(crate::not_yet(spec))
}
