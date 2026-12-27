//! A device that is only a map of registers: [`Payload::Registers`](mm_contract::Payload::Registers).
//!
//! Not built yet: the module and its line in [`make`](crate::make) are here so that each part is made in a file of its own.

use mm_contract::Part;

pub fn make(behaviour: &str) -> Result<Box<dyn Part>, String> {
    Err(crate::unknown(behaviour))
}
