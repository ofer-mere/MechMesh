//! The loop: one pass through the steps for each instant (rules 6 and 7.1).
//!
//! | Step | Here |
//! |---|---|
//! | 1. Scenario | Nothing yet (milestone 3) |
//! | 2. Links deliver | [`Run::links_deliver`] |
//! | 3. Parts act | [`Run::parts_act`] |
//! | 4. Links decide | [`Run::links_decide`] |
//! | 5. Effects | Nothing yet (milestone 3) |
//!
//! **Why no recording depends on [`Order`]:** what is collected in one step from several parts or links is sorted before
//! anybody uses it. Parts and links stand in the order of their names, so the number of one is its place in that order.

use crate::held::{self, Held};
use crate::order::Caller;
use crate::{CannotRun, Finish, Finished, Life, NotFinished, Order, Progress, RunError, StepError, Summary, Window, WindowFn, check};
use mm_contract::{
    Advance, Arrival, Asked, ChangeError, Counters, CrashKind, Delivery, EndReason, EndRecord, EventSource, Host, LifeKind, LifeRecord, Link, LinkError, Next, NoLinkRecord,
    PartId, PartSpec, PortName, Present, Record, Reply, ReplyKind, RunRecord, RxRecord, Sent, Sink, Start, Stop, StopReason, System, TestRecord, TiePlace, TieRecord, ToPart,
    TxRecord, Value, Verdict,
};
use mm_types::{Count, Time};
use std::collections::{BTreeMap, BTreeSet};

const SECOND: u64 = 1_000_000_000;

pub struct Run<S> {
    end: Time,
    expect_crash: BTreeSet<String>,
    seed: mm_types::Seed,
    parts: Vec<PartNow>,
    links: Vec<LinkNow>,
    host: Box<dyn Host>,
    sink: S,
    window: WindowFn,
    caller: Caller,
    /// False only for the control: see [`Engine::unsorted_for_tests`](crate::Engine::unsorted_for_tests).
    sorts: bool,
    state: State,
    /// The last instant that was begun.
    last: Option<Time>,
    instants: u64,
    /// Up to which full second the recording was made safe.
    safe: u64,
    no_link: BTreeMap<PortName, Count>,
    dropped: usize,
    /// A part crashed that nobody expected to.
    crashed: bool,
}

enum State {
    Running,
    /// The end was worked through.
    Over,
    Failed(RunError),
}

struct PartNow {
    spec: PartSpec,
    ports: BTreeMap<String, (PortName, Option<usize>)>,
    life: PartLife,
    wake: Option<Time>,
    held: Held,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PartLife {
    /// It has no behaviour, or it is gone. It gets no message.
    Silent,
    /// It waits for its `start`.
    New,
    Started,
}

struct LinkNow {
    name: String,
    link: Box<dyn Link>,
    /// What [`Link::next`] said after the last call that could change it.
    next: Option<Time>,
    /// It is due, or got an offer in this instant.
    decides: bool,
    /// Its error in this instant. It ends the run.
    error: Option<LinkError>,
    /// It delivered something before anybody could send. Its own counters are not to be believed.
    invents: bool,
}

/// How a part goes: alone, or with the whole run.
enum Fall {
    Crash(CrashKind, String),
    Refused(String),
    NoAnswer(String),
    TooLong(String),
}

/// A delivery with the number of its link.
type Delivered = (usize, Delivery);

impl<S: Sink> Run<S> {
    pub fn new(system: &System, links: Vec<Box<dyn Link>>, host: Box<dyn Host>, mut sink: S, window: WindowFn, order: Order) -> Result<Run<S>, CannotRun> {
        let ports = check::system(system, &links)?;
        sink.put(&Record::Run(RunRecord::new(system.clone()))).map_err(CannotRun::Sink)?;
        let part = |(spec, ports): (&PartSpec, _)| PartNow {
            spec: spec.clone(),
            ports,
            life: if spec.behaviour.is_some() { PartLife::New } else { PartLife::Silent },
            wake: None,
            held: Held::default(),
        };
        let link = |(name, link): (String, Box<dyn Link>)| LinkNow { name, next: link.next(), link, decides: false, error: None, invents: false };
        Ok(Run {
            end: system.end,
            expect_crash: system.expect_crash.clone(),
            seed: system.seed.clone(),
            parts: system.parts.iter().zip(ports).map(part).collect(),
            links: system.links.iter().map(|l| l.name.clone()).zip(links).map(link).collect(),
            host,
            sink,
            window,
            caller: Caller::new(order),
            sorts: true,
            state: State::Running,
            last: None,
            instants: 0,
            safe: 0,
            no_link: BTreeMap::new(),
            dropped: 0,
            crashed: false,
        })
    }

