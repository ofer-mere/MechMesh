//! Which processes stand below this one. It has taken over every process there that has lost its parent, so the way up from each of them ends here.
//!
//! A process number can go to another process as soon as its owner has ended and was collected. So a number is judged only while a handle of the process (a "pidfd")
//! is open, and the signal goes to the handle.

use rustix::io::Errno;
use rustix::process::{Pid, PidfdFlags, pidfd_open, pidfd_send_signal};
use std::fs;

pub(super) struct Stat {
    pub(super) name: String,
    /// `R` runs, `T` is stopped, `Z` has ended and waits for its parent.
    pub(super) state: u8,
    pub(super) parent: u32,
    pub(super) threads: u64,
    /// When it was started. Together with its number that names a process.
    pub(super) born: u64,
}

impl Stat {
    /// Nothing of it runs any more. The first thread can end alone, and the others run on below its number.
    pub(super) fn over(&self) -> bool {
        matches!(self.state, b'Z' | b'X') && self.threads <= 1
    }
}

/// `/proc/N/stat`, whose second field is a name with anything in it, so the fields are counted from the last bracket on.
pub(super) fn stat(process: u32) -> Option<Stat> {
    let text = fs::read(format!("/proc/{process}/stat")).ok()?;
    let end = text.iter().rposition(|b| *b == b')')?;
    let name = text.get(text.iter().position(|b| *b == b'(')? + 1..end)?;
    let after = &text[end + 1..];
    let fields: Vec<&str> = std::str::from_utf8(after).ok()?.split_whitespace().collect();
    let number = |field: usize| fields.get(field - 3)?.parse().ok();
    Some(Stat {
        name: String::from_utf8_lossy(name).into_owned(),
        state: *fields.first()?.as_bytes().first()?,
        parent: number(4)? as u32,
        threads: number(20)?,
        born: number(22)?,
    })
}

/// Deeper than this is not looked at, and counts as outside.
const DEEPEST: usize = 4_096;

pub(super) fn is_below(process: u32) -> bool {
    // A parent that ends between the two looks changes the way, and then the way is looked at again
    (0..3).any(|_| way_up(process))
}

fn way_up(process: u32) -> bool {
    let me = std::process::id();
    let mut way = vec![];
    let mut at = process;
    while at != me {
        let Some(s) = stat(at).filter(|_| at > 1 && way.len() < DEEPEST) else { return false };
        way.push((at, s.born, s.parent));
        at = s.parent;
    }
    // Still the same processes with the same parents? Then every step was true at one moment
    !way.is_empty() && way.iter().all(|(process, born, parent)| stat(*process).is_some_and(|s| (s.born, s.parent) == (*born, *parent)))
}

/// The number of the process to which this number of a process or of a thread belongs.
pub(super) fn process_of(number: u32) -> Option<u32> {
    let text = fs::read_to_string(format!("/proc/{number}/status")).ok()?;
    field(&text, "Tgid:")
}

fn field<T: std::str::FromStr>(status: &str, key: &str) -> Option<T> {
    status.lines().find_map(|l| l.strip_prefix(key))?.split_whitespace().next()?.parse().ok()
}

/// Send the signal, if the process stands below this one. `before` is asked at the last moment.
pub(super) fn signal(to: i32, signal: i32, before: impl FnOnce() -> bool) -> Result<(), Errno> {
    // 0 and the negative numbers mean groups or everybody
    let number = Some(to).filter(|n| *n > 0).ok_or(Errno::PERM)? as u32;
    // Linux takes the number of a thread too, and the signal then goes to its process
    let process = process_of(number).ok_or(Errno::SRCH)?;
    let pid = Pid::from_raw(process as i32).ok_or(Errno::SRCH)?;
    let handle = pidfd_open(pid, PidfdFlags::empty()).map_err(|_| Errno::SRCH)?;
    if !is_below(process) {
        return Err(Errno::PERM);
    }
    if process != number && process_of(number) != Some(process) {
        return Err(Errno::SRCH);
    }
    if !before() {
        return Err(Errno::INTR);
    }
    match signal {
        // Only the question whether it is there
        0 => Ok(()),
        n => pidfd_send_signal(&handle, super::kernel::signal(n).ok_or(Errno::INVAL)?),
    }
}

