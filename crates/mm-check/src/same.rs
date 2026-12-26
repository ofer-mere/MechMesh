//! Values as keys of a look-up.

use mm_types::{Decimal, Value};
use std::collections::BTreeMap;

/// A value for a look-up. Two are the same exactly if the values are equal, so `1` is the same as `1.0`.
#[derive(Debug, PartialEq, Eq, Hash)]
pub(crate) enum Same {
    Switch(bool),
    Number(Decimal),
    /// A whole number that is too large for a decimal number.
    Large(i128),
    Text(String),
    List(Vec<Same>),
    Map(BTreeMap<String, Same>),
}

impl Same {
    pub(crate) fn of(value: &Value) -> Same {
        match value {
            Value::Bool(b) => Same::Switch(*b),
            Value::Int(n) => value.as_decimal().map_or(Same::Large(*n), |number| Same::Number(plain(number))),
            Value::Dec(number) => Same::Number(plain(*number)),
            Value::Text(text) => Same::Text(text.clone()),
            Value::List(items) => Same::List(items.iter().map(Same::of).collect()),
            Value::Map(map) => Same::Map(map.iter().map(|(key, value)| (key.clone(), Same::of(value))).collect()),
        }
    }
}

/// The number without zeros at its end, and zero without a sign.
fn plain(number: Decimal) -> Decimal {
    if number.is_zero() { Decimal::ZERO } else { number.normalize() }
}

#[cfg(test)]
mod tests {
    use super::Same;
    use crate::testing::data;

    #[test]
    fn two_keys_are_the_same_if_the_values_are_equal() {
        let large = i128::MAX;
        let written = format!(
            "[0, 0.0, -0.0, 1, 1.0, '1', true, false, 2.50, 2.5, 1000, {large}, '{large}', a, [1, 2], [1.0, 2], [2, 1], {{ a: 1, b: 2 }}, {{ b: 2, a: 1.0 }}, {{ a: 1 }}, 0x10, 16]"
        );
        let values = data(&format!("x: {written}")).list("x").to_vec();
        assert_eq!(values.len(), 22);
        for a in &values {
            for b in &values {
                assert_eq!(Same::of(a) == Same::of(b), a == b, "{} and {}", a.show(), b.show());
            }
        }
    }
}
