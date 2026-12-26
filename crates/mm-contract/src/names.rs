use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fmt;

/// The number of a part in this run: its position in [`System::parts`](crate::System::parts).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PartId(pub u32);

/// A port with its part, written `robot3/gps.uart`. That text is also what is compared (rule 8.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PortName {
    part: String,
    port: String,
}

/// Not a port's full name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadPortName(String);

impl fmt::Display for BadPortName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} is not the full name of a port, like robot3/gps.uart", self.0)
    }
}
impl std::error::Error for BadPortName {}

/// `a-z`, `0-9` and `_`, and a letter first: the names of the project file.
fn is_name(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_lowercase()) && text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

impl PortName {
    pub fn new(part: &str, port: &str) -> Result<PortName, BadPortName> {
        if part.split('/').all(is_name) && is_name(port) { Ok(PortName { part: part.into(), port: port.into() }) } else { Err(BadPortName(format!("{part}.{port}"))) }
    }

    /// The full name of the part, `robot3/gps`.
    pub fn part(&self) -> &str {
        &self.part
    }

    /// The name of the port at its part, `uart`.
    pub fn port(&self) -> &str {
        &self.port
    }
}

impl TryFrom<String> for PortName {
    type Error = BadPortName;
    fn try_from(text: String) -> Result<PortName, BadPortName> {
        let Some((part, port)) = text.split_once('.') else { return Err(BadPortName(text)) };
        PortName::new(part, port)
    }
}
impl From<PortName> for String {
    fn from(p: PortName) -> String {
        p.to_string()
    }
}
impl fmt::Display for PortName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.part, self.port)
    }
}
impl Ord for PortName {
    /// As the written text, character by character.
    fn cmp(&self, other: &PortName) -> Ordering {
        fn text(p: &PortName) -> impl Iterator<Item = u8> {
            p.part.bytes().chain(*b".").chain(p.port.bytes())
        }
        text(self).cmp(text(other))
    }
}
impl PartialOrd for PortName {
    fn partial_cmp(&self, other: &PortName) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_are_compared_as_their_text() {
        // Rule 8: esc10 before esc2; robot/gps before robot2/gps and before robot_a/gps
        let sorted = ["esc10.can", "esc2.can", "robot.can", "robot/gps.a", "robot/gps.b", "robot/gps/x.a", "robot/gps2.a", "robot2/gps.a", "robot_a/gps.a"];
        let mut names: Vec<PortName> = sorted.iter().rev().map(|t| PortName::try_from(t.to_string()).unwrap()).collect();
        names.sort();
        assert_eq!(names.iter().map(PortName::to_string).collect::<Vec<_>>(), sorted);
        assert_eq!((names[3].part(), names[3].port()), ("robot/gps", "a"));
    }

    #[test]
    fn other_texts_are_no_port() {
        for bad in ["", "gps", ".uart", "gps.", "gps.a.b", "/gps.a", "gps/.a", "Gps.a", "gps.a\n", "gps.1a", "g ps.a"] {
            assert!(PortName::try_from(bad.to_string()).is_err(), "{bad:?}");
        }
    }
}
