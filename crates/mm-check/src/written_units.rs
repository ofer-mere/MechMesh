//! The units that makers write in their documents, for the comparison of a value with a quote.
//!
//! A maker writes "5 VDC", "500 kbps" or "800 µA". Values in our files use only the names in
//! `quantities` of `units.yaml`; the other spellings count in quotes and nowhere else.

use mm_types::Value;
use std::collections::{HashMap, HashSet};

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
    /// Words in small letters that look like a unit, and the quantities that they can mean.
    look_alikes: HashMap<String, Vec<String>>,
    /// Spellings that look like one of our units and mean several things to makers.
    unclear: HashSet<String>,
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
        let mut look_alikes: HashMap<String, Vec<String>> = HashMap::new();
        let mut add = |word: &str, quantity: &str| {
            let quantities = look_alikes.entry(word.to_lowercase()).or_default();
            if !quantities.iter().any(|q| q == quantity) {
                quantities.push(quantity.to_string());
            }
        };
        for (quantity, words) in file.map("looks_like") {
            if !file.map("quantities").contains_key(quantity) {
                return Err(format!("'{quantity}' in looks_like is no quantity"));
            }
            words.as_list().unwrap_or(&[]).iter().filter_map(Value::as_str).for_each(|word| add(word, quantity));
        }
        // One letter is too little to go by: "3G" is a kind of radio, and "5 M" can be anything.
        for (spelling, unit) in known.iter().filter(|(spelling, _)| spelling.chars().count() > 1) {
            add(spelling, &unit.quantity);
        }
        let unclear = file.strings("two_meanings").into_iter().map(String::from).collect();
        Ok(WrittenUnits { known, longest, look_alikes, unclear })
    }

    /// The unit at the start of this text, which is the text directly behind a number. Its spelling comes with the
    /// space before it. "V" is the unit in "5 V.", "5V-tolerant" and "5 V/port", and not in "5 V/us", "5 V2" or "5 Vrms".
    pub(crate) fn at_start<'a>(&self, text: &'a str) -> Option<(&'a str, &WrittenUnit)> {
        let from = usize::from(text.starts_with(' '));
        let unit = &text[from..];
        // "V/us" is one unit that nobody listed. "mA/port" is mA, and says for what.
        let is_unit = |text: &str| self.known.contains_key(&text[..text.find(|c: char| !c.is_alphabetic()).unwrap_or(text.len())]);
        let is_whole = |end: &usize| !unit[*end..].strip_prefix('/').is_some_and(is_unit);
        let end = self.spellings(unit).filter(is_whole).last()?;
        Some((&text[..from + end], &self.known[&unit[..end]]))
    }

    /// A word at the start of this text that is no known unit but looks like one, and the quantities that it can mean:
    /// "Vdc" and "milliseconds". It comes with the space before it.
    pub(crate) fn unread_at_start<'a>(&self, text: &'a str) -> Option<(&'a str, &[String])> {
        let from = usize::from(text.starts_with(' '));
        let word = &text[from..];
        let end = word.find(|c: char| !(c.is_alphabetic() || matches!(c, '/' | '°' | '·'))).unwrap_or(word.len());
        if word[end..].starts_with(|c: char| c.is_alphanumeric() || c == '_') {
            return None;
        }
        // "Vdc/port" says for what the voltage is.
        let ends = [Some(end), word[..end].find('/')];
        let end = ends.into_iter().flatten().find(|end| !self.unclear.contains(&word[..*end]) && self.look_alikes.contains_key(&word[..*end].to_lowercase()))?;
        Some((&text[..from + end], &self.look_alikes[&word[..end].to_lowercase()]))
    }

    /// Where the known spellings at the start
    /// Where the known spellings at the start of this text end, the shortest first. A word that goes on is none.
    fn spellings<'a>(&'a self, text: &'a str) -> impl Iterator<Item = usize> + 'a {
        let ends = text.char_indices().map(|(at, c)| at + c.len_utf8()).take_while(|end| *end <= self.longest);
        ends.filter(|end| self.known.contains_key(&text[..*end]) && !goes_on(&text[*end..]))
    }
}

/// Does a unit go on in this text? "V2" is no volt, and neither are "V⁻¹", "V^2" and "V·s".
fn goes_on(text: &str) -> bool {
    let mut chars = text.chars();
    match chars.next() {
        Some('⁻' | '^') => true,
        Some('·' | '⋅') => chars.next().is_some_and(char::is_alphabetic),
        first => first.is_some_and(char::is_alphanumeric),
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
        is(" mm/s²", " mm/s²", "acceleration", 1e-3);
        is(" m·s⁻².", " m·s⁻²", "acceleration", 1.0);
        is(" s⁻¹", " s⁻¹", "frequency", 1.0);
        is(" mN·m", " mN·m", "torque", 1e-3);
        is(" min", " min", "time", 60.0);
        is(" °C to", " °C", "temperature", 1.0);
        // The micro sign has two codes.
        for micro in ["u", "\u{b5}", "\u{3bc}"] {
            is(&format!(" {micro}A"), &format!(" {micro}A"), "current", 1e-6);
        }
        is(" kV", " kV", "voltage", 1000.0);
        is(" mA/port", " mA", "current", 1e-3);
        is(" V/5 A", " V", "voltage", 1.0);
        for none in
            ["", " ", "  V", " V/us", " V/µs", " V/m/s", " m/s/V", " V2", " m²", " Vrms", " mB", " mbps", " mHz", " V⁻¹", " V·s", " m/s^3", " s⁻²", "-V", ", V", " (V)", " k"]
        {
            assert_eq!(read(none), None, "{none}");
        }
    }

    #[test]
    fn words_that_look_like_a_unit() {
        let c = checker();
        let read = |text: &str| c.written.unread_at_start(text).map(|(spelling, of)| (spelling.to_string(), of.join(" ")));
        for (text, spelling, quantity) in [(" Vdc.", " Vdc", "voltage"), ("Vdc/port", "Vdc", "voltage"), (" milliseconds", " milliseconds", "time"), (" MHZ", " MHZ", "frequency")]
        {
            assert_eq!(read(text), Some((spelling.to_string(), quantity.to_string())), "{text}");
        }
        for none in ["", " typ", " V¹", " V¹⁾", " V*", " V2", " G", " KB", " wires", " Vdc2"] {
            assert_eq!(read(none), None, "{none}");
        }
    }
}
