//! Frames and packets written byte by byte, and a player for one part with a network port. Used by the files `m4_*.rs` of this folder.
//!
//! The forms are written from RFC 768 (UDP), 791 (IP), 792 (ping), 826 (ARP), 894 (IP on Ethernet) and 9293 (TCP). No library of the product helps here, so that
//! a mistake of it cannot be on both sides.
#![allow(dead_code, reason = "each test file uses its own part of this")]

pub mod small;

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};

pub const US: u64 = 1_000;
pub const MS: u64 = 1_000_000;
pub const S: u64 = 1_000_000_000;

pub type Mac = [u8; 6];
pub type Ip = [u8; 4];
/// A station on an Ethernet: both its addresses.
pub type Station = (Ip, Mac);
pub const EVERYBODY: Mac = [0xFF; 6];

// ---- What a part is, as long as the contract has no items for a service -------------------------------------------------------------------------------

/// What reaches a part.
#[derive(Clone, Debug)]
pub enum Came {
    /// At its Ethernet port
    Frame(Vec<u8>),
    /// At its port to the service: a whole IP packet, and the name of the end that sent it
    Packet(Vec<u8>, &'static str),
}
/// What it sends, in the same instant.
#[derive(Clone, Debug, PartialEq)]
pub enum Went {
    Frame(Vec<u8>),
    Packet { data: Vec<u8>, to: Option<String> },
}
pub trait Node {
    /// What it sends, and when it wants to be woken.
    fn turn(&mut self, now: u64, came: &[Came]) -> (Vec<Went>, Option<u64>);
    /// Its outputs that are whole numbers.
    fn outputs(&self) -> BTreeMap<String, u64>;
}
/// The settings of the part and of its Ethernet port.
#[derive(Clone, Debug)]
pub struct Spec {
    pub behaviour: &'static str,
    pub mac: Mac,
    pub address: Option<(Ip, u8)>,
    pub address_translation: bool,
    pub idle_timeout: Option<u64>,
}
pub type Make<'a> = &'a dyn Fn(&Spec) -> Result<Box<dyn Node>, String>;
pub type Check = fn(Make);

/// The real part. It is joined here when the contract has the items `Packet` and the parts exist.
pub fn real(_: &Spec) -> Result<Box<dyn Node>, String> {
    unimplemented!("waits for the parts of milestone 4")
}

// ---- Bytes ------------------------------------------------------------------------------------------------------------------------------------------

/// "The 16 bit one's complement of the one's complement sum of all 16 bit words", with a byte of zeros behind an odd one.
pub fn checksum(parts: &[&[u8]]) -> u16 {
    let all: Vec<u8> = parts.concat();
    let mut sum: u32 = all.chunks(2).map(|two| u32::from(two[0]) << 8 | u32::from(*two.get(1).unwrap_or(&0))).sum();
    while sum > 0xFFFF {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}
fn two(n: usize) -> [u8; 2] {
    u16::try_from(n).unwrap().to_be_bytes()
}
pub const ICMP: u8 = 1;
pub const TCP: u8 = 6;
pub const UDP: u8 = 17;

/// A packet without options. `place`: the 16 bits with the flags and the place of a fragment.
pub fn ip_piece(protocol: u8, from: Ip, to: Ip, ttl: u8, place: u16, payload: &[u8]) -> Vec<u8> {
    let mut head = [&[0x45, 0][..], &two(20 + payload.len()), &[0, 1], &place.to_be_bytes(), &[ttl, protocol, 0, 0], &from, &to].concat();
    let sum = checksum(&[&head]);
    head[10..12].copy_from_slice(&sum.to_be_bytes());
    [head, payload.to_vec()].concat()
}
pub fn ip(protocol: u8, from: Ip, to: Ip, ttl: u8, payload: &[u8]) -> Vec<u8> {
    ip_piece(protocol, from, to, ttl, 0, payload)
}
fn pseudo(protocol: u8, from: Ip, to: Ip, length: usize) -> Vec<u8> {
    [&from[..], &to, &[0, protocol], &two(length)].concat()
}
/// One end of a conversation: address and port.
pub type At = (Ip, u16);

pub fn udp(from: At, to: At, ttl: u8, data: &[u8]) -> Vec<u8> {
    let mut all = [&from.1.to_be_bytes()[..], &to.1.to_be_bytes(), &two(8 + data.len()), &[0, 0], data].concat();
    let sum = checksum(&[&pseudo(UDP, from.0, to.0, all.len()), &all]);
    // "If the computed checksum is zero, it is transmitted as all ones"
    all[6..8].copy_from_slice(&(if sum == 0 { 0xFFFF } else { sum }).to_be_bytes());
    ip(UDP, from.0, to.0, ttl, &all)
}
pub const FIN: u8 = 1;
pub const SYN: u8 = 2;
pub const RST: u8 = 4;
pub const ACK: u8 = 16;
pub fn tcp(from: At, to: At, ttl: u8, flags: u8, seq: u32, ack: u32, data: &[u8]) -> Vec<u8> {
    let numbers = [&from.1.to_be_bytes()[..], &to.1.to_be_bytes(), &seq.to_be_bytes(), &ack.to_be_bytes()].concat();
    let mut all = [&numbers[..], &[5 << 4, flags], &[0x20, 0, 0, 0, 0, 0], data].concat();
    let sum = checksum(&[&pseudo(TCP, from.0, to.0, all.len()), &all]);
    all[16..18].copy_from_slice(&sum.to_be_bytes());
    ip(TCP, from.0, to.0, ttl, &all)
}
/// `question`: an echo message, else the reply to one.
pub fn ping(question: bool, from: Ip, to: Ip, ttl: u8, id: u16, number: u16) -> Vec<u8> {
    let mut all = [&[if question { 8 } else { 0 }, 0, 0, 0][..], &id.to_be_bytes(), &number.to_be_bytes(), b"how far"].concat();
    let sum = checksum(&[&all]);
    all[2..4].copy_from_slice(&sum.to_be_bytes());
    ip(ICMP, from, to, ttl, &all)
}
/// An Ethernet frame without its check sequence. Less than 46 bytes are filled up with zeros, "this padding is not part of the IP packet".
pub fn frame(to: Mac, from: Mac, kind: u16, body: &[u8]) -> Vec<u8> {
    let mut all = [&to[..], &from, &kind.to_be_bytes(), body].concat();
    all.resize(all.len().max(60), 0);
    all
}
pub fn arp(question: bool, from: Station, to: Station) -> Vec<u8> {
    let body = [&[0, 1, 8, 0, 6, 4, 0, if question { 1 } else { 2 }][..], &from.1, &from.0, &to.1, &to.0].concat();
    frame(if question { EVERYBODY } else { to.1 }, from.1, 0x0806, &body)
}
/// The ARP message in a frame: is it a question, who asks or answers, and for whom.
pub fn read_arp(frame: &[u8]) -> Option<(bool, Station, Station)> {
    if frame[12..14] != [8, 6] {
        return None;
    }
    assert_eq!(frame[14..21], [0, 1, 8, 0, 6, 4, 0], "no ARP message for IP on Ethernet");
    let part = |at: usize| (frame[at + 6..at + 10].try_into().unwrap(), frame[at..at + 6].try_into().unwrap());
    Some((frame[21] == 1, part(22), part(32)))
}
/// The IP packet in a frame, without what fills it up.
pub fn packet_in(frame: &[u8]) -> Option<&[u8]> {
    (frame[12..14] == [8, 0]).then(|| &frame[14..14 + usize::from(u16::from_be_bytes([frame[16], frame[17]]))])
}
/// The port of the sender, or the number of a ping.
pub fn port_of(packet: &[u8]) -> u16 {
    let at = usize::from(packet[0] & 15) * 4 + if packet[9] == ICMP { 4 } else { 0 };
    u16::from_be_bytes([packet[at], packet[at + 1]])
}

// ---- The player --------------------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Log {
    pub went: Vec<(u64, Went)>,
    pub outputs: BTreeMap<String, u64>,
}
impl Log {
    /// The packets that went into the service, each with the end for which it is.
    pub fn packets(&self) -> Vec<(u64, Vec<u8>, Option<&str>)> {
        let packet = |(at, went): &'_ (u64, Went)| match went {
            Went::Packet { data, .. } => Some((*at, data.clone())),
            Went::Frame(_) => None,
        };
        let ends = self.went.iter().filter_map(|(_, went)| if let Went::Packet { to, .. } = went { Some(to.as_deref()) } else { None });
        self.went.iter().filter_map(packet).zip(ends).map(|((at, data), to)| (at, data, to)).collect()
    }
    pub fn frames(&self) -> Vec<(u64, &[u8])> {
        self.went.iter().filter_map(|(at, went)| if let Went::Frame(frame) = went { Some((*at, &frame[..])) } else { None }).collect()
    }
    /// The IP packets that left through the Ethernet port, each with the station to which it went.
    pub fn out(&self) -> Vec<(u64, Mac, Vec<u8>)> {
        self.frames().into_iter().filter_map(|(at, frame)| packet_in(frame).map(|packet| (at, frame[..6].try_into().unwrap(), packet.to_vec()))).collect()
    }
    /// When it asked for which address.
    pub fn questions(&self) -> Vec<(u64, Ip)> {
        self.frames().into_iter().filter_map(|(at, frame)| read_arp(frame).filter(|(question, ..)| *question).map(|(_, _, to)| (at, to.0))).collect()
    }
    pub fn count(&self, name: &str) -> u64 {
        *self.outputs.get(name).unwrap_or_else(|| panic!("there is no output {name}: {:?}", self.outputs.keys()))
    }
}

