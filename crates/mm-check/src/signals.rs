//! Wires with one level: what an open wire does to a part, and inputs that stop something.

use crate::fit::Used;
use crate::links::Joined;
use crate::model::Model;
use crate::place::Thing;
use crate::report::Report;

/// Does an open wire at this input read as the level that stops? Nothing if the input stops nothing.
fn open_wire_stops(port: &mm_types::Value) -> Option<bool> {
    let stops_at = port.str("stops_at")?;
    let reads_as = port.str("pull").map(|pull| if pull == "up" { "high" } else { "low" });
    Some(reads_as == Some(stops_at))
}

impl Model<'_> {
    /// An input that stops something, and nothing is at it. An assembly alone does not say what will be there.
    pub(crate) fn check_open_stops(&self, used: &Used, report: &mut Report) {
        if self.is_alone {
            return;
        }
        for (path, part) in self.parts.iter().filter(|(_, part)| !part.is_off()) {
            for (name, port) in &part.ports {
                // A link that could not be read may lead here. That was told.
                let is_open = !used.contains_key(&(path.as_str(), name.as_str())) && !self.open_links.iter().any(|parts| parts.contains(path));
                let Some(stops) = open_wire_stops(port).filter(|_| is_open) else { continue };
                let level = port.text("stops_at");
                let message = if stops {
                    format!("stops the part at {level}, nothing is connected, and an open wire reads as {level} here, so it will never run")
                } else {
                    let why = port.str("pull").map_or_else(|| "nobody says what an open wire reads as ('pull')".to_string(), |pull| format!("'pull: {pull}' is the other level"));
                    format!("stops the part at {level}, but nothing is connected and {why}, so nothing can stop it")
                };
                self.warning(report, "stop-input", Thing::Port(path, name), message);
            }
        }
    }

    /// Inputs on a wire: does somebody say what they read when the wire is open?
    pub(crate) fn check_open_inputs(&self, ends: &[Joined], report: &mut Report) {
        for end in ends.iter().filter(|end| end.port.str("role") == Some("input") && self.has_setting(end.port, "pull")) {
            let (part, name) = crate::wiring::split_port(end.name);
            let at = Thing::Port(part, name);
            match (end.port.str("pull"), open_wire_stops(end.port)) {
                (Some(pull), Some(false)) => {
                    let level = end.port.text("stops_at");
                    let message = format!("stops the part at {level}, but with 'pull: {pull}' a cut wire reads as the other level, so a cut wire does not stop it");
                    self.warning(report, "stop-input", at, message);
                }
                // That nobody found it was told as an unknown value.
                (None, _) if !end.port.strings("unknown").contains(&"pull") => {
                    let message = "has no 'pull', so nobody knows what it reads when the wire is open or cut. Write pull: up or pull: down";
                    self.warning(report, "open-input", at, message);
                }
                _ => {}
            }
        }
    }
}
