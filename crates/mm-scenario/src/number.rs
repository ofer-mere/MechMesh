//! Numbers of every kind, compared and subtracted exactly, and printed for a person.

use mm_contract::{Number, Value, Whole};
use mm_types::{ExactDecimal, Time};
use std::cmp::Ordering;
use std::fmt::Write;

/// How many valid digits a sentence shows at most.
const SHOWN: usize = 15;

/// A decimal number of any length: `0.d1 d2 d3 ... * 10^point`. The first and the last digit are never 0, and 0 itself has no digits, so equal
/// numbers are equal here.
///
/// A floating number reaches from 10^-324 to 10^308, and no fixed width holds the difference of two of them. It has at most some 650 digits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exact {
    negative: bool,
    digits: Vec<u8>,
    point: i32,
}

impl Exact {
    /// The number that this value counts as: for a floating number the shortest decimal that reads back to it. None: a text or a switch.
    pub fn of(value: &Value) -> Option<Exact> {
        match value {
            Value::Whole(n) => Some(Exact::read(&n.get().to_string())),
            Value::Decimal(d) => Some(Exact::read(&d.to_string())),
            Value::Number(n) => Some(Exact::read(&format!("{:e}", n.get()))),
            Value::Text(_) | Value::Switch(_) => None,
        }
    }

    /// `-12.5` or `1.25e-7`, as Rust prints numbers.
    fn read(text: &str) -> Exact {
        let (negative, text) = text.strip_prefix('-').map_or((false, text), |rest| (true, rest));
        let (digits, power) = text.split_once('e').unwrap_or((text, "0"));
        let (whole, part) = digits.split_once('.').unwrap_or((digits, ""));
        let point = whole.len() as i32 + power.parse::<i32>().unwrap_or(0);
        Exact::new(negative, whole.bytes().chain(part.bytes()).map(|c| c - b'0').collect(), point)
    }

    fn new(negative: bool, mut digits: Vec<u8>, mut point: i32) -> Exact {
        let zeros = digits.iter().take_while(|d| **d == 0).count();
        digits.drain(..zeros);
        point -= zeros as i32;
        while digits.last() == Some(&0) {
            digits.pop();
        }
        if digits.is_empty() { Exact { negative: false, digits, point: 0 } } else { Exact { negative, digits, point } }
    }

    fn negated(mut self) -> Exact {
        self.negative = !self.negative && !self.digits.is_empty();
        self
    }

    /// Without the signs. Neither ends in 0, so the digits are in the order of a dictionary.
    fn larger(&self, other: &Exact) -> Ordering {
        match (self.digits.is_empty(), other.digits.is_empty()) {
            (false, false) => self.point.cmp(&other.point).then_with(|| self.digits.cmp(&other.digits)),
            (none, other) => other.cmp(&none),
        }
    }

    pub fn minus(&self, other: &Exact) -> Exact {
        self.plus(&other.clone().negated())
    }

    pub fn plus(&self, other: &Exact) -> Exact {
        if self.digits.is_empty() {
            return other.clone();
        }
        if other.digits.is_empty() {
            return self.clone();
        }
        let (big, small) = if self.larger(other).is_ge() { (self, other) } else { (other, self) };
        // One place more in front, for what is carried
        let point = big.point + 1;
        let below = |n: &Exact| n.digits.len() as i32 - n.point;
        let places = (point + below(big).max(below(small))) as usize;
        let digit = |n: &Exact, i: usize| usize::try_from(i as i32 - (point - n.point)).ok().and_then(|i| n.digits.get(i)).map_or(0, |d| i16::from(*d));
        let sign = if big.negative == small.negative { 1 } else { -1 };
        let (mut digits, mut carried) = (vec![0; places], 0);
        for i in (0..places).rev() {
            let sum = digit(big, i) + sign * digit(small, i) + carried;
            carried = sum.div_euclid(10);
            digits[i] = sum.rem_euclid(10) as u8;
        }
        Exact::new(big.negative, digits, point)
    }

    /// `self * k / 100`.
    pub fn hundredths(&self, k: u8) -> Exact {
        let mut carried = 0;
        let mut digits: Vec<u8> = vec![0; self.digits.len() + 3];
        for (i, place) in digits.iter_mut().enumerate().rev() {
            let product = carried + i.checked_sub(3).map_or(0, |i| u16::from(self.digits[i]) * u16::from(k));
            *place = (product % 10) as u8;
            carried = product / 10;
        }
        Exact::new(self.negative, digits, self.point + 3 - 2)
    }

    /// To this many valid digits, half away from zero.
    fn rounded(&self, valid: usize) -> Exact {
        let Some(next) = self.digits.get(valid) else { return self.clone() };
        let kept = Exact::new(self.negative, self.digits[..valid].to_vec(), self.point);
        if *next < 5 {
            return kept;
        }
        kept.plus(&Exact { negative: self.negative, digits: vec![1], point: self.point + 1 - valid as i32 })
    }

