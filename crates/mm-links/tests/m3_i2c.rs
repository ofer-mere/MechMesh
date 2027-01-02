//! Rule tests of the I2C bus: rules 4, 8 and 12 of `docs/design/exact-rules.md`, and the documentation of `Link`, `Response` and
//! `Line::unanswered`.
//! The numbers that rules 4 and 12 use themselves (0.2, 0.3 and 0.5 ms) fit no count of bytes: `mm-engine/tests/m3_links.rs` has them.
//!
//! 400 kHz, so one period is 2,500 ns. START 1, STOP 1, a repeated START 0, each byte and each address byte 9:
//!
//! | Request | Understood after | Ends after, without holding |
//! |---|---|---|
//! | write 1, read 14 (`w1r14`) | 1 + 9 + 9 + 9 = 28 periods, 70,000 | 28 + 126 + 1 = 155 periods, 387,500 |
//! | write 2 | 1 + 9 + 18 = 28, 70,000 | 29, 72,500 |
//! | read 14 | 1 + 9 = 10, 25,000 | 10 + 126 + 1 = 137, 342,500 |
//! | nobody there | | 11, 27,500 |

mod m3_kit;
use m3_kit as kit;

use kit::*;
use mm_contract::*;
use mm_types::{BitRate, Count, Seed, Time, span};

const S: u64 = 1_000_000_000;
const MS: u64 = 1_000_000;

fn asks(id: u64, address: u16, write: &[u8], read: u32) -> Offer {
    Offer::Request(OfferedRequest::new(count(id), address, write, read))
}
fn w1r14(id: u64, address: u16) -> Offer {
    asks(id, address, &[7], 14)
}
fn answers(id: Count, status: Status, data: &[u8], hold: u64) -> Offer {
    let mut answer = OfferedResponse::new(id, status, data);
    answer.hold_ns = count(hold);
    Offer::Response(answer)
}
/// A device that answers everything with zeros at once.
fn willing(_: u64, d: &Delivery) -> Option<Offer> {
    let Item::Request(r) = &d.items[0] else { return None };
    Some(answers(r.id, Status::Ok, &vec![0; r.read as usize], 0))
}
const ZEROS: &str = "0000000000000000000000000000";

fn controller(name: &str, clock: u64) -> (PortName, PortSpec) {
    (port(name), PortSpec::new("i2c", true, Some(Line::I2c(I2cLine::controller(BitRate::new(clock).unwrap())))))
}
fn device(name: &str, address: u16) -> (PortName, PortSpec) {
    (port(name), PortSpec::new("i2c", true, Some(Line::I2c(I2cLine::target(address)))))
}

/// Askers `a`, `b`, `c`; devices `low` at 0x40 and `up` at 0x50.
fn bus(make: Make) -> Plan {
    let ends = vec![controller("a.i2c", 400_000), controller("b.i2c", 400_000), controller("c.i2c", 400_000), device("low.i2c", 0x40), device("up.i2c", 0x50)];
    let spec = LinkSpec::new("bus", "core/i2c-bus", "i2c-bus", count(1000), ends.iter().map(|(name, _)| name.clone()).collect());
    Plan { make, spec, ends, seed: 1 }
}
fn moments(said: &Traffic, name: &str) -> Vec<u64> {
    said.heard(name).iter().map(|line| line.split(' ').next().unwrap().parse().unwrap()).collect()
}

/// The one function beside the line forms: 11 periods, at least 1 ns, and 1 us. 11 periods of 300 kHz are 36,666.67 ns.
#[test]
fn nobody_answers_after_eleven_periods() {
    let ends = |clock| Line::I2c(I2cLine::controller(BitRate::new(clock).unwrap())).unanswered().map(|u| (u.no_address.ns(), u.queue_full.ns()));
    assert_eq!([400_000, 300_000, 100_000_000_000].map(ends), [Some((27_500, 1000)), Some((36_666, 1000)), Some((1, 1000))]);
    assert_eq!(Line::I2c(I2cLine::target(0x40)).unanswered(), None);
}

fn what_a_bus_is(make: Make) {
    let facts = bus(make).link().facts();
    assert_eq!((facts.smallest_delay_ns, facts.keeps_order, facts.ports_notice_cut, facts.sends_again), (1000, true, false, false));
    let refused = |change: &dyn Fn(&mut Plan)| {
        let mut plan = bus(make);
        change(&mut plan);
        assert!(plan.made().is_err_and(|sentence| !sentence.is_empty()));
    };
    refused(&|plan| plan.spec.sends_again = true);
    refused(&|plan| drop(plan.spec.conditions.insert("loss".into(), share("0.1"))));
    refused(&|plan| drop(plan.spec.settings.insert("colour".into(), whole(1))));
    refused(&|plan| plan.ends[0].1 = PortSpec::new("gpio", true, Some(Line::Signal(SignalLine::new(PinRole::Input)))));
}

fn what_can_change(make: Make) {
    let plan = bus(make);
    takes_the_common_changes(&plan, "low.i2c");
    let stuck = |value| plan.takes(&LinkChange::Set { key: "stuck".into(), value, from: None });
    assert!(stuck(Value::Switch(true)) && stuck(Value::Switch(false)) && !stuck(share("0.5")));
    let delay = |value| plan.takes(&LinkChange::PortValue { port: port("low.i2c"), key: "answer_delay".into(), value });
    assert!(delay(whole(0)) && delay(whole(2_000_000)) && !delay(whole(-1)) && !delay(Value::Switch(true)));
}

/// The table above, with every time that the records hold. The device takes its value, which rises by 1 each ms, when it has understood: at 10.07 ms it
/// is 10. A device that is asked at the end of the exchange gives 12.
fn a_late_answer(make: Make) {
    let sensor = |now: u64, d: &Delivery| {
        let Item::Request(r) = &d.items[0] else { return None };
        let mut data = vec![0; 14];
        data[0] = (now / MS) as u8;
        Some(answers(r.id, Status::Ok, &data, 2 * MS))
    };
    let said = bus(make).run_with(&[offer(10 * MS, "a.i2c", w1r14(5, 0x40)), look(11 * MS, &["count"]), look(S, &["count", "up"])], &sensor, S);
    let request = Item::Request(Request::new(OfferedRequest::new(count(5), 0x40, [7], 14), t(10_000_000), t(10_070_000)));
    let (at, sent) = &said.tx[0];
    assert_eq!((*at, &sent.from, &sent.item, &sent.legs), (10 * MS, &port("a.i2c"), &request, &vec![Leg::new(port("low.i2c"), t(10_070_000))]));
    // No smallest delay is added, so the times at the receiver are those at the sender
    let (at, asked) = &said.rx[0];
    assert_eq!((*at, asked), (10_070_000, &Delivery::new(count(0), port("a.i2c"), port("low.i2c"), t(10 * MS), vec![request], vec![])));
    let mut data = vec![0; 14];
    data[0] = 10;
    let (at, answer) = &said.rx[1];
    assert_eq!((*at, &answer.from, &answer.to, answer.sent_at.ns()), (12_387_500, &port("low.i2c"), &port("a.i2c"), 10_070_000));
    let ended = Response::new(OfferedResponse::new(count(5), Status::Ok, data), t(10_000_000), t(12_387_500));
    assert_eq!((&answer.items, said.rx.len()), (&vec![Item::Response(ended)], 2));
    // "A `Response` has no `tx`. It is an `rx` from the device's port with the `n` of its request"
    assert_eq!((said.tx.len(), sent.n, asked.n, answer.n), (1, count(0), count(0), count(0)));
    assert_eq!(said.only(&["shows"]), ["11000000 shows count=0/0/1", "1000000000 shows count=1/0/0 up=true"]);
}

/// The table at the head of this file, and one division for each time: at 300 kHz 28 periods are 93,333.3 ns and 155 are 516,666.7 (adding up
/// rounded periods gives 93,324 and 516,615).
fn how_long_a_request_takes(make: Make) {
    let rows: [(u64, &[u8], u32, u64, u64); 6] = [
        (400_000, &[7], 14, 70_000, 387_500),
        (400_000, &[7, 8], 0, 70_000, 72_500),
        (400_000, &[], 14, 25_000, 342_500),
        (400_000, &[], 0, 25_000, 27_500),
        (300_000, &[7], 14, 93_333, 516_666),
        (100_000, &[7], 2, 280_000, 470_000),
    ];
    for (clock, write, read, understood, ends) in rows {
        let mut plan = bus(make);
        plan.ends[0] = controller("a.i2c", clock);
        let said = plan.run_with(&[offer(MS, "a.i2c", asks(1, 0x40, write, read))], &willing, S);
        assert_eq!((moments(&said, "low.i2c"), moments(&said, "a.i2c")), (vec![MS + understood], vec![MS + ends]), "{write:?} {read} at {clock}");
    }
}

/// "`hold_ns` of its response plus the port value `answer_delay`", which the port can have from the beginning or by an event.
fn how_long_a_device_holds(make: Make) {
    let holds = |_: u64, d: &Delivery| {
        let Item::Request(r) = &d.items[0] else { return None };
        Some(answers(r.id, Status::Ok, &vec![0; r.read as usize], 300))
    };
    let mut plan = bus(make);
    let Some(Line::I2c(line)) = &mut plan.ends[3].1.line else { unreachable!() };
    line.answer_delay_ns = count(20_000);
    let delay = LinkChange::PortValue { port: port("low.i2c"), key: "answer_delay".into(), value: whole(50_000) };
    let said = plan.run_with(&[offer(0, "a.i2c", w1r14(1, 0x40)), change(MS, delay), offer(MS, "a.i2c", w1r14(2, 0x40)), offer(2 * MS, "a.i2c", w1r14(3, 0x50))], &holds, S);
    assert_eq!(moments(&said, "a.i2c"), [387_500 + 300 + 20_000, MS + 387_500 + 300 + 50_000, 2 * MS + 387_500 + 300]);
}

