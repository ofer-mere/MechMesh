//! The block `registers`: a device that is only a map of registers ([`Payload::Registers`](mm_contract::Payload::Registers)).
//!
//! **A request:** the first byte that is written is the address, and the device keeps it (the pointer). The bytes after it are stored from there on.
//! Then the bytes to read are taken from the pointer on, also in a later request without a written byte. After the last byte of an address
//! the pointer goes on as `reads` and `writes` say. A request that ends in the middle of an address leaves the pointer at that address.
//!
//! **Where it cannot do what is asked** (no register at the address, a read of one that can only be written, a write to one that can only be read):
//! with `unmapped: refuse` the request ends as `RefusedByte` without data, what was written before stays, and the pointer stays there. With `zero` the
//! byte reads as 0, a write does nothing, and the pointer goes on.
//!
//! **The order of the bytes** is that of the whole number, over all addresses of its register: with the low byte first, 0x01020304 in two addresses
//! of two bytes reads 04 03 02 01.
//!
//! **Where a value comes from:** what was written or the reset value; a setting as it is now, divided by `scale`, to the nearest whole number, half away
//! from zero, and never beyond what fits into the register, as in a sensor at the end of its range; or this block itself: the counter of samples.
//!
//! **The counter of samples** is the reset value plus the number of beats so far, of the rhythm with the rate of the setting `sample_rate`. Beat 0 at
//! the beginning counts: with 1000 samples a second it is 11 above its reset value at 10.07 ms. It begins again at 0 when its register is full.
//! While the fault `stuck` is on no beat counts, and after it the count goes on from where it stood, with the next beat of the old rhythm.

use crate::common::{Settings, advanced, decimal, nearest, started};
use crate::cyclic::Cyclic;
use mm_contract::{
    Access, Advance, ByteOrder, Change, Data, Done, Item, Next, Offer, OfferedResponse, Part, PartChange, Payload, Refuse, Register, Registers, Request, Sending, Start, Status,
    Step, TimedText, Turn, Unmapped, Value, ValueFrom,
};
use mm_types::{Decimal, ExactDecimal, Rhythm, Time};
use std::collections::BTreeMap;

/// The address is one byte in a request.
const LAST_ADDRESS: u32 = 0xFF;

#[derive(Default)]
pub struct RegisterDevice {
    settings: Settings,
    over: Vec<String>,
    cells: Vec<Cell>,
    /// Address to the place in `cells`: what a read finds there, and what a write finds.
    readable: BTreeMap<u32, usize>,
    writable: BTreeMap<u32, usize>,
    bytes_per_address: u32,
    reads_go_on: bool,
    writes_go_on: bool,
    zero_for_unmapped: bool,
    low_byte_first: bool,
    pointer: u32,
    /// How many bytes of the address at the pointer this request has done.
    done_there: u32,
    samples: Option<Samples>,
}

/// One register.
struct Cell {
    name: String,
    address: u32,
    /// In bytes, 1 to 8.
    length: u32,
    source: Source,
}

enum Source {
    /// In the order of the addresses.
    Memory(Vec<u8>),
    Setting {
        key: String,
        scale: Decimal,
        signed: bool,
    },
    Samples {
        reset: u64,
    },
}

/// The counter of samples.
struct Samples {
    beats: Cyclic,
    /// How many beats there were when `stuck` began. None: it is not stuck.
    stuck_at: Option<u64>,
    /// The beats that fell into the times when it was stuck.
    missed: u64,
}

impl Samples {
    fn count(&self, now: Time) -> u64 {
        self.stuck_at.unwrap_or_else(|| self.beats.beats_up_to(now)) - self.missed
    }

    /// A change comes before the beat of the same moment.
    fn stuck(&mut self, on: bool, now: Time) {
        let before = now.ns().checked_sub(1).and_then(|ns| Time::new(ns).ok()).map_or(0, |t| self.beats.beats_up_to(t));
        match (on, self.stuck_at) {
            (true, None) => self.stuck_at = Some(before),
            (false, Some(at)) => {
                self.missed += before - at;
                self.stuck_at = None;
            }
            _ => {}
        }
    }
}

