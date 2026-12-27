//! Does a value follow from a quote? The comparison of the values of a definition with
//! the words of the documents that they come from.
//!
//! This comparison is generous on purpose: "115,200" counts for `115200`, and "0AH" for 10.
//! It uses binary numbers with a small tolerance, exactly like the reference checker, so
//! that both judge alike. Values that must *fit* each other are compared exactly, in
//! `values.rs`.

use crate::checker::Checker;
use crate::protocols::Protocols;
use crate::wording::{general, hex_capitals, show_or_none};
use crate::written_units::WrittenUnit;
use mm_types::units::split_number;
use mm_types::{Units, Value};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// A quote can have so many bytes. The longest one in our libraries has some hundred.
pub(crate) const MAX_QUOTE: usize = 4096;

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("the pattern is right")
}

/// A run of letters, digits and `_`, in the sense of `\w` in Python. The `\w` of the `regex` crate
/// has other characters in it: `²` is missing there, and accents that stand alone are too many.
static WORD: LazyLock<Regex> = LazyLock::new(|| pattern(r"[\p{L}\p{N}_]+"));
/// What separates words: every kind of space, and characters that cannot be printed.
static SEPARATOR: LazyLock<Regex> = LazyLock::new(|| pattern(r"[\p{C}\p{Z}]+"));
static HEX_WITH_PREFIX: LazyLock<Regex> = LazyLock::new(|| pattern(r"0[xX]([0-9A-Fa-f]+)"));
static DECIMAL: LazyLock<Regex> = LazyLock::new(|| pattern(r"[0-9]+(?:\.[0-9]+)?"));
static LETTERS: LazyLock<Regex> = LazyLock::new(|| pattern(r"[a-z]+"));
/// What stands between two numbers of one run: one group in brackets, and then signs or the words "to", "and", "or".
static BETWEEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(?: ?\([^()\n0-9]*\))?(?:[ ,/±~\-\u{2010}-\u{2015}\u{2212}…]|\.\.+|(?i:\b(?:to|and|or)\b))+\+?$"));
static TOLERANCE: LazyLock<Regex> = LazyLock::new(|| pattern(r"([0-9]+(?:\.[0-9]+)?)[^0-9±]*±\s*([0-9]+(?:\.[0-9]+)?)\s*(%|ppm\b)?"));
/// Words that say that a number is negative.
static NEGATIVE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)\b(?:minus|negative|below)\b"));
/// The last number of a text, if nothing follows but one word, which can be its unit.
static LAST_NUMBER: LazyLock<Regex> = LazyLock::new(|| pattern(r"[0-9]( ?[^\s0-9]*)$"));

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
    /// The number is there with a unit that this program cannot read.
    Unread(String),
}

/// The numbers inside a value. Text counts if it is a number with a known unit.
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

/// The numbers with the prefix `0x` or `0X`, and the text with `#` in place of them, so that "0x68" is 104 and never 68.
/// Such a number starts a word: "10x45" is a size of 10 by 45, and "1.0x45" too.
fn take_hex(quote: &str) -> (Vec<f64>, String) {
    let mut numbers = Vec::new();
    let mut rest = String::with_capacity(quote.len());
    let mut kept = 0;
    for found in HEX_WITH_PREFIX.captures_iter(quote) {
        let all = found.get(0).expect("a match has a text");
        let mut before = quote[..all.start()].chars().rev();
        let inside_word = match before.next() {
            Some('.') => before.next().is_some_and(|c| c.is_ascii_digit()),
            last => last.is_some_and(|c| c == '_' || c.is_alphanumeric()),
        };
        if !inside_word {
            numbers.push(hex_to_float(&found[1]));
            rest.push_str(&quote[kept..all.start()]);
            rest.extend(all.as_str().chars().map(|_| '#'));
            kept = all.end();
        }
    }
    rest.push_str(&quote[kept..]);
    (numbers, rest)
}

/// Is a number in a quote negative?
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sign {
    Plus,
    Minus,
    /// Nobody can tell, as in "3.0 -3.6 V", which can be a range or a negative number.
    Either,
}

impl Sign {
    /// Can the number of the quote be this number of a value, if the digits are the same?
    fn allows(self, number: f64) -> bool {
        match self {
            Sign::Plus => number >= 0.0,
            Sign::Minus => number <= 0.0,
            Sign::Either => true,
        }
    }
}

/// What stands directly behind a number.
#[derive(Clone, Copy)]
enum Behind<'u> {
    Unit(&'u WrittenUnit),
    /// It looks like a unit of one of these quantities, but nobody listed this spelling.
    Unread(&'u [String]),
}

/// A number that stands in a text, with its unit.
struct Written<'t, 'u> {
    /// Where its digits stand.
    at: std::ops::Range<usize>,
    digits: &'t str,
    /// The spelling and the unit directly behind it, or those of the run that it stands in.
    unit: Option<(&'t str, Behind<'u>)>,
}

/// One way to read a number in a quote.
struct Reading<'a> {
    number: f64,
    sign: Sign,
    behind: Option<Behind<'a>>,
    /// It stands behind a `±` that belongs to another number.
    is_tolerance: bool,
    from: From,
}

impl Reading<'_> {
    /// Its unit, if it is one of this quantity.
    fn unit_of(&self, quantity: &str) -> Option<&WrittenUnit> {
        match self.behind {
            Some(Behind::Unit(unit)) if unit.quantity == quantity => Some(unit),
            _ => None,
        }
    }

    /// Does something stand behind it that looks like a unit of this quantity, and that nobody can read?
    fn is_unread(&self, quantity: &str) -> bool {
        matches!(self.behind, Some(Behind::Unread(quantities)) if quantities.iter().any(|q| q == quantity))
    }
}

/// Where a reading comes from, to show it in a message. Places and not texts, because a line can have millions of numbers.
enum From {
    /// Digits, in this one of the texts of the line, with the spelling of the unit. Each has a start and a length.
    Digits { text: u8, digits: (u32, u32), spelling: (u32, u32) },
    /// Hexadecimal digits behind `0x`.
    Hex,
    /// One of the words for a number.
    Word(&'static str),
}

/// Everything that one line of a quote can mean.
struct Line<'a> {
    /// The line as it is, without commas, and with points for them.
    texts: [String; 3],
    readings: Vec<Reading<'a>>,
}