/// Plays `list` to the part, and stands for the computers in `there` on its Ethernet: each answers a question for its address 10 us later.
/// What leaves the part is looked at every time: an IP packet has a right header, and a frame comes from the part's own address.
pub fn play(make: Make, spec: &Spec, there: &[Station], list: &[(u64, Came)], end: u64) -> Log {
    let mut node = make(spec).unwrap_or_else(|why| panic!("it is refused: {why}"));
    let mut coming: BTreeMap<u64, Vec<Came>> = BTreeMap::new();
    for (at, came) in list {
        coming.entry(*at).or_default().push(came.clone());
    }
    let (mut went, mut wake) = (vec![], None);
    for turns in 0.. {
        assert!(turns < 1_000_000, "it does not come to rest");
        let Some(now) = coming.keys().next().copied().into_iter().chain(wake).min().filter(|now| *now <= end) else { break };
        let (sent, next) = node.turn(now, &coming.remove(&now).unwrap_or_default());
        assert!(next.is_none_or(|next| next > now), "it wants to be woken at {next:?}, and it is {now}");
        wake = next;
        for one in &sent {
            let packet = match one {
                Went::Packet { data, .. } => Some(&data[..]),
                Went::Frame(frame) => {
                    assert_eq!(frame[6..12], spec.mac, "a frame from another station");
                    packet_in(frame)
                }
            };
            if let Some(packet) = packet {
                assert!(packet[0] >> 4 == 4 && checksum(&[&packet[..usize::from(packet[0] & 15) * 4]]) == 0, "a wrong header: {packet:02X?}");
                assert!(packet.len() <= 1500 && usize::from(u16::from_be_bytes([packet[2], packet[3]])) == packet.len());
            }
            if let Went::Frame(frame) = one
                && let Some((true, from, to)) = read_arp(frame)
                && let Some(host) = there.iter().find(|(ip, _)| *ip == to.0)
            {
                coming.entry(now + 10 * US).or_default().push(Came::Frame(arp(false, *host, from)));
            }
        }
        went.extend(sent.into_iter().map(|one| (now, one)));
    }
    Log { went, outputs: node.outputs() }
}

