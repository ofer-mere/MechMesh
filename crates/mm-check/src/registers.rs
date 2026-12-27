//! Register maps and lists of messages: what a program can say to a part, and what it hears.

use crate::checker::Checker;
use crate::evidence::text_of;
use crate::folders::{MAX_STORED, NotRead, inside, read_file};
use crate::library::Library;
use crate::place::At;
use crate::ports::may_speak;
use crate::report::Report;
use crate::wording::hex_prefixed;
use mm_types::{Map, Value};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// A message in a DBC file (a common list of CAN messages): `BO_ 100 EngineState: 8 ECU`.
static DBC_MESSAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^BO_ +[0-9]+ +([A-Za-z0-9_]+) *:").expect("the pattern is right"));

/// One register can stand over so many addresses. The longest block that Modbus reads at once has 125.
const MAX_REGISTER: i128 = 4_096;
/// So many addresses and bits are looked at in one definition.
const MAX_PLACES: i128 = 1_000_000;

/// Is this number too long for so many bits?
fn is_too_long(number: i128, bits: i128) -> bool {
    u32::try_from(bits).ok().and_then(|bits| number.checked_shr(bits)).is_some_and(|rest| rest > 0)
}

/// What a register map needs and no run can do yet, one text for each kind. The map itself is right: it can be drawn and checked.
pub(crate) fn not_built(registers: &Value) -> Vec<String> {
    if registers.text("style") == "modbus" {
        return vec!["Modbus".to_string()];
    }
    let number = |of: &Value, key: &str| of.get(key).and_then(Value::as_int).unwrap_or(1);
    let map = registers.map("map");
    let mut out = Vec::new();
    let mut add = |is: bool, what: &str| {
        if is {
            out.push(what.to_string());
        }
    };
    add(registers.str("writes") == Some("pairs"), "'writes: pairs'");
    let ends = |r: &Value| r.get("address").and_then(Value::as_int).unwrap_or(0).saturating_add(number(r, "size")) - 1;
    add(map.values().any(|r| ends(r) > 0xFF), "an address of more than one byte");
    add(map.values().any(|r| number(r, "size").saturating_mul(number(registers, "bytes_per_address")) > 8), "a register of more than 8 bytes");
    for key in ["clear_on_read", "fields", "commands"] {
        add(map.values().any(|r| r.get(key).is_some_and(Value::truthy)), &format!("'{key}'"));
    }
    for source in ["files", "function"] {
        add(map.values().any(|r| r.str("from").is_some_and(|from| from.split('.').next() == Some(source))), &format!("a value from '{source}'"));
    }
    out
}

