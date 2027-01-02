//! How a message travels through a pipe: 4 bytes of length, lowest first, and that many bytes of JSON.
//!
//! This is the only place on this side that knows the form. `python/mechmesh/_wire.py` is the other side.

use serde::{Serialize, de::DeserializeOwned};
use std::fmt;
use std::io::{self, Read, Write};

/// The longest message: 16 MiB. The number is a choice.
pub const LONGEST: usize = 16 * 1024 * 1024;

/// Why no message could be read or written.
#[derive(Debug)]
pub enum WireError {
    /// The other side ended in the middle of a message.
    CutOff,
    /// Longer than [`LONGEST`]. With the length in bytes.
    TooLong(usize),
    /// Not a message of the contract. With the reason.
    NotAMessage(String),
    Pipe(io::Error),
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WireError::CutOff => f.write_str("it ended in the middle of a message"),
            WireError::TooLong(n) => f.write_str(&too_long(*n, LONGEST)),
            WireError::NotAMessage(why) => write!(f, "this is not a message of the contract: {why}"),
            WireError::Pipe(e) => write!(f, "the connection failed: {e}"),
        }
    }
}
impl std::error::Error for WireError {}

pub fn too_long(length: usize, longest: usize) -> String {
    format!("a message has {length} bytes, and at most {longest} are allowed")
}

/// The bytes of a message, with its length in front.
pub fn encode(message: &impl Serialize) -> Result<Vec<u8>, WireError> {
    let mut bytes = vec![0; 4];
    serde_json::to_writer(&mut bytes, message).map_err(|e| WireError::NotAMessage(e.to_string()))?;
    let length = bytes.len() - 4;
    match u32::try_from(length) {
        Ok(n) if length <= LONGEST => bytes[..4].copy_from_slice(&n.to_le_bytes()),
        _ => return Err(WireError::TooLong(length)),
    }
    Ok(bytes)
}

/// How many bytes a message has when it is written, without writing it down anywhere.
pub fn length(message: &impl Serialize) -> usize {
    struct Count(usize);
    impl Write for Count {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    let _ = serde_json::to_writer(&mut count, message); // our messages can always be written. If not, `encode` says so
    count.0
}

/// The next message. None: the other side has closed the connection between two messages.
pub fn read<T: DeserializeOwned>(from: &mut impl Read) -> Result<Option<T>, WireError> {
    read_up_to(from, LONGEST)
}

/// The same with a smaller limit.
///
/// The length is checked before anything is read, and memory is taken only for bytes that really come.
pub fn read_up_to<T: DeserializeOwned>(from: &mut impl Read, longest: usize) -> Result<Option<T>, WireError> {
    let mut length = Vec::new();
    from.by_ref().take(4).read_to_end(&mut length).map_err(WireError::Pipe)?;
    let length = match <[u8; 4]>::try_from(length.as_slice()) {
        Ok(four) => u32::from_le_bytes(four) as usize,
        Err(_) if length.is_empty() => return Ok(None),
        Err(_) => return Err(WireError::CutOff),
    };
    if length > longest {
        return Err(WireError::TooLong(length));
    }
    let mut bytes = Vec::new();
    from.by_ref().take(length as u64).read_to_end(&mut bytes).map_err(WireError::Pipe)?;
    if bytes.len() < length {
        return Err(WireError::CutOff);
    }
    serde_json::from_slice(&bytes).map(Some).map_err(|e| WireError::NotAMessage(e.to_string()))
}

/// Writes one message completely.
pub fn write(to: &mut impl Write, message: &impl Serialize) -> Result<(), WireError> {
    to.write_all(&encode(message)?).and_then(|()| to.flush()).map_err(WireError::Pipe)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mm_contract::{FromPart, PartId, Stopped};

    fn framed(length: u32, body: &[u8]) -> Vec<u8> {
        [&length.to_le_bytes(), body].concat()
    }
    fn answer(bytes: &[u8]) -> Result<Option<FromPart>, WireError> {
        read(&mut &bytes[..])
    }

    #[test]
    fn a_message_there_and_back() {
        let stopped = FromPart::Stopped(Stopped::new(PartId(3)));
        let mut bytes = encode(&stopped).unwrap();
        assert_eq!(bytes, framed(22, br#"{"stopped":{"part":3}}"#));
        write(&mut bytes, &stopped).unwrap();
        let mut from = &bytes[..];
        assert_eq!([read(&mut from).unwrap(), read(&mut from).unwrap(), read(&mut from).unwrap()], [Some(stopped.clone()), Some(stopped), None]);
    }

    #[test]
    fn what_is_cut_off_or_no_message() {
        let whole = framed(22, br#"{"stopped":{"part":3}}"#);
        for end in 1..whole.len() {
            assert!(matches!(answer(&whole[..end]), Err(WireError::CutOff)), "{end}");
        }
        for body in [&b"not JSON"[..], b"", b"{}", br#"{"stopped":{"part":3}} x"#, b"\xff\xfe"] {
            assert!(matches!(answer(&framed(body.len() as u32, body)), Err(WireError::NotAMessage(_))), "{body:?}");
        }
    }

    /// A reader that fails the test when somebody reads beyond the length.
    struct Only(&'static [u8]);
    impl Read for Only {
        fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
            assert!(!self.0.is_empty(), "the body of a message that is too long was read");
            self.0.read(to)
        }
    }

    #[test]
    fn the_length_is_checked_first() {
        assert!(matches!(read::<FromPart>(&mut Only(&[1, 0, 0, 1])), Err(WireError::TooLong(n)) if n == LONGEST + 1));
        assert!(matches!(answer(&framed(LONGEST as u32, b"{")), Err(WireError::CutOff)));
        assert!(encode(&"x".repeat(LONGEST - 2)).is_ok());
        assert!(matches!(encode(&"x".repeat(LONGEST - 1)), Err(WireError::TooLong(_))));
    }
}