// ---- Right and wrong parts ------------------------------------------------------------------------------------------------------------------------------

/// `right` passes every check, each of `wrong` fails at least the checks that are named for it, and no check is without a wrong part that fails it.
pub fn try_checks(checks: &[(&'static str, Check)], right: Make, wrong: &[(&str, Make, &[&str])]) {
    let names: Vec<_> = checks.iter().map(|(name, _)| *name).collect();
    let listed: Vec<_> = wrong.iter().map(|(what, _, named)| (*what, *named)).collect();
    try_all(&names, &listed, &|check, model| checks[check].1(model.map_or(right, |k| wrong[k].1)));
}
/// The same for checks of any form. `run` runs one check with the right model (none), or with the wrong one of this number.
pub fn try_all(checks: &[&'static str], wrong: &[(&str, &[&str])], run: &dyn Fn(usize, Option<usize>)) {
    let fails = |check: usize, model: Option<usize>| catch_unwind(AssertUnwindSafe(|| run(check, model))).is_err();
    let failed: Vec<_> = (0..checks.len()).filter(|check| fails(*check, None)).map(|check| checks[check]).collect();
    assert!(failed.is_empty(), "the right part fails {failed:?}");
    let mut found = BTreeSet::new();
    for (k, (what, named)) in wrong.iter().enumerate() {
        // The slow ones only meet the wrong parts that name them
        let fast = |check: &usize| !checks[*check].starts_with("many") || named.contains(&checks[*check]);
        let failed: Vec<&str> = (0..checks.len()).filter(fast).filter(|check| fails(*check, Some(k))).map(|check| checks[check]).collect();
        println!("FOUND {what}: {failed:?}");
        for name in *named {
            assert!(failed.contains(name), "the part with {what:?} passes {name}. It fails only {failed:?}");
        }
        found.extend(failed);
    }
    let empty: Vec<_> = checks.iter().filter(|name| !found.contains(**name)).collect();
    assert!(empty.is_empty(), "no wrong part fails {empty:?}");
}

/// One test of the real part for each check, and the list of all checks for the test of the tests. `Check` and `real` are those of the file that calls this.
#[macro_export]
macro_rules! m4_checks {
    ($($name:ident),* $(,)?) => {
        const CHECKS: &[(&'static str, Check)] = &[$((stringify!($name), $name)),*];
        mod real {
            $(
                #[test]
                #[ignore = "waits for the parts of milestone 4"]
                fn $name() {
                    super::$name(&super::real);
                }
            )*
        }
    };
}