/// The largest raw number of so many bytes, 1 to 8.
fn full(length: u32) -> u64 {
    u64::MAX >> (64 - 8 * length)
}

/// The raw number of a setting in a register: two's complement if it has a sign.
fn raw_of(value: Decimal, scale: Decimal, signed: bool, length: u32) -> Option<u64> {
    let raw = nearest(value.checked_div(scale)?);
    let full = i128::from(full(length));
    let (least, most) = if signed { (-(full / 2) - 1, full / 2) } else { (0, full) };
    Some((raw.clamp(least, most) & full) as u64)
}

impl RegisterDevice {
    fn load(&mut self, map: &Registers, start: &Start) -> Result<(), String> {
        if let Some(port) = map.over.iter().find(|port| !start.ports.contains_key(*port)) {
            return Err(format!("the registers are read over the port {port}, which this part does not have"));
        }
        self.over = map.over.clone();
        let goes_on = |step: Step| match step {
            Step::Next => Ok(true),
            Step::One => Ok(false),
            other => Err(format!("this version does not have the step {other:?} for registers")),
        };
        (self.reads_go_on, self.writes_go_on) = (goes_on(map.reads)?, goes_on(map.writes)?);
        self.zero_for_unmapped = map.unmapped == Unmapped::Zero;
        self.low_byte_first = map.byte_order == ByteOrder::LowByteFirst;
        self.bytes_per_address = map.bytes_per_address.into();
        if !(1..=4).contains(&self.bytes_per_address) {
            return Err(format!("1 to 4 bytes can stand behind one address, not {}", self.bytes_per_address));
        }
        for (name, register) in &map.map {
            self.add(name, register, start).map_err(|why| format!("the register {name}: {why}"))?;
        }
        Ok(())
    }

    fn add(&mut self, name: &str, register: &Register, start: &Start) -> Result<(), String> {
        let size = u32::from(register.size);
        let length = size * self.bytes_per_address;
        if !(1..=8).contains(&length) {
            return Err(format!("it holds {length} bytes, and 1 to 8 are possible"));
        }
        if register.address > LAST_ADDRESS || register.address + size - 1 > LAST_ADDRESS {
            return Err("addresses of more than one byte are not built yet, so the last address is 0xFF".into());
        }
        let reset = register.reset.map_or(0, |n| n.get());
        if reset > full(length) {
            return Err(format!("its reset value {reset} does not fit into {length} bytes"));
        }
        let source = match &register.from {
            None => Source::Memory((0..length).map(|place| self.byte_of(reset, length, place)).collect()),
            Some(ValueFrom::Setting(key)) => {
                let scale = register.scale.map_or(Decimal::ONE, ExactDecimal::get);
                if scale <= Decimal::ZERO {
                    return Err(format!("its scale must be above 0, and it is {scale}"));
                }
                Source::Setting { key: key.clone(), scale, signed: register.signed }
            }
            Some(ValueFrom::Code) => {
                if self.samples.is_none() {
                    let begin = start.at.after(start.start_offset.ns()).map_err(|e| e.to_string())?;
                    let rhythm = Rhythm::new(decimal(&self.settings, "sample_rate")?.into(), begin).map_err(|e| e.to_string())?;
                    self.samples = Some(Samples { beats: Cyclic::at_rate(rhythm), stuck_at: None, missed: 0 });
                }
                Source::Samples { reset }
            }
            Some(other) => return Err(format!("this version cannot take its value from {other:?}")),
        };
        let place = self.cells.len();
        for (used, wanted, what) in [(&mut self.readable, register.access != Access::Write, "read"), (&mut self.writable, register.access != Access::Read, "written")] {
            for address in (register.address..register.address + size).filter(|_| wanted) {
                if let Some(other) = used.insert(address, place) {
                    return Err(format!("the address {address:#04X} can be {what} in {} too", self.cells[other].name));
                }
            }
        }
        self.cells.push(Cell { name: name.into(), address: register.address, length, source });
        Ok(())
    }

