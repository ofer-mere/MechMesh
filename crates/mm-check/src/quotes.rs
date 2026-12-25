//! Does a value follow from a quote? The comparison of the values of a definition with
//! the words of the documents that they come from.
//!
//! This comparison is generous on purpose: "115,200" counts for `115200`, and "0AH" for 10.
//! It uses binary numbers with a small tolerance, exactly like the reference checker, so
//! that both judge alike. Values that must *fit* each other are compared exactly, in
//! `values.rs`.

use crate::checker::Checker;
use crate::wording::{general, hex_capitals, show_or_none};
use mm_types::units::split_number;
use mm_types::{Units, Value};
use regex::Regex;
use std::sync::LazyLock;

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("the pattern is right")
}

/// A run of letters, digits and `_`, in the sense of `\w` in Python. The `\w` of the `regex` crate
/// has other characters in it: `²` is missing there, and accents that stand alone are too many.
static WORD: LazyLock<Regex> = LazyLock::new(|| pattern(r"[\p{L}\p{N}_]+"));
/// What separates words: every kind of space, and characters that cannot be printed.
static SEPARATOR: LazyLock<Regex> = LazyLock::new(|| pattern(r"[\p{C}\p{Z}]+"));
static HEX_WITH_PREFIX: LazyLock<Regex> = LazyLock::new(|| pattern(r"0x([0-9A-Fa-f]+)"));
static DECIMAL: LazyLock<Regex> = LazyLock::new(|| pattern(r"[0-9]+(?:\.[0-9]+)?"));
static LETTERS: LazyLock<Regex> = LazyLock::new(|| pattern(r"[a-z]+"));
static TOLERANCE: LazyLock<Regex> = LazyLock::new(|| pattern(r"([0-9]+(?:\.[0-9]+)?)[^0-9±]*±\s*([0-9]+(?:\.[0-9]+)?)\s*(%?)"));

const NUMBER_WORDS: [&str; 13] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];

/// A number of a value. Whole numbers stay exact, because register values can be longer
/// than the 53 bits that a binary fraction keeps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Number {
    Whole(i128),
    Fraction(f64),
}

impl Number {
    /// The nearest binary number.
    pub fn value(self) -> f64 {
        match self {
            // This rounds to the nearest binary number, as Python does.
            Number::Whole(n) => n as f64,
            Number::Fraction(x) => x,
        }
    }

    pub fn is_zero(self) -> bool {
        self.value() == 0.0
    }

    /// The whole part.
    fn whole(self) -> i128 {
        match self {
            Number::Whole(n) => n,
            Number::Fraction(x) => x as i128,
        }
    }

    /// Is this number exactly `other`? `2.0` is 2, and `2.5` is not.
    fn is_whole(self, other: i128) -> bool {
        self.whole() == other && (matches!(self, Number::Whole(_)) || self.value().fract() == 0.0)
    }

    /// The number for a message.
    fn show(self) -> String {
        general(self.value())
    }
}

/// How bad it is that a value does not follow from its quote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doubt {
    /// The quote does not support the value.
    Wrong(String),
    /// The quote does not show the value, so a person must judge.
    Weak(String),
}

/// The numbers inside a value, for the comparison with a quote. Text counts if it is a number with a known unit.
pub fn numbers_in(units: &Units, value: &Value) -> Vec<Number> {
    match value {
        Value::List(values) => values.iter().flat_map(|v| numbers_in(units, v)).collect(),
        Value::Int(n) => vec![Number::Whole(*n)],
        // Through the text, because that gives the nearest binary number.
        Value::Dec(d) => d.to_string().parse().map(Number::Fraction).into_iter().collect(),
        Value::Text(text) => match split_number(text) {
            Some((number, unit)) if units.unit(unit).is_some() => number.parse().map(Number::Fraction).into_iter().collect(),
            _ => Vec::new(),
        },
        Value::Bool(_) | Value::Map(_) => Vec::new(),
    }
}

/// [`numbers_in`] for a value that may not be there.
pub(crate) fn numbers_of_optional(units: &Units, value: Option<&Value>) -> Vec<Number> {
    value.map(|v| numbers_in(units, v)).unwrap_or_default()
}

