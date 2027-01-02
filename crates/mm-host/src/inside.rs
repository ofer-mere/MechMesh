//! Built-in behaviours: called directly in this process, or served to an engine in another one.
//!
//! Both ways go through [`Served`], and the answers of all parts go through [`checked`]. So the same part gives the same
//! replies, however it is run.

use crate::wire::{self, WireError};
use mm_contract::{CrashKind, Done, FromPart, Host, Next, Numbered, Part, PartError, PartId, Refuse, Reply, ReplyKind, Stopped, ToPart, Turn};
use mm_types::{Count, Time};
use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Makes the built-in part with this behaviour, as `mm_parts::make` does. The error is a sentence for the user.
pub type Make = fn(&str) -> Result<Box<dyn Part>, String>;

/// A built-in part, from its first message to its last.
struct Served {
    behaviour: String,
    make: Make,
    part: Option<Box<dyn Part>>,
    /// How many messages it has got in this process: the number of the next one, as a child counts them.
    turns: u64,
}

impl Served {
    fn new(behaviour: impl Into<String>, make: Make) -> Served {
        Served { behaviour: behaviour.into(), make, part: None, turns: 0 }
    }

    /// A panic is caught. The part is dropped then, and never called again.
    fn answer(&mut self, turn: Count, message: &ToPart) -> ReplyKind {
        match catch_unwind(AssertUnwindSafe(|| self.call(message))) {
            // The limit of a pipe holds here too. Otherwise the same part would work in one host and fail in the other
            Ok(answer) => match wire::length(&Numbered::new(turn, &answer)) {
                n if n > wire::LONGEST => broke(WireError::TooLong(n).to_string()),
                _ => checked(message, answer),
            },
            Err(panic) => {
                let part = self.part.take();
                let _ = catch_unwind(AssertUnwindSafe(|| drop(part)));
                let error = PartError::new(now(message), CrashKind::Panic, words_of(panic.as_ref()));
                checked(message, FromPart::Done(Done::failed(message.part(), error)))
            }
        }
    }

    fn call(&mut self, message: &ToPart) -> FromPart {
        let id = message.part();
        if let ToPart::Start(start) = message {
            // A new life begins from nothing. The old part goes first, and what goes wrong there is not the fault of the new one
            let old = self.part.take();
            let _ = catch_unwind(AssertUnwindSafe(|| drop(old)));
            let mut part = match (self.make)(&self.behaviour) {
                Ok(part) => part,
                Err(why) => return FromPart::Refuse(Refuse::new(id, why)),
            };
            let turn = part.start(start);
            self.part = Some(part);
            return match turn {
                Ok(Turn::Done(done)) => FromPart::Done(done),
                Err(refuse) => FromPart::Refuse(refuse),
            };
        }
        let Some(part) = &mut self.part else {
            // The engine never does this. A part without a start has nothing to say
            return FromPart::Refuse(Refuse::new(id, "this part has not been started"));
        };
        if let ToPart::Advance(advance) = message {
            let Turn::Done(done) = part.advance(advance);
            return FromPart::Done(done);
        }
        part.stop();
        FromPart::Stopped(Stopped::new(id))
    }
}

/// The text of a panic. Where it happened is on standard error.
fn words_of(panic: &(dyn Any + Send)) -> String {
    let words = panic.downcast_ref::<String>().map(String::as_str).or_else(|| panic.downcast_ref::<&str>().copied());
    format!("panic: {}", words.unwrap_or("without a text"))
}

fn now(message: &ToPart) -> Time {
    match message {
        ToPart::Start(start) => start.at,
        ToPart::Advance(advance) => advance.time,
        ToPart::Stop(_) => Time::ZERO,
    }
}

