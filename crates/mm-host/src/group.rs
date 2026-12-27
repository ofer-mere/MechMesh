//! Ending a part together with everything that it has started.
//!
//! Each part is the leader of a process group of its own, and what it starts belongs to that group. Rust's own library cannot send a
//! signal to a group, so a second program does it: a small shell script that is part of this file, one for each host.
//! It gets the folder that was made for the run, numbers of groups on its standard input, and nothing of a project.
//!
//! The script is also the way out when this process is killed and can do nothing any more: its input ends then, and it
//! ends all groups that are still on its list. Last of all it removes the folder of the run.
//!
//! **What it does not catch:** a process that leaves its group on purpose, by a new session (`setsid`,
//! `start_new_session=True`) or a group of its own.

use std::collections::BTreeSet;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// How long a group may take to end after it was asked, before it is ended by force. A choice.
const ASKED: Duration = Duration::from_millis(500);

/// `+ n` and `- n` keep the list, `T n` asks a group to end, `K n` ends it by force.
const SCRIPT: &str = r#"
list=" "
while read -r do n; do
  case "$do" in
    +) list="$list$n ";;
    -) case "$list" in *" $n "*) list="${list%% $n *} ${list#* $n }";; esac;;
    T) kill -TERM "-$n";;
    K) kill -KILL "-$n";;
  esac
done
if [ "$list" != " " ]; then
  for n in $list; do kill -TERM "-$n"; done
  sleep 1
  for n in $list; do kill -KILL "-$n"; done
fi
rm -rf -- "$1"
"#;

/// The program that ends groups. Dropping it closes its input and collects it.
pub(crate) struct Guard(Option<Child>);

impl Guard {
    /// Elsewhere than on Linux there is none, and only the parts themselves are ended.
    /// `folder` is the one that was made for this run.
    pub(crate) fn new(folder: &Path) -> io::Result<Guard> {
        if !cfg!(target_os = "linux") {
            return Ok(Guard(None));
        }
        let mut command = Command::new("/bin/sh");
        command.args(["-c", SCRIPT, "guard"]).arg(folder).current_dir("/").env_clear().env("PATH", "/usr/bin:/bin");
        // A group of its own: Ctrl-C must not end it before it has done its work
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|child| Guard(Some(child)))
    }

    fn tell(&mut self, what: char, group: u32) {
        if let Some(input) = self.0.as_mut().and_then(|child| child.stdin.as_mut()) {
            let _ = input.write_all(format!("{what} {group}\n").as_bytes());
        }
    }

    /// From now on this group ends when this process does.
    pub(crate) fn watch(&mut self, leader: &Child) {
        self.tell('+', leader.id());
    }

    /// Waits until this moment for the leaders to end by themselves, and then ends what is left of their groups: asked first, then by force.
    ///
    /// No leader is collected before that. As long as it is not, its number belongs to its group, and no stranger can be hit.
    pub(crate) fn end(&mut self, leaders: &mut [&mut Child], by: Instant) {
        wait(by, || leaders.iter_mut().all(|child| has_ended(child)));
        let groups: BTreeSet<u32> = leaders.iter().map(|child| child.id()).collect();
        for (signal, time) in [('T', ASKED), ('K', Duration::from_secs(1))] {
            let left = living(&groups);
            left.iter().for_each(|group| self.tell(signal, *group));
            wait(Instant::now() + time, || living(&groups).is_empty());
        }
        for child in leaders {
            let _ = child.kill(); // for a system without groups. One that has ended is not hit
        }
        groups.iter().for_each(|group| self.tell('-', *group));
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            child.stdin = None;
            let _ = child.wait();
        }
    }
}

fn wait(by: Instant, mut ready: impl FnMut() -> bool) {
    while !ready() && Instant::now() < by {
        thread::sleep(Duration::from_millis(2));
    }
}

/// Whether this process has ended. On Linux it is not collected by this.
fn has_ended(child: &mut Child) -> bool {
    if cfg!(target_os = "linux") { stat(child.id()).is_none_or(|(state, _)| ended(state)) } else { !matches!(child.try_wait(), Ok(None)) }
}

fn ended(state: char) -> bool {
    state == 'Z' || state == 'X'
}

/// Those of these groups in which a process still lives. Reads the list of processes.
fn living(groups: &BTreeSet<u32>) -> BTreeSet<u32> {
    let Ok(all) = std::fs::read_dir("/proc") else { return BTreeSet::new() };
    let numbers = all.filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok());
    numbers.filter_map(stat).filter(|(state, group)| !ended(*state) && groups.contains(group)).map(|(_, group)| group).collect()
}

/// State and group of a process. Its name stands in brackets and can hold anything, so what follows the last one counts.
fn stat(process: u32) -> Option<(char, u32)> {
    let text = std::fs::read(format!("/proc/{process}/stat")).ok()?;
    let text = String::from_utf8_lossy(&text);
    let mut rest = text.rsplit_once(") ")?.1.split(' ');
    Some((rest.next()?.chars().next()?, rest.nth(1)?.parse().ok()?))
}
