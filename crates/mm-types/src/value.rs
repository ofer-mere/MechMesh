//! The data that a MechMesh file holds after strict reading.
//!
//! A file is a tree of maps, lists, text, numbers and switches. There is no
//! "nothing" value: the strict reader refuses empty values. Maps keep the order
//! in which the file wrote their keys, because names are identity in MechMesh
//! and the order of findings must not change between runs.

use indexmap::IndexMap;
use rust_decimal::Decimal;
use std::fmt::Write as _;
use std::sync::LazyLock;

/// A map that keeps the order of the file.
pub type Map = IndexMap<String, Value>;

static EMPTY_MAP: LazyLock<Map> = LazyLock::new(Map::new);

/// One value of a file.
#[derive(Clone, Debug)]
pub enum Value {
    /// `true` or `false`.
    Bool(bool),
    /// A whole number, written in decimal or as `0x..`.
    Int(i128),
    /// A decimal number such as `1.50`. It is kept exactly as written; no binary rounding.
    Dec(Decimal),
    /// Text.
    Text(String),
    /// A list.
    List(Vec<Value>),
    /// A map with text keys.
    Map(Map),
}

impl PartialEq for Value {
    /// Equal content. A whole number equals a decimal number of the same size
    /// (`1` equals `1.0`). A switch never equals a number.
    fn eq(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Dec(a), Value::Dec(b)) => a == b,
            (Value::Int(a), Value::Dec(b)) | (Value::Dec(b), Value::Int(a)) => Decimal::try_from_i128_with_scale(*a, 0).map(|a| a == *b).unwrap_or(false),
            (Value::Text(a), Value::Text(b)) => a == b,
            (Value::List(a), Value::List(b)) => a == b,
            (Value::Map(a), Value::Map(b)) => a == b,
            _ => false,
        }
    }
}

impl From<&str> for Value {
    fn from(s: &str) -> Value {
        Value::Text(s.to_string())
    }
}
impl From<String> for Value {
    fn from(s: String) -> Value {
        Value::Text(s)
    }
}
impl From<bool> for Value {
    fn from(b: bool) -> Value {
        Value::Bool(b)
    }
}
impl From<i128> for Value {
    fn from(n: i128) -> Value {
        Value::Int(n)
    }
}
impl From<Map> for Value {
    fn from(m: Map) -> Value {
        Value::Map(m)
    }
}
impl From<Vec<Value>> for Value {
    fn from(l: Vec<Value>) -> Value {
        Value::List(l)
    }
}

