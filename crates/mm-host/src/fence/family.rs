//! Everything below this process, and its end.
//!
//! **First stop, then kill.** A process that is killed makes room for another one, and a program that only copies itself fills that room at once. Who ends
//! the processes one after the other then races against all of them, and loses against some thousand. A stopped process makes no new one and frees no room.
//! So everything is stopped first, round after round, until nothing moves any more. Then what is there is all that there is.

use super::below::{Look, Stat, stat};
use super::news::LeftOver;
use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// So long everything is stopped again and again. Longer needs only a program whose processes wake each other; they are killed all the same then.
const STOP_LIMIT: Duration = Duration::from_secs(2);
/// A process that was not seen in one round is seen in the next, because its parent stands still by then.
const QUIET_ROUNDS: u32 = 2;
/// So many that could not be ended are named.
const NAMED: usize = 20;

/// What a clean-up has found so far. A number alone names no process: another one can have it a moment later. Number and time of birth do.
#[derive(Default)]
pub(super) struct Family {
    known: HashMap<u32, u64>,
    /// All that were sent the last signal, but for the program itself.
    pub(super) ended: u64,
}

impl Family {
    /// End everything below this process until `until`. `collect` takes in what has ended and says whether anything is left at all.
    /// What comes back could not be ended.
    pub(super) fn end(&mut self, program: u32, until: Instant, mut collect: impl FnMut() -> bool) -> Vec<LeftOver> {
        let mut killed = HashSet::new();
        loop {
            self.stop(Instant::now() + STOP_LIMIT, &mut collect);
            let there = self.round(Signal::KILL, |_| true);
            self.ended += there.iter().filter(|(process, s)| *process != program && !s.over() && killed.insert((*process, s.born))).count() as u64;
            // They end by themselves now. A look again and again would only take processor time from them
            let patience = Instant::now() + Duration::from_millis(50);
            loop {
                if !collect() {
                    return vec![];
                }
                if Instant::now() >= patience {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            if Instant::now() >= until {
                return self.left();
            }
        }
    }

    /// Until nothing below moves any more.
    fn stop(&mut self, until: Instant, collect: &mut impl FnMut() -> bool) {
        let mut quiet = 0;
        while quiet < QUIET_ROUNDS && Instant::now() < until && collect() {
            let before: HashSet<(u32, u64)> = self.known.iter().map(|(p, b)| (*p, *b)).collect();
            let stands = |s: &Stat| matches!(s.state, b'T' | b't') || s.over();
            let there = self.round(Signal::STOP, |s| !stands(s));
            // Two kinds do not look stopped and do not move either, once they got the signal: who waits for Linux itself ("D"), for a stopped child
            // for example; and one whose first thread has ended, because only that one is seen here
            let hidden = |s: &Stat| matches!(s.state, b'D' | b'Z' | b'X');
            let quiet_now = there.iter().all(|(process, s)| before.contains(&(*process, s.born)) && (stands(s) || hidden(s)));
            quiet = if quiet_now { quiet + 1 } else { 0 };
        }
    }

    /// One look at the whole family. Each one that is `meant` gets the signal. Back comes each as it was before that.
    fn round(&mut self, signal: Signal, meant: impl Fn(&Stat) -> bool) -> Vec<(u32, Stat)> {
        let me = std::process::id();
        let known = std::mem::take(&mut self.known);
        let mut there: Vec<(u32, Stat)> = vec![];
        let look = Look::new();
        let mut next = look.children(me, None);
        while let Some(process) = next.pop() {
            if self.known.contains_key(&process) {
                continue;
            }
            let Some(handle) = Pid::from_raw(process as i32).and_then(|p| pidfd_open(p, PidfdFlags::empty()).ok()) else { continue };
            // From here on the number is judged by what it names now, and the signal goes to the handle, which was there before
            let Some(s) = stat(process) else { continue };
            // Is the one that has this number now one of ours? It is if its parent is this process, or one that we know and that is still the same
            let parent_is_ours = s.parent == me || self.known.get(&s.parent).is_some_and(|born| stat(s.parent).is_some_and(|p| p.born == *born));
            if known.get(&process) != Some(&s.born) && !parent_is_ours {
                continue;
            }
            if meant(&s) {
                // An error: it has just ended
                let _ = pidfd_send_signal(&handle, signal);
            }
            self.known.insert(process, s.born);
            next.extend(look.children(process, Some(s.threads)));
            there.push((process, s));
        }
        there
    }

    fn left(&mut self) -> Vec<LeftOver> {
        let left = self.round(Signal::KILL, |_| true);
        left.into_iter().filter(|(_, s)| !s.over()).map(|(process, s)| LeftOver { process, name: s.name }).collect()
    }
}

/// The first of them, as they stand in a report.
pub(super) fn named(mut left: Vec<LeftOver>) -> Vec<LeftOver> {
    left.truncate(NAMED);
    left
}
