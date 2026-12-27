//! What the engine's rule tests of milestone 3 are made of: small systems with parts, links and a source of events of their own, and [`Runs`], so
//! that one check can be tried on the engine and on a small engine with a mistake. Nothing here knows how the engine is written.

#![allow(dead_code)]

use mm_contract::*;
use mm_engine::*;
use mm_types::{Count, Seed, Time};
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

pub type Shared<T> = Arc<Mutex<T>>;

pub fn t(ns: u64) -> Time {
    Time::new(ns).unwrap()
}
pub fn count(n: u64) -> Count {
    Count::new(n).unwrap()
}
/// Takes out what `f` says, and keeps the rest in its order.
pub fn take_if<T>(list: &mut Vec<T>, f: impl Fn(&T) -> bool) -> Vec<T> {
    let (out, rest) = std::mem::take(list).into_iter().partition(f);
    *list = rest;
    out
}

pub fn port(name: &str) -> PortName {
    PortName::try_from(name.to_string()).unwrap()
}
pub fn whole(n: u32) -> Value {
    Value::from(n)
}

// ---- what a check needs of an engine --------------------------------------------------------------------------------------------------------

/// The methods of [`Engine`], so that a small engine of the tests can stand in its place.
pub trait Runs {
    fn set_events(&mut self, events: Box<dyn EventSource>, present: &Present);
    fn look_at(&mut self, moments: &[Time]);
    fn act(&mut self, asked: Asked) -> Result<Time, ChangeError>;
    fn link_outputs(&self) -> BTreeMap<String, BTreeMap<String, Value>>;
    fn powered(&self) -> BTreeMap<String, bool>;
    fn next_time(&self) -> Option<Time>;
    fn step(&mut self) -> Result<Progress, Box<StepError>>;
    fn finish_with(self: Box<Self>, how: Finish, tests: Vec<TestRecord>) -> Result<Summary, RunError>;
}

impl Runs for Engine<Tape> {
    fn set_events(&mut self, events: Box<dyn EventSource>, present: &Present) {
        Engine::set_events(self, events, present);
    }
    fn look_at(&mut self, moments: &[Time]) {
        Engine::look_at(self, moments);
    }
    fn act(&mut self, asked: Asked) -> Result<Time, ChangeError> {
        Engine::act(self, asked)
    }
    fn link_outputs(&self) -> BTreeMap<String, BTreeMap<String, Value>> {
        Engine::link_outputs(self)
    }
    fn powered(&self) -> BTreeMap<String, bool> {
        Engine::powered(self)
    }
    fn next_time(&self) -> Option<Time> {
        Engine::next_time(self)
    }
    fn step(&mut self) -> Result<Progress, Box<StepError>> {
        Engine::step(self)
    }
    fn finish_with(self: Box<Self>, how: Finish, tests: Vec<TestRecord>) -> Result<Summary, RunError> {
        Engine::finish_with(*self, how, tests).map(|end| end.summary).map_err(|end| end.error)
    }
}

/// Everything that an engine gets when it is made.
pub struct Given {
    pub system: System,
    pub links: Vec<Box<dyn Link>>,
    pub host: Box<dyn Host>,
    pub tape: Tape,
    pub window: WindowFn,
    pub order: Order,
}
pub type Make<'a> = &'a dyn Fn(Given) -> Box<dyn Runs>;

pub fn the_engine(given: Given) -> Box<dyn Runs> {
    let Given { system, links, host, tape, window, order } = given;
    Box::new(Engine::new(&system, links, host, tape, window, order).unwrap())
}

/// The recording as short lines.
#[derive(Clone, Default)]
pub struct Tape(pub Shared<Vec<Record>>);

impl Sink for Tape {
    fn put(&mut self, record: &Record) -> Result<(), SinkError> {
        self.0.lock().unwrap().push(record.clone());
        Ok(())
    }
    fn flush(&mut self) -> Result<(), SinkError> {
        Ok(())
    }
}

// ---- words ----------------------------------------------------------------------------------------------------------------------------------

