//! The loop: one pass through the steps for each instant (rules 6 and 7.1).
//!
//! | Step | Here |
//! |---|---|
//! | 1. Events | [`Run::change`] |
//! | 2. Links deliver | [`Run::links_deliver`] |
//! | 3. Parts act | [`Run::parts_act`] |
//! | 4. Links decide | [`Run::links_decide`] |
//!
//! **Why no recording depends on [`Order`]:** what is collected in one step from several parts or links is sorted before
//! anybody uses it. Parts and links stand in the order of their names, so the number of one is its place in that order.

use crate::held::{self, Held};
use crate::order::Caller;
use crate::{Arrived, CannotRun, Finish, Finished, Life, NotFinished, Order, Progress, RunError, StepError, Summary, Window, WindowFn, check};
use mm_contract::{
    Advance, Arrival, Change, Counters, CrashKind, Delivery, DropRecord, Dropped, EndReason, EndRecord, EventSource, Host, Item, LifeKind, LifeRecord, Link, LinkError, Next,
    NoLinkRecord, Offer, PartId, PartSpec, PortName, Record, Reply, ReplyKind, Report, ReportRecord, RunRecord, RxRecord, Sent, Sink, Start, Stop, StopReason, System, TestRecord,
    TestResult, TiePlace, TieRecord, ToPart, TxRecord, Value, Verdict,
};
use mm_types::{Count, Time};
use std::collections::{BTreeMap, BTreeSet};

mod events;

const SECOND: u64 = 1_000_000_000;

pub struct Run<S> {
    system: System,
    parts: Vec<PartNow>,
    links: Vec<LinkNow>,
    /// None: nothing changes by itself.
    events: Option<Box<dyn EventSource>>,
    /// Moments that are still to come at which somebody wants to look.
    looks: BTreeSet<Time>,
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
    /// See [`Progress::happened`].
    happened: bool,
}

enum State {
    Running,
    /// The end was worked through.
    Over,
    Failed(RunError),
}