impl Line<'_> {
    /// The number and its unit, as the quote writes them. The minus is only worth a word if it is the mistake.
    fn show(&self, reading: &Reading, is_sign_wrong: bool) -> String {
        match reading.from {
            From::Digits { text, digits, spelling } => {
                let sign = if is_sign_wrong && reading.sign == Sign::Minus { "-" } else { "" };
                let part = |(start, length): (u32, u32)| &self.texts[usize::from(text)][start as usize..(start + length) as usize];
                format!("{sign}{}{}", part(digits), part(spelling))
            }
            From::Hex => hex_capitals(reading.number as i128),
            From::Word(word) => word.to_string(),
        }
    }

    /// Does this line write a unit of this quantity? Then a number without such a unit is unclear.
    fn speaks_of(&self, quantity: &str) -> bool {
        self.readings.iter().any(|r| r.unit_of(quantity).is_some())
    }
}

/// A quote, or the quotes of one evidence entry with a line for each. It is read once, for all values that it is for.
pub(crate) struct Quote<'a> {
    text: String,
    lines: Vec<Line<'a>>,
}

/// One number of a value.
pub(crate) struct Amount {
    pub number: Number,
    /// The number and its unit, as the file writes them.
    shown: String,
    /// The quantity, and how much it is in the base unit. Nothing if the file does not say what the number counts.
    size: Option<(String, f64)>,
}

/// Is an amount in a quote?
enum Held {
    Yes,
    /// The number is there with a unit that cannot be read. The text says so.
    Unread(String),
    /// The number is there without a unit, while others there have one. A person must judge what it means. The text says so.
    Unclear(String),
    /// The number is there, but its unit makes it another amount. The text says so.
    OtherAmount(String),
    No,
}

/// Are all amounts of a value in a quote?
pub(crate) enum AllHeld<'a> {
    Yes,
    /// They are there, but the unit of one cannot be read. The text says so.
    Unread(String),
    /// They are there, but it is not clear what this one means. The text says why.
    Unclear(&'a Amount, String),
    /// This is the first one that is not there. The text says what the quote holds in its place, if anything.
    Missing(&'a Amount, Option<String>),
}

/// The first amount that is missing, or else the first one that cannot be read, or else the first one that is unclear.
fn all_of<'a>(amounts: &'a [Amount], held: impl Fn(&Amount) -> Held) -> AllHeld<'a> {
    let (mut unread, mut unclear) = (None, None);
    for amount in amounts {
        match held(amount) {
            Held::Yes => {}
            Held::Unread(why) => unread = unread.or(Some(why)),
            Held::Unclear(why) => unclear = unclear.or(Some((amount, why))),
            Held::OtherAmount(why) => return AllHeld::Missing(amount, Some(why)),
            Held::No => return AllHeld::Missing(amount, None),
        }
    }
    match (unread, unclear) {
        (Some(why), _) => AllHeld::Unread(why),
        (None, Some((first, why))) => AllHeld::Unclear(first, why),
        (None, None) => AllHeld::Yes,
    }
}

/// Does this number have the digits of `number`? Steps of 1000 count too: `1` for 1000000.
fn has_digits_of(reading: &Reading, number: f64) -> bool {
    const THOUSANDS: [f64; 7] = [1e-9, 1e-6, 1e-3, 1.0, 1e3, 1e6, 1e9];
    THOUSANDS.iter().any(|t| is_close(number, reading.number * t))
}

/// The remark about a number that stands without a unit of this quantity in a line where others have one.
fn unclear_number(shown: &str, quantity: &str) -> String {
    format!("the quote holds {shown}, and this number has no unit of {quantity}, but other numbers there have one. A person must judge what it means")
}

/// The remark about a number with a unit that is not in our list.
fn unread_number(shown: &str, value: &str) -> String {
    format!("the quote holds '{shown}', and this unit could not be read, so nobody compared it with {value}")
}