fn text(data: &[u8]) -> String {
    String::from_utf8_lossy(data).into_owned()
}
fn value(value: &Value) -> String {
    match value {
        Value::Whole(n) => n.get().to_string(),
        other => format!("{other:?}"),
    }
}
pub fn item(item: &Item) -> String {
    match item {
        Item::Bytes(b) => text(&b.data),
        Item::Request(r) => format!("ask{}", r.id),
        Item::Response(r) => format!("answer{}={}", r.id, text(&r.data.data)),
        Item::Report(what) => format!("says-{}", says(what)),
        other => format!("{other:?}"),
    }
}
fn offered(offer: &Offer) -> String {
    match offer {
        Offer::Bytes(b) => text(&b.data),
        Offer::Request(r) => format!("ask{}", r.id),
        other => format!("{other:?}"),
    }
}
fn says(what: &What) -> String {
    match what {
        What::Up(up) => (if *up { "up" } else { "down" }).into(),
        other => format!("{other:?}"),
    }
}
pub fn link_change(change: &LinkChange) -> String {
    match change {
        LinkChange::Cut => "cut".into(),
        LinkChange::Restore => "restore".into(),
        LinkChange::Set { key, value: v, .. } => format!("{key}={}", value(v)),
        LinkChange::Plug { port, inside } => format!("{port} {}", if *inside { "in" } else { "out" }),
        LinkChange::Power { port, on } => format!("{port} {}", if *on { "on" } else { "off" }),
        LinkChange::PortValue { port, key, value: v } => format!("{port}.{key}={}", value(v)),
        other => format!("{other:?}"),
    }
}
fn change(change: &Change) -> String {
    match change {
        Change::Part(PartChange::Setting { key, value: v }) => format!("{key}={}", value(v)),
        Change::Part(PartChange::Fault { key, value: v }) => format!("fault-{key}={}", value(v)),
        Change::Port { port, change: PortChange::Plug { inside } } => format!("{port}-{}", if *inside { "in" } else { "out" }),
        Change::Port { port, change: PortChange::Value { key, value: v } } => format!("{port}-{key}={}", value(v)),
        other => format!("{other:?}"),
    }
}
fn does(does: &Does) -> String {
    match does {
        Does::Link { link, change } => format!("{link} {}", link_change(change)),
        Does::Part { part, change: c } => format!("{part} {}", change(&Change::Part(c.clone()))),
        Does::Port { port, change: c } => format!("{} {}", port.part(), change(&Change::Port { port: port.port().into(), change: c.clone() })),
        Does::Power { part, on } => format!("{part} {}", if *on { "on" } else { "off" }),
        Does::Restart { part } => format!("{part} restart"),
        Does::Note { text } => format!("note {text}"),
        other => format!("{other:?}"),
    }
}

/// One record as one line: its time, its kind, and what it says.
fn line(record: &Record) -> String {
    match record {
        Record::Run(_) => "run".into(),
        Record::Asked(r) => format!("{} asked #{} {}", r.time.ns(), r.number, does(&r.verb.does())),
        Record::Event(r) => format!("{} event #{} {}{}", r.time.ns(), r.number, does(&r.does), if r.phase == Phase::Undo { " again" } else { "" }),
        Record::Rx(r) => format!("{} rx {} #{} {}{}", r.time.ns(), r.link, r.n, r.to, if r.lost.is_empty() { "" } else { " lost" }),
        Record::Report(r) => format!("{} report {} {} {}", r.time.ns(), r.link, r.to, says(&r.what)),
        Record::Tie(r) => format!("{} tie {}", r.time.ns(), r.part),
        Record::Part(r) => format!("{} part {}{}", r.time.ns(), r.name, r.outputs.iter().map(|(name, v)| format!(" {name}={}", value(v))).collect::<String>()),
        Record::Life(r) => match &r.what {
            LifeKind::Crashed(kind) => format!("{} life {} {kind}", r.time.ns(), r.name),
            other => format!("{} life {} {other:?}", r.time.ns(), r.name),
        },
        Record::NoLink(r) => format!("{} no_link {} {}", r.time.ns(), r.from, offered(&r.item)),
        Record::Tx(r) => format!("{} tx {} #{} {} {}", r.time.ns(), r.link, r.n, r.from, item(&r.item)),
        Record::Drop(r) => format!("{} drop {} #{} {} {:?}", r.time.ns(), r.link, r.n, r.from, r.why),
        Record::Test(r) => format!("- test {} {:?}", r.name, r.result),
        Record::End(r) => {
            let counters = r.links.iter().map(|(name, c)| format!(" {name}={}/{}/{}", c.delivered, c.lost, c.in_flight));
            let no_link = r.no_link.iter().map(|(name, n)| format!(" no_link {name}={n}"));
            format!("{} end {:?}{}", r.time.ns(), r.verdict, counters.chain(no_link).collect::<String>())
        }
        other => format!("{other:?}"),
    }
}

