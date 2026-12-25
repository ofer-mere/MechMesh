//! The ports of a part: is each fact allowed on this type of port, and does it make sense?

use crate::checker::Checker;
use crate::report::Report;
use crate::values::map_weight;
use crate::wording::{joined, names, show_or_none};
use mm_types::{Decimal, Map, Value};

/// Facts that only a power port has.
pub const POWER_KEYS: [&str; 7] = ["voltage", "current", "typical_current", "rated_current", "nominal", "power_draw", "supply_needed"];

/// A part can have so many ports. The largest switches have a few hundred.
pub const MAX_PORTS: usize = 10_000;
/// The ports of one part can take so many bytes.
const MAX_PORTS_WEIGHT: usize = 64 * 1024 * 1024;

/// Write out ports with a `count`: `out: { count: 2 }` becomes `out1` and `out2`.
/// Each port gets `base`, the name under which the definition has it.
///
/// The error says which limit the ports pass. It belongs to the rule `too-large`.
pub fn expand_ports(ports: &Map) -> Result<Map, String> {
    let mut out = Map::new();
    let mut room = MAX_PORTS_WEIGHT;
    for (name, port) in ports {
        let mut port = port.as_map().cloned().unwrap_or_default();
        let count = port.shift_remove("count").and_then(|c| c.as_int());
        port.insert("base".to_string(), Value::from(name.as_str()));
        // The size is known before anything is written out.
        let copies = usize::try_from(count.unwrap_or(1)).unwrap_or(usize::MAX);
        if copies > MAX_PORTS || out.len() + copies > MAX_PORTS {
            return Err(format!("{name}: a part can have at most {MAX_PORTS} ports, all counts together"));
        }
        room = room
            .checked_sub(copies * (map_weight(&port) + 2 * name.len()))
            .ok_or_else(|| format!("{name}: with all counts written out, the ports need more than {} MiB", MAX_PORTS_WEIGHT / 1024 / 1024))?;
        match count {
            Some(count) => out.extend((1..=count).map(|i| (format!("{name}{i}"), Value::Map(port.clone())))),
            None => {
                out.insert(name.clone(), Value::Map(port));
            }
        }
    }
    Ok(out)
}

/// Does the port speak this protocol? A port that does not say what it speaks may speak anything.
pub(crate) fn may_speak(port: &Value, protocol: &str) -> bool {
    if port.has("protocols") { port.strings("protocols").contains(&protocol) } else { port.str("protocol").is_none_or(|p| p == protocol) }
}

impl Checker {
    /// The entry of a port type in the vocabulary.
    pub(crate) fn port_type(&self, name: &str) -> Option<&Value> {
        self.vocab.map("types").get(name)
    }

    /// Is there a port type with this medium?
    pub(crate) fn is_medium(&self, name: &str) -> bool {
        self.vocab.map("types").values().any(|t| t.str("medium") == Some(name))
    }

    /// Is this a known protocol name? If not, the report says what to write.
    pub fn check_protocol(&self, name: &str, at: &str, report: &mut Report) {
        if self.protocols.contains_key(name) || name.starts_with("x-") {
            return;
        }
        if let Some(meanings) = self.unclear.get(name) {
            let meanings = joined(meanings.as_list().unwrap_or(&[]), " or ");
            report.error("unknown-protocol", at, format!("'{name}' can mean {meanings}, which do not understand each other. Look in the source which one it is"));
            return;
        }
        let right = self.protocols.iter().find(|(_, p)| p.strings("also_called").contains(&name));
        let advice = right.map_or_else(
            || "See vocabulary/protocols.yaml. A library can add its own in library.yaml, and a name that starts with x- is free".to_string(),
            |(right, _)| format!("Write '{right}'"),
        );
        report.error("unknown-protocol", at, format!("'{name}' is not a known protocol name. {advice}"));
    }

