//! What the rule tests are made of: small links and parts of their own, a host, a recording in memory, and a way to run
//! one project in every order.
//!
//! Nothing here knows how the engine is written. The links follow the six steps in the documentation of
//! [`Link`](mm_contract::Link) and stop the test if the engine calls them in another way.

use mm_contract::*;
use mm_engine::{CannotRun, Engine, Finish, Finished, NotFinished, Order, Progress, StepError, Window, WindowFn, strict_window};
use mm_types::{Count, Seed, Time};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

pub type Shared<T> = Arc<Mutex<T>>;

pub fn t(ns: u64) -> Time {
    Time::new(ns).unwrap()
}
pub fn count(n: usize) -> Count {
    Count::new(n as u64).unwrap()
}
pub fn port(name: &str) -> PortName {
    PortName::try_from(name.to_string()).unwrap()
}
fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}
fn data(item: &Item) -> Vec<u8> {
    let Item::Bytes(bytes) = item else { panic!("these tests know only bytes") };
    bytes.data.clone()
}

// ---- parts ------------------------------------------------------------------------------------------------------------

/// What a part answers to one message.
pub type Behaviour = Box<dyn FnMut(&ToPart) -> ReplyKind + Send>;

/// One thing that a part does in a turn. It gets the answer so far, and the time of the turn.
pub type Do = Box<dyn Fn(&mut Done, Time) + Send>;

fn at_or_now(at: Option<u64>, now: Time) -> Time {
    at.map_or(now, t)
}
fn sends(name: &str, bytes: &str, at: Option<u64>) -> Do {
    let (name, bytes) = (name.to_string(), bytes.to_string());
    Box::new(move |done, now| done.sent.push(Sending::new(name.clone(), at_or_now(at, now), Offer::bytes(bytes.as_bytes()))))
}
pub fn send(port: &str, bytes: &str) -> Do {
    sends(port, bytes, None)
}
pub fn send_at(at: u64, port: &str, bytes: &str) -> Do {
    sends(port, bytes, Some(at))
}
fn puts_out(name: &str, value: u32, at: Option<u64>) -> Do {
    let name = name.to_string();
    Box::new(move |done, now| done.outputs.push(Output::new(at_or_now(at, now), name.clone(), Value::from(value))))
}
pub fn out(name: &str, value: u32) -> Do {
    puts_out(name, value, None)
}
pub fn out_at(at: u64, name: &str, value: u32) -> Do {
    puts_out(name, value, Some(at))
}
pub fn print_at(at: u64, line: &str) -> Do {
    let line = line.to_string();
    Box::new(move |done, _| done.text.push(TimedText::new(t(at), line.clone())))
}
pub fn note_at(at: u64, line: &str) -> Do {
    let line = line.to_string();
    Box::new(move |done, _| done.notes.push(TimedText::new(t(at), line.clone())))
}
/// Asks for the next turn at this moment, whatever stands in the plan.
pub fn wake_at(at: u64) -> Do {
    Box::new(move |done, _| done.next = Next::Wake(t(at)))
}
fn crashes(kind: &str, why: &str, at: Option<u64>) -> Do {
    let (kind, why) = (CrashKind::try_from(kind.to_string()).unwrap(), why.to_string());
    Box::new(move |done, now| *done = Done::failed(done.part, PartError::new(at_or_now(at, now), kind.clone(), why.clone())))
}
/// Crashes, with nothing else in the answer.
pub fn crash(kind: &str, why: &str) -> Do {
    crashes(kind, why, None)
}
/// Says in this turn that it crashed at another moment.
pub fn crash_at(at: u64, kind: &str) -> Do {
    crashes(kind, "", Some(at))
}

/// The part that a message is for, its time, and what arrived: the port and the bytes.
fn turn(message: &ToPart) -> Option<(PartId, Time, Vec<Arrival>)> {
    match message {
        ToPart::Start(s) => Some((s.part, Time::ZERO, vec![])),
        ToPart::Advance(a) => Some((a.part, a.time, a.arrivals.clone())),
        ToPart::Stop(_) => None,
    }
}

