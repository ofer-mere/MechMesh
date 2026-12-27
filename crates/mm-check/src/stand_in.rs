//! The list of a stand-in computer: what it sends, when, and whether that can be.
//!
//! The list stands in the project at `stand_in`. It counts in the way whose behaviour is `stand-in`.

use crate::links::Joined;
use crate::model::{Model, Part};
use crate::place::Thing;
use crate::report::{Level as How, Report};
use crate::wiring::split_port;
use crate::wording::{names, names_or_none};
use mm_contract::{Data, Level, OfferedCan, StandInDoes, StandInEntry, When};
use mm_types::{Decimal, Time, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// The behaviour that plays such a list. The format itself names it.
const BEHAVIOUR: &str = "stand-in";
/// The most entries of one part. A limit of ours.
const MOST_ENTRIES: usize = 1_000;
/// No entry repeats faster. A limit of ours.
const SHORTEST_PERIOD_NS: u64 = 10_000;
/// The most bytes that one entry writes or reads. A limit of ours.
const MOST_BYTES: usize = 4_096;
/// The most bytes after the type of an Ethernet frame.
const MOST_IN_A_FRAME: usize = 1_500;
/// The largest identifier of a CAN frame: 29 bits.
const LARGEST_IDENTIFIER: i128 = 0x1FFF_FFFF;

/// The things that an entry can do.
const THINGS: [&str; 6] = ["text", "data", "can", "ethernet", "i2c", "level"];

/// An Ethernet address as text: six pairs of two hexadecimal digits in small letters.
pub(crate) fn read_mac(text: &str) -> Option<[u8; 6]> {
    let mut out = [0; 6];
    let mut pairs = text.split(':');
    for byte in &mut out {
        let pair = pairs.next().filter(|pair| pair.len() == 2 && pair.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))?;
        *byte = u8::from_str_radix(pair, 16).ok()?;
    }
    pairs.next().is_none().then_some(out)
}

/// The Ethernet address of a port: what the project says, or a locally administered one from the full name: 02 and five bytes of its SHA-256.
pub(crate) fn mac_of(name: &str, port: &Value) -> [u8; 6] {
    port.str("mac").and_then(read_mac).unwrap_or_else(|| {
        let hash = Sha256::digest(name.as_bytes());
        [2, hash[0], hash[1], hash[2], hash[3], hash[4]]
    })
}

/// Bytes as pairs of hexadecimal digits: `01 A0` or `01A0`.
fn read_bytes(text: &str) -> Result<Vec<u8>, String> {
    let wrong = || format!("'{text}' is no list of bytes. Write two hexadecimal digits for each, such as \"01 A0\"");
    let mut out = Vec::new();
    for word in text.split(' ').filter(|word| !word.is_empty()) {
        if word.len() % 2 != 0 || !word.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(wrong());
        }
        for pair in word.as_bytes().chunks(2) {
            out.push(std::str::from_utf8(pair).ok().and_then(|pair| u8::from_str_radix(pair, 16).ok()).ok_or_else(wrong)?);
        }
    }
    Ok(out)
}

/// What is wrong with an entry. The second one is right in the format, and no run can do it yet.
enum Wrong {
    Bad(String),
    NotBuilt(String),
}

impl From<String> for Wrong {
    fn from(why: String) -> Wrong {
        Wrong::Bad(why)
    }
}

fn bad<T>(why: impl Into<String>) -> Result<T, Wrong> {
    Err(Wrong::Bad(why.into()))
}

/// The time of `bits` at this speed in whole nanoseconds, rounded down.
fn bit_time(bits: Decimal, rate: Option<Decimal>) -> Option<u64> {
    let rate = rate.filter(|rate| *rate > Decimal::ZERO)?;
    let ns = bits.checked_mul(Decimal::from(1_000_000_000))?.checked_div(rate)?;
    u64::try_from(ns.trunc().mantissa()).ok()
}

fn plural(n: usize) -> String {
    if n == 1 { "1 byte".to_string() } else { format!("{n} bytes") }
}

