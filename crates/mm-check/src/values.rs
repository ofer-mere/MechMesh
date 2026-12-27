//! Values: how two maps are put together, and whether a value has the right type and size.

use crate::addresses::InterfaceAddress;
use crate::checker::Checker;
use crate::wording::joined;
use mm_types::value::quote;
use mm_types::{Decimal, Map, Value};
use std::cmp::Ordering;

/// A piece of a text that can hold `$(name)`, the place where the value of an assembly setting goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Piece<'t> {
    Plain(&'t str),
    /// `$$(`, which stands for a plain `$(`. Nothing is put in its place.
    Escaped,
    /// The name between `$(` and `)`. Without a `)` it is no name, but plain text.
    Name(&'t str),
}

/// The pieces of a text, in its order.
pub(crate) fn pieces<'t>(text: &'t str) -> Vec<Piece<'t>> {
    let mut out = Vec::new();
    let plain = |text: &'t str| (!text.is_empty()).then_some(Piece::Plain(text));
    let mut rest = text;
    while let Some(start) = rest.find("$(") {
        let (before, after) = (&rest[..start], &rest[start + 2..]);
        if let Some(before) = before.strip_suffix('$') {
            out.extend(plain(before));
            out.push(Piece::Escaped);
            rest = after;
            continue;
        }
        let Some((name, behind)) = after.split_once(')') else {
            out.extend(plain(&rest[..start + 2]));
            rest = after;
            continue;
        };
        out.extend(plain(before));
        out.push(Piece::Name(name));
        rest = behind;
    }
    out.extend(plain(rest));
    out
}

/// Is there a `$(name)` somewhere in this value? `$$(` is a plain `$(`, and no name.
pub(crate) fn holds_name(value: &Value) -> bool {
    match value {
        Value::Text(text) => text.contains("$(") && pieces(text).iter().any(|piece| matches!(piece, Piece::Name(_))),
        Value::List(list) => list.iter().any(holds_name),
        Value::Map(map) => map.values().any(holds_name),
        _ => false,
    }
}

/// The same value with `$(` in the place of each `$$(`.
pub(crate) fn unescaped(value: &Value) -> Value {
    match value {
        Value::Text(text) if text.contains("$$(") => Value::Text(text.replace("$$(", "$(")),
        Value::List(list) => Value::List(list.iter().map(unescaped).collect()),
        Value::Map(map) => Value::Map(map.iter().map(|(key, value)| (key.clone(), unescaped(value))).collect()),
        _ => value.clone(),
    }
}

/// About how many bytes a value takes in memory, to stop before it is copied too often.
pub(crate) fn weight(value: &Value) -> usize {
    /// One value with its place in a list or map, and what the allocator adds.
    const ONE: usize = 128;
    ONE + match value {
        Value::Text(text) => text.len(),
        Value::List(list) => list.iter().map(weight).sum(),
        Value::Map(map) => map_weight(map),
        _ => 0,
    }
}

/// [`weight`] of a map.
pub(crate) fn map_weight(map: &Map) -> usize {
    map.iter().map(|(key, value)| key.len() + weight(value)).sum()
}

/// `extra` laid over `base`. Maps are put together key by key. Everything else is replaced.
/// A key keeps the position that it has in `base`.
pub fn merge(base: &Map, extra: &Map) -> Map {
    let mut out = base.clone();
    for (key, new) in extra {
        let value = match (out.get(key), new) {
            (Some(Value::Map(old)), Value::Map(new)) => Value::Map(merge(old, new)),
            _ => new.clone(),
        };
        out.insert(key.clone(), value);
    }
    out
}