    /// To a whole number, half away from zero. None: beyond what a [`Whole`] holds.
    pub fn whole(&self) -> Option<Value> {
        // 0.05 has its point before its first digit: then not even the first place after the point is at least 5
        let whole = match usize::try_from(self.point) {
            Ok(before) => self.rounded(before),
            Err(_) => return Some(Value::from(0u32)),
        };
        let n = whole.digits.iter().chain(std::iter::repeat(&0)).take(usize::try_from(whole.point).ok()?.min(18));
        let n = n.fold(0i64, |n, d| n * 10 + i64::from(*d));
        (whole.point <= 18).then(|| Whole::try_from(if whole.negative { -n } else { n }).ok().map(Value::Whole))?
    }

    /// As a decimal, if it can be kept without rounding.
    pub fn decimal(&self) -> Option<Value> {
        ExactDecimal::parse(&self.scientific()).ok().map(Value::Decimal)
    }

    /// As a decimal with as many digits as one can hold.
    pub fn nearest_decimal(&self) -> Option<Value> {
        const HELD: i32 = 28;
        match usize::try_from((self.point + HELD).min(HELD)) {
            Ok(valid) => self.rounded(valid).decimal(),
            Err(_) => Exact::read("0").decimal(),
        }
    }

    /// The nearest floating number. None: beyond the largest one.
    pub fn floating(&self) -> Option<Value> {
        self.scientific().parse::<f64>().ok().and_then(|n| Number::try_from(n).ok()).map(Value::Number)
    }

    fn scientific(&self) -> String {
        let digits: String = self.digits.iter().map(|d| char::from(b'0' + d)).collect();
        let sign = if self.negative { "-" } else { "" };
        match digits.split_at_checked(1) {
            None => "0".into(),
            Some((first, "")) => format!("{sign}{first}e{}", self.point - 1),
            Some((first, rest)) => format!("{sign}{first}.{rest}e{}", self.point - 1),
        }
    }

    /// This number in a unit of this size, as a person reads it: exactly if it ends within 15 valid digits, else rounded to them. So only 0 is
    /// ever shown as 0.
    pub fn shown_in(&self, size: ExactDecimal) -> String {
        // The size is a whole number below 2^96 and a power of ten. Long division, one digit after the other: the rest stays below the size
        let (by, scale) = (size.get().mantissa().unsigned_abs(), size.get().scale() as i32);
        if by == 0 {
            return self.shown();
        }
        let (mut digits, mut rest, mut place) = (vec![], 0u128, 0);
        while digits.len() <= SHOWN && (place < self.digits.len() || rest > 0) {
            rest = rest * 10 + self.digits.get(place).map_or(0, |d| u128::from(*d));
            place += 1;
            let digit = (rest / by) as u8;
            rest %= by;
            if digit > 0 || !digits.is_empty() {
                digits.push(digit);
            }
        }
        // The last digit that was made stands at this place
        let point = self.point + scale - place as i32 + digits.len() as i32;
        Exact::new(self.negative, digits, point).shown()
    }

    /// As a person reads it, with at most 15 valid digits. Very large and very small numbers have a power of ten.
    pub fn shown(&self) -> String {
        let n = self.rounded(SHOWN);
        if n.digits.is_empty() || !(-5..=21).contains(&n.point) { n.scientific() } else { n.plain() }
    }

    /// With all digits and without a power of ten.
    fn plain(&self) -> String {
        let mut text = String::from(if self.negative { "-" } else { "" });
        let digit = |i: i32| usize::try_from(i).ok().and_then(|i| self.digits.get(i)).map_or('0', |d| char::from(b'0' + d));
        if self.point <= 0 {
            text.push('0');
        }
        text.extend((0..self.point).map(digit));
        if (self.digits.len() as i32) > self.point {
            text.push('.');
            text.extend((self.point..self.digits.len() as i32).map(digit));
        }
        text
    }
}