/// "No such device": 11 periods, the time of `Line::unanswered`. Then the next question can start (rule 12.4): that of `b` starts at 27,500.
fn no_such_device(make: Make) {
    let said = bus(make).run_with(&[offer(0, "a.i2c", w1r14(1, 0x33)), offer(1, "b.i2c", w1r14(2, 0x40))], &willing, S);
    assert_eq!(said.heard("a.i2c"), ["27500 says answers 1 no_address"]);
    assert_eq!((moments(&said, "low.i2c"), moments(&said, "b.i2c")), (vec![97_500], vec![415_000]));
    assert_eq!(said.end(), (1, 1, 0));
}

/// Rule 12: the device counts how often it was asked. `a` and `b` ask in one instant: `a` gets 1 and `b` gets 2, one exchange later. Only the name
/// decided, and `tx` says so.
fn two_askers_in_one_instant(make: Make) {
    let asked = std::cell::Cell::new(0);
    let counts = |_: u64, d: &Delivery| {
        let Item::Request(r) = &d.items[0] else { return None };
        // `run_with` runs twice, and each run has two questions
        asked.set(asked.get() % 2 + 1);
        Some(answers(r.id, Status::Ok, &[asked.get()], 0))
    };
    let said = bus(make).run_with(&[offer(S, "b.i2c", asks(2, 0x40, &[], 1)), offer(S, "a.i2c", asks(1, 0x40, &[], 1))], &counts, 2 * S);
    // Read 1: 1 + 9 + 9 + 1 = 20 periods
    assert_eq!(said.heard("a.i2c"), ["1000050000 answers 1 ok:01"]);
    assert_eq!(said.heard("b.i2c"), ["1000100000 answers 2 ok:02"]);
    assert_eq!(said.tx[0].1.tied_with, [port("b.i2c")]);
}

/// "Lowest device address, then who asked first, then the asker's name", among all that wait when the bus gets free, and not one after the
/// other as they came (rule 12.2). `a` holds the bus until 387,500.
fn who_goes_next(make: Make) {
    let plan = bus(make);
    let order = |list: &[(u64, Do)]| {
        let said = plan.run_with(list, &willing, S);
        said.tx.iter().map(|(at, s)| (*at, s.from.part().to_string())).collect::<Vec<_>>()
    };
    let expect = |names: [&str; 3]| [(0, names[0].to_string()), (387_500, names[1].to_string()), (775_000, names[2].to_string())];
    // The address before the moment
    assert_eq!(order(&[offer(0, "a.i2c", w1r14(1, 0x40)), offer(1, "b.i2c", w1r14(1, 0x50)), offer(2, "c.i2c", w1r14(1, 0x40))]), expect(["a", "c", "b"]));
    // The moment before the name
    assert_eq!(order(&[offer(0, "a.i2c", w1r14(1, 0x40)), offer(1, "c.i2c", w1r14(1, 0x40)), offer(2, "b.i2c", w1r14(1, 0x40))]), expect(["a", "c", "b"]));
    // The address before the name, on a free bus
    assert_eq!(order(&[offer(0, "a.i2c", w1r14(1, 0x50)), offer(0, "b.i2c", w1r14(1, 0x40)), offer(2, "c.i2c", w1r14(1, 0x50))]), expect(["b", "a", "c"]));
    // Who asks in the very instant in which the bus gets free takes part
    assert_eq!(order(&[offer(0, "a.i2c", w1r14(1, 0x40)), offer(1, "b.i2c", w1r14(1, 0x50)), offer(387_500, "c.i2c", w1r14(1, 0x40))]), expect(["a", "c", "b"]));
}

/// "One request may wait or run for each asking port": the second one is dropped at `t`, and the report comes 1 us later. Both cases: the first
/// one runs (`a`), the first one waits (`b`). In the instant in which its answer arrives a port can ask again.
fn a_second_request_of_one_port(make: Make) {
    let list = [
        offer(0, "a.i2c", w1r14(1, 0x40)),
        offer(5, "a.i2c", w1r14(2, 0x40)),
        offer(6, "b.i2c", w1r14(3, 0x40)),
        offer(7, "b.i2c", w1r14(4, 0x50)),
        offer(387_500, "a.i2c", w1r14(5, 0x40)),
    ];
    let said = bus(make).run_with(&list, &willing, S);
    assert_eq!(said.only(&["drop"]), ["5 drop 1 a.i2c queue_full", "7 drop 3 b.i2c queue_full"]);
    assert_eq!(said.heard("a.i2c"), ["1005 says answers 2 queue_full".into(), format!("387500 answers 1 ok:{ZEROS}"), format!("1162500 answers 5 ok:{ZEROS}")]);
    assert_eq!(said.heard("b.i2c"), ["1007 says answers 4 queue_full".into(), format!("775000 answers 3 ok:{ZEROS}")]);
    assert_eq!(said.end(), (3, 2, 0));
}

/// Rule 12.6, "No answer": `DeviceSilent` when the answer would have ended without holding, 387,500 after the question, whatever `answer_delay` is.
/// The device has no power from before, loses it before it has understood, or after it has answered, or says nothing. "An unplugged device ends a
/// request with `DeviceSilent`, as one without power. `NoAddress` only if no port of this link has the address."
fn a_silent_device(make: Make) {
    let delay = LinkChange::PortValue { port: port("low.i2c"), key: "answer_delay".into(), value: whole(MS as i64) };
    let cases: [(Vec<(u64, Do)>, Device); 7] = [
        (vec![plug(0, "low.i2c", false)], &willing),
        (vec![plug(MS + 50_000, "low.i2c", false)], &willing),
        (vec![plug(MS + 100_000, "low.i2c", false)], &willing),
        (vec![power(0, "low.i2c", false)], &willing),
        (vec![power(MS + 50_000, "low.i2c", false)], &willing),
        (vec![power(MS + 100_000, "low.i2c", false)], &willing),
        (vec![change(0, delay)], &nobody),
    ];
    for (mut list, device) in cases {
        list.extend([offer(MS, "a.i2c", w1r14(1, 0x40)), offer(MS + 1, "b.i2c", w1r14(2, 0x50))]);
        let said = bus(make).run_with(&list, &|now, d| if d.to == port("up.i2c") { willing(now, d) } else { device(now, d) }, S);
        assert_eq!(said.heard("a.i2c"), ["1387500 says answers 1 device_silent"]);
        // Nobody waits for ever: the bus is free then
        assert_eq!((moments(&said, "b.i2c"), said.end()), (vec![MS + 775_000], (1, 1, 0)));
    }
}

/// `Link::change`, `Power { on: true }` at `t`: what arrives there at `t` is lost. A device that gets its power in the instant in which it would have
/// understood hears nothing, and the request ends as `DeviceSilent`.
fn a_device_gets_its_power_in_the_instant_of_the_question(make: Make) {
    let list = [offer(0, "a.i2c", w1r14(1, 0x40)), power(0, "low.i2c", false), power(70_000, "low.i2c", true), offer(MS, "a.i2c", w1r14(2, 0x40))];
    let said = bus(make).run_with(&list, &willing, S);
    assert_eq!(said.heard("a.i2c"), ["387500 says answers 1 device_silent".into(), format!("1387500 answers 2 ok:{ZEROS}")]);
    assert_eq!(moments(&said, "low.i2c"), [MS + 70_000]);
}

/// `RefusedByte` comes from the device, so it counts as delivered. "It lasts as long as the whole request without a refusal, bytes to read included":
/// write 2 ends after 29 periods, and write 1 and read 14 after 155, not after the 28 or 29 at which a real one would end.
fn a_device_refuses_a_byte(make: Make) {
    let refuses = |_: u64, d: &Delivery| {
        let Item::Request(r) = &d.items[0] else { return None };
        Some(answers(r.id, Status::RefusedByte, &[], 0))
    };
    let said = bus(make).run_with(&[offer(0, "a.i2c", asks(1, 0x40, &[1, 2], 0))], &refuses, S);
    assert_eq!((said.heard("a.i2c"), said.end()), (vec!["72500 answers 1 refused_byte:".to_string()], (1, 0, 0)));
    let said = bus(make).run_with(&[offer(0, "a.i2c", w1r14(1, 0x40)), offer(1, "b.i2c", w1r14(2, 0x33))], &refuses, S);
    assert_eq!((said.heard("a.i2c"), said.end()), (vec!["387500 answers 1 refused_byte:".to_string()], (1, 1, 0)));
    // The next one waits for it
    assert_eq!(said.heard("b.i2c"), ["415000 says answers 2 no_address"]);
}