    pub fn stop_sorting(&mut self) {
        self.sorts = false;
    }

    pub fn next_time(&self) -> Option<Time> {
        if !matches!(self.state, State::Running) {
            return None;
        }
        if self.last.is_none() {
            return Some(Time::ZERO);
        }
        let parts = self.parts.iter().flat_map(|p| [p.wake, p.held.next()]);
        parts.chain(self.links.iter().map(|l| l.next)).flatten().chain([self.end]).min()
    }

    pub fn step(&mut self) -> Result<Progress, Box<StepError>> {
        let Some(now) = self.next_time() else {
            return Err(Box::new(StepError::new(RunError::WrongState, Progress::new(self.last.unwrap_or_default()))));
        };
        self.last = Some(now);
        let mut progress = Progress::new(now);
        match self.instant(now, &mut progress) {
            Ok(()) => {
                self.instants += 1;
                if now == self.end {
                    self.state = State::Over;
                }
                Ok(progress)
            }
            Err(error) => {
                self.state = State::Failed(error.clone());
                Err(Box::new(StepError::new(error, progress)))
            }
        }
    }

    fn instant(&mut self, now: Time, progress: &mut Progress) -> Result<(), RunError> {
        let arrivals = self.links_deliver(now)?;
        let acted = self.parts_act(now, arrivals, progress)?;
        self.links_decide(now, &acted)?;
        let second = now.ns() / SECOND;
        if second > self.safe {
            self.sink.flush().map_err(RunError::Sink)?;
            self.safe = second;
        }
        Ok(())
    }

    fn put(&mut self, record: Record) -> Result<(), RunError> {
        self.sink.put(&record).map_err(RunError::Sink)
    }

    // ---- Step 2 ----------------------------------------------------------------------------------------------------------

    /// Every link that is due hands over what arrives now. Gives what each part hears, in the order of rule 13.4.
    ///
    /// The error of a link stays at the link: the parts act all the same, and [`Run::links_decide`] ends the run.
    fn links_deliver(&mut self, now: Time) -> Result<BTreeMap<usize, Vec<Arrival>>, RunError> {
        let mut due: Vec<usize> = (0..self.links.len()).filter(|l| self.links[*l].next == Some(now)).collect();
        self.caller.arrange(&mut due);
        let (mut delivered, mut out): (Vec<Delivered>, _) = (vec![], vec![]);
        for number in due {
            let link = &mut self.links[number];
            link.decides = true;
            link.link.deliver(now, &mut out);
            if now == Time::ZERO && !out.is_empty() {
                // Nobody can have sent it. What is not possible is not recorded
                (link.error, link.invents) = (Some(LinkError::NotLater), true);
                out.clear();
            }
            delivered.extend(out.drain(..).map(|d| (number, d)));
        }
        if self.sorts {
            delivered.sort_by(|(l, a), (m, b)| (l, a.n, &a.to).cmp(&(m, b.n, &b.to)));
        }
        for (link, d) in &delivered {
            let record = RxRecord::new(now, &self.links[*link].name, d.n, d.to.clone(), d.lost.clone());
            self.put(Record::Rx(record))?;
        }

        let mut heard: BTreeMap<usize, Vec<Delivery>> = BTreeMap::new();
        for (link, d) in delivered {
            let part = self.parts.binary_search_by(|p| p.spec.name.as_str().cmp(d.to.part())).ok();
            let Some(part) = part.filter(|p| self.parts[*p].ports.get(d.to.port()).is_some_and(|(_, on)| *on == Some(link))) else {
                // Only a link with a fault does this. Nobody can be handed it, and silence would hide it
                self.links[link].error.get_or_insert(LinkError::NotMyPort(d.to));
                continue;
            };
            // What was lost completely is no arrival, and a part that is gone or silent is handed nothing
            if !d.items.is_empty() && self.parts[part].life != PartLife::Silent {
                heard.entry(part).or_default().push(d);
            }
        }
        let mut arrivals = BTreeMap::new();
        for (part, mut heard) in heard {
            heard.sort_by_key(|d| d.sent_at);
            if self.sorts {
                heard.sort_by(|a, b| (a.sent_at, &a.to, &a.from, a.n).cmp(&(b.sent_at, &b.to, &b.from, b.n)));
            }
            for together in heard.chunk_by(|a, b| a.sent_at == b.sent_at) {
                // If all have one sender and one receiver, the number decided and no name
                if together.iter().any(|d| (&d.to, &d.from) != (&together[0].to, &together[0].from)) {
                    let order = together.iter().map(|d| TiePlace::new(d.to.clone(), d.from.clone())).collect();
                    self.sink.put(&Record::Tie(TieRecord::new(now, &self.parts[part].spec.name, order))).map_err(RunError::Sink)?;
                }
            }
            let items = |d: Delivery| {
                let port = d.to.port().to_string();
                d.items.into_iter().map(move |item| Arrival::new(port.clone(), item))
            };
            arrivals.insert(part, heard.into_iter().flat_map(items).collect());
        }
        Ok(arrivals)
    }

