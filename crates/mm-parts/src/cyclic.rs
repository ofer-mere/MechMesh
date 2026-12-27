//! Sending the same thing again and again. One block for all parts that do it, so that they agree about the first moment, a restart and a
//! change of the rate.
//!
//! Not built yet.

// This line goes away with the first user
#![allow(dead_code)]

use mm_types::Time;

/// The moments `begin + k * period` for k = 0, 1, 2 and so on, as long as they are before `until`. **The first beat is at `begin` itself,** as for
/// `every` of the Python helper.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cyclic {
    begin: Time,
    period: Time,
    until: Option<Time>,
    /// The next k.
    k: u64,
}

impl Cyclic {
    /// `begin`: for a part's own rhythm [`Start::at`](mm_contract::Start::at) + [`Start::start_offset`](mm_contract::Start::start_offset).
    /// `period` is more than 0.
    pub fn new(begin: Time, period: Time, until: Option<Time>) -> Cyclic {
        Cyclic { begin, period, until, k: 0 }
    }

    /// The next moment, computed from the beginning and never from the last one. None: there is no further one.
    pub fn next(&self) -> Option<Time> {
        todo!("milestone 3, the package of the parts")
    }

    /// Is it due at `now`? Then the next call of [`Cyclic::next`] gives a later one. A moment that was passed over is not made up for.
    pub fn take(&mut self, _now: Time) -> bool {
        todo!("milestone 3, the package of the parts")
    }
}
