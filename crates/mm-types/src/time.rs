//! Simulated time, counts, exact decimal numbers, and rhythms.
//!
//! Time is a whole number of nanoseconds from the start of a run. A rate is an exact decimal number, and beat `k` of
//! a rhythm is computed from the start each time. A rounded period is never added up, because the error would grow.
//!
//! This is the one home of these types: the contract, the engine and the recorder use them and define no others.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::fmt;

const NS_PER_SECOND: u128 = 1_000_000_000;

/// The largest whole number that every JSON library reads exactly: 2^53.
pub const LARGEST_WHOLE: u64 = 1 << 53;

/// A moment of a run: whole nanoseconds from its start, at most 2^53 (about 104 days and 6 hours).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct Time(u64);

/// The longest run: 104 days. It is 6 hours less than [`Time::MAX`], so that what is still on its way at the end has a time too.
pub const LONGEST_RUN: Time = Time(104 * 24 * 3600 * 1_000_000_000);

/// A moment lies after [`Time::MAX`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLate;

impl fmt::Display for TooLate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a time after {LARGEST_WHOLE} ns (about 104 days) cannot be used")
    }
}
impl std::error::Error for TooLate {}

impl Time {
    pub const ZERO: Time = Time(0);
    pub const MAX: Time = Time(LARGEST_WHOLE);

    pub fn new(ns: u64) -> Result<Time, TooLate> {
        if ns <= LARGEST_WHOLE { Ok(Time(ns)) } else { Err(TooLate) }
    }

    pub const fn ns(self) -> u64 {
        self.0
    }

    /// The moment `ns` nanoseconds later.
    pub fn after(self, ns: u64) -> Result<Time, TooLate> {
        self.0.checked_add(ns).ok_or(TooLate).and_then(Time::new)
    }

    /// The same for a result of [`u128`] arithmetic.
    pub(crate) fn after_wide(self, ns: u128) -> Result<Time, TooLate> {
        u64::try_from(ns).map_err(|_| TooLate).and_then(|ns| self.after(ns))
    }
}

impl TryFrom<u64> for Time {
    type Error = TooLate;
    fn try_from(ns: u64) -> Result<Time, TooLate> {
        Time::new(ns)
    }
}
impl From<Time> for u64 {
    fn from(t: Time) -> u64 {
        t.0
    }
}

/// How many, how long or which one: a whole number from 0 to 2^53. Every whole number that travels to another program and
/// is not a [`Time`] or bounded more tightly is a `Count`, so that every JSON library reads it exactly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct Count(u64);

/// Beyond [`Count::MAX`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLarge;

impl fmt::Display for TooLarge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a whole number beyond {LARGEST_WHOLE} cannot be used, because not every program can read it exactly")
    }
}
impl std::error::Error for TooLarge {}

impl Count {
    pub const ZERO: Count = Count(0);
    pub const MAX: Count = Count(LARGEST_WHOLE);

    pub fn new(n: u64) -> Result<Count, TooLarge> {
        if n <= LARGEST_WHOLE { Ok(Count(n)) } else { Err(TooLarge) }
    }

    pub const fn get(self) -> u64 {
        self.0
    }

    pub fn plus(self, n: u64) -> Result<Count, TooLarge> {
        self.0.checked_add(n).ok_or(TooLarge).and_then(Count::new)
    }
}

impl TryFrom<u64> for Count {
    type Error = TooLarge;
    fn try_from(n: u64) -> Result<Count, TooLarge> {
        Count::new(n)
    }
}
impl From<u32> for Count {
    fn from(n: u32) -> Count {
        Count(n.into())
    }
}
impl From<Count> for u64 {
    fn from(n: Count) -> u64 {
        n.0
    }
}
impl fmt::Display for Count {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Is this text a number in the one form that messages allow?
/// `-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][-+]?[0-9]+)?`: no spaces, no `+` in front, no `nan`, no `inf`.
/// Every reader checks this before it turns the text into a number, because number readers accept more.
pub fn is_number_text(text: &str) -> bool {
    /// The length of the run of digits at the start.
    fn digits(b: &[u8]) -> usize {
        b.iter().take_while(|c| c.is_ascii_digit()).count()
    }
    let b = text.as_bytes();
    let mut b = b.strip_prefix(b"-").unwrap_or(b);
    let whole = digits(b);
    if whole == 0 || (whole > 1 && b[0] == b'0') {
        return false;
    }
    b = &b[whole..];
    if let Some(rest) = b.strip_prefix(b".") {
        let n = digits(rest);
        if n == 0 {
            return false;
        }
        b = &rest[n..];
    }
    if let [b'e' | b'E', rest @ ..] = b {
        let rest = if let [b'-' | b'+', rest @ ..] = rest { rest } else { rest };
        let n = digits(rest);
        return n > 0 && n == rest.len();
    }
    b.is_empty()
}

/// An exact decimal number: a rate, a share, or a setting of the project file. It travels as text, so nothing rounds it.
///
/// It holds up to 28 digits. Equal numbers have one written form: `0.050` becomes `0.05`, and `1e-3` becomes `0.001`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ExactDecimal(Decimal);

/// Why a text is no [`ExactDecimal`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BadDecimal {
    /// Not a number in the form of [`is_number_text`].
    NotANumber(String),
    /// A number, but it cannot be kept without rounding.
    TooManyDigits(String),
}

