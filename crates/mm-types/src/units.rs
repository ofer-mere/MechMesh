//! Quantities and their units.
//!
//! A value with a physical dimension is written as number and unit without a
//! space: `100ms`, `2.4GHz`, `80%`. The unit decides the quantity, and each unit
//! belongs to exactly one quantity. The table itself is data
//! (`format/vocabulary/units.yaml`); this module only knows how to use it.
//!
//! All arithmetic here is exact decimal arithmetic: `0.1A + 0.2A` is `0.3A`. A value that would
//! lose digits is an error, and never rounded.

use crate::value::{Value, show_decimal};
use indexmap::IndexMap;
use rust_decimal::Decimal;
use std::collections::BTreeMap;

/// One quantity, for example `voltage`.
#[derive(Clone, Debug)]
pub struct Quantity {
    /// The unit in which values are compared, for example `V`.
    pub base: String,
    /// The unit that a number without a unit means. Only `data-rate` has one.
    pub bare: Option<String>,
    /// Unit name to the factor that turns it into the base unit.
    pub units: IndexMap<String, Decimal>,
}

/// The table of all quantities.
#[derive(Clone, Debug, Default)]
pub struct Units {
    quantities: IndexMap<String, Quantity>,
    unit_of: BTreeMap<String, (String, Decimal)>,
}

/// A number and the text after it: `("2.4", "GHz")` for `2.4GHz`.
///
/// The number is an optional minus sign, digits, and optionally a point with
/// more digits. The text after it must not be empty and must not start with a digit.
pub fn split_number(text: &str) -> Option<(&str, &str)> {
    if text.contains('\n') {
        return None;
    }
    let bytes = text.as_bytes();
    let mut i = usize::from(bytes.first() == Some(&b'-'));
    let digits_from = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == digits_from {
        return None;
    }
    let whole_end = i;
    if i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == bytes.len() {
            // "1.5" alone: the reference reads the number 1 and the unit ".5", and then refuses the unit
            i = whole_end;
        }
    }
    if i == bytes.len() {
        return None;
    }
    Some((&text[..i], &text[i..]))
}

/// A word with "a" or "an" before it, by its sound: "an angle", "a uart", "an rf-antenna".
pub fn with_article(word: &str) -> String {
    // These words are said letter by letter, and the first letter sounds like a vowel: "ar-ef", "es-pee-eye".
    const LETTERS: [&str; 6] = ["rf", "rs232", "rs422", "rs485", "rc", "spi"];
    let first_word = word.split('-').next().unwrap_or(word);
    let is_vowel = word.starts_with(['a', 'e', 'i', 'o', '8']) || LETTERS.contains(&first_word);
    format!("{} {word}", if is_vowel { "an" } else { "a" })
}

impl Units {
    /// Build the table from the data of `units.yaml` (its `quantities` map).
    pub fn from_value(quantities: &Value) -> Result<Units, String> {
        let mut out = Units::default();
        for (name, q) in quantities.as_map().ok_or("the units table is not a map")? {
            let mut units = IndexMap::new();
            for (unit, factor) in q.map("units") {
                let factor = factor.as_decimal().ok_or_else(|| format!("the factor of unit {unit} is not a number"))?;
                if out.unit_of.insert(unit.clone(), (name.clone(), factor)).is_some() {
                    return Err(format!("unit {unit} belongs to two quantities"));
                }
                units.insert(unit.clone(), factor);
            }
            let quantity = Quantity { base: q.text("base").to_string(), bare: q.str("bare").map(str::to_string), units };
            out.quantities.insert(name.clone(), quantity);
        }
        Ok(out)
    }

    pub fn is_quantity(&self, name: &str) -> bool {
        self.quantities.contains_key(name)
    }

    pub fn quantity(&self, name: &str) -> Option<&Quantity> {
        self.quantities.get(name)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.quantities.keys().map(String::as_str)
    }

    /// The quantity and factor of a unit name.
    pub fn unit(&self, unit: &str) -> Option<(&str, Decimal)> {
        self.unit_of.get(unit).map(|(q, f)| (q.as_str(), *f))
    }