impl Checker {
    /// A register map as data: every address is used once, every bit is used once, and every reference exists.
    pub(crate) fn check_registers(&self, d: &Value, ports: &Map, report: &mut Report) {
        let at = d.text("id");
        let Some(registers) = d.get("registers") else {
            return;
        };
        let modbus = registers.text("style") == "modbus";
        for name in registers.strings("over") {
            match ports.get(name) {
                None => report.error("unknown-port", at, format!("registers.over names '{name}', which is not a port")),
                Some(port) if modbus => {
                    if !port.strings("protocols").iter().any(|p| matches!(*p, "modbus-rtu" | "modbus-tcp")) {
                        report.error("registers", at, format!("port '{name}' does not speak Modbus"));
                    }
                }
                Some(port) => {
                    if self.port_type(port.text("type")).and_then(|t| t.str("class")) != Some("transaction") {
                        report.error("registers", at, format!("port '{name}' is not I2C or SPI"));
                    }
                }
            }
        }
        let number = |of: &Value, key: &str, usual: i128| of.get(key).and_then(Value::as_int).unwrap_or(usual);
        // How many bytes stand behind one address.
        let bytes = if modbus { 2 } else { number(registers, "bytes_per_address", 1) };
        let map = registers.map("map");
        let one = if modbus { 2 } else { 1 };
        if !registers.has("byte_order") && map.values().any(|r| number(r, "size", 1).saturating_mul(bytes) > one) {
            let unit = if modbus { "one address" } else { "one byte" };
            report.error("registers", at, format!("some registers are longer than {unit}, so 'byte_order' is needed"));
        }
        let mut used = HashMap::new();
        // What is left of the limit for the whole definition.
        let mut places = MAX_PLACES;
        let mut looked_at = 0;
        for (name, register) in map {
            let size = number(register, "size", 1);
            let bits = size.saturating_mul(bytes).saturating_mul(8);
            if size > MAX_REGISTER {
                report.error("too-large", at, format!("registers.{name}: size {size} is more than {MAX_REGISTER} addresses, and that is the limit for one register"));
                continue;
            }
            if modbus != register.has("table") {
                let what = if modbus { "say which table: holding, input, coil or discrete" } else { "'table' is only for Modbus" };
                report.error("registers", at, format!("{name}: {what}"));
            }
            // Without a table there is one row of addresses. It has no name.
            let tables = if register.get("table").is_some_and(|t| t.as_list().is_some()) { register.strings("table") } else { vec![register.text("table")] };
            let access = register.text("access");
            let first = number(register, "address", 0);
            places = places.saturating_sub(size.saturating_mul(tables.len() as i128 * 2)).saturating_sub(bits_in_fields(register, bits));
            // Each of them is looked up in a table.
            self.work.spend(usize::try_from(MAX_PLACES - places).unwrap_or(usize::MAX).saturating_sub(looked_at).saturating_mul(4));
            looked_at = usize::try_from(MAX_PLACES - places).unwrap_or(usize::MAX);
            if places < 0 {
                report.error("too-large", at, format!("registers.{name}: up to here the registers and their fields have more than {MAX_PLACES} addresses and bits"));
                return;
            }
            for address in first..first.saturating_add(size) {
                for way in if access == "read-write" { vec!["read", "write"] } else { vec![access] } {
                    let mut others: Vec<&str> = Vec::new();
                    for table in &tables {
                        let other: &str = used.entry((*table, address, way)).or_insert(name.as_str());
                        if other != name && !others.contains(&other) {
                            others.push(other);
                        }
                    }
                    for other in others {
                        report.error("registers", at, format!("{other} and {name} both use address {}", hex_prefixed(address)));
                    }
                }
            }
            if register.has("scale") && !register.text("from").starts_with("settings.") {
                report.error("registers", at, format!("{name}: 'scale' only has a meaning with 'from: settings.<name>'"));
            }
            let commands = register.map("commands").iter().map(|(command, value)| (command.as_str(), value.get("value").unwrap_or(value)));
            for (word, value) in register.get("reset").map(|r| ("reset", r)).into_iter().chain(commands) {
                if let Some(value) = value.as_int().filter(|v| is_too_long(*v, bits)) {
                    report.error("registers", at, format!("{name}: {word} {} does not fit into {bits} bits", hex_prefixed(value)));
                }
            }
            check_fields(at, name, register, bits, report);
            if register.has("commands") && access == "read" {
                report.error("registers", at, format!("{name}: commands need a register that can be written"));
            }
            let from = register.str("from").unwrap_or("code");
            let exists = match from.split_once('.') {
                Some(("settings", setting)) => d.map("settings").contains_key(setting),
                Some(("files", slot)) => d.get("payload").is_some_and(|p| p.map("files").contains_key(slot)),
                _ => true,
            };
            if !exists {
                report.error("registers", at, format!("{name}: '{from}' does not exist in this definition"));
            }
        }
    }