    /// Check the facts of one port.
    pub(crate) fn check_port(&self, at: &str, port: &Value, report: &mut Report) {
        let type_name = show_or_none(port.get("type"));
        let Some(type_) = self.port_type(&type_name) else {
            report.error("unknown-port-type", at, format!("'{type_name}' is not in vocabulary/port-types.yaml"));
            return;
        };
        check_role(at, port, type_, report);
        let settings = type_.strings("settings");
        for (key, spec) in self.vocab.map("port_settings") {
            let Some(value) = port.get(key) else { continue };
            if !settings.contains(&key.as_str()) {
                report.error("unknown-port-setting", at, format!("a {type_name} port has no '{key}'"));
            } else if let Err(e) = self.check_port_setting(port, key, value, spec) {
                report.error("bad-value", at, format!("{key}: {e}"));
            }
        }
        for protocol in port.strings("protocols").into_iter().chain(port.str("protocol")) {
            self.check_protocol(protocol, at, report);
        }
        let unknown = port.strings("unknown");
        for need in type_.strings("needs") {
            if !port.has(need) && !unknown.contains(&need) {
                let message = format!("a {type_name} port needs '{need}', for example {need}: 3.3V. If nobody knows it, write unknown: [{need}]");
                report.error("missing-value", at, message);
            }
        }
        if port.has("clock") && port.str("role") == Some("target") {
            report.error("bad-value", at, "clock: the controller makes the clock. For a target, write max_clock");
        }
        if port.has("speeds") && port.has("speed_range") {
            report.error("bad-value", at, "speeds and speed_range: write only one of them");
        }
        if let Some(range) = port.get("speed_range") {
            match self.speed_range(range) {
                Ok((low, high)) if low >= high => report.error("bad-value", at, "speed_range: the lowest speed comes first"),
                Ok(_) => {}
                Err(e) => report.error("bad-value", at, format!("speed_range: {e}")),
            }
        }
        let is_power = type_.str("class") == Some("power");
        for key in &unknown {
            let known = settings.contains(key) || ["speeds", "protocols", "connector", "label", "addresses"].contains(key) || is_power && POWER_KEYS.contains(key);
            if !known {
                report.error("unknown-port-setting", at, format!("unknown: a {type_name} port has no '{key}'"));
            }
        }
        if is_power {
            self.check_power(at, port, report);
            return;
        }
        for key in POWER_KEYS.iter().filter(|k| port.has(k)) {
            report.error("unknown-port-setting", at, format!("a {type_name} port has no '{key}'"));
        }
    }

    /// The value of one port setting: its type and limits, and whether it is among the values that this port can have.
    fn check_port_setting(&self, port: &Value, key: &str, value: &Value, spec: &Value) -> Result<(), String> {
        let checked = self.check_value(value, spec.text("type"), Some(spec))?;
        let shown = value.show();
        if matches!(key, "baud" | "bitrate") {
            let speed = checked.as_decimal().unwrap_or_default();
            if let Some(range) = port.get("speed_range") {
                let (low, high) = self.speed_range(range)?;
                if speed < low || speed > high {
                    return Err(format!("{shown} is outside the speeds of this port ({})", joined(range.as_list().unwrap_or(&[]), " to ")));
                }
            }
            if port.has("speeds") {
                let speeds = port.list("speeds");
                let numbers: Vec<Decimal> = speeds.iter().map(|s| self.units.parse(s, "data-rate")).collect::<Result<_, _>>()?;
                if !numbers.contains(&speed) {
                    return Err(format!("{shown} is not one of the speeds of this port ({})", joined(speeds, ", ")));
                }
            }
        }
        if key == "address" && port.has("addresses") && !port.list("addresses").contains(&checked) {
            return Err(format!("{shown} is not one of the addresses of this port"));
        }
        if key == "protocol" && port.has("protocols") && !port.list("protocols").contains(&checked) {
            return Err(format!("{shown} is not one of the protocols of this port ({})", names(port.strings("protocols"))));
        }
        Ok(())
    }

    /// The lowest and the highest speed of `speed_range`, in bit/s.
    fn speed_range(&self, range: &Value) -> Result<(Decimal, Decimal), String> {
        match range.as_list() {
            Some([low, high]) => Ok((self.units.parse(low, "data-rate")?, self.units.parse(high, "data-rate")?)),
            _ => Err("a range is a list of two speeds".to_string()),
        }
    }

    /// The facts of a power port.
    fn check_power(&self, at: &str, port: &Value, report: &mut Report) {
        let unknown = port.strings("unknown");
        let is_known = |key: &str| port.has(key) || unknown.contains(&key);
        if !is_known("voltage") || !(is_known("current") || is_known("power_draw")) {
            report.error("bad-value", at, "a power port needs voltage, and current or power_draw. If nobody knows them, put the words in 'unknown'");
        }
        if let Err(e) = self.check_power_values(port) {
            report.error("bad-value", at, e);
        }
    }

    fn check_power_values(&self, port: &Value) -> Result<(), String> {
        let written = port.list("voltage");
        let volts: Vec<Decimal> = written.iter().map(|v| self.units.parse(v, "voltage")).collect::<Result<_, _>>()?;
        let range = if let [low, high] = volts[..] { Some((low, high)) } else { None };
        if range.is_some_and(|(low, high)| low > high) {
            return Err("voltage: the lowest value comes first".to_string());
        }
        for (key, quantity) in
            [("current", "current"), ("rated_current", "current"), ("typical_current", "current"), ("supply_needed", "current"), ("power_draw", "power"), ("nominal", "voltage")]
        {
            let Some(value) = port.get(key) else { continue };
            let number = self.units.parse(value, quantity)?;
            if key == "nominal" && range.is_some_and(|(low, high)| number < low || number > high) {
                return Err(format!("nominal: {} is outside {}", value.show(), joined(written, " to ")));
            }
        }
        Ok(())
    }
}

