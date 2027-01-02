//! What several built-in parts do in the same way: read a setting, say what is wrong, and put out only what changed.

use mm_contract::{Advance, CONTRACT, CrashKind, Done, Output, PartError, Refuse, Start, Turn, Value};
use mm_types::{Decimal, LARGEST_WHOLE, Time};
use std::collections::BTreeMap;

pub(crate) type Settings = BTreeMap<String, Value>;

/// The answer to `start`: a sentence about what is wrong becomes a [`Refuse`].
pub(crate) fn started(start: &Start, done: Result<Done, String>) -> Result<Turn, Refuse> {
    if start.contract != CONTRACT {
        return Err(Refuse::new(start.part, format!("this part speaks contract {CONTRACT}, not {}", start.contract)));
    }
    done.map(Turn::Done).map_err(|why| Refuse::new(start.part, why))
}

/// The answer to `advance`: a sentence about what is wrong ends the part.
pub(crate) fn advanced(advance: &Advance, done: Result<Done, String>) -> Turn {
    Turn::Done(done.unwrap_or_else(|why| Done::failed(advance.part, PartError::new(advance.time, CrashKind::Panic, why))))
}

fn setting<'s>(settings: &'s Settings, key: &str) -> Result<&'s Value, String> {
    settings.get(key).ok_or_else(|| format!("the setting {key} is missing"))
}

pub(crate) fn switch(settings: &Settings, key: &str) -> Result<bool, String> {
    match setting(settings, key)? {
        Value::Switch(on) => Ok(*on),
        other => Err(format!("the setting {key} must be true or false, not {other:?}")),
    }
}

pub(crate) fn text<'s>(settings: &'s Settings, key: &str) -> Result<&'s str, String> {
    match setting(settings, key)? {
        Value::Text(text) => Ok(text),
        other => Err(format!("the setting {key} must be a text, not {other:?}")),
    }
}

/// A whole number from 0 on, or a time in nanoseconds.
pub(crate) fn whole(settings: &Settings, key: &str) -> Result<u64, String> {
    match setting(settings, key)? {
        Value::Whole(n) => u64::try_from(n.get()).map_err(|_| format!("the setting {key} must not be below 0, and it is {}", n.get())),
        other => Err(format!("the setting {key} must be a whole number, not {other:?}")),
    }
}

/// An exact number.
pub(crate) fn decimal(settings: &Settings, key: &str) -> Result<Decimal, String> {
    match setting(settings, key)? {
        Value::Decimal(d) => Ok(d.get()),
        Value::Whole(n) => Ok(n.get().into()),
        other => Err(format!("the setting {key} must be an exact number, not {other:?}")),
    }
}

/// A counter as the value of an output.
pub(crate) fn count(n: u64) -> Value {
    // 2^53 is the largest number that travels. No run counts so far
    Value::try_from(n.min(LARGEST_WHOLE) as i64).expect("a number up to 2^53 is allowed")
}

/// What a part put out last, so that it puts out only what changed.
#[derive(Default)]
pub(crate) struct Shown(BTreeMap<String, Value>);

impl Shown {
    pub(crate) fn say(&mut self, done: &mut Done, now: Time, name: &str, value: Value) {
        if self.0.get(name) != Some(&value) {
            self.0.insert(name.into(), value.clone());
            done.outputs.push(Output::new(now, name, value));
        }
    }
}

/// The nearest whole number. Half goes away from zero.
pub(crate) fn nearest(number: Decimal) -> i128 {
    let whole = number.trunc();
    let up = (number - whole).abs() * Decimal::TWO >= Decimal::ONE;
    whole.mantissa() + if up { number.mantissa().signum() } else { 0 }
}

/// `n` divided by `unit`, to the nearest whole number. Half goes away from zero. `unit` is above 0.
pub(crate) fn rounded(n: i128, unit: i128) -> i128 {
    n / unit + if (n % unit).abs() * 2 >= unit { n.signum() } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_goes_away_from_zero() {
        for (text, whole) in [("0", 0), ("0.4999999", 0), ("0.5", 1), ("-0.5", -1), ("2.5", 3), ("-2.5", -3), ("-2.4", -2), ("100", 100), ("7.0", 7)] {
            assert_eq!(nearest(mm_types::ExactDecimal::parse(text).unwrap().get()), whole, "{text}");
        }
        assert_eq!([4, 5, -5, -4, 14, 15].map(|n| rounded(n, 10)), [0, 1, -1, 0, 1, 2]);
        assert_eq!([1, 2, -2].map(|n| rounded(n, 3)), [0, 1, -1]);
    }

    #[test]
    fn a_counter_stops_at_the_largest_number_that_travels() {
        assert_eq!(count(3), Value::from(3));
        assert_eq!(count(u64::MAX), count(1 << 53));
    }
}