/// A device that says a word of the link, sends data beside `RefusedByte`, or not exactly as many bytes as were asked for is at fault, and so is one
/// that answers what nobody asked. Its asker hears `DeviceSilent`. A device cannot ask, a controller cannot answer, and nobody sends a level.
fn who_is_at_fault(make: Make) {
    let bad: [(u64, Status, &[u8]); 6] =
        [(1, Status::NoAddress, &[]), (1, Status::QueueFull, &[]), (1, Status::RefusedByte, &[0]), (1, Status::Ok, &[0]), (1, Status::Ok, &[0; 3]), (9, Status::Ok, &[0; 2])];
    for (id, status, data) in bad {
        let says = |_: u64, d: &Delivery| matches!(d.items[0], Item::Request(_)).then(|| answers(count(id), status, data, 0));
        // Read 2: understood after 25,000, the end after 1 + 9 + 18 + 1 = 29 periods
        let said = bus(make).run_with(&[offer(0, "a.i2c", asks(1, 0x40, &[], 2))], &says, S);
        assert_eq!((said.only(&["fault"]), said.heard("a.i2c")), (vec!["25000 fault low.i2c"], vec!["72500 says answers 1 device_silent".to_string()]), "{status:?} {data:?}");
    }
    let list = [offer(1, "low.i2c", w1r14(1, 0x50)), offer(2, "a.i2c", answers(count(1), Status::Ok, &[], 0)), offer(3, "a.i2c", Offer::level(Level::Low))];
    let said = bus(make).run(&list, S);
    assert_eq!((said.only(&["fault"]), said.end()), (vec!["1 fault low.i2c", "2 fault a.i2c", "3 fault a.i2c"], (0, 0, 0)));
}

/// "Fault `stuck`, or a cut bus: every request ends with `BusStuck` after 11 periods. `up` is false."
fn a_stuck_or_cut_bus(make: Make) {
    let stuck = |at, is| set(at, "stuck", Value::Switch(is));
    for (begins, ends) in [(cut(MS), restore(3 * MS)), (stuck(MS, true), stuck(3 * MS, false))] {
        let list = [begins, offer(2 * MS, "a.i2c", w1r14(1, 0x40)), look(2 * MS, &["up"]), ends, offer(3 * MS, "a.i2c", w1r14(2, 0x40)), look(4 * MS, &["up", "count"])];
        let said = bus(make).run_with(&list, &willing, S);
        assert_eq!(said.heard("a.i2c"), ["2027500 says answers 1 bus_stuck".into(), format!("3387500 answers 2 ok:{ZEROS}")]);
        assert_eq!(said.only(&["shows"]), ["2000000 shows up=false", "4000000 shows up=true count=1/1/0"]);
    }
}

/// "On a stuck or cut bus the waiting requests go one after the other in the usual order, each 11 periods, each `BusStuck`": the lowest address
/// first, also one that nobody has. Three ask at 2 ms; in the second part `a` runs, and `b` and `c` wait, when it happens.
fn who_waits_on_a_stuck_bus(make: Make) {
    for begins in [cut as fn(u64) -> (u64, Do), |at| set(at, "stuck", Value::Switch(true))] {
        let asks = [offer(2 * MS, "a.i2c", w1r14(1, 0x50)), offer(2 * MS, "b.i2c", w1r14(2, 0x40)), offer(2 * MS, "c.i2c", w1r14(3, 0x33))];
        let said = bus(make).run_with(&[&[begins(MS)], &asks[..]].concat(), &willing, S);
        assert_eq!(said.only(&["says"]), ["2027500 says c.i2c answers 3 bus_stuck", "2055000 says b.i2c answers 2 bus_stuck", "2082500 says a.i2c answers 1 bus_stuck"]);
        assert_eq!((said.rx.len(), said.end()), (0, (0, 3, 0)));
        let asks = [offer(0, "a.i2c", w1r14(1, 0x40)), offer(1, "b.i2c", w1r14(2, 0x50)), offer(2, "c.i2c", w1r14(3, 0x40))];
        let said = bus(make).run_with(&[&asks[..], &[begins(50_000)]].concat(), &willing, S);
        assert_eq!(said.only(&["says"]), ["387500 says a.i2c answers 1 device_silent", "415000 says c.i2c answers 3 bus_stuck", "442500 says b.i2c answers 2 bus_stuck"]);
    }
}

/// Table 2.4, "No answer (.., cut in the middle)": a request that runs ends as `DeviceSilent` when the answer would have ended, not after 11
/// periods. Before the device has understood, and after. "`stuck` that comes in the middle of an exchange does what a cut does there", and
/// `answer_delay` counts in neither; an end of it 10,000 ns later brings nothing back.
fn a_cut_in_the_middle_of_a_request(make: Make) {
    let delay = LinkChange::PortValue { port: port("low.i2c"), key: "answer_delay".into(), value: whole(MS as i64) };
    let stuck = |at, is| set(at, "stuck", Value::Switch(is));
    for at in [50_000, 100_000] {
        for list in [vec![cut(at)], vec![stuck(at, true)], vec![cut(at), restore(at + 10_000)], vec![stuck(at, true), stuck(at + 10_000, false)]] {
            let said = bus(make).run_with(&[&[change(0, delay.clone()), offer(0, "a.i2c", w1r14(1, 0x40))], &list[..]].concat(), &willing, S);
            assert_eq!((said.heard("a.i2c"), said.end()), (vec!["387500 says answers 1 device_silent".to_string()], (0, 1, 0)));
            assert_eq!(said.rx.len(), usize::from(at > 70_000), "only a device that understood before has it");
        }
    }
}

/// `Link::change` and `Link::drops`, the third kind: the asker is unplugged (`cut`) or loses its power (`no_power`). A request that waits has no
/// `tx`. One on the bus has one, and an `rx` only if the device had it already. All count as lost at once, and the link says nothing, now or later:
/// the side of the part ends them. What an unplugged port asks is dropped too.
fn the_asker_goes_away(make: Make) {
    for (gone, why) in [(plug as fn(u64, &str, bool) -> (u64, Do), "cut"), (power, "no_power")] {
        for (at, understood) in [(50_000, 0), (100_000, 1)] {
            let list = [offer(0, "a.i2c", w1r14(1, 0x40)), offer(1, "b.i2c", w1r14(2, 0x40)), gone(at, "a.i2c", false), gone(at, "b.i2c", false), look(at + 1, &["count"])];
            let said = bus(make).run_with(&list, &willing, S);
            assert_eq!(said.only(&["drop"]), [format!("{at} drop 0 a.i2c {why}"), format!("{at} drop 1 b.i2c {why}")]);
            assert_eq!((moments(&said, "low.i2c").len(), said.heard("a.i2c").len(), said.heard("b.i2c").len()), (understood, 0, 0));
            let asked: Vec<_> = said.tx.iter().map(|(_, s)| s.n.get()).collect();
            assert_eq!((asked, said.only(&["shows"])), (vec![0], vec![format!("{} shows count=0/2/0", at + 1).as_str()]));
        }
    }
    let said = bus(make).run_with(&[plug(0, "a.i2c", false), offer(5, "a.i2c", w1r14(1, 0x40))], &willing, S);
    assert_eq!((said.lines.clone(), said.end()), (vec!["5 drop 0 a.i2c cut".to_string()], (0, 1, 0)));
}

/// A change shortly before the end: the asker is told at the later of "the end", 387,500, and "the change + the smallest delay", 1,000. So 386,500 is the last
/// moment of a change after which the end does not move.
fn a_request_is_broken_shortly_before_its_end(make: Make) {
    for (at, told) in [(300_000, 387_500), (386_499, 387_500), (386_500, 387_500), (386_501, 387_501), (387_000, 388_000), (387_499, 388_499)] {
        for change in [plug(at, "low.i2c", false), power(at, "low.i2c", false), cut(at), set(at, "stuck", Value::Switch(true))] {
            let said = bus(make).run_with(&[offer(0, "a.i2c", w1r14(1, 0x40)), change.clone()], &willing, S);
            assert_eq!((said.heard("a.i2c"), said.end()), (vec![format!("{told} says answers 1 device_silent")], (0, 1, 0)), "{change:?}");
        }
    }
}

/// The same with a clock whose period is shorter than the smallest delay: a period more is not enough, it must be the whole 1,000. The request above has 155
/// periods: 31,000 at 5 MHz with 200 each, and 45,588 at 3.4 MHz (45,588.2) with 294. The one that writes two bytes and reads none has 29: 5,800 at 5 MHz.
fn a_fast_bus_is_broken_shortly_before_the_end(make: Make) {
    for (clock, write, read, end) in [(5_000_000, &[7][..], 14, 31_000), (3_400_000, &[7], 14, 45_588), (5_000_000, &[7, 8], 0, 5_800)] {
        for (before, later) in [(1_001, 0), (1_000, 0), (999, 1), (201, 799), (200, 800), (1, 999), (0, 1_000)] {
            let at = end - before;
            for change in [plug(at, "low.i2c", false), power(at, "low.i2c", false), cut(at), set(at, "stuck", Value::Switch(true))] {
                let mut plan = bus(make);
                plan.ends[0] = controller("a.i2c", clock);
                let said = plan.run_with(&[offer(0, "a.i2c", asks(1, 0x40, write, read)), change.clone()], &willing, S);
                let told = format!("{} says answers 1 device_silent", end + later);
                assert_eq!((said.heard("a.i2c"), said.end()), (vec![told], (0, 1, 0)), "{change:?} at {clock}");
            }
        }
    }
}