    // ---- Step 3 ----------------------------------------------------------------------------------------------------------

    /// Everybody with an arrival or a wake time acts once. All answers are collected before one is used. Gives all parts in
    /// the order in which they are used from here on: that of the names.
    fn parts_act(&mut self, now: Time, mut arrivals: BTreeMap<usize, Vec<Arrival>>, progress: &mut Progress) -> Result<Vec<usize>, RunError> {
        let is_due = |(number, part): (usize, &PartNow)| match part.life {
            PartLife::Silent => false,
            PartLife::New => true,
            PartLife::Started => part.wake == Some(now) || arrivals.contains_key(&number),
        };
        let mut due: Vec<usize> = (0..self.parts.len()).zip(&self.parts).filter(|p| is_due(*p)).map(|(number, _)| number).collect();
        self.caller.arrange(&mut due);
        let mut windows = BTreeMap::new();
        let mut batch = vec![];
        for number in &due {
            let window = (self.window)(now, id(*number));
            let part = &mut self.parts[*number];
            batch.push(match part.life {
                PartLife::New => ToPart::Start(start(*number, &part.spec, self.seed.clone(), &window)),
                _ => ToPart::Advance(Advance::new(id(*number), now, arrivals.remove(number).unwrap_or_default(), window.until, window.echo.clone())),
            });
            (part.life, part.wake) = (PartLife::Started, None);
            windows.insert(id(*number), (*number, window));
        }
        let replies = if batch.is_empty() { vec![] } else { self.host.exchange(batch) };
        // As many answers as questions, and one for each: then there is none too many
        if replies.len() != due.len() || !replies.iter().map(|r| r.part).collect::<BTreeSet<_>>().iter().eq(windows.keys()) {
            return Err(RunError::BadHost(format!("at {} ns {} parts were asked, and the {} answers do not fit to them", now.ns(), due.len(), replies.len())));
        }

        let mut order: Vec<usize> = (0..self.parts.len()).collect();
        if !self.sorts {
            order.sort_by_key(|n| replies.iter().position(|r| r.part == id(*n)).unwrap_or(usize::MAX));
        }
        // An answer changes only its own part, so the order of this loop shows nowhere
        let mut falls = BTreeMap::new();
        for Reply { part, what, .. } in replies {
            if let Some((number, window)) = windows.remove(&part) {
                if let Err(fall) = self.answer(number, now, &window, what) {
                    self.parts[number].life = PartLife::Silent;
                    falls.insert(number, fall);
                }
            }
        }

        let (mut records, mut lives, mut errors) = (vec![], vec![], BTreeMap::new());
        for number in &order {
            let part = &mut self.parts[*number];
            let name = &part.spec.name;
            if let Some(fall) = falls.remove(number) {
                let (what, text) = match fall {
                    Fall::Crash(kind, text) => {
                        self.dropped += std::mem::take(&mut part.held).len();
                        self.crashed |= !self.expect_crash.contains(name);
                        (LifeKind::Crashed(kind), text)
                    }
                    Fall::Refused(reason) => {
                        errors.insert(*number, RunError::Refused { part: name.clone(), reason: reason.clone() });
                        (LifeKind::Refused, reason)
                    }
                    Fall::NoAnswer(text) => {
                        errors.insert(*number, RunError::NoAnswer { part: name.clone(), text: text.clone() });
                        (LifeKind::NoAnswer, text)
                    }
                    Fall::TooLong(text) => {
                        errors.insert(*number, RunError::MessageTooLong { part: name.clone(), text: text.clone() });
                        (LifeKind::MessageTooLong, text)
                    }
                };
                lives.push(Life::new(LifeRecord::new(now, name, what), text));
            } else if let Some(record) = part.held.record(now, name) {
                if !record.outputs.is_empty() {
                    progress.outputs.insert(name.clone(), record.outputs.clone());
                }
                records.push(record);
            }
        }
        progress.lives.clone_from(&lives);
        for record in records {
            self.put(Record::Part(record))?;
        }
        for life in lives {
            self.put(Record::Life(life.record))?;
        }
        match errors.into_values().next() {
            Some(first) => Err(first),
            None => Ok(order),
        }
    }

