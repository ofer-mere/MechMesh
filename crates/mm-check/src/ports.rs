//! The ports of a part: is each fact allowed on this type of port, and does it make sense?

use crate::checker::Checker;
use crate::place::At;
use crate::protocols::Protocols;
use crate::report::Report;
use crate::same::Same;
use crate::stand_in::{read_mac, wrong_mac};
use crate::values::map_weight;
use crate::wording::{joined, names, show_or_none};
use mm_types::{Decimal, Map, Value, with_article};
use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// The lists that were read, by the names of the part and the port.
pub(crate) type AllPortLists = Rc<RefCell<HashMap<(String, String), Rc<PortLists>>>>;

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

/// The values of a list, to look one up at once, and the list as text for a message.
struct Listed<T> {
    all: HashSet<T>,
    shown: String,
}

/// What was read from the lists of one port: the values that its settings can have.
/// Nothing can change these lists in a system, so they are read once, when a setting is first compared with them.
#[derive(Default)]
pub(crate) struct PortLists {
    /// Nothing if one of them cannot be read.
    speeds: OnceCell<Option<Listed<Decimal>>>,
    protocols: OnceCell<Listed<String>>,
    addresses: OnceCell<HashSet<Same>>,
}

impl PortLists {
    fn speeds(&self, checker: &Checker, port: &Value) -> Option<&Listed<Decimal>> {
        let read = || {
            let speeds = port.list("speeds");
            let all = speeds.iter().map(|s| checker.units.parse(s, "data-rate")).collect::<Result<_, _>>().ok()?;
            Some(Listed { all, shown: joined(speeds, ", ") })
        };
        self.speeds.get_or_init(read).as_ref()
    }

    fn protocols(&self, port: &Value) -> &Listed<String> {
        self.protocols.get_or_init(|| {
            let protocols = port.strings("protocols");
            Listed { all: protocols.iter().map(ToString::to_string).collect(), shown: names(protocols) }
        })
    }

    fn addresses(&self, port: &Value) -> &HashSet<Same> {
        self.addresses.get_or_init(|| port.list("addresses").iter().map(Same::of).collect())
    }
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

    /// Check the facts of one port. `known` are the protocol names that its file can use.
    pub(crate) fn check_port(&self, at: &At, port: &Value, known: &Protocols, report: &mut Report) {
        let type_name = show_or_none(port.get("type"));
        let Some(type_) = self.port_type(&type_name) else {
            report.error("unknown-port-type", at, format!("'{type_name}' is not in vocabulary/port-types.yaml"));
            return;
        };
        check_role(at, port, type_, report);
        let settings = type_.strings("settings");
        let lists = PortLists::default();
        for (key, spec) in self.vocab.map("port_settings") {
            let Some(value) = port.get(key) else { continue };
            if !settings.contains(&key.as_str()) {
                report.error("unknown-port-setting", at, format!("{} port has no '{key}'", with_article(&type_name)));
            } else if let Err(e) = self.check_port_setting(port, &lists, key, value, spec) {
                report.error("bad-value", at, format!("{key}: {e}"));
            }
        }
        for protocol in port.strings("protocols").into_iter().chain(port.str("protocol")) {
            known.check(protocol, at, report);
        }
        for problem in self.place_problems(port) {
            report.error("bad-value", at, problem);
        }
        let unknown = port.strings("unknown");
        for need in type_.strings("needs") {
            if !port.has(need) && !unknown.contains(&need) {
                let message = format!("{} port needs '{need}', for example {need}: 3.3V. If nobody knows it, write unknown: [{need}]", with_article(&type_name));
                report.error("missing-value", at, message);
            }
        }
        if port.has("clock") {
            check_clock(at, port, report);
        }
        if port.has("speeds") && port.has("speed_range") {
            report.error("bad-value", at, "speeds and speed_range: write only one of them");
        }
        // The speeds of a serial port have the limits of its baud.
        let baud = self.vocab.map("port_settings").get("baud").filter(|_| settings.contains(&"baud"));
        let read = |speed: &Value| match baud {
            Some(spec) => self.check_value(speed, "data-rate", Some(spec)).map(|v| v.as_decimal().unwrap_or_default()),
            None => self.data_rate(speed),
        };
        for e in port.list("speeds").iter().filter_map(|speed| read(speed).err()) {
            report.error("bad-value", at, format!("speeds: {e}"));
        }
        if let Some(range) = port.get("speed_range") {
            match two_speeds(range, read) {
                Ok((low, high)) if low >= high => report.error("bad-value", at, "speed_range: the lowest speed comes first"),
                Ok(_) => {}
                Err(e) => report.error("bad-value", at, format!("speed_range: {e}")),
            }
        }
        let is_power = type_.str("class") == Some("power");
        for key in &unknown {
            let known = settings.contains(key) || ["speeds", "protocols", "connector", "label", "addresses"].contains(key) || is_power && POWER_KEYS.contains(key);
            if !known {
                report.error("unknown-port-setting", at, format!("unknown: {} port has no '{key}'", with_article(&type_name)));
            }
        }
        if is_power {
            self.check_power(at, port, report);
            return;
        }
        for key in POWER_KEYS.iter().filter(|k| port.has(k)) {
            report.error("unknown-port-setting", at, format!("{} port has no '{key}'", with_article(&type_name)));
        }
    }