/// A hexadecimal number of any length as a binary number.
fn hex_to_float(digits: &str) -> f64 {
    let digits = digits.trim_start_matches('0');
    if digits.is_empty() {
        return 0.0;
    }
    // 31 digits are more than a binary number keeps. Of the rest only two things matter: how long it is, and whether it is zero.
    let (first, rest) = digits.split_at(digits.len().min(31));
    let first = u128::from_str_radix(first, 16).unwrap_or(0);
    let rounding = u128::from(rest.bytes().any(|b| b != b'0'));
    let length = i32::try_from(rest.len()).unwrap_or(i32::MAX);
    (first | rounding) as f64 * 16f64.powi(length)
}

/// The text with each comma between two digits handled by `change`. It gets the text after the comma
/// and says what to write in its place, or nothing to keep the comma.
fn change_commas(text: &str, change: impl Fn(&[u8]) -> Option<&'static str>) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut kept = 0;
    for (at, _) in text.match_indices(',') {
        let after_digit = at > 0 && bytes[at - 1].is_ascii_digit();
        if let Some(new) = after_digit.then(|| change(&bytes[at + 1..])).flatten() {
            out.push_str(&text[kept..at]);
            out.push_str(new);
            kept = at + 1;
        }
    }
    out.push_str(&text[kept..]);
    out
}

/// Every number that a text can mean: `115,200` and `0,5` and `0x68` and `0AH` and "four".
pub fn numbers_of(quote: &str) -> Vec<f64> {
    let digits_at_start = |text: &[u8]| text.iter().take_while(|b| b.is_ascii_digit()).count();
    let mut found: Vec<f64> = HEX_WITH_PREFIX.captures_iter(quote).map(|m| hex_to_float(&m[1])).collect();
    found.extend(WORD.find_iter(quote).filter_map(|word| {
        let digits = word.as_str().strip_suffix(['H', 'h'])?;
        let is_hex = digits.starts_with(|c: char| c.is_ascii_digit()) && digits.bytes().all(|b| b.is_ascii_hexdigit());
        is_hex.then(|| hex_to_float(digits))
    }));
    // A comma can separate thousands or stand for the decimal point. Nobody can tell, so both count.
    let without_thousands = change_commas(quote, |after| (digits_at_start(after) == 3).then_some(""));
    let with_points = change_commas(quote, |after| (digits_at_start(after) > 0).then_some("."));
    for text in [quote, &without_thousands, &with_points] {
        found.extend(DECIMAL.find_iter(text).filter_map(|m| m.as_str().parse::<f64>().ok()));
    }
    let lower = quote.to_lowercase();
    found.extend(LETTERS.find_iter(&lower).filter_map(|m| NUMBER_WORDS.iter().position(|w| *w == m.as_str())).map(|n| n as f64));
    found
}

/// Is this number in the quote? `115,200` counts for 115200, `0x68` for 104 and `1` (Mbit/s) for 1000000.
pub fn quote_holds(number: Number, quote: &str) -> bool {
    const THOUSANDS: [f64; 7] = [1e-9, 1e-6, 1e-3, 1.0, 1e3, 1e6, 1e9];
    let size = number.value().abs();
    numbers_of(quote).iter().any(|f| THOUSANDS.iter().any(|t| (size - f * t).abs() <= 1e-9 * size))
}

/// Is this number one end of "24 V ±10 %" or "24 V ±2 V"?
pub fn with_tolerance(number: Number, quote: &str) -> bool {
    let number = number.value();
    TOLERANCE.captures_iter(quote).any(|m| {
        let (Ok(nominal), Ok(width)) = (m[1].parse::<f64>(), m[2].parse::<f64>()) else {
            return false;
        };
        let off = if m[3].is_empty() { width } else { nominal * width / 100.0 };
        [nominal - off, nominal + off].iter().any(|end| (number - end).abs() <= 1e-9 * number.abs().max(1.0))
    })
}

/// The numbers that a quote writes in hexadecimal digits without a prefix. The words "a" and "be" are not numbers.
/// Numbers that are too long for any value of a file are left out.
fn hex_numbers(quote: &str) -> Vec<i128> {
    WORD.find_iter(quote)
        .map(|word| word.as_str())
        .filter(|word| {
            let with_digit = word.bytes().all(|b| b.is_ascii_hexdigit()) && word.bytes().any(|b| b.is_ascii_digit());
            with_digit || word.len() >= 2 && word.bytes().all(|b| matches!(b, b'A'..=b'F'))
        })
        .filter_map(|word| i128::from_str_radix(word, 16).ok())
        .collect()
}