/// What changes in the instant in which a request would end, 387,500, comes before the end: an asker that goes away then hears no answer, and a device that goes
/// away, a cut or `stuck` still makes the request end as `DeviceSilent`. The asker is told one smallest delay later, at 388,500: "a report about something that
/// was changed at `t` comes at `t` + the smallest delay or later". One nanosecond after the end the answer has arrived, and it stays.
fn the_instant_in_which_a_request_ends(make: Make) {
    let run = |change| bus(make).run_with(&[offer(0, "a.i2c", w1r14(1, 0x40)), change], &willing, S);
    let answered = (vec![format!("387500 answers 1 ok:{ZEROS}")], (1, 0, 0));
    for (at, good) in [(387_500, false), (387_501, true)] {
        for (gone, why) in [(plug as fn(u64, &str, bool) -> (u64, Do), "cut"), (power, "no_power")] {
            let said = run(gone(at, "a.i2c", false));
            let drop = format!("{at} drop 0 a.i2c {why}");
            assert_eq!(said.only(&["drop"]), if good { vec![] } else { vec![drop.as_str()] });
            assert_eq!((said.heard("a.i2c"), said.end()), if good { answered.clone() } else { (vec![], (0, 1, 0)) });
        }
        for change in [plug(at, "low.i2c", false), power(at, "low.i2c", false), cut(at), set(at, "stuck", Value::Switch(true))] {
            let said = run(change.clone());
            let silent = (vec!["388500 says answers 1 device_silent".to_string()], (0, 1, 0));
            assert_eq!((said.heard("a.i2c"), said.end()), if good { answered.clone() } else { silent }, "{change:?}");
        }
        // Pulled in that instant, the request had not ended, and the port is busy for 27,500 more. Pulled later, the port is free
        let list = [
            offer(0, "a.i2c", w1r14(1, 0x40)),
            plug(at, "a.i2c", false),
            plug(390_000, "a.i2c", true),
            offer(414_999, "a.i2c", w1r14(2, 0x40)),
            offer(415_000, "a.i2c", w1r14(3, 0x40)),
        ];
        let said = bus(make).run_with(&list, &willing, S);
        let (taken, refused) = if good { ((2, 414_999), 3) } else { ((3, 415_000), 2) };
        assert_eq!((end_of(&said, taken.0), end_of(&said, refused).unwrap().1.as_str()), (Some((taken.1 + 387_500, "ok".into())), "queue_full"));
    }
}

/// The same for the instant in which the device would have understood the question, 70,000: it hears nothing. One nanosecond later it has the question.
/// Both times the request ends as `DeviceSilent` at 387,500.
fn the_instant_in_which_a_question_is_understood(make: Make) {
    for (at, understood) in [(70_000, 0), (70_001, 1)] {
        for change in [plug(at, "low.i2c", false), power(at, "low.i2c", false), cut(at), set(at, "stuck", Value::Switch(true))] {
            let said = bus(make).run_with(&[offer(0, "a.i2c", w1r14(1, 0x40)), change.clone()], &willing, S);
            assert_eq!((moments(&said, "low.i2c").len(), said.heard("a.i2c")), (understood, vec!["387500 says answers 1 device_silent".to_string()]), "{change:?}");
        }
    }
}

/// The asker makes the clock. Without it nothing holds the bus: it is free at once, for plug and power alike, whether the device had the request (at
/// 70,000) or not. `b` has waited since 1 and runs in that very instant, for 387,500; not 27,500 later, and not when the first request would have ended.
fn the_bus_is_free_when_the_asker_is_gone(make: Make) {
    for gone in [plug as fn(u64, &str, bool) -> (u64, Do), power] {
        for at in [50_000, 100_000] {
            let said = bus(make).run_with(&[offer(0, "a.i2c", w1r14(1, 0x40)), offer(1, "b.i2c", w1r14(2, 0x40)), gone(at, "a.i2c", false)], &willing, S);
            assert_eq!(said.tx.iter().map(|(at, s)| (*at, s.n.get())).collect::<Vec<_>>(), [(0, 0), (at, 1)]);
            assert_eq!((said.heard("b.i2c").len(), said.rx.last().unwrap().0, said.end()), (1, at + 387_500, (1, 1, 0)));
        }
    }
}

/// "Only the `QueueFull` of a request that was refused before still comes, at its time", also if the plug was pulled in between.
fn what_the_link_owes_comes(make: Make) {
    let said = bus(make).run_with(&[offer(0, "a.i2c", w1r14(1, 0x40)), offer(100, "a.i2c", w1r14(2, 0x40)), plug(500, "a.i2c", false)], &willing, S);
    assert_eq!(said.only(&["drop"]), ["100 drop 1 a.i2c queue_full", "500 drop 0 a.i2c cut"]);
    assert_eq!(said.heard("a.i2c"), ["1100 says answers 2 queue_full"]);
}

/// What `a` hears of the request `id`: when, and the first word of its end.
fn end_of(said: &Traffic, id: u64) -> Option<(u64, String)> {
    let words = said.heard("a.i2c").into_iter().map(|line| line.replace("says ", ""));
    let mut mine = words.filter_map(|line| {
        let words: Vec<&str> = line.split(' ').collect();
        (words[1..3] == ["answers", &id.to_string()]).then(|| (words[0].parse().unwrap(), words[3].split(':').next().unwrap().to_string()))
    });
    let end = mine.next();
    assert!(mine.next().is_none(), "the request {id} ends twice");
    end
}
/// Refused by the link: a `drop` at once, and the end 1 us later.
fn is_refused(said: &Traffic, at: u64, n: u64, id: u64) {
    let drop = format!("{at} drop {n} a.i2c queue_full");
    assert!(said.only(&["drop"]).contains(&drop.as_str()), "{drop}: {:?}", said.lines);
    assert_eq!(end_of(said, id), Some((at + 1000, "queue_full".into())));
}

/// A port that asks is busy until its request has ended, whoever ends it. With the plug out the side of the part ends a request 11 periods of the port's
/// clock later. What `a` asks at 5 ends at 27,505 with 400 kHz, and at 110,005 with 100 kHz. The plug is back at 10,000. What is asked before that end is
/// refused by the link, and it does not make the port busy. In the very instant of the end the port is free: that request runs at once.
fn a_port_is_busy_until_the_part_has_ended_its_request(make: Make) {
    for (clock, ends, takes) in [(400_000, 27_505, 387_500), (100_000, 110_005, 1_550_000)] {
        let mut plan = bus(make);
        plan.ends[0] = controller("a.i2c", clock);
        let list = [
            plug(0, "a.i2c", false),
            offer(5, "a.i2c", w1r14(1, 0x40)),
            plug(10_000, "a.i2c", true),
            offer(20_000, "a.i2c", w1r14(2, 0x40)),
            offer(ends - 1, "a.i2c", w1r14(3, 0x40)),
            offer(ends, "a.i2c", w1r14(4, 0x40)),
        ];
        let said = plan.run_with(&list, &willing, S);
        assert_eq!(said.only(&["drop"])[0], "5 drop 0 a.i2c cut");
        is_refused(&said, 20_000, 1, 2);
        is_refused(&said, ends - 1, 2, 3);
        // 155 periods, as on a free bus. The link says nothing about the first one
        assert_eq!((end_of(&said, 1), end_of(&said, 4)), (None, Some((ends + takes, "ok".into()))));
        assert_eq!((said.tx.iter().map(|(at, s)| (*at, s.n.get())).collect::<Vec<_>>(), said.end()), (vec![(ends, 3)], (1, 3, 0)));
    }
}

/// The same after a pull that took a request away: its end is 11 periods after **the pull**, 50,000 + 27,500. The plug is back at 60,000. In the first part
/// the request of `a` was on the bus, which is free at once: the fourth request runs from 77,500 to 465,000. In the second part it
/// waited behind one of `b`, which has the bus until 387,500; then the next one of `a` runs, until 775,000.
fn a_port_is_busy_after_a_pull(make: Make) {
    for (before, n, ends) in [(vec![offer(0, "a.i2c", w1r14(1, 0x40))], 0, 465_000), (vec![offer(0, "b.i2c", w1r14(9, 0x40)), offer(1, "a.i2c", w1r14(1, 0x40))], 1, 775_000)] {
        let list = [
            plug(50_000, "a.i2c", false),
            plug(60_000, "a.i2c", true),
            offer(70_000, "a.i2c", w1r14(2, 0x40)),
            offer(77_499, "a.i2c", w1r14(3, 0x40)),
            offer(77_500, "a.i2c", w1r14(4, 0x40)),
        ];
        let said = bus(make).run_with(&[&before[..], &list[..]].concat(), &willing, S);
        assert_eq!(said.only(&["drop"])[0], format!("50000 drop {n} a.i2c cut"));
        is_refused(&said, 70_000, n + 1, 2);
        is_refused(&said, 77_499, n + 2, 3);
        assert_eq!((end_of(&said, 1), end_of(&said, 4), said.only(&["drop"]).len()), (None, Some((ends, "ok".into())), 3));
    }
}

/// "A refused request never makes the port busy", and "an end that is already set stays". The plug is out, `a` asks at 0 and again at 20,000: the second one
/// is refused. Then the plug goes in, out and in again. The port is free at 27,500, and not 11 periods after the second request (47,500) or after the
/// second pull (51,000). Both have a `drop` that says `cut`, as everything that a port with its plug out offers. The side of the part ends both, so the link
/// says nothing about them.
fn what_does_not_make_a_port_busy(make: Make) {
    let list = [
        plug(0, "a.i2c", false),
        offer(0, "a.i2c", w1r14(1, 0x40)),
        offer(20_000, "a.i2c", w1r14(2, 0x40)),
        plug(22_000, "a.i2c", true),
        plug(23_500, "a.i2c", false),
        plug(24_000, "a.i2c", true),
        offer(27_500, "a.i2c", w1r14(3, 0x40)),
    ];
    let said = bus(make).run_with(&list, &willing, S);
    assert_eq!((end_of(&said, 3), said.end()), (Some((27_500 + 387_500, "ok".into())), (1, 2, 0)));
    assert_eq!((said.only(&["drop"]), end_of(&said, 1), end_of(&said, 2)), (vec!["0 drop 0 a.i2c cut", "20000 drop 1 a.i2c cut"], None, None));
}

