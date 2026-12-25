//! How numbers, lists and missing values are written in findings.
//!
//! The words of a finding are the same as those of the reference checker, which is
//! written in Python. Python has its own rules for numbers in text. They are here in
//! one place, so that no rule has to think about them.

use mm_types::{Decimal, Value};
use std::fmt::Display;

/// An exact number as a binary fraction, for text and for calculations that are not exact by nature.
pub fn float(number: Decimal) -> f64 {
    // Reading the text again gives the nearest binary fraction, as in the reference.
    number.to_string().parse().unwrap_or(f64::NAN)
}

/// A number with at most six digits that count, like `{:g}` in Python: `3.3`, `115200`, `1e+06`.
pub fn general(number: f64) -> String {
    general_with(number, 6)
}

/// A number with at most `digits` digits that count, like `{:.3g}` in Python.
pub fn general_with(number: f64, digits: u8) -> String {
    if !number.is_finite() {
        return if number.is_nan() {
            "nan"
        } else if number > 0.0 {
            "inf"
        } else {
            "-inf"
        }
        .to_string();
    }
    // Rounding comes first. It can change the exponent: with six digits, 999999.5 becomes 1e+06.
    let last = usize::from(digits.max(1)) - 1;
    let rounded = format!("{number:.last$e}");
    let (written, exponent) = rounded.split_once('e').expect("this format always holds an exponent");
    let exponent: i32 = exponent.parse().expect("the exponent is a whole number");
    let short = |text: &str| if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_string() } else { text.to_string() };
    if (-4..=last as i32).contains(&exponent) {
        let places = usize::try_from(last as i32 - exponent).unwrap_or(0);
        short(&format!("{number:.places$}"))
    } else {
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{}e{sign}{:02}", short(written), exponent.abs())
    }
}

/// A whole number in hexadecimal capitals: `1F`, `-1F`.
pub fn hex_capitals(number: i128) -> String {
    format!("{}{:X}", if number < 0 { "-" } else { "" }, number.unsigned_abs())
}

/// A whole number in hexadecimal with its prefix: `0x1f`, `-0x1f`.
pub fn hex_prefixed(number: i128) -> String {
    format!("{}{:#x}", if number < 0 { "-" } else { "" }, number.unsigned_abs())
}

/// A value for a message. A value that is not there is written `None`, as in the reference.
pub fn show_or_none(value: Option<&Value>) -> String {
    value.map_or_else(|| "None".to_string(), Value::show)
}

/// Values in one line with a word or a comma between them.
pub fn joined(values: &[Value], between: &str) -> String {
    values.iter().map(Value::show).collect::<Vec<_>>().join(between)
}

/// Names in one line with commas between them.
pub fn names<T: Display>(names: impl IntoIterator<Item = T>) -> String {
    names.into_iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", ")
}

/// Names in one line, or the word `none`.
pub fn names_or_none<T: Display>(of: impl IntoIterator<Item = T>) -> String {
    let text = names(of);
    if text.is_empty() { "none".to_string() } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The expected texts were printed by Python 3.12 with `f"{x:g}"`.
    #[test]
    fn numbers_with_six_digits() {
        let cases: [(f64, &str); 17] = [
            (1234565.0, "1.23456e+06"),
            (1234575.0, "1.23458e+06"),
            (100000.5, "100000"),
            (1e6, "1e+06"),
            (999999.5, "1e+06"),
            (0.0001, "0.0001"),
            (0.00001234567, "1.23457e-05"),
            (2.5e-5, "2.5e-05"),
            (3.3, "3.3"),
            (-40.0, "-40"),
            (0.0, "0"),
            (115200.0, "115200"),
            (0.1 + 0.2, "0.3"),
            (57.29577951308232, "57.2958"),
            (1e100, "1e+100"),
            (0.5, "0.5"),
            (f64::INFINITY, "inf"),
        ];
        for (number, text) in cases {
            assert_eq!(general(number), text);
        }
    }

    #[test]
    fn numbers_with_three_digits() {
        for (number, text) in [(1.4583, "1.46"), (1.75, "1.75"), (99.95, "100"), (999.6, "1e+03"), (1200.0, "1.2e+03"), (12.345, "12.3"), (0.5, "0.5"), (1e-7, "1e-07")] {
            assert_eq!(general_with(number, 3), text);
        }
    }

    #[test]
    fn hexadecimal() {
        assert_eq!(hex_capitals(0x0a_f1), "AF1");
        assert_eq!(hex_capitals(-31), "-1F");
        assert_eq!(hex_prefixed(0x68), "0x68");
        assert_eq!(hex_prefixed(0), "0x0");
        assert_eq!(hex_prefixed(i128::from(u64::MAX)), "0xffffffffffffffff");
    }

    #[test]
    fn missing_values_and_lists() {
        assert_eq!(show_or_none(None), "None");
        assert_eq!(show_or_none(Some(&"5V".into())), "5V");
        assert_eq!(joined(&["a".into(), Value::Int(2)], " or "), "a or 2");
    }
}