impl fmt::Display for BadDecimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BadDecimal::NotANumber(t) => write!(f, "{t:?} is not a decimal number like 0.05"),
            BadDecimal::TooManyDigits(t) => write!(f, "{t:?} has too many digits to be kept exactly"),
        }
    }
}
impl std::error::Error for BadDecimal {}

impl ExactDecimal {
    pub fn parse(text: &str) -> Result<ExactDecimal, BadDecimal> {
        if !is_number_text(text) {
            return Err(BadDecimal::NotANumber(text.into()));
        }
        ExactDecimal::read(text).ok_or_else(|| BadDecimal::TooManyDigits(text.into()))
    }

    /// Whole digits and a power of ten, without any step that could round. The text has the form of [`is_number_text`].
    fn read(text: &str) -> Option<ExactDecimal> {
        let (digits, power) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
        let fraction = fraction.trim_end_matches('0');
        let mut number: i128 = format!("{whole}{fraction}").parse().ok()?;
        if number == 0 {
            return Some(ExactDecimal(Decimal::ZERO));
        }
        let mut places = i64::try_from(fraction.len()).ok()?.checked_sub(power.parse().ok()?)?;
        while places > 0 && number % 10 == 0 {
            number /= 10;
            places -= 1;
        }
        while places < 0 {
            number = number.checked_mul(10)?;
            places += 1;
        }
        Decimal::try_from_i128_with_scale(number, u32::try_from(places).ok()?).ok().map(ExactDecimal)
    }

    pub fn get(self) -> Decimal {
        self.0
    }

    /// The number as `digits / 10^places`, in lowest form.
    pub(crate) fn parts(self) -> (i128, u32) {
        (self.0.mantissa(), self.0.scale())
    }
}

impl From<Decimal> for ExactDecimal {
    fn from(d: Decimal) -> ExactDecimal {
        ExactDecimal(d.normalize())
    }
}
impl TryFrom<String> for ExactDecimal {
    type Error = BadDecimal;
    fn try_from(text: String) -> Result<ExactDecimal, BadDecimal> {
        ExactDecimal::parse(&text)
    }
}
impl From<ExactDecimal> for String {
    fn from(d: ExactDecimal) -> String {
        d.to_string()
    }
}
impl fmt::Display for ExactDecimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Something that happens at a steady rate: beat `k` is at `offset + floor(k * 10^9 / rate)`, and beat 0 at the offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rhythm {
    offset: Time,
    /// The rate is `digits / scale` beats a second.
    digits: u128,
    scale: u128,
}

/// Why a rate gives no [`Rhythm`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadRate {
    NotAboveZero(ExactDecimal),
    /// Two beats would fall into one nanosecond.
    TooFast(ExactDecimal),
    /// More than 13 digits after the point.
    TooFine(ExactDecimal),
}

impl fmt::Display for BadRate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BadRate::NotAboveZero(r) => write!(f, "a rate of {r} Hz never happens. It must be above 0"),
            BadRate::TooFast(r) => write!(f, "a rate of {r} Hz is too fast. At most 1000000000 Hz can be simulated"),
            BadRate::TooFine(r) => write!(f, "the rate {r} Hz has more than 13 digits after the point"),
        }
    }
}
impl std::error::Error for BadRate {}

impl Rhythm {
    pub fn new(rate: ExactDecimal, offset: Time) -> Result<Rhythm, BadRate> {
        let (digits, places) = rate.parts();
        if digits <= 0 {
            return Err(BadRate::NotAboveZero(rate));
        }
        if rate.get() > Decimal::from(NS_PER_SECOND as u64) {
            return Err(BadRate::TooFast(rate));
        }
        // 2^53 beats * 10^9 ns * 10^13 is the largest product, and it fits into 128 bits.
        if places > 13 {
            return Err(BadRate::TooFine(rate));
        }
        Ok(Rhythm { offset, digits: digits.unsigned_abs(), scale: 10u128.pow(places) })
    }

