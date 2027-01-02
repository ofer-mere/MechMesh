//! A device that is only a map of registers, behaviour `registers`. The source is the documentation of
//! `Payload::Registers`.
//!
//! **The names:** the ports are those in `Registers::over`; a register with `from: Setting(name)` reads the setting of that name; a register with
//! `from: Code` is the sample counter, whose rate is the setting `sample_rate` (an exact decimal, in Hz); fault `stuck`. No outputs.
//!
//! Ruled on 27 December 2026: `bytes_per_address` is how many bytes stand **behind** one address (1 to 4), and `size` counts addresses, so a register
//! holds `size` times `bytes_per_address` bytes, at most 8. Ruled on 2 January 2027: `byte_order` is the order of the whole number over all its addresses.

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

/// Two bytes behind each address: `one` = 0x1234 at 0 and `two` = 0xABCD at 1 have `size: 1`, `long` = 0x01020304 at 2 and 3 has
/// `size: 2`. The pointer goes on by one address after its second byte. A request that ends in the middle of an address leaves the pointer at it.
fn two_bytes_behind_an_address(make: Make) {
    let list = [("one", register(0, 1, 0x1234, None)), ("two", register(1, 1, 0xABCD, None)), ("long", register(2, 2, 0x0102_0304, None))];
    let mut wide = Registers::new(vec!["i2c".into()], ByteOrder::HighByteFirst, list.into_iter().map(|(n, r)| (n.to_string(), r)).collect());
    wide.bytes_per_address = 2;
    let said = |map: &Registers, questions: &[(&[u8], u32)]| answers(make, &device(map.clone()), questions);
    assert_eq!(said(&wide, &[(&[0], 2), (&[], 2), (&[], 4)]), [ok(&[0x12, 0x34]), ok(&[0xAB, 0xCD]), ok(&[1, 2, 3, 4])]);
    assert_eq!(said(&wide, &[(&[3], 2), (&[0], 8)]), [ok(&[3, 4]), ok(&[0x12, 0x34, 0xAB, 0xCD, 1, 2, 3, 4])]);
    assert_eq!(said(&wide, &[(&[0], 3), (&[], 2)]), [ok(&[0x12, 0x34, 0xAB]), ok(&[0xAB, 0xCD])], "it ended in the middle of address 1");
    // Four bytes written from address 1 on fill `two` and the first half of `long`; then the pointer is at 3
    assert_eq!(said(&wide, &[(&[1, 0x55, 0x66, 0x77, 0x88], 2), (&[1], 6)]), [ok(&[3, 4]), ok(&[0x55, 0x66, 0x77, 0x88, 3, 4])]);
    let mut stays = wide.clone();
    stays.reads = Step::One;
    assert_eq!(said(&stays, &[(&[0], 4)]), [ok(&[0x12, 0x34, 0x12, 0x34])]);
    let mut low_first = wide.clone();
    low_first.byte_order = ByteOrder::LowByteFirst;
    assert_eq!(said(&low_first, &[(&[0], 4)]), [ok(&[0x34, 0x12, 0xCD, 0xAB])]);
    // The order of the whole number over all its addresses: 0x01020304 is 4 3 at address 2 and 2 1 at address 3
    assert_eq!(said(&low_first, &[(&[2], 4), (&[3], 2)]), [ok(&[4, 3, 2, 1]), ok(&[2, 1])]);
    // The same for a value that the device makes: 100 and the beat of 0 and that of 1 ms are 102 = 0x66, in four bytes
    for (order, bytes) in [(ByteOrder::LowByteFirst, [0x66, 0, 0, 0]), (ByteOrder::HighByteFirst, [0, 0, 0, 0x66])] {
        let mut counts = wide.clone();
        (counts.byte_order, counts.map) = (order, [("samples".to_string(), register(2, 2, 100, Some(ValueFrom::Code)))].into());
        assert_eq!(said(&counts, &[(&[2], 4)]), [ok(&bytes)]);
    }
    // At most 8 bytes in a register: 2 addresses of 4 bytes are allowed, 3 are not
    wide.bytes_per_address = 4;
    wide.map = [("long".to_string(), register(0, 2, 7, None))].into();
    assert_eq!(said(&wide, &[(&[0], 8)]), [ok(&[0, 0, 0, 0, 0, 0, 0, 7])]);
    wide.map = [("long".to_string(), register(0, 3, 7, None))].into();
    assert!(make().start(&device(wide)).is_err());
}