/// [`merge`], and the lists of unknown facts stay right: a new value ends "unknown",
/// and "unknown" cancels an old value.
pub fn overlay(base: &Map, extra: &Map) -> Map {
    let mut out = merge(base, extra);
    let entries = |of: &Map, group: &str| of.get(group).and_then(Value::as_map).cloned().unwrap_or_default();
    let old_ports = entries(base, "ports");
    for (name, new) in &entries(extra, "ports") {
        let (Some(old), Some(port)) = (old_ports.get(name), entry_mut(&mut out, "ports", name)) else {
            continue;
        };
        for key in new.strings("unknown") {
            if !new.has(key) {
                port.shift_remove(key);
            }
        }
        let mut unknown: Vec<Value> = Vec::new();
        for key in old.strings("unknown").into_iter().chain(new.strings("unknown")) {
            let key_value = Value::from(key);
            if !new.has(key) && !unknown.contains(&key_value) {
                unknown.push(key_value);
            }
        }
        port.shift_remove("unknown");
        if !unknown.is_empty() {
            port.insert("unknown".to_string(), Value::List(unknown));
        }
    }
    for (name, new) in &entries(extra, "settings") {
        let Some(setting) = entry_mut(&mut out, "settings", name) else {
            continue;
        };
        if new.flag("unknown") {
            setting.shift_remove("default");
        } else if new.has("default") {
            setting.shift_remove("unknown");
        }
    }
    out
}

/// The map `group.name` inside `of`, to change it.
fn entry_mut<'a>(of: &'a mut Map, group: &str, name: &str) -> Option<&'a mut Map> {
    of.get_mut(group)?.get_mut(name)?.as_map_mut()
}

/// Which of two numbers is larger. Nothing if one of them is not a number.
pub(crate) fn compare(a: &Value, b: &Value) -> Option<Ordering> {
    if let (Value::Int(a), Value::Int(b)) = (a, b) {
        return Some(a.cmp(b));
    }
    match (a.as_decimal(), b.as_decimal()) {
        (Some(a), Some(b)) => Some(a.cmp(&b)),
        // A whole number that is too large for a decimal is also larger than every decimal.
        (None, Some(_)) => a.as_int().map(|n| n.cmp(&0)),
        (Some(_), None) => b.as_int().map(|n| 0.cmp(&n)),
        (None, None) => None,
    }
}

impl Checker {
    /// Check a value against its type and the limits in `spec` (`min`, `max`, `choices`).
    ///
    /// Returns a value that can be compared: a quantity becomes an exact number in its base
    /// unit, and a list of quantities becomes a list of such numbers. All other values come
    /// back unchanged. The error is a plain message for the user.
    pub fn check_value(&self, value: &Value, type_: &str, spec: Option<&Value>) -> Result<Value, String> {
        let read = self.read_value(value, type_, spec)?;
        // What holds for each value of this quantity.
        if let (Value::Dec(number), Some(least)) = (&read, self.least(type_)) {
            if *number < self.units.parse(least, type_)? {
                return Err(format!("{} is below the lowest allowed value {}", value.show(), least.show()));
            }
        }
        if type_ == "time" {
            // Simulated time knows no part of a nanosecond, so a run could not use the value.
            self.units.nanoseconds(value)?;
        }
        Ok(read)
    }

