//! A device that is only a map of registers, behaviour `registers`: design of milestone 3, part 3.3, and the documentation of
//! `Payload::Registers`.
//!
//! **The names:** the ports are those in `Registers::over`; a register with `from: Setting(name)` reads the setting of that name; a register with
//! `from: Code` is the sample counter, whose rate is the setting `sample_rate` (an exact decimal, in Hz); fault `stuck`. No outputs.
//!
//! **Not tested, because two texts disagree** (progress file of M3-W3, "For the lead"): more than one byte for an address. In the format
//! `bytes_per_address` is how many bytes stand *behind* one address; the contract says how long the address itself is. Here it is 1 for both.

mod m3_rig;

use m3_rig::*;
use mm_contract::*;
use mm_types::{Count, ExactDecimal};
use std::collections::BTreeMap;

fn register(address: u32, size: u8, reset: u32, from: Option<ValueFrom>) -> Register {
    let mut r = Register::new(address, size, if from.is_some() { Access::Read } else { Access::ReadWrite });
    r.reset = Some(Count::from(reset));
    r.from = from;
    r
}

/// An identity 0x68 at 0x75, two bytes that can be written at 0x20 and 0x21, a counter of two bytes at 0x10 that begins at 100, and a register of
/// two bytes at 0x30 with a setting.
fn map() -> Registers {
    let mut offset = register(0x30, 2, 0, Some(ValueFrom::Setting("offset".into())));
    (offset.signed, offset.scale) = (true, Some(ExactDecimal::parse("0.5").unwrap()));
    let mut identity = register(0x75, 1, 0x68, None);
    identity.access = Access::Read;
    let list = [
        ("identity", identity),
        ("low", register(0x20, 1, 0x11, None)),
        ("high", register(0x21, 1, 0x22, None)),
        ("samples", register(0x10, 2, 100, Some(ValueFrom::Code))),
        ("offset", offset),
    ];
    Registers::new(vec!["i2c".into()], ByteOrder::HighByteFirst, list.into_iter().map(|(n, r)| (n.to_string(), r)).collect())
}

fn device(map: Registers) -> Start {
    let mut s = start("registers");
    s.settings.insert("sample_rate".into(), dec("1000"));
    s.settings.insert("offset".into(), dec("0"));
    s.ports.insert("i2c".into(), PortSpec::new("i2c", true, Some(Line::I2c(I2cLine::target(0x68)))));
    s.payload = Some(Payload::Registers(map));
    s
}

fn ask(at: u64, id: u32, write: &[u8], read: u32) -> (u64, In) {
    let request = OfferedRequest::new(Count::from(id), 0x68, write, read);
    item(at, "i2c", Item::Request(Request::new(request, t(at - 200 * US), t(at))))
}

/// Exactly one answer, in the turn of the request, with its number, without waiting.
#[track_caller]
fn answer(log: &Log, at: u64, id: u32) -> (Status, Vec<u8>) {
    let sent = log.sent_at(at);
    let [("i2c", Offer::Response(r))] = sent[..] else { panic!("at {at}: {sent:?}") };
    assert_eq!((r.id, r.hold_ns), (Count::from(id), Count::ZERO));
    (r.status, r.data.data.clone())
}

/// Asks one after the other, each 1 ms after the last, the first at 1 ms with the number 1.
fn answers(make: Make, start: &Start, questions: &[(&[u8], u32)]) -> Vec<(Status, Vec<u8>)> {
    let feed: Vec<_> = questions.iter().zip(1..).map(|((write, read), id)| ask(u64::from(id) * MS, id, write, *read)).collect();
    let log = play(make(), start, &feed, S);
    assert_eq!((log.sent.len(), log.names().len()), (questions.len(), 0));
    (1..=questions.len() as u32).map(|id| answer(&log, u64::from(id) * MS, id)).collect()
}

fn ok(data: &[u8]) -> (Status, Vec<u8>) {
    (Status::Ok, data.to_vec())
}

/// A write stores the register pointer; a read goes on from it, also in a later request, and also past the end of one register.
fn the_pointer(make: Make) {
    let said = answers(make, &device(map()), &[(&[0x75], 1), (&[0x20], 0), (&[], 1), (&[], 1), (&[0x20], 2)]);
    assert_eq!(said, [ok(&[0x68]), ok(&[]), ok(&[0x11]), ok(&[0x22]), ok(&[0x11, 0x22])]);
}