// ---- parts ----------------------------------------------------------------------------------------------------------------------------------

/// What a part does in a turn.
#[derive(Clone, Debug)]
pub enum Act {
    Send(&'static str, Offer),
    SendAt(u64, &'static str, Offer),
    Put(&'static str, u32),
    PutAt(u64, &'static str, u32),
    Wake(u64),
    Crash,
}
pub fn send(port: &'static str, bytes: &str) -> Act {
    Act::Send(port, Offer::bytes(bytes.as_bytes()))
}

/// What a part is told in one turn.
pub struct Turn {
    pub now: u64,
    /// When it was started.
    pub since: u64,
    pub starts: bool,
    pub arrivals: Vec<Arrival>,
}
/// The number is the memory of the part. It is 0 at each start, because the host makes the part new.
pub type Body = Arc<dyn Fn(&Turn, &mut u32) -> Vec<Act> + Send + Sync>;

/// Only listens.
pub fn quiet() -> Body {
    Arc::new(|_, _| vec![])
}
/// Counts its turns in the output `beat`, one every `period` from its start on, and sends the number on `port`, if there is one.
pub fn rhythm(period: u64, port: Option<&'static str>) -> Body {
    Arc::new(move |turn, beat| {
        let phase = (turn.now - turn.since) % period;
        let mut acts = vec![Act::Wake(turn.now + period - phase)];
        if phase == 0 {
            acts.push(Act::Put("beat", *beat));
            acts.extend(port.map(|port| send(port, &beat.to_string())));
            *beat += 1;
        }
        acts
    })
}
/// Does this at these moments, which count from 0 of the run.
pub fn at(plan: Vec<(u64, Vec<Act>)>) -> Body {
    Arc::new(move |turn, _| {
        let mut acts: Vec<_> = plan.iter().filter(|(at, _)| *at == turn.now).flat_map(|(_, acts)| acts.clone()).collect();
        acts.extend(plan.iter().map(|(at, _)| *at).filter(|at| *at > turn.now).min().map(Act::Wake));
        acts
    })
}

/// Runs the parts and writes down what each is told: `47 a start life=1 [gain=3]`, `50 a [cut] in:x in:says-down`, `stop a Finished`.
struct Crew {
    parts: Vec<(String, Body, u64, u32)>,
    heard: Shared<Vec<String>>,
    backwards: bool,
}

impl Host for Crew {
    fn exchange(&mut self, batch: Vec<ToPart>) -> Vec<Reply> {
        let list = |changes: &[Change]| if changes.is_empty() { String::new() } else { format!(" [{}]", changes.iter().map(change).collect::<Vec<_>>().join(" ")) };
        let mut lines = vec![];
        let mut replies = vec![];
        for message in batch {
            let id = message.part();
            let (name, body, since, memory) = &mut self.parts[id.0 as usize];
            let turn = match &message {
                ToPart::Start(s) => {
                    assert_eq!(*name, s.name);
                    (*since, *memory) = (s.at.ns(), 0);
                    lines.push(format!("{} {name} start life={}{}", s.at.ns(), s.life, list(&s.changes)));
                    Turn { now: s.at.ns(), since: *since, starts: true, arrivals: vec![] }
                }
                ToPart::Advance(a) => {
                    let arrivals: String = a.arrivals.iter().map(|x| format!(" {}:{}", x.port, item(&x.item))).collect();
                    lines.push(format!("{} {name}{}{arrivals} until {}", a.time.ns(), list(&a.changes), a.until.ns()));
                    Turn { now: a.time.ns(), since: *since, starts: false, arrivals: a.arrivals.clone() }
                }
                ToPart::Stop(s) => {
                    lines.push(format!("stop {name} {:?}", s.reason));
                    replies.push(Reply::new(id, ReplyKind::Stopped));
                    continue;
                }
            };
            let mut done = Done::new(id, Next::OnlyOnArrival);
            for act in body(&turn, memory) {
                match act {
                    Act::Send(port, offer) => done.sent.push(Sending::new(port, t(turn.now), offer)),
                    Act::SendAt(at, port, offer) => done.sent.push(Sending::new(port, t(at), offer)),
                    Act::Put(name, v) => done.outputs.push(Output::new(t(turn.now), name, whole(v))),
                    Act::PutAt(at, name, v) => done.outputs.push(Output::new(t(at), name, whole(v))),
                    Act::Wake(at) => done.next = Next::Wake(t(at)),
                    Act::Crash => done = Done::failed(id, PartError::new(t(turn.now), CrashKind::Panic, "")),
                }
            }
            replies.push(Reply::new(id, ReplyKind::of(done)));
        }
        lines.sort_by_key(|line| line.split(' ').nth(1).unwrap().to_string());
        self.heard.lock().unwrap().extend(lines);
        if self.backwards {
            replies.reverse();
        }
        replies
    }
}

// ---- a link ---------------------------------------------------------------------------------------------------------------------------------

/// Everything that is offered arrives after `delay` at every other end. A cut loses what is on its way as `drop`, and tells both ends one delay
/// later. Bytes that begin with `!` are something that it cannot carry. It takes every value but one with the key `none`, and shows it. The key
/// `late` is its fault: `can_change` accepts it, and `change` refuses it.
/// It writes down its calls: `cut 40`, `drops 40`.
#[derive(Clone)]
pub struct Wire {
    pub ends: Vec<PortName>,
    pub delay: u64,
    pub shows: bool,
    pub calls: Shared<Vec<String>>,
    off: BTreeMap<PortName, Option<u64>>,
    waiting: Vec<(PortName, Data)>,
    going: Vec<(u64, Delivery)>,
    reports: Vec<(u64, Report)>,
    drops: Vec<Dropped>,
    values: BTreeMap<String, Value>,
    cut: bool,
    n: u64,
    delivered: u64,
    lost: u64,
}

pub fn wire(ends: &[&str], delay: u64) -> Wire {
    Wire {
        ends: ends.iter().map(|e| port(e)).collect(),
        delay,
        shows: true,
        calls: Shared::default(),
        off: BTreeMap::new(),
        waiting: vec![],
        going: vec![],
        reports: vec![],
        drops: vec![],
        values: BTreeMap::new(),
        cut: false,
        n: 0,
        delivered: 0,
        lost: 0,
    }
}

impl Wire {
    fn call(&self, what: &str, at: Time) {
        self.calls.lock().unwrap().push(format!("{what} {}", at.ns()));
    }
}

impl Link for Wire {
    fn facts(&self) -> LinkFacts {
        LinkFacts::new(self.delay)
    }
    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        self.call("offer", at);
        match item {
            Offer::Bytes(bytes) if !bytes.data.starts_with(b"!") => self.waiting.push((from.clone(), bytes.clone())),
            _ => return Err(LinkError::AtFault { port: from.clone(), why: "sent what this wire cannot carry".into() }),
        }
        Ok(())
    }
    fn decide(&mut self, now: Time, out: &mut Vec<Sent>) {
        self.call("decide", now);
        for (from, bytes) in std::mem::take(&mut self.waiting) {
            let (n, arrives) = (count(self.n), now.ns() + self.delay);
            self.n += 1;
            if self.cut {
                self.lost += 1;
                self.drops.push(Dropped::new(n, from, Why::Cut));
                continue;
            }
            let item = Item::Bytes(Bytes::new(bytes.data, None, None));
            let to: Vec<_> = self.ends.iter().filter(|end| **end != from).cloned().collect();
            out.push(Sent::new(n, from.clone(), item.clone(), to.iter().map(|to| Leg::new(to.clone(), t(arrives))).collect()));
            self.going.extend(to.into_iter().map(|to| (arrives, Delivery::new(n, from.clone(), to, now, vec![item.clone()], vec![]))));
        }
    }
    fn next(&self) -> Option<Time> {
        self.going.iter().map(|g| g.0).chain(self.reports.iter().map(|r| r.0)).min().map(t)
    }
    fn deliver(&mut self, now: Time, out: &mut Vec<Delivery>) {
        self.call("deliver", now);
        for (_, mut d) in take_if(&mut self.going, |g| g.0 == now.ns()) {
            // A port that gets its power now takes nothing yet
            if self.off.get(&d.to).is_some_and(|on| on.is_none_or(|on| on >= now.ns())) {
                (d.items, d.lost) = (vec![], vec![0]);
            }
            *(if d.items.is_empty() { &mut self.lost } else { &mut self.delivered }) += 1;
            out.push(d);
        }
    }
    fn counters(&self) -> Counters {
        Counters::new(count(self.delivered), count(self.lost), count((self.going.len() + self.waiting.len()) as u64)).unwrap()
    }
    fn change(&mut self, now: Time, change: &LinkChange) -> Result<(), ChangeError> {
        self.can_change(change)?;
        self.call(&link_change(change), now);
        match change {
            LinkChange::Set { key, .. } if key == "late" => return Err(ChangeError::new("this wire has no late")),
            LinkChange::Cut | LinkChange::Restore => {
                self.cut = *change == LinkChange::Cut;
                for (_, d) in self.going.drain(..) {
                    self.lost += 1;
                    self.drops.push(Dropped::new(d.n, d.from, Why::Cut));
                }
                // From behind: the engine puts them into the order of the ports
                self.reports.extend(self.ends.iter().rev().map(|end| (now.ns() + self.delay, Report::new(end.clone(), What::Up(!self.cut)))));
            }
            LinkChange::Power { port, on } => {
                self.off.insert(port.clone(), on.then_some(now.ns()));
            }
            LinkChange::Set { key, value, .. } => drop(self.values.insert(key.clone(), value.clone())),
            LinkChange::PortValue { port, key, value } => drop(self.values.insert(format!("{port}.{key}"), value.clone())),
            _ => (),
        }
        Ok(())
    }
    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError> {
        match change {
            LinkChange::Set { key, .. } if key == "none" => Err(ChangeError::new("this wire has no none")),
            _ => Ok(()),
        }
    }
    fn report(&mut self, now: Time, out: &mut Vec<Report>) {
        self.call("report", now);
        out.extend(take_if(&mut self.reports, |r| r.0 == now.ns()).into_iter().map(|r| r.1));
    }
    fn drops(&mut self, now: Time, out: &mut Vec<Dropped>) {
        self.call("drops", now);
        out.append(&mut self.drops);
    }
    fn outputs(&self, _: Time, out: &mut BTreeMap<String, Value>) {
        if self.shows {
            out.insert("up".into(), Value::Switch(!self.cut));
            out.extend(self.values.clone());
        }
    }
}

// ---- events ---------------------------------------------------------------------------------------------------------------------------------

pub fn cut(link: &str) -> Verb {
    Verb::Cut { link: link.into() }
}
pub fn restore(link: &str) -> Verb {
    Verb::Restore { link: link.into() }
}
pub fn off(part: &str) -> Verb {
    Verb::PowerOff { part: part.into() }
}
pub fn on(part: &str) -> Verb {
    Verb::PowerOn { part: part.into() }
}
pub fn restart(part: &str) -> Verb {
    Verb::Restart { part: part.into() }
}
pub fn unplug(name: &str) -> Verb {
    Verb::Unplug { port: port(name) }
}
pub fn plug_in(name: &str) -> Verb {
    Verb::PlugIn { port: port(name) }
}
pub fn note(text: &str) -> Verb {
    Verb::Note { text: text.into() }
}
pub fn setting(part: &str, key: &str, to: u32) -> Verb {
    Verb::Set { on: Target::Setting { part: part.into(), key: key.into() }, to: whole(to) }
}
pub fn fault(part: &str, key: &str, to: u32) -> Verb {
    Verb::Set { on: Target::Fault { part: part.into(), key: key.into() }, to: whole(to) }
}
pub fn port_value(name: &str, key: &str, to: u32) -> Verb {
    Verb::Set { on: Target::Port { port: port(name), key: key.into() }, to: whole(to) }
}
pub fn set(link: &str, key: &str, to: u32) -> Verb {
    Verb::Set { on: Target::Link { link: link.into(), key: key.into(), from: None }, to: whole(to) }
}
pub fn asked(at: Option<u64>, by: By, verb: Verb) -> Asked {
    Asked::new(at.map(t), by, verb, BTreeMap::from([("note".into(), "x".into())]))
}

/// A list of events. Those of one moment stay in the order in which they stand here, after what goes back then.
struct List {
    events: Vec<(u64, Asked)>,
    /// The ends of `for` that are still to come.
    undos: Vec<Event>,
    /// Where a value goes back to: nothing else changes it before in these tests.
    present: Present,
    end: u64,
    taken: u64,
    /// The `after` of each [`EventSource::add`].
    added: Shared<Vec<Option<u64>>>,
}

impl EventSource for List {
    fn next(&self) -> Option<Time> {
        self.events.iter().map(|e| t(e.0)).chain(self.undos.iter().map(|undo| undo.at)).min()
    }
    fn take(&mut self, now: Time, asked: &mut Vec<AskedRecord>, out: &mut Vec<Event>) {
        out.extend(take_if(&mut self.undos, |undo| undo.at == now));
        for (at, event) in take_if(&mut self.events, |e| e.0 == now.ns()) {
            let (number, by, does) = (count(self.taken), event.by, event.verb.does());
            self.taken += 1;
            if let Some(lasts) = event.lasts {
                let Verb::Set { on, .. } = &event.verb else { panic!("only values go back in these tests") };
                let was = self.present.values.iter().find(|(target, _)| target == on).unwrap().1.clone();
                let back = Verb::Set { on: on.clone(), to: was }.does();
                self.undos.push(Event::new(t(at + lasts.ns()), by, number, Phase::Undo, back));
            }
            asked.push(AskedRecord::new(t(at), number, event));
            out.push(Event::new(t(at), by, number, Phase::Do, does));
        }
    }
    fn add(&mut self, asked: Asked, after: Option<Time>) -> Result<Time, ChangeError> {
        self.added.lock().unwrap().push(after.map(Time::ns));
        let earliest = after.map_or(0, |after| after.ns() + 1);
        let at = asked.at.map_or(earliest, Time::ns);
        if at < earliest || at > self.end {
            return Err(ChangeError::new(if at > self.end { "the run is over then" } else { "that moment is over" }));
        }
        self.events.push((at, asked));
        Ok(t(at))
    }
    fn now_is(&mut self, _: &PortName, _: &str, _: &Value) {
        panic!("nobody calls it in milestone 3");
    }
}

// ---- a system and its run -------------------------------------------------------------------------------------------------------------------

type MakeLink = Box<dyn Fn() -> Box<dyn Link>>;

/// A system with everything that is needed to run it. Give parts and links in the order of their names.
pub struct Net {
    pub system: System,
    bodies: Vec<(String, Body)>,
    links: Vec<MakeLink>,
    calls: Vec<Shared<Vec<String>>>,
    events: Option<Vec<(u64, Verb)>>,
    /// `for` of the events that have one, by their moment.
    lasting: BTreeMap<u64, u64>,
    ahead: u64,
}

impl Net {
    pub fn new(end: u64) -> Net {
        Net { system: System::new("test", Seed::from(1), t(end)), bodies: vec![], links: vec![], calls: vec![], events: Some(vec![]), lasting: BTreeMap::new(), ahead: 1 }
    }
    pub fn part(mut self, name: &str, ports: &[&str], body: Body) -> Net {
        let mut part = PartSpec::new(name, "core/test", Some(BehaviourRef::new("core", "test", Code::BuiltIn)));
        part.ports = ports.iter().map(|p| (p.to_string(), PortSpec::new("uart", false, None))).collect();
        part.settings = BTreeMap::from([("gain".into(), whole(1)), ("limit".into(), whole(1))]);
        self.system.parts.push(part);
        self.bodies.push((name.into(), body));
        self
    }
    pub fn wire(self, name: &str, wire: Wire) -> Net {
        let (ends, delay, calls) = (wire.ends.clone(), wire.delay, wire.calls.clone());
        self.link(name, ends, delay, calls, Box::new(move || Box::new(wire.clone())))
    }
    pub fn link(mut self, name: &str, ends: Vec<PortName>, delay: u64, calls: Shared<Vec<String>>, make: MakeLink) -> Net {
        for end in &ends {
            let part = self.system.parts.iter_mut().find(|p| p.name == end.part()).unwrap();
            part.ports.get_mut(end.port()).unwrap().connected = true;
        }
        self.system.links.push(LinkSpec::new(name, "core/wire", "wire", count(delay), ends));
        self.links.push(make);
        self.calls.push(calls);
        self
    }
    pub fn events(mut self, events: Vec<(u64, Verb)>) -> Net {
        self.events = Some(events);
        self
    }
    /// The events at these moments last this long.
    pub fn lasting(mut self, lasting: &[(u64, u64)]) -> Net {
        self.lasting = lasting.iter().copied().collect();
        self
    }
    /// What everything is at the beginning: the settings of each part, `extra` too, which the project does not write and the definition gives; its
    /// fault `wobble`, which is 0; and the `rate` of each port, which is 1. The keys `odd` are in no list.
    pub fn present(&self) -> Present {
        let of = |part: &PartSpec| {
            let name = &part.name;
            let on = |key: &String| Target::Setting { part: name.clone(), key: key.clone() };
            let settings = part.settings.iter().map(|(key, value)| (on(key), value.clone())).chain([(on(&"extra".into()), whole(1))]);
            let faults = [(Target::Fault { part: name.clone(), key: "wobble".into() }, whole(0))];
            let ports = part.ports.keys().map(|port| (Target::Port { port: PortName::new(name, port).unwrap(), key: "rate".into() }, whole(1)));
            settings.chain(faults).chain(ports).collect::<Vec<_>>()
        };
        let mut present = Present::new(self.system.parts.iter().flat_map(of).collect());
        present.off = self.system.parts.iter().filter(|part| !part.powered).map(|part| part.name.clone()).collect();
        present
    }
    pub fn without_a_source(mut self) -> Net {
        self.events = None;
        self
    }
    /// Lets every part speak about this many nanoseconds, now included.
    pub fn ahead(mut self, ahead: u64) -> Net {
        self.ahead = ahead;
        self
    }

    /// Runs it to its end.
    pub fn run(&self, make: Make) -> Said {
        self.run_with(make, |_| ()).0
    }
    /// Runs it with somebody who does something on the way, in every order of calling. All must give the same.
    pub fn run_with<T: PartialEq + std::fmt::Debug>(&self, make: Make, during: impl Fn(&mut Going) -> T) -> (Said, T) {
        self.finish(make, during, Finish::AtEnd, &[])
    }
    pub fn finish<T: PartialEq + std::fmt::Debug>(&self, make: Make, during: impl Fn(&mut Going) -> T, how: Finish, tests: &[(&str, TestResult)]) -> (Said, T) {
        let runs = [Order::ByName, Order::Reversed, Order::Shuffled(1), Order::Shuffled(77)].map(|order| {
            let (tape, heard, added) = (Tape::default(), Shared::default(), Shared::default());
            self.calls.iter().for_each(|calls| calls.lock().unwrap().clear());
            let parts = self.bodies.iter().map(|(name, body)| (name.clone(), Arc::clone(body), 0, 0)).collect();
            let host = Box::new(Crew { parts, heard: Arc::clone(&heard), backwards: order != Order::ByName });
            let echo = |p: &PartSpec| p.ports.iter().filter(|(_, port)| port.connected).map(|(name, _)| (name.clone(), count(self.ahead))).collect();
            let echoes: Vec<BTreeMap<String, Count>> = self.system.parts.iter().map(echo).collect();
            let ahead = self.ahead;
            let window: WindowFn = Box::new(move |now, part| Window::new(t(now.ns() + ahead), echoes[part.0 as usize].clone()));
            let links = self.links.iter().map(|make| make()).collect();
            let mut runs = make(Given { system: self.system.clone(), links, host, tape: tape.clone(), window, order });
            if let Some(events) = &self.events {
                let lasts = |at: &u64| self.lasting.get(at).map(|lasts| t(*lasts));
                let one = |(at, verb): &(u64, Verb)| {
                    let mut one = asked(Some(*at), By::Scenario, verb.clone());
                    one.lasts = lasts(at);
                    (*at, one)
                };
                let (events, present) = (events.iter().map(one).collect(), self.present());
                let list = List { events, undos: vec![], present: present.clone(), end: self.system.end.ns(), taken: 0, added: Arc::clone(&added) };
                runs.set_events(Box::new(list), &present);
            }
            let mut going = Going { runs, steps: vec![], tape };
            let gives = during(&mut going);
            if how == Finish::AtEnd {
                going.to(u64::MAX);
            }
            let Going { runs, steps, tape } = going;
            let end = runs.finish_with(how, tests.iter().map(|(name, result)| TestRecord::new(*name, *result, count(1))).collect());
            let calls = self.calls.iter().map(|calls| calls.lock().unwrap().clone()).collect();
            let lines = tape.0.lock().unwrap().iter().map(line).collect();
            let (heard, added) = (heard.lock().unwrap().clone(), added.lock().unwrap().clone());
            (Said { lines, heard, calls, added, steps, end }, gives)
        });
        for (said, gives) in &runs[1..] {
            assert_eq!((&said.lines, &said.heard, gives), (&runs[0].0.lines, &runs[0].0.heard, &runs[0].1), "the order of calling changes the result");
        }
        runs.into_iter().next().unwrap()
    }
}

/// A run on its way.
pub struct Going {
    pub runs: Box<dyn Runs>,
    pub steps: Vec<Progress>,
    tape: Tape,
}

impl Going {
    /// Works through every instant up to this moment.
    pub fn to(&mut self, at: u64) {
        while self.runs.next_time().is_some_and(|next| next.ns() <= at) {
            assert!(self.steps.len() < 10_000, "the run does not end");
            match self.runs.step() {
                Ok(progress) => self.steps.push(progress),
                Err(error) => panic!("the run ends with {error:?}"),
            }
        }
    }
    /// Works on until the run ends with an error.
    pub fn until_it_fails(&mut self) -> RunError {
        loop {
            assert!(self.runs.next_time().is_some() && self.steps.len() < 10_000, "the run does not fail");
            match self.runs.step() {
                Ok(progress) => self.steps.push(progress),
                Err(error) => return error.error,
            }
        }
    }
    /// How many records there are now.
    pub fn records(&self) -> usize {
        self.tape.0.lock().unwrap().len()
    }
    pub fn act(&mut self, at: Option<u64>, by: By, verb: Verb) -> Result<u64, String> {
        self.runs.act(asked(at, by, verb)).map(Time::ns).map_err(|sentence| sentence.to_string())
    }
}

/// What came of a run.
pub struct Said {
    pub lines: Vec<String>,
    /// What the parts were told.
    pub heard: Vec<String>,
    /// The calls of each link.
    pub calls: Vec<Vec<String>>,
    /// The `after` of each event that somebody asked for during the run.
    pub added: Vec<Option<u64>>,
    pub steps: Vec<Progress>,
    pub end: Result<Summary, RunError>,
}

impl Said {
    /// The records of these kinds.
    pub fn only(&self, kinds: &[&str]) -> Vec<&str> {
        self.lines.iter().map(String::as_str).filter(|line| kinds.contains(&line.split(' ').nth(1).unwrap_or("run"))).collect()
    }
    /// The records of this moment.
    pub fn at(&self, at: u64) -> Vec<&str> {
        self.lines.iter().map(String::as_str).filter(|line| line.starts_with(&format!("{at} "))).collect()
    }
    /// What this part was told, without its `until`.
    pub fn told(&self, part: &str) -> Vec<String> {
        let mine = self.heard.iter().filter(|line| line.split(' ').nth(1) == Some(part));
        mine.map(|line| line.split(" until ").next().unwrap().to_string()).collect()
    }
    pub fn end(&self) -> &str {
        self.lines.last().unwrap()
    }
}

// ---- checks ---------------------------------------------------------------------------------------------------------------------------------

pub type Check = fn(Make);

/// Every check passes on `right`; each wrong engine fails the checks that are named beside it; every check fails for one of them.
pub fn try_checks(checks: &[(&str, Check)], right: Make, wrong: &[(&str, Make, &[&str])]) {
    let fails = |make: Make| -> BTreeSet<String> {
        let failed = checks.iter().filter(|(_, check)| catch_unwind(AssertUnwindSafe(|| check(make))).is_err());
        failed.map(|(name, _)| name.to_string()).collect()
    };
    let failed = fails(right);
    assert!(failed.is_empty(), "the right engine fails {failed:?}");
    let mut found = BTreeSet::new();
    for (name, make, by) in wrong {
        let failed = fails(*make);
        by.iter().for_each(|check| assert!(failed.contains(*check), "the engine with {name:?} passes {check}. It fails only {failed:?}"));
        found.extend(by.iter().map(|check| check.to_string()));
    }
    checks.iter().for_each(|(name, _)| assert!(found.contains(*name), "no wrong engine fails {name}"));
}

/// The checks as a list, and each as a test of the engine.
#[macro_export]
macro_rules! checks {
    ($($name:ident),* $(,)?) => {
        const CHECKS: &[(&str, kit::Check)] = &[$((stringify!($name), $name)),*];
        mod real {
            $(#[test]
            #[ignore = "waits for W5"]
            fn $name() {
                super::$name(&super::kit::the_engine);
            })*
        }
    };
}