    /// The byte at this place of a raw number that is `length` bytes long.
    fn byte_of(&self, raw: u64, length: u32, place: u32) -> u8 {
        (raw >> (8 * if self.low_byte_first { place } else { length - 1 - place })) as u8
    }

    /// Looks at every value once, so that one that does not work is found at the start and at the change, not at the next read.
    fn check(&self, now: Time) -> Result<(), String> {
        self.cells.iter().try_for_each(|cell| self.byte_at(cell, 0, now).map(|_| ()))
    }

    /// The byte at this place of a register, as it is now.
    fn byte_at(&self, cell: &Cell, place: u32, now: Time) -> Result<u8, String> {
        let raw = match &cell.source {
            Source::Memory(bytes) => return Ok(bytes[place as usize]),
            Source::Setting { key, scale, signed } => {
                let value = match self.settings.get(key) {
                    Some(Value::Switch(on)) => Decimal::from(u8::from(*on)),
                    _ => decimal(&self.settings, key)?,
                };
                raw_of(value, *scale, *signed, cell.length).ok_or_else(|| format!("the register {}: {value} divided by {scale} is too large", cell.name))?
            }
            Source::Samples { reset } => reset.wrapping_add(self.samples.as_ref().map_or(0, |samples| samples.count(now))) & full(cell.length),
        };
        Ok(self.byte_of(raw, cell.length, place))
    }

    /// Which byte of its register is at the pointer, counted over all its addresses.
    fn place_in(&self, cell: &Cell) -> u32 {
        (self.pointer - cell.address) * self.bytes_per_address + self.done_there
    }

    /// Goes on after one byte.
    fn go_on(&mut self, to_the_next: bool) {
        self.done_there += 1;
        if self.done_there == self.bytes_per_address {
            self.done_there = 0;
            self.pointer = self.pointer.saturating_add(u32::from(to_the_next));
        }
    }

    /// Ok(None): the device refuses.
    fn read(&mut self, n: u32, now: Time) -> Result<Option<Vec<u8>>, String> {
        let mut data = vec![];
        for _ in 0..n {
            data.push(match self.readable.get(&self.pointer) {
                Some(cell) => {
                    let cell = &self.cells[*cell];
                    self.byte_at(cell, self.place_in(cell), now)?
                }
                None if self.zero_for_unmapped => 0,
                None => return Ok(None),
            });
            self.go_on(self.reads_go_on);
        }
        Ok(Some(data))
    }

    /// The address and what is stored from there on. Ok(false): the device refuses.
    fn write(&mut self, address: u8, data: &[u8]) -> Result<bool, String> {
        self.pointer = address.into();
        if !self.zero_for_unmapped && !self.readable.contains_key(&self.pointer) && !self.writable.contains_key(&self.pointer) {
            return Ok(false);
        }
        for byte in data {
            match self.writable.get(&self.pointer).copied() {
                Some(cell) => {
                    let place = self.place_in(&self.cells[cell]);
                    // What comes from a setting or from the block itself takes the byte and does not change
                    if let Source::Memory(bytes) = &mut self.cells[cell].source {
                        bytes[place as usize] = *byte;
                    }
                }
                None if self.zero_for_unmapped => {}
                None => return Ok(false),
            }
            self.go_on(self.writes_go_on);
        }
        Ok(true)
    }

    fn answer(&mut self, request: &Request, now: Time) -> Result<OfferedResponse, String> {
        self.done_there = 0;
        let Data { data, .. } = &request.write;
        let taken = match data.split_first() {
            Some((address, data)) => self.write(*address, data)?,
            None => true,
        };
        self.done_there = 0;
        let read = if taken { self.read(request.read, now)? } else { None };
        let status = if read.is_some() { Status::Ok } else { Status::RefusedByte };
        Ok(OfferedResponse::new(request.id, status, read.unwrap_or_default()))
    }

