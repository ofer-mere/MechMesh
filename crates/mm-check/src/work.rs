//! How much work a check may be.
//!
//! The size of a file says little about the work that it needs: 10,000 radios on one air link are a small file with
//! 50,000,000 pairs. So the work is counted in steps, and above a limit the check ends with one error. It is a count
//! and never a clock: the same project gives the same findings on every PC.

use std::cell::{Cell, RefCell};

/// So many steps one project may need, and all its libraries together as many again.
///
/// One step is one comparison of two values or groups of values, or one character of a quote that is read.
pub const WORK_LIMIT: u64 = 100_000_000;

/// To look at one thing with all rules for it, such as a port on a link or an event, is about as much work as so many comparisons.
const LOOK: usize = 50;

/// What the steps are counted for.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Budget {
    Project,
    Libraries,
}

/// The steps of one check.
#[derive(Debug)]
pub(crate) struct Work {
    /// The limit for a project. Only tests change it.
    of_project: u64,
    /// The limit for libraries. Only tests change it.
    of_libraries: u64,
    /// The one that counts now.
    limit: Cell<u64>,
    used: Cell<u64>,
    /// What is checked now, such as "the link X", and the steps that were used before it.
    now: RefCell<(String, u64)>,
    /// What needed the most steps, and how many.
    largest: RefCell<(String, u64)>,
}

impl Work {
    pub(crate) fn new(of_project: u64, of_libraries: u64) -> Work {
        Work { of_project, of_libraries, limit: Cell::new(of_project), used: Cell::new(0), now: RefCell::default(), largest: RefCell::default() }
    }

    /// Count from 0 again, for something else.
    pub(crate) fn restart(&self, budget: Budget) {
        self.limit.set(match budget {
            Budget::Project => self.of_project,
            Budget::Libraries => self.of_libraries,
        });
        self.used.set(0);
        self.now.take();
        self.largest.take();
    }

    /// From here on the steps belong to this part of the check.
    pub(crate) fn begin(&self, what: impl FnOnce() -> String) {
        self.close();
        self.now.replace((what(), self.used.get()));
    }

    fn close(&self) {
        let (what, from) = self.now.take();
        let steps = self.used.get() - from;
        if !what.is_empty() && steps > self.largest.borrow().1 {
            self.largest.replace((what, steps));
        }
    }

    /// Count the work of looking at so many things with all rules for them. Is there still room for it?
    pub(crate) fn look(&self, things: usize) -> bool {
        self.spend(things.saturating_mul(LOOK))
    }

    /// Count so many steps. Is there still room for them?
    pub(crate) fn spend(&self, steps: usize) -> bool {
        self.used.set(self.used.get().saturating_add(steps as u64));
        !self.is_over()
    }

    pub(crate) fn is_over(&self) -> bool {
        self.used.get() > self.limit.get()
    }

    pub(crate) fn used(&self) -> u64 {
        self.used.get()
    }

    /// The message, if the check needed more than the limit. It names what needed the most steps.
    pub(crate) fn too_much(&self, of: &str) -> Option<String> {
        self.close();
        let largest = self.largest.borrow();
        let part = if largest.0.is_empty() { String::new() } else { format!("; the largest part of it is {}", largest.0) };
        self.is_over().then(|| format!("{of} needs more work than MechMesh allows{part}. The rest was not checked"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_largest_part_is_named() {
        let work = Work::new(10, 5);
        assert_eq!(work.too_much("x"), None);
        work.begin(|| "the link a".to_string());
        assert!(work.spend(6));
        work.begin(|| "the link b".to_string());
        assert!(work.spend(4), "exactly the limit is allowed");
        assert_eq!(work.too_much("this project"), None);
        assert!(!work.spend(1));
        assert_eq!(work.too_much("this project").unwrap(), "this project needs more work than MechMesh allows; the largest part of it is the link a. The rest was not checked");
        work.restart(Budget::Libraries);
        assert!(!work.is_over());
        assert_eq!(work.used(), 0);
        assert!(!work.spend(6), "libraries have a limit of their own");
    }
}
