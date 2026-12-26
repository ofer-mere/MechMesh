//! The units that makers write in their documents, for the comparison of a value with a quote.
//!
//! A maker writes "5 VDC", "500 kbps" or "800 µA". Values in our files use only the names in
//! `quantities` of `units.yaml`; the other spellings count in quotes and nowhere else.

use mm_types::Value;
use std::collections::HashMap;

/// A unit in a quote.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WrittenUnit {
    pub quantity: String,
    /// It turns a number with this unit into the base unit of the quantity.
    pub factor: f64,
}

/// Every known spelling of a unit.
pub(crate) struct WrittenUnits {
    known: HashMap<String, WrittenUnit>,
    /// The bytes of the longest spelling.
    longest: usize,
}

impl WrittenUnits {
    /// The table from the data of `units.yaml`.
    pub(crate) fn from_value(file: &Value) -> Result<WrittenUnits, String> {
        // Through the text, because that gives the nearest binary number.
        let factor = |value: &Value| value.show().parse::<f64>().map_err(|_| format!("{} is not a factor", value.show()));
        let mut known = HashMap::new();
        for (name, quantity) in file.map("quantities") {
            for (unit, size) in quantity.map("units") {
                known.insert(unit.clone(), WrittenUnit { quantity: name.clone(), factor: factor(size)? });
            }
        }
        for (spelling, unit) in file.map("also_written") {
            let unit = unit.as_str().and_then(|u| known.get(u)).cloned().ok_or_else(|| format!("'{spelling}' stands for a unit that does not exist"))?;
            if known.insert(spelling.clone(), unit).is_some() {
                return Err(format!("the unit '{spelling}' is written twice"));
            }
        }
        // A name that is written in the tables wins over a name that is built here: "min" is a minute.
        let mut built = HashMap::new();
        for (name, rule) in file.map("take_prefix") {
            let without = rule.strings("without");
            for symbol in rule.strings("symbols") {
                let unit = known.get(symbol).filter(|u| u.quantity == *name).ok_or_else(|| format!("'{symbol}' is no unit of {name}"))?;
                for (prefix, size) in file.map("prefixes").iter().filter(|(p, _)| !without.contains(&p.as_str())) {
                    let spelling = format!("{prefix}{symbol}");
                    if !known.contains_key(&spelling) {
                        built.insert(spelling, WrittenUnit { quantity: name.clone(), factor: unit.factor * factor(size)? });
                    }
                }
            }
        }
        known.extend(built);
        let longest = known.keys().map(String::len).max().unwrap_or(0);
        Ok(WrittenUnits { known, longest })
    }

    /// The unit at the start of this text, which is the text directly behind a number. Its spelling comes with the
    /// space before it. "V" is the unit in "5 V.", "5V-tolerant" and "5 V/port", and not in "5 V/us", "5 V2" or "5 Vrms".
    pub(crate) fn at_start<'a>(&self, text: &'a str) -> Option<(&'a str, &WrittenUnit)> {
        let from = usize::from(text.starts_with(' '));
        let unit = &text[from..];
        // "V/us" is one unit that nobody listed. "mA/port" is mA, and says for what.
        let is_whole = |end: &usize| !unit[*end..].strip_prefix('/').is_some_and(|below| self.spellings(below).next().is_some());
        let end = self.spellings(unit).filter(is_whole).last()?;
        Some((&text[..from + end], &self.known[&unit[..end]]))
    }

    /// Where the known spellings at the start of this text end, the shortest first. A word that goes on is none.
    fn spellings<'a>(&'a self, text: &'a str) -> impl Iterator<Item = usize> + 'a {
        let ends = text.char_indices().map(|(at, c)| at + c.len_utf8()).take_while(|end| *end <= self.longest);
        ends.filter(|end| self.known.contains_key(&text[..*end]) && !text[*end..].starts_with(char::is_alphanumeric))
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::checker;

    #[test]
    fn units_as_makers_write_them() {
        let c = checker();
        let read = |text: &str| c.written.at_start(text).map(|(spelling, unit)| (spelling.to_string(), unit.quantity.clone(), unit.factor));
        let is = |text: &str, spelling: &str, quantity: &str, factor: f64| {
            let (found, of, size) = read(text).unwrap_or_else(|| panic!("no unit in '{text}'"));
            assert_eq!((found.as_str(), of.as_str()), (spelling, quantity), "{text}");
            assert!((size - factor).abs() <= 1e-12 * factor, "{text}: {size}");
        };
        is(" V.", " V", "voltage", 1.0);
        is("V-tolerant", "V", "voltage", 1.0);
        is(" VDC", " VDC", "voltage", 1.0);
        is(" m/s, 3 m", " m/s", "speed", 1.0);
        is(" m/s2", " m/s2", "acceleration", 1.0);
        is(" min", " min", "time", 60.0);
        is(" °C to", " °C", "temperature", 1.0);
        // The micro sign has two codes.
        for micro in ["u", "\u{b5}", "\u{3bc}"] {
            is(&format!(" {micro}A"), &format!(" {micro}A"), "current", 1e-6);
        }
        is(" kV", " kV", "voltage", 1000.0);
        is(" mA/port", " mA", "current", 1e-3);
        is(" V/5 A", " V", "voltage", 1.0);
        for none in ["", " ", "  V", " V/us", " V/µs", " V/m/s", " m/s/V", " V2", " m²", " Vrms", " mB", " mbps", " mHz", "-V", ", V", " (V)", " k"] {
            assert_eq!(read(none), None, "{none}");
        }
    }
}