/// One rule for every address at which the device does not do what is asked. `secret` at 0x60 can only be written, `identity` at
/// 0x75 only be read, 0x22 is behind the end of `high`.
fn what_cannot_be_done(make: Make) {
    let mut map = map();
    let mut secret = register(0x60, 1, 0x33, None);
    secret.access = Access::Write;
    map.map.insert("secret".into(), secret);
    let refused = || (Status::RefusedByte, vec![]);
    let said = |unmapped: Unmapped, questions: &[(&[u8], u32)]| {
        let mut map = map.clone();
        map.unmapped = unmapped;
        answers(make, &device(map), questions)
    };
    // Refused: the whole request, without the bytes that it could have given
    assert_eq!(said(Unmapped::Refuse, &[(&[0x60], 1), (&[0x60, 1], 0), (&[0x20], 3)]), [refused(), ok(&[]), refused()]);
    // The pointer stays at the refused address: 0x75 can be read there
    assert_eq!(said(Unmapped::Refuse, &[(&[0x75, 1], 0), (&[], 1)]), [refused(), ok(&[0x68])]);
    // What was written before the refused byte is kept
    assert_eq!(said(Unmapped::Refuse, &[(&[0x21, 0xAA, 0xBB], 0), (&[0x21], 1)]), [refused(), ok(&[0xAA])]);
    // The address byte alone, without data after it
    assert_eq!(said(Unmapped::Refuse, &[(&[0x40], 0), (&[0x75], 0), (&[0x60], 0)]), [refused(), ok(&[]), ok(&[])]);
    // Zero: read as 0, not written, and the pointer goes on
    assert_eq!(said(Unmapped::Zero, &[(&[0x60], 1), (&[0x21], 3), (&[0x40], 0)]), [ok(&[0]), ok(&[0x22, 0, 0]), ok(&[])]);
    assert_eq!(said(Unmapped::Zero, &[(&[0x75, 1], 0), (&[0x75], 1), (&[0x1F, 1, 2], 1), (&[0x20], 1)]), [ok(&[]), ok(&[0x68]), ok(&[0x22]), ok(&[2])]);
}

