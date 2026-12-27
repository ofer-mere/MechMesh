//! MechMesh: the built-in behaviours of parts, by name.
//!
//! This crate sees only the contract, as the part of a stranger does. It knows nothing about links, the engine or files.
//!
//! **A new behaviour** is a module with a type that implements [`Part`], and one line in [`make`].

#![forbid(unsafe_code)]

mod contact;
mod cyclic;
mod ethernet_switch;
mod registers;
mod serial_stream;
mod speed_drive;
mod stand_in;

use mm_contract::Part;

/// Makes the built-in part with this behaviour. `behaviour` is the name in the library, as in
/// [`Start::behaviour`](mm_contract::Start::behaviour): a part in another process knows no more. Everything else comes with
/// `start`, so nothing can be wrong with the settings here. The error is a sentence for the user that names the behaviour.
pub fn make(behaviour: &str) -> Result<Box<dyn Part>, String> {
    match behaviour {
        "serial-stream" => Ok(Box::new(serial_stream::SerialStream::default())),
        "speed-drive" => speed_drive::make(behaviour),
        "contact" => contact::make(behaviour),
        "registers" => registers::make(behaviour),
        "ethernet-switch" => ethernet_switch::make(behaviour),
        "stand-in" => stand_in::make(behaviour),
        _ => Err(unknown(behaviour)),
    }
}

/// The sentence for a behaviour that this version does not have.
fn unknown(behaviour: &str) -> String {
    format!("MechMesh has no built-in part with the behaviour {behaviour:?}")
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
