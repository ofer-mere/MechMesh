use mm_types::ExactDecimal;
use mm_types::time::{LARGEST_WHOLE, is_number_text};
use serde::{Deserialize, Serialize};
use std::fmt;

/// A value of a setting or an output.
///
/// A quantity of the project file becomes a plain number: a time in whole nanoseconds, a share as a fraction from 0 to
/// 1, all others in the base unit of `format/vocabulary/units.yaml`.
///
/// Only [`Whole`] is a number in JSON. The other two travel as text in quotes, so that no JSON library rounds them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Value {
    /// Whole numbers, and times in nanoseconds.
    Whole(Whole),
    /// The exact decimal of the project file: rates, shares and other settings.
    Decimal(ExactDecimal),
    /// A floating number that a part computed.
    Number(Number),
    Text(String),
    Switch(bool),
}

/// A whole number from -2^53 to 2^53, the numbers that every JSON library reads exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "i64", into = "i64")]
pub struct Whole(i64);

/// A whole number beyond 2^53.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadWhole(i64);

impl fmt::Display for BadWhole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the whole number {} is beyond {LARGEST_WHOLE}, and not every program can read it exactly", self.0)
    }
}
impl std::error::Error for BadWhole {}

impl Whole {
    pub fn get(self) -> i64 {
        self.0
    }
}
impl TryFrom<i64> for Whole {
    type Error = BadWhole;
    fn try_from(n: i64) -> Result<Whole, BadWhole> {
        if n.unsigned_abs() <= LARGEST_WHOLE { Ok(Whole(n)) } else { Err(BadWhole(n)) }
    }
}
impl From<Whole> for i64 {
    fn from(n: Whole) -> i64 {
        n.0
    }
}

/// A finite 64-bit floating number. Two are equal when all their bits are equal, so `-0.0` is not `0.0`.
///
/// It is written as the shortest text that reads back to the same number, as Rust's `{:?}` gives it: `1e-7`, `1e22`, `1.0`.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Number(f64);

/// Not a finite number, or not in the one form that messages allow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadNumber(String);

impl fmt::Display for BadNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} is not a finite number like -0.5 or 1e-7", self.0)
    }
}
impl std::error::Error for BadNumber {}

impl Number {
    pub fn get(self) -> f64 {
        self.0
    }
}
impl PartialEq for Number {
    fn eq(&self, other: &Number) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}
impl Eq for Number {}
impl TryFrom<f64> for Number {
    type Error = BadNumber;
    fn try_from(n: f64) -> Result<Number, BadNumber> {
        if n.is_finite() { Ok(Number(n)) } else { Err(BadNumber(n.to_string())) }
    }
}
impl TryFrom<String> for Number {
    type Error = BadNumber;
    fn try_from(text: String) -> Result<Number, BadNumber> {
        // The form first: Rust's own reader also takes "+1", ".5" and "inf".
        match text.parse::<f64>() {
            Ok(n) if is_number_text(&text) && n.is_finite() => Ok(Number(n)),
            _ => Err(BadNumber(text)),
        }
    }
}
impl From<Number> for String {
    fn from(n: Number) -> String {
        n.to_string()
    }
}
impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

impl From<ExactDecimal> for Value {
    fn from(d: ExactDecimal) -> Value {
        Value::Decimal(d)
    }
}
impl From<bool> for Value {
    fn from(b: bool) -> Value {
        Value::Switch(b)
    }
}
impl From<&str> for Value {
    fn from(t: &str) -> Value {
        Value::Text(t.into())
    }
}
impl From<String> for Value {
    fn from(t: String) -> Value {
        Value::Text(t)
    }
}
impl From<u32> for Value {
    fn from(n: u32) -> Value {
        Value::Whole(Whole(n.into()))
    }
}
impl TryFrom<i64> for Value {
    type Error = BadWhole;
    fn try_from(n: i64) -> Result<Value, BadWhole> {
        Whole::try_from(n).map(Value::Whole)
    }
}
impl TryFrom<f64> for Value {
    type Error = BadNumber;
    fn try_from(n: f64) -> Result<Value, BadNumber> {
        Number::try_from(n).map(Value::Number)
    }
}