/// One look at who has started whom.
pub(super) struct Look {
    /// The slow way, for a Linux without `/proc/N/task/N/children` (CONFIG_PROC_CHILDREN; the kernels of the big distributions have it): every process of
    /// the PC with its parent.
    parents: Option<Vec<(u32, u32)>>,
}

impl Look {
    pub(super) fn new() -> Look {
        let me = std::process::id();
        let fast = fs::read(format!("/proc/{me}/task/{me}/children")).is_ok();
        Look { parents: (!fast).then(Look::all_parents) }
    }

    fn all_parents() -> Vec<(u32, u32)> {
        numbers_in("/proc").into_iter().filter_map(|p| Some((p, stat(p)?.parent))).collect()
    }

    /// Those that this process has started and not collected. Linux notes them at each thread, so it saves a look to know that there is only one.
    pub(super) fn children(&self, process: u32, threads: Option<u64>) -> Vec<u32> {
        if let Some(parents) = &self.parents {
            return parents.iter().filter(|(_, parent)| *parent == process).map(|(p, _)| *p).collect();
        }
        let threads = if threads == Some(1) { vec![process] } else { numbers_in(&format!("/proc/{process}/task")) };
        let texts = threads.into_iter().filter_map(|t| fs::read_to_string(format!("/proc/{process}/task/{t}/children")).ok());
        texts.flat_map(|text| text.split_whitespace().filter_map(|n| n.parse().ok()).collect::<Vec<u32>>()).collect()
    }

    /// Every process below this one. In a crowd that comes and goes some may be missed: look again.
    pub(super) fn all(&self) -> Vec<u32> {
        let mut found = self.children(std::process::id(), None);
        let mut at = 0;
        while at < found.len() {
            found.extend(self.children(found[at], None));
            at += 1;
        }
        found.sort_unstable();
        found.dedup();
        found
    }
}

fn numbers_in(folder: &str) -> Vec<u32> {
    fs::read_dir(folder).map(|entries| entries.flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).collect()).unwrap_or_default()
}

/// How many processes and threads this user has on the PC now. That is what Linux's own limit counts: those whose real user this is, and
/// also those that have ended and were not collected yet.
pub(super) fn of_this_user() -> u64 {
    let me = rustix::process::getuid().as_raw();
    let threads = |p: u32| {
        let status = fs::read_to_string(format!("/proc/{p}/status")).ok()?;
        (field::<u32>(&status, "Uid:")? == me).then(|| field(&status, "Threads:").unwrap_or(1))
    };
    numbers_in("/proc").into_iter().filter_map(threads).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    #[test]
    fn a_child_stands_below_and_others_do_not() {
        let mut child = Command::new("sleep").arg("60").stdin(Stdio::null()).spawn().unwrap();
        let number = child.id();
        let slow = Look { parents: Some(Look::all_parents()) };
        let seen = (is_below(number), Look::new().all().contains(&number), slow.all().contains(&number));
        let outside = [std::process::id(), std::os::unix::process::parent_id(), 1, 0].map(is_below);
        let refused = [std::os::unix::process::parent_id() as i32, -1, 0, -(number as i32)].map(|p| signal(p, 0, || true));
        let sent = signal(number as i32, 9, || true);
        child.wait().unwrap();
        assert_eq!(seen, (true, true, true));
        assert_eq!(outside, [false; 4]);
        assert_eq!(refused, [Err(Errno::PERM); 4]);
        assert_eq!(sent, Ok(()));
        assert!(of_this_user() >= 1);
    }
}