/// Are these the same, but for the error of binary numbers?
fn is_close(number: f64, other: f64) -> bool {
    (number - other).abs() <= 1e-9 * number.abs()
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

/// Names in a value that the quote does not hold: a protocol, a parity, a kind of flow control.
pub(crate) fn missing_words(path: &str, value: Option<&Value>, quote: &str, known: &Protocols) -> Vec<String> {
    if !is_name(path) {
        return Vec::new();
    }
    let text = plain(quote);
    let in_quote = |word: &str| text.contains(&plain(word));
    let is_missing = |word: &String| match last_part(path) {
        "protocol" | "protocols" => {
            let others = known.get(word).map(|p| p.strings("also_called")).unwrap_or_default();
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

impl Checker {
    /// Read a quote. This costs one step for each byte.
    pub(crate) fn quote(&self, text: String) -> Quote<'_> {
        self.work.spend(text.len());
        let mut has_number = false;
        let mut lines = Vec::new();
        for line in text.split('\n') {
            let line = self.line(line, has_number);
            has_number |= !line.readings.is_empty();
            if !line.readings.is_empty() {
                lines.push(line);
            }
        }
        Quote { text, lines }
    }

    /// The numbers in digits of a line, with their units. "3.0 to 3.6 V" is a run, and its first number is in V too.
    fn written_numbers<'t>(&self, line: &'t str) -> Vec<Written<'t, '_>> {
        let behind = |text: &'t str| {
            let unit = self.written.at_start(text).map(|(spelling, unit)| (spelling, Behind::Unit(unit)));
            unit.or_else(|| self.written.unread_at_start(text).map(|(spelling, quantities)| (spelling, Behind::Unread(quantities))))
        };
        let of = |m: regex::Match<'t>| Written { at: m.range(), digits: m.as_str(), unit: behind(&line[m.end()..]) };
        let mut found: Vec<Written> = DECIMAL.find_iter(line).map(of).collect();
        for n in (1..found.len()).rev() {
            let next = found[n].unit;
            let before = &found[n - 1];
            if before.unit.is_none() && next.is_some() && BETWEEN.is_match(&line[before.at.end..found[n].at.start]) {
                found[n - 1].unit = next;
            }
        }
        found
    }

    /// The sign of the number that starts at this place of a line.
    ///
    /// Directly behind a letter or a digit a "-" is a hyphen, as in "3.0-3.6 V" and "Supply-3.3 V".
    fn sign_at(&self, line: &str, at: usize) -> Sign {
        let is_minus = |c: char| matches!(c, '-' | '\u{2010}' | '\u{2011}' | '\u{2212}');
        // A long dash is a minus, the sign of a range or the start of a new thought.
        let is_dash = |c: char| matches!(c, '\u{2012}'..='\u{2015}');
        let last = |text: &str| text.chars().next_back();
        let before = &line[..at];
        let Some(sign) = last(before) else { return Sign::Plus };
        if sign == ' ' {
            let earlier = before.trim_end();
            return match last(earlier) {
                Some('±') => Sign::Either,
                Some(c) if (is_minus(c) || is_dash(c)) && !self.ends_with_amount(&earlier[..earlier.len() - c.len_utf8()]) => Sign::Either,
                _ => Sign::Plus,
            };
        }
        if sign == '±' {
            return Sign::Either;
        }
        if !is_minus(sign) && !is_dash(sign) {
            return Sign::Plus;
        }
        let before = &before[..before.len() - sign.len_utf8()];
        match last(before) {
            Some(c) if c.is_alphanumeric() || matches!(c, '_' | '°' | '%') => Sign::Plus,
            Some('/') if before.ends_with("+/") => Sign::Either,
            Some('+' | ')') => Sign::Either,
            Some(' ') if self.ends_with_amount(before) => Sign::Either,
            _ if is_dash(sign) => Sign::Either,
            _ => Sign::Minus,
        }
    }

    /// Does this text end with a number, with or without its unit?
    fn ends_with_amount(&self, text: &str) -> bool {
        let text = text.trim_end();
        let from = text.char_indices().rev().nth(20).map_or(0, |(at, _)| at);
        LAST_NUMBER.captures(&text[from..]).is_some_and(|found| found[1].is_empty() || self.written.at_start(found.get(1).map_or("", |m| m.as_str())).is_some())
    }

    /// Every number that one line of a quote can mean: `115,200` and `0,5` and `0x68` and `0AH` and "four".
    /// `has_number` = a line before it has a number, so a tolerance at its start belongs to that one.
    fn line(&self, line: &str, has_number: bool) -> Line<'_> {
        let digits_at_start = |text: &[u8]| text.iter().take_while(|b| b.is_ascii_digit()).count();
        // A quote has at most some thousand bytes.
        let short = |n: usize| u32::try_from(n).unwrap_or(0);
        let (with_prefix, line) = take_hex(line);
        let plain = |number: f64, from: From| Reading { number, sign: Sign::Either, behind: None, is_tolerance: false, from };
        let mut readings: Vec<Reading> = with_prefix.into_iter().map(|number| plain(number, From::Hex)).collect();
        readings.extend(WORD.find_iter(&line).filter_map(|word| {
            let digits = word.as_str().strip_suffix(['H', 'h'])?;
            let is_hex = digits.starts_with(|c: char| c.is_ascii_digit()) && digits.bytes().all(|b| b.is_ascii_hexdigit());
            let from = From::Digits { text: 0, digits: (short(word.start()), short(digits.len())), spelling: (0, 0) };
            is_hex.then(|| plain(hex_to_float(digits), from))
        }));
        // A comma can separate thousands or stand for the decimal point. Nobody can tell, so both count.
        let without_thousands = change_commas(&line, |after| (digits_at_start(after) == 3).then_some(""));
        let with_points = change_commas(&line, |after| (digits_at_start(after) > 0).then_some("."));
        let is_negative = NEGATIVE.is_match(&line);
        let texts = [line, without_thousands, with_points];
        for (place, text) in (0u8..).zip(&texts) {
            let written = self.written_numbers(text);
            let first = written.first().map_or(0, |w| w.at.start);
            readings.extend(written.into_iter().filter_map(|written| {
                let spelling = written.unit.map_or((0, 0), |(spelling, _)| (short(spelling.as_ptr() as usize - text.as_ptr() as usize), short(spelling.len())));
                let digits = (short(written.at.start), short(written.digits.len()));
                let sign = match self.sign_at(text, written.at.start) {
                    Sign::Plus if is_negative => Sign::Either,
                    sign => sign,
                };
                let is_tolerance = (has_number || written.at.start > first) && text[..written.at.start].trim_end().ends_with('±');
                let from = From::Digits { text: place, digits, spelling };
                Some(Reading { number: written.digits.parse().ok()?, sign, behind: written.unit.map(|(_, behind)| behind), is_tolerance, from })
            }));
        }
        let lower = texts[0].to_lowercase();
        let words = LETTERS.find_iter(&lower).filter_map(|m| NUMBER_WORDS.iter().position(|w| *w == m.as_str()));
        readings.extend(words.map(|n| plain(n as f64, From::Word(NUMBER_WORDS[n]))));
        Line { texts, readings }
    }

    /// The numbers of a value, for the comparison with a quote. `bare` is the quantity of the numbers
    /// that the file writes without a unit, if this value may be written so.
    pub(crate) fn amounts(&self, value: Option<&Value>, bare: Option<&str>) -> Vec<Amount> {
        let as_float = |d: mm_types::Decimal| d.to_string().parse::<f64>().unwrap_or(f64::NAN);
        each(value)
            .iter()
            .flat_map(|value| match value {
                Value::List(_) => self.amounts(Some(value), bare),
                _ => {
                    let factor = match value {
                        Value::Text(text) => split_number(text).and_then(|(_, unit)| self.units.unit(unit)).map(|(of, factor)| (of, as_float(factor))),
                        _ => bare.map(|of| (of, 1.0)),
                    };
                    let numbers = numbers_in(&self.units, value).into_iter();
                    numbers.map(|number| Amount { number, shown: value.show(), size: factor.map(|(of, f)| (of.to_string(), number.value() * f)) }).collect()
                }
            })
            .collect()
    }

    /// The quantity of the value at this path of a definition, if the value may be written without a unit.
    /// Only a speed of data may: `baud: 115200`. `base` has the types of settings that only the base of the definition names.
    pub(crate) fn bare_quantity(&self, d: &Value, base: &HashMap<String, String>, path: &str) -> Option<&str> {
        let parts: Vec<&str> = path.split('.').collect();
        let of = match parts[..] {
            [.., "settings", name] => {
                let own = parts.iter().try_fold(d, |here, key| here.get(key)).and_then(|s| s.str("type"));
                own.or_else(|| d.map("settings").get(name)?.str("type")).or_else(|| base.get(name).map(String::as_str))?
            }
            [.., "ports", _, "speeds" | "speed_range"] => "data-rate",
            [.., "ports", _, key] => self.vocab.map("port_settings").get(key)?.str("type")?,
            _ => return None,
        };
        self.units.names().find(|name| *name == of && self.units.quantity(name).is_some_and(|q| q.bare.is_some()))
    }

    /// Is this amount in the quote? `115,200` counts for 115200, and `0x68` for 104.
    ///
    /// If the quote writes a unit of the quantity of the value behind a number, both must give the same amount: "5 V" is
    /// no evidence for 5mV, and neither is "3 to 5 V". If a line has such a unit, and the number that fits stands there
    /// without one, nobody can tell what it means: "5 x 7 x 2 mm". If the whole line has none, the unit can be left out or
    /// stand elsewhere, for example at the top of a table. Then steps of 1000 count too: `1` for 1000000.
    ///
    /// A number with a minus is evidence for a negative value only, and one without it for a value that is not negative.
    /// `ends_only`: a number behind `±` is no evidence, because only the ends of the range are.
    fn held(&self, amount: &Amount, quotes: &[&Quote], ends_only: bool) -> Held {
        let signed = amount.number.value();
        let number = signed.abs();
        let (mut unread, mut unclear, mut other) = (None, None, None);
        for line in quotes.iter().flat_map(|quote| &quote.lines) {
            if !self.work.spend(line.readings.len()) {
                return Held::Yes;
            }
            let quantity = amount.size.as_ref().map(|(quantity, _)| quantity.as_str());
            let sized = amount.size.as_ref().filter(|(quantity, _)| line.speaks_of(quantity));
            for reading in line.readings.iter().filter(|r| !(ends_only && r.is_tolerance)) {
                let same_digits = has_digits_of(reading, number);
                let has_sign = reading.sign.allows(signed);
                let is_unread = quantity.is_some_and(|quantity| reading.is_unread(quantity));
                let unit = quantity.and_then(|quantity| reading.unit_of(quantity));
                let is_it = match sized {
                    _ if is_unread => false,
                    None => same_digits,
                    Some((quantity, size)) => self.factor_of(unit, quantity).is_some_and(|factor| is_close(size.abs(), reading.number * factor)),
                };
                if is_it && has_sign {
                    return Held::Yes;
                }
                let first = match sized {
                    _ if is_unread => &mut unread,
                    None => &mut other,
                    Some(_) if unit.is_some() => &mut other,
                    Some(_) => &mut unclear,
                };
                if first.is_none() && same_digits {
                    *first = Some(line.show(reading, is_it));
                }
            }
        }
        match (other, unread, unclear) {
            (Some(shown), _, _) => Held::OtherAmount(format!("the quote holds {shown}, and that is not {}", amount.shown)),
            (None, Some(shown), _) => Held::Unread(unread_number(&shown, &amount.shown)),
            (None, None, Some(shown)) => Held::Unclear(unclear_number(&shown, amount.size.as_ref().map_or("", |(quantity, _)| quantity))),
            (None, None, None) => Held::No,
        }
    }

    /// How much one is, for a number of a line that speaks of this quantity. A number without such a unit
    /// has a size only if files may write this quantity without a unit.
    fn factor_of(&self, unit: Option<&WrittenUnit>, quantity: &str) -> Option<f64> {
        match unit {
            Some(unit) => Some(unit.factor),
            None => self.units.quantity(quantity).filter(|q| q.bare.is_some()).map(|_| 1.0),
        }
    }

    /// Are these amounts in the quote? One that is missing counts more than one that is unclear.
    pub(crate) fn all_held<'a>(&self, amounts: &'a [Amount], quotes: &[&Quote]) -> AllHeld<'a> {
        all_of(amounts, |amount| self.held(amount, quotes, false))
    }

    /// Are all words of this value in one of the quotes?
    pub(crate) fn has_words(&self, path: &str, value: Option<&Value>, quotes: &[&Quote], known: &Protocols) -> bool {
        self.work.spend(quotes.iter().map(|quote| quote.text.len()).sum());
        let text = quotes.iter().map(|quote| quote.text.as_str()).collect::<Vec<_>>().join(" \n ");
        missing_words(path, value, &text, known).is_empty()
    }

    /// Is this amount one end of "24 V ±10 %" or "24 V ±2 V"? The tolerance can stand in the next line of a table.
    /// `written` has the numbers of the quote in digits.
    fn with_tolerance(&self, amount: &Amount, quote: &str, written: &[Written]) -> Held {
        // The unit of a number, if it is one of the same quantity.
        let own = |written: &Written| {
            let (quantity, _) = amount.size.as_ref()?;
            match written.unit {
                Some((_, Behind::Unit(unit))) if unit.quantity == *quantity => Some(unit.factor),
                _ => None,
            }
        };
        let line_ends: Vec<usize> = quote.match_indices('\n').map(|(at, _)| at).collect();
        let line_of = |at: usize| line_ends.partition_point(|end| *end < at);
        let speaks_of_it: HashSet<usize> = written.iter().filter(|w| own(w).is_some()).map(|w| line_of(w.at.end)).collect();
        let written_to = |end: usize| Some(&written[written.binary_search_by_key(&end, |w| w.at.end).ok()?]);
        let factor_of = |end: usize| own(written_to(end)?);
        // The unit behind this number looks like one of the quantity, and nobody can read it.
        let unread_at = |end: usize| match (written_to(end)?.unit?, amount.size.as_ref()?) {
            ((spelling, Behind::Unread(quantities)), (quantity, _)) if quantities.contains(quantity) => Some(spelling),
            _ => None,
        };
        if !self.work.spend(quote.len()) {
            return Held::Yes;
        }
        let mut unread = None;
        let mut unclear = None;
        for m in TOLERANCE.captures_iter(quote) {
            let (Some(nominal), Some(width)) = (m.get(1), m.get(2)) else { continue };
            let share = match m.get(3).map(|m| m.as_str()) {
                Some("%") => Some(100.0),
                Some(_) => Some(1e6),
                None => None,
            };
            // The unit can stand behind either of the two numbers.
            let spelling = unread_at(nominal.end()).map(|unit| (nominal.as_str(), unit)).or_else(|| unread_at(width.end()).map(|unit| (width.as_str(), unit)));
            let signs = self.sign_at(quote, nominal.start());
            let of_width = if share.is_some() { None } else { factor_of(width.end()) };
            // "24 ± 2 V" writes the unit once, and "24 V ± 2" too.
            let of_nominal = factor_of(nominal.end()).or(of_width);
            let shown = nominal.as_str();
            let (Ok(nominal), Ok(width)) = (shown.parse::<f64>(), width.as_str().parse::<f64>()) else { continue };
            let is_end_of = |nominal: f64, number: f64, of_nominal: Option<f64>| {
                let nominal = nominal * of_nominal.unwrap_or(1.0);
                let off = share.map_or(width * of_width.or(of_nominal).unwrap_or(1.0), |whole| nominal * width / whole);
                [nominal - off, nominal + off].iter().any(|end| (number - end).abs() <= 1e-9 * number.abs().max(of_nominal.unwrap_or(1.0)))
            };
            // A nominal value of "-12 V" has its ends below 0.
            let is_end = |number: f64, of_nominal: Option<f64>| {
                signs != Sign::Minus && is_end_of(nominal, number, of_nominal) || signs != Sign::Plus && is_end_of(-nominal, number, of_nominal)
            };
            let speaks = m.get(1).is_some_and(|nominal| speaks_of_it.contains(&line_of(nominal.end())));
            let of_nominal = match &amount.size {
                Some((quantity, _)) if of_nominal.is_none() && speaks => self.factor_of(None, quantity),
                _ => of_nominal,
            };
            match (&amount.size, of_nominal) {
                (Some((_, size)), Some(_)) if is_end(*size, of_nominal) => return Held::Yes,
                (Some(_), Some(_)) => {}
                _ if !is_end(amount.number.value(), of_nominal) => {}
                _ if spelling.is_some() => {
                    unread = unread.or(spelling);
                }
                (Some((quantity, _)), None) if speaks => {
                    unclear.get_or_insert_with(|| unclear_number(shown, quantity));
                }
                _ => return Held::Yes,
            }
        }
        match (unread, unclear) {
            (Some((digits, unit)), _) => Held::Unread(unread_number(&format!("{digits}{unit}"), &amount.shown)),
            (None, Some(why)) => Held::Unclear(why),
            (None, None) => Held::No,
        }
    }

    /// Is this value a number of the quote in another unit? The last written digit may be rounded, by at most 1 %.
    /// `unit` is the unit that the quote uses, if the evidence entry says it. Otherwise every unit of the quantity counts.
    fn by_unit(&self, value: &Value, unit: Option<&str>, quote: &Quote) -> Held {
        let factor = |d: mm_types::Decimal| d.to_string().parse::<f64>().unwrap_or(f64::NAN);
        let (quantity, own, written) = match value {
            Value::Text(text) => match split_number(text).and_then(|(number, unit)| Some((number, self.units.unit(unit)?))) {
                Some((number, (quantity, own))) => (quantity, factor(own), number.to_string()),
                None => return Held::No,
            },
            Value::Int(_) | Value::Dec(_) => ("data-rate", 1.0, value.show()),
            _ => return Held::No,
        };
        let factors: Vec<f64> = match unit {
            Some(unit) => match split_number(unit).and_then(|(number, unit)| Some((number, self.units.unit(unit)?))) {
                Some((number, (of, size))) if of == quantity => vec![number.parse().unwrap_or(f64::NAN) * factor(size)],
                _ => return Held::No,
            },
            None => self.units.quantity(quantity).map(|q| q.units.values().map(|f| factor(*f)).collect()).unwrap_or_default(),
        };
        let number: f64 = written.parse().unwrap_or(f64::NAN);
        let places = written.split_once('.').map_or(0, |(_, places)| places.len());
        let last_digit = 0.5 * format!("1e-{places}").parse::<f64>().unwrap_or(0.0);
        let allowed = last_digit.min(0.01 * number.abs()) + 1e-9 * number.abs();
        let fits = |f: f64, factor: f64| (f * factor / own - number.abs()).abs() <= allowed;
        let fits_any = |r: &Reading| factors.iter().any(|g| fits(r.number, *g));
        let (mut unread, mut unclear, mut other) = (None, None, false);
        for line in &quote.lines {
            if !self.work.spend(line.readings.len()) {
                return Held::Yes;
            }
            let speaks = line.speaks_of(quantity);
            for reading in &line.readings {
                let own_unit = reading.unit_of(quantity);
                if reading.is_unread(quantity) {
                    // The entry can say which unit the quote uses.
                    if unit.is_some() && reading.sign.allows(number) && fits_any(reading) {
                        return Held::Yes;
                    }
                    if unread.is_none() && fits_any(reading) {
                        unread = Some(unread_number(&line.show(reading, false), &value.show()));
                    }
                    continue;
                }
                let is_it = if speaks { self.factor_of(own_unit, quantity).is_some_and(|factor| fits(reading.number, factor)) } else { fits_any(reading) };
                if is_it && reading.sign.allows(number) {
                    return Held::Yes;
                }
                other |= is_it || own_unit.is_some() && has_digits_of(reading, number.abs());
                if speaks && own_unit.is_none() && unclear.is_none() && fits_any(reading) {
                    unclear = Some(unclear_number(&line.show(reading, false), quantity));
                }
            }
        }
        match (other, unread, unclear) {
            // The number with the unit is clear, and it is another amount.
            (true, _, _) | (false, None, None) => Held::No,
            (false, Some(why), _) => Held::Unread(why),
            (false, None, Some(why)) => Held::Unclear(why),
        }
    }

    /// Does the value at `path` follow from the quote, in the way that the evidence entry says? Nothing if it does.
    /// `bare` is the quantity of numbers without a unit, see [`Checker::amounts`].
    pub(crate) fn judge(&self, path: &str, value: Option<&Value>, bare: Option<&str>, known: &Protocols, entry: &Value, quote: &Quote) -> Option<Doubt> {
        if is_name(path) && !self.work.spend(quote.text.len()) {
            return None;
        }
        let channels = value.filter(|v| path.ends_with(".channels") && v.has("first") && v.has("step"));
        let channels = channels.map(|c| {
            let first_channel = c.get("first_channel").cloned().unwrap_or(Value::Int(0));
            Value::List(c.get("first").into_iter().chain(c.get("step")).cloned().chain([first_channel]).collect())
        });
        let value = channels.as_ref().or(value);
        let amounts = self.amounts(value, bare);
        if entry.str("how").unwrap_or("quote") == "quote" {
            return match self.all_held(&amounts, &[quote]) {
                AllHeld::Missing(first, other) => {
                    let what = other.unwrap_or_else(|| format!("the quote does not hold {}", first.number.show()));
                    Some(Doubt::Wrong(format!("{what}. If it follows from the quote, write 'how: derived', 'by' and 'why'")))
                }
                AllHeld::Unread(why) => Some(Doubt::Unread(why)),
                AllHeld::Unclear(_, why) => Some(Doubt::Weak(why)),
                AllHeld::Yes => missing_words(path, value, &quote.text, known).first().map(|word| Doubt::Weak(format!("the quote does not hold the word {word}"))),
            };
        }
        match entry.str("by") {
            Some("unit") => {
                let unit = entry.str("unit");
                let values = each(value).iter().filter(|v| !numbers_in(&self.units, v).is_empty());
                let (mut none, mut unread, mut unclear) = (true, None, None);
                let mut bad = None;
                for value in values {
                    none = false;
                    match self.by_unit(value, unit, quote) {
                        Held::Yes => {}
                        Held::Unread(why) => unread = unread.or(Some(why)),
                        Held::Unclear(why) => unclear = unclear.or(Some(why)),
                        Held::OtherAmount(_) | Held::No => {
                            bad = Some(value);
                            break;
                        }
                    }
                }
                if none || bad.is_some() {
                    let with = unit.map(|u| format!(" with a unit of {u}")).unwrap_or_default();
                    return Some(Doubt::Wrong(format!("by unit: no number in the quote gives {}{with}", show_or_none(bad.or(value)))));
                }
                unread.map(Doubt::Unread).or(unclear.map(Doubt::Weak))
            }
            Some("range") => {
                let written = if quote.text.contains('±') && self.work.spend(quote.text.len()) { self.written_numbers(&quote.text) } else { Vec::new() };
                let end = |amount: &Amount| match self.held(amount, &[quote], true) {
                    Held::Yes => Held::Yes,
                    held => match (self.with_tolerance(amount, &quote.text, &written), held) {
                        (Held::Yes, _) => Held::Yes,
                        (Held::Unread(why), Held::No | Held::Unclear(_)) => Held::Unread(why),
                        (Held::Unclear(why), Held::No) => Held::Unclear(why),
                        (_, held) => held,
                    },
                };
                let (shown, other) = match all_of(&amounts, end) {
                    AllHeld::Missing(first, other) => (first.number.show(), other.map(|why| format!(": {why}")).unwrap_or_default()),
                    AllHeld::Yes | AllHeld::Unread(..) | AllHeld::Unclear(..) if amounts.is_empty() => (show_or_none(value), String::new()),
                    AllHeld::Unread(why) => return Some(Doubt::Unread(why)),
                    AllHeld::Unclear(_, why) => return Some(Doubt::Weak(why)),
                    AllHeld::Yes => return None,
                };
                Some(Doubt::Wrong(format!("by range: {shown} is not an end of a range in the quote (two numbers, or a number with ±){other}")))
            }
            Some("hex") => {
                let written = hex_numbers(&quote.text);
                let bad = amounts.iter().map(|a| a.number).find(|n| !written.iter().any(|w| n.is_whole(*w)));
                (amounts.is_empty() || bad.is_some()).then(|| {
                    let shown = bad.map_or_else(|| "any number of it".to_string(), |n| hex_capitals(n.whole()));
                    Doubt::Wrong(format!("by hex: the quote does not hold {shown} as a hexadecimal number"))
                })
            }
            Some("list") => {
                let not_held = |shown: String| format!("the quotes do not hold {shown}");
                let what = match self.all_held(&amounts, &[quote]) {
                    AllHeld::Missing(first, other) => other.unwrap_or_else(|| not_held(first.number.show())),
                    AllHeld::Yes | AllHeld::Unread(..) | AllHeld::Unclear(..) if amounts.is_empty() => not_held("any number of it".to_string()),
                    AllHeld::Unread(why) => return Some(Doubt::Unread(why)),
                    AllHeld::Unclear(_, why) => return Some(Doubt::Weak(why)),
                    AllHeld::Yes => return None,
                };
                Some(Doubt::Wrong(format!("by list: {what}. Give more lines with 'also'")))
            }
            _ => {
                match self.all_held(&amounts, &[quote]) {
                    AllHeld::Missing(first, other) => {
                        let what = other.unwrap_or_else(|| format!("{} is not in the quote", first.number.show()));
                        return Some(Doubt::Weak(format!("{what}, and no rule ('by') says how it follows")));
                    }
                    AllHeld::Unread(why) => return Some(Doubt::Unread(why)),
                    AllHeld::Unclear(_, why) => return Some(Doubt::Weak(why)),
                    AllHeld::Yes => {}
                }
                let is_comparable_name = is_name(path) && matches!(value, Some(Value::List(_) | Value::Text(_)));
                let supported = !amounts.is_empty() || is_comparable_name && missing_words(path, value, &quote.text, known).is_empty();
                (!supported).then(|| Doubt::Weak("nothing in it can be compared, so only the sentence in 'why' supports it".to_string()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{checker, data};

    /// The order is: with a prefix or an H at the end, then the text as it is, without its commas, and with points for them.
    #[test]
    fn every_number_that_a_text_can_mean() {
        let cases: [(&str, &[f64]); 15] = [
            ("115,200 baud", &[115.0, 200.0, 115200.0, 115.2]),
            ("0,5 A", &[0.0, 5.0, 0.0, 5.0, 0.5]),
            ("1,234,567", &[1.0, 234.0, 567.0, 1234567.0, 1.234, 567.0]),
            ("1,2345", &[1.0, 2345.0, 1.0, 2345.0, 1.2345]),
            ("a,123 1, 234", &[123.0, 1.0, 234.0, 123.0, 1.0, 234.0, 123.0, 1.0, 234.0]),
            ("0x68", &[104.0]),
            ("-0x68_5", &[104.0, 5.0, 5.0, 5.0]),
            ("10x45", &[10.0, 45.0, 10.0, 45.0, 10.0, 45.0]),
            ("1.0x45", &[1.0, 45.0, 1.0, 45.0, 1.0, 45.0]),
            ("0x10,680", &[16.0, 680.0, 680.0, 680.0]),
            ("0AH", &[10.0, 0.0, 0.0, 0.0]),
            ("x0AH 1Fh, FFh 2H² 3h_", &[31.0, 0.0, 1.0, 2.0, 3.0, 0.0, 1.0, 2.0, 3.0, 0.0, 1.0, 2.0, 3.0]),
            ("Four wires, someone", &[4.0]),
            ("v2.4.1", &[2.4, 1.0, 2.4, 1.0, 2.4, 1.0]),
            ("no number", &[]),
        ];
        for (text, numbers) in cases {
            let found: Vec<f64> = checker().line(text, false).readings.iter().map(|r| r.number).collect();
            assert_eq!(found, numbers, "{text}");
        }
    }

    #[test]
    fn long_hexadecimal_numbers() {
        assert_eq!(hex_to_float("000"), 0.0);
        assert_eq!(hex_to_float("ffffffffffffffff"), u64::MAX as f64);
        assert_eq!(hex_to_float(&format!("1{}", "0".repeat(40))), 16f64.powi(40));
        assert_eq!(hex_to_float(&"f".repeat(400)), f64::INFINITY);
    }

    /// What a quote says about a value: "" if it holds the value, or what it holds in its place.
    fn missing(value: &str, bare: Option<&str>, quote: &str) -> String {
        let c = checker();
        let amounts = c.amounts(Some(&data(value)), bare);
        match c.all_held(&amounts, &[&c.quote(quote.to_string())]) {
            AllHeld::Yes => String::new(),
            AllHeld::Unread(why) | AllHeld::Unclear(_, why) => why,
            AllHeld::Missing(first, other) => other.unwrap_or_else(|| format!("no {}", first.number.show())),
        }
    }

    #[test]
    fn a_quote_holds_a_number() {
        for (value, quote) in [("115200", "up to 115,200 bps"), ("1000000", "1 Mbit/s"), ("-40degC", "from 40 below zero"), ("104", "address 0x68")] {
            assert_eq!(missing(value, None, quote), "", "{value} in '{quote}'");
        }
        for (value, quote) in [("3.3V", "33 V"), ("4", "14 pins"), ("68", "address 0x68"), ("0", "address 0x68")] {
            assert!(missing(value, None, quote).starts_with("no "), "{value} in '{quote}'");
        }
    }

    #[test]
    fn the_unit_in_a_quote_counts() {
        assert_eq!(missing("5mV", None, "5 V."), "the quote holds 5 V, and that is not 5mV");
        assert_eq!(missing("800mA", None, "800 µA"), "the quote holds 800 µA, and that is not 800mA");
        assert_eq!(missing("1.5V", None, "1,5 kV"), "the quote holds 1.5 kV, and that is not 1.5V");
        assert_eq!(missing("[1000000, 2000000]", Some("data-rate"), "1 and 2 Mbps"), "");
        assert_eq!(missing("[1000, 2000000]", Some("data-rate"), "1 and 2 Mbps"), "the quote holds 1 Mbps, and that is not 1000");
        for (value, quote) in [("5V", "5000 mV"), ("60s", "1 min"), ("5mV", "5 V or 5 mV"), ("5mV", "Level in V: 5"), ("5mV", "5 V/us"), ("5mV", "5 A"), ("5000mV", "5V-tolerant")]
        {
            assert_eq!(missing(value, None, quote), "", "{value} in '{quote}'");
        }
    }

    /// Right values that a line writes in a way that no list of signs can foresee.
    #[test]
    fn a_number_without_a_unit_beside_others_that_have_one() {
        let cases = [
            ("5mm 5m", None, "Size 5 x 7 x 2 mm", "5", "length"),
            ("5mm", None, "Size 5 \u{d7} 7 \u{d7} 2 mm", "5", "length"),
            ("5cm", None, "5 x 7 x 2 cm", "5", "length"),
            ("85.6mm", None, "85.6 x 56.5 x 17 mm", "85.6", "length"),
            ("25mm", None, "25 x 25 x 4 mm ceramic patch antenna", "25", "length"),
            ("100mA", None, "100 bis 500 mA", "100", "current"),
            ("100mA", None, "100\u{ff5e}500 mA", "100", "current"),
            ("100mA", None, "100\u{f7}500 mA", "100", "current"),
            ("80mA", None, "typ. 80, max. 120 mA", "80", "current"),
            ("500mA", None, "Output (mA): 500, fuse 2 A", "500", "current"),
            ("125000", Some("data-rate"), "125k, 250k, 500k, 1 Mbit/s", "125", "data-rate"),
            ("500000", Some("data-rate"), "125K/250K/500K/1Mbps", "500", "data-rate"),
            ("20ms", None, "20, 40 & 50 ms", "20", "time"),
            ("20ms", None, "20; 50 ms", "20", "time"),
            ("2.4GHz", None, "2.4 & 5.8 GHz", "2.4", "frequency"),
            ("5.8GHz", None, "2.4GHz/5.8", "5.8", "frequency"),
            ("64kB", None, "64 K, 2 MB flash", "64", "data-size"),
            ("512kB", None, "512 KB/1 MB", "512", "data-size"),
        ];
        for (values, bare, quote, shown, quantity) in cases {
            for value in values.split(' ') {
                let found = missing(value, bare, quote);
                assert_eq!(
                    found,
                    format!("the quote holds {shown}, and this number has no unit of {quantity}, but other numbers there have one. A person must judge what it means"),
                    "{value} in '{quote}'"
                );
            }
        }
        assert_eq!(missing("2mm", None, "Size 5 x 7 x 2 mm"), "");
        // A speed may be written without a unit, so a number without one is a speed.
        assert_eq!(missing("9600", Some("data-rate"), "2.4kbps 9600 8N1"), "");
        // What has a unit is clear, and so is a number that is not there.
        assert_eq!(missing("5mV", None, "+5 V±5%"), "the quote holds 5 V, and that is not 5mV");
        assert_eq!(missing("3.0mV", None, "3.0 to 3.6 V"), "the quote holds 3.0 V, and that is not 3.0mV");
        assert_eq!(missing("6mm", None, "Size 5 x 7 x 2 mm"), "no 6");
        // The error counts more than the remark, and full support counts more than both.
        assert_eq!(missing("5mV", None, "5 x 3 V; 5 V"), "the quote holds 5 V, and that is not 5mV");
        assert_eq!(missing("5mV", None, "5 x 3 V; 5 V; 5 mV"), "");
        assert_eq!(missing("[5mV, 6V]", None, "5 x 3 V"), "no 6");
        assert_eq!(
            missing("5V", None, "3 V, 5 A"),
            "the quote holds 5 A, and this number has no unit of voltage, but other numbers there have one. A person must judge what it means"
        );
    }

    #[test]
    fn a_number_with_a_tolerance() {
        let is_end = |value: &str, quote: &str| {
            let c = checker();
            matches!(c.with_tolerance(&c.amounts(Some(&data(value)), None)[0], quote, &c.written_numbers(quote)), Held::Yes)
        };
        for (value, quote) in [("21.6V", "24 V ±10 %"), ("26V", "24 V ± 2 V"), ("26000mV", "24 ± 2 V"), ("4995mV", "5 V ±5 mV"), ("21.6", "24 ±10 %")] {
            assert!(is_end(value, quote), "{value} in '{quote}'");
        }
        for (value, quote) in [("24V", "24 V ±10 %"), ("21.6mV", "24 V ±10 %"), ("26mV", "24 ± 2 V")] {
            assert!(!is_end(value, quote), "{value} in '{quote}'");
        }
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
        assert_eq!(c.judge("registers.a", Some(&largest), None, &c.protocols, &entry, &c.quote("reset FFFFFFFFFFFFFFFF".to_string())), None);
        let wrong = c.judge("registers.a", Some(&largest), None, &c.protocols, &entry, &c.quote("reset FFFFFFFFFFFFFFFE".to_string())).unwrap();
        assert_eq!(wrong, Doubt::Wrong("by hex: the quote does not hold FFFFFFFFFFFFFFFF as a hexadecimal number".to_string()));
    }

    #[test]
    fn a_value_in_another_unit() {
        let c = checker();
        assert!(matches!(c.by_unit(&"0.5m".into(), None, &c.quote("50 cm long".to_string())), Held::Yes));
        assert!(matches!(c.by_unit(&"0.33m".into(), Some("1cm"), &c.quote("33.2".to_string())), Held::Yes));
        assert!(!matches!(c.by_unit(&"0.33m".into(), Some("1V"), &c.quote("33".to_string())), Held::Yes));
        assert!(!matches!(c.by_unit(&"0.33m".into(), None, &c.quote("35 cm".to_string())), Held::Yes));
        assert!(!matches!(c.by_unit(&"5mV".into(), None, &c.quote("5 V".to_string())), Held::Yes));
        assert!(!matches!(c.by_unit(&"5mV".into(), Some("1mV"), &c.quote("5 V".to_string())), Held::Yes));
        assert!(matches!(c.by_unit(&"0.8mA".into(), None, &c.quote("800 µA".to_string())), Held::Yes));
        assert!(matches!(c.by_unit(&Value::Int(1_000_000), Some("1Mbit/s"), &c.quote("1".to_string())), Held::Yes));
    }

    #[test]
    fn names_in_a_quote() {
        let c = checker();
        let missing = |path: &str, value: &str, quote: &str| missing_words(path, Some(&data(value)), quote, &c.protocols);
        assert!(missing("ports.a.protocols", "[nmea, mavlink]", "NMEA-0183 and MAVLink2").is_empty());
        assert_eq!(missing("ports.a.protocols", "[nmea, ubx]", "NMEA-0183"), ["ubx"]);
        assert!(missing("ports.a.parity", "\"none\"", "115200 8N1").is_empty());
        assert_eq!(missing("ports.a.parity", "even", "8N1"), ["even"]);
        assert!(missing("ports.a.label", "even", "8N1").is_empty());
        assert_eq!(missing_words("settings.protocol", None, "x", &c.protocols), ["None"]);
    }
}
