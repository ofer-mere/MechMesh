//! MechMesh: the built-in behaviours of parts, by name.
//!
//! This crate sees only the contract, as the part of a stranger does. It knows nothing about links, the engine or files.
//! The first behaviour, `serial-stream`, comes with work package M1-W4.

#![forbid(unsafe_code)]

use mm_contract::Part;

/// Makes the built-in part with this behaviour. `behaviour` is the name in the library, as in
/// [`Start::behaviour`](mm_contract::Start::behaviour): a part in another process knows no more. Everything else comes with
/// `start`, so nothing can be wrong with the settings here. The error is a sentence for the user that names the behaviour.
pub fn make(behaviour: &str) -> Result<Box<dyn Part>, String> {
    let _ = behaviour;
    todo!("M1-W4")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The session and the host of a child process are built against this signature.
    #[test]
    fn the_signature_of_make() {
        let _: fn(&str) -> Result<Box<dyn Part>, String> = make;
    }
}