impl Model<'_> {
    /// Is the chosen way of this part the one that plays the list?
    pub(crate) fn plays_a_list(&self, part: &Part) -> bool {
        part.way_facts().str("behaviour") == Some(BEHAVIOUR)
    }

    /// The list of one part: is it used, and is each entry right?
    pub(crate) fn check_stand_in(&self, path: &str, part: &Part, report: &mut Report) {
        let list = part.stand_in.as_map();
        let Some(list) = list.filter(|list| !list.is_empty()) else { return };
        let at = Thing::Part(path);
        if !self.plays_a_list(part) {
            let way = crate::fit::way_name(&part.way);
            self.add_finding(report, How::Notice, "stand-in", at, format!("its list 'stand_in' is not used in way '{way}'"));
            return;
        }
        if list.len() > MOST_ENTRIES {
            self.error(report, "stand-in", at, format!("stand_in has {} entries, and more than {MOST_ENTRIES} are not allowed. That is a limit of MechMesh", list.len()));
            return;
        }
        for (name, entry) in list {
            if !self.checker.work.spend(20) {
                return;
            }
            match self.entry(path, part, entry) {
                Ok(_) => {}
                Err(Wrong::Bad(why)) => self.error(report, "stand-in", at, format!("stand_in.{name}: {why}")),
                Err(Wrong::NotBuilt(why)) => self.error(report, "cannot-run-yet", at, format!("stand_in.{name}: {why}")),
            }
        }
    }

    /// The list of a part as a run needs it. Nothing if the chosen way does not play one. The project was checked, so nothing is left out.
    #[expect(dead_code, reason = "the preparation of a run (package W7b) is the first to ask for it")]
    pub(crate) fn stand_in_entries(&self, path: &str, part: &Part) -> Option<BTreeMap<String, StandInEntry>> {
        let list = part.stand_in.as_map().into_iter().flatten();
        self.plays_a_list(part).then(|| list.filter_map(|(name, entry)| Some((name.clone(), self.entry(path, part, entry).ok()?))).collect())
    }

    fn entry(&self, path: &str, part: &Part, entry: &Value) -> Result<StandInEntry, Wrong> {
        let port_name = entry.text("port");
        let Some(port) = part.ports.get(port_name) else {
            return bad(format!("this part has no port '{port_name}'. It has: {}", names_or_none(part.ports.keys())));
        };
        let things: Vec<&str> = THINGS.into_iter().filter(|thing| entry.has(thing)).collect();
        let thing = match things[..] {
            [thing] => thing,
            [] => return bad(format!("says nothing to do. Write one of {}", names(THINGS))),
            _ => return bad(format!("does one thing, not {}", names(&things))),
        };
        let type_ = self.type_of(port);
        let fits = match thing {
            "text" | "data" => type_.str("class") == Some("bytes"),
            "can" => type_.str("class") == Some("frames") && self.has_setting(port, "bitrate"),
            "ethernet" => type_.str("class") == Some("frames") && self.has_setting(port, "mac"),
            "i2c" => type_.str("medium") == Some("i2c"),
            _ => type_.str("class") == Some("signal"),
        };
        if !fits {
            return bad(format!("'{thing}' does not fit to the port {port_name}, which is {}", mm_types::with_article(port.text("type"))));
        }
        let needed = match (thing, port.str("role")) {
            ("i2c", role) if role != Some("controller") => Some("controller"),
            ("level", role) if !matches!(role, Some("output" | "both")) => Some("output"),
            _ => None,
        };
        if let Some(needed) = needed {
            return bad(format!("'{thing}' needs a port with role {needed}, and {port_name} is {}", crate::wording::show_or_none(port.get("role"))));
        }
        let (does, lasts) = self.does(path, port_name, port, thing, entry)?;
        let when = self.when(entry, lasts, port_name)?;
        Ok(StandInEntry::new(port_name, Some(when), does))
    }

    /// When an entry sends. `lasts`: how long one item takes on the wire at least, if somebody says the speed.
    fn when(&self, entry: &Value, lasts: Option<u64>, port: &str) -> Result<When, Wrong> {
        let time = |key: &str, value: &Value| -> Result<Time, String> {
            self.time(value).map_err(|e| format!("{key}: {e}"))?;
            let ns = u64::try_from(self.checker.units.nanoseconds(value).map_err(|e| format!("{key}: {e}"))?).ok();
            ns.and_then(|ns| Time::new(ns).ok()).ok_or_else(|| format!("'{key}: {}' is later than any run can end", value.show()))
        };
        let given = |key: &str| entry.get(key).map(|value| time(key, value)).transpose();
        match (entry.get("every"), entry.get("at")) {
            (Some(_), Some(_)) => bad("write 'every' or 'at', not both"),
            (None, None) => bad("nobody says when it sends. Write 'every' or 'at'"),
            (None, Some(at)) => {
                if let Some(key) = ["from", "until"].into_iter().find(|key| entry.has(key)) {
                    return bad(format!("'{key}' belongs to 'every', not to 'at'"));
                }
                let moments = at.as_list().unwrap_or_default().iter().map(|at| time("at", at)).collect::<Result<Vec<Time>, String>>()?;
                if !moments.windows(2).all(|two| two[0] < two[1]) {
                    return bad("at: each moment must be later than the one before it");
                }
                Ok(When::At(moments))
            }
            (Some(written), None) => {
                let period = time("every", written)?;
                let (from, until) = (given("from")?.unwrap_or(Time::ZERO), given("until")?);
                if until.is_some_and(|until| until <= from) {
                    return bad("'until' must be later than 'from', or nothing is ever sent");
                }
                if period.ns() < SHORTEST_PERIOD_NS {
                    return bad(format!("'every: {}' is shorter than 10us, and that is the shortest period that MechMesh allows", written.show()));
                }
                if let Some(lasts) = lasts.filter(|lasts| period.ns() < *lasts) {
                    return bad(format!("'every: {}' is shorter than one item needs on {port}: at least {lasts} ns", written.show()));
                }
                Ok(When::Every { period, from, until })
            }
        }
    }

    /// What an entry sends, and how long that takes on the wire at least.
    fn does(&self, path: &str, port_name: &str, port: &Value, thing: &str, entry: &Value) -> Result<(StandInDoes, Option<u64>), Wrong> {
        let rate = |key: &str, type_: &str| port.get(key).and_then(|value| self.checker.units.parse(value, type_).ok());
        let bits = |n: usize| Decimal::from(n);
        let at_most = |what: &str, n: usize, most: usize| if n > most { bad(format!("{what} has {}, and {most} is the limit", plural(n))) } else { Ok(()) };
        let nothing = Value::new_map();
        let inside = entry.get(thing).unwrap_or(&nothing);
        let bytes = |key: &str| inside.get(key).map_or(Ok(vec![]), |text| read_bytes(&text.show()).map_err(|e| format!("{thing}.{key}: {e}")));
        let number = |key: &str, highest: i128| match inside.get(key).map(|value| (value, value.as_int())) {
            None => Ok(0),
            Some((_, Some(n))) if (0..=highest).contains(&n) => Ok(n),
            Some((value, _)) => Err(format!("{thing}.{key}: {} is not a whole number from 0 to {highest}", value.show())),
        };
        Ok(match thing {
            "text" | "data" => {
                let data = if thing == "text" { inside.show().into_bytes() } else { read_bytes(&inside.show()).map_err(|e| format!("data: {e}"))? };
                if data.is_empty() {
                    return bad(format!("'{thing}' is empty, so nothing would be sent"));
                }
                at_most(thing, data.len(), MOST_BYTES)?;
                // A start bit, the data bits, the parity bit if there is one, and the stop bits.
                let number = |key: &str, usual: u32| port.get(key).and_then(Value::as_decimal).unwrap_or_else(|| Decimal::from(usual));
                let parity = u32::from(port.str("parity").is_some_and(|parity| parity != "none"));
                let one = Decimal::from(1 + parity) + number("data_bits", 8) + number("stop_bits", 1);
                let lasts = bit_time(one * bits(data.len()), rate("baud", "data-rate"));
                (StandInDoes::Bytes(Data::new(data)), lasts)
            }
            "can" => {
                let id = number("id", LARGEST_IDENTIFIER)?;
                let data = bytes("data")?;
                if data.len() > 8 {
                    return bad(format!("can.data has {}. A CAN frame carries at most 8, and CAN FD, which carries more, is not built yet", plural(data.len())));
                }
                if id > i128::from(mm_types::can::LARGEST_ID) {
                    return Err(Wrong::NotBuilt(format!("the identifier {id} is larger than {}. 29-bit identifiers come with milestone 7", mm_types::can::LARGEST_ID)));
                }
                // From the start bit to the end of the check sum without the stuff bits, then the tail and the pause. A real frame is never shorter.
                let lasts = 34 + 8 * data.len() as u32 + mm_types::can::TAIL_BITS + mm_types::can::PAUSE_BITS;
                let mut frame = OfferedCan::new(id as u32, data);
                frame.replace = entry.flag("replace");
                (StandInDoes::Can(frame), bit_time(Decimal::from(lasts), rate("bitrate", "data-rate")))
            }
            "ethernet" => {
                let to = match (inside.str("to"), inside.str("mac")) {
                    (Some(_), Some(_)) => return bad("ethernet: write 'to' or 'mac', not both"),
                    (None, None) => return bad("ethernet: nobody says where the frame goes. Write 'to' (a port of the project) or 'mac'"),
                    (None, Some(mac)) => read_mac(mac).ok_or_else(|| format!("ethernet.mac: {}", wrong_mac(mac)))?,
                    (Some(to), None) => self.address_behind(to)?,
                };
                let type_ = number("type", 0xFFFF)?;
                if type_ < 0x600 {
                    return bad(format!("ethernet.type: {type_} is no type but a length. Types begin at 0x0600, and 0x88B5 is for experiments"));
                }
                let mut data = bytes("data")?;
                at_most("ethernet.data", data.len(), MOST_IN_A_FRAME)?;
                if inside.has("size") {
                    let size = number("size", i128::MAX)?;
                    if size > MOST_IN_A_FRAME as i128 {
                        return bad(format!("ethernet.size: {size} is more than the {MOST_IN_A_FRAME} bytes that a frame can carry"));
                    }
                    if (size as usize) < data.len() {
                        return bad(format!("ethernet.size: {size} is less than the {} of 'data'", plural(data.len())));
                    }
                    data.resize(size as usize, 0);
                }
                let mut frame = to.to_vec();
                frame.extend(mac_of(&format!("{path}.{port_name}"), port));
                frame.extend((type_ as u16).to_be_bytes());
                frame.extend(data);
                // 8 bytes in front, the frame filled up to 60 bytes, 4 bytes of check sum, and 12 bytes in which the cable is quiet.
                let lasts = bits(8 * (frame.len().max(60) + 24));
                let speed = rate("speed", "data-rate").or_else(|| self.checker.units.parse(self.type_of(port).get("rate")?, "data-rate").ok());
                (StandInDoes::Ethernet { frame: Data::new(frame) }, bit_time(lasts, speed))
            }
            "i2c" => {
                let address = number("address", 0x7F)?;
                let write = bytes("write")?;
                at_most("i2c.write", write.len(), MOST_BYTES)?;
                let read = number("read", i128::MAX)?;
                if read > MOST_BYTES as i128 {
                    return bad(format!("i2c.read: {read} is more than {MOST_BYTES} bytes, and that is the limit"));
                }
                // 9 periods for each byte and each address byte, one for the start and one for the stop.
                let addresses = if write.is_empty() || read == 0 { 1 } else { 2 };
                let periods = bits(9 * (addresses + write.len() + read as usize) + 2);
                let lasts = bit_time(periods, rate("clock", "frequency"));
                (StandInDoes::Request { address: address as u16, write: Data::new(write), read: read as u32 }, lasts)
            }
            _ => (StandInDoes::Level(if inside.as_str() == Some("high") { Level::High } else { Level::Low }), None),
        })
    }

    /// The address of a port of the project, by its full name. A port of an assembly stands for the one inside.
    fn address_behind(&self, name: &str) -> Result<[u8; 6], String> {
        let mut full = name;
        // Each step leads one assembly further inside, so this ends.
        while let Some(inside) = self.exposed.get(full) {
            full = inside;
        }
        let (part, port) = split_port(full);
        match self.parts.get(part).and_then(|part| part.ports.get(port)) {
            Some(port) if self.type_of(port).str("class") == Some("frames") && self.has_setting(port, "mac") => Ok(mac_of(full, port)),
            Some(port) => Err(format!("ethernet.to: {name} is {}, which has no Ethernet address", mm_types::with_article(port.text("type")))),
            // What it is was told where it could not be read.
            None if self.is_lost_part(part) => Ok([0xFF; 6]),
            None => Err(format!("ethernet.to: there is no port '{name}'. Write component.port, with the name of its assembly in front")),
        }
    }

    /// Entries of two different parts with one identifier on one bus: both would send at once, and the bus could not tell them apart.
    pub(crate) fn check_identifiers(&self, path: &str, ends: &[Joined], report: &mut Report) {
        let mut senders: BTreeMap<i128, Vec<&str>> = BTreeMap::new();
        for end in ends.iter().filter(|end| self.plays_a_list(end.part)) {
            let (_, port) = split_port(end.name);
            for entry in end.part.stand_in.as_map().into_iter().flat_map(|list| list.values()).filter(|entry| entry.text("port") == port) {
                let Some(id) = entry.get("can").and_then(|frame| frame.get("id")).and_then(Value::as_int) else { continue };
                let all = senders.entry(id).or_default();
                if !all.contains(&end.part_name) {
                    all.push(end.part_name);
                }
            }
        }
        for (id, parts) in senders.into_iter().filter(|(_, parts)| parts.len() > 1) {
            let who = if let [one, other] = &parts[..] { format!("{one} and {other} both") } else { format!("{} all", names(parts)) };
            let message = format!("{who} send the identifier {id}. Only one part on a bus may send it, because two frames with one identifier destroy each other");
            self.error(report, "identifier-twice", Thing::Link(path), message);
        }
    }
}

pub(crate) fn wrong_mac(written: &str) -> String {
    format!("'{written}' is no Ethernet address. Write six pairs of small hexadecimal digits, such as 02:1b:00:3c:4d:5e")
}
