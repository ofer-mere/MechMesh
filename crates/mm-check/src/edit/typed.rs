//! From the text that a person typed to a value of the file.
//!
//! A value of the wrong kind is no reason to refuse: it is written as text, and the checker says what is wrong with it.

use crate::checker::Checker;
use crate::offer::Field;
use mm_format::load;
use mm_types::{Map, Value};

/// A number or a switch, if the text is one. Everything else is text.
fn scalar(typed: &str) -> Value {
    let typed = typed.trim();
    let is_plain = typed.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'));
    let read = is_plain.then(|| load(&format!("v: {typed}\n")).ok()).flatten().and_then(|(data, _)| data.get("v").cloned());
    read.filter(|value| matches!(value, Value::Bool(_) | Value::Int(_) | Value::Dec(_))).unwrap_or_else(|| Value::from(typed))
}

fn list(typed: &str) -> Value {
    let typed = typed.trim();
    let inside = typed.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')).unwrap_or(typed);
    Value::List(inside.split(',').map(scalar).collect())
}

fn mover(typed: &str) -> Value {
    let typed = typed.trim();
    if ["fixed", "free"].contains(&typed) || typed.contains("$(") { Value::from(typed) } else { Value::Map(Map::from_iter([("by".to_string(), Value::from(typed))])) }
}

/// Read the text with the kind of its field.
pub(super) fn read(typed: &str, field: &Field) -> Value {
    match field.kind.as_str() {
        "mover" => mover(typed),
        // A text with `$(index)` in it is worked out for each copy.
        _ if typed.contains("$(") => Value::from(typed.trim()),
        "text" | "file" => Value::from(typed),
        "body" => Value::from(typed.trim()),
        "position" | "voltages" => list(typed),
        _ => scalar(typed),
    }
}

/// The sentence of the checker about a value that cannot stand in this field. Nothing if it has none.
pub(super) fn what_is_wrong(checker: &Checker, value: &Value, field: &Field) -> Option<String> {
    let kind = match field.kind.as_str() {
        // The field knows only the unit. It says which quantity is meant, if no other one has it.
        "quantity" => {
            let has_it = |(_, facts): &(&String, &Value)| facts.get("base").map(Value::show) == field.unit;
            let mut all = checker.quantities.as_map()?.iter().filter(has_it).map(|(name, _)| name.as_str());
            all.next().filter(|_| all.next().is_none())?
        }
        "choice" if !field.choices.is_empty() => return Some(format!("'{}' is not one of {}", value.show(), field.choices.join(", "))),
        kind @ ("whole" | "number" | "switch" | "position" | "voltages" | "address") => kind,
        _ => return None,
    };
    checker.check_value(value, kind, None).err()
}

/// All that this text can be, for a key that has no field. The first one that the schema takes is meant.
pub(super) fn readings(typed: &str) -> Vec<Value> {
    let mut out = vec![scalar(typed), Value::from(typed)];
    if typed.contains(',') {
        out.push(list(typed));
    }
    out.push(mover(typed));
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_becomes_a_value() {
        for (typed, wanted) in [
            ("115200", Value::Int(115_200)),
            (" 115200 ", Value::Int(115_200)),
            ("true", Value::Bool(true)),
            ("5V", Value::from("5V")),
            ("-0.5m", Value::from("-0.5m")),
            ("10.0.0.5/24", Value::from("10.0.0.5/24")),
            ("yes", Value::from("yes")),
            ("010", Value::from("010")),
            ("1e3", Value::from("1e3")),
            ("5 # no comment", Value::from("5 # no comment")),
            ("5\nx: 1", Value::from("5\nx: 1")),
            ("", Value::from("")),
        ] {
            assert_eq!(scalar(typed), wanted, "{typed:?}");
        }
        assert!(matches!(scalar("2.50"), Value::Dec(_)));
        let position = Value::List(["0.2m", "0m", "0.35m"].map(Value::from).to_vec());
        assert_eq!(list("0.2m, 0m, 0.35m"), position);
        assert_eq!(list("[0.2m,0m,0.35m]"), position);
        assert_eq!(mover("fixed"), Value::from("fixed"));
        assert_eq!(mover("physics").get("by"), Some(&Value::from("physics")));
    }
}