/// Acts at the given moments (0 is inside `start`) and does nothing when something arrives.
pub fn plan(steps: Vec<(u64, Vec<Do>)>) -> Behaviour {
    Box::new(move |message| {
        let Some((part, now, _)) = turn(message) else { return ReplyKind::Stopped };
        let mut done = Done::new(part, Next::OnlyOnArrival);
        if let Some(next) = steps.iter().map(|(at, _)| t(*at)).filter(|at| *at > now).min() {
            done.next = Next::Wake(next);
        }
        for step in steps.iter().filter(|(at, _)| t(*at) == now).flat_map(|(_, dos)| dos) {
            step(&mut done, now);
        }
        ReplyKind::of(done)
    })
}

/// Only listens.
pub fn quiet() -> Behaviour {
    plan(vec![])
}

/// Does all this in every turn in which something arrives, and nothing else.
pub fn on_arrival(dos: Vec<Do>) -> Behaviour {
    Box::new(move |message| {
        let Some((part, now, arrivals)) = turn(message) else { return ReplyKind::Stopped };
        let mut done = Done::new(part, Next::OnlyOnArrival);
        if !arrivals.is_empty() {
            dos.iter().for_each(|step| step(&mut done, now));
        }
        ReplyKind::of(done)
    })
}

/// Like `before`, but from the moment `at` on the host answers this for it.
pub fn answers_at(at: u64, before: Behaviour, what: ReplyKind) -> Behaviour {
    let mut before = before;
    Box::new(move |message| match turn(message) {
        Some((_, now, _)) if now >= t(at) => what.clone(),
        _ => before(message),
    })
}
pub fn hangs(why: &str) -> ReplyKind {
    ReplyKind::NoAnswer { text: why.into() }
}
pub fn refuses(why: &str) -> Behaviour {
    let why = why.to_string();
    Box::new(move |message| ReplyKind::Refuse(Refuse::new(message.part(), why.clone())))
}

// ---- the host -----------------------------------------------------------------------------------------------------------

/// Changes the replies of one batch before the engine gets them.
pub type Spoil = Box<dyn FnMut(&[ToPart], &mut Vec<Reply>) + Send>;

/// Runs all parts in this process and writes down every message.
struct Crew {
    behaviours: BTreeMap<u32, Behaviour>,
    /// The order of replies is free: "in any order: the engine sorts them".
    backwards: bool,
    spoil: Option<Spoil>,
    heard: Shared<Vec<ToPart>>,
}

impl Host for Crew {
    fn exchange(&mut self, batch: Vec<ToPart>) -> Vec<Reply> {
        let mut replies = vec![];
        for message in &batch {
            let part = message.part();
            self.heard.lock().unwrap().push(message.clone());
            let behaviour = self.behaviours.get_mut(&part.0).unwrap_or_else(|| panic!("a message for part {}, which does not exist", part.0));
            replies.push(Reply::new(part, behaviour(message)));
        }
        if self.backwards {
            replies.reverse();
        }
        if let Some(spoil) = &mut self.spoil {
            spoil(&batch, &mut replies);
        }
        replies
    }
}

// ---- links --------------------------------------------------------------------------------------------------------------

/// A call that a link got. `next` and `counters` may be read at any moment, so they are not written down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    Facts,
    Deliver(u64),
    Offer(u64, String, String),
    Decide(u64),
}

/// What goes wrong in a [`Pipe`] on purpose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    None,
    /// The offer at this moment is refused with this error.
    Refuses(u64, LinkError),
    /// After `decide` at this moment `next` answers this many nanoseconds before it.
    StandsStill {
        at: u64,
        back: u64,
    },
}

/// A link without time on the wire: what is offered leaves at once and arrives after the delay. With two ends each one
/// hears the other. With more, all that is sent goes to [`Pipe::hub`].
#[derive(Clone)]
pub struct Pipe {
    ends: Vec<PortName>,
    delay: u64,
    /// A delay of its own for what this port sends, so that a later item can arrive together with an earlier one.
    pub slower: BTreeMap<PortName, u64>,
    pub hub: Option<PortName>,
    /// Moments that it wants although nothing arrives.
    pub wants: BTreeSet<Time>,
    /// Closes the items of one instant in the order of the names from behind, so that `n` says the opposite of the name.
    pub closes_backwards: bool,
    /// Hands over the arrivals of one instant from behind. The order of rule 13.4 is the work of the engine.
    pub hands_over_backwards: bool,
    /// **A link with a mistake:** of what is offered in one instant only the first gets through. So its result hangs on
    /// the order of the offers, which a link must never do.
    pub careless: bool,
    /// Every item goes to every other end. The counters then count each copy.
    pub to_all: bool,
    /// Number of an item to the positions that get lost.
    pub loses: BTreeMap<u64, Vec<u32>>,
    pub fault: Fault,
    pub calls: Shared<Vec<Call>>,
    waiting: Vec<(PortName, Vec<u8>)>,
    going: Vec<(Time, Delivery)>,
    n: usize,
    delivered: usize,
    lost: usize,
    stands_still: Option<Time>,
    /// The moment for which `deliver` was called and `decide` was not yet.
    open: Option<Time>,
    last: Option<Time>,
    /// It has given an error, of whatever kind, or does not go on in time.
    broken: bool,
}