/// With `reads: one` it stays at the same address.
fn reads_of_one(make: Make) {
    let mut one = map();
    one.reads = Step::One;
    assert_eq!(answers(make, &device(one), &[(&[0x20], 3), (&[], 1)]), [ok(&[0x11; 3]), ok(&[0x11])]);
}

/// What follows the address is stored from there on: with `next` one address after the other, with `one` all at the same, so the last stays.
fn writes(make: Make) {
    let write: &[(&[u8], u32)] = &[(&[0x20, 0xAB, 0xCD], 0), (&[0x20], 2)];
    assert_eq!(answers(make, &device(map()), write), [ok(&[]), ok(&[0xAB, 0xCD])]);
    let mut one = map();
    one.writes = Step::One;
    assert_eq!(answers(make, &device(one), write), [ok(&[]), ok(&[0xCD, 0x22])]);
    // Both in one request: first the write, then the read goes on from the pointer
    assert_eq!(answers(make, &device(map()), &[(&[0x20, 0xAB], 1)]), [ok(&[0x22])]);
}

/// An address that no register has: refused, or 0 and a write that does nothing. The device goes on after it.
fn unmapped(make: Make) {
    let ask: &[(&[u8], u32)] = &[(&[0x40], 1), (&[0x40, 7], 0), (&[0x75], 1)];
    let refused = (Status::RefusedByte, vec![]);
    assert_eq!(answers(make, &device(map()), ask), [refused.clone(), refused, ok(&[0x68])]);
    let mut zero = map();
    zero.unmapped = Unmapped::Zero;
    let ask: &[(&[u8], u32)] = &[(&[0x40], 2), (&[0x40, 7], 0), (&[0x40], 1), (&[0x74], 2)];
    assert_eq!(answers(make, &device(zero), ask), [ok(&[0, 0]), ok(&[]), ok(&[0]), ok(&[0, 0x68])]);
}

/// The value of a setting **as it is now**, as raw number = value / scale: 2.5 / 0.5 = 5, and -2.5 gives -5 = 0xFFFB in 16 bits.
fn a_setting(make: Make) {
    let mut s = device(map());
    s.settings.insert("offset".into(), dec("2.5"));
    let log = play(make(), &s, &[ask(MS, 1, &[0x30], 2), setting(2 * MS, "offset", dec("-2.5")), ask(2 * MS, 2, &[0x30], 2)], S);
    assert_eq!([answer(&log, MS, 1), answer(&log, 2 * MS, 2)], [ok(&[0, 5]), ok(&[0xFF, 0xFB])]);
    let mut low_first = map();
    low_first.byte_order = ByteOrder::LowByteFirst;
    s.payload = Some(Payload::Registers(low_first));
    assert_eq!(answers(make, &s, &[(&[0x30], 2)]), [ok(&[5, 0])]);
}

/// 10.4 and decision 38: 1000 samples a second, the first at the beginning. At 10.07 ms there were the beats 0 to 10: 11 above the reset value, 111.
/// One ns before the beat of 10 ms there were 10, at it 11.
fn the_sample_counter(make: Make) {
    let at = [MS / 2, 10 * MS - 1, 10 * MS, 10_070 * US];
    let count = |start: &Start, begin: u64, more: &[(u64, In)]| {
        let feed: Vec<_> = at.iter().zip(1..).map(|(at, id)| ask(begin + at, id, &[0x10], 2)).chain(more.iter().cloned()).collect();
        let log = play(make(), start, &feed, begin + S);
        at.iter().zip(1..).map(|(at, id)| answer(&log, begin + at, id).1).map(|b| u16::from_be_bytes([b[0], b[1]])).collect::<Vec<_>>()
    };
    assert_eq!(count(&device(map()), 0, &[]), [101, 110, 111, 111]);

    // Its rhythm begins at the start offset, and at a later start again there: the life before is forgotten
    let mut s = device(map());
    s.start_offset = t(MS);
    assert_eq!(count(&s, 0, &[]), [100, 109, 110, 110]);
    (s.at, s.life) = (t(5 * S), Count::from(1));
    assert_eq!(count(&s, 5 * S, &[]), [100, 109, 110, 110]);

    // The rate is a setting. 3 Hz: only beat 0 in the first 333 ms
    let mut s = device(map());
    s.settings.insert("sample_rate".into(), dec("3"));
    assert_eq!(count(&s, 0, &[]), [101; 4]);

    // `stuck`, from 5.5 ms on: the beats 0 to 5 were counted
    assert_eq!(count(&device(map()), 0, &[fault(5500 * US, "stuck", true)]), [101, 106, 106, 106]);
}