/// After `stuck` the counter goes on from where it stood, with the next beat of its old rhythm. Stuck from 5.5 to 8.5 ms: the beats 0 to 5
/// were counted, and the beats 6, 7 and 8 are missing for good. The beat of 9 ms is the seventh, that of 10 ms the eighth.
fn after_stuck(make: Make) {
    let at = [5600 * US, 8900 * US, 9 * MS, 9600 * US, 10 * MS];
    let feed: Vec<_> = at.iter().zip(1..).map(|(at, id)| ask(*at, id, &[0x10], 2)).chain([fault(5500 * US, "stuck", true), fault(8500 * US, "stuck", false)]).collect();
    let log = play(make(), &device(map()), &feed, S);
    let seen: Vec<_> = at.iter().zip(1..).map(|(at, id)| answer(&log, *at, id).1).collect();
    assert_eq!(seen, [[0, 106], [0, 106], [0, 107], [0, 107], [0, 108]]);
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

/// 1000 samples a second, the first at the beginning. At 10.07 ms there were the beats 0 to 10: 11 above the reset value, 111.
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
    #[test]
    #[ignore = "waits for W6"]
    fn two_bytes_behind_an_address() {
        super::two_bytes_behind_an_address(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn what_cannot_be_done() {
        super::what_cannot_be_done(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn after_stuck() {
        super::after_stuck(&real);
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
    LowFirstInsideAnAddressOnly,
    IgnoresTheSign,
    MultipliesByTheScale,
    FirstSampleAfterOnePeriod,
    CountsFromZero,
    NeverStuck,
    StartsWithAnything,
    AddressIsLong,
    OneAddressForEachByte,
    GoesOnInTheMiddle,
    ZerosForARefusedRead,
    IgnoresTheAccess,
    GoesOnAfterARefusal,
    UndoesARefusedWrite,
    TakesTheAddressAlone,
    CatchesUpAfterStuck,
    NewRhythmAfterStuck,
}

struct Model {
    wrong: Wrong,
    map: Registers,
    pointer: u32,
    /// How many bytes of that address were read or written already.
    part: u32,
    /// Each byte that is not made by the device itself, by its address and its place behind it.
    bytes: BTreeMap<(u32, u32), u8>,
    settings: BTreeMap<String, Value>,
    begin: u64,
    stuck: Option<u64>,
    /// The beats that it missed while it was stuck.
    missed: u64,
}

impl Model {
    fn samples(&self, now: u64) -> u64 {
        let now = self.stuck.unwrap_or(now);
        let Value::Decimal(rate) = &self.settings["sample_rate"] else { panic!() };
        let rate: u64 = rate.to_string().parse().unwrap();
        match now.checked_sub(self.begin) {
            None => 0,
            Some(since) => since * rate / S + u64::from(self.wrong != Wrong::FirstSampleAfterOnePeriod) - self.missed,
        }
    }

    fn at(&self, address: u32) -> Option<&Register> {
        self.map.map.values().find(|r| (r.address..r.address + u32::from(r.size)).contains(&address))
    }

    /// The step after one byte.
    fn on(&mut self, step: Step) {
        self.part += 1;
        if self.part >= u32::from(self.map.bytes_per_address) || self.wrong == Wrong::OneAddressForEachByte {
            self.part = 0;
            self.pointer += u32::from(step == Step::Next);
        }
    }

    /// What a read gives here. None: it cannot be read.
    fn byte(&self, now: u64) -> Option<u8> {
        let r = self.at(self.pointer).filter(|r| r.access != Access::Write || self.wrong == Wrong::IgnoresTheAccess)?;
        let raw = match &r.from {
            None => return self.bytes.get(&(self.pointer, self.part)).copied(),
            Some(ValueFrom::Code) => r.reset.unwrap().get() + self.samples(now),
            Some(ValueFrom::Setting(name)) => {
                let Value::Decimal(value) = &self.settings[name] else { panic!() };
                let value: f64 = value.to_string().parse().unwrap();
                let raw = if self.wrong == Wrong::MultipliesByTheScale { value * 0.5 } else { value / 0.5 };
                (if self.wrong == Wrong::IgnoresTheSign { raw.abs() } else { raw }) as i64 as u64
            }
            _ => panic!(),
        };
        Some(self.byte_of(r, raw, self.pointer - r.address, self.part))
    }

    fn byte_of(&self, r: &Register, raw: u64, address: u32, part: u32) -> u8 {
        let behind = u32::from(self.map.bytes_per_address);
        let (place, all) = (address * behind + part, u32::from(r.size) * behind);
        let high_first = self.map.byte_order == ByteOrder::HighByteFirst && self.wrong != Wrong::LowByteFirst;
        if !high_first && self.wrong == Wrong::LowFirstInsideAnAddressOnly {
            return (raw >> (8 * ((u32::from(r.size) - 1 - address) * behind + part))) as u8;
        }
        (raw >> (8 * if high_first { all - 1 - place } else { place })) as u8
    }

    /// None: refused.
    fn read(&mut self, n: u32, now: u64) -> Option<Vec<u8>> {
        let step = if self.wrong == Wrong::AlwaysNext { Step::Next } else { self.map.reads };
        let mut data = vec![];
        for _ in 0..n {
            match self.byte(now) {
                Some(byte) => data.push(byte),
                None if self.map.unmapped == Unmapped::Zero || self.wrong == Wrong::ZerosForARefusedRead => data.push(0),
                None => return None,
            }
            self.on(step);
        }
        Some(data)
    }

    /// The address and the data. None: refused.
    fn write(&mut self, bytes: &[u8]) -> Option<()> {
        let long = if self.wrong == Wrong::AddressIsLong { usize::from(self.map.bytes_per_address) } else { 1 };
        let (address, data) = bytes.split_at(long.min(bytes.len()));
        self.pointer = address.iter().fold(0, |all, byte| all << 8 | u32::from(*byte));
        let lax = self.map.unmapped == Unmapped::Zero || self.wrong == Wrong::ZeroForUnmapped;
        if !lax && self.at(self.pointer).is_none() && !(data.is_empty() && self.wrong == Wrong::TakesTheAddressAlone) {
            return None;
        }
        for byte in data {
            let can = self.at(self.pointer).is_some_and(|r| r.access != Access::Read || self.wrong == Wrong::IgnoresTheAccess);
            if can && self.wrong != Wrong::IgnoresData {
                self.bytes.insert((self.pointer, self.part), *byte);
            } else if !can && !lax {
                return None;
            }
            self.on(self.map.writes);
        }
        Some(())
    }

    fn answer(&mut self, r: &Request, now: u64) -> OfferedResponse {
        if self.wrong == Wrong::ForgetsThePointer {
            self.pointer = 0x20;
        }
        let early = (self.wrong == Wrong::ReadsBeforeItWrites && !r.write.data.is_empty()).then(|| {
            self.pointer = u32::from(r.write.data[0]);
            self.read(r.read, now)
        });
        let before = self.bytes.clone();
        let written = if r.write.data.is_empty() { Some(()) } else { self.write(&r.write.data) };
        if self.wrong != Wrong::GoesOnInTheMiddle {
            self.part = 0;
        }
        if written.is_none() && self.wrong == Wrong::UndoesARefusedWrite {
            self.bytes = before;
        }
        let data = written.and_then(|()| early.unwrap_or_else(|| self.read(r.read, now)));
        if self.wrong != Wrong::GoesOnInTheMiddle {
            self.part = 0;
        }
        if data.is_none() && self.wrong == Wrong::GoesOnAfterARefusal {
            self.pointer += 1;
        }
        let status = if data.is_some() { Status::Ok } else { Status::RefusedByte };
        OfferedResponse::new(r.id, status, data.unwrap_or_default())
    }
}

impl Part for Model {
    fn start(&mut self, start: &Start) -> Result<Turn, Refuse> {
        match &start.payload {
            Some(Payload::Registers(map)) if map.map.values().all(|r| (1..=8).contains(&(u16::from(r.size) * u16::from(map.bytes_per_address)))) => self.map = map.clone(),
            _ if self.wrong == Wrong::StartsWithAnything => {}
            _ => return Err(Refuse::new(ME, "this is no map of registers")),
        }
        self.settings = start.settings.clone();
        self.begin = if self.wrong == Wrong::CountsFromZero { 0 } else { start.at.ns() + start.start_offset.ns() };
        for r in self.map.map.values().filter(|r| r.from.is_none()) {
            for (address, part) in (0..u32::from(r.size)).flat_map(|a| (0..u32::from(self.map.bytes_per_address)).map(move |p| (a, p))) {
                self.bytes.insert((r.address + address, part), self.byte_of(r, r.reset.unwrap().get(), address, part));
            }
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
                Change::Part(PartChange::Fault { key, value }) if key == "stuck" && self.wrong != Wrong::NeverStuck => {
                    let now = advance.time.ns();
                    if *value == true.into() {
                        // Nothing falls on such a moment in these tests
                        self.stuck = Some(now);
                    } else {
                        let counted = self.samples(now);
                        self.stuck = None;
                        match self.wrong {
                            Wrong::CatchesUpAfterStuck => {}
                            Wrong::NewRhythmAfterStuck => self.begin = now + MS - counted * MS,
                            _ => self.missed += self.samples(now) - counted,
                        }
                    }
                }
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
    move || Box::new(Model { wrong, map: map(), pointer: 0, part: 0, bytes: BTreeMap::new(), settings: BTreeMap::new(), begin: 0, stuck: None, missed: 0 })
}

const RULES: [Rule; 10] =
    [the_pointer, two_bytes_behind_an_address, what_cannot_be_done, after_stuck, reads_of_one, writes, unmapped, a_setting, the_sample_counter, nonsense_is_refused];

#[test]
fn a_right_device_passes_and_every_wrong_one_is_caught() {
    for rule in RULES {
        rule(&model(Wrong::Nothing));
    }
    let cases: [(Wrong, Rule); 24] = [
        (Wrong::ForgetsThePointer, the_pointer),
        (Wrong::AlwaysNext, reads_of_one),
        (Wrong::IgnoresData, writes),
        (Wrong::ReadsBeforeItWrites, writes),
        (Wrong::ZeroForUnmapped, unmapped),
        (Wrong::SettingOfTheStart, a_setting),
        (Wrong::LowByteFirst, a_setting),
        (Wrong::LowFirstInsideAnAddressOnly, two_bytes_behind_an_address),
        (Wrong::IgnoresTheSign, a_setting),
        (Wrong::MultipliesByTheScale, a_setting),
        (Wrong::FirstSampleAfterOnePeriod, the_sample_counter),
        (Wrong::CountsFromZero, the_sample_counter),
        (Wrong::NeverStuck, the_sample_counter),
        (Wrong::StartsWithAnything, nonsense_is_refused),
        (Wrong::AddressIsLong, two_bytes_behind_an_address),
        (Wrong::OneAddressForEachByte, two_bytes_behind_an_address),
        (Wrong::GoesOnInTheMiddle, two_bytes_behind_an_address),
        (Wrong::ZerosForARefusedRead, what_cannot_be_done),
        (Wrong::IgnoresTheAccess, what_cannot_be_done),
        (Wrong::GoesOnAfterARefusal, what_cannot_be_done),
        (Wrong::UndoesARefusedWrite, what_cannot_be_done),
        (Wrong::TakesTheAddressAlone, what_cannot_be_done),
        (Wrong::CatchesUpAfterStuck, after_stuck),
        (Wrong::NewRhythmAfterStuck, after_stuck),
    ];
    for (wrong, rule) in cases {
        assert!(catches(rule, &model(wrong)), "{wrong:?} was not caught");
    }
}