/// A link between these ports with this delay in nanoseconds.
pub fn pipe(ends: &[&str], delay: u64) -> Pipe {
    Pipe {
        ends: ends.iter().map(|e| port(e)).collect(),
        delay,
        slower: BTreeMap::new(),
        hub: None,
        wants: BTreeSet::new(),
        closes_backwards: false,
        hands_over_backwards: false,
        careless: false,
        to_all: false,
        loses: BTreeMap::new(),
        fault: Fault::None,
        calls: Shared::default(),
        waiting: vec![],
        going: vec![],
        n: 0,
        delivered: 0,
        lost: 0,
        stands_still: None,
        open: None,
        last: None,
        broken: false,
    }
}

/// Many senders into one port, the first of `ends`.
pub fn hub(ends: &[&str], delay: u64) -> Pipe {
    let mut link = pipe(ends, delay);
    link.hub = Some(port(ends[0]));
    link
}

impl Pipe {
    fn call(&self, call: Call) {
        assert!(!self.broken, "after an error nothing else is called: {call:?}");
        self.calls.lock().unwrap().push(call);
    }
    fn to(&self, from: &PortName) -> Vec<PortName> {
        match &self.hub {
            Some(hub) => vec![hub.clone()],
            None => self.ends.iter().filter(|end| *end != from).take(if self.to_all { usize::MAX } else { 1 }).cloned().collect(),
        }
    }
    fn delay_from(&self, from: &PortName) -> u64 {
        self.slower.get(from).copied().unwrap_or(self.delay)
    }
    /// The bytes of a piece that are left, one item for each group.
    fn groups(bytes: &[u8], lost: &[u32]) -> Vec<Item> {
        let mut groups: Vec<Vec<u8>> = vec![vec![]];
        for (i, byte) in bytes.iter().enumerate() {
            if lost.contains(&u32::try_from(i).unwrap()) { groups.push(vec![]) } else { groups.last_mut().unwrap().push(*byte) }
        }
        groups.into_iter().filter(|g| !g.is_empty()).map(|g| Item::Bytes(Bytes::new(g, None, None))).collect()
    }
    /// The work of `offer`. Whatever error comes out, the link is broken after it.
    fn take(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        let Offer::Bytes(bytes) = item else { return Err(LinkError::AtFault { port: from.clone(), why: "sent no bytes".into() }) };
        self.call(Call::Offer(at.ns(), from.to_string(), text(&bytes.data)));
        // A moment that has passed without a `deliver` was missed
        assert!(self.open == Some(at) || self.next().is_none_or(|next| next > at), "step 3: an offer at {} before the link got its `deliver`", at.ns());
        assert!(self.last.is_none_or(|last| last < at) || self.open == Some(at), "step 5: an offer after `decide`, or for the past");
        if !self.ends.contains(from) {
            return Err(LinkError::NotMyPort(from.clone()));
        }
        if let Fault::Refuses(when, error) = &self.fault {
            if at == t(*when) {
                return Err(error.clone());
            }
        }
        at.after(self.delay_from(from))?;
        if !bytes.data.is_empty() {
            self.waiting.push((from.clone(), bytes.data.clone()));
        }
        self.open = Some(at);
        Ok(())
    }
}

impl Link for Pipe {
    fn facts(&self) -> LinkFacts {
        self.call(Call::Facts);
        LinkFacts::new(self.delay)
    }

