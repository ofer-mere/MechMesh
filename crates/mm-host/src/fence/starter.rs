//! The side of whoever starts something in the fence.

use super::connection::{receive, send};
use super::walls::{START_LIMIT, not_started};
use super::{News, NotStarted, Role, Start, Started, Wall};
use rustix::process::{Pid, WaitOptions};
use std::io;
use std::net::Shutdown;
use std::os::fd::{BorrowedFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

/// Which of the two forms to start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// The started process becomes the program.
    Alone,
    /// The started process stays as the keeper.
    WithKeeper,
}

/// A program in the fence. Dropping it ends the program, and with a keeper everything below it. Only what hangs in Linux itself can be left
/// ([`Ended::left`](super::Ended::left)), and then the keeper stays with it.
///
/// **Start it from a thread that lives as long as the program.** Without a keeper Linux ends the program when that thread ends, not only
/// when the whole process does.
#[derive(Debug)]
pub struct Fenced {
    form: Form,
    child: Child,
    line: UnixStream,
    started: Started,
}

impl Fenced {
    /// Start the program of `start` inside its walls and wait until it runs. `ours` is the file of our own program, which knows
    /// [`Role::arguments`]. `beside` are the descriptors for the program, in the order of the policy.
    pub fn start(ours: &Path, form: Form, start: &Start, beside: &[BorrowedFd<'_>]) -> Result<Fenced, NotStarted> {
        let role = match form {
            Form::Alone => Role::Alone,
            Form::WithKeeper => Role::Keeper,
        };
        let failed = |e: io::Error| not_started(Wall::Connection, format!("the fence could not be started: {e}"));
        let (line, its) = UnixStream::pair().map_err(failed)?;
        let mut command = Command::new(ours);
        // It must be no leader of a group, or it could not begin a session. Only the first messages of the fence itself go to our standard error
        let child = command.args(role.arguments()).stdin(Stdio::from(OwnedFd::from(its))).stdout(Stdio::null()).spawn().map_err(failed)?;
        drop(command);
        // Longer than the limits inside, so that their sentence arrives
        line.set_read_timeout(Some(3 * START_LIMIT)).map_err(failed)?;
        let nobody = Started { process: 0, landlock: 0, notes: vec![] };
        let mut fenced = Fenced { form, child, line, started: nobody };
        // An error of sending is no matter: if the fence has ended, it has said why
        let sent = send(&fenced.line, start, beside);
        fenced.started = match fenced.receive() {
            Ok(Some(News::Started(news))) => news,
            Ok(Some(News::NotStarted(why))) => return Err(why),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Err(not_started(Wall::Time, "the fence did not answer in time")),
            other => return Err(not_started(Wall::Connection, format!("the fence ended without an answer (sent: {sent:?}, got: {other:?})"))),
        };
        if form == Form::Alone {
            // The connection closes at the moment in which the program starts
            match fenced.receive() {
                Ok(None) => {}
                Ok(Some(News::NotStarted(why))) => return Err(why),
                other => return Err(not_started(Wall::Connection, format!("the fence said something unexpected: {other:?}"))),
            }
        }
        Ok(fenced)
    }

    fn receive(&self) -> io::Result<Option<News>> {
        Ok(receive(&self.line)?.map(|(news, _)| news))
    }

    pub fn started(&self) -> &Started {
        &self.started
    }

    /// The process that was started: the program itself, or its keeper.
    pub fn process(&mut self) -> &mut Child {
        &mut self.child
    }

    /// The next news of the keeper. `None`: the connection is closed. An error of the kind `WouldBlock`: nothing came in this time.
    pub fn next(&mut self, within: Duration) -> io::Result<Option<News>> {
        self.line.set_read_timeout(Some(within))?;
        self.receive()
    }

    /// Ask the keeper to end everything. Its last news still come.
    pub fn end(&mut self) {
        let _ = self.line.shutdown(Shutdown::Write);
    }
}

impl Fenced {
    /// It still guards something. Somebody must wait for its end, or it stays as an ended process in the list of the PC until the engine ends.
    fn leave_keeper(&mut self) {
        let keeper = self.child.id();
        std::thread::spawn(move || rustix::process::waitpid(Pid::from_raw(keeper as i32), WaitOptions::empty()));
    }
}

impl Drop for Fenced {
    fn drop(&mut self) {
        self.end();
        if self.form == Form::WithKeeper {
            // It ends by itself after its work. Its limit for that is 10 s
            self.line.set_read_timeout(Some(Duration::from_secs(15))).ok();
            while let Ok(Some(news)) = self.receive() {
                if matches!(&news, News::Ended(ended) if ended.left > 0) {
                    return self.leave_keeper();
                }
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