    /// What becomes wrong when the setting `key` of this port gets a new value. A finding that the port has already is not told again.
    ///
    /// This gives what [`Checker::check_port`] finds for the new port and not for the old one. It looks only at what one
    /// setting can change: `lists` keeps what is read from the lists of the port, so a long list costs its time once.
    /// The caller must have found `key` among the settings of this type of port.
    pub(crate) fn check_new_value(&self, port: &Value, key: &str, value: &Value, known: &Protocols, lists: &PortLists, report: &mut Report) {
        let Some(spec) = self.vocab.map("port_settings").get(key) else { return };
        if let Err(e) = self.check_port_setting(port, lists, key, value, spec) {
            let before = port.get(key).and_then(|old| self.check_port_setting(port, lists, key, old, spec).err());
            if before.as_ref() != Some(&e) {
                report.error("bad-value", "", format!("{key}: {e}"));
            }
        }
        match (key, value.as_str()) {
            ("protocol", Some(name)) if port.str("protocol") != Some(name) && !lists.protocols(port).all.contains(name) => known.check(name, &At::default(), report),
            ("clock", _) if !port.has("clock") => check_clock(&At::default(), port, report),
            _ => {}
        }
    }

    /// The value of one port setting: its type and limits, and whether it is among the values that this port can have.
    fn check_port_setting(&self, port: &Value, lists: &PortLists, key: &str, value: &Value, spec: &Value) -> Result<(), String> {
        let checked = self.check_value(value, spec.text("type"), Some(spec))?;
        let shown = value.show();
        if matches!(key, "baud" | "bitrate") {
            let speed = checked.as_decimal().unwrap_or_default();
            if let Some(range) = port.get("speed_range") {
                // A range or a list that cannot be read is reported for itself. Nothing can be compared with it.
                let range_of = two_speeds(range, |speed| self.units.parse(speed, "data-rate"));
                if range_of.is_ok_and(|(low, high)| speed < low || speed > high) {
                    return Err(format!("{shown} is outside the speeds of this port ({})", joined(range.as_list().unwrap_or(&[]), " to ")));
                }
            }
            if port.has("speeds") {
                if let Some(speeds) = lists.speeds(self, port).filter(|speeds| !speeds.all.contains(&speed)) {
                    return Err(format!("{shown} is not one of the speeds of this port ({})", speeds.shown));
                }
            }
        }
        // The same words as the refusal of a run.
        if key == "stop_bits" && checked.as_decimal().is_some_and(|bits| !(bits * Decimal::TWO).fract().is_zero()) {
            return Err(format!("a serial port has 1, 1.5 or 2 stop bits, not {shown}"));
        }
        if key == "mac" && checked.as_str().and_then(read_mac).is_none() {
            return Err(wrong_mac(&shown));
        }
        if key == "address" && port.has("addresses") && !lists.addresses(port).contains(&Same::of(&checked)) {
            return Err(format!("{shown} is not one of the addresses of this port"));
        }
        if key == "protocol" && port.has("protocols") {
            let protocols = lists.protocols(port);
            if !checked.as_str().is_some_and(|name| protocols.all.contains(name)) {
                return Err(format!("{shown} is not one of the protocols of this port ({})", protocols.shown));
            }
        }
        Ok(())
    }