    /// What a model says in a protocol: the ports, how often, and whether the names are in the maker's list.
    pub(crate) fn check_messages(&self, d: &Value, ports: &Map, report: &mut Report, library: &Library) {
        let at = d.text("id");
        let mut read = 0;
        for (group, messages) in d.map("messages") {
            let protocol = messages.text("protocol");
            library.protocols.check(protocol, &At::from(format!("{at} messages.{group}")), report);
            for name in messages.strings("over") {
                match ports.get(name) {
                    None => report.error("unknown-port", at, format!("messages.{group}.over names '{name}', which is not a port")),
                    Some(port) if !may_speak(port, protocol) => report.error("messages", at, format!("messages.{group}: port '{name}' does not speak {protocol}")),
                    Some(_) => {}
                }
            }
            for (name, when) in messages.map("sends") {
                let word = when.as_str().unwrap_or("");
                if matches!(word, "on-request" | "on-change") {
                    continue;
                }
                if let Some(setting) = word.strip_prefix("settings.") {
                    if d.map("settings").get(setting).and_then(|s| s.str("type")) != Some("frequency") {
                        report.error("messages", at, format!("messages.{group}: {name}: '{word}' is not a setting of type frequency"));
                    }
                } else if let Err(e) = self.check_value(when, "frequency", None) {
                    report.error("bad-value", at, format!("messages.{group}: {name}: {e}"));
                }
            }
            // A file that is not there, or not in the library, has a finding of its own already.
            let Some(file) = messages.str("file") else { continue };
            let Ok(path) = inside(&library.folder, file) else { continue };
            let bytes = match read_file(&path, MAX_STORED) {
                Ok(bytes) => bytes,
                Err(NotRead::TooLarge(why)) => {
                    report.error("too-large", at, format!("messages.{group}.file: {file}: {why}"));
                    continue;
                }
                Err(NotRead::Unreadable(why)) => {
                    report.error("library-file", at, format!("messages.{group}.file: '{file}' cannot be read: {why}"));
                    continue;
                }
            };
            read += bytes.len() as u64;
            if read > 2 * MAX_STORED {
                report.error("too-large", at, format!("messages.{group}: up to here the files with messages have more than {} MiB", 2 * MAX_STORED / 1024 / 1024));
                return;
            }
            let text = text_of(&bytes);
            let known: Option<HashSet<&str>> = (messages.text("form") == "dbc").then(|| DBC_MESSAGE.captures_iter(&text).filter_map(|m| m.get(1)).map(|m| m.as_str()).collect());
            for name in messages.map("sends").keys().map(String::as_str).chain(messages.strings("accepts")) {
                if !known.as_ref().map_or_else(|| text.contains(name), |known| known.contains(name)) {
                    report.error("messages", at, format!("messages.{group}: {file} has no message '{name}'"));
                }
            }
        }
    }
}

/// How many bits all fields of one register have together, as far as they are inside it.
fn bits_in_fields(register: &Value, size: i128) -> i128 {
    let of_one = |spec: &Value| {
        let written = spec.list("bits");
        let (low, high) = (written.first().and_then(Value::as_int).unwrap_or(0), written.last().and_then(Value::as_int).unwrap_or(0));
        high.min(size).saturating_sub(low).saturating_add(1).max(1)
    };
    register.map("fields").values().map(of_one).fold(0, i128::saturating_add)
}