/// In the instant in which a request ends the port is free, so what is asked then is a request as any other, also if the plug is pulled later: it is dropped
/// at the pull, and the port is busy for 11 periods, 27,500, after that. The older request ends by the answer of the device at 387,500, or by the side of the
/// part at 27,500 because the plug was out. In the last part the plug is still out at that moment, so the new one ends 27,500 later, at 55,000.
fn asked_in_the_instant_of_an_end(make: Make) {
    let first = offer(0, "a.i2c", w1r14(1, 0x40));
    let answered = vec![first.clone(), offer(387_500, "a.i2c", w1r14(2, 0x40))];
    let ended = vec![plug(0, "a.i2c", false), first.clone(), plug(10_000, "a.i2c", true), offer(27_500, "a.i2c", w1r14(2, 0x40))];
    for (list, asked) in [(answered, 387_500), (ended, 27_500)] {
        let said = bus(make).run_with(&list, &willing, S);
        assert_eq!(end_of(&said, 2), Some((asked + 387_500, "ok".into())));
        let pull = asked + 20_000;
        let then = [plug(pull, "a.i2c", false), plug(pull + 5000, "a.i2c", true), offer(pull + 27_499, "a.i2c", w1r14(3, 0x40)), offer(pull + 27_500, "a.i2c", w1r14(4, 0x40))];
        let said = bus(make).run_with(&[&list[..], &then].concat(), &willing, S);
        assert!(said.only(&["drop"]).contains(&format!("{pull} drop 1 a.i2c cut").as_str()), "{:?}", said.lines);
        is_refused(&said, pull + 27_499, 2, 3);
        assert_eq!((end_of(&said, 2), end_of(&said, 4)), (None, Some((pull + 27_500 + 387_500, "ok".into()))));
    }
    let list = [
        plug(0, "a.i2c", false),
        first,
        offer(27_500, "a.i2c", w1r14(2, 0x40)),
        plug(30_000, "a.i2c", true),
        offer(54_999, "a.i2c", w1r14(3, 0x40)),
        offer(55_000, "a.i2c", w1r14(4, 0x40)),
    ];
    let said = bus(make).run_with(&list, &willing, S);
    is_refused(&said, 54_999, 2, 3);
    assert_eq!((end_of(&said, 2), end_of(&said, 4)), (None, Some((55_000 + 387_500, "ok".into()))));
}

/// "A loss of power frees the port", because the part that would end the request is gone. In the first part the plug was out and the port is busy until
/// 27,505; in the second part the request was on the bus. Both times the next one is taken and runs at once.
fn a_restart_frees_the_port(make: Make) {
    let list = [plug(0, "a.i2c", false), offer(5, "a.i2c", w1r14(1, 0x40)), plug(10_000, "a.i2c", true), power(12_000, "a.i2c", false), power(13_000, "a.i2c", true)];
    let said = bus(make).run_with(&[&list[..], &[offer(20_000, "a.i2c", w1r14(2, 0x40))]].concat(), &willing, S);
    assert_eq!((end_of(&said, 2), said.only(&["drop"])), (Some((407_500, "ok".into())), vec!["5 drop 0 a.i2c cut"]));
    let list = [offer(0, "a.i2c", w1r14(1, 0x40)), power(50_000, "a.i2c", false), power(60_000, "a.i2c", true), offer(70_000, "a.i2c", w1r14(2, 0x40))];
    let said = bus(make).run_with(&list, &willing, S);
    assert_eq!((end_of(&said, 2), said.only(&["drop"])), (Some((457_500, "ok".into())), vec!["50000 drop 0 a.i2c no_power"]));
}

/// Ruled on 2 January 2027: this bus carries addresses of 7 bits, so one above 0x7F is a fault of the port that asks, like an identifier of 29 bits on a CAN
/// bus. It is said at once, and nothing is asked. 0x7F is an address; nobody has it here, so the request ends after 11 periods.
fn an_address_above_seven_bits_is_a_fault(make: Make) {
    for address in [0x80, 0x150, 0xFFFF] {
        let said = bus(make).run_with(&[offer(5, "a.i2c", w1r14(1, address))], &willing, S);
        assert_eq!((said.lines.clone(), said.end()), (vec!["5 fault a.i2c".to_string()], (0, 0, 0)), "{address:x}");
    }
    let said = bus(make).run_with(&[offer(0, "a.i2c", w1r14(1, 0x7F))], &willing, S);
    assert_eq!((said.only(&["fault", "says"]), said.end()), (vec!["27500 says a.i2c answers 1 no_address"], (0, 1, 0)));
}

/// It is looked at before plug, power and the place for one request, and leaves no trace: no number `n`, and the port is not busy after it. With the plug
/// back at 10 a request at 11 ends 387,500 later. A request that runs already ends as if nothing had been asked.
fn such_a_fault_comes_before_everything_else(make: Make) {
    for gone in [plug as fn(u64, &str, bool) -> (u64, Do), power] {
        let list = [gone(0, "a.i2c", false), offer(5, "a.i2c", w1r14(1, 0x80)), gone(10, "a.i2c", true), offer(11, "a.i2c", w1r14(2, 0x40))];
        let said = bus(make).run_with(&list, &willing, S);
        assert_eq!(said.only(&["fault", "drop", "says"]), ["5 fault a.i2c"]);
        assert_eq!((said.heard("a.i2c"), said.tx[0].1.n, said.end()), (vec![format!("387511 answers 2 ok:{ZEROS}")], count(0), (1, 0, 0)));
    }
    let list = [offer(0, "a.i2c", w1r14(1, 0x40)), offer(50_000, "a.i2c", w1r14(2, 0x80)), offer(100_000, "a.i2c", w1r14(3, 0x80))];
    let said = bus(make).run_with(&list, &willing, S);
    assert_eq!(said.only(&["fault", "drop", "says"]), ["50000 fault a.i2c", "100000 fault a.i2c"]);
    assert_eq!((said.heard("a.i2c"), said.end()), (vec![format!("387500 answers 1 ok:{ZEROS}")], (1, 0, 0)));
}

/// Ruled on 2 January 2027: a device answers in the instant in which it has understood, here 70,000, and says with `hold` how long it takes. Later no
/// request waits for its answer, so an answer is a fault of the device, at the moment at which it comes. The asker hears what it hears of a device that
/// says nothing: `DeviceSilent` at 387,500. In that instant the answer is a fault too.
fn an_answer_after_its_instant_is_a_fault(make: Make) {
    for (status, data) in [(Status::Ok, &[0; 14][..]), (Status::RefusedByte, &[])] {
        for at in [70_001, 200_000, 387_499, 387_500] {
            let said = bus(make).run(&[offer(0, "a.i2c", w1r14(1, 0x40)), offer(at, "low.i2c", answers(count(1), status, data, 0))], S);
            assert_eq!(said.only(&["fault"]), [format!("{at} fault low.i2c")]);
            assert_eq!((said.heard("a.i2c"), said.end()), (vec!["387500 says answers 1 device_silent".to_string()], (0, 1, 0)), "{status:?} at {at}");
        }
    }
}

/// The right way to answer late: in the instant 70,000, with a `hold` of 1 ms. It ends at 387,500 + 1,000,000.
fn an_answer_in_its_instant_can_take_its_time(make: Make) {
    for hold in [0, MS] {
        let said = bus(make).run(&[offer(0, "a.i2c", w1r14(1, 0x40)), offer(70_000, "low.i2c", answers(count(1), Status::Ok, &[0; 14], hold))], S);
        assert_eq!((said.only(&["fault"]).len(), said.heard("a.i2c"), said.end()), (0, vec![format!("{} answers 1 ok:{ZEROS}", 387_500 + hold)], (1, 0, 0)));
    }
}

/// `low` answers the request of `a` too late, inside that request (200,000) or inside the next one, which `b` has with `up` (500,000). `b` gets its answer
/// as usual, 387,500 after `a` is done, and so does `a` when it asks `low` again.
fn a_late_answer_harms_nobody_else(make: Make) {
    let silent_once = |now: u64, d: &Delivery| if now == 70_000 { None } else { willing(now, d) };
    for at in [200_000, 500_000] {
        let late = offer(at, "low.i2c", answers(count(1), Status::Ok, &[0; 14], 0));
        let said = bus(make).run_with(&[offer(0, "a.i2c", w1r14(1, 0x40)), offer(1, "b.i2c", w1r14(2, 0x50)), late, offer(MS, "a.i2c", w1r14(3, 0x40))], &silent_once, S);
        assert_eq!(said.only(&["fault"]), [format!("{at} fault low.i2c")]);
        assert_eq!(said.heard("a.i2c"), ["387500 says answers 1 device_silent".into(), format!("1387500 answers 3 ok:{ZEROS}")]);
        assert_eq!((said.heard("b.i2c"), said.end()), (vec![format!("775000 answers 2 ok:{ZEROS}")], (2, 1, 0)));
    }
}