    fn change(&mut self, changes: &[Change], now: Time) -> Result<(), String> {
        for change in changes {
            match change {
                Change::Part(PartChange::Setting { key, value }) => {
                    self.settings.insert(key.clone(), value.clone());
                }
                Change::Part(PartChange::Fault { key, value }) if key == "stuck" => {
                    if let Some(samples) = &mut self.samples {
                        samples.stuck(*value == Value::Switch(true), now);
                    }
                }
                _ => {}
            }
        }
        if changes.is_empty() { Ok(()) } else { self.check(now) }
    }

    fn begin(&mut self, start: &Start) -> Result<Done, String> {
        let Some(Payload::Registers(map)) = &start.payload else {
            return Err("this part needs a map of registers, and it did not get one".into());
        };
        self.load(map, start)?;
        self.check(start.at)?;
        self.change(&start.changes, start.at)?;
        Ok(Done::new(start.part, Next::OnlyOnArrival))
    }

    fn turn(&mut self, advance: &Advance) -> Result<Done, String> {
        self.change(&advance.changes, advance.time)?;
        let mut done = Done::new(advance.part, Next::OnlyOnArrival);
        for arrival in &advance.arrivals {
            match &arrival.item {
                Item::Request(request) if self.over.contains(&arrival.port) => {
                    let response = self.answer(request, advance.time)?;
                    done.sent.push(Sending::new(&*arrival.port, advance.time, Offer::Response(response)));
                }
                Item::Report(_) => {}
                _ => done.notes.push(TimedText::new(advance.time, format!("something that is no request to these registers arrived at {} and was ignored", arrival.port))),
            }
        }
        Ok(done)
    }
}

impl Part for RegisterDevice {
    fn start(&mut self, start: &Start) -> Result<Turn, Refuse> {
        *self = RegisterDevice { settings: start.settings.clone(), ..RegisterDevice::default() };
        let done = self.begin(start);
        started(start, done)
    }

    fn advance(&mut self, advance: &Advance) -> Turn {
        let done = self.turn(advance);
        advanced(advance, done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mm_contract::PartId;
    use mm_types::{Count, Seed};

    /// Addresses 2 and 3 with two bytes each, or one address less with one byte each: the order is that of the whole number.
    #[test]
    fn low_byte_first_is_the_order_of_the_whole_number() {
        let device = |order, bytes, size| {
            let mut register = Register::new(2, size, Access::ReadWrite);
            register.reset = Some(Count::from(0x0102_0304_u32));
            let mut map = Registers::new(vec![], order, [("long".to_string(), register)].into());
            map.bytes_per_address = bytes;
            let mut device = RegisterDevice::default();
            device.load(&map, &Start::new(PartId(1), "it", "registers", Seed::from(1), Time::MAX)).unwrap();
            device
        };
        let asked = |device: &mut RegisterDevice, address, n| {
            assert!(device.write(address, &[]).unwrap());
            device.read(n, Time::ZERO).unwrap().unwrap()
        };
        for (bytes, size) in [(1, 4), (2, 2), (4, 1)] {
            assert_eq!(asked(&mut device(ByteOrder::LowByteFirst, bytes, size), 2, 4), [4, 3, 2, 1]);
            assert_eq!(asked(&mut device(ByteOrder::HighByteFirst, bytes, size), 2, 4), [1, 2, 3, 4]);
        }
        let mut low = device(ByteOrder::LowByteFirst, 2, 2);
        assert_eq!(asked(&mut low, 3, 2), [2, 1]);
        // Written from address 3 on: the two high bytes
        assert!(low.write(3, &[0xAA, 0xBB]).unwrap());
        assert_eq!(asked(&mut low, 2, 4), [4, 3, 0xAA, 0xBB]);
    }
}