/// The reply for an answer. The one place that decides whether an answer fits its message, for every kind of host.
///
/// It looks at what can be said from the message alone: the part, the kind of answer, and that every time lies in the
/// window `now <= at < until` and the wake time after now. The engine checks what needs more: `echo` and the names of ports.
/// It checks the window too, because it does not trust its host.
pub(crate) fn checked(message: &ToPart, answer: FromPart) -> ReplyKind {
    if answer.part() != message.part() {
        return broke(format!("part {} answered with the number {}", message.part().0, answer.part().0));
    }
    let until = match message {
        ToPart::Start(m) => m.until,
        ToPart::Advance(m) => m.until,
        ToPart::Stop(_) => Time::ZERO,
    };
    match (message, answer) {
        (ToPart::Start(_), FromPart::Refuse(refuse)) => ReplyKind::Refuse(refuse),
        (ToPart::Stop(_), FromPart::Stopped(_)) => ReplyKind::Stopped,
        (ToPart::Stop(_), FromPart::Done(done)) if done.error().is_some() => {
            let (kind, text) = done.error().map(|e| (e.kind.clone(), e.text.clone())).unwrap_or((CrashKind::Ended, String::new()));
            ReplyKind::Crashed { kind, text }
        }
        (ToPart::Start(_) | ToPart::Advance(_), FromPart::Done(done)) => match (ReplyKind::of(done), now(message)) {
            (ReplyKind::Done(done), now) => outside_the_window(&done, now, until).map_or(ReplyKind::Done(done), broke),
            (other, _) => other,
        },
        (message, answer) => {
            let asked = match message {
                ToPart::Start(_) => "start",
                ToPart::Advance(_) => "advance",
                ToPart::Stop(_) => "stop",
            };
            let got = match answer {
                FromPart::Done(_) => "done",
                FromPart::Refuse(_) => "refuse",
                FromPart::Stopped(_) => "stopped",
            };
            broke(format!("{got} is no answer to {asked}"))
        }
    }
}

fn outside_the_window(done: &Done, now: Time, until: Time) -> Option<String> {
    if let Some(error) = done.error().filter(|e| e.at != now) {
        return Some(format!("its error has the time {} ns, and an error always has the time of its turn, {} ns", error.at.ns(), now.ns()));
    }
    if let Next::Wake(wake) = done.next {
        if wake <= now {
            return Some(format!("it wants to be woken at {} ns, and it is already {} ns", wake.ns(), now.ns()));
        }
    }
    let times = done.sent.iter().map(|x| x.at).chain(done.outputs.iter().map(|x| x.at));
    let times = times.chain(done.text.iter().chain(&done.notes).map(|x| x.at));
    let wrong = times.into_iter().find(|at| *at < now || *at >= until)?;
    Some(format!("something in the answer has the time {} ns. It is {} ns now, and {} ns may not be reached", wrong.ns(), now.ns(), until.ns()))
}

/// The names of the outputs that the definition of each part lists. The contract does not carry them, so whoever knows the definitions gives
/// them to the host. A part that is not here can put out any name.
pub type Outputs = BTreeMap<PartId, BTreeSet<String>>;

/// A part that puts out something that its definition does not list is at fault, however it is run.
pub(crate) fn listed(outputs: &Outputs, part: PartId, reply: ReplyKind) -> ReplyKind {
    let (ReplyKind::Done(done), Some(names)) = (&reply, outputs.get(&part)) else { return reply };
    match done.outputs.iter().find(|output| !names.contains(&output.name)) {
        // A name can be as long as a whole message
        Some(output) => broke(format!("it put out {:?}, and the definition lists no such output", output.name.chars().take(100).collect::<String>())),
        None => reply,
    }
}

fn broke(why: String) -> ReplyKind {
    ReplyKind::Crashed { kind: CrashKind::BrokeContract, text: why }
}

/// The reply when the engine's own message is too long, for every kind of host. The part has done nothing wrong, so this is no crash, and nobody waited, so it
/// is no missing answer. The text names the message and the limit.
pub(crate) fn engine_said_too_much(message: &ToPart, length: usize) -> ReplyKind {
    let name = match message {
        ToPart::Start(_) => "start",
        ToPart::Advance(_) => "advance",
        ToPart::Stop(_) => "stop",
    };
    let text = format!("the engine's message `{name}` was not sent to this part. It is not a fault of the part: {}", WireError::TooLong(length));
    ReplyKind::MessageTooLong { text }
}

/// Runs built-in parts in this process, one after the other.
///
/// There is no time limit here: a built-in part in an endless loop stops the engine. Such a part is a fault of MechMesh, and
/// running it in a child process finds it.
pub struct InProcess {
    parts: BTreeMap<PartId, Served>,
    outputs: Outputs,
}