checks![
    what_a_bus_is,
    what_can_change,
    a_late_answer,
    how_long_a_request_takes,
    how_long_a_device_holds,
    no_such_device,
    two_askers_in_one_instant,
    who_goes_next,
    a_second_request_of_one_port,
    a_silent_device,
    a_device_gets_its_power_in_the_instant_of_the_question,
    a_device_refuses_a_byte,
    who_is_at_fault,
    a_stuck_or_cut_bus,
    who_waits_on_a_stuck_bus,
    a_cut_in_the_middle_of_a_request,
    the_asker_goes_away,
    a_request_is_broken_shortly_before_its_end,
    a_fast_bus_is_broken_shortly_before_the_end,
    the_instant_in_which_a_request_ends,
    the_instant_in_which_a_question_is_understood,
    the_bus_is_free_when_the_asker_is_gone,
    what_the_link_owes_comes,
    a_port_is_busy_until_the_part_has_ended_its_request,
    a_port_is_busy_after_a_pull,
    what_does_not_make_a_port_busy,
    asked_in_the_instant_of_an_end,
    a_restart_frees_the_port,
];

/// Checks that wait for a repair of the real link.
const WAITING: &[(&str, Check)] = &[
    ("an_address_above_seven_bits_is_a_fault", an_address_above_seven_bits_is_a_fault),
    ("such_a_fault_comes_before_everything_else", such_a_fault_comes_before_everything_else),
    ("an_answer_after_its_instant_is_a_fault", an_answer_after_its_instant_is_a_fault),
    ("an_answer_in_its_instant_can_take_its_time", an_answer_in_its_instant_can_take_its_time),
    ("a_late_answer_harms_nobody_else", a_late_answer_harms_nobody_else),
];
mod waiting {
    #[test]
    #[ignore = "M3-W4d"]
    fn an_address_above_seven_bits_is_a_fault() {
        super::an_address_above_seven_bits_is_a_fault(&mm_links::make);
    }
    #[test]
    #[ignore = "M3-W4d"]
    fn such_a_fault_comes_before_everything_else() {
        super::such_a_fault_comes_before_everything_else(&mm_links::make);
    }
    #[test]
    #[ignore = "M3-W4d"]
    fn an_answer_after_its_instant_is_a_fault() {
        super::an_answer_after_its_instant_is_a_fault(&mm_links::make);
    }
    #[test]
    #[ignore = "M3-W4d"]
    fn an_answer_in_its_instant_can_take_its_time() {
        super::an_answer_in_its_instant_can_take_its_time(&mm_links::make);
    }
    #[test]
    #[ignore = "M3-W4d"]
    fn a_late_answer_harms_nobody_else() {
        super::a_late_answer_harms_nobody_else(&mm_links::make);
    }
}

// ---- A small bus of our own, right and wrong -------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    AskedAtTheEnd,
    Queue,
    NameFirst,
    RepeatedStartCounts,
    AddedPeriods,
    AddsTheDelay,
    NeverEnds,
    SilentAtOnce,
    SilentWithHold,
    NoAddressForSilent,
    HoldOnly,
    TakesTwo,
    SecondAtOnce,
    BadAnswerPasses,
    RefusedIsLost,
    DeadCut,
    CutIsStuck,
    TellsTheUnplugged,
    ForgetsWhatItOwes,
    PowerAtOnce,
    TakesAnyChange,
    MadeOfAnything,
    AnswerHasTx,
    AnswerHasItsOwnNumber,
    NoAddressForUnplugged,
    RefusedEndsEarly,
    StuckOnlyLater,
    AllStuckAtOnce,
    HealsWithTheBus,
    FreeWithThePlug,
    FreeAfterAPull,
    BusyFromTheRequest,
    BusyInTheInstantOfTheEnd,
    BusyByAClockOfItsOwn,
    RefusedMakesBusy,
    PullSetsANewEnd,
    BusyWithoutPower,
    BusUntilThePartEnds,
    BusUntilTheWholeEnd,
    SecondIsQueueFull,
    ForgetsWhoAsksAtTheEnd,
    ChangesLast,
    TellsInTheInstant,
    TellsAtTheEnd,
    TellsOnePeriodLater,
    AsksForAnyAddress,
    SevenFIsAFault,
    PlugBeforeTheAddress,
    BusyBeforeTheAddress,
    FaultMakesBusy,
    TakesALateAnswer,
    SilentAboutALateAnswer,
    LateAnswerEndsTheRequest,
    HoldIsLate,
}

struct End {
    name: PortName,
    line: I2cLine,
    plugged: bool,
    power: Option<u64>,
    /// The side of the part ends a request of this port at this moment. Until then the port is busy
    busy: u64,
    /// When its last request ended by itself, and whether the one that it has now was asked in such an instant
    over: u64,
    at_the_end: bool,
}

#[derive(Clone)]
struct Ask {
    n: u64,
    from: usize,
    at: u64,
    ask: OfferedRequest,
}

struct Runs {
    ask: Ask,
    starts: u64,
    understood: u64,
    /// The end without holding
    ends: u64,
    device: Option<usize>,
    heard: bool,
    answer: Option<(u64, OfferedResponse)>,
    silent: bool,
    stuck: bool,
    /// When a change last made it silent
    changed: Option<u64>,
}

struct Bus {
    wrong: Wrong,
    ends: Vec<End>,
    waiting: Vec<Ask>,
    runs: Option<Runs>,
    /// Two wrong buses are not free before this moment
    free: u64,
    cut: bool,
    stuck: bool,
    offered: u64,
    delivered: u64,
    lost: u64,
    drops: Vec<Dropped>,
    reports: Vec<(u64, Report)>,
}

fn wrong_bus(wrong: Wrong, spec: &LinkSpec, ends: &[(PortName, PortSpec)]) -> Made {
    if wrong != Wrong::MadeOfAnything && (spec.sends_again || !spec.conditions.is_empty() || !spec.settings.is_empty()) {
        return Err("refused".into());
    }
    let end = |(name, facts): &(PortName, PortSpec)| match &facts.line {
        Some(Line::I2c(line)) => Ok(End { name: name.clone(), line: line.clone(), plugged: true, power: Some(0), busy: 0, over: 0, at_the_end: false }),
        _ => Err("no I2C port".to_string()),
    };
    let ends = ends.iter().map(end).collect::<Result<_, _>>()?;
    let bus = Box::new(Bus { wrong, ends, waiting: vec![], runs: None, free: 0, cut: false, stuck: false, offered: 0, delivered: 0, lost: 0, drops: vec![], reports: vec![] });
    Ok(if wrong == Wrong::ChangesLast { Box::new(ChangesLast(bus, vec![])) } else { bus })
}

impl Bus {
    fn is(&self, name: &PortName) -> Option<usize> {
        self.ends.iter().position(|e| e.name == *name)
    }
    fn periods(&self, asker: usize, n: u64) -> u64 {
        let clock = self.ends[asker].line.clock.unwrap();
        if self.wrong == Wrong::AddedPeriods { n * span(1, clock).unwrap() } else { span(n, clock).unwrap() }
    }
    fn give_up(&mut self, ask: &Ask, why: Why) {
        self.lost += 1;
        self.drops.push(Dropped::new(count(ask.n), self.ends[ask.from].name.clone(), why));
    }
    fn say(&mut self, at: u64, ask: &Ask, status: Status) {
        self.reports.push((at, Report::new(self.ends[ask.from].name.clone(), What::Response { id: ask.ask.id, status })));
    }
    fn hold(&self, runs: &Runs) -> u64 {
        let delay = runs.device.map_or(0, |d| self.ends[d].line.answer_delay_ns.get());
        match &runs.answer {
            Some((_, answer)) if self.wrong == Wrong::HoldOnly => answer.hold_ns.get(),
            Some((_, answer)) => answer.hold_ns.get() + delay,
            None if self.wrong == Wrong::SilentWithHold => delay,
            None => 0,
        }
    }
    /// The next moment of the request that runs.
    fn moment(&self) -> Option<u64> {
        let runs = self.runs.as_ref()?;
        if !runs.heard {
            return Some(runs.understood);
        }
        if self.wrong == Wrong::RefusedEndsEarly && runs.answer.as_ref().is_some_and(|(_, answer)| answer.status == Status::RefusedByte) {
            return Some(runs.understood + self.periods(runs.ask.from, 1));
        }
        let ends = runs.ends + if runs.silent { 0 } else { self.hold(runs) };
        (runs.answer.is_some() || self.wrong != Wrong::NeverEnds).then_some(ends)
    }
}

