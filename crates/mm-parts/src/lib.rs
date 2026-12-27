//! MechMesh: the built-in behaviours of parts, by name.
//!
//! This crate sees only the contract, as the part of a stranger does. It knows nothing about links, the engine or files.
//!
//! **A new behaviour** is a module with a type that implements [`Part`], and one line in [`make`].

#![forbid(unsafe_code)]

mod serial_stream;

use mm_contract::Part;

/// Makes the built-in part with this behaviour. `behaviour` is the name in the library, as in
/// [`Start::behaviour`](mm_contract::Start::behaviour): a part in another process knows no more. Everything else comes with
/// `start`, so nothing can be wrong with the settings here. The error is a sentence for the user that names the behaviour.
pub fn make(behaviour: &str) -> Result<Box<dyn Part>, String> {
    match behaviour {
        "serial-stream" => Ok(Box::new(serial_stream::SerialStream::default())),
        other => Err(format!("MechMesh has no built-in part with the behaviour {other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The session and the host of a child process are built against this signature.
    #[test]
    fn the_signature_of_make() {
        let _: fn(&str) -> Result<Box<dyn Part>, String> = make;
        assert!(make("serial-stream").is_ok());
        let said = make("gnss-receiver").err().unwrap();
        assert!(said.contains("gnss-receiver"), "{said}");
    }
}
