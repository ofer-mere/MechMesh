//! Sending the same thing again and again. One block for all parts that do it, so that they agree about the first moment, a restart and a
//! moment that was passed over.

use mm_types::{Rhythm, Time};

/// The moments of a rhythm, as long as they are before `until`. **The first beat is at the beginning itself,** as for `every` of the Python helper.
/// Each beat is computed from the beginning and never from the last one, so nothing is ever added up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cyclic {
    beats: Beats,
    until: Option<Time>,
    /// The number of the next beat.
    k: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Beats {
    /// `begin + k * period`
    Period { begin: Time, period: Time },
    /// So many a second. Its period need not be a whole number of nanoseconds.
    Rate(Rhythm),
}

impl Cyclic {
    /// `begin`: for a part's own rhythm [`Start::at`](mm_contract::Start::at) + [`Start::start_offset`](mm_contract::Start::start_offset).
    /// None: a period of 0 has no moments.
    pub fn new(begin: Time, period: Time, until: Option<Time>) -> Option<Cyclic> {
        (period > Time::ZERO).then_some(Cyclic { beats: Beats::Period { begin, period }, until, k: 0 })
    }

    /// With the beats of this rhythm, which knows its beginning, and without an end.
    pub fn at_rate(rhythm: Rhythm) -> Cyclic {
        Cyclic { beats: Beats::Rate(rhythm), until: None, k: 0 }
    }

    fn beat(&self, k: u64) -> Option<Time> {
        match &self.beats {
            Beats::Period { begin, period } => begin.after(k.checked_mul(period.ns())?).ok(),
            Beats::Rate(rhythm) => rhythm.beat(k),
        }
    }

    /// The next moment. None: there is no further one.
    pub fn next(&self) -> Option<Time> {
        self.beat(self.k).filter(|beat| self.until.is_none_or(|until| *beat < until))
    }

    /// Is a beat due at `now`? Then the next call of [`Cyclic::next`] gives a later one. A beat that was passed over is not made up for.
    pub fn take(&mut self, now: Time) -> bool {
        match self.next() {
            Some(beat) if beat <= now => {
                self.k = self.beats_up_to(now);
                self.beat(self.k - 1) == Some(now) && self.until.is_none_or(|until| now < until)
            }
            _ => false,
        }
    }

    /// How many beats lie at `now` or before it, whether somebody took them or not, and whatever `until` says.
    pub fn beats_up_to(&self, now: Time) -> u64 {
        let is_later = |k: u64| self.beat(k).is_none_or(|beat| beat > now);
        // The first beat that is later lies in `from..=to`. Beats are at least 1 ns apart, so the doubling ends soon
        let (mut from, mut to) = (0, 1);
        while !is_later(to) {
            (from, to) = (to, to * 2);
        }
        while from < to {
            let middle = from + (to - from) / 2;
            if is_later(middle) { to = middle } else { from = middle + 1 }
        }
        from
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mm_types::ExactDecimal;

    fn t(ns: u64) -> Time {
        Time::new(ns).unwrap()
    }

    /// Takes every beat, called only when it asked for it.
    fn all(mut c: Cyclic, end: u64) -> Vec<u64> {
        let mut seen = vec![];
        while let Some(now) = c.next().filter(|now| now.ns() <= end) {
            assert!(c.take(now) && !c.take(now), "once for each beat");
            seen.push(now.ns());
        }
        seen
    }

    #[test]
    fn the_first_beat_is_at_the_beginning_and_until_is_not_included() {
        assert_eq!(all(Cyclic::new(t(5), t(10), Some(t(35))).unwrap(), 1000), [5, 15, 25]);
        assert_eq!(all(Cyclic::new(t(5), t(10), Some(t(36))).unwrap(), 1000), [5, 15, 25, 35]);
        assert_eq!(all(Cyclic::new(t(5), t(10), Some(t(5))).unwrap(), 1000), [0; 0]);
        assert_eq!(all(Cyclic::new(t(5), t(10), None).unwrap(), 30), [5, 15, 25]);
        assert_eq!(Cyclic::new(t(5), t(0), None), None);
    }

    #[test]
    fn a_rate_whose_period_is_no_whole_number() {
        let rate = |hz| Cyclic::at_rate(Rhythm::new(ExactDecimal::parse(hz).unwrap(), t(7)).unwrap());
        assert_eq!(all(rate("3"), 1_000_000_007), [7, 333_333_340, 666_666_673, 1_000_000_007]);
        assert_eq!([6, 7, 333_333_339, 333_333_340].map(|now| rate("3").beats_up_to(t(now))), [0, 1, 1, 2]);
        // Beat 1 lies after the longest possible run
        assert_eq!(rate("0.00000001").beats_up_to(Time::MAX), 1);
        assert_eq!(rate("1000000000").beats_up_to(Time::MAX), Time::MAX.ns() - 6);
    }

    #[test]
    fn what_was_passed_over_is_not_made_up_for() {
        let mut c = Cyclic::new(t(0), t(10), None).unwrap();
        assert!(!c.take(t(25)), "20 is over, and 25 is no beat");
        assert_eq!(c.next(), Some(t(30)));
        assert!(c.take(t(50)));
        assert_eq!(c.next(), Some(t(60)));
        assert_eq!(Cyclic::new(t(1), Time::MAX, None).unwrap().beats_up_to(Time::MAX), 1);
    }
}