    /// The same without the lowest value of the quantity: a test may ask for a value that cannot be.
    pub(crate) fn read_value(&self, value: &Value, type_: &str, spec: Option<&Value>) -> Result<Value, String> {
        let limit = |name: &str| spec.and_then(|s| s.get(name));
        let shown = || value.show();
        if self.units.is_quantity(type_) {
            let number = self.units.parse(value, type_)?;
            for (name, bad, word) in [("min", Ordering::Less, "below the lowest"), ("max", Ordering::Greater, "above the highest")] {
                if let Some(limit) = limit(name) {
                    if number.cmp(&self.units.parse(limit, type_)?) == bad {
                        return Err(format!("{} is {word} allowed value {}", shown(), limit.show()));
                    }
                }
            }
            return Ok(Value::Dec(number));
        }
        match type_ {
            "whole" | "number" => {
                let whole = type_ == "whole";
                if !(if whole { value.as_int().is_some() } else { value.is_number() }) {
                    return Err(format!("'{}' must be a {}number", shown(), if whole { "whole " } else { "" }));
                }
                for (name, bad, word) in [("min", Ordering::Less, "below the lowest"), ("max", Ordering::Greater, "above the highest")] {
                    let Some(limit_value) = limit(name) else { continue };
                    if !limit_value.is_number() {
                        return Err(format!("{} cannot be compared with '{name}', because '{}' is not a number", shown(), limit_value.show()));
                    }
                    if compare(value, limit_value) == Some(bad) {
                        return Err(match (limit("min"), limit("max")) {
                            (Some(min), Some(max)) => format!("{} is outside {} to {}", shown(), min.show(), max.show()),
                            _ => format!("{} is {word} allowed value {}", shown(), limit_value.show()),
                        });
                    }
                }
            }
            "switch" => {
                if value.as_bool().is_none() {
                    return Err(format!("'{}' must be true or false", shown()));
                }
            }
            "voltages" => {
                let Some([low, high]) = value.as_list() else {
                    return Err(format!("'{}' must be a list of two voltages: the lowest and the highest", shown()));
                };
                let (low, high) = (self.units.parse(low, "voltage")?, self.units.parse(high, "voltage")?);
                if low > high {
                    return Err("the lowest voltage comes first".to_string());
                }
                return Ok(Value::List(vec![Value::Dec(low), Value::Dec(high)]));
            }
            "text" | "file" => {
                if value.as_str().is_none() {
                    return Err(format!("'{}' must be text", shown()));
                }
            }
            "choice" => {
                let choices = spec.map_or(&[][..], |s| s.list("choices"));
                if !choices.contains(value) {
                    return Err(format!("'{}' is not one of {}", shown(), joined(choices, ", ")));
                }
            }
            "position" => {
                let Some(place @ [_, _, _]) = value.as_list() else {
                    return Err("a position is three lengths".to_string());
                };
                let lengths: Result<Vec<Value>, String> = place.iter().map(|v| self.units.parse(v, "length").map(Value::Dec)).collect();
                return lengths.map(Value::List);
            }
            "address" => {
                // Only an address with a point is one of a network. Others are node numbers or bus addresses.
                if let Some(text) = value.as_str() {
                    if text.contains('.') && InterfaceAddress::parse(text).is_none() {
                        return Err(format!("{} does not appear to be an IPv4 or IPv6 interface", quote(text)));
                    }
                }
            }
            _ => return Err(format!("unknown value type '{type_}'")),
        }
        Ok(value.clone())
    }

    /// The value that nothing of this quantity can be below, if there is one.
    pub(crate) fn least(&self, quantity: &str) -> Option<&Value> {
        self.quantities.get(quantity)?.get("least")
    }

    /// A value that `other_values` of the vocabulary describes, in the base unit.
    pub(crate) fn measure(&self, value: &Value, name: &str) -> Result<Decimal, String> {
        let spec = self.vocab.map("other_values").get(name).ok_or_else(|| format!("unknown value '{name}'"))?;
        Ok(self.check_value(value, spec.text("type"), Some(spec))?.as_decimal().unwrap_or_default())
    }

    /// Three lengths, none of them below 0: the size of a body or an obstacle.
    pub(crate) fn check_size(&self, value: &Value) -> Result<(), String> {
        self.check_value(value, "position", None)?;
        value.as_list().unwrap_or_default().iter().try_for_each(|length| self.measure(length, "body-size").map(|_| ()))
    }

    /// What is wrong with the values in `at` and `facing` of a part, a port, a body, a frame or an obstacle.
    pub(crate) fn place_problems(&self, thing: &Value) -> Vec<String> {
        let place = thing.get("at").map(|v| ("at".to_string(), v, "position"));
        let turns = thing.map("facing").iter().map(|(key, v)| (format!("facing.{key}"), v, "angle"));
        place.into_iter().chain(turns).filter_map(|(key, v, type_)| Some(format!("{key}: {}", self.check_value(v, type_, None).err()?))).collect()
    }