impl InProcess {
    /// `parts` gives the behaviour of each part. A behaviour that `make` does not know refuses at `start`.
    pub fn new(parts: impl IntoIterator<Item = (PartId, String)>, make: Make) -> InProcess {
        InProcess { parts: parts.into_iter().map(|(id, behaviour)| (id, Served::new(behaviour, make))).collect(), outputs: Outputs::new() }
    }

    /// From now on these parts put out only what is listed here.
    pub fn with_outputs(mut self, outputs: Outputs) -> InProcess {
        self.outputs = outputs;
        self
    }
}

impl Host for InProcess {
    fn exchange(&mut self, batch: Vec<ToPart>) -> Vec<Reply> {
        let mut answer = |message: &ToPart| {
            let part = self.parts.get_mut(&message.part())?;
            if matches!(message, ToPart::Start(_)) {
                part.turns = 0;
            }
            let turn = Count::new(part.turns).unwrap_or(Count::MAX);
            part.turns += 1;
            let length = wire::length(&Numbered::new(turn, message));
            let reply = if length > wire::LONGEST { engine_said_too_much(message, length) } else { part.answer(turn, message) };
            Some(Reply::new(message.part(), listed(&self.outputs, message.part(), reply)))
        };
        batch.iter().filter_map(&mut answer).collect()
    }
}

/// The work of `mechmesh part-host <behaviour>`: serves one built-in part over standard input and output, until the engine
/// says `stop` or is gone.
///
/// A second thread looks at the parent of this process and ends the process when it is not the engine any more. So a part in
/// an endless loop does not outlive the engine. **Unix only:** elsewhere such a part stays, and only the closed input ends
/// a part that waits.
///
/// A built-in part must never print: standard output belongs to the contract here.
pub fn serve(behaviour: &str, make: Make) -> Result<(), String> {
    end_with_the_engine()?;
    let mut served = Served::new(behaviour, make);
    let (mut from, mut to) = (io::stdin().lock(), io::stdout().lock());
    while let Some(Numbered { turn, message, .. }) = wire::read::<Numbered<ToPart>>(&mut from).map_err(|e| e.to_string())? {
        let part = message.part();
        // A refused answer travels as an error of the same kind, so the engine writes the same record
        let failed = |kind, text| FromPart::Done(Done::failed(part, PartError::new(now(&message), kind, text)));
        let (answer, last) = match served.answer(turn, &message) {
            ReplyKind::Done(done) => {
                let last = done.error().is_some();
                (FromPart::Done(done), last)
            }
            ReplyKind::Refuse(refuse) => (FromPart::Refuse(refuse), true),
            ReplyKind::Stopped => (FromPart::Stopped(Stopped::new(part)), true),
            ReplyKind::Crashed { kind, text } => (failed(kind, text), true),
            ReplyKind::NoAnswer { text } | ReplyKind::MessageTooLong { text } => (failed(CrashKind::Ended, text), true),
        };
        let too_long = match wire::write(&mut to, &Numbered::new(turn, &answer)) {
            Err(e @ WireError::TooLong(_)) => Some(e),
            other => other.map(|()| None).map_err(|e| e.to_string())?,
        };
        if let Some(e) = &too_long {
            wire::write(&mut to, &Numbered::new(turn, failed(CrashKind::BrokeContract, e.to_string()))).map_err(|e| e.to_string())?;
        }
        if last || too_long.is_some() {
            break;
        }
    }
    Ok(())
}

/// The variable that tells a child the number of the engine's process.
pub(crate) const PARENT: &str = "MECHMESH_PARENT";

#[cfg(unix)]
fn end_with_the_engine() -> Result<(), String> {
    use std::os::unix::process::parent_id;
    use std::time::Duration;
    let engine: u32 = std::env::var(PARENT).ok().and_then(|n| n.parse().ok()).ok_or("only MechMesh itself starts a part this way")?;
    let watch = move || {
        while parent_id() == engine {
            std::thread::sleep(Duration::from_millis(200));
        }
        std::process::exit(1);
    };
    std::thread::Builder::new().name("parent".into()).spawn(watch).map(|_| ()).map_err(|e| format!("no thread can be started: {e}"))
}

#[cfg(not(unix))]
fn end_with_the_engine() -> Result<(), String> {
    Ok(())
}