    fn deliver(&mut self, now: Time, out: &mut Vec<Delivery>) {
        self.call(Call::Deliver(now.ns()));
        assert_eq!(self.next(), Some(now), "step 3: `deliver` for a moment that the link did not ask for");
        assert_eq!(self.open, None, "step 5: a link that was due got no `decide`");
        assert!(self.last.is_none_or(|last| last < now), "`deliver` twice in one instant, or after `decide`, or for the past");
        (self.open, self.last) = (Some(now), Some(now));
        self.wants.retain(|at| *at > now);
        let (mut arrived, going) = std::mem::take(&mut self.going).into_iter().partition::<Vec<_>, _>(|(at, _)| *at == now);
        self.going = going;
        if self.hands_over_backwards {
            arrived.reverse();
        }
        for (_, delivery) in arrived {
            self.lost += delivery.lost.len();
            self.delivered += delivery.items.iter().map(|item| data(item).len()).sum::<usize>();
            out.push(delivery);
        }
    }

    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        let taken = self.take(at, from, item);
        self.broken |= taken.is_err();
        taken
    }

    fn decide(&mut self, now: Time, out: &mut Vec<Sent>) {
        self.call(Call::Decide(now.ns()));
        assert_eq!(self.open, Some(now), "step 5: `decide` for a link that is not due and got no offer, or before its `deliver`");
        (self.open, self.last) = (None, Some(now));
        let mut waiting = std::mem::take(&mut self.waiting);
        if !self.careless {
            waiting.sort_by(|a, b| a.0.cmp(&b.0)); // keeps the sending order of each port
        }
        if self.closes_backwards {
            waiting.sort_by(|a, b| b.0.cmp(&a.0));
        }
        for (i, (from, bytes)) in waiting.into_iter().enumerate() {
            let (n, to, arrives) = (count(self.n), self.to(&from), now.after(self.delay_from(&from)).unwrap());
            let lost = if self.careless && i > 0 { (0..u32::try_from(bytes.len()).unwrap()).collect() } else { self.loses.get(&(self.n as u64)).cloned().unwrap_or_default() };
            self.n += 1;
            let legs = to.iter().map(|to| Leg::new(to.clone(), arrives)).collect();
            out.push(Sent::new(n, from.clone(), Item::Bytes(Bytes::new(bytes.clone(), None, None)), legs));
            for to in to {
                self.going.push((arrives, Delivery::new(n, from.clone(), to, now, Pipe::groups(&bytes, &lost), lost.clone())));
            }
        }
        if let Fault::StandsStill { at, back } = self.fault {
            if now == t(at) {
                // The engine finds this error: `LinkError::NotLater`
                (self.stands_still, self.broken) = (Some(t(at - back)), true);
            }
        }
    }

    fn next(&self) -> Option<Time> {
        self.stands_still.or_else(|| self.going.iter().map(|(at, _)| *at).chain(self.wants.first().copied()).min())
    }

    fn counters(&self) -> Counters {
        let going: usize = self.going.iter().map(|(_, d)| d.lost.len() + d.items.iter().map(|item| data(item).len()).sum::<usize>()).sum();
        let waiting: usize = self.waiting.iter().map(|(_, bytes)| bytes.len()).sum();
        Counters::new(count(self.delivered), count(self.lost), count(going + waiting)).unwrap()
    }
}

// ---- a recording in memory ------------------------------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct Tape {
    pub records: Vec<Record>,
    /// How many records were safe at the last `flush`.
    pub safe: usize,
    /// The record with this number, from 0, cannot be written. Those after it can: so a record that the engine writes
    /// although it must not is seen.
    pub fails_at: Option<usize>,
    pub flush_fails: bool,
    /// How often `flush` was called.
    pub flushes: usize,
    puts: usize,
}

/// The tape stays readable when the engine keeps the sink for itself.
#[derive(Clone, Debug, Default)]
pub struct Memory(pub Shared<Tape>);

pub fn full() -> SinkError {
    SinkError::CannotWrite("the disk is full".into())
}

impl Sink for Memory {
    fn put(&mut self, record: &Record) -> Result<(), SinkError> {
        let mut tape = self.0.lock().unwrap();
        tape.puts += 1;
        if tape.fails_at == Some(tape.puts - 1) {
            return Err(full());
        }
        tape.records.push(record.clone());
        Ok(())
    }
    fn flush(&mut self) -> Result<(), SinkError> {
        let mut tape = self.0.lock().unwrap();
        tape.flushes += 1;
        if tape.flush_fails {
            return Err(full());
        }
        tape.safe = tape.records.len();
        Ok(())
    }
}

impl Memory {
    pub fn lines(&self) -> Vec<String> {
        lines(&self.0.lock().unwrap().records)
    }
}

/// Every record as one short line, so that a test can hold a whole recording as text. The `run` line is only the word.
pub fn lines(records: &[Record]) -> Vec<String> {
    records.iter().map(line).collect()
}