    /// A speed of data in bit/s, which cannot be below 0. The vocabulary has no entry for a value of this kind that is no port setting.
    pub(crate) fn data_rate(&self, value: &Value) -> Result<Decimal, String> {
        let not_below_zero = Value::Map([("min".to_string(), Value::from("0bit/s"))].into_iter().collect());
        let checked = self.check_value(value, "data-rate", Some(&not_below_zero))?;
        Ok(checked.as_decimal().unwrap_or_default())
    }

    /// The facts of a power port.
    fn check_power(&self, at: &At, port: &Value, report: &mut Report) {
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
            let number = match quantity {
                "current" => self.measure(value, "supply-current")?,
                "power" => self.measure(value, "supply-power")?,
                _ => self.units.parse(value, quantity)?,
            };
            if key == "nominal" && range.is_some_and(|(low, high)| number < low || number > high) {
                return Err(format!("nominal: {} is outside {}", value.show(), joined(written, " to ")));
            }
        }
        Ok(())
    }
}

/// The roles that a project may give to this port. `is_own` = the project wrote the port itself. The error says why there are none.
pub(crate) fn roles_to_choose<'v>(port: &'v Value, type_: &'v Value, is_own: bool) -> Result<Vec<&'v str>, String> {
    match (port.has("roles"), is_own) {
        (true, _) => Ok(port.strings("roles")),
        (false, true) => Ok(type_.strings("roles")),
        (false, false) => Err(format!("the role of this port is fixed ({})", port.str("role").unwrap_or("it has none"))),
    }
}

/// The role of a port: which roles its type allows, and which of them this port can have.
fn check_role(at: &At, port: &Value, type_: &Value, report: &mut Report) {
    let type_name = port.text("type");
    let (allowed, own) = (type_.strings("roles"), port.strings("roles"));
    let role = port.str("role");
    let is_allowed = |role: &str| allowed.contains(&role);
    if port.has("roles") && !own.iter().all(|r| is_allowed(r)) {
        let can = if type_.has("roles") { allowed.join(" or ") } else { "a port without a role".to_string() };
        report.error("port-role", at, format!("{} port can only be {can}", with_article(type_name)));
    } else if type_.has("roles") && !role.is_some_and(is_allowed) && !(port.has("roles") && role.is_none()) {
        report.error("port-role", at, format!("{} port needs role: {}", with_article(type_name), allowed.join(" or ")));
    } else if let Some(role) = role.filter(|r| port.has("roles") && !own.contains(r)) {
        report.error("port-role", at, format!("this port can be {}, not {role}", own.join(" or ")));
    }
    if !type_.has("roles") && role.is_some() {
        report.error("port-role", at, format!("{} port has no roles", with_article(type_name)));
    }
}

/// A port with a clock must be one that makes it.
fn check_clock(at: &At, port: &Value, report: &mut Report) {
    if port.str("role") == Some("target") {
        report.error("bad-value", at, "clock: the controller makes the clock. For a target, write max_clock");
    }
}