impl Value {
    /// An empty map value.
    pub fn new_map() -> Value {
        Value::Map(Map::new())
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Text(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i128> {
        match self {
            Value::Int(n) => Some(*n),
            _ => None,
        }
    }

    /// The number as an exact decimal, for whole and decimal numbers.
    pub fn as_decimal(&self) -> Option<Decimal> {
        match self {
            Value::Int(n) => Decimal::try_from_i128_with_scale(*n, 0).ok(),
            Value::Dec(d) => Some(*d),
            _ => None,
        }
    }

    pub fn as_map(&self) -> Option<&Map> {
        match self {
            Value::Map(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_map_mut(&mut self) -> Option<&mut Map> {
        match self {
            Value::Map(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Value]> {
        match self {
            Value::List(l) => Some(l),
            _ => None,
        }
    }

    pub fn is_number(&self) -> bool {
        matches!(self, Value::Int(_) | Value::Dec(_))
    }

    pub fn is_map(&self) -> bool {
        matches!(self, Value::Map(_))
    }

    /// The entry `key` of a map. Nothing if this is not a map or has no such key.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.as_map().and_then(|m| m.get(key))
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        self.as_map_mut().and_then(|m| m.get_mut(key))
    }

    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// The map at `key`, or an empty map.
    pub fn map(&self, key: &str) -> &Map {
        self.get(key).and_then(Value::as_map).unwrap_or(&EMPTY_MAP)
    }

    /// The list at `key`, or an empty list.
    pub fn list(&self, key: &str) -> &[Value] {
        self.get(key).and_then(Value::as_list).unwrap_or(&[])
    }

    /// The text at `key`.
    pub fn str(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Value::as_str)
    }

    /// The text at `key`, or `""`.
    pub fn text(&self, key: &str) -> &str {
        self.str(key).unwrap_or("")
    }

    /// The switch at `key`; `false` if it is not there.
    pub fn flag(&self, key: &str) -> bool {
        self.get(key).and_then(Value::as_bool).unwrap_or(false)
    }

    /// The texts of a list of texts. Other entries are left out.
    pub fn strings(&self, key: &str) -> Vec<&str> {
        self.list(key).iter().filter_map(Value::as_str).collect()
    }

    /// "Is there anything in it?": `false`, `0`, `""`, an empty list and an empty map are not.
    pub fn truthy(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            Value::Int(n) => *n != 0,
            Value::Dec(d) => !d.is_zero(),
            Value::Text(s) => !s.is_empty(),
            Value::List(l) => !l.is_empty(),
            Value::Map(m) => !m.is_empty(),
        }
    }

    /// The value for a message: text as it is, the rest as [`Value::show_quoted`].
    pub fn show(&self) -> String {
        match self {
            Value::Text(s) => s.clone(),
            _ => self.show_quoted(),
        }
    }

    /// The value for a message, with text in quotes: `['a', 'b']`, `{'k': 1}`, `True`.
    /// (The words `True` and `False` follow the reference checker, so that both give the same messages.)
    pub fn show_quoted(&self) -> String {
        let mut out = String::new();
        self.write_quoted(&mut out);
        out
    }

    fn write_quoted(&self, out: &mut String) {
        match self {
            Value::Bool(b) => out.push_str(if *b { "True" } else { "False" }),
            Value::Int(n) => {
                let _ = write!(out, "{n}");
            }
            Value::Dec(d) => out.push_str(&show_decimal(d)),
            Value::Text(s) => out.push_str(&quote(s)),
            Value::List(l) => {
                out.push('[');
                for (n, v) in l.iter().enumerate() {
                    if n > 0 {
                        out.push_str(", ");
                    }
                    v.write_quoted(out);
                }
                out.push(']');
            }
            Value::Map(m) => {
                out.push('{');
                for (n, (k, v)) in m.iter().enumerate() {
                    if n > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(&quote(k));
                    out.push_str(": ");
                    v.write_quoted(out);
                }
                out.push('}');
            }
        }
    }
}

/// A decimal number for a message: `1.5`, and `100.0` for one hundred, so that it never looks like a whole number.
pub fn show_decimal(d: &Decimal) -> String {
    let n = d.normalize();
    if n.scale() == 0 { format!("{n}.0") } else { n.to_string() }
}

/// Text in quotes for a message: single quotes, or double quotes if the text holds a single quote and no double quote.
pub fn quote(s: &str) -> String {
    let q = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(q);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == q => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(q);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_and_decimal_numbers_compare_by_size() {
        assert_eq!(Value::Int(1), Value::Dec(Decimal::new(10, 1)));
        assert_ne!(Value::Int(1), Value::Dec(Decimal::new(11, 1)));
        assert_ne!(Value::Bool(true), Value::Int(1));
    }

    #[test]
    fn maps_compare_without_order() {
        let a: Map = [("x".to_string(), Value::Int(1)), ("y".to_string(), Value::Int(2))].into_iter().collect();
        let b: Map = [("y".to_string(), Value::Int(2)), ("x".to_string(), Value::Int(1))].into_iter().collect();
        assert_eq!(Value::Map(a), Value::Map(b));
    }

    #[test]
    fn values_in_messages() {
        let v = Value::List(vec!["a".into(), Value::Int(2), Value::Bool(true), Value::Dec(Decimal::new(1500, 3))]);
        assert_eq!(v.show(), "['a', 2, True, 1.5]");
        assert_eq!(Value::from("it's").show_quoted(), "\"it's\"");
        assert_eq!(Value::from("plain").show(), "plain");
        assert_eq!(show_decimal(&Decimal::new(1000, 1)), "100.0");
    }
}