/// Only small letters and digits, so that "RS-485" and "rs485" are the same word.
fn plain(text: &str) -> String {
    text.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect()
}

/// One space between words and no control characters, which some PDF tools leave in the text.
pub fn plain_text(text: &str) -> String {
    SEPARATOR.split(text).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

/// The last part of a path: `level` in `ports.a.level`.
pub(crate) fn last_part(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// Is the value at this path a name that a quote should hold word for word?
pub(crate) fn is_name(path: &str) -> bool {
    matches!(last_part(path), "protocol" | "protocols" | "parity" | "flow_control")
}

/// The values of a list, or the one value.
fn each(value: Option<&Value>) -> &[Value] {
    match value {
        Some(Value::List(values)) => values,
        Some(value) => std::slice::from_ref(value),
        None => &[],
    }
}

impl Checker {
    /// Is this value a number of the quote in another unit? The last written digit may be rounded, by at most 1 %.
    /// `unit` is the unit that the quote uses, if the evidence entry says it. Otherwise every unit of the quantity counts.
    fn by_unit(&self, value: &Value, unit: Option<&str>, quote: &str) -> bool {
        let factor = |d: mm_types::Decimal| d.to_string().parse::<f64>().unwrap_or(f64::NAN);
        let (quantity, own, written) = match value {
            Value::Text(text) => match split_number(text).and_then(|(number, unit)| Some((number, self.units.unit(unit)?))) {
                Some((number, (quantity, own))) => (quantity, factor(own), number.to_string()),
                None => return false,
            },
            Value::Int(_) | Value::Dec(_) => ("data-rate", 1.0, value.show()),
            _ => return false,
        };
        let factors: Vec<f64> = match unit {
            Some(unit) => match split_number(unit).and_then(|(number, unit)| Some((number, self.units.unit(unit)?))) {
                Some((number, (of, size))) if of == quantity => vec![number.parse().unwrap_or(f64::NAN) * factor(size)],
                _ => return false,
            },
            None => self.units.quantity(quantity).map(|q| q.units.values().map(|f| factor(*f)).collect()).unwrap_or_default(),
        };
        let number: f64 = written.parse().unwrap_or(f64::NAN);
        let places = written.split_once('.').map_or(0, |(_, places)| places.len());
        let last_digit = 0.5 * format!("1e-{places}").parse::<f64>().unwrap_or(0.0);
        let allowed = last_digit.min(0.01 * number.abs()) + 1e-9 * number.abs();
        numbers_of(quote).iter().any(|f| factors.iter().any(|g| (f * g / own - number).abs() <= allowed))
    }

    /// Names in a value that the quote does not hold: a protocol, a parity, a kind of flow control.
    pub(crate) fn missing_words(&self, path: &str, value: Option<&Value>, quote: &str) -> Vec<String> {
        if !is_name(path) {
            return Vec::new();
        }
        let text = plain(quote);
        let in_quote = |word: &str| text.contains(&plain(word));
        let is_missing = |word: &String| match last_part(path) {
            "protocol" | "protocols" => {
                let others = self.protocols.get(word).map(|p| p.strings("also_called")).unwrap_or_default();
                !in_quote(word) && !others.into_iter().any(in_quote)
            }
            _ => !match word.as_str() {
                "none" => ["none", "noparity", "8n1", "n81", "8n2"].into_iter().any(in_quote),
                "even" => ["even", "8e1"].into_iter().any(in_quote),
                "odd" => ["odd", "8o1"].into_iter().any(in_quote),
                word => in_quote(word),
            },
        };
        let words = if value.is_none() { vec![show_or_none(None)] } else { each(value).iter().map(Value::show).collect() };
        words.into_iter().filter(is_missing).collect()
    }

    /// Does the value at `path` follow from the quote, in the way that the evidence entry says? Nothing if it does.
    pub(crate) fn judge(&self, path: &str, value: Option<&Value>, entry: &Value, quote: &str) -> Option<Doubt> {
        let channels = value.filter(|v| path.ends_with(".channels") && v.has("first") && v.has("step"));
        let channels = channels.map(|c| {
            let first_channel = c.get("first_channel").cloned().unwrap_or(Value::Int(0));
            Value::List(c.get("first").into_iter().chain(c.get("step")).cloned().chain([first_channel]).collect())
        });
        let value = channels.as_ref().or(value);
        let numbers = numbers_of_optional(&self.units, value);
        let missing: Vec<Number> = numbers.iter().copied().filter(|n| !quote_holds(*n, quote)).collect();
        if entry.str("how").unwrap_or("quote") == "quote" {
            if let Some(first) = missing.first() {
                return Some(Doubt::Wrong(format!("the quote does not hold {}. If it follows from the quote, write 'how: derived', 'by' and 'why'", first.show())));
            }
            return self.missing_words(path, value, quote).first().map(|word| Doubt::Weak(format!("the quote does not hold the word {word}")));
        }
        match entry.str("by") {
            Some("unit") => {
                let unit = entry.str("unit");
                let mut values = each(value).iter().filter(|v| !numbers_in(&self.units, v).is_empty()).peekable();
                let none = values.peek().is_none();
                let bad = values.find(|v| !self.by_unit(v, unit, quote));
                (none || bad.is_some()).then(|| {
                    let with = unit.map(|u| format!(" with a unit of {u}")).unwrap_or_default();
                    Doubt::Wrong(format!("by unit: no number in the quote gives {}{with}", show_or_none(bad.or(value))))
                })
            }
            Some("range") => {
                let bad = missing.iter().find(|n| !with_tolerance(**n, quote));
                (numbers.is_empty() || bad.is_some()).then(|| {
                    let shown = bad.map_or_else(|| show_or_none(value), |n| n.show());
                    Doubt::Wrong(format!("by range: {shown} is not an end of a range in the quote (two numbers, or a number with ±)"))
                })
            }
            Some("hex") => {
                let written = hex_numbers(quote);
                let bad = numbers.iter().find(|n| !written.iter().any(|w| n.is_whole(*w)));
                (numbers.is_empty() || bad.is_some()).then(|| {
                    let shown = bad.map_or_else(|| "any number of it".to_string(), |n| hex_capitals(n.whole()));
                    Doubt::Wrong(format!("by hex: the quote does not hold {shown} as a hexadecimal number"))
                })
            }
            Some("list") => (numbers.is_empty() || !missing.is_empty()).then(|| {
                let shown = missing.first().map_or_else(|| "any number of it".to_string(), |n| n.show());
                Doubt::Wrong(format!("by list: the quotes do not hold {shown}. Give more lines with 'also'"))
            }),
            _ => {
                if let Some(first) = missing.first() {
                    return Some(Doubt::Weak(format!("{} is not in the quote, and no rule ('by') says how it follows", first.show())));
                }
                let is_comparable_name = is_name(path) && matches!(value, Some(Value::List(_) | Value::Text(_)));
                let supported = !numbers.is_empty() || is_comparable_name && self.missing_words(path, value, quote).is_empty();
                (!supported).then(|| Doubt::Weak("nothing in it can be compared, so only the sentence in 'why' supports it".to_string()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{checker, data};

    /// The expected lists were printed by `numbers_of` of the reference checker.
    #[test]
    fn every_number_that_a_text_can_mean() {
        let cases: [(&str, &[f64]); 11] = [
            ("115,200 baud", &[115.0, 200.0, 115200.0, 115.2]),
            ("0,5 A", &[0.0, 5.0, 0.0, 5.0, 0.5]),
            ("1,234,567", &[1.0, 234.0, 567.0, 1234567.0, 1.234, 567.0]),
            ("1,2345", &[1.0, 2345.0, 1.0, 2345.0, 1.2345]),
            ("a,123 1, 234", &[123.0, 1.0, 234.0, 123.0, 1.0, 234.0, 123.0, 1.0, 234.0]),
            ("0x68", &[104.0, 0.0, 68.0, 0.0, 68.0, 0.0, 68.0]),
            ("0AH", &[10.0, 0.0, 0.0, 0.0]),
            ("x0AH 1Fh, FFh 2H² 3h_", &[31.0, 0.0, 1.0, 2.0, 3.0, 0.0, 1.0, 2.0, 3.0, 0.0, 1.0, 2.0, 3.0]),
            ("Four wires, someone", &[4.0]),
            ("v2.4.1", &[2.4, 1.0, 2.4, 1.0, 2.4, 1.0]),
            ("no number", &[]),
        ];
        for (text, numbers) in cases {
            assert_eq!(numbers_of(text), numbers, "{text}");
        }
    }

    #[test]
    fn long_hexadecimal_numbers() {
        assert_eq!(hex_to_float("000"), 0.0);
        assert_eq!(hex_to_float("ffffffffffffffff"), u64::MAX as f64);
        assert_eq!(hex_to_float(&format!("1{}", "0".repeat(40))), 16f64.powi(40));
        assert_eq!(hex_to_float(&"f".repeat(400)), f64::INFINITY);
    }

    #[test]
    fn a_quote_holds_a_number() {
        assert!(quote_holds(Number::Whole(115200), "up to 115,200 bps"));
        assert!(quote_holds(Number::Whole(1_000_000), "1 Mbit/s"));
        assert!(quote_holds(Number::Fraction(-40.0), "from 40 below zero"));
        assert!(!quote_holds(Number::Fraction(3.3), "33 V"));
        assert!(!quote_holds(Number::Whole(4), "14 pins"));
    }

    #[test]
    fn a_number_with_a_tolerance() {
        assert!(with_tolerance(Number::Fraction(21.6), "24 V ±10 %"));
        assert!(with_tolerance(Number::Fraction(26.0), "24 V ± 2 V"));
        assert!(!with_tolerance(Number::Fraction(24.0), "24 V ±10 %"));
    }

    /// U+00AD is a soft hyphen, U+200B a space without width, U+FEFF a byte order mark.
    #[test]
    fn text_without_layout() {
        assert_eq!(plain_text("  a\u{a0}b\t\tc\u{ad}d\u{200b}e\u{2028}f\u{1c}g\u{feff} \u{7}h ± é² "), "a b c d e f g h ± é²");
    }

    #[test]
    fn hexadecimal_words() {
        assert_eq!(hex_numbers("be a 0A FF ff 1f A 12 x12 0x10 C²"), [10, 255, 31, 18]);
        let c = checker();
        let entry = data("{ how: derived, by: hex }");
        let largest = Value::Int(i128::from(u64::MAX));
        assert_eq!(c.judge("registers.a", Some(&largest), &entry, "reset FFFFFFFFFFFFFFFF"), None);
        let wrong = c.judge("registers.a", Some(&largest), &entry, "reset FFFFFFFFFFFFFFFE").unwrap();
        assert_eq!(wrong, Doubt::Wrong("by hex: the quote does not hold FFFFFFFFFFFFFFFF as a hexadecimal number".to_string()));
    }

    #[test]
    fn a_value_in_another_unit() {
        let c = checker();
        assert!(c.by_unit(&"0.5m".into(), None, "50 cm long"));
        assert!(c.by_unit(&"0.33m".into(), Some("1cm"), "33.2"));
        assert!(!c.by_unit(&"0.33m".into(), Some("1V"), "33"));
        assert!(!c.by_unit(&"0.33m".into(), None, "35 cm"));
        assert!(c.by_unit(&Value::Int(1_000_000), Some("1Mbit/s"), "1"));
    }

    #[test]
    fn names_in_a_quote() {
        let c = checker();
        let missing = |path: &str, value: &str, quote: &str| c.missing_words(path, Some(&data(value)), quote);
        assert!(missing("ports.a.protocols", "[nmea, mavlink]", "NMEA-0183 and MAVLink2").is_empty());
        assert_eq!(missing("ports.a.protocols", "[nmea, ubx]", "NMEA-0183"), ["ubx"]);
        assert!(missing("ports.a.parity", "\"none\"", "115200 8N1").is_empty());
        assert_eq!(missing("ports.a.parity", "even", "8N1"), ["even"]);
        assert!(missing("ports.a.label", "even", "8N1").is_empty());
        assert_eq!(c.missing_words("settings.protocol", None, "x"), ["None"]);
    }
}