fn line(record: &Record) -> String {
    match record {
        Record::Run(_) => "run".into(),
        Record::Rx(r) => format!("{} rx {} #{} {}{}", r.time.ns(), r.link, r.n, r.to, if r.lost.is_empty() { String::new() } else { format!(" lost {:?}", r.lost) }),
        Record::Tie(r) => format!("{} tie {}:{}", r.time.ns(), r.part, r.order.iter().map(|p| format!(" {}<{}", p.to, p.from)).collect::<String>()),
        Record::Part(r) => {
            let mut line = format!("{} part {}", r.time.ns(), r.name);
            for (name, value) in &r.outputs {
                let Value::Whole(value) = value else { panic!("these tests put out only whole numbers") };
                line += &format!(" {name}={}", value.get());
            }
            line += &r.text.iter().map(|text| format!(" printed {text}")).collect::<String>();
            line + &r.notes.iter().map(|text| format!(" noted {text}")).collect::<String>()
        }
        Record::Life(r) => match &r.what {
            LifeKind::Crashed(kind) => format!("{} life {} crashed {kind}", r.time.ns(), r.name),
            LifeKind::Refused => format!("{} life {} refused", r.time.ns(), r.name),
            LifeKind::NoAnswer => format!("{} life {} no-answer", r.time.ns(), r.name),
            LifeKind::MessageTooLong => format!("{} life {} message-too-long", r.time.ns(), r.name),
        },
        Record::NoLink(r) => {
            let Offer::Bytes(bytes) = &r.item else { panic!("these tests know only bytes") };
            format!("{} no_link {} {}", r.time.ns(), r.from, text(&bytes.data))
        }
        Record::Tx(r) => {
            let legs: String = r.legs.iter().map(|leg| format!(" -> {}@{}", leg.to, leg.planned.ns())).collect();
            format!("{} tx {} #{} {} {}{legs}", r.time.ns(), r.link, r.n, r.from, text(&data(&r.item)))
        }
        Record::End(r) => {
            let verdict = match r.verdict {
                Verdict::Passed => "passed".into(),
                Verdict::Failed(reason) => format!("failed {reason:?}"),
                Verdict::Stopped => "stopped".to_string(),
            };
            let links: String = r.links.iter().map(|(name, c)| format!(" {name}:{}", counters(c))).collect();
            let no_link: String = r.no_link.iter().map(|(name, n)| format!(" no_link {name}:{n}")).collect();
            format!("{} end {verdict}{links}{no_link}", r.time.ns())
        }
        // The kinds of milestone 3: no system of these tests makes one yet
        other => panic!("{other:?}"),
    }
}

/// `sent=delivered+lost+in_flight`.
pub fn counters(c: &Counters) -> String {
    assert_eq!(c.sent.get(), c.delivered.get() + c.lost.get() + c.in_flight.get());
    format!("{}={}+{}+{}", c.sent, c.delivered, c.lost, c.in_flight)
}

/// The lines whose kind of record is one of these, in their order.
pub fn only<'a>(lines: &'a [String], kinds: &[&str]) -> Vec<&'a str> {
    lines.iter().map(String::as_str).filter(|line| kinds.contains(&line.split(' ').nth(1).unwrap_or("run"))).collect()
}

// ---- a project and its run --------------------------------------------------------------------------------------------------

/// A system with everything that is needed to run it once.
pub struct Net {
    pub system: System,
    links: Vec<(String, Pipe)>,
    behaviours: Vec<(String, Behaviour)>,
    pub window: Option<WindowFn>,
    pub spoil: Option<Spoil>,
    pub sink: Memory,
}

impl Net {
    pub fn new(end: u64) -> Net {
        Net { system: System::new("test", Seed::from(1), t(end)), links: vec![], behaviours: vec![], window: None, spoil: None, sink: Memory::default() }
    }

    pub fn part(mut self, name: &str, ports: &[&str], behaviour: Behaviour) -> Net {
        let mut part = PartSpec::new(name, "core/test", Some(BehaviourRef::new("core", "test", Code::BuiltIn)));
        part.ports = ports.iter().map(|p| (p.to_string(), PortSpec::new("uart", false, None))).collect();
        self.system.parts.push(part);
        self.behaviours.push((name.into(), behaviour));
        self
    }

