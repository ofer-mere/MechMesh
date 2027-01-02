//! The interfaces can be used from outside this crate: small stand-ins that hold every signature in place.

use mm_contract::*;
use mm_types::serial::Run;
use mm_types::{Baud, Count, Decimal, ExactDecimal, Seed, Time};
use std::collections::BTreeMap;

fn t(ns: u64) -> Time {
    Time::new(ns).unwrap()
}
fn port(name: &str) -> PortName {
    PortName::try_from(name.to_string()).unwrap()
}

struct Echo;
impl Part for Echo {
    fn start(&mut self, start: &Start) -> Result<Turn, Refuse> {
        if start.contract != CONTRACT {
            return Err(Refuse::new(start.part, "another contract"));
        }
        Ok(Turn::Done(Done::new(start.part, Next::OnlyOnArrival)))
    }
    fn advance(&mut self, a: &Advance) -> Turn {
        let mut done = Done::new(a.part, Next::Wake(a.time.after(5).unwrap()));
        done.sent = a
            .arrivals
            .iter()
            .map(|x| {
                let Item::Bytes(bytes) = &x.item else { panic!() };
                Sending::new(x.port.clone(), a.time, Offer::bytes(bytes.data.clone()))
            })
            .collect();
        Turn::Done(done)
    }
}

struct InProcess(Vec<Box<dyn Part>>);
impl Host for InProcess {
    fn exchange(&mut self, batch: Vec<ToPart>) -> Vec<Reply> {
        let mut answer = |m: ToPart| {
            let part = m.part();
            let behaviour = &mut self.0[part.0 as usize];
            let what = match m {
                ToPart::Start(s) => match behaviour.start(&s) {
                    Ok(Turn::Done(d)) => ReplyKind::of(d),
                    Err(r) => ReplyKind::Refuse(r),
                },
                ToPart::Advance(a) => {
                    let Turn::Done(d) = behaviour.advance(&a);
                    ReplyKind::of(d)
                }
                ToPart::Stop(_) => {
                    behaviour.stop();
                    ReplyKind::Stopped
                }
            };
            Reply::new(part, what)
        };
        batch.into_iter().map(&mut answer).collect()
    }
}

/// One item at a time, 1 us of delay, no time on the wire.
struct Wire {
    waiting: Option<(PortName, Vec<u8>)>,
    going: Option<Delivery>,
}
impl Link for Wire {
    fn facts(&self) -> LinkFacts {
        LinkFacts::new(1000)
    }
    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        at.after(1000)?;
        let Offer::Bytes(bytes) = item else { return Err(LinkError::AtFault { port: from.clone(), why: "sent no bytes".into() }) };
        self.waiting = Some((from.clone(), bytes.data.clone()));
        Ok(())
    }
    fn decide(&mut self, now: Time, out: &mut Vec<Sent>) {
        let Some((from, data)) = self.waiting.take() else { return };
        let (to, run) = (port("b.uart"), Run { start: now, half_bits: 20.try_into().unwrap(), baud: Baud::new(9600).unwrap() });
        let item = Item::Bytes(Bytes::new(data, Some(Timing::new(run, Count::ZERO)), None));
        out.push(Sent::new(Count::ZERO, from.clone(), item.clone(), vec![Leg::new(to.clone(), now.after(1000).unwrap())]));
        self.going = Some(Delivery::new(Count::ZERO, from, to, now, vec![item], vec![]));
    }
    fn next(&self) -> Option<Time> {
        self.going.as_ref().map(|d| d.sent_at.after(1000).unwrap())
    }
    fn deliver(&mut self, _: Time, out: &mut Vec<Delivery>) {
        out.extend(self.going.take());
    }
    fn counters(&self) -> Counters {
        Counters::new(Count::ZERO, Count::ZERO, Count::from(u32::from(self.going.is_some()))).unwrap()
    }
}

#[derive(Default)]
struct Memory(Vec<Record>);
impl Sink for Memory {
    fn put(&mut self, record: &Record) -> Result<(), SinkError> {
        self.0.push(record.clone());
        Ok(())
    }
    fn flush(&mut self) -> Result<(), SinkError> {
        Ok(())
    }
}

