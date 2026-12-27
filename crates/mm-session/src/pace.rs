//! How simulated time follows real time. Nothing here waits or reads a clock: the caller gives the real time.
//!
//! The next instant has a moment in real time at which it is due, counted from one common start. So small delays of the PC do not add up.

use crate::lines::Speed;
use mm_types::Time;
use std::time::{Duration, Instant};

/// How far a run may fall behind and still catch up. If it is later than this, the plan begins anew from here. Otherwise a run that stood still
/// for a minute would rush through the minute after it. The number is a choice.
const CATCHES_UP: Duration = Duration::from_millis(250);

/// The plan of a run: where simulated time stands, and how fast it goes from there.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pace {
    speed: Speed,
    /// Simulated nanoseconds at `since`. They only decide when to wait, so rounding changes no recording.
    from: f64,
    /// None: time stands still.
    since: Option<Instant>,
}

/// The last and the next instant: simulated time lies between them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Between {
    pub last: Time,
    pub next: Time,
}

fn ns(t: Time) -> f64 {
    t.ns() as f64
}

impl Pace {
    /// At time 0, standing still.
    pub fn new(speed: Speed) -> Pace {
        Pace { speed, from: 0.0, since: None }
    }

    pub fn speed(&self) -> Speed {
        self.speed
    }

    /// Where simulated time stands now, in nanoseconds. It never passes an instant that was not worked through.
    pub fn position(&self, now: Instant, at: Between) -> f64 {
        let position = match (self.speed, self.since) {
            (Speed::Times(times), Some(since)) => self.from + now.duration_since(since).as_nanos() as f64 * times.get(),
            (Speed::Times(_), None) => self.from,
            (Speed::Max, _) => ns(at.last),
        };
        position.clamp(ns(at.last), ns(at.next).max(ns(at.last)))
    }

    pub fn go(&mut self, now: Instant, at: Between) {
        (self.from, self.since) = (self.position(now, at), Some(now));
    }

    pub fn stand(&mut self, now: Instant, at: Between) {
        (self.from, self.since) = (self.position(now, at), None);
    }

    pub fn set(&mut self, speed: Speed, now: Instant, at: Between) {
        self.from = self.position(now, at);
        self.since = self.since.map(|_| now);
        self.speed = speed;
    }

    /// How long to wait until the next instant is due. Zero: now.
    pub fn wait(&mut self, now: Instant, at: Between) -> Duration {
        let (Speed::Times(times), Some(since)) = (self.speed, self.since) else { return Duration::ZERO };
        // At most 9e15 ns / 0.0001, which a Duration can hold
        let whole = Duration::from_secs_f64((ns(at.next) - self.from).max(0.0) / times.get() / 1e9);
        let passed = now.duration_since(since);
        if passed > whole + CATCHES_UP {
            (self.from, self.since) = (ns(at.next), Some(now));
        }
        whole.saturating_sub(passed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;
    fn at(last: u64, next: u64) -> Between {
        Between { last: Time::new(last * MS).unwrap(), next: Time::new(next * MS).unwrap() }
    }
    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn delays_do_not_add_up() {
        let t = Instant::now();
        let mut pace = Pace::new(Speed::times(2.0).unwrap());
        pace.go(t, at(0, 0));
        assert_eq!(pace.wait(t, at(0, 0)), ms(0));
        // Each instant is worked through 10 ms too late, and the next one is due as if it had not been
        for n in 0..50 {
            assert_eq!(pace.wait(t + ms(50 * n + 10), at(100 * n, 100 * n + 100)), ms(40), "{n}");
        }
    }

    #[test]
    fn a_long_delay_is_not_made_up() {
        let t = Instant::now();
        let mut pace = Pace::new(Speed::REAL_TIME);
        pace.go(t, at(0, 100));
        // 240 ms late: it catches up. 60 s late: from there on
        assert_eq!((pace.wait(t + ms(340), at(0, 100)), pace.wait(t + ms(340), at(100, 200)), pace.wait(t + ms(340), at(200, 400))), (ms(0), ms(0), ms(60)));
        assert_eq!(pace.wait(t + ms(60_000), at(200, 400)), ms(0));
        assert_eq!(pace.wait(t + ms(60_000), at(400, 500)), ms(100));
    }

    #[test]
    fn a_pause_and_another_speed_keep_the_place_between_two_instants() {
        let t = Instant::now();
        let mut pace = Pace::new(Speed::REAL_TIME);
        let gap = at(0, 1000);
        pace.go(t, gap);
        pace.stand(t + ms(400), gap);
        assert_eq!(pace.position(t + ms(9000), gap), 400e6);
        pace.go(t + ms(9000), gap);
        assert_eq!(pace.wait(t + ms(9000), gap), ms(600));
        pace.set(Speed::times(0.5).unwrap(), t + ms(9100), gap);
        assert_eq!(pace.wait(t + ms(9100), gap), ms(1000));
        pace.set(Speed::Max, t + ms(9100), gap);
        assert_eq!(pace.wait(t + ms(9100), gap), ms(0));
        // A step went to 700 ms while time stood still
        pace.stand(t + ms(9100), gap);
        pace.set(Speed::REAL_TIME, t + ms(9100), at(700, 1000));
        pace.go(t + ms(9200), at(700, 1000));
        assert_eq!(pace.wait(t + ms(9200), at(700, 1000)), ms(300));
    }

    #[test]
    fn the_slowest_speed_and_the_longest_time() {
        let t = Instant::now();
        let mut pace = Pace::new(Speed::times(0.0001).unwrap());
        let all = Between { last: Time::ZERO, next: Time::MAX };
        pace.go(t, all);
        assert!(pace.wait(t, all) > Duration::from_secs(80_000_000_000));
    }
}