impl Link for Bus {
    fn facts(&self) -> LinkFacts {
        LinkFacts::new(1000)
    }
    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        let i = self.is(from).ok_or_else(|| LinkError::NotMyPort(from.clone()))?;
        let fault = || Err(LinkError::AtFault { port: from.clone(), why: "sent what this bus cannot carry".into() });
        match item {
            Offer::Request(ask) if self.ends[i].line.clock.is_some() => {
                let wide = ask.address > if self.wrong == Wrong::SevenFIsAFault { 0x7E } else { 0x7F };
                let hidden = match self.wrong {
                    Wrong::AsksForAnyAddress => true,
                    Wrong::PlugBeforeTheAddress => !self.ends[i].plugged || self.ends[i].power.is_none(),
                    Wrong::BusyBeforeTheAddress => self.runs.as_ref().is_some_and(|r| r.ask.from == i),
                    _ => false,
                };
                if wide && !hidden {
                    if self.wrong == Wrong::FaultMakesBusy {
                        self.ends[i].busy = at.ns() + self.periods(i, 11);
                    }
                    return fault();
                }
                let ask = Ask { n: self.offered, from: i, at: at.ns(), ask: ask.clone() };
                self.offered += 1;
                let mine = self.waiting.iter().chain(self.runs.as_ref().map(|r| &r.ask)).any(|a| a.from == i);
                let clock = self.periods(i, 11);
                let (busy, wrong) = (self.ends[i].busy, self.wrong);
                let owed = at.ns() < busy + u64::from(wrong == Wrong::BusyInTheInstantOfTheEnd && busy > 0);
                let mine = mine || owed && wrong != Wrong::FreeWithThePlug;
                let end = &mut self.ends[i];
                end.at_the_end = wrong == Wrong::ForgetsWhoAsksAtTheEnd && at.ns() > 0 && (at.ns() == busy || at.ns() == end.over);
                let forgets = end.at_the_end;
                if (!self.ends[i].plugged && !owed && !forgets) || (owed && wrong == Wrong::RefusedMakesBusy) {
                    self.ends[i].busy = at.ns() + if wrong == Wrong::BusyByAClockOfItsOwn { 27_500 } else { clock };
                }
                if !self.ends[i].plugged {
                    self.give_up(&ask, if owed && wrong == Wrong::SecondIsQueueFull { Why::QueueFull } else { Why::Cut });
                } else if mine && self.wrong != Wrong::TakesTwo {
                    self.give_up(&ask, Why::QueueFull);
                    self.say(at.ns() + if self.wrong == Wrong::SecondAtOnce { 1 } else { 1000 }, &ask, Status::QueueFull);
                } else {
                    self.waiting.push(ask);
                }
                Ok(())
            }
            Offer::Response(answer) => {
                let good = self.wrong == Wrong::BadAnswerPasses;
                let Some(runs) = self.runs.as_mut().filter(|r| r.device == Some(i) && r.heard && r.answer.is_none()) else { return fault() };
                if at.ns() > runs.understood {
                    match self.wrong {
                        Wrong::TakesALateAnswer => (),
                        Wrong::SilentAboutALateAnswer => return Ok(()),
                        Wrong::LateAnswerEndsTheRequest => {
                            (runs.ends, runs.silent) = (at.ns() + 1, true);
                            return fault();
                        }
                        _ => return fault(),
                    }
                } else if self.wrong == Wrong::HoldIsLate && answer.hold_ns.get() > 0 {
                    return fault();
                }
                let bytes = answer.data.data.len();
                let right = match answer.status {
                    Status::Ok => bytes == runs.ask.ask.read as usize,
                    Status::RefusedByte => bytes == 0,
                    _ => false,
                };
                if !good && (!right || answer.id != runs.ask.ask.id) {
                    return fault();
                }
                runs.answer = Some((at.ns(), answer.clone()));
                Ok(())
            }
            _ => fault(),
        }
    }
    fn decide(&mut self, t: Time, out: &mut Vec<Sent>) {
        if let Some(runs) = &self.runs {
            if let (Some((at, answer)), Wrong::AnswerHasTx) = (runs.answer.as_ref().filter(|(at, _)| *at == t.ns()), self.wrong) {
                let item = Item::Response(Response::new(answer.clone(), kit::t(*at), kit::t(runs.ends)));
                let leg = Leg::new(self.ends[runs.ask.from].name.clone(), kit::t(runs.ends));
                out.push(Sent::new(count(runs.ask.n), self.ends[runs.device.unwrap()].name.clone(), item, vec![leg]));
            }
            return;
        }
        if t.ns() < self.free {
            return;
        }
        if self.wrong == Wrong::AllStuckAtOnce && (self.cut || self.stuck) {
            for ask in std::mem::take(&mut self.waiting) {
                self.lost += 1;
                let ends = t.ns() + self.periods(ask.from, 11);
                self.say(ends, &ask, Status::BusStuck);
            }
            return;
        }
        let name = |a: &Ask| self.ends[a.from].name.to_string();
        let key = |a: &Ask| match self.wrong {
            Wrong::Queue => (0, a.at, name(a)),
            Wrong::NameFirst => (0, 0, name(a)),
            _ => (a.ask.address, a.at, name(a)),
        };
        let Some(first) = (0..self.waiting.len()).min_by_key(|i| key(&self.waiting[*i])) else { return };
        let ask = self.waiting.remove(first);
        let now = t.ns();
        let tied = self.waiting.iter().filter(|a| (a.ask.address, a.at) == (ask.ask.address, ask.at)).map(|a| self.ends[a.from].name.clone()).collect();
        let there = |e: &End| e.plugged || self.wrong != Wrong::NoAddressForUnplugged;
        let device = self.ends.iter().position(|e| e.line.address == Some(ask.ask.address) && there(e));
        let (write, read) = (ask.ask.write.data.len() as u64, u64::from(ask.ask.read));
        let again = if self.wrong == Wrong::RepeatedStartCounts { 10 } else { 9 };
        let understood = 1 + 9 + 9 * write + if write > 0 && read > 0 { again } else { 0 };
        let stuck = (self.cut && self.wrong != Wrong::DeadCut) || self.stuck;
        let extra = if self.wrong == Wrong::AddsTheDelay { 1000 } else { 0 };
        let mut runs = Runs {
            starts: now,
            understood: now + self.periods(ask.from, understood) + extra,
            ends: now + self.periods(ask.from, understood + 9 * read + 1) + extra,
            device,
            heard: false,
            answer: None,
            silent: false,
            stuck,
            changed: None,
            ask,
        };
        if self.wrong == Wrong::AskedAtTheEnd {
            runs.understood = runs.ends - 1;
        }
        if stuck || device.is_none() {
            runs.heard = true;
            runs.ends = now + self.periods(runs.ask.from, 11);
        }
        let item = Item::Request(Request::new(runs.ask.ask.clone(), t, kit::t(runs.understood)));
        let legs = device.map(|d| Leg::new(self.ends[d].name.clone(), kit::t(runs.understood))).into_iter().collect();
        let mut sent = Sent::new(count(runs.ask.n), self.ends[runs.ask.from].name.clone(), item, legs);
        sent.tied_with = tied;
        out.push(sent);
        self.runs = Some(runs);
    }
    fn next(&self) -> Option<Time> {
        let free = (!self.waiting.is_empty() && self.runs.is_none()).then_some(self.free);
        self.moment().into_iter().chain(free.filter(|at| *at > 0)).chain(self.reports.iter().map(|r| r.0)).min().map(kit::t)
    }
    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>) {
        if self.moment() != Some(t.ns()) {
            return;
        }
        let powered = |e: &End| e.power.is_some_and(|from| from <= t.ns() || self.wrong == Wrong::PowerAtOnce);
        let runs = self.runs.as_mut().unwrap();
        let (n, asker) = (count(runs.ask.n), self.ends[runs.ask.from].name.clone());
        if !runs.heard {
            runs.heard = true;
            let device = &self.ends[runs.device.unwrap()];
            if powered(device) && device.plugged && !runs.silent {
                let item = Item::Request(Request::new(runs.ask.ask.clone(), kit::t(runs.starts), t));
                out.push(Delivery::new(n, asker, device.name.clone(), kit::t(runs.ask.at), vec![item], vec![]));
            } else {
                runs.silent = true;
                if self.wrong == Wrong::SilentAtOnce {
                    runs.ends = t.ns() + 1;
                }
            }
            return;
        }
        let runs = self.runs.take().unwrap();
        self.ends[runs.ask.from].over = t.ns();
        if let (Some((at, answer)), false) = (&runs.answer, runs.silent) {
            *(if answer.status == Status::RefusedByte && self.wrong == Wrong::RefusedIsLost { &mut self.lost } else { &mut self.delivered }) += 1;
            let item = Item::Response(Response::new(answer.clone(), kit::t(runs.starts), t));
            let n = if self.wrong == Wrong::AnswerHasItsOwnNumber { count(self.offered) } else { n };
            out.push(Delivery::new(n, self.ends[runs.device.unwrap()].name.clone(), asker, kit::t(*at), vec![item], vec![]));
            return;
        }
        self.lost += 1;
        let status = match (runs.stuck, runs.device) {
            (true, _) => Status::BusStuck,
            (_, None) => Status::NoAddress,
            _ if self.wrong == Wrong::NoAddressForSilent => Status::NoAddress,
            _ => Status::DeviceSilent,
        };
        // What is said about a change comes one smallest delay after it, or later
        let told = match runs.changed {
            Some(at) if self.wrong == Wrong::TellsAtTheEnd && at < t.ns() => t.ns(),
            Some(at) if self.wrong == Wrong::TellsOnePeriodLater => t.ns().max(at + self.periods(runs.ask.from, 1).min(1000)),
            Some(at) if self.wrong != Wrong::TellsInTheInstant => t.ns().max(at + 1000),
            _ => t.ns(),
        };
        self.say(told, &runs.ask, status);
    }
    fn counters(&self) -> Counters {
        Counters::new(count(self.delivered), count(self.lost), count(self.offered - self.delivered - self.lost)).unwrap()
    }
    fn change(&mut self, t: Time, change: &LinkChange) -> Result<(), ChangeError> {
        self.can_change(change)?;
        let whole = matches!(change, LinkChange::Restore | LinkChange::Set { value: Value::Switch(false), .. });
        if let Some(runs) = self.runs.as_mut().filter(|_| whole && self.wrong == Wrong::HealsWithTheBus) {
            runs.silent = false;
        }
        let gone = match change {
            LinkChange::Cut => {
                self.cut = true;
                if let Some(runs) = self.runs.as_mut().filter(|_| self.wrong != Wrong::DeadCut) {
                    (runs.silent, runs.stuck, runs.changed) = (true, self.wrong == Wrong::CutIsStuck, Some(t.ns()));
                }
                None
            }
            LinkChange::Restore => {
                self.cut = false;
                None
            }
            LinkChange::Set { value: Value::Switch(stuck), .. } => {
                self.stuck = *stuck;
                if let Some(runs) = self.runs.as_mut().filter(|_| *stuck && self.wrong != Wrong::StuckOnlyLater) {
                    (runs.silent, runs.changed) = (true, Some(t.ns()));
                }
                None
            }
            LinkChange::PortValue { port, value: Value::Whole(ns), .. } => {
                let i = self.is(port).unwrap();
                self.ends[i].line.answer_delay_ns = count(ns.get() as u64);
                None
            }
            LinkChange::Plug { port, inside } => {
                let i = self.is(port).unwrap();
                let out = self.ends[i].plugged && !inside;
                self.ends[i].plugged = *inside;
                let mine = self.waiting.iter().chain(self.runs.as_ref().map(|r| &r.ask)).find(|a| a.from == i).map(|a| a.at);
                let owed = t.ns() < self.ends[i].busy && self.wrong == Wrong::PullSetsANewEnd;
                if out && (mine.is_some() || owed) && self.wrong != Wrong::FreeAfterAPull && !self.ends[i].at_the_end {
                    let since = mine.filter(|_| self.wrong == Wrong::BusyFromTheRequest).unwrap_or(t.ns());
                    self.ends[i].busy = since + self.periods(i, 11);
                }
                (!inside).then_some((i, Why::Cut))
            }
            LinkChange::Power { port, on } => {
                let i = self.is(port).unwrap();
                self.ends[i].power = on.then(|| self.ends[i].power.unwrap_or(t.ns() + 1));
                if !on && self.wrong != Wrong::BusyWithoutPower {
                    self.ends[i].busy = 0;
                }
                (!on).then_some((i, Why::NoPower))
            }
            _ => unreachable!(),
        };
        let Some((i, why)) = gone else { return Ok(()) };
        if let Some(runs) = self.runs.as_mut().filter(|r| r.device == Some(i)) {
            (runs.silent, runs.changed) = (true, Some(t.ns()));
        }
        if self.wrong == Wrong::ForgetsWhatItOwes {
            self.reports.retain(|r| r.1.to != self.ends[i].name);
        }
        let mut gone: Vec<Ask> = take_if(&mut self.waiting, |a| a.from == i);
        if let Some(runs) = self.runs.take_if(|r| r.ask.from == i) {
            self.free = match self.wrong {
                Wrong::BusUntilThePartEnds => t.ns() + self.periods(i, 11),
                Wrong::BusUntilTheWholeEnd => runs.ends,
                _ => 0,
            };
            gone.push(runs.ask);
        }
        for ask in gone {
            self.give_up(&ask, why);
            if self.wrong == Wrong::TellsTheUnplugged {
                self.say(t.ns() + 27_500, &ask, Status::NoAddress);
            }
        }
        Ok(())
    }
    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError> {
        let good = match change {
            LinkChange::Cut | LinkChange::Restore => true,
            LinkChange::Plug { port, .. } | LinkChange::Power { port, .. } => self.is(port).is_some(),
            LinkChange::Set { key, value, from: None } => key == "stuck" && matches!(value, Value::Switch(_)),
            LinkChange::PortValue { port, key, value: Value::Whole(ns) } => self.is(port).is_some() && key == "answer_delay" && ns.get() >= 0,
            _ => false,
        };
        if good || self.wrong == Wrong::TakesAnyChange { Ok(()) } else { Err(ChangeError::new("no")) }
    }
    fn report(&mut self, t: Time, out: &mut Vec<Report>) {
        out.extend(take_if(&mut self.reports, |r| r.0 == t.ns()).into_iter().map(|r| r.1));
    }
    fn drops(&mut self, _: Time, out: &mut Vec<Dropped>) {
        self.drops.sort_by_key(|d| d.n);
        out.append(&mut self.drops);
    }
    fn outputs(&self, _: Time, out: &mut std::collections::BTreeMap<String, Value>) {
        out.insert("up".into(), Value::Switch(!self.cut && !self.stuck));
    }
}