/// What the types allow and makes no sense is refused at the start, with a sentence. It never loops and never panics.
fn nonsense_is_refused(make: Make) {
    let mut wrong: Vec<(&str, Option<Payload>)> = vec![("no payload", None), ("a payload for another part", Some(Payload::StandIn { entries: BTreeMap::new() }))];
    for size in [0, 9] {
        let mut m = map();
        m.map.insert("bad".into(), register(0x50, size, 0, None));
        wrong.push(("a size", Some(Payload::Registers(m))));
    }
    for (what, payload) in wrong {
        let mut s = device(map());
        s.payload = payload;
        assert!(make().start(&s).is_err(), "{what}");
    }
}

mod product {
    use super::*;

    fn real() -> Box<dyn Part> {
        mm_parts::make("registers").unwrap()
    }

    #[test]
    #[ignore = "waits for W6"]
    fn the_pointer() {
        super::the_pointer(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn reads_of_one() {
        super::reads_of_one(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn writes() {
        super::writes(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn unmapped() {
        super::unmapped(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn a_setting() {
        super::a_setting(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn the_sample_counter() {
        super::the_sample_counter(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn nonsense_is_refused() {
        super::nonsense_is_refused(&real);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    ForgetsThePointer,
    AlwaysNext,
    IgnoresData,
    ReadsBeforeItWrites,
    ZeroForUnmapped,
    SettingOfTheStart,
    LowByteFirst,
    IgnoresTheSign,
    MultipliesByTheScale,
    FirstSampleAfterOnePeriod,
    CountsFromZero,
    NeverStuck,
    StartsWithAnything,
}

struct Model {
    wrong: Wrong,
    map: Registers,
    pointer: u32,
    /// Each byte that can be written.
    bytes: BTreeMap<u32, u8>,
    settings: BTreeMap<String, Value>,
    begin: u64,
    stuck: Option<u64>,
}

impl Model {
    fn samples(&self, now: u64) -> u64 {
        let now = self.stuck.unwrap_or(now);
        let Value::Decimal(rate) = &self.settings["sample_rate"] else { panic!() };
        let rate: u64 = rate.to_string().parse().unwrap();
        match now.checked_sub(self.begin) {
            None => 0,
            Some(since) => since * rate / S + u64::from(self.wrong != Wrong::FirstSampleAfterOnePeriod),
        }
    }

    fn byte(&self, address: u32, now: u64) -> Option<u8> {
        let (_, r) = self.map.map.iter().find(|(_, r)| (r.address..r.address + u32::from(r.size)).contains(&address))?;
        let raw = match &r.from {
            None => return self.bytes.get(&address).copied(),
            Some(ValueFrom::Code) => r.reset.unwrap().get() + self.samples(now),
            Some(ValueFrom::Setting(name)) => {
                let Value::Decimal(value) = &self.settings[name] else { panic!() };
                let value: f64 = value.to_string().parse().unwrap();
                let raw = if self.wrong == Wrong::MultipliesByTheScale { value * 0.5 } else { value / 0.5 };
                (if self.wrong == Wrong::IgnoresTheSign { raw.abs() } else { raw }) as i64 as u64
            }
            _ => panic!(),
        };
        let place = address - r.address;
        let high_first = self.map.byte_order == ByteOrder::HighByteFirst && self.wrong != Wrong::LowByteFirst;
        let shift = if high_first { u32::from(r.size) - 1 - place } else { place };
        Some((raw >> (8 * shift)) as u8)
    }

    fn read(&mut self, n: u32, now: u64) -> Option<Vec<u8>> {
        (0..n)
            .map(|_| {
                let byte = self.byte(self.pointer, now).or((self.map.unmapped == Unmapped::Zero).then_some(0));
                self.pointer += u32::from(self.map.reads == Step::Next || self.wrong == Wrong::AlwaysNext);
                byte
            })
            .collect()
    }

    fn answer(&mut self, r: &Request, now: u64) -> OfferedResponse {
        if self.wrong == Wrong::ForgetsThePointer {
            self.pointer = 0x20;
        }
        let early = (self.wrong == Wrong::ReadsBeforeItWrites && !r.write.data.is_empty()).then(|| {
            self.pointer = u32::from(r.write.data[0]);
            self.read(r.read, now)
        });
        if let Some((address, data)) = r.write.data.split_first() {
            self.pointer = u32::from(*address);
            for byte in data {
                if self.bytes.contains_key(&self.pointer) && self.wrong != Wrong::IgnoresData {
                    self.bytes.insert(self.pointer, *byte);
                }
                self.pointer += u32::from(self.map.writes == Step::Next);
            }
            let known = self.byte(u32::from(*address), now).is_some();
            if !known && self.map.unmapped == Unmapped::Refuse && self.wrong != Wrong::ZeroForUnmapped {
                return OfferedResponse::new(r.id, Status::RefusedByte, []);
            }
        }
        let data = early.unwrap_or_else(|| self.read(r.read, now));
        OfferedResponse::new(r.id, Status::Ok, data.unwrap_or(vec![0; r.read as usize]))
    }
}

impl Part for Model {
    fn start(&mut self, start: &Start) -> Result<Turn, Refuse> {
        match &start.payload {
            Some(Payload::Registers(map)) if map.map.values().all(|r| (1..=8).contains(&r.size)) => self.map = map.clone(),
            _ if self.wrong == Wrong::StartsWithAnything => {}
            _ => return Err(Refuse::new(ME, "this is no map of registers")),
        }
        self.settings = start.settings.clone();
        self.begin = if self.wrong == Wrong::CountsFromZero { 0 } else { start.at.ns() + start.start_offset.ns() };
        for r in self.map.map.values().filter(|r| r.from.is_none()) {
            self.bytes.insert(r.address, r.reset.unwrap().get() as u8);
        }
        Ok(Turn::Done(Done::new(ME, Next::OnlyOnArrival)))
    }

    fn advance(&mut self, advance: &Advance) -> Turn {
        let mut done = Done::new(ME, Next::OnlyOnArrival);
        for change in &advance.changes {
            match change {
                Change::Part(PartChange::Setting { key, value }) if self.wrong != Wrong::SettingOfTheStart => {
                    self.settings.insert(key.clone(), value.clone());
                }
                Change::Part(PartChange::Fault { key, .. }) if key == "stuck" && self.wrong != Wrong::NeverStuck => self.stuck = Some(advance.time.ns()),
                _ => {}
            }
        }
        for arrival in &advance.arrivals {
            if let Item::Request(r) = &arrival.item {
                let response = self.answer(r, advance.time.ns());
                done.sent.push(Sending::new(&*arrival.port, advance.time, Offer::Response(response)));
            }
        }
        Turn::Done(done)
    }
}

fn model(wrong: Wrong) -> impl Fn() -> Box<dyn Part> {
    move || Box::new(Model { wrong, map: map(), pointer: 0, bytes: BTreeMap::new(), settings: BTreeMap::new(), begin: 0, stuck: None })
}

const RULES: [Rule; 7] = [the_pointer, reads_of_one, writes, unmapped, a_setting, the_sample_counter, nonsense_is_refused];

#[test]
fn a_right_device_passes_and_every_wrong_one_is_caught() {
    for rule in RULES {
        rule(&model(Wrong::Nothing));
    }
    let cases: [(Wrong, Rule); 13] = [
        (Wrong::ForgetsThePointer, the_pointer),
        (Wrong::AlwaysNext, reads_of_one),
        (Wrong::IgnoresData, writes),
        (Wrong::ReadsBeforeItWrites, writes),
        (Wrong::ZeroForUnmapped, unmapped),
        (Wrong::SettingOfTheStart, a_setting),
        (Wrong::LowByteFirst, a_setting),
        (Wrong::IgnoresTheSign, a_setting),
        (Wrong::MultipliesByTheScale, a_setting),
        (Wrong::FirstSampleAfterOnePeriod, the_sample_counter),
        (Wrong::CountsFromZero, the_sample_counter),
        (Wrong::NeverStuck, the_sample_counter),
        (Wrong::StartsWithAnything, nonsense_is_refused),
    ];
    for (wrong, rule) in cases {
        assert!(catches(rule, &model(wrong)), "{wrong:?} was not caught");
    }
}
