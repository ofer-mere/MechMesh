//! **The only module of the repository with `unsafe`** (a test of `mm-contract` holds that). It has the kernel calls of the fence that no
//! crate with a fitting licence offers: `rustix`, `nix` and `landlock` have none of these, `seccompiler` has a filter without the
//! answer "ask" and without the line for questions, and `libseccomp` needs a library in C on the user's PC.
//!
//! Each function takes and gives plain values, so no rule about memory leaves this file.
#![allow(unsafe_code)]

use std::io;
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd};

/// One step of a filter.
pub(super) type Step = libc::sock_filter;

/// Close every descriptor from 3 on. An error: some may still be open, so nothing may be started.
///
/// An older Linux does not have the call that closes all at once, and a container can refuse it. Then they are closed one by one.
pub(super) fn close_all_but_standard() -> io::Result<()> {
    // SAFETY: `close_range` touches no memory of ours. What it relies on: it is called at the start of the process, by `fence::serve` alone, before anything of ours is
    // open. So no `OwnedFd` or `File` loses its descriptor behind its back.
    if unsafe { libc::syscall(libc::SYS_close_range, 3 as libc::c_uint, libc::c_uint::MAX, 0 as libc::c_uint) } == 0 {
        return Ok(());
    }
    let refused = io::Error::last_os_error();
    for number in open_now()? {
        // SAFETY: as above. The list is complete and its own folder is closed again, so a number in it is a descriptor of whoever started this process, or of nobody.
        unsafe { libc::close(number) };
    }
    if open_now()?.is_empty() { Ok(()) } else { Err(refused) }
}

/// The descriptors from 3 on, without the one that this look itself needs.
fn open_now() -> io::Result<Vec<i32>> {
    let mut found = vec![];
    for entry in std::fs::read_dir("/proc/self/fd")? {
        found.extend(entry?.file_name().to_str().and_then(|n| n.parse::<i32>().ok()).filter(|n| *n > 2));
    }
    // The folder is closed by now, and only its number is no longer there
    found.retain(|n| std::fs::symlink_metadata(format!("/proc/self/fd/{n}")).is_ok());
    Ok(found)
}

/// Put the filter around this process, for ever. With `ask` the line for the questions comes back.
/// Needs "no new rights" to be set before, else Linux refuses.
pub(super) fn filter_this_process(steps: &[Step], ask: bool) -> io::Result<Option<OwnedFd>> {
    let len = libc::c_ushort::try_from(steps.len()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let program = libc::sock_fprog { len, filter: steps.as_ptr().cast_mut() };
    let flags = if ask { libc::SECCOMP_FILTER_FLAG_NEW_LISTENER } else { 0 };
    // SAFETY: Linux reads `len` steps from `filter`. Both come from the same slice, which lives longer than the call, and Linux copies them and never writes there.
    let done = unsafe { libc::syscall(libc::SYS_seccomp, libc::SECCOMP_SET_MODE_FILTER, flags, &raw const program) };
    match i32::try_from(done) {
        Ok(line) if line >= 0 && ask => {
            // SAFETY: with this flag the answer is a new descriptor (`seccomp(2)`), and nobody else knows its number.
            Ok(Some(unsafe { OwnedFd::from_raw_fd(line) }))
        }
        Ok(0) => Ok(None),
        _ => Err(io::Error::last_os_error()),
    }
}

/// A call that waits for an answer. Numbers only, copied when the call was made: the asker cannot exchange them any more.
pub(super) struct Question {
    pub(super) id: u64,
    pub(super) process: i32,
    pub(super) call: i32,
    pub(super) arguments: [u64; 6],
}

/// Take the next question. `ENOENT`: the asker is gone.
pub(super) fn next_question(line: BorrowedFd<'_>) -> io::Result<Question> {
    // SAFETY: the form holds only whole numbers, for which all bits zero is a value. Linux demands zeros here.
    let mut form: libc::seccomp_notif = unsafe { std::mem::zeroed() };
    // SAFETY: the command says the size of the form (`_IOWR` with this type), and Linux writes at most that much into it.
    let done = unsafe { libc::ioctl(line.as_raw_fd(), libc::SECCOMP_IOCTL_NOTIF_RECV, &raw mut form) };
    if done != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Question { id: form.id, process: form.pid as i32, call: form.data.nr, arguments: form.data.args })
}

/// Does the asker still wait? If not, its process number may belong to somebody else by now.
pub(super) fn still_waits(line: BorrowedFd<'_>, id: u64) -> bool {
    // SAFETY: Linux reads the 8 bytes of `id`, which lives longer than the call.
    unsafe { libc::ioctl(line.as_raw_fd(), libc::SECCOMP_IOCTL_NOTIF_ID_VALID, &raw const id) == 0 }
}

/// What becomes of the asked call.
pub(super) enum Reply {
    /// It gives back 0.
    Done,
    Error(i32),
    /// Linux carries it out as it was made. Only for a call whose arguments are plain numbers: what a pointer points to could be exchanged after our look.
    CarryOut,
}

pub(super) fn answer(line: BorrowedFd<'_>, id: u64, reply: Reply) -> io::Result<()> {
    let (error, flags) = match reply {
        Reply::Done => (0, 0),
        Reply::Error(e) => (-e, 0),
        Reply::CarryOut => (0, libc::SECCOMP_USER_NOTIF_FLAG_CONTINUE as u32),
    };
    let mut form = libc::seccomp_notif_resp { id, val: 0, error, flags };
    // SAFETY: the command says the size of the form (`_IOWR` with this type). It is ours and lives longer than the call.
    match unsafe { libc::ioctl(line.as_raw_fd(), libc::SECCOMP_IOCTL_NOTIF_SEND, &raw mut form) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

/// A signal by its number, also one of the numbers from 32 to 64 that have no name here.
pub(super) fn signal(number: i32) -> Option<rustix::process::Signal> {
    use rustix::process::Signal;
    match number {
        // SAFETY: these are numbers of signals (`signal(7)`). The C library keeps 32 and 33 for its own threads, and what this forbids is to send them to the own process.
        // This goes to another one, for a program that has asked for just that.
        32..=64 => Some(unsafe { Signal::from_raw_unchecked(number) }),
        _ => Signal::from_named_raw(number),
    }
}