    /// A part without a behaviour. The host stops the test if there is a message for it.
    pub fn silent(mut self, name: &str, ports: &[&str]) -> Net {
        self = self.part(name, ports, quiet());
        self.system.parts.last_mut().unwrap().behaviour = None;
        self.behaviours.pop();
        self
    }

    /// The ports must exist already.
    pub fn link(mut self, name: &str, link: Pipe) -> Net {
        for end in &link.ends {
            let part = self.system.parts.iter_mut().find(|p| p.name == end.part()).unwrap();
            part.ports.get_mut(end.port()).unwrap().connected = true;
        }
        self.system.links.push(LinkSpec::new(name, "core/pipe", "pipe", Count::new(link.delay).unwrap(), link.ends.clone()));
        self.links.push((name.into(), link));
        self
    }

    /// Another behaviour for a part that exists.
    pub fn replace(mut self, name: &str, behaviour: Behaviour) -> Net {
        self.behaviours.iter_mut().find(|(part, _)| part == name).unwrap().1 = behaviour;
        self
    }

    /// Gives the engine another number of links than the system has.
    pub fn with_so_many_links(mut self, n: usize) -> Net {
        let last = self.links.last().unwrap().clone();
        self.links.resize(n, last);
        self
    }

    pub fn may_crash(mut self, part: &str) -> Net {
        self.system.expect_crash.insert(part.into());
        self
    }

    /// Everything in the order of names as text (rule 8), which is the order that `System` asks for.
    pub fn sorted(mut self) -> Net {
        self.system.parts.sort_by(|a, b| a.name.cmp(&b.name));
        self.system.links.sort_by(|a, b| a.name.cmp(&b.name));
        self.links.sort_by(|a, b| a.0.cmp(&b.0));
        self
    }

    /// Starts it as it stands, also if it stands wrong.
    pub fn start(self, order: Order, replies_backwards: bool) -> Result<Run, CannotRun> {
        let Net { system, links, behaviours, window, spoil, sink } = self;
        let number = |name: &str| u32::try_from(system.parts.iter().position(|p| p.name == name).unwrap()).unwrap();
        let heard = Shared::default();
        let host = Crew { behaviours: behaviours.into_iter().map(|(name, b)| (number(&name), b)).collect(), backwards: replies_backwards, spoil, heard: Arc::clone(&heard) };
        let window = window.unwrap_or_else(|| strict_window(&system));
        let names = system.parts.iter().map(|p| p.name.clone()).collect();
        let links = links.into_iter().map(|(_, link)| Box::new(link) as Box<dyn Link>).collect();
        let engine = Engine::new(&system, links, Box::new(host), sink.clone(), window, order)?;
        Ok(Run { engine, tape: sink, heard, names, steps: vec![] })
    }
}

/// A run on its way.
pub struct Run {
    pub engine: Engine<Memory>,
    pub tape: Memory,
    heard: Shared<Vec<ToPart>>,
    names: Vec<String>,
    /// Every instant that was finished.
    pub steps: Vec<Progress>,
}

impl Run {
    /// One instant. It checks what holds for every instant.
    pub fn step(&mut self) -> Result<(), Box<StepError>> {
        let now = self.engine.next_time().expect("an instant is left");
        assert!(self.steps.last().is_none_or(|last| last.time < now), "time stands still at {}", now.ns());
        let result = self.engine.step();
        self.engine.counters().values().for_each(|c| assert_eq!(c.sent.get(), c.delivered.get() + c.lost.get() + c.in_flight.get()));
        match result {
            Ok(progress) => {
                assert_eq!(progress.time, now, "`next_time` and `step` speak of the same instant");
                self.steps.push(progress);
                Ok(())
            }
            Err(error) => {
                assert_eq!(error.progress.time, now, "the error carries the unfinished instant");
                assert_eq!(self.engine.next_time(), None, "an error ends the run");
                Err(error)
            }
        }
    }

    /// Up to the end, or to the error that ends it.
    pub fn go(&mut self) -> Option<Box<StepError>> {
        while self.engine.next_time().is_some() {
            if let Err(error) = self.step() {
                return Some(error);
            }
            assert!(self.steps.len() < 10_000, "the run does not end");
        }
        None
    }

    /// Up to and with the instant `at`, which must exist.
    pub fn go_to(&mut self, at: u64) {
        while self.steps.last().is_none_or(|last| last.time < t(at)) {
            self.step().unwrap();
        }
        assert_eq!(self.steps.last().unwrap().time, t(at));
    }

