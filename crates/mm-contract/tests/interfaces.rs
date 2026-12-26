//! The interfaces can be used from outside this crate: small stand-ins that hold every signature in place.

use mm_contract::*;
use mm_types::serial::Run;
use mm_types::{Seed, Time};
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
        done.sent = a.arrivals.iter().map(|x| Sending::new(x.port.clone(), a.time, x.item.clone())).collect();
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
                    Ok(Turn::Done(d)) => ReplyKind::Done(d),
                    Err(r) => ReplyKind::Refuse(r),
                },
                ToPart::Advance(a) => {
                    let Turn::Done(d) = behaviour.advance(&a);
                    ReplyKind::Done(d)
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
    waiting: Option<(PortName, Bytes)>,
    going: Option<Delivery>,
}
impl Link for Wire {
    fn facts(&self) -> LinkFacts {
        LinkFacts::new(1000)
    }
    fn offer(&mut self, at: Time, from: &PortName, item: &Item) -> Result<(), LinkError> {
        at.after(1000)?;
        let Item::Bytes(bytes) = item else { return Err(LinkError::WrongItem(from.clone())) };
        self.waiting = Some((from.clone(), bytes.clone()));
        Ok(())
    }
    fn decide(&mut self, now: Time, out: &mut Vec<Sent>) {
        let Some((from, bytes)) = self.waiting.take() else { return };
        let (to, run) = (port("b.uart"), Run { start: now, half_bits: 20.try_into().unwrap(), baud: 9600.try_into().unwrap() });
        let item = Item::Bytes(Bytes::new(bytes.data, Some(Timing::new(run, 0)), None));
        out.push(Sent::new(0, from.clone(), item.clone(), vec![Leg::new(to.clone(), now.after(1000).unwrap())]));
        self.going = Some(Delivery::new(0, from, to, now, vec![item], vec![]));
    }
    fn next(&self) -> Option<Time> {
        self.going.as_ref().map(|d| d.sent_at.after(1000).unwrap())
    }
    fn deliver(&mut self, _: Time, out: &mut Vec<Delivery>) {
        out.extend(self.going.take());
    }
    fn counters(&self) -> Counters {
        Counters::new(0, 0, u64::from(self.going.is_some()))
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
        part.ports.insert("uart".into(), PortSpec::new("uart", true, Some(Line::Serial(SerialLine::new(9600, 8, Parity::None, 2, 1).unwrap()))));
        system.parts.push(part);
    }
    system.links.push(LinkSpec::new("w", "core/w", "wire", 1000, vec![port("a.uart"), port("b.uart")]));
    assert!(system.port(&port("b.uart")).unwrap().connected);
    assert!(system.port(&port("c.uart")).is_none() && system.port(&port("b.x")).is_none());

    let mut host: Box<dyn Host> = Box::new(InProcess(vec![Box::new(Echo)]));
    let start = Start::new(PartId(0), "a", "x", Seed::from(1), t(1));
    let mut newer = start.clone();
    newer.contract = 1;
    let replies = host.exchange(vec![ToPart::Start(start), ToPart::Start(newer)]);
    assert!(matches!(replies[..], [Reply { what: ReplyKind::Done(_), .. }, Reply { what: ReplyKind::Refuse(_), .. }]));
    let arrival = Arrival::new("uart", Item::bytes(*b"hi"));
    let reply = host.exchange(vec![ToPart::Advance(Advance::new(PartId(0), t(3), vec![arrival], t(4), BTreeMap::new()))]).remove(0);
    let ReplyKind::Done(done) = reply.what else { panic!() };
    assert_eq!(done.next, Next::Wake(t(8)));

    let mut link: Box<dyn Link> = Box::new(Wire { waiting: None, going: None });
    link.offer(t(3), &port("a.uart"), &done.sent[0].item).unwrap();
    assert_eq!(link.offer(Time::MAX, &port("a.uart"), &done.sent[0].item), Err(LinkError::TooLate));
    let (mut sent, mut arrived) = (vec![], vec![]);
    link.decide(t(3), &mut sent);
    assert_eq!((link.next(), link.counters().sent), (Some(t(1003)), 1));
    link.deliver(t(1003), &mut arrived);
    assert_eq!((sent.len(), arrived[0].sent_at), (1, t(3)));

    // A boxed sink is a sink too, and a test gets its own type back from the engine
    let mut sink: Box<dyn Sink> = Box::<Memory>::default();
    sink.put(&Record::Run(RunRecord::new(system))).and_then(|()| sink.flush()).unwrap();
    assert_eq!(host.exchange(vec![ToPart::Stop(Stop::new(PartId(0), StopReason::Finished))])[0].what, ReplyKind::Stopped);
}

#[test]
fn an_error_carries_nothing_else() {
    let error = PartError::new(t(5), CrashKind::Panic, "text");
    let alone = Done::failed(PartId(0), error);
    assert!(alone.error_is_alone() && Done::new(PartId(0), Next::Wake(t(9))).error_is_alone());
    let spoil: [fn(&mut Done); 5] = [
        |d| d.next = Next::Wake(t(9)),
        |d| d.sent.push(Sending::new("p", t(5), Item::bytes(*b"x"))),
        |d| d.outputs.push(Output::new(t(5), "o", Value::from(true))),
        |d| d.text.push(TimedText::new(t(5), "x")),
        |d| d.notes.push(TimedText::new(t(5), "x")),
    ];
    for change in spoil {
        let mut done = alone.clone();
        change(&mut done);
        assert!(!done.error_is_alone(), "{done:?}");
    }
}