    /// Uses one answer, or says how its part goes.
    fn answer(&mut self, number: usize, now: Time, window: &Window, what: ReplyKind) -> Result<(), Fall> {
        let part = &mut self.parts[number];
        let broken = |why: String| Fall::Crash(CrashKind::BrokeContract, why);
        match what {
            ReplyKind::Done(done) if done.part != id(number) => Err(broken(format!("it answered as part {}, and it is part {number}", done.part.0))),
            ReplyKind::Refuse(refuse) if refuse.part != id(number) => Err(broken(format!("it refused as part {}, and it is part {number}", refuse.part.0))),
            ReplyKind::Done(done) => {
                if let Some(error) = done.error() {
                    let (at, kind, text) = (error.at, error.kind.clone(), error.text.clone());
                    return Err(if at == now {
                        Fall::Crash(kind, text)
                    } else {
                        broken(format!("at {} ns it gave a crash the time {} ns. A crash has the time of the turn\n{text}", now.ns(), at.ns()))
                    });
                }
                held::check(&part.held, &done, &part.spec, now, window).map_err(broken)?;
                if let Next::Wake(at) = done.next {
                    part.wake = Some(at);
                }
                part.held.add(done, now, window);
                Ok(())
            }
            ReplyKind::Refuse(refuse) if now == Time::ZERO => Err(Fall::Refused(refuse.reason)),
            ReplyKind::Refuse(refuse) => Err(broken(format!("it refused, which it can do only at the start: {}", refuse.reason))),
            ReplyKind::Stopped => Err(broken("it answered `stopped`, and nobody had asked it to stop".into())),
            ReplyKind::Crashed { kind, text } => Err(Fall::Crash(kind, text)),
            ReplyKind::NoAnswer { text } => Err(Fall::NoAnswer(text)),
            ReplyKind::MessageTooLong { text } => Err(Fall::TooLong(text)),
        }
    }

    // ---- Step 4 ----------------------------------------------------------------------------------------------------------

    /// All items with the time of now go to their links, and then the links decide. Nothing is written or counted for this
    /// instant if one of them fails.
    fn links_decide(&mut self, now: Time, acted: &[usize]) -> Result<(), RunError> {
        let mut offers = vec![];
        for number in acted {
            let part = &mut self.parts[*number];
            for (port, item) in part.held.sent(now) {
                // The port exists: the answer was refused otherwise
                if let Some((name, link)) = part.ports.get(&port) {
                    offers.push((name.clone(), *link, item));
                }
            }
        }
        if self.sorts {
            // It keeps the sending order of each port. What was held was sent before
            offers.sort_by(|a, b| a.0.cmp(&b.0));
        }
        let mut open = vec![];
        for (from, link, item) in offers {
            let Some(link) = link else {
                open.push(NoLinkRecord::new(now, from, item));
                continue;
            };
            let link = &mut self.links[link];
            link.decides = true;
            if link.error.is_none() {
                link.error = link.link.offer(now, &from, &item).err();
            }
        }

        let mut deciding: Vec<usize> = (0..self.links.len()).filter(|l| self.links[*l].decides && self.links[*l].error.is_none()).collect();
        self.caller.arrange(&mut deciding);
        let (mut sent, mut out): (Vec<(usize, Sent)>, _) = (vec![], vec![]);
        for number in deciding {
            let link = &mut self.links[number];
            link.link.decide(now, &mut out);
            sent.extend(out.drain(..).map(|s| (number, s)));
            link.next = link.link.next();
            if link.next.is_some_and(|next| next <= now) {
                link.error = Some(LinkError::NotLater);
            }
        }
        for link in &mut self.links {
            link.decides = false;
            if let Some(error) = &link.error {
                return Err(RunError::Link { link: link.name.clone(), error: error.clone() });
            }
        }

        open.retain(|record| record.item.amount() > 0);
        for record in &open {
            let count = self.no_link.entry(record.from.clone()).or_default();
            // Nobody can send 2^53 bytes. If somebody does, the number stays at the largest that can be written
            *count = count.plus(record.item.amount()).unwrap_or(Count::MAX);
        }
        for record in open {
            self.put(Record::NoLink(record))?;
        }
        if self.sorts {
            sent.sort_by_key(|(link, s)| (*link, s.n));
        }
        for (link, sent) in sent {
            let record = TxRecord::of(now, &self.links[link].name, sent);
            self.put(Record::Tx(record))?;
        }
        Ok(())
    }

    // ---- The end ---------------------------------------------------------------------------------------------------------

