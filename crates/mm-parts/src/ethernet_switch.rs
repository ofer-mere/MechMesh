//! A switch: it learns which address is behind which port.
//!
//! Not built yet: the module and its line in [`make`](crate::make) are here so that each part is made in a file of its own.

use mm_contract::Part;

pub fn make(behaviour: &str) -> Result<Box<dyn Part>, String> {
    Err(crate::unknown(behaviour))
}