impl PartialOrd for Exact {
    fn partial_cmp(&self, other: &Exact) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Exact {
    fn cmp(&self, other: &Exact) -> Ordering {
        match (self.negative, other.negative) {
            (false, false) => self.larger(other),
            (true, true) => other.larger(self),
            (one, other) => other.cmp(&one),
        }
    }
}

/// How two values compare. Two texts or two switches are equal or not; None: they are different, and neither is the larger one.
pub fn compare(a: &Value, b: &Value) -> Option<Ordering> {
    match (a, b) {
        (Value::Whole(a), Value::Whole(b)) => Some(a.cmp(b)),
        _ => match (Exact::of(a), Exact::of(b)) {
            (Some(a), Some(b)) => Some(a.cmp(&b)),
            _ => (a == b).then_some(Ordering::Equal),
        },
    }
}

/// A moment or a length of time in seconds, exactly: `5.2 s`.
pub fn seconds(ns: u64) -> String {
    let (whole, part) = (ns / 1_000_000_000, ns % 1_000_000_000);
    let mut text = whole.to_string();
    if part > 0 {
        let _ = write!(text, ".{part:09}");
        text.truncate(text.trim_end_matches('0').len());
    }
    text + " s"
}

/// A moment in seconds.
pub fn at(t: Time) -> String {
    seconds(t.ns())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(text: &str) -> Exact {
        Exact::read(text)
    }

    fn size(text: &str) -> ExactDecimal {
        ExactDecimal::parse(text).unwrap()
    }

    #[test]
    fn sums_and_differences() {
        for (a, b, sum, difference) in [
            ("0.1", "0.2", "0.3", "-0.1"),
            ("99", "1", "100", "98"),
            ("-5", "5", "0", "-10"),
            ("1000", "0.001", "1000.001", "999.999"),
            ("0", "-7", "-7", "7"),
            ("-0.5", "-0.25", "-0.75", "-0.25"),
            ("1e-7", "1e7", "10000000.0000001", "-9999999.9999999"),
        ] {
            assert_eq!(n(a).plus(&n(b)), n(sum), "{a} + {b}");
            assert_eq!(n(b).plus(&n(a)), n(sum), "{b} + {a}");
            assert_eq!(n(a).minus(&n(b)), n(difference), "{a} - {b}");
        }
        // The whole reach of floating numbers
        let (large, small) = (n("1e308"), n("5e-324"));
        let sum = large.plus(&small);
        assert_eq!((sum.digits.len(), sum.minus(&large)), (633, small));
    }

    /// Against whole numbers, which the processor adds and compares.
    #[test]
    fn as_whole_numbers_do() {
        let mut state = 1u64;
        let mut next = || {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            i64::from((state >> 33) as i32) >> (state % 31)
        };
        for _ in 0..20_000 {
            let (a, b) = (next() - (1 << 20), next() - (1 << 10));
            let (x, y) = (n(&a.to_string()), n(&b.to_string()));
            assert_eq!(x.plus(&y), n(&(a + b).to_string()), "{a} + {b}");
            assert_eq!(x.minus(&y), n(&(a - b).to_string()), "{a} - {b}");
            assert_eq!(x.cmp(&y), a.cmp(&b), "{a} and {b}");
            let k = (b.unsigned_abs() % 101) as u8;
            let product = i128::from(a) * i128::from(k);
            assert_eq!(x.hundredths(k), n(&format!("{product}e-2")), "{a} * {k} / 100");
            let half_up = (product.abs() + 50) / 100 * product.signum();
            assert_eq!(x.hundredths(k).whole(), Value::try_from(half_up as i64).ok(), "{product} / 100 as a whole number");
        }
    }

    #[test]
    fn whole_numbers_and_their_limits() {
        for (text, whole) in [("0.5", 1i64), ("-0.5", -1), ("0.49999", 0), ("0.05", 0), ("0.0999", 0), ("2.5", 3), ("-1.4", -1), ("99.5", 100), ("9007199254740992", 1 << 53)] {
            assert_eq!(n(text).whole(), Value::try_from(whole).ok(), "{text}");
        }
        for text in ["9007199254740993", "1e18", "1e300", "-1e19"] {
            assert_eq!(n(text).whole(), None, "{text}");
        }
    }

    #[test]
    fn the_order() {
        let rising = ["-1e300", "-2", "-1.5", "-1e-9", "0", "5e-324", "0.1", "0.10000000000000000001", "0.2", "1", "10", "1e22"].map(n);
        for (i, a) in rising.iter().enumerate() {
            for (j, b) in rising.iter().enumerate() {
                assert_eq!(a.cmp(b), i.cmp(&j), "{a:?} and {b:?}");
            }
        }
        assert_eq!(Exact::of(&Value::try_from(-0.0).unwrap()), Some(n("0")), "there is one 0");
    }

    #[test]
    fn what_a_person_reads() {
        for (value, by, text) in [
            ("1", "3", "0.333333333333333"),
            ("2", "3", "0.666666666666667"),
            ("-2", "3", "-0.666666666666667"),
            ("2.4", "6", "0.4"),
            ("0.05", "0.01", "5"),
            ("1500000", "1000000", "1.5"),
            ("0", "6", "0"),
            ("6e-13", "6", "1e-13"),
            ("0.00001", "1", "0.00001"),
            ("9999999999999999", "1", "10000000000000000"),
            ("123456789012345", "1", "123456789012345"),
            ("1e300", "0.001", "1e303"),
            ("70", "0.7", "100"),
            ("1", "79228162514264337593543950335", "1.26217744835362e-29"),
        ] {
            assert_eq!(n(value).shown_in(size(by)), text, "{value} in {by}");
        }
        assert_eq!([0, 5_200_000_000, 1, 70_000_000_000].map(seconds), ["0 s", "5.2 s", "0.000000001 s", "70 s"]);
    }

    #[test]
    fn decimals_of_at_most_28_digits() {
        let exact = |text| Some(Value::Decimal(size(text)));
        assert_eq!(n("0.000123").decimal(), exact("0.000123"));
        assert_eq!(n("1e-40").decimal(), None);
        let third = n("0.33333333333333333333333333333333");
        assert_eq!(third.decimal(), None);
        assert_eq!(third.nearest_decimal(), exact("0.3333333333333333333333333333"));
        assert_eq!(n("1e-40").nearest_decimal(), exact("0"));
        assert_eq!(n("0.00033333333333333333333333333333335").nearest_decimal(), exact("0.0003333333333333333333333333"));
        assert_eq!(n("2e308").floating(), None);
    }
}