    // The bodies of these six come with the package of the engine
    pub fn set_events(&mut self, _events: Box<dyn EventSource>, _present: &Present) {
        todo!("milestone 3, the package of the engine")
    }

    pub fn look_at(&mut self, _moments: &[Time]) {
        todo!("milestone 3, the package of the engine")
    }

    pub fn act(&mut self, _asked: Asked) -> Result<Time, ChangeError> {
        todo!("milestone 3, the package of the engine")
    }

    pub fn link_outputs(&self) -> BTreeMap<String, BTreeMap<String, Value>> {
        todo!("milestone 3, the package of the engine")
    }

    pub fn powered(&self) -> BTreeMap<String, bool> {
        todo!("milestone 3, the package of the engine")
    }

    pub fn finish_with(self, _how: Finish, _tests: Vec<TestRecord>) -> Result<Finished<S>, NotFinished<S>> {
        todo!("milestone 3, the package of the engine")
    }

    pub fn counters(&self) -> BTreeMap<String, Counters> {
        self.links.iter().map(|l| (l.name.clone(), if l.invents { Counters::default() } else { l.link.counters() })).collect()
    }

    pub fn flush(&mut self) -> Result<(), RunError> {
        if matches!(self.state, State::Failed(_)) {
            return Err(RunError::WrongState);
        }
        self.sink.flush().map_err(|e| {
            let error = RunError::Sink(e);
            self.state = State::Failed(error.clone());
            error
        })
    }

    /// The table at [`Engine::finish`](crate::Engine::finish), row by row.
    pub fn finish(mut self, how: Finish) -> Result<Finished<S>, NotFinished<S>> {
        let over = matches!(self.state, State::Over);
        let (reason, verdict) = match (&self.state, how) {
            (State::Failed(error), _) => (StopReason::Failed, error.end_reason().map(Verdict::Failed).ok_or(error.clone())),
            (State::Running, Finish::AtEnd) => (StopReason::Failed, Err(RunError::WrongState)),
            _ => {
                let failed = self.crashed.then_some(Verdict::Failed(EndReason::Crashed));
                let (reason, verdict) = if over { (StopReason::Finished, Verdict::Passed) } else { (StopReason::Stopped, Verdict::Stopped) };
                (reason, Ok(failed.unwrap_or(verdict)))
            }
        };
        if !matches!(verdict, Err(RunError::BadHost(_))) {
            self.stop(reason);
        }
        let links = self.counters();
        let written = verdict.and_then(|verdict| {
            let mut end = EndRecord::new(self.last.unwrap_or_default(), verdict, links.clone());
            end.no_link.clone_from(&self.no_link);
            self.sink.put(&Record::End(end)).and_then(|()| self.sink.flush()).map_err(RunError::Sink)?;
            Ok(verdict)
        });
        match written {
            Ok(verdict) => {
                let (time, held) = (self.last.unwrap_or_default(), count(self.held()));
                let summary = Summary::new(verdict, time, links, self.no_link, count(self.instants), held, count(self.dropped as u64));
                Ok(Finished { summary, sink: self.sink })
            }
            Err(error) => Err(NotFinished { error, links, sink: self.sink }),
        }
    }

    /// What comes back is not looked at.
    fn stop(&mut self, reason: StopReason) {
        let mut alive: Vec<usize> = (0..self.parts.len()).filter(|p| self.parts[*p].life == PartLife::Started).collect();
        self.caller.arrange(&mut alive);
        if !alive.is_empty() {
            self.host.exchange(alive.into_iter().map(|number| ToPart::Stop(Stop::new(id(number), reason))).collect());
        }
    }

    /// How many entries wait for a moment that has not come. What an unfinished instant left behind is not among them.
    fn held(&self) -> u64 {
        let now = self.last.unwrap_or_default();
        self.parts.iter().map(|p| p.held.after(now) as u64).sum()
    }
}

fn id(number: usize) -> PartId {
    PartId(u32::try_from(number).expect("no system has 2^32 parts"))
}

fn count(n: u64) -> Count {
    Count::new(n).unwrap_or(Count::MAX)
}

fn start(number: usize, spec: &PartSpec, seed: mm_types::Seed, window: &Window) -> Start {
    let behaviour = spec.behaviour.as_ref().map(|b| b.name.as_str()).unwrap_or_default();
    let mut start = Start::new(id(number), &spec.name, behaviour, seed, window.until);
    start.settings.clone_from(&spec.settings);
    start.ports.clone_from(&spec.ports);
    start.messages.clone_from(&spec.messages);
    start.start_offset = spec.start_offset;
    start.echo.clone_from(&window.echo);
    start
}
