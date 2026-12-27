//! Which processes stand below this one. It has taken over every process there that has lost its parent, so the way up from each of them ends here.
//!
//! A process number can go to another process as soon as its owner has ended and was collected. So a number is judged only while a handle of the process (a "pidfd")
//! is open, and the signal goes to the handle.

use rustix::io::Errno;
use rustix::process::{Pid, PidfdFlags, pidfd_open, pidfd_send_signal};
use std::fs;
use std::os::unix::fs::MetadataExt;

struct Stat {
    parent: u32,
    threads: u64,
    /// When it was started. Together with its number that names a process.
    born: u64,
}

/// `/proc/N/stat`, whose second field is a name with anything in it, so the fields are counted from the last bracket on.
fn stat(process: u32) -> Option<Stat> {
    let text = fs::read(format!("/proc/{process}/stat")).ok()?;
    let after = &text[text.iter().rposition(|b| *b == b')')? + 1..];
    let fields: Vec<&str> = std::str::from_utf8(after).ok()?.split_whitespace().collect();
    let number = |field: usize| fields.get(field - 3)?.parse().ok();
    Some(Stat { parent: number(4)? as u32, threads: number(20)?, born: number(22)? })
}

/// Deeper than this is not looked at, and counts as outside.
const DEEPEST: usize = 4_096;

pub(super) fn is_below(process: u32) -> bool {
    let me = std::process::id();
    let mut way = vec![];
    let mut at = process;
    while at != me {
        let Some(s) = stat(at).filter(|_| at > 1 && way.len() < DEEPEST) else { return false };
        way.push((at, s.born));
        at = s.parent;
    }
    // Still the same processes? Then every step was true at one moment
    !way.is_empty() && way.iter().all(|(process, born)| stat(*process).is_some_and(|s| s.born == *born))
}

/// Send the signal, if the process stands below this one. `before` is asked at the last moment.
pub(super) fn signal(process: i32, signal: i32, before: impl FnOnce() -> bool) -> Result<(), Errno> {
    // 0 and the negative numbers mean groups or everybody
    let pid = Some(process).filter(|p| *p > 0).and_then(Pid::from_raw).ok_or(Errno::PERM)?;
    // A number of a thread that is no process is "invalid" here
    let handle = pidfd_open(pid, PidfdFlags::empty()).map_err(|e| if e == Errno::INVAL { Errno::SRCH } else { e })?;
    if !is_below(process as u32) {
        return Err(Errno::PERM);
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

/// Every process below this one. In a crowd that comes and goes some may be missed: ask again.
pub(super) fn all() -> Vec<u32> {
    let mut found = vec![std::process::id()];
    let mut at = 0;
    while at < found.len() {
        for thread in numbers_in(&format!("/proc/{}/task", found[at])) {
            // This file needs CONFIG_PROC_CHILDREN; the kernels of the big distributions have it
            match fs::read_to_string(format!("/proc/{}/task/{thread}/children", found[at])) {
                Ok(text) => found.extend(text.split_whitespace().filter_map(|n| n.parse::<u32>().ok())),
                Err(_) if at == 0 => return all_by_parent(),
                Err(_) => {}
            }
        }
        at += 1;
    }
    found.remove(0);
    found.sort_unstable();
    found.dedup();
    found
}

/// The slow way: look at every process of the PC.
fn all_by_parent() -> Vec<u32> {
    let parents: Vec<(u32, u32)> = numbers_in("/proc").into_iter().filter_map(|p| Some((p, stat(p)?.parent))).collect();
    let mut found = vec![std::process::id()];
    let mut at = 0;
    while at < found.len() {
        let parent = found[at];
        found.extend(parents.iter().filter(|(_, p)| *p == parent).map(|(p, _)| *p));
        at += 1;
    }
    found.remove(0);
    found
}

fn numbers_in(folder: &str) -> Vec<u32> {
    fs::read_dir(folder).map(|entries| entries.flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).collect()).unwrap_or_default()
}

/// How many processes and threads this user has on the PC now. That is what Linux's own limit counts.
pub(super) fn of_this_user() -> u64 {
    let me = rustix::process::getuid().as_raw();
    let mine = |p: &u32| fs::metadata(format!("/proc/{p}")).is_ok_and(|m| m.uid() == me);
    numbers_in("/proc").into_iter().filter(mine).filter_map(|p| Some(stat(p)?.threads)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    #[test]
    fn a_child_stands_below_and_others_do_not() {
        let mut child = Command::new("sleep").arg("60").stdin(Stdio::null()).spawn().unwrap();
        let number = child.id();
        let seen = (is_below(number), all().contains(&number), all_by_parent().contains(&number));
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