/// The lowest and the highest speed of `speed_range`, in bit/s.
fn two_speeds(range: &Value, read: impl Fn(&Value) -> Result<Decimal, String>) -> Result<(Decimal, Decimal), String> {
    match range.as_list() {
        Some([low, high]) => Ok((read(low)?, read(high)?)),
        _ => Err("a range is a list of two speeds".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{checker, data, lines};

    fn port(text: &str) -> Vec<String> {
        let mut report = Report::new();
        let checker = checker();
        checker.check_port(&"part.p".into(), &data(text), &checker.protocols, &mut report);
        lines(&report)
    }

    #[test]
    fn ports_with_a_count_are_written_out() {
        let ports = data("a: { type: uart }\nb: { type: gpio, count: 2, level: 5V }");
        let out = Value::Map(expand_ports(ports.as_map().unwrap()).unwrap());
        assert_eq!(out.show(), "{'a': {'type': 'uart', 'base': 'a'}, 'b1': {'type': 'gpio', 'level': '5V', 'base': 'b'}, 'b2': {'type': 'gpio', 'level': '5V', 'base': 'b'}}");
    }

    #[test]
    fn roles() {
        assert_eq!(port("{ type: i2c, level: 3.3V }"), ["error[port-role] part.p: an i2c port needs role: controller or target"]);
        assert_eq!(port("{ type: i2c, level: 3.3V, roles: [controller, input] }"), ["error[port-role] part.p: an i2c port can only be controller or target"]);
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

    /// A changed value is told as the whole check of both ports would tell it: what the new port has and the old one has not.
    #[test]
    fn a_new_value_is_checked_like_the_whole_port() {
        let c = checker();
        let mut different = HashSet::new();
        for text in [
            "{ type: rs485, baud: 9600, speeds: [9600, 19200], protocols: [modbus-rtu, nonsense], addresses: [1, 0x20, 30.0], address: 1 }",
            "{ type: rs485, baud: 1, speeds: [9600, 5V], protocol: nonsense, address: 77, addresses: [1] }",
            "{ type: rs485, speed_range: [9600, 19200], protocols: [modbus-rtu], protocol: nonsense }",
            "{ type: rs485, speed_range: [5V, 1] }",
            "{ type: i2c, level: 3.3V, role: target, addresses: [\"0x68\", 0x69] }",
            "{ type: i2c, role: target, clock: 100kHz }",
            "{ type: i2c, role: controller, unknown: [level] }",
            "{ type: ethernet, address: 10.0.0.1/24 }",
            "{ type: nonsense, baud: 1 }",
        ] {
            let old = data(text);
            let lists = PortLists::default();
            let settings = c.port_type(old.text("type")).map(|t| t.strings("settings")).unwrap_or_default();
            for (key, value) in [
                ("baud", "9600"),
                ("baud", "1"),
                ("baud", "9600bit/s"),
                ("baud", "9601"),
                ("baud", "5V"),
                ("baud", "-1bit/s"),
                ("protocol", "modbus-rtu"),
                ("protocol", "nonsense"),
                ("protocol", "other-nonsense"),
                ("address", "1"),
                ("address", "32"),
                ("address", "30"),
                ("address", "77"),
                ("address", "\"0x68\""),
                ("address", "10.0.0.300/24"),
                ("clock", "100kHz"),
                ("clock", "5V"),
                ("level", "5V"),
                ("level", "5Hz"),
            ]
            .into_iter()
            .filter(|(key, _)| settings.contains(key))
            {
                let value = data(&format!("x: {value}")).get("x").unwrap().clone();
                let mut new = old.clone();
                new.as_map_mut().unwrap().insert(key.to_string(), value.clone());
                let whole = |port: &Value| {
                    let mut report = Report::new();
                    c.check_port(&At::default(), port, &c.protocols, &mut report);
                    lines(&report)
                };
                let before = whole(&old);
                let wanted: Vec<String> = whole(&new).into_iter().filter(|line| !before.contains(line)).collect();
                let mut report = Report::new();
                c.check_new_value(&old, key, &value, &c.protocols, &lists, &mut report);
                assert_eq!(lines(&report), wanted, "{text} {key}: {}", value.show());
                different.extend(wanted);
            }
        }
        assert!(different.len() > 15, "{different:?}");
    }

    #[test]
    fn power() {
        assert_eq!(port("{ type: power-dc, role: sink, voltage: [3V, 3.3V], nominal: 3300mV, current: 1A }"), [""; 0]);
        assert_eq!(port("{ type: power-dc, role: sink, voltage: [5V, 6V], nominal: 7V, unknown: [current] }"), ["error[bad-value] part.p: nominal: 7V is outside 5V to 6V"]);
        assert_eq!(port("{ type: can, voltage: [5V, 6V] }"), ["error[unknown-port-setting] part.p: a can port has no 'voltage'"]);
    }
}