    /// The first unit of a quantity, for examples in messages.
    pub fn first_unit(&self, quantity: &str) -> &str {
        self.quantities.get(quantity).and_then(|q| q.units.keys().next()).map(String::as_str).unwrap_or("")
    }

    /// The value in base units, or a plain message that says what is wrong.
    pub fn parse(&self, value: &Value, quantity: &str) -> Result<Decimal, String> {
        let q = self.quantities.get(quantity).ok_or_else(|| format!("unknown value type '{quantity}'"))?;
        if let Some(number) = value.as_decimal() {
            if q.bare.is_some() {
                return Ok(number);
            }
            let units: Vec<&str> = q.units.keys().map(String::as_str).collect();
            return Err(format!("{} needs a unit ({})", value.show(), units.join(", ")));
        }
        let first = self.first_unit(quantity);
        let not_one = || format!("'{}' is not {} (example: 1{first}). A range is a list: [1{first}, 2{first}]", value.show(), with_article(quantity));
        let text = value.as_str().ok_or_else(not_one)?;
        let (number, unit) = split_number(text).ok_or_else(not_one)?;
        let (of, factor) = self.unit(unit).ok_or_else(|| format!("unknown unit '{unit}' in '{text}'"))?;
        if of != quantity {
            return Err(format!("'{text}' is {}, but {} is needed", with_article(of), with_article(quantity)));
        }
        let number = Decimal::from_str_exact(number).map_err(|_| Inexact::Digits.of(text))?;
        exact_product(number, factor).map_err(|why| why.of(text))
    }

    /// Simulated time is a whole number of nanoseconds.
    pub fn nanoseconds(&self, value: &Value) -> Result<i128, String> {
        let seconds = self.parse(value, "time")?;
        let n = exact_product(seconds, Decimal::from(1_000_000_000u64)).map_err(|why| why.of(&value.show()))?;
        if !n.fract().is_zero() {
            return Err(format!("'{}' is not a whole number of nanoseconds", value.show()));
        }
        n.trunc().to_string().parse::<i128>().map_err(|_| format!("'{}' is too large", value.show()))
    }
}

/// Why a number cannot be kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Inexact {
    /// It has too many digits, so some would be lost.
    Digits,
    /// It is larger than the largest number.
    Size,
}

impl Inexact {
    /// The message for the value that the user wrote.
    fn of(self, text: &str) -> String {
        match self {
            Inexact::Digits => format!("'{text}' has more digits than MechMesh can keep exactly"),
            Inexact::Size => format!("'{text}' is too large"),
        }
    }
}

/// The product with every digit. The multiplication of `rust_decimal` rounds without a word when the digits do not fit.
fn exact_product(a: Decimal, b: Decimal) -> Result<Decimal, Inexact> {
    let (a, b) = (a.normalize(), b.normalize());
    // This product may be rounded. It only says whether the size fits.
    a.checked_mul(b).ok_or(Inexact::Size)?;
    let mut digits = a.mantissa().checked_mul(b.mantissa()).ok_or(Inexact::Digits)?;
    let mut places = a.scale() + b.scale();
    while places > 0 && digits % 10 == 0 {
        digits /= 10;
        places -= 1;
    }
    Decimal::try_from_i128_with_scale(digits, places).map_err(|_| Inexact::Digits)
}