struct PartNow {
    ports: BTreeMap<String, (PortName, Option<usize>)>,
    life: PartLife,
    /// How many starts it got.
    lives: u64,
    wake: Option<Time>,
    held: Held,
    differs: events::Differs,
    /// What events changed in this instant, in their order.
    changes: Vec<Change>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PartLife {
    /// It has no power, whatever else is true of it. It gets no message.
    Off,
    /// It has no behaviour, or it is gone. It gets no message.
    Silent,
    /// It waits for its `start`.
    New,
    Started,
}

impl PartLife {
    /// After it got its power.
    fn with_power(spec: &PartSpec) -> PartLife {
        if spec.behaviour.is_some() { PartLife::New } else { PartLife::Silent }
    }
}

struct LinkNow {
    link: Box<dyn Link>,
    /// What [`Link::next`] said after the last call that could change it.
    next: Option<Time>,
    /// It has its turn in this instant: it asked for it, it was changed, or it got an offer.
    due: bool,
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

/// Takes everything out, each with the number of its link.
fn one_link_each<T>(link: usize, out: &mut Vec<T>) -> impl Iterator<Item = (usize, T)> {
    out.drain(..).map(move |one| (link, one))
}

impl<S: Sink> Run<S> {
    pub fn new(system: &System, links: Vec<Box<dyn Link>>, host: Box<dyn Host>, mut sink: S, window: WindowFn, order: Order) -> Result<Run<S>, CannotRun> {
        let ports = check::system(system, &links)?;
        sink.put(&Record::Run(RunRecord::new(system.clone()))).map_err(CannotRun::Sink)?;
        let part = |(spec, ports): (&PartSpec, _)| PartNow {
            ports,
            life: if spec.powered { PartLife::with_power(spec) } else { PartLife::Off },
            lives: 0,
            wake: None,
            held: Held::default(),
            differs: events::Differs::default(),
            changes: vec![],
        };
        let link = |link: Box<dyn Link>| LinkNow { next: link.next(), link, due: false, error: None, invents: false };
        Ok(Run {
            system: system.clone(),
            parts: system.parts.iter().zip(ports).map(part).collect(),
            links: links.into_iter().map(link).collect(),
            events: None,
            looks: BTreeSet::new(),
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
            happened: false,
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
        let asked = [self.events.as_ref().and_then(|events| events.next()), self.looks.first().copied()];
        parts.chain(self.links.iter().map(|l| l.next)).chain(asked).flatten().chain([self.system.end]).min()
    }

    pub fn look_at(&mut self, moments: &[Time]) {
        let (last, end) = (self.last, self.system.end);
        self.looks.extend(moments.iter().filter(|at| last.is_none_or(|last| **at > last) && **at <= end));
    }

    /// The place of a part in the order of the names.
    fn number(&self, part: &str) -> Option<usize> {
        self.system.parts.binary_search_by(|p| p.name.as_str().cmp(part)).ok()
    }

    /// Nothing is left of what the part wanted to do.
    fn forget(&mut self, part: usize) {
        let part = &mut self.parts[part];
        part.wake = None;
        self.dropped += std::mem::take(&mut part.held).len();
    }

    /// A part has crashed. It still has its power.
    fn crash(&mut self, part: usize) {
        self.forget(part);
        self.parts[part].life = PartLife::Silent;
        self.crashed |= !self.system.expect_crash.contains(&self.system.parts[part].name);
    }

    pub fn step(&mut self) -> Result<Progress, Box<StepError>> {
        let Some(now) = self.next_time() else {
            return Err(Box::new(StepError::new(RunError::WrongState, Progress::new(self.last.unwrap_or_default()))));
        };
        let mut progress = Progress::new(now);
        self.happened = false;
        let done = match self.last.replace(now) {
            // Links and parts are held to this in steps 3 and 4, so only the source of the events is left
            Some(last) if now <= last => Err(RunError::BadHost(format!("the source of the events asks for {} ns, and {} ns is over", now.ns(), last.ns()))),
            last => self.instant(now, last.is_none(), &mut progress),
        };
        progress.lives.sort_by(|a, b| a.record.name.cmp(&b.record.name));
        progress.happened = self.happened;
        match done {
            Ok(()) => {
                self.instants += 1;
                if now == self.system.end {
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

    fn instant(&mut self, now: Time, first: bool, progress: &mut Progress) -> Result<(), RunError> {
        self.looks.remove(&now);
        self.change(now, first, progress)?;
        let arrivals = self.links_deliver(now, progress)?;
        let acted = self.parts_act(now, arrivals, progress)?;
        self.links_decide(now, &acted, progress)?;
        let second = now.ns() / SECOND;
        if second > self.safe {
            self.sink.flush().map_err(RunError::Sink)?;
            self.safe = second;
        }
        Ok(())
    }

    fn put(&mut self, record: Record) -> Result<(), RunError> {
        self.happened = true;
        self.sink.put(&record).map_err(RunError::Sink)
    }

    fn put_drops(&mut self, now: Time, mut drops: Vec<(usize, Dropped)>) -> Result<(), RunError> {
        if self.sorts {
            drops.sort_by_key(|(link, d)| (*link, d.n));
        }
        drops.into_iter().try_for_each(|(link, d)| self.put(Record::Drop(DropRecord::new(now, &self.system.links[link].name, d))))
    }

    // ---- Step 2 ----------------------------------------------------------------------------------------------------------

    /// Every link that is due hands over what arrives now, and says what it has to say by itself. Gives what each part hears: first the arrivals,
    /// in the order of rule 13.4, then what the links say, in the order of the ports.
    ///
    /// The error of a link stays at the link: the parts act all the same, and [`Run::links_decide`] ends the run.
    fn links_deliver(&mut self, now: Time, progress: &mut Progress) -> Result<BTreeMap<usize, Vec<Arrival>>, RunError> {
        let mut due: Vec<usize> = (0..self.links.len()).filter(|l| self.links[*l].due || self.links[*l].next == Some(now)).collect();
        self.caller.arrange(&mut due);
        let (mut delivered, mut said, mut drops): (Vec<Delivered>, Vec<(usize, Report)>, _) = (vec![], vec![], vec![]);
        let (mut arrived, mut says, mut dropped) = (vec![], vec![], vec![]);
        for number in due {
            let link = &mut self.links[number];
            link.due = true;
            link.link.deliver(now, &mut arrived);
            link.link.report(now, &mut says);
            link.link.drops(now, &mut dropped);
            if now == Time::ZERO && !(arrived.is_empty() && says.is_empty()) {
                // Nobody can have sent it, and nothing can have happened. What is not possible is not recorded
                (link.error, link.invents) = (Some(LinkError::NotLater), !arrived.is_empty());
                arrived.clear();
                says.clear();
            }
            delivered.extend(one_link_each(number, &mut arrived));
            said.extend(one_link_each(number, &mut says));
            drops.extend(one_link_each(number, &mut dropped));
        }
        if self.sorts {
            delivered.sort_by(|(l, a), (m, b)| (l, a.n, &a.to).cmp(&(m, b.n, &b.to)));
            // It keeps the order in which the link gave several for one port
            said.sort_by(|(l, a), (m, b)| (l, &a.to).cmp(&(m, &b.to)));
        }
        for (link, d) in &delivered {
            let record = RxRecord::new(now, &self.system.links[*link].name, d.n, d.to.clone(), d.lost.clone());
            self.put(Record::Rx(record))?;
            if !d.items.is_empty() {
                progress.arrivals.push(Arrived::new(*link, d.sent_at));
            }
        }
        for (link, report) in &said {
            let record = ReportRecord::new(now, &self.system.links[*link].name, report.clone());
            self.put(Record::Report(record))?;
        }

        let mut heard: BTreeMap<usize, Vec<Delivery>> = BTreeMap::new();
        for (link, d) in delivered {
            // What was lost completely is no arrival
            if let Some(part) = self.hears(link, &d.to).filter(|_| !d.items.is_empty()) {
                heard.entry(part).or_default().push(d);
            }
        }
        let mut arrivals: BTreeMap<usize, Vec<Arrival>> = BTreeMap::new();
        for (part, mut heard) in heard {
            heard.sort_by_key(|d| d.sent_at);
            if self.sorts {
                heard.sort_by(|a, b| (a.sent_at, &a.to, &a.from, a.n).cmp(&(b.sent_at, &b.to, &b.from, b.n)));
            }
            for together in heard.chunk_by(|a, b| a.sent_at == b.sent_at) {
                // If all have one sender and one receiver, the number decided and no name
                if together.iter().any(|d| (&d.to, &d.from) != (&together[0].to, &together[0].from)) {
                    let order = together.iter().map(|d| TiePlace::new(d.to.clone(), d.from.clone())).collect();
                    self.put(Record::Tie(TieRecord::new(now, &self.system.parts[part].name, order)))?;
                }
            }
            let items = |d: Delivery| {
                let port = d.to.port().to_string();
                d.items.into_iter().map(move |item| Arrival::new(port.clone(), item))
            };
            arrivals.insert(part, heard.into_iter().flat_map(items).collect());
        }
        if self.sorts {
            // One part can have ports on several links
            said.sort_by(|(_, a), (_, b)| a.to.cmp(&b.to));
        }
        for (link, report) in said {
            if let Some(part) = self.hears(link, &report.to) {
                arrivals.entry(part).or_default().push(Arrival::new(report.to.port(), Item::Report(report.what)));
            }
        }
        self.put_drops(now, drops)?;
        Ok(arrivals)
    }

    /// The part that is handed what this link brings to this port. None if the part is gone, has no power or begins only now: then the records
    /// say it, and nobody is told.
    fn hears(&mut self, link: usize, port: &PortName) -> Option<usize> {
        let part = self.number(port.part()).filter(|p| self.parts[*p].ports.get(port.port()).is_some_and(|(_, on)| *on == Some(link)));
        if part.is_none() {
            // Only a link with a fault does this. Nobody can be handed it, and silence would hide it
            self.links[link].error.get_or_insert(LinkError::NotMyPort(port.clone()));
        }
        part.filter(|part| self.parts[*part].life == PartLife::Started)
    }

    // ---- Step 3 ----------------------------------------------------------------------------------------------------------

    /// Everybody with a change, an arrival or a wake time acts once. All answers are collected before one is used. Gives all parts in
    /// the order in which they are used from here on: that of the names.
    fn parts_act(&mut self, now: Time, mut arrivals: BTreeMap<usize, Vec<Arrival>>, progress: &mut Progress) -> Result<Vec<usize>, RunError> {
        let is_due = |(number, part): (usize, &PartNow)| match part.life {
            PartLife::Off | PartLife::Silent => false,
            PartLife::New => true,
            PartLife::Started => part.wake == Some(now) || arrivals.contains_key(&number) || !part.changes.is_empty(),
        };
        let mut due: Vec<usize> = (0..self.parts.len()).zip(&self.parts).filter(|p| is_due(*p)).map(|(number, _)| number).collect();
        self.caller.arrange(&mut due);
        let mut windows = BTreeMap::new();
        let mut batch = vec![];
        for number in &due {
            let window = (self.window)(now, id(*number));
            let part = &mut self.parts[*number];
            let changes = std::mem::take(&mut part.changes);
            let starts = part.life == PartLife::New;
            batch.push(if starts {
                let mut start = start(id(*number), &self.system.parts[*number], self.system.seed.clone(), &window);
                (start.at, start.life) = (now, count(part.lives));
                // At 0 the events of 0 themselves: a part gets no `advance` then
                start.changes = if now == Time::ZERO { changes } else { part.differs.changes().to_vec() };
                part.lives += 1;
                ToPart::Start(start)
            } else {
                let mut advance = Advance::new(id(*number), now, arrivals.remove(number).unwrap_or_default(), window.until, window.echo.clone());
                advance.changes = changes;
                ToPart::Advance(advance)
            });
            (part.life, part.wake) = (PartLife::Started, None);
            windows.insert(id(*number), (*number, window, starts));
        }
        // Who has no turn now is told at its next start what is different then
        self.parts.iter_mut().for_each(|part| part.changes.clear());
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
            if let Some((number, window, starts)) = windows.remove(&part) {
                if let Err(fall) = self.answer(number, now, starts, &window, what) {
                    self.parts[number].life = PartLife::Silent;
                    falls.insert(number, fall);
                }
            }
        }

        let (mut records, mut lives, mut errors) = (vec![], vec![], BTreeMap::new());
        for number in &order {
            let name = &self.system.parts[*number].name.clone();
            if let Some(fall) = falls.remove(number) {
                let (what, text) = match fall {
                    Fall::Crash(kind, text) => {
                        self.crash(*number);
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
            } else if let Some(record) = self.parts[*number].held.record(now, name) {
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
    fn answer(&mut self, number: usize, now: Time, starts: bool, window: &Window, what: ReplyKind) -> Result<(), Fall> {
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
                held::check(&part.held, &done, &self.system.parts[number], now, window).map_err(broken)?;
                if let Next::Wake(at) = done.next {
                    part.wake = Some(at);
                }
                part.held.add(done, now, window);
                Ok(())
            }
            ReplyKind::Refuse(refuse) if starts => Err(Fall::Refused(refuse.reason)),
            ReplyKind::Refuse(refuse) => Err(broken(format!("it refused, which it can do only at the start: {}", refuse.reason))),
            ReplyKind::Stopped => Err(broken("it answered `stopped`, and nobody had asked it to stop".into())),
            ReplyKind::Crashed { kind, text } => Err(Fall::Crash(kind, text)),
            ReplyKind::NoAnswer { text } => Err(Fall::NoAnswer(text)),
            ReplyKind::MessageTooLong { text } => Err(Fall::TooLong(text)),
        }
    }

    // ---- Step 4 ----------------------------------------------------------------------------------------------------------

    /// All items with the time of now go to their links, and then the links decide. Nothing is written or counted for this
    /// instant if one of them fails, but the parts that ended.
    ///
    /// **A part that sent something that its link cannot carry ends here.** What came before it in the order of the offers stands, and
    /// everything after it is dropped: also what this part sent on its other ports.
    fn links_decide(&mut self, now: Time, acted: &[usize], progress: &mut Progress) -> Result<(), RunError> {
        let mut offers = vec![];
        for number in acted {
            let part = &mut self.parts[*number];
            for (port, item) in part.held.sent(now) {
                self.happened |= !matches!(&item, Offer::Bytes(bytes) if bytes.data.is_empty());
                // The port exists: the answer was refused otherwise
                if let Some((name, link)) = part.ports.get(&port) {
                    offers.push((name.clone(), *number, *link, item));
                }
            }
        }
        if self.sorts {
            // It keeps the sending order of each port. What was held was sent before
            offers.sort_by(|a, b| a.0.cmp(&b.0));
        }
        let (mut open, mut at_fault) = (vec![], BTreeMap::new());
        for (from, part, link, item) in offers {
            if at_fault.contains_key(&part) {
                self.dropped += 1;
                continue;
            }
            let Some(link) = link else {
                open.push(NoLinkRecord::new(now, from, item));
                continue;
            };
            let link = &mut self.links[link];
            link.due = true;
            if link.error.is_none() {
                match link.link.offer(now, &from, &item) {
                    Err(error @ LinkError::AtFault { .. }) => drop(at_fault.insert(part, error.to_string())),
                    other => link.error = other.err(),
                }
            }
        }
        let mut lives = vec![];
        for (part, text) in at_fault {
            self.crash(part);
            lives.push(Life::new(LifeRecord::new(now, &self.system.parts[part].name, LifeKind::Crashed(CrashKind::BrokeContract)), text));
        }
        progress.lives.extend_from_slice(&lives);

        let mut deciding: Vec<usize> = (0..self.links.len()).filter(|l| self.links[*l].due && self.links[*l].error.is_none()).collect();
        self.caller.arrange(&mut deciding);
        let (mut sent, mut drops): (Vec<(usize, Sent)>, _) = (vec![], vec![]);
        let (mut out, mut dropped) = (vec![], vec![]);
        for number in deciding {
            let link = &mut self.links[number];
            link.link.decide(now, &mut out);
            link.link.drops(now, &mut dropped);
            sent.extend(one_link_each(number, &mut out));
            drops.extend(one_link_each(number, &mut dropped));
            link.next = link.link.next();
            if link.next.is_some_and(|next| next <= now) {
                link.error = Some(LinkError::NotLater);
            }
        }
        self.links.iter_mut().for_each(|link| link.due = false);
        let mut errors = self.links.iter().zip(&self.system.links).filter_map(|(link, spec)| Some((link.error.clone()?, spec.name.clone())));
        if let Some((error, link)) = errors.next() {
            drop(errors);
            lives.into_iter().try_for_each(|life| self.put(Record::Life(life.record)))?;
            return Err(RunError::Link { link, error });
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
        for life in lives {
            self.put(Record::Life(life.record))?;
        }
        if self.sorts {
            sent.sort_by_key(|(link, s)| (*link, s.n));
        }
        for (link, sent) in sent {
            let record = TxRecord::of(now, &self.system.links[link].name, sent);
            self.put(Record::Tx(record))?;
        }
        self.put_drops(now, drops)
    }

    // ---- The end ---------------------------------------------------------------------------------------------------------

    pub fn link_outputs(&self) -> BTreeMap<String, BTreeMap<String, Value>> {
        let outputs = |link: &LinkNow| {
            let mut out = BTreeMap::new();
            link.link.outputs(self.last.unwrap_or_default(), &mut out);
            out
        };
        self.system.links.iter().zip(&self.links).map(|(spec, link)| (spec.name.clone(), outputs(link))).collect()
    }

    pub fn powered(&self) -> BTreeMap<String, bool> {
        self.system.parts.iter().zip(&self.parts).map(|(spec, part)| (spec.name.clone(), part.life != PartLife::Off)).collect()
    }

    pub fn counters(&self) -> BTreeMap<String, Counters> {
        let counters = |link: &LinkNow| if link.invents { Counters::default() } else { link.link.counters() };
        self.system.links.iter().zip(&self.links).map(|(spec, link)| (spec.name.clone(), counters(link))).collect()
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
    pub fn finish(self, how: Finish) -> Result<Finished<S>, NotFinished<S>> {
        self.finish_with(how, vec![])
    }

    /// With the two rows at [`Engine::finish_with`](crate::Engine::finish_with).
    pub fn finish_with(mut self, how: Finish, tests: Vec<TestRecord>) -> Result<Finished<S>, NotFinished<S>> {
        let over = matches!(self.state, State::Over);
        let (reason, verdict) = match (&self.state, how) {
            (State::Failed(error), _) => (StopReason::Failed, error.end_reason().map(Verdict::Failed).ok_or(error.clone())),
            (State::Running, Finish::AtEnd) => (StopReason::Failed, Err(RunError::WrongState)),
            _ => {
                let has = |result| tests.iter().any(|test| test.result == result);
                let reasons = [(self.crashed, EndReason::Crashed), (has(TestResult::Failed), EndReason::TestFailed), (has(TestResult::Invalid), EndReason::TestInvalid)];
                let failed = reasons.into_iter().find(|(is, _)| *is).map(|(_, reason)| Verdict::Failed(reason));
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
            tests.into_iter().try_for_each(|test| self.put(Record::Test(test)))?;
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

fn start(part: PartId, spec: &PartSpec, seed: mm_types::Seed, window: &Window) -> Start {
    let behaviour = spec.behaviour.as_ref().map(|b| b.name.as_str()).unwrap_or_default();
    let mut start = Start::new(part, &spec.name, behaviour, seed, window.until);
    start.settings.clone_from(&spec.settings);
    start.ports.clone_from(&spec.ports);
    start.messages.clone_from(&spec.messages);
    start.payload.clone_from(&spec.payload);
    start.start_offset = spec.start_offset;
    start.echo.clone_from(&window.echo);
    start
}