#[test]
fn every_interface_can_be_used_from_outside() {
    let mut system = System::new("p", Seed::from(1), t(10));
    for name in ["a", "b"] {
        let mut part = PartSpec::new(name, "core/x", Some(BehaviourRef::new("core", "x", Code::BuiltIn)));
        part.ports.insert("uart".into(), PortSpec::new("uart", true, Some(Line::Serial(SerialLine::new(9600, 8, Parity::None, 2, Count::from(1)).unwrap()))));
        system.parts.push(part);
    }
    system.links.push(LinkSpec::new("w", "core/w", "wire", Count::from(1000), vec![port("a.uart"), port("b.uart")]));
    assert!(system.port(&port("b.uart")).unwrap().connected);
    assert!(system.port(&port("c.uart")).is_none() && system.port(&port("b.x")).is_none());

    let mut host: Box<dyn Host> = Box::new(InProcess(vec![Box::new(Echo)]));
    let start = Start::new(PartId(0), "a", "x", Seed::from(1), t(1));
    let mut newer = start.clone();
    newer.contract = CONTRACT + 1;
    let replies = host.exchange(vec![ToPart::Start(start), ToPart::Start(newer)]);
    assert!(matches!(replies[..], [Reply { what: ReplyKind::Done(_), .. }, Reply { what: ReplyKind::Refuse(_), .. }]));
    // What arrives has times. What the part sends back has none, because an offer has no place for them
    let run = Run { start: t(0), half_bits: 20.try_into().unwrap(), baud: Baud::new(9600).unwrap() };
    let arrival = Arrival::new("uart", Item::Bytes(Bytes::new(b"hi".to_vec(), Some(Timing::new(run, Count::ZERO)), Some(t(9)))));
    let reply = host.exchange(vec![ToPart::Advance(Advance::new(PartId(0), t(3), vec![arrival], t(4), BTreeMap::new()))]).remove(0);
    let ReplyKind::Done(done) = reply.what else { panic!() };
    assert_eq!(done.next, Next::Wake(t(8)));
    assert_eq!(done.sent, [Sending::new("uart", t(3), Offer::bytes(*b"hi"))]);
    assert_eq!((done.sent[0].item.amount(), done.error()), (2, None));

    let mut link: Box<dyn Link> = Box::new(Wire { waiting: None, going: None });
    link.offer(t(3), &port("a.uart"), &done.sent[0].item).unwrap();
    assert_eq!(link.offer(Time::MAX, &port("a.uart"), &done.sent[0].item), Err(LinkError::TooLate));
    let (mut sent, mut arrived) = (vec![], vec![]);
    link.decide(t(3), &mut sent);
    assert_eq!((link.next(), link.counters().sent), (Some(t(1003)), Count::from(1)));
    link.deliver(t(1003), &mut arrived);
    assert_eq!((sent.len(), arrived[0].sent_at), (1, t(3)));

    // A boxed sink is a sink too, and a test gets its own type back from the engine
    let mut sink: Box<dyn Sink> = Box::<Memory>::default();
    sink.put(&Record::Run(RunRecord::new(system))).and_then(|()| sink.flush()).unwrap();
    assert_eq!(host.exchange(vec![ToPart::Stop(Stop::new(PartId(0), StopReason::Finished))])[0].what, ReplyKind::Stopped);
}

/// The counters add up, and they stop where numbers can no longer be read exactly.
#[test]
fn counters_add_up() {
    let c = |n: u32| Count::from(n);
    assert_eq!(Counters::new(c(1), c(2), c(4)).unwrap().sent, c(7));
    assert!(Counters::new(Count::MAX, c(0), c(1)).is_err());
}

/// A host says what a part wrote before it fell silent.
#[test]
fn a_hang_has_a_text() {
    let reply = Reply::new(PartId(0), ReplyKind::NoAnswer { text: "waiting for the sensor".into() });
    assert!(matches!(reply.what, ReplyKind::NoAnswer { text } if text.contains("sensor")));
}

#[test]
fn an_error_carries_nothing_else() {
    let read = |done: &Done| serde_json::from_str::<FromPart>(&serde_json::to_string(&FromPart::Done(done.clone())).unwrap()).map_err(|e| e.to_string());
    let alone = Done::failed(PartId(0), PartError::new(t(5), CrashKind::Panic, "text"));
    assert_eq!(read(&alone), Ok(FromPart::Done(alone.clone())));
    assert_eq!(ReplyKind::of(alone.clone()), ReplyKind::Done(alone.clone()));
    assert!(alone.error().is_some());
    let spoil: [fn(&mut Done); 5] = [
        |d| d.next = Next::Wake(t(9)),
        |d| d.sent.push(Sending::new("p", t(5), Offer::bytes(*b"x"))),
        |d| d.outputs.push(Output::new(t(5), "o", Value::from(true))),
        |d| d.text.push(TimedText::new(t(5), "x")),
        |d| d.notes.push(TimedText::new(t(5), "x")),
    ];
    for change in spoil {
        let mut done = alone.clone();
        change(&mut done);
        assert!(read(&done).unwrap_err().contains("must carry nothing else"), "{done:?}");
        // The same in the engine's process: broke-contract and not panic, and the report still has the text of the error
        let ReplyKind::Crashed { kind, text } = ReplyKind::of(done) else { panic!("accepted in the engine's process") };
        assert_eq!(kind, CrashKind::BrokeContract);
        assert!(text.contains("must carry nothing else") && text.ends_with("text"), "{text}");
    }
}

/// The user must see that the project is not at fault, and what the link said.
#[test]
fn a_change_that_is_refused_too_late_is_our_fault() {
    let said = LinkError::ChangeRefused(ChangeError::new("a loss is from 0 to 1")).to_string();
    assert_eq!(said, "this is a fault in MechMesh, not in the project: the link refuses a change that it had accepted before: a loss is from 0 to 1");
}

/// The judge has no table of units, so the size comes with the word. A size of 0 would be a division by 0.
#[test]
fn a_unit_brings_its_size() {
    let unit = |word: &str, size: &str| Unit::new(word, ExactDecimal::parse(size).unwrap());
    let shown = |value: i64, unit: Unit| (Decimal::from(value) / unit.size().get()).normalize().to_string() + unit.word();
    assert_eq!(shown(389_000, unit("ms", "1000000").unwrap()), "0.389ms");
    assert_eq!(shown(1, unit("%", "0.01").unwrap()), "100%");
    assert_eq!([unit("ms", "0"), unit("ms", "-1")], [None, None]);
}