/// The fields of one register: they stay inside it, and no two of them share a bit.
fn check_fields(at: &str, name: &str, register: &Value, size: i128, report: &mut Report) {
    let mut bits: HashMap<i128, &str> = HashMap::new();
    for (field, spec) in register.map("fields") {
        let written = spec.list("bits");
        let (Some(low), Some(high)) = (written.first().and_then(Value::as_int), written.last().and_then(Value::as_int)) else {
            continue;
        };
        if low > high || high >= size {
            let shown = Value::List(written.to_vec()).show();
            report.error("registers", at, format!("{name}.{field}: bits {shown} are not inside {size} bits, lowest first"));
        }
        for bit in low..=high.min(size) {
            let first = *bits.entry(bit).or_insert(field);
            if first != field {
                report.error("registers", at, format!("{name}: {first} and {field} both use bit {bit}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::expand_ports;
    use crate::testing::{checker, data, lines};

    fn registers(text: &str) -> Vec<String> {
        let d = data(&format!("id: x\nports: {{ i: {{ type: i2c }}, m: {{ type: rs485, protocols: [modbus-rtu] }}, c: {{ type: can }} }}\nregisters:\n{text}"));
        let mut report = Report::new();
        checker().check_registers(&d, &expand_ports(d.map("ports")).unwrap(), &mut report);
        lines(&report)
    }

    #[test]
    fn addresses_and_bits_are_used_once() {
        let found = registers(
            "  over: [i, c, q]\n  style: chip\n  map:\n    a: { address: 0x1f, access: read-write, fields: { f: { bits: [0, 3] }, g: { bits: [3] }, h: { bits: [7, 8] } } }\n    \
             b: { address: 0x1e, access: read, size: 2, table: input }\n    c: { address: 0x1f, access: write, reset: 0x100, from: settings.q, scale: 2 }\n",
        );
        assert_eq!(
            found,
            [
                "error[registers] x: port 'c' is not I2C or SPI",
                "error[unknown-port] x: registers.over names 'q', which is not a port",
                "error[registers] x: some registers are longer than one byte, so 'byte_order' is needed",
                "error[registers] x: a: f and g both use bit 3",
                "error[registers] x: a.h: bits [7, 8] are not inside 8 bits, lowest first",
                "error[registers] x: b: 'table' is only for Modbus",
                "error[registers] x: a and c both use address 0x1f",
                "error[registers] x: c: reset 0x100 does not fit into 8 bits",
                "error[registers] x: c: 'settings.q' does not exist in this definition",
            ]
        );
    }

    #[test]
    fn modbus_tables_are_separate() {
        let found = registers(
            "  over: [m, i]\n  style: modbus\n  map:\n    a: { address: 1, access: read, table: holding }\n    b: { address: 1, access: read, table: input }\n    \
             c: { address: 1, access: read, table: [input, holding] }\n    d: { address: 2, access: read, commands: { go: { value: 0x10000, does: reset } } }\n",
        );
        assert_eq!(
            found,
            [
                "error[registers] x: port 'i' does not speak Modbus",
                "error[registers] x: b and c both use address 0x1",
                "error[registers] x: a and c both use address 0x1",
                "error[registers] x: d: say which table: holding, input, coil or discrete",
                "error[registers] x: d: go 0x10000 does not fit into 16 bits",
                "error[registers] x: d: commands need a register that can be written",
            ]
        );
    }

    #[test]
    fn very_large_registers_are_refused() {
        let one = |size: &str| registers(&format!("  over: [i]\n  style: chip\n  byte_order: big\n  map:\n    a: {{ address: 0, access: read, size: {size} }}\n"));
        assert_eq!(one("4096"), [""; 0]);
        assert_eq!(one("4097"), ["error[too-large] x: registers.a: size 4097 is more than 4096 addresses, and that is the limit for one register"]);
        assert_eq!(one("1000000000000").len(), 1);
        assert_eq!(one(&"9".repeat(38)).len(), 1);
        let many: String = (0..200).map(|n| format!("    r{n}: {{ address: {}, access: read, size: 4096 }}\n", n * 4096)).collect();
        let found = registers(&format!("  over: [i]\n  style: chip\n  byte_order: big\n  map:\n{many}"));
        assert_eq!(found, ["error[too-large] x: registers.r122: up to here the registers and their fields have more than 1000000 addresses and bits"]);
        let fields: String = (0..200).map(|n| format!("f{n}: {{ bits: [0, 32767] }}, ")).collect();
        let found = registers(&format!("  over: [i]\n  style: chip\n  byte_order: big\n  map:\n    a: {{ address: 0, access: read, size: 4096, fields: {{ {fields} }} }}\n"));
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with("error[too-large]"));
    }

    #[test]
    fn the_length_of_a_number() {
        assert!(is_too_long(256, 8));
        assert!(!is_too_long(255, 8));
        assert!(!is_too_long(i128::from(u64::MAX), 64));
        assert!(!is_too_long(i128::MAX, 128));
        assert!(!is_too_long(i128::MAX, i128::MAX));
    }
}
