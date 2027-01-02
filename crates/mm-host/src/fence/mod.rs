//! The fence: a program is started inside limits that Linux enforces, and cannot take them off again.
//!
//! It knows no kind of part and no product. It gets a [`Policy`], which is plain data, and a [`Program`]; a part of a
//! library and the Linux kernel of a simulated board differ only in their policies.
//!
//! | Wall | Made with | Holds |
//! |---|---|---|
//! | [`Files`] | Landlock | Which files can be read, written and started. Also: no look into programs outside |
//! | [`Calls`] | seccomp | Which calls to Linux are carried out, by their numbers |
//! | [`Limits`] | `setrlimit` | Memory, open files, length of written files. **Always:** no crash file |
//! | [`KeeperLimits`] | The keeper, and a user name space | Which signals go out, and how many processes there are |
//!
//! **Two forms.** Our own program starts itself again with a hidden command and becomes one of these:
//!
//! - [`Role::Alone`]: it builds the walls around itself and becomes the program. Nobody stays.
//! - [`Role::Keeper`]: it stays, as the *keeper*. It starts the form above as its child, answers the questions that a list of
//!   calls cannot answer, counts, and ends everything below it when the program ends or when its starter is gone. These are two
//!   processes, an outer and an inner one, so that there is still one if somebody kills the other.
//!
//! **The connection.** The only thing that a started fence has is a socket at its standard input. The [`Start`] comes over it, with the
//! descriptors for the program, and the [`News`] go back. When the starter closes it, or dies, a keeper ends everything.
//! [`Fenced`] is the starter's side of all this.
//!
//! **What a program beside a keeper can see of it.** In its user name space there is only one user, its own, with its own number. So files of everybody else,
//! also those of the administrator, seem to belong to the user 65534 ("nobody"). Its rights on them are what they were.
//!
//! What the fence does not do: it does not limit processor time, it does not hide that a file or a process number exists, and a
//! mistake in Linux itself can open it.

mod news;
mod policy;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod below;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod connection;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod family;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod filter;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod keeper;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod kernel;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod outer;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod starter;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod walls;

pub use news::{Ended, How, LeftOver, MissingCall, News, NotStarted, Note, RefusedSignal, Start, Started, Wall, WhyEnded};
pub use policy::{Answer, Calls, Condition, CoreLimitForbidden, Files, Is, KeeperLimits, Limits, MOST_PROCESSES, May, PathRule, Placing, Policy, Program, Row};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub use starter::{Fenced, Form};

/// What this process is, after `mechmesh fenced`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// It builds the walls and becomes the program.
    Alone,
    /// It stays beside the program.
    Keeper,
    /// The second of its two processes. Only `Keeper` starts it.
    InnerKeeper,
    /// As `Alone`, started by a keeper, which answers what the walls ask.
    BelowKeeper,
}

impl Role {
    /// The arguments with which our program is started for this role. The hidden command of `mechmesh` takes them.
    pub fn arguments(self) -> &'static [&'static str] {
        match self {
            Role::Alone => &["fenced"],
            Role::Keeper => &["fenced", "--keep"],
            Role::InnerKeeper => &["fenced", "--keep", "--inner"],
            Role::BelowKeeper => &["fenced", "--below-keeper"],
        }
    }
}

/// Be this. Call it before the process has opened anything: it closes every descriptor from 3 on, so that nothing slips through to the program.
///
/// It gives back the code to end with. As `Alone` it comes back only if the program could not be started.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn serve(role: Role) -> u8 {
    // The very first thing: from here on a crash makes no file, also not one of ours
    let core = walls::no_crash_file();
    let closed = kernel::close_all_but_standard();
    match role {
        Role::Keeper => outer::serve(closed),
        Role::InnerKeeper => keeper::serve(closed),
        Role::Alone | Role::BelowKeeper => walls::serve(role, core, closed),
    }
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn serve(_: Role) -> u8 {
    eprintln!("mechmesh: the fence needs Linux on an x86-64 processor");
    NOT_STARTED
}

/// The fence ends with this when the program was not started.
pub const NOT_STARTED: u8 = 70;
