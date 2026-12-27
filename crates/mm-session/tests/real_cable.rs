//! The engine with the real serial cable, record by record against a second reading of the rules.
//!
//! The model in this file was written by somebody who did not write the engine or the cable, from section 3 of the design and the exact
//! rules 1.5, 5 and 13.4. It gets only what the parts sent, and says every record, every arrival and every counter. Two faults that
//! are put in on purpose show that the comparison finds something.

use mm_contract::*;
use mm_engine::{Engine, Finish, Order, RunError, strict_window};
use mm_types::serial::Run;
use mm_types::{Baud, Count, ExactDecimal, Seed, Share, Time};
use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex};

fn t(ns: u64) -> Time {
    Time::new(ns).unwrap()
}
fn port(name: &str) -> PortName {
    PortName::try_from(name.to_string()).unwrap()
}

struct Numbers(u64);
impl Numbers {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Sent, delivered, lost, on the way.
type Counted = (u64, u64, u64, u64);
type Act = Box<dyn FnMut(&ToPart) -> ReplyKind + Send>;
/// Part number, time, port, bytes: what parts sent, as the host saw it.
type SentLog = Arc<Mutex<Vec<(u32, u64, String, Vec<u8>)>>>;

struct Crew {
    acts: BTreeMap<u32, Act>,
    backwards: bool,
    log: Arc<Mutex<Vec<ToPart>>>,
    sent: SentLog,
}

impl Host for Crew {
    fn exchange(&mut self, batch: Vec<ToPart>) -> Vec<Reply> {
        let mut replies = vec![];
        for m in &batch {
            self.log.lock().unwrap().push(m.clone());
            let reply = (self.acts.get_mut(&m.part().0).unwrap())(m);
            if let ReplyKind::Done(d) = &reply {
                for s in &d.sent {
                    let Offer::Bytes(b) = &s.item else { panic!() };
                    self.sent.lock().unwrap().push((m.part().0, s.at.ns(), s.port.clone(), b.data.clone()));
                }
            }
            replies.push(Reply::new(m.part(), reply));
        }
        if self.backwards {
            replies.reverse();
        }
        replies
    }
}

#[derive(Clone, Default)]
struct Tape(Arc<Mutex<Vec<Record>>>);
impl Sink for Tape {
    fn put(&mut self, record: &Record) -> Result<(), SinkError> {
        self.0.lock().unwrap().push(record.clone());
        Ok(())
    }
    fn flush(&mut self) -> Result<(), SinkError> {
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
struct Cfg {
    baud: u64,
    half_stop: u8,
    limits: [u32; 2],
    delay: u32,
    loss: &'static str,
    seed: u64,
}

fn tbyte(c: &Cfg, n: u64) -> u64 {
    (u128::from(n) * (18 + u128::from(c.half_stop)) * 1_000_000_000 / (2 * u128::from(c.baud))) as u64
}

/// What is wrong on purpose.
#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    /// The engine sorts nothing.
    NoSorting,
    /// The cables draw their luck from another seed than the project has.
    OtherLuck,
}

type Cables<'a> = &'a [(&'a str, &'a str, &'a str)];

/// Parts and cables must be given in the order of their names.
fn world(c: &Cfg, end: u64, parts: &[(&str, &[&str])], cables: Cables, fault: Fault) -> (System, Vec<Box<dyn Link>>) {
    let line =
        |limit: u32, connected: bool| PortSpec::new("uart", connected, Some(Line::Serial(SerialLine::new(c.baud, 8, Parity::None, c.half_stop, Count::from(limit)).unwrap())));
    let mut system = System::new("test", Seed::from(c.seed), t(end));
    for (name, ports) in parts {
        let mut part = PartSpec::new(*name, "core/test", Some(BehaviourRef::new("core", "test", Code::BuiltIn)));
        for p in *ports {
            let full = format!("{name}.{p}");
            let on = cables.iter().find_map(|(_, a, b)| {
                if *a == full {
                    Some(c.limits[0])
                } else if *b == full {
                    Some(c.limits[1])
                } else {
                    None
                }
            });
            part.ports.insert(p.to_string(), line(on.unwrap_or(1_000_000), on.is_some()));
        }
        system.parts.push(part);
    }
    let mut links = vec![];
    for (name, a, b) in cables {
        let mut spec = LinkSpec::new(*name, "core/serial-cable", "serial-wire", Count::from(1000u32), vec![port(a), port(b)]);
        spec.conditions.insert("delay".into(), Value::from(c.delay));
        spec.conditions.insert("loss".into(), Value::from(ExactDecimal::parse(c.loss).unwrap()));
        let ends = [(port(a), line(c.limits[0], true)), (port(b), line(c.limits[1], true))];
        links.push(mm_links::make(&spec, &ends, &Seed::from(c.seed + u64::from(fault == Fault::OtherLuck))).unwrap());
        system.links.push(spec);
    }
    (system, links)
}

struct Out {
    records: Vec<Record>,
    lines: Vec<String>,
    log: Vec<ToPart>,
    /// Part name, time, port, bytes.
    sent: Vec<(String, u64, String, Vec<u8>)>,
    error: Option<RunError>,
    instants: u64,
}

fn run(system: &System, links: Vec<Box<dyn Link>>, acts: Vec<Act>, order: Order, backwards: bool, fault: Fault, cables: Cables) -> Out {
    let (log, sent, tape) = (Arc::new(Mutex::new(vec![])), SentLog::default(), Tape::default());
    let acts = acts.into_iter().enumerate().map(|(i, a)| (i as u32, a)).collect();
    let host = Crew { acts, backwards, log: Arc::clone(&log), sent: Arc::clone(&sent) };
    let mut engine = Engine::new(system, links, Box::new(host), tape.clone(), strict_window(system), order).unwrap();
    if fault == Fault::NoSorting {
        engine = engine.unsorted_for_tests();
    }
    let (mut error, mut instants) = (None, 0);
    while engine.next_time().is_some() {
        match engine.step() {
            Ok(_) => instants += 1,
            Err(e) => {
                error = Some(e.error.clone());
                break;
            }
        }
        // What the links say they were given is what the parts sent, counted here
        let sent = sent.lock().unwrap();
        for (name, c) in engine.counters() {
            let Some((_, a, b)) = cables.iter().find(|(n, ..)| *n == name) else { continue };
            let on = |w: &(u32, u64, String, Vec<u8>)| {
                let full = format!("{}.{}", system.parts[w.0 as usize].name, w.2);
                full == *a || full == *b
            };
            let all: u64 = sent.iter().filter(|w| on(w)).map(|w| w.3.len() as u64).sum();
            assert_eq!(c.sent.get(), all, "the link {name} counts another number of bytes than the parts sent");
            assert_eq!(c.sent.get(), c.delivered.get() + c.lost.get() + c.in_flight.get());
        }
    }
    let _ = engine.finish(Finish::AtEnd); // the last record says it
    let records = tape.0.lock().unwrap().clone();
    let lines = records.iter().map(|r| serde_json::to_string(r).unwrap()).collect();
    let sent = sent.lock().unwrap().iter().map(|(p, at, port, b)| (system.parts[*p as usize].name.clone(), *at, port.clone(), b.clone())).collect();
    let log = log.lock().unwrap().clone();
    Out { records, lines, log, sent, error, instants }
}

// the model of the cable and of rule 13.4

struct Piece {
    link: String,
    n: u64,
    from: PortName,
    to: PortName,
    closed: u64,
    arrives: u64,
    run: u64,
    first: u64,
    sent_at: u64,
    data: Vec<u8>,
    next_by: Option<u64>,
    lost: Vec<u32>,
}

#[derive(Debug, Default)]
struct Seen {
    ties: usize,
    exact_ends: usize,
    while_leaving: usize,
    pieces: usize,
    lost: usize,
    with_groups: usize,
    all_lost: usize,
    next_by: usize,
    two_way_same_instant: usize,
    runs: usize,
    closed: usize,
}

fn kept(p: &Piece, c: &Cfg) -> Vec<Item> {
    let (hb, baud) = (NonZeroU32::new(18 + u32::from(c.half_stop)).unwrap(), Baud::new(c.baud).unwrap());
    let delay = 1000 + u64::from(c.delay);
    let mut groups: Vec<(u64, Vec<u8>)> = vec![];
    let mut open = false;
    for (j, byte) in p.data.iter().enumerate() {
        if p.lost.contains(&(j as u32)) {
            open = false;
        } else {
            if !open {
                groups.push((p.first + j as u64, vec![]));
                open = true;
            }
            groups.last_mut().unwrap().1.push(*byte);
        }
    }
    let n = groups.len();
    let item = |(i, (first, data)): (usize, (u64, Vec<u8>))| {
        let timing = Timing::new(Run { start: t(p.run + delay), half_bits: hb, baud }, Count::new(first).unwrap());
        Item::Bytes(Bytes::new(data, Some(timing), if i + 1 == n { p.next_by.map(|x| t(x + delay)) } else { None }))
    };
    groups.into_iter().enumerate().map(item).collect()
}

/// From what the parts sent: every record between the first and the last line, what every part must have been handed, and the
/// counters at the end.
#[allow(clippy::type_complexity)]
fn model(
    c: &Cfg,
    end: u64,
    cables: Cables,
    sent: &[(String, u64, String, Vec<u8>)],
    seen: &mut Seen,
) -> (Vec<Record>, BTreeMap<(String, u64), Vec<Arrival>>, BTreeMap<String, Counted>) {
    let (hb, baud) = (NonZeroU32::new(18 + u32::from(c.half_stop)).unwrap(), Baud::new(c.baud).unwrap());
    let l = ((u128::from(c.limits[0].min(c.limits[1])) * 2 * u128::from(c.baud) / ((18 + u128::from(c.half_stop)) * 1_000_000_000)) as u64).max(1);
    let delay = 1000 + u64::from(c.delay);
    let share = Share::new(ExactDecimal::parse(c.loss).unwrap()).unwrap();
    let seed = Seed::from(c.seed);
    let mut pieces: Vec<Piece> = vec![];
    let mut counters = BTreeMap::new();
    for (name, a, b) in cables {
        let mut of_link: Vec<Piece> = vec![];
        let mut all = 0u64;
        for (from, to) in [(a, b), (b, a)] {
            let (from, to) = (port(from), port(to));
            let mut runs: Vec<(u64, Vec<u8>)> = vec![];
            for (_, at, _, bytes) in sent.iter().filter(|w| w.0 == from.part() && w.2 == from.port() && !w.3.is_empty()) {
                all += bytes.len() as u64;
                match runs.last_mut() {
                    Some((start, run)) if *at <= *start + tbyte(c, run.len() as u64) => {
                        if *at == *start + tbyte(c, run.len() as u64) {
                            seen.exact_ends += 1
                        } else {
                            seen.while_leaving += 1
                        }
                        run.extend(bytes)
                    }
                    _ => {
                        seen.runs += 1;
                        runs.push((*at, bytes.clone()))
                    }
                }
            }
            let mut count = 0u64;
            for (run, bytes) in runs {
                for (i, chunk) in bytes.chunks(l as usize).enumerate() {
                    let first = i as u64 * l;
                    let last = first + chunk.len() as u64;
                    let closed = run + tbyte(c, last);
                    let lost: Vec<u32> = (0..chunk.len() as u32).filter(|j| seed.for_link(name, "loss", &from.to_string(), count + u64::from(*j), None).hits(share)).collect();
                    count += chunk.len() as u64;
                    let next_by = (last < bytes.len() as u64).then(|| run + tbyte(c, last + l));
                    of_link.push(Piece {
                        link: name.to_string(),
                        n: 0,
                        from: from.clone(),
                        to: to.clone(),
                        closed,
                        arrives: closed + delay,
                        run,
                        first,
                        sent_at: run + tbyte(c, first),
                        data: chunk.to_vec(),
                        next_by,
                        lost,
                    });
                }
            }
        }
        of_link.sort_by(|x, y| (x.closed, &x.from).cmp(&(y.closed, &y.from)));
        for (i, p) in of_link.iter_mut().enumerate() {
            p.n = i as u64;
        }
        seen.two_way_same_instant += of_link.windows(2).filter(|w| w[0].closed == w[1].closed).count();
        let arrived = || of_link.iter().filter(|p| p.arrives <= end);
        let lost: u64 = arrived().map(|p| p.lost.len() as u64).sum();
        let delivered = arrived().map(|p| p.data.len() as u64).sum::<u64>() - lost;
        counters.insert(name.to_string(), (all, delivered, lost, all - delivered - lost));
        pieces.extend(of_link);
    }

    let mut records: Vec<((u64, u8, String, u64, String), Record)> = vec![];
    let mut heard: BTreeMap<(String, u64), Vec<&Piece>> = BTreeMap::new();
    for p in &pieces {
        seen.pieces += 1;
        seen.lost += p.lost.len();
        seen.next_by += usize::from(p.next_by.is_some());
        if p.closed <= end {
            seen.closed += 1;
            let timing = Timing::new(Run { start: t(p.run), half_bits: hb, baud }, Count::new(p.first).unwrap());
            let item = Item::Bytes(Bytes::new(p.data.clone(), Some(timing), p.next_by.map(t)));
            let tx = TxRecord::new(t(p.closed), &p.link, Count::new(p.n).unwrap(), p.from.clone(), item, vec![Leg::new(p.to.clone(), t(p.arrives))]);
            records.push(((p.closed, 2, p.link.clone(), p.n, String::new()), Record::Tx(tx)));
        }
        if p.arrives <= end {
            let rx = RxRecord::new(t(p.arrives), &p.link, Count::new(p.n).unwrap(), p.to.clone(), p.lost.clone());
            records.push(((p.arrives, 0, p.link.clone(), p.n, p.to.to_string()), Record::Rx(rx)));
            let groups = kept(p, c).len();
            seen.with_groups += usize::from(groups > 1);
            seen.all_lost += usize::from(groups == 0);
            if groups > 0 {
                heard.entry((p.to.part().to_string(), p.arrives)).or_default().push(p);
            }
        }
    }
    let mut arrivals = BTreeMap::new();
    for ((part, at), mut list) in heard {
        // Rule 13.4: sent earlier; then the receiving port; then the sender; then its own order
        list.sort_by(|x, y| (x.sent_at, &x.to, &x.from, x.n).cmp(&(y.sent_at, &y.to, &y.from, y.n)));
        for (i, group) in list.chunk_by(|x, y| x.sent_at == y.sent_at).enumerate() {
            if group.iter().any(|p| (&p.to, &p.from) != (&group[0].to, &group[0].from)) {
                seen.ties += 1;
                let order = group.iter().map(|p| TiePlace::new(p.to.clone(), p.from.clone())).collect();
                records.push(((at, 1, part.clone(), i as u64, String::new()), Record::Tie(TieRecord::new(t(at), &part, order))));
            }
        }
        let items: Vec<Arrival> = list.iter().flat_map(|p| kept(p, c).into_iter().map(|item| Arrival::new(p.to.port(), item))).collect();
        arrivals.insert((part, at), items);
    }
    records.sort_by(|x, y| x.0.cmp(&y.0));
    (records.into_iter().map(|(_, r)| r).collect(), arrivals, counters)
}

fn check_against_model(c: &Cfg, end: u64, parts: &[(&str, &[&str])], cables: Cables, out: &Out, seen: &mut Seen) -> Result<(), String> {
    let same = |is: bool, why: &dyn Fn() -> String| if is { Ok(()) } else { Err(why()) };
    same(out.error.is_none(), &|| format!("{:?}", out.error))?;
    let (records, arrivals, counters) = model(c, end, cables, &out.sent, seen);
    let middle = &out.records[1..out.records.len() - 1];
    for (i, (got, want)) in middle.iter().zip(&records).enumerate() {
        same(got == want, &|| format!("record {i} is {got:?}\nand must be {want:?}"))?;
    }
    same(middle.len() == records.len(), &|| format!("{} records, and there must be {}", middle.len(), records.len()))?;
    let mut handed = BTreeMap::new();
    for m in &out.log {
        if let ToPart::Advance(a) = m {
            if !a.arrivals.is_empty() {
                let old = handed.insert((parts[a.part.0 as usize].0.to_string(), a.time.ns()), a.arrivals.clone());
                same(old.is_none(), &|| "a part had two turns in one instant".into())?;
            }
        }
    }
    same(handed == arrivals, &|| "the parts were handed something else".into())?;
    let Some(Record::End(e)) = out.records.last() else { return Err("no last line".into()) };
    same(e.verdict == Verdict::Passed, &|| format!("{:?}", e.verdict))?;
    let got: BTreeMap<String, Counted> = e.links.iter().map(|(n, k)| (n.clone(), (k.sent.get(), k.delivered.get(), k.lost.get(), k.in_flight.get()))).collect();
    same(got == counters, &|| format!("the counters at the end are {got:?} and must be {counters:?}"))
}

/// What it does hangs on everything that it was ever handed, with all times. It writes now and then exactly at the end of
/// its last byte, 1 ns before and 1 ns after it.
fn chatty(seed: u64, ports: Vec<String>, c: Cfg, grid: bool, calm: bool) -> Act {
    let mut n = Numbers(seed);
    let mut planned = 0u64;
    Box::new(move |m| {
        let (part, now) = match m {
            ToPart::Start(s) => (s.part, 0),
            ToPart::Advance(a) => {
                for arrival in &a.arrivals {
                    let text = serde_json::to_string(arrival).unwrap();
                    for byte in text.bytes() {
                        n.0 = n.0.rotate_left(5).wrapping_mul(31) ^ u64::from(byte);
                    }
                }
                (a.part, a.time.ns())
            }
            ToPart::Stop(_) => return ReplyKind::Stopped,
        };
        let mut done = Done::new(part, Next::OnlyOnArrival);
        if calm && now < planned {
            done.next = Next::Wake(t(planned));
            return ReplyKind::of(done);
        }
        let mut k = 0;
        if n.below(3) > 0 {
            let most = if n.below(2) == 0 { 4 } else { 40 };
            k = n.below(most);
            let bytes: Vec<u8> = (0..k).map(|_| n.next() as u8).collect();
            done.sent.push(Sending::new(ports[n.below(ports.len() as u64) as usize].clone(), t(now), Offer::bytes(bytes)));
            if n.below(4) == 0 {
                let bytes: Vec<u8> = (0..1 + n.below(5)).map(|_| n.next() as u8).collect();
                done.sent.push(Sending::new(ports[n.below(ports.len() as u64) as usize].clone(), t(now), Offer::bytes(bytes)));
            }
        }
        let one = tbyte(&c, k.max(1));
        let gap = if grid {
            // All parts stay on one grid of moments, so that things happen in the same instant
            tbyte(&c, 11) * (1 + n.below(4))
        } else {
            match n.below(6) {
                0 => one,
                1 => one + 1,
                2 => one.saturating_sub(1).max(1),
                3 => 1 + n.below(tbyte(&c, 3)),
                4 => 1 + n.below(tbyte(&c, 60)),
                _ => 1 + n.below(tbyte(&c, 200)),
            }
        };
        planned = now + gap;
        done.next = Next::Wake(t(planned));
        ReplyKind::of(done)
    })
}

const CFGS: [Cfg; 5] = [
    Cfg { baud: 115_200, half_stop: 2, limits: [1_000_000, 875_000], delay: 0, loss: "0.05", seed: 0 },
    Cfg { baud: 9600, half_stop: 3, limits: [1_000_000, 1_000_000], delay: 77_777, loss: "0", seed: 0 },
    Cfg { baud: 3_000_000, half_stop: 4, limits: [30_000, 100_000], delay: 1, loss: "0.5", seed: 0 },
    Cfg { baud: 115_200, half_stop: 2, limits: [1000, 1_000_000], delay: 5_000_000, loss: "0.1", seed: 0 },
    Cfg { baud: 1_000_000_000, half_stop: 2, limits: [200, 150], delay: 3, loss: "0.2", seed: 0 },
];

fn orders(seed: u64) -> [(Order, bool); 4] {
    [(Order::ByName, false), (Order::Reversed, true), (Order::Shuffled(seed), true), (Order::Shuffled(seed + 7), false)]
}

/// Runs `seeds` systems of each configuration in four orders. The first run is held against the model, the others against the first.
fn many(parts: &[(&str, &[&str])], cables: Cables, grid: bool, calm: bool, seeds: u64) -> Seen {
    let mut seen = Seen::default();
    let mut instants = 0;
    for cfg in CFGS {
        for seed in 0..seeds {
            let c = Cfg { seed, ..cfg };
            let end = tbyte(&c, 400);
            let mut first: Option<Out> = None;
            for (order, backwards) in orders(seed) {
                let out = one(&c, end, parts, cables, grid, calm, (order, backwards), Fault::None);
                let what = format!("{c:?} {order:?}");
                let Some(first) = &first else {
                    check_against_model(&c, end, parts, cables, &out, &mut seen).unwrap_or_else(|why| panic!("{what}: {why}"));
                    instants += out.instants;
                    first = Some(out);
                    continue;
                };
                assert_eq!(out.lines, first.lines, "{what}: another recording");
                for part in 0..parts.len() as u32 {
                    let of = |o: &Out| o.log.iter().filter(|m| m.part().0 == part).cloned().collect::<Vec<_>>();
                    assert_eq!(of(&out), of(first), "{what}: part {part} was told something else");
                }
            }
        }
    }
    println!("{instants} instants: {seen:?}");
    seen
}

#[allow(clippy::too_many_arguments)]
fn one(c: &Cfg, end: u64, parts: &[(&str, &[&str])], cables: Cables, grid: bool, calm: bool, (order, backwards): (Order, bool), fault: Fault) -> Out {
    let (system, links) = world(c, end, parts, cables, fault);
    let port_names = |ports: &[&str]| ports.iter().map(|p| p.to_string()).collect();
    let acts = parts.iter().enumerate().map(|(i, (_, ports))| chatty(c.seed * 100 + i as u64, port_names(ports), *c, grid, calm)).collect();
    run(&system, links, acts, order, backwards, fault, cables)
}

const TWO: &[(&str, &[&str])] = &[("a", &["uart"]), ("b", &["uart"])];
const ONE_CABLE: Cables = &[("w", "a.uart", "b.uart")];
const THREE: &[(&str, &[&str])] = &[("a", &["x", "y"]), ("b", &["x", "y"]), ("c", &["x", "y"])];
/// The names of the cables sort against the names of the ports they end at.
const THREE_CABLES: Cables = &[("w1", "b.y", "c.y"), ("w10", "a.y", "c.x"), ("w2", "a.x", "b.x")];

fn two_parts(seeds: u64) {
    let seen = many(TWO, ONE_CABLE, false, false, seeds);
    let least = 2 * seeds as usize;
    assert!(
        seen.exact_ends >= least && seen.while_leaving > least && seen.lost > least && seen.with_groups > least && seen.next_by > least,
        "the runs do not hold what they are for: {seen:?}"
    );
}

fn three_parts_on_one_grid(seeds: u64) {
    let seen = many(THREE, THREE_CABLES, true, false, seeds);
    assert!(seen.ties > 20 && seen.two_way_same_instant > 20, "the runs do not hold what they are for: {seen:?}");
}

/// Parts that send only when their own time has come, so that the wire is quiet most of the time: many runs, many pauses.
fn calm_parts(seeds: u64) {
    let seen = many(TWO, ONE_CABLE, false, true, seeds);
    assert!(seen.runs > 30 * seeds as usize && seen.exact_ends >= 2 * seeds as usize, "the runs do not hold what they are for: {seen:?}");
    let seen = many(THREE, THREE_CABLES, true, true, seeds / 2);
    assert!(seen.ties > 20, "the runs do not hold what they are for: {seen:?}");
}

#[test]
fn two_parts_and_one_cable() {
    two_parts(6);
}

#[test]
fn three_parts_and_three_cables_on_one_grid() {
    three_parts_on_one_grid(4);
}

#[test]
fn three_parts_and_three_cables() {
    many(THREE, THREE_CABLES, false, false, 3);
}

#[test]
fn parts_that_pause() {
    calm_parts(10);
}

/// The same with about 500,000 instants, each in four orders.
#[test]
#[ignore = "it takes minutes"]
fn half_a_million_instants() {
    two_parts(40);
    three_parts_on_one_grid(30);
    many(THREE, THREE_CABLES, false, false, 20);
    calm_parts(60);
}

/// The two controls: a fault that is put in on purpose, and the comparison finds it, in the right record.
#[test]
fn the_model_finds_a_fault() {
    let found = |parts: &[(&str, &[&str])], cables: Cables, order, fault| {
        let c = Cfg { seed: 1, ..CFGS[0] };
        let end = tbyte(&c, 400);
        let out = one(&c, end, parts, cables, true, false, (order, false), fault);
        check_against_model(&c, end, parts, cables, &out, &mut Seen::default())
    };
    // Without a fault these runs are right, so what is found is the fault
    assert_eq!(found(TWO, ONE_CABLE, Order::ByName, Fault::None), Ok(()));
    let why = found(TWO, ONE_CABLE, Order::ByName, Fault::OtherLuck).unwrap_err();
    assert!(why.contains("Rx(") && why.contains("lost"), "{why}");
    let orders = [Order::ByName, Order::Reversed, Order::Shuffled(1)];
    assert!(orders.iter().all(|order| found(THREE, THREE_CABLES, *order, Fault::None) == Ok(())));
    assert!(orders.iter().any(|order| found(THREE, THREE_CABLES, *order, Fault::NoSorting).is_err()));
}

/// Design section 9, project `tie`: `s2` over `wire_2` to `a`, `s1` over `wire_1` to `b`. At every arrival `a` before `b`.
#[test]
fn the_project_tie() {
    let c = Cfg { baud: 115_200, half_stop: 2, limits: [1_000_000, 1_000_000], delay: 0, loss: "0", seed: 1 };
    let parts: &[(&str, &[&str])] = &[("r", &["a", "b"]), ("s1", &["uart"]), ("s2", &["uart"])];
    let cables: Cables = &[("wire_1", "s1.uart", "r.b"), ("wire_2", "s2.uart", "r.a")];
    let end = 20_000_000;
    let sender = || -> Act {
        Box::new(move |m| match m {
            ToPart::Start(s) => {
                let mut done = Done::new(s.part, Next::Wake(t(2_000_000)));
                done.sent.push(Sending::new("uart", t(0), Offer::bytes(*b"hello")));
                ReplyKind::of(done)
            }
            ToPart::Advance(a) => {
                let mut done = Done::new(a.part, Next::Wake(t(a.time.ns() + 2_000_000)));
                done.sent.push(Sending::new("uart", a.time, Offer::bytes(*b"hello")));
                ReplyKind::of(done)
            }
            ToPart::Stop(_) => ReplyKind::Stopped,
        })
    };
    let quiet = || -> Act {
        Box::new(|m| match m {
            ToPart::Stop(_) => ReplyKind::Stopped,
            _ => ReplyKind::of(Done::new(m.part(), Next::OnlyOnArrival)),
        })
    };
    let mut first: Option<Vec<String>> = None;
    for (order, backwards) in orders(3) {
        let (system, links) = world(&c, end, parts, cables, Fault::None);
        let out = run(&system, links, vec![quiet(), sender(), sender()], order, backwards, Fault::None, cables);
        check_against_model(&c, end, parts, cables, &out, &mut Seen::default()).unwrap();
        let mut turns = 0;
        for m in &out.log {
            if let ToPart::Advance(a) = m {
                if a.part == PartId(0) {
                    assert_eq!(a.arrivals.iter().map(|x| x.port.as_str()).collect::<Vec<_>>(), ["a", "b"], "at {}", a.time.ns());
                    turns += 1;
                }
            }
        }
        assert_eq!(turns, 10);
        assert_eq!(out.records.iter().filter(|r| matches!(r, Record::Tie(_))).count(), 10);
        match &first {
            None => first = Some(out.lines),
            Some(first) => assert_eq!(&out.lines, first),
        }
    }
}
