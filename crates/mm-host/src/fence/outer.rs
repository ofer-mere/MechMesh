//! The outer one of the two processes of a keeper. It does little, so that little can go wrong: it starts the inner one, hands its news on, and waits.
//!
//! Nobody can hold on to processes whose keeper is killed but the next process above it. That is this one: what stood below the inner keeper comes
//! to it, and it ends that. The other way round, the inner keeper sees that its starter is gone and ends everything as always.

use super::connection::{complete, send};
use super::family::{Family, named};
use super::keeper::{LAST_LIMIT, Out, ROUND, another, gone, how};
use super::walls::{all_closed, connection, not_started, only_the_engine, wanted};
use super::{Ended, How, KeeperLimits, NOT_STARTED, News, NotStarted, Role, Wall, WhyEnded};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use rustix::net::RecvFlags;
use rustix::process::WaitOptions;
use std::net::Shutdown;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::parent_id;
use std::time::Instant;

/// So much news waits here for a starter that does not read. The rest waits at the inner keeper, which has the limit of the policy.
const ROOM: usize = 64 << 10;

pub(super) fn serve(closed: std::io::Result<()>) -> u8 {
    let starter = parent_id();
    let Ok(line) = connection() else { return only_the_engine() };
    match begin(&line, starter, closed) {
        Ok(outer) => outer.stay(line),
        Err(why) => {
            let _ = send(&line, &News::NotStarted(why), &[]);
            NOT_STARTED
        }
    }
}

fn begin(line: &UnixStream, starter: u32, closed: std::io::Result<()>) -> Result<Outer, NotStarted> {
    let (start, given) = wanted(line)?;
    all_closed(closed)?;
    let failed = |e: std::io::Error| not_started(Wall::Session, format!("the keeper beside the program could not be started: {e}"));
    let (inner, handle, to_inner) = another(Role::InnerKeeper).map_err(failed)?;
    let beside: Vec<_> = given.iter().map(AsFd::as_fd).collect();
    // An error: it has ended already, and that is seen below
    let _ = send(&to_inner, &start, &beside);
    Ok(Outer { starter, inner, handle, to_inner, got: vec![], program: None, last: None, inner_ended: None, program_ended: None, starter_gone: false })
}

struct Outer {
    /// The process that has started this one.
    starter: u32,
    inner: u32,
    handle: OwnedFd,
    to_inner: UnixStream,
    /// What came from the inner keeper and is not a whole message yet.
    got: Vec<u8>,
    program: Option<u32>,
    /// The last message. It waits until the inner keeper has ended: who reads it finds nothing of this run any more but this process.
    last: Option<News>,
    inner_ended: Option<How>,
    /// Set only if the program has come to this process, because the inner keeper was killed.
    program_ended: Option<How>,
    starter_gone: bool,
}

impl Outer {
    fn stay(mut self, line: UnixStream) -> u8 {
        let mut out = Out::new(&KeeperLimits { news_bytes: None, ..KeeperLimits::default() });
        let mut line_open = true;
        loop {
            let write = if out.len() == 0 { PollFlags::empty() } else { PollFlags::OUT };
            let read = if out.len() < ROOM { PollFlags::IN } else { PollFlags::empty() };
            let mut all = vec![PollFd::new(&self.handle, PollFlags::IN), PollFd::new(&self.to_inner, read)];
            if line_open {
                all.push(PollFd::new(&line, PollFlags::IN | write));
            }
            let _ = poll(&mut all, Some(&Timespec { tv_sec: 0, tv_nsec: ROUND.subsec_nanos().into() }));
            let inner_over = !all[0].revents().is_empty();
            if line_open && gone(&line) {
                line_open = false;
            }
            self.starter_gone |= parent_id() != self.starter;
            if !line_open || self.starter_gone {
                // The inner keeper sees it at once and ends everything
                let _ = self.to_inner.shutdown(Shutdown::Write);
            }
            self.pass_on(&mut out, inner_over);
            out.flush(&line);
            if inner_over {
                break;
            }
        }
        self.finish(out, &line)
    }

    /// Whole messages go on, and the last one stays here. `to_the_end`: nothing more will come.
    fn pass_on(&mut self, out: &mut Out, to_the_end: bool) {
        let mut bytes = [0u8; 16 << 10];
        while to_the_end || out.len() < ROOM {
            match rustix::net::recv(&self.to_inner, &mut bytes[..], RecvFlags::DONTWAIT) {
                Ok((_, n)) if n > 0 => self.got.extend(&bytes[..n]),
                Err(Errno::INTR) => continue,
                _ => break,
            }
            while let Some((news, length)) = complete::<News>(&self.got) {
                self.got.drain(..length);
                match news {
                    None => {}
                    Some(News::Ended(mut ended)) => {
                        if self.starter_gone && ended.ended_by_keeper == Some(WhyEnded::ConnectionClosed) {
                            ended.ended_by_keeper = Some(WhyEnded::StarterGone);
                        }
                        // The inner keeper stays with what is left, and the run must not wait for that
                        if ended.left > 0 { out.put(&News::Ended(ended), true) } else { self.last = Some(News::Ended(ended)) }
                    }
                    Some(why @ News::NotStarted(_)) => self.last = Some(why),
                    Some(other) => {
                        if let News::Started(started) = &other {
                            self.program = Some(started.process);
                        }
                        out.put(&other, true);
                    }
                }
            }
        }
    }

    /// The inner keeper has ended: by itself after its work, or somebody has killed it. Either way nothing may be left.
    fn finish(mut self, mut out: Out, line: &UnixStream) -> u8 {
        let mut family = Family::default();
        let program = self.program.unwrap_or(0);
        let left = family.end(program, Instant::now() + LAST_LIMIT, || self.collect());
        let killed = !matches!(self.inner_ended, Some(How::Exit(_)));
        if self.last.is_none() && killed {
            self.last = Some(match self.program {
                None => News::NotStarted(not_started(Wall::Session, "the keeper beside the program was ended from outside before the program ran")),
                Some(_) => News::Ended(Ended {
                    how: self.program_ended.unwrap_or(How::Unknown),
                    ended_by_keeper: Some(WhyEnded::KeeperFailed),
                    missing_calls: vec![],
                    refused_signals: 0,
                    sent_signals: 0,
                    most_processes: 0,
                    ended_after_it: family.ended,
                    left: left.len() as u64,
                    left_over: named(left.clone()),
                    news_left_out: 0,
                }),
            });
        }
        if let Some(last) = &self.last {
            out.put(last, true);
        }
        out.last(line);
        while !left.is_empty() && !Family::default().end(program, Instant::now() + LAST_LIMIT, || self.collect()).is_empty() {
            std::thread::sleep(ROUND);
        }
        match self.inner_ended {
            Some(How::Exit(code)) => code as u8,
            _ => 1,
        }
    }

    fn collect(&mut self) -> bool {
        loop {
            match rustix::process::wait(WaitOptions::NOHANG) {
                Ok(Some((process, status))) => {
                    let process = process.as_raw_nonzero().get() as u32;
                    if process == self.inner {
                        self.inner_ended = Some(how(status));
                    } else if Some(process) == self.program {
                        self.program_ended = Some(how(status));
                    }
                }
                Err(Errno::INTR) => {}
                Ok(None) => return true,
                Err(_) => return false,
            }
        }
    }
}