    /// Goes on until there is no further instant, and then finishes.
    pub fn run_to_the_end(mut self, how: Finish) -> Outcome {
        let error = self.go();
        self.outcome(how, error)
    }

    /// Finishes here.
    pub fn finish(self, how: Finish) -> Outcome {
        self.outcome(how, None)
    }

    fn outcome(self, how: Finish, error: Option<Box<StepError>>) -> Outcome {
        let steps = self.steps;
        let end = self.engine.finish(how);
        let heard = self.heard.lock().unwrap().iter().map(|m| (self.names[m.part().0 as usize].clone(), m.clone())).collect();
        let records = self.tape.0.lock().unwrap().records.clone();
        Outcome { lines: lines(&records), records, steps, error, end, heard }
    }
}

/// All that a test may look at: what was recorded, what the parts were given, and what the caller got.
pub struct Outcome {
    pub records: Vec<Record>,
    pub lines: Vec<String>,
    pub steps: Vec<Progress>,
    pub error: Option<Box<StepError>>,
    pub end: Result<Finished<Memory>, NotFinished<Memory>>,
    pub heard: Vec<(String, ToPart)>,
}

impl Outcome {
    pub fn times(&self) -> Vec<u64> {
        self.steps.iter().map(|p| p.time.ns()).collect()
    }

    /// The recording without its first line, which must be a `run` line.
    pub fn after_run(&self) -> &[String] {
        assert_eq!(self.lines[0], "run");
        &self.lines[1..]
    }

    /// The turns of a part: the moment, and what arrived as `port:bytes`. The `start` is not in it.
    pub fn turns(&self, part: &str) -> Vec<(u64, Vec<String>)> {
        let mut turns = vec![];
        for (_, message) in self.heard.iter().filter(|(name, _)| name == part) {
            if let ToPart::Advance(a) = message {
                turns.push((a.time.ns(), a.arrivals.iter().map(|x| format!("{}:{}", x.port, text(&data(&x.item)))).collect()));
            }
        }
        turns
    }

    /// Who got a `stop`, in the order of names, and its reason.
    pub fn stops(&self) -> Vec<(&str, StopReason)> {
        let mut stops: Vec<_> = self.heard.iter().filter_map(|(name, m)| if let ToPart::Stop(stop) = m { Some((name.as_str(), stop.reason)) } else { None }).collect();
        stops.sort_by_key(|(name, _)| *name);
        stops
    }
}

pub const ORDERS: [Order; 5] = [Order::ByName, Order::Reversed, Order::Shuffled(1), Order::Shuffled(2), Order::Shuffled(77)];

/// Runs the project in every order of calling and visiting, each with the replies of the host in both directions. All
/// recordings must be equal, the caller must be told the same, and all parts must be given the same. `check` looks at each run.
pub fn in_every_order(make: impl Fn() -> Net, check: impl Fn(&Outcome)) {
    ends_in_every_order(Finish::AtEnd, make, check);
}

pub fn ends_in_every_order(how: Finish, make: impl Fn() -> Net, check: impl Fn(&Outcome)) {
    let mut first: Option<Outcome> = None;
    for order in ORDERS {
        for backwards in [false, true] {
            let outcome = make().sorted().start(order, backwards).unwrap().run_to_the_end(how);
            check(&outcome);
            let first = match &first {
                Some(first) => first,
                None => {
                    first = Some(outcome);
                    continue;
                }
            };
            assert_eq!(outcome.lines, first.lines, "{order:?} gives another recording");
            assert_eq!(outcome.records, first.records, "{order:?} gives another recording");
            assert_eq!(outcome.steps, first.steps, "{order:?} tells the caller something else");
            assert_eq!(outcome.end.as_ref().ok().map(|end| &end.summary), first.end.as_ref().ok().map(|end| &end.summary), "{order:?} gives another summary");
            for part in first.heard.iter().map(|(name, _)| name) {
                assert_eq!(outcome.turns(part), first.turns(part), "{order:?} gives {part} something else");
            }
        }
    }
}

/// `until` is `ahead` nanoseconds after now, and `echo` is this for every connected port.
pub fn wide_window(system: &System, ahead: u64, echo: u64) -> WindowFn {
    let strict = strict_window(system);
    Box::new(move |now, part| {
        let echo = strict(now, part).echo.into_keys().map(|port| (port, Count::new(echo).unwrap())).collect();
        Window::new(now.after(ahead).unwrap(), echo)
    })
}