/// The role of a port: which roles its type allows, and which of them this port can have.
fn check_role(at: &str, port: &Value, type_: &Value, report: &mut Report) {
    let type_name = port.text("type");
    let (allowed, own) = (type_.strings("roles"), port.strings("roles"));
    let role = port.str("role");
    let is_allowed = |role: &str| allowed.contains(&role);
    if port.has("roles") && !own.iter().all(|r| is_allowed(r)) {
        let can = if type_.has("roles") { allowed.join(" or ") } else { "a port without a role".to_string() };
        report.error("port-role", at, format!("a {type_name} port can only be {can}"));
    } else if type_.has("roles") && !role.is_some_and(is_allowed) && !(port.has("roles") && role.is_none()) {
        report.error("port-role", at, format!("a {type_name} port needs role: {}", allowed.join(" or ")));
    } else if let Some(role) = role.filter(|r| port.has("roles") && !own.contains(r)) {
        report.error("port-role", at, format!("this port can be {}, not {role}", own.join(" or ")));
    }
    if !type_.has("roles") && role.is_some() {
        report.error("port-role", at, format!("a {type_name} port has no roles"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{checker, data, lines};

    fn port(text: &str) -> Vec<String> {
        let mut report = Report::new();
        checker().check_port("part.p", &data(text), &mut report);
        lines(&report)
    }

    #[test]
    fn ports_with_a_count_are_written_out() {
        let ports = data("a: { type: uart }\nb: { type: gpio, count: 2, level: 5V }");
        let out = Value::Map(expand_ports(ports.as_map().unwrap()).unwrap());
        assert_eq!(out.show(), "{'a': {'type': 'uart', 'base': 'a'}, 'b1': {'type': 'gpio', 'level': '5V', 'base': 'b'}, 'b2': {'type': 'gpio', 'level': '5V', 'base': 'b'}}");
    }

    #[test]
    fn protocol_names() {
        let mut report = Report::new();
        let c = checker();
        for name in ["ubx", "x-mine", "modbus", "nmea-0183", "nonsense"] {
            c.check_protocol(name, "p", &mut report);
        }
        assert_eq!(
            lines(&report),
            [
                "error[unknown-protocol] p: 'modbus' can mean modbus-rtu or modbus-tcp, which do not understand each other. Look in the source which one it is",
                "error[unknown-protocol] p: 'nmea-0183' is not a known protocol name. Write 'nmea'",
                "error[unknown-protocol] p: 'nonsense' is not a known protocol name. See vocabulary/protocols.yaml. A library can add its own in library.yaml, and a name that starts with x- is free",
            ]
        );
    }

    #[test]
    fn roles() {
        assert_eq!(port("{ type: i2c, level: 3.3V }"), ["error[port-role] part.p: a i2c port needs role: controller or target"]);
        assert_eq!(port("{ type: i2c, level: 3.3V, roles: [controller, input] }"), ["error[port-role] part.p: a i2c port can only be controller or target"]);
        assert!(port("{ type: i2c, level: 3.3V, roles: [controller, target] }").is_empty());
        assert_eq!(port("{ type: gpio, level: 3.3V, roles: [output, input], role: both }"), ["error[port-role] part.p: this port can be output or input, not both"]);
        assert_eq!(port("{ type: can, role: both }"), ["error[port-role] part.p: a can port has no roles"]);
        assert_eq!(port("{ type: can, roles: [input, both] }"), ["error[port-role] part.p: a can port can only be a port without a role"]);
    }

    #[test]
    fn speeds() {
        assert_eq!(
            port("{ type: can, bitrate: 2Mbit/s, speed_range: [10kbit/s, 1Mbit/s] }"),
            ["error[bad-value] part.p: bitrate: 2Mbit/s is outside the speeds of this port (10kbit/s to 1Mbit/s)"]
        );
        assert_eq!(port("{ type: rs232, baud: 9601, speeds: [9600, 19200] }"), ["error[bad-value] part.p: baud: 9601 is not one of the speeds of this port (9600, 19200)"]);
        assert_eq!(port("{ type: rs232, speed_range: [9600, 9600] }"), ["error[bad-value] part.p: speed_range: the lowest speed comes first"]);
    }

    #[test]
    fn power() {
        assert_eq!(port("{ type: power-dc, role: sink, voltage: [3V, 3.3V], nominal: 3300mV, current: 1A }"), [""; 0]);
        assert_eq!(port("{ type: power-dc, role: sink, voltage: [5V, 6V], nominal: 7V, unknown: [current] }"), ["error[bad-value] part.p: nominal: 7V is outside 5V to 6V"]);
        assert_eq!(port("{ type: can, voltage: [5V, 6V] }"), ["error[unknown-port-setting] part.p: a can port has no 'voltage'"]);
    }
}