    /// Is this the name of a type that a value of a file can have: a quantity, or one of `others`?
    pub(crate) fn is_value_type(&self, type_: Option<&str>, others: &[&str]) -> bool {
        type_.is_some_and(|t| self.units.is_quantity(t) || others.contains(&t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{checker, data};

    fn map(text: &str) -> Map {
        data(text).as_map().expect("a map").clone()
    }

    #[test]
    fn merge_keeps_positions_and_replaces_lists() {
        let out = merge(&map("a: 1\nb: { x: 1, w: [1, 2] }\nc: 3"), &map("b: { w: [9], z: 4 }\na: 5\nd: 6"));
        assert_eq!(Value::Map(out).show(), "{'a': 5, 'b': {'x': 1, 'w': [9], 'z': 4}, 'c': 3, 'd': 6}");
    }

    #[test]
    fn a_new_value_ends_unknown_and_unknown_cancels_a_value() {
        let base = map("ports: { a: { type: uart, unknown: [level, baud], label: x }, b: { level: 5V } }\nsettings: { s: { default: 1 }, t: { unknown: true } }");
        let extra = map("ports: { a: { level: 3.3V, unknown: [label] }, c: { unknown: [level] } }\nsettings: { s: { unknown: true }, t: { default: 2 } }");
        assert_eq!(
            Value::Map(overlay(&base, &extra)).show(),
            "{'ports': {'a': {'type': 'uart', 'level': '3.3V', 'unknown': ['baud', 'label']}, 'b': {'level': '5V'}, 'c': {'unknown': ['level']}}, \
             'settings': {'s': {'unknown': True}, 't': {'default': 2}}}"
        );
    }

    #[test]
    fn values_of_each_type() {
        let c = checker();
        let error = |value: Value, type_: &str, spec: &str| c.check_value(&value, type_, Some(&data(spec))).unwrap_err();
        assert_eq!(c.check_value(&"3300mV".into(), "voltage", None).unwrap(), c.check_value(&"3.3V".into(), "voltage", None).unwrap());
        assert_eq!(error("0.5ns".into(), "time", "min: 0s"), "'0.5ns' is not a whole number of nanoseconds");
        assert_eq!(error("5ms".into(), "time", "min: 10ms"), "5ms is below the lowest allowed value 10ms");
        assert_eq!(error("5s".into(), "time", "max: 10ms"), "5s is above the highest allowed value 10ms");
        assert_eq!(error(Value::Int(300), "whole", "max: 255"), "300 is above the highest allowed value 255");
        assert_eq!(error(Value::Int(0), "number", "{ min: 1, max: 2.5 }"), "0 is outside 1 to 2.5");
        assert_eq!(error(Value::Bool(true), "whole", "{}"), "'True' must be a whole number");
        assert_eq!(error("x".into(), "number", "{}"), "'x' must be a number");
        assert_eq!(error(Value::Int(1), "whole", "min: 5V"), "1 cannot be compared with 'min', because '5V' is not a number");
        assert_eq!(error(Value::Int(1), "switch", "{}"), "'1' must be true or false");
        assert_eq!(error("odd".into(), "choice", "choices: [none, 7]"), "'odd' is not one of none, 7");
        assert_eq!(error(data("[5V, 3V]"), "voltages", "{}"), "the lowest voltage comes first");
        assert_eq!(error(data("[1m, 2m]"), "position", "{}"), "a position is three lengths");
        assert_eq!(error("10.0.0.300".into(), "address", "{}"), "'10.0.0.300' does not appear to be an IPv4 or IPv6 interface");
        assert_eq!(error("x".into(), "colour", "{}"), "unknown value type 'colour'");
        assert_eq!(c.check_value(&"node-7".into(), "address", None).unwrap(), "node-7".into());
    }

    #[test]
    fn a_very_large_whole_number_is_outside() {
        let c = checker();
        assert!(c.check_value(&Value::Int(i128::MAX), "whole", Some(&data("max: 1.5"))).is_err());
        assert!(c.check_value(&Value::Int(i128::MIN), "whole", Some(&data("max: 1.5"))).is_ok());
    }
}