#[test]
fn every_check_can_be_passed_and_finds_its_wrong_bus() {
    macro_rules! wrong {
        ($($what:ident: $($check:ident),*;)*) => {
            &[$((stringify!($what), &|s: &LinkSpec, e: &[(PortName, PortSpec)], _: &Seed| wrong_bus(Wrong::$what, s, e), &[$(stringify!($check)),*])),*]
        };
    }
    let wrong: &[(&str, Make, &[&str])] = wrong![
        AskedAtTheEnd: a_late_answer, how_long_a_request_takes;
        Queue: who_goes_next;
        NameFirst: who_goes_next;
        RepeatedStartCounts: a_late_answer, how_long_a_request_takes;
        AddedPeriods: how_long_a_request_takes;
        AddsTheDelay: a_late_answer, how_long_a_request_takes;
        NeverEnds: a_silent_device, no_such_device;
        SilentAtOnce: a_silent_device;
        SilentWithHold: a_silent_device;
        NoAddressForSilent: a_silent_device;
        HoldOnly: how_long_a_device_holds;
        TakesTwo: a_second_request_of_one_port, what_the_link_owes_comes;
        SecondAtOnce: a_second_request_of_one_port;
        BadAnswerPasses: who_is_at_fault;
        RefusedIsLost: a_device_refuses_a_byte;
        DeadCut: a_stuck_or_cut_bus, a_cut_in_the_middle_of_a_request;
        CutIsStuck: a_cut_in_the_middle_of_a_request;
        TellsTheUnplugged: the_asker_goes_away;
        ForgetsWhatItOwes: what_the_link_owes_comes;
        PowerAtOnce: a_device_gets_its_power_in_the_instant_of_the_question;
        TakesAnyChange: what_can_change;
        MadeOfAnything: what_a_bus_is;
        AnswerHasTx: a_late_answer;
        AnswerHasItsOwnNumber: a_late_answer;
        NoAddressForUnplugged: a_silent_device;
        RefusedEndsEarly: a_device_refuses_a_byte;
        StuckOnlyLater: a_cut_in_the_middle_of_a_request, who_waits_on_a_stuck_bus;
        AllStuckAtOnce: who_waits_on_a_stuck_bus;
        HealsWithTheBus: a_cut_in_the_middle_of_a_request;
        FreeWithThePlug: a_port_is_busy_until_the_part_has_ended_its_request, a_port_is_busy_after_a_pull;
        FreeAfterAPull: a_port_is_busy_after_a_pull;
        BusyFromTheRequest: a_port_is_busy_after_a_pull;
        BusyInTheInstantOfTheEnd: a_port_is_busy_until_the_part_has_ended_its_request, a_port_is_busy_after_a_pull, what_does_not_make_a_port_busy;
        BusyByAClockOfItsOwn: a_port_is_busy_until_the_part_has_ended_its_request;
        RefusedMakesBusy: a_port_is_busy_until_the_part_has_ended_its_request, a_port_is_busy_after_a_pull, what_does_not_make_a_port_busy;
        PullSetsANewEnd: what_does_not_make_a_port_busy;
        BusyWithoutPower: a_restart_frees_the_port;
        BusUntilThePartEnds: the_bus_is_free_when_the_asker_is_gone;
        BusUntilTheWholeEnd: the_bus_is_free_when_the_asker_is_gone, a_port_is_busy_after_a_pull, a_restart_frees_the_port;
        SecondIsQueueFull: what_does_not_make_a_port_busy;
        ForgetsWhoAsksAtTheEnd: asked_in_the_instant_of_an_end;
        TellsInTheInstant: the_instant_in_which_a_request_ends, a_request_is_broken_shortly_before_its_end;
        TellsAtTheEnd: a_request_is_broken_shortly_before_its_end;
        TellsOnePeriodLater: a_fast_bus_is_broken_shortly_before_the_end;
        AsksForAnyAddress: an_address_above_seven_bits_is_a_fault, such_a_fault_comes_before_everything_else;
        SevenFIsAFault: an_address_above_seven_bits_is_a_fault;
        PlugBeforeTheAddress: such_a_fault_comes_before_everything_else;
        BusyBeforeTheAddress: such_a_fault_comes_before_everything_else;
        FaultMakesBusy: such_a_fault_comes_before_everything_else;
        TakesALateAnswer: an_answer_after_its_instant_is_a_fault, a_late_answer_harms_nobody_else;
        SilentAboutALateAnswer: an_answer_after_its_instant_is_a_fault, a_late_answer_harms_nobody_else;
        LateAnswerEndsTheRequest: an_answer_after_its_instant_is_a_fault, a_late_answer_harms_nobody_else;
        HoldIsLate: an_answer_in_its_instant_can_take_its_time;
        ChangesLast: the_instant_in_which_a_request_ends, the_instant_in_which_a_question_is_understood;
    ];
    try_checks(&[CHECKS, WAITING].concat(), &|s, e, _| wrong_bus(Wrong::Nothing, s, e), wrong);
}