/// A number in base units for a message, without needless zeros: `0.5`, `12`.
pub fn show_number(d: &Decimal) -> String {
    let n = d.normalize();
    if n.scale() == 0 { n.to_string() } else { show_decimal(&n) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::Map;
    use std::str::FromStr;

    fn table() -> Units {
        let mut q = Map::new();
        let mut entry = |name: &str, base: &str, bare: Option<&str>, units: &[(&str, &str)]| {
            let mut m = Map::new();
            m.insert("base".into(), base.into());
            if let Some(b) = bare {
                m.insert("bare".into(), b.into());
            }
            let u: Map = units.iter().map(|(k, f)| (k.to_string(), Value::Dec(Decimal::from_str(f).unwrap()))).collect();
            m.insert("units".into(), Value::Map(u));
            q.insert(name.into(), Value::Map(m));
        };
        entry("time", "s", None, &[("ns", "0.000000001"), ("us", "0.000001"), ("ms", "0.001"), ("s", "1")]);
        entry("current", "A", None, &[("mA", "0.001"), ("A", "1")]);
        entry("data-rate", "bit/s", Some("bit/s"), &[("bit/s", "1"), ("kbit/s", "1000")]);
        Units::from_value(&Value::Map(q)).unwrap()
    }

    #[test]
    fn splits_number_and_unit() {
        assert_eq!(split_number("2.4GHz"), Some(("2.4", "GHz")));
        assert_eq!(split_number("-40degC"), Some(("-40", "degC")));
        assert_eq!(split_number("80%"), Some(("80", "%")));
        assert_eq!(split_number("12"), None);
        assert_eq!(split_number("V"), None);
        assert_eq!(split_number("1.5"), Some(("1", ".5")));
        assert_eq!(split_number("1.V"), Some(("1", ".V")));
    }

    #[test]
    fn articles_follow_the_sound() {
        for word in ["angle", "acceleration", "angular-speed", "i2c", "ethernet", "encoder", "internet", "other", "rf-antenna", "rc-signal", "rs485", "rs232", "spi", "output"] {
            assert_eq!(with_article(word), format!("an {word}"));
        }
        for word in ["uart", "usb-host", "voltage", "can", "satcom-antenna", "service-feed", "100base-tx", "gpio", "speed", "ratio"] {
            assert_eq!(with_article(word), format!("a {word}"));
        }
    }

    #[test]
    fn sums_are_exact() {
        let u = table();
        let a = u.parse(&"100mA".into(), "current").unwrap();
        let b = u.parse(&"200mA".into(), "current").unwrap();
        assert_eq!(a + b, u.parse(&"0.3A".into(), "current").unwrap());
    }

    #[test]
    fn messages() {
        let u = table();
        assert_eq!(u.parse(&Value::Int(5), "current").unwrap_err(), "5 needs a unit (mA, A)");
        assert_eq!(u.parse(&Value::Int(9600), "data-rate").unwrap(), Decimal::from(9600));
        assert_eq!(u.parse(&"5V".into(), "current").unwrap_err(), "unknown unit 'V' in '5V'");
        assert_eq!(u.parse(&"5ms".into(), "current").unwrap_err(), "'5ms' is a time, but a current is needed");
        assert_eq!(u.parse(&"fast".into(), "current").unwrap_err(), "'fast' is not a current (example: 1mA). A range is a list: [1mA, 2mA]");
    }

    /// A decimal keeps at most 28 places. Nothing beyond them may get lost without a word.
    #[test]
    fn nothing_is_rounded() {
        let u = table();
        let parse = |text: &str| u.parse(&text.into(), "time");
        let too_long = |text: &str| Err(format!("'{text}' has more digits than MechMesh can keep exactly"));
        for text in [
            // Too many digits as written.
            "10.00000000000000000000000000000001ms",
            "0.00000000000000000000000000001s",
            // As written it fits, and in seconds it does not.
            "0.00000000000000000001ns",
            "1.00000000000000000000000001ms",
        ] {
            assert_eq!(parse(text), too_long(text), "{text}");
        }
        assert_eq!(parse("0.0000000000000000001ns"), Ok(Decimal::new(1, 28)));
        assert_eq!(parse("1.000000000000000000000000ms"), Ok(Decimal::new(1, 3)));
        assert_eq!(parse("79228162514264337593543950335s"), Ok(Decimal::MAX));
        assert_eq!(u.nanoseconds(&"79228162514264337593543950335s".into()), Err("'79228162514264337593543950335s' is too large".to_string()));
        assert_eq!(u.nanoseconds(&"0.0000000001ns".into()), Err("'0.0000000001ns' is not a whole number of nanoseconds".to_string()));
    }

    #[test]
    fn whole_nanoseconds() {
        let u = table();
        assert_eq!(u.nanoseconds(&"1.5us".into()).unwrap(), 1500);
        assert_eq!(u.nanoseconds(&"2s".into()).unwrap(), 2_000_000_000);
        assert!(u.nanoseconds(&"0.5ns".into()).is_err());
    }
}