    /// The moment of beat `k`. None: this run has no such beat, because it would lie after [`Time::MAX`], and no run gets
    /// there. That is no error: beat 1 of an honest rate of 0.00000001 Hz comes after three years. A part whose rhythm
    /// answers None asks for no further wake time (`Next::OnlyOnArrival`). Never unwrap it.
    pub fn beat(&self, k: u64) -> Option<Time> {
        if k > LARGEST_WHOLE {
            return None; // beats are at least 1 ns apart
        }
        self.offset.after_wide(u128::from(k) * NS_PER_SECOND * self.scale / self.digits).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(t: &str) -> ExactDecimal {
        ExactDecimal::parse(t).unwrap()
    }
    fn beats(rate: &str, offset: u64, k: &[u64]) -> Vec<u64> {
        let r = Rhythm::new(dec(rate), Time::new(offset).unwrap()).unwrap();
        k.iter().map(|k| r.beat(*k).unwrap().ns()).collect()
    }

    #[test]
    fn beats_at_three_hertz() {
        let expected = [0, 333_333_333, 666_666_666, 1_000_000_000, 333_333_333_333];
        assert_eq!(beats("3", 0, &[0, 1, 2, 3, 1000]), expected);
        assert_eq!(beats("3", 7, &[0, 1, 2, 3, 1000]), expected.map(|t| t + 7));
    }

    #[test]
    fn beats_of_decimal_rates_and_the_limits() {
        assert_eq!(beats("0.1", 0, &[1, 3]), [10_000_000_000, 30_000_000_000]);
        assert_eq!(beats("1.5", 0, &[1, 2, 3]), [666_666_666, 1_333_333_333, 2_000_000_000]);
        assert_eq!(beats("1000000000", 0, &[1, LARGEST_WHOLE]), [1, LARGEST_WHOLE]);
        assert_eq!(beats("999999999.9999999999999", 0, &[LARGEST_WHOLE - 1]), [LARGEST_WHOLE - 1]);
        for (rate, text) in [("0", "above 0"), ("-1", "above 0"), ("1000000000.1", "too fast"), ("0.00000000000001", "13 digits")] {
            let said = Rhythm::new(dec(rate), Time::ZERO).unwrap_err().to_string();
            assert!(said.contains(text), "{rate}: {said}");
        }
    }

    #[test]
    fn a_slow_rhythm_has_no_further_beat() {
        let slow = Rhythm::new(dec("0.00000001"), Time::new(7).unwrap()).unwrap();
        assert_eq!([slow.beat(0), slow.beat(1)], [Some(Time::new(7).unwrap()), None]);
        let slowest = Rhythm::new(dec("0.0000000000001"), Time::ZERO).unwrap();
        assert_eq!([slowest.beat(LARGEST_WHOLE), slowest.beat(u64::MAX)], [None, None]);
        let fastest = Rhythm::new(dec("1000000000"), Time::ZERO).unwrap();
        assert_eq!([fastest.beat(LARGEST_WHOLE), fastest.beat(LARGEST_WHOLE + 1)], [Some(Time::MAX), None]);
    }

    #[test]
    fn counts_have_an_end() {
        assert_eq!(Count::new(LARGEST_WHOLE), Ok(Count::MAX));
        assert_eq!(Count::new(LARGEST_WHOLE + 1), Err(TooLarge));
        assert_eq!([Count::from(2).plus(3), Count::MAX.plus(1), Count::from(1).plus(u64::MAX)], [Ok(Count::from(5)), Err(TooLarge), Err(TooLarge)]);
    }

    #[test]
    fn time_has_an_end() {
        assert_eq!(Time::new(LARGEST_WHOLE), Ok(Time::MAX));
        assert_eq!(Time::new(LARGEST_WHOLE + 1), Err(TooLate));
        assert_eq!(Time::MAX.after(1), Err(TooLate));
        assert_eq!(Time::ZERO.after(u64::MAX), Err(TooLate));
        assert_eq!(Time::MAX.ns() - LONGEST_RUN.ns(), 21_599_254_740_992);
    }

    #[test]
    fn the_form_of_a_number() {
        for good in ["0", "-0", "-0.0", "10", "0.05", "1e22", "1e-07", "1E+3", "1.5e10"] {
            assert!(is_number_text(good), "{good}");
        }
        for bad in ["", "-", "+1", "01", "-01", ".5", "1.", "1.e3", "1e", "1e+", "1_000", " 1", "1 ", "1\n", "nan", "NaN", "inf", "-inf", "0x10", "1e5x", "1,5", "\u{661}"] {
            assert!(!is_number_text(bad), "{bad:?}");
        }
    }

    #[test]
    fn exact_decimals_have_one_form_and_never_round() {
        for (text, form) in
            [("0.050", "0.05"), ("5", "5"), ("100", "100"), ("1e-3", "0.001"), ("1.50e1", "15"), ("-0.0", "0"), ("0e999999", "0"), ("7.9e28", "79000000000000000000000000000")]
        {
            assert_eq!(dec(text).to_string(), form, "{text}");
        }
        assert_eq!(ExactDecimal::from(Decimal::new(500, 4)), dec("0.05"));
        for text in ["0.00000000000000000000000000001", "1e29", "1e-29", "1e99999999999999999999", "123456789012345678901234567890.1"] {
            assert_eq!(ExactDecimal::parse(text), Err(BadDecimal::TooManyDigits(text.into())));
        }
        assert_eq!(ExactDecimal::parse("5%"), Err(BadDecimal::NotANumber("5%".into())));
    }
}
