//! A part that is started again, after a restart or after its power was off, does the same as at its first start, only later: everything that it does by
//! itself counts from the moment of that start plus its start offset. The same rule for every built-in part.

mod m3_rig;

use m3_rig::*;
use mm_contract::*;
use mm_types::{BitRate, Count, ExactDecimal};

type Feed = Vec<(u64, In)>;

fn with_port(behaviour: &str, port: &str, class: &str, line: Option<Line>) -> Start {
    let mut s = start(behaviour);
    s.ports.insert(port.into(), PortSpec::new(class, true, line));
    s
}

fn sends(s: &mut Start, port: &str, name: &str, rate: &str) {
    let mut message = MessageSpec::new(port, "x-placeholder");
    message.sends.insert(name.into(), ExactDecimal::parse(rate).unwrap());
    s.messages.insert("own".into(), message);
}

/// Every built-in part with something to do, and what happens to it after its start at `begin`.
fn parts(begin: u64) -> Vec<(Start, Feed)> {
    let can_line = || Some(Line::Can(CanLine::new(BitRate::new(500_000).unwrap(), Count::from(15))));

    let mut sensor = with_port("serial-stream", "uart", "uart", None);
    sends(&mut sensor, "uart", "line", "3");
    sensor.settings.insert("line".into(), "hello".into());
    let line = Item::Bytes(Bytes::new(b"back\n".to_vec(), None, None));

    let mut drive = with_port("speed-drive", "can", "can", can_line());
    drive.ports.insert("stop".into(), PortSpec::new("gpio", true, Some(Line::Signal(SignalLine::new(PinRole::Input)))));
    sends(&mut drive, "can", "State", "10");
    for (key, value) in [("node_id", whole(1)), ("command_timeout", whole(200_000_000)), ("acceleration", dec("3600")), ("replace", true.into())] {
        drive.settings.insert(key.into(), value);
    }

    let mut contact = with_port("contact", "contact", "dry-contact", Some(Line::Signal(SignalLine::new(PinRole::Output))));
    contact.settings.insert("closes_to".into(), "high".into());
    contact.settings.insert("pressed".into(), false.into());

    let mut registers = with_port("registers", "i2c", "i2c", Some(Line::I2c(I2cLine::target(0x68))));
    registers.settings.insert("sample_rate".into(), dec("1000"));
    let mut samples = Register::new(0x10, 2, Access::Read);
    samples.from = Some(ValueFrom::Code);
    registers.payload = Some(Payload::Registers(Registers::new(vec!["i2c".into()], ByteOrder::HighByteFirst, [("samples".to_string(), samples)].into())));
    let ask = Item::Request(Request::new(OfferedRequest::new(Count::from(1), 0x68, [0x10], 2), t(begin + 9 * MS), t(begin + 10 * MS)));

    let mut switch = with_port("ethernet-switch", "p1", "1000base-t", Some(Line::Ethernet(EthernetLine::new(BitRate::new(1_000_000_000).unwrap(), "02:00:00:00:00:01"))));
    switch.ports.insert("p2".into(), PortSpec::new("1000base-t", true, Some(Line::Ethernet(EthernetLine::new(BitRate::new(1_000_000_000).unwrap(), "02:00:00:00:00:02")))));
    switch.settings.insert("forget_after".into(), whole(300 * S as i64));
    switch.settings.insert("table_size".into(), whole(1024));

    let mut computer = with_port("stand-in", "can0", "can", can_line());
    let every = When::Every { period: t(100 * MS), from: t(0), until: None };
    let entry = StandInEntry::new("can0", Some(every), StandInDoes::Can(OfferedCan::new(513, [1])));
    computer.payload = Some(Payload::StandIn { entries: [("go".to_string(), entry)].into() });

    vec![
        (sensor, vec![item(begin + 500 * MS, "uart", line)]),
        (drive, vec![]),
        (contact, vec![setting(begin + 500 * MS, "pressed", true.into())]),
        (registers, vec![item(begin + 10 * MS, "i2c", ask)]),
        (switch, vec![]),
        (computer, vec![]),
    ]
}

/// What the part did, with times from its start on.
fn from_its_start(mut s: Start, begin: u64, feed: &Feed) -> Log {
    s.at = t(begin);
    s.life = Count::from(u32::from(begin > 0));
    let mut log = play(mm_parts::make(&s.behaviour).unwrap(), &s, feed, begin + S);
    log.turns.iter_mut().for_each(|at| *at -= begin);
    log.sent.iter_mut().for_each(|(at, ..)| *at -= begin);
    log.outputs.iter_mut().for_each(|(at, ..)| *at -= begin);
    log
}

#[test]
fn a_later_start_is_the_first_one_later() {
    let begin = 5 * S + 7;
    let mut wrong = vec![];
    for offset in [0, 2_423_369] {
        for ((mut first, feed), (mut later, later_feed)) in parts(0).into_iter().zip(parts(begin)) {
            (first.start_offset, later.start_offset) = (t(offset), t(offset));
            let name = format!("{} with the offset {offset} ns", first.behaviour);
            let right = from_its_start(first, 0, &feed);
            // The control: a part that does nothing would agree with itself. A switch waits for frames, and says at once that it dropped none
            assert!(!right.sent.is_empty() || !right.outputs.is_empty(), "{name} does nothing");
            match std::panic::catch_unwind(|| from_its_start(later, begin, &later_feed)) {
                Ok(log) if log == right => {}
                Ok(log) => wrong.push(format!("{name}: {} sendings, not {}", log.sent.len(), right.sent.len())),
                Err(_) => wrong.push(format!("{name}: it asks for a moment that is over")),
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
