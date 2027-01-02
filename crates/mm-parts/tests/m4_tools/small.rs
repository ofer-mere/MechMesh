//! What the network block of a part gives, and a small one written by hand.
//!
//! The small one is the right model for the tests of the block, and the computer at the other end in the tests of the bridge. It does what the rules ask and
//! not more: no window of its own for a slow network, no selective acknowledgements, one acknowledgement for each turn.
#![allow(dead_code, reason = "each test file uses its own part of this")]

use super::{ACK, At, EVERYBODY, FIN, ICMP, Ip, Mac, RST, S, SYN, Station, TCP, UDP, arp, checksum, frame, ip, packet_in, read_arp};
use std::collections::{BTreeMap, VecDeque};

/// The settings of the port.
#[derive(Clone, Debug)]
pub struct IpSettings {
    pub mac: Mac,
    pub address: Option<(Ip, u8)>,
    pub gateway: Option<Ip>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    /// Listens, or its opening is not answered yet
    Waits,
    Open,
    /// Everything that the other side sent was read, and it has closed. This side can still send
    TheyClosed,
    /// Both sides closed, or a reset
    Over,
}
/// What was thrown away.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drops {
    pub bad_checksum: u64,
    pub not_ours: u64,
    pub too_long: u64,
    /// Pieces of packets
    pub fragments: u64,
    /// UDP packets for a station that did not answer
    pub no_neighbour: u64,
}
/// One Ethernet port with an address. The numbers that it gives out name a UDP port or a TCP connection.
pub trait Block {
    fn udp(&mut self, local: u16) -> Result<usize, String>;
    /// Waits for one connection.
    fn tcp_listen(&mut self, local: u16) -> Result<usize, String>;
    fn tcp_connect(&mut self, to: At) -> Result<usize, String>;
    /// What arrived. It can be read at once, before `turn`.
    fn frame(&mut self, now: u64, frame: &[u8]);
    fn udp_send(&mut self, id: usize, to: At, data: &[u8]);
    fn udp_receive(&mut self, id: usize) -> Option<(At, Vec<u8>)>;
    /// How many bytes it took.
    fn tcp_write(&mut self, id: usize, data: &[u8]) -> usize;
    fn tcp_read(&mut self, id: usize, most: usize) -> Vec<u8>;
    fn tcp_state(&self, id: usize) -> State;
    /// Nothing more to send. What was written before still goes out.
    fn close(&mut self, id: usize);
    /// Whether a packet for this address leaves at once. If not, the block asks for the station, once a second until it answers.
    fn reaches(&mut self, to: Ip) -> bool;
    /// How many bytes of this side the other one has not confirmed, sent or not.
    fn unconfirmed(&self, id: usize) -> usize;
    /// When the other side last said something.
    fn heard(&self, id: usize) -> u64;
    /// Asks a silent partner whether it is still there: a segment that it must answer, because its number is an old one.
    fn ask(&mut self, id: usize);
    /// Ends a connection at once, with a reset. What was not sent is thrown away.
    fn end(&mut self, id: usize);
    /// At the end of each turn: what leaves now, and when it wants to be woken.
    fn turn(&mut self, now: u64) -> (Vec<Vec<u8>>, Option<u64>);
    fn dropped(&self) -> Drops;
}
pub type MakeBlock<'a> = &'a dyn Fn(&IpSettings, u64) -> Result<Box<dyn Block>, String>;

/// What a wrong block does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wrong {
    Nothing,
    NoAddressIsFine,
    AnswersForAll,
    DoesNotLearn,
    AsksForFarAddresses,
    TakesFramesOfOthers,
    DoesNotCountOthers,
    NoLookAtTheHeader,
    NoLookAtUdp,
    NoLookAtTcp,
    NoLookAtPings,
    CountsNoSums,
    UdpNeedsASum,
    SendsNoSum,
    ReadsWhatFillsUp,
    OneTurnLate,
    CutsLongOnes,
    TakesPieces,
    CountsNoPieces,
    SilentAtClosedUdp,
    AnswersEverybody,
    EmptyUnreachable,
    SilentAtClosedTcp,
    ResetsAReset,
    ResetWithoutNumber,
    NoPing,
    PingWithoutData,
    OpensForZero,
    FirstNumberIsFixed,
    EndOfNumbers,
    AddsWhatComesEarly,
    AddsItTwice,
    IgnoresTheWindow,
    NoDoubling,
    NeverAgain,
    OldNumbers,
    SleepsAtWindowZero,
    NeverAsksForRoom,
    LosesUnread,
    OneQuestionForAll,
    Impatient,
    CloseThrowsAway,
    TrustsTheLength,
    LargeForAll,
    SilentAboutRoom,
    WakesInThePast,
    WaitsForEver,
    ManyWait,
    SilentAboutTheAbsent,
    CountsOnlyTheFourth,
    GivesUpTcp,
    AsksForTheClosed,
    ReachesEverybody,
    AsksOnlyOnce,
    CountsOnlyUnsent,
    HearsOnlyData,
    AsksWithANewNumber,
    EndsLikeAClose,
    EndsInSilence,
}

const MOST: usize = 1460;
const ROOM: usize = 32_768;
const KNOWN_FOR: u64 = 60 * S;

struct Tcp {
    local: u16,
    peer: Option<At>,
    state: Phase,
    /// The oldest number that is not confirmed, the next one to send, and the highest that was ever sent
    una: u32,
    next: u32,
    most: u32,
    /// What the other side has room for
    window: u32,
    data: VecDeque<u8>,
    closing: bool,
    /// The number of our end, once it was sent, and whether that is confirmed
    end: Option<u32>,
    end_heard: bool,
    expects: u32,
    got: VecDeque<u8>,
    early: Vec<(u32, Vec<u8>)>,
    they_closed: bool,
    told: u32,
    /// The longest segment that the other side takes
    takes: usize,
    timer: Option<u64>,
    wait: u64,
    answer: bool,
    over_at: Option<u64>,
    /// After a wait: one segment, and no more until something new is confirmed
    slow: bool,
    /// When the other side said something
    heard: u64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Listens,
    Asked,
    WasAsked,
    Open,
    Over,
}
#[derive(Default)]
struct Waits {
    packets: VecDeque<Vec<u8>>,
    /// The next question
    again: u64,
    /// When it gives up what is not of a connection
    until: Option<u64>,
    /// The program asks for the station itself: see `reaches`
    held: bool,
}
struct UdpPort {
    local: u16,
    came: VecDeque<(At, Vec<u8>)>,
}
pub struct Small {
    me: Station,
    prefix: u8,
    gateway: Option<Ip>,
    luck: u64,
    wrong: Wrong,
    known: BTreeMap<Ip, (Mac, u64)>,
    waits: BTreeMap<Ip, Waits>,
    asked_at: Option<u64>,
    udp: Vec<UdpPort>,
    late: Vec<(usize, At, Vec<u8>)>,
    tcp: Vec<Tcp>,
    port: u16,
    now: u64,
    out: Vec<Vec<u8>>,
    drops: Drops,
}

/// A right one.
pub fn small(settings: &IpSettings, luck: u64) -> Result<Box<dyn Block>, String> {
    small_with(Wrong::Nothing, settings, luck)
}
pub fn small_with(wrong: Wrong, settings: &IpSettings, luck: u64) -> Result<Box<dyn Block>, String> {
    Ok(Box::new(Small::new(wrong, settings, luck)?))
}

fn number(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0, |sum, byte| sum << 8 | u32::from(*byte))
}
/// How far `a` is behind `b`. Less than 0: it is before it. The numbers go round at 2^32.
fn behind(a: u32, b: u32) -> i32 {
    a.wrapping_sub(b) as i32
}
/// A TCP segment with its sum. An opening says that its sender takes 1,460 bytes in one segment.
pub fn segment(from: At, to: At, flags: u8, seq: u32, ack: u32, window: u16, data: &[u8]) -> Vec<u8> {
    let options = if flags & SYN == 0 { &[][..] } else { &[2, 4, 0x05, 0xB4] };
    segment_with(from, to, flags, seq, ack, window, options, data)
}
#[allow(clippy::too_many_arguments, reason = "the fields of a segment")]
pub fn segment_with(from: At, to: At, flags: u8, seq: u32, ack: u32, window: u16, options: &[u8], data: &[u8]) -> Vec<u8> {
    let numbers = [&from.1.to_be_bytes()[..], &to.1.to_be_bytes(), &seq.to_be_bytes(), &ack.to_be_bytes()].concat();
    let mut all = [&numbers[..], &[(5 + options.len() as u8 / 4) << 4, flags], &window.to_be_bytes(), &[0; 4], options, data].concat();
    let sum = checksum(&[&from.0, &to.0, &[0, TCP], &(all.len() as u16).to_be_bytes(), &all]);
    all[16..18].copy_from_slice(&sum.to_be_bytes());
    ip(TCP, from.0, to.0, 64, &all)
}

/// The longest segment that an opening allows: 536 bytes if it says nothing (RFC 9293, 3.7.1).
fn takes(mut options: &[u8]) -> usize {
    while let [kind, rest @ ..] = options {
        match (kind, rest) {
            (0, _) => break,
            (1, _) => options = rest,
            (2, [4, high, low, ..]) => return usize::from(u16::from_be_bytes([*high, *low])).max(1),
            (_, [length, ..]) if *length >= 2 && usize::from(*length) <= options.len() => options = &options[usize::from(*length)..],
            _ => break,
        }
    }
    536
}

impl Small {
    pub fn new(wrong: Wrong, settings: &IpSettings, luck: u64) -> Result<Small, String> {
        let (address, prefix) = match settings.address {
            Some(both) => both,
            None if wrong == Wrong::NoAddressIsFine => ([0; 4], 0),
            None => return Err("the port has no address".into()),
        };
        Ok(Small {
            me: (address, settings.mac),
            prefix,
            gateway: settings.gateway,
            luck,
            wrong,
            known: BTreeMap::new(),
            waits: BTreeMap::new(),
            asked_at: None,
            udp: vec![],
            late: vec![],
            tcp: vec![],
            port: 50_000 + (luck % 10_000) as u16,
            now: 0,
            out: vec![],
            drops: Drops::default(),
        })
    }

    fn near(&self, ip: Ip) -> bool {
        self.prefix == 0 || (number(&ip) ^ number(&self.me.0)) >> (32 - self.prefix) == 0
    }
    /// Sends a packet, or lets it wait for the address of the next station.
    fn send(&mut self, packet: Vec<u8>) {
        let to: Ip = packet[16..20].try_into().unwrap();
        let hop = self.hop(to);
        match self.known.get(&hop) {
            Some((mac, until)) if *until > self.now => self.out.push(frame(*mac, self.me.1, 0x0800, &packet)),
            _ => {
                let waits = self.waits.entry(hop).or_default();
                if waits.packets.len() < 3 || self.wrong == Wrong::ManyWait {
                    waits.packets.push_back(packet);
                } else if packet[9] == UDP && self.wrong != Wrong::SilentAboutTheAbsent {
                    self.drops.no_neighbour += 1;
                }
            }
        }
    }
    /// Gives up what waited for 3 s. A connection that still has something to send goes on asking.
    fn give_up(&mut self) {
        if self.wrong == Wrong::WaitsForEver {
            return;
        }
        let wants = |tcp: &Tcp| tcp.state != Phase::Over && (tcp.una != tcp.most || !tcp.data.is_empty());
        let hops: Vec<Ip> = self.tcp.iter().filter(|tcp| wants(tcp) || self.wrong == Wrong::AsksForTheClosed).filter_map(|tcp| tcp.peer).map(|(to, _)| self.hop(to)).collect();
        let (now, wrong, drops) = (self.now, self.wrong, &mut self.drops);
        self.waits.retain(|hop, waits| {
            let tcp = hops.contains(hop);
            // It began to wait in this turn: the program sends before it says what time it is
            if waits.packets.iter().any(|packet| packet[9] != TCP) {
                waits.until.get_or_insert(now + 3 * S);
            }
            if waits.until.is_some_and(|at| at <= now) {
                waits.until = None;
                let lost = waits.packets.iter().filter(|packet| packet[9] == UDP).count() as u64;
                drops.no_neighbour += if matches!(wrong, Wrong::SilentAboutTheAbsent | Wrong::CountsOnlyTheFourth) { 0 } else { lost };
                waits.packets.retain(|packet| packet[9] == TCP);
                if wrong == Wrong::GivesUpTcp {
                    return waits.held;
                }
            }
            if !tcp {
                waits.packets.retain(|packet| packet[9] != TCP);
            }
            tcp || waits.held || waits.until.is_some()
        });
    }
    /// Who gets a packet for this address: its station, or the gateway.
    fn hop(&self, to: Ip) -> Ip {
        self.gateway.filter(|_| !self.near(to) && self.wrong != Wrong::AsksForFarAddresses).unwrap_or(to)
    }
    fn learn(&mut self, (ip, mac): Station) {
        if !self.near(ip) || ip == [0; 4] {
            return;
        }
        self.known.insert(ip, (mac, self.now + KNOWN_FOR));
        for packet in self.waits.remove(&ip).into_iter().flat_map(|waits| waits.packets) {
            self.out.push(frame(mac, self.me.1, 0x0800, &packet));
        }
    }
    fn bad_sum(&mut self) {
        if self.wrong != Wrong::CountsNoSums {
            self.drops.bad_checksum += 1;
        }
    }
    fn packet(&mut self, whole: &[u8]) {
        let packet = &whole[14..];
        if self.wrong == Wrong::TrustsTheLength {
            let _ = packet_in(whole);
        }
        if packet.len() < 20 || packet[0] >> 4 != 4 {
            return;
        }
        let (head, length) = (usize::from(packet[0] & 15) * 4, number(&packet[2..4]) as usize);
        if head < 20 || length < head || length > packet.len() {
            return;
        }
        let packet = if self.wrong == Wrong::ReadsWhatFillsUp { packet } else { &packet[..length] };
        if checksum(&[&packet[..head]]) != 0 && self.wrong != Wrong::NoLookAtTheHeader {
            return self.bad_sum();
        }
        let (from, to): (Ip, Ip) = (packet[12..16].try_into().unwrap(), packet[16..20].try_into().unwrap());
        let everybody = to == EVERYBODY[..4];
        if to != self.me.0 && !everybody {
            if self.wrong != Wrong::DoesNotCountOthers {
                self.drops.not_ours += 1;
            }
            return;
        }
        if number(&packet[6..8]) & 0x3FFF != 0 && self.wrong != Wrong::TakesPieces {
            if self.wrong != Wrong::CountsNoPieces {
                self.drops.fragments += 1;
            }
            return;
        }
        if (from == [0; 4] && self.wrong != Wrong::OpensForZero) || from == EVERYBODY[..4] {
            return;
        }
        if self.near(from) && self.known.contains_key(&from) {
            self.known.insert(from, (whole[6..12].try_into().unwrap(), self.now + KNOWN_FOR));
        }
        let body = &packet[head..];
        let sum = || checksum(&[&from, &to, &[0, packet[9]], &(body.len() as u16).to_be_bytes(), body]);
        match packet[9] {
            ICMP if body.len() >= 8 && body[0] == 8 && !everybody && self.wrong != Wrong::NoPing => {
                if checksum(&[body]) != 0 && self.wrong != Wrong::NoLookAtPings {
                    return self.bad_sum();
                }
                let mut answer = body.to_vec();
                if self.wrong == Wrong::PingWithoutData {
                    answer.truncate(8);
                }
                answer[0] = 0;
                answer[2..4].fill(0);
                let sum = checksum(&[&answer]);
                answer[2..4].copy_from_slice(&sum.to_be_bytes());
                self.send(ip(ICMP, self.me.0, from, 64, &answer));
            }
            UDP if body.len() >= 8 && number(&body[4..6]) as usize <= body.len() && number(&body[4..6]) >= 8 => {
                let none = body[6..8] == [0, 0];
                if (none && self.wrong == Wrong::UdpNeedsASum) || (!none && sum() != 0 && self.wrong != Wrong::NoLookAtUdp) {
                    return self.bad_sum();
                }
                let (from, port) = ((from, number(&body[..2]) as u16), number(&body[2..4]) as u16);
                let data = body[8..number(&body[4..6]) as usize].to_vec();
                match self.udp.iter().position(|udp| udp.local == port) {
                    Some(id) if self.wrong == Wrong::OneTurnLate => self.late.push((id, from, data)),
                    Some(id) => self.udp[id].came.push_back((from, data)),
                    None if (everybody && self.wrong != Wrong::AnswersEverybody) || self.wrong == Wrong::SilentAtClosedUdp => {}
                    None => {
                        let first = if self.wrong == Wrong::EmptyUnreachable { &[][..] } else { &packet[..head + 8] };
                        let mut answer = [&[3, 3, 0, 0, 0, 0, 0, 0], first].concat();
                        let sum = checksum(&[&answer]);
                        answer[2..4].copy_from_slice(&sum.to_be_bytes());
                        self.send(ip(ICMP, self.me.0, from.0, 64, &answer));
                    }
                }
            }
            TCP if body.len() >= 20 && !everybody => {
                if sum() != 0 && self.wrong != Wrong::NoLookAtTcp {
                    return self.bad_sum();
                }
                let start = usize::from(body[12] >> 4) * 4;
                if start < 20 || start > body.len() {
                    return;
                }
                let from = (from, number(&body[..2]) as u16);
                let port = number(&body[2..4]) as u16;
                self.segment(from, port, body[13], number(&body[4..8]), number(&body[8..12]), number(&body[14..16]), takes(&body[20..start]), &body[start..]);
            }
            _ => {}
        }
    }
    #[allow(clippy::too_many_arguments, reason = "the fields of a segment")]
    fn segment(&mut self, from: At, port: u16, flags: u8, seq: u32, ack: u32, window: u32, takes: usize, data: &[u8]) {
        let wrong = self.wrong;
        let (syn, fin, rst, confirms) = (flags & SYN != 0, flags & FIN != 0, flags & RST != 0, flags & ACK != 0);
        let length = data.len() as u32 + u32::from(syn) + u32::from(fin);
        let open = self.tcp.iter().position(|t| t.local == port && t.peer == Some(from) && t.state != Phase::Over && !(syn && t.over_at.is_some()));
        let Some(id) = open.or_else(|| self.tcp.iter().position(|t| t.local == port && t.state == Phase::Listens && syn && !confirms && !rst)) else {
            if (!rst || wrong == Wrong::ResetsAReset) && wrong != Wrong::SilentAtClosedTcp {
                let (flags, number, confirmed) = if confirms { (RST, ack, 0) } else { (RST | ACK, 0, seq.wrapping_add(length)) };
                let confirmed = if wrong == Wrong::ResetWithoutNumber { 0 } else { confirmed };
                self.send(segment((self.me.0, port), from, flags, number, confirmed, 0, &[]));
            }
            return;
        };
        let first = self.first_number(id);
        let now = self.now;
        let tcp = &mut self.tcp[id];
        if wrong != Wrong::HearsOnlyData || !data.is_empty() {
            tcp.heard = now;
        }
        if syn && matches!(tcp.state, Phase::Listens | Phase::Asked) {
            tcp.takes = if wrong == Wrong::LargeForAll { MOST } else { takes.min(MOST) };
        }
        match tcp.state {
            Phase::Listens => {
                (tcp.peer, tcp.state, tcp.expects, tcp.window) = (Some(from), Phase::WasAsked, seq.wrapping_add(1), window);
                (tcp.una, tcp.next, tcp.most) = (first, first, first);
                return;
            }
            Phase::Asked => {
                if confirms && ack != tcp.most {
                    if !rst {
                        let packet = segment((self.me.0, port), from, RST, ack, 0, 0, &[]);
                        self.send(packet);
                    }
                    return;
                }
                if rst && confirms {
                    tcp.state = Phase::Over;
                } else if syn && confirms {
                    (tcp.state, tcp.expects, tcp.window, tcp.una, tcp.next) = (Phase::Open, seq.wrapping_add(1), window, ack, ack);
                    (tcp.timer, tcp.wait, tcp.answer) = (None, S, true);
                }
                return;
            }
            _ => {}
        }
        // "There are four cases for the acceptability test for an incoming segment", RFC 9293, 3.10.7.4
        let room = tcp.told;
        let inside = |at: u32| behind(at, tcp.expects) >= 0 && (behind(at, tcp.expects) as u32) < room;
        let fits = match (length, room) {
            (0, 0) => seq == tcp.expects,
            (0, _) => inside(seq),
            (_, 0) => false,
            _ => inside(seq) || inside(seq.wrapping_add(length - 1)),
        };
        let past = wrong == Wrong::EndOfNumbers && seq.wrapping_add(length) < tcp.expects;
        if !fits || past {
            // A full receiver still takes what the segment confirms
            if !rst {
                tcp.answer = true;
            }
            if wrong == Wrong::AddsItTwice && behind(seq, tcp.expects) < 0 {
                tcp.got.extend(data);
            }
            if !(room == 0 && seq == tcp.expects && confirms && !rst) {
                return;
            }
        }
        if rst {
            tcp.state = Phase::Over;
            return;
        }
        if syn {
            tcp.answer = true;
            return;
        }
        if !confirms {
            return;
        }
        let new = behind(ack, tcp.una);
        if new > 0 && behind(ack, tcp.most) <= 0 {
            let opening = u32::from(tcp.state == Phase::WasAsked);
            tcp.state = Phase::Open;
            let bytes = (new as u32 - opening).min(tcp.data.len() as u32);
            tcp.data.drain(..bytes as usize);
            tcp.una = ack;
            tcp.end_heard |= tcp.end.is_some_and(|end| behind(ack, end) > 0);
            if behind(tcp.next, ack) < 0 {
                tcp.next = ack;
            }
            tcp.wait = S;
            tcp.slow = false;
            tcp.timer = (tcp.una != tcp.most).then_some(now + S);
        } else if window == 0 && wrong == Wrong::SleepsAtWindowZero {
            tcp.timer = None;
            tcp.wait = u64::MAX;
        }
        if new >= 0 {
            tcp.slow &= tcp.window > 0 || window == 0;
            tcp.window = window;
            if window > 0 && wrong == Wrong::SleepsAtWindowZero {
                tcp.wait = tcp.wait.min(60 * S);
            }
        }
        if !fits {
            return;
        }
        // The data, and the end behind it
        if data.is_empty() && !fin {
            return;
        }
        tcp.answer = true;
        let mut piece = data.to_vec();
        if fin {
            tcp.early.push((seq.wrapping_add(data.len() as u32), vec![]));
        }
        piece.truncate((behind(tcp.expects, seq) as i64 + i64::from(room)).max(0) as usize);
        if !piece.is_empty() {
            tcp.early.push((seq, piece));
        }
        if wrong == Wrong::AddsWhatComesEarly && behind(seq, tcp.expects) > 0 && !data.is_empty() {
            tcp.got.extend(data);
            tcp.expects = seq.wrapping_add(data.len() as u32);
        }
        while let Some(k) = tcp.early.iter().position(|(at, _)| behind(*at, tcp.expects) <= 0) {
            let (at, piece) = tcp.early.swap_remove(k);
            let old = behind(tcp.expects, at) as usize;
            if piece.is_empty() && old == 0 && !tcp.they_closed {
                tcp.they_closed = true;
                tcp.expects = tcp.expects.wrapping_add(1);
            } else if old < piece.len() {
                tcp.got.extend(&piece[old..]);
                tcp.expects = tcp.expects.wrapping_add((piece.len() - old) as u32);
            }
        }
    }
    /// The other side has closed, whether or not everything was read.
    pub fn they_closed(&self, id: usize) -> bool {
        self.tcp[id].they_closed
    }
    fn first_number(&self, id: usize) -> u32 {
        if self.wrong == Wrong::FirstNumberIsFixed {
            return 1_000;
        }
        (self.luck.wrapping_add(id as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 29) as u32
    }
    /// What a connection sends now.
    fn push(&mut self, id: usize) {
        let (me, now, wrong) = (self.me.0, self.now, self.wrong);
        let tcp = &mut self.tcp[id];
        let Some(peer) = tcp.peer.filter(|_| !matches!(tcp.state, Phase::Listens | Phase::Over)) else { return };
        let mine = (me, tcp.local);
        let mut out = vec![];
        let room = (ROOM - tcp.got.len().min(ROOM)) as u32;
        let due = tcp.timer.is_some_and(|at| at <= now);
        if due {
            tcp.timer = None;
            tcp.next = tcp.una;
            tcp.slow = true;
            if wrong != Wrong::NoDoubling {
                tcp.wait = (tcp.wait * 2).min(60 * S);
            }
        }
        if matches!(tcp.state, Phase::Asked | Phase::WasAsked) {
            if tcp.next == tcp.una {
                let flags = if tcp.state == Phase::Asked { SYN } else { SYN | ACK };
                out.push(segment(mine, peer, flags, tcp.una, if tcp.state == Phase::Asked { 0 } else { tcp.expects }, room as u16, &[]));
                tcp.next = tcp.una.wrapping_add(1);
                tcp.most = tcp.next;
                tcp.told = room;
                tcp.timer = Some(now + tcp.wait);
            }
            tcp.answer = false;
        } else {
            let once = due;
            loop {
                let sent = tcp.next.wrapping_sub(tcp.una) as usize;
                let left = tcp.data.len().saturating_sub(sent);
                // After a wait one byte goes out also without room: so it asks whether there is room again
                let window = if wrong == Wrong::IgnoresTheWindow { 1 << 20 } else { tcp.window as usize };
                let window = window.max(usize::from(once && wrong != Wrong::NeverAsksForRoom));
                let now_sent = left.min(window.saturating_sub(sent)).min(tcp.takes);
                let end = tcp.closing && !tcp.end_heard && sent + now_sent == tcp.data.len();
                if (now_sent == 0 && !end) || (tcp.slow && !once) {
                    break;
                }
                let data: Vec<u8> = tcp.data.iter().skip(sent).take(now_sent).copied().collect();
                out.push(segment(mine, peer, ACK | if end { FIN } else { 0 }, tcp.next, tcp.expects, room as u16, &data));
                tcp.next = tcp.next.wrapping_add((now_sent + usize::from(end)) as u32);
                if behind(tcp.next, tcp.most) > 0 {
                    tcp.most = tcp.next;
                }
                (tcp.answer, tcp.told) = (false, room);
                if tcp.timer.is_none() && tcp.wait < u64::MAX {
                    tcp.timer = Some(now + tcp.wait);
                }
                if end {
                    tcp.end = Some(tcp.next.wrapping_sub(1));
                }
                if end || once {
                    break;
                }
            }
            // Data waits, and nothing is on its way: ask for room later
            if tcp.timer.is_none() && tcp.una == tcp.most && !tcp.data.is_empty() && !matches!(wrong, Wrong::NeverAsksForRoom | Wrong::SleepsAtWindowZero) {
                tcp.timer = Some(now + tcp.wait);
            }
            // Tell that there is room again
            if (tcp.told as usize) < MOST && room as usize >= MOST && !tcp.they_closed && wrong != Wrong::SilentAboutRoom {
                tcp.answer = true;
            }
            if tcp.answer {
                let seq = if wrong == Wrong::OldNumbers { tcp.next } else { tcp.most };
                out.push(segment(mine, peer, ACK, seq, tcp.expects, room as u16, &[]));
                (tcp.answer, tcp.told) = (false, room);
            }
            if wrong == Wrong::NeverAgain {
                tcp.timer = None;
            }
        }
        for packet in out {
            self.send(packet);
        }
    }
}

impl Block for Small {
    fn udp(&mut self, local: u16) -> Result<usize, String> {
        self.udp.push(UdpPort { local, came: VecDeque::new() });
        Ok(self.udp.len() - 1)
    }
    fn tcp_listen(&mut self, local: u16) -> Result<usize, String> {
        self.tcp.push(Tcp {
            local,
            peer: None,
            state: Phase::Listens,
            una: 0,
            next: 0,
            most: 0,
            window: 0,
            data: VecDeque::new(),
            closing: false,
            end: None,
            end_heard: false,
            heard: 0,
            slow: false,
            expects: 0,
            got: VecDeque::new(),
            early: vec![],
            they_closed: false,
            told: ROOM as u32,
            takes: 536,
            timer: None,
            wait: S,
            answer: false,
            over_at: None,
        });
        Ok(self.tcp.len() - 1)
    }
    fn tcp_connect(&mut self, to: At) -> Result<usize, String> {
        self.port = if self.port == 65_535 { 50_000 } else { self.port + 1 };
        let id = self.tcp_listen(self.port)?;
        let first = self.first_number(id);
        let tcp = &mut self.tcp[id];
        (tcp.peer, tcp.state, tcp.una, tcp.next, tcp.most) = (Some(to), Phase::Asked, first, first, first);
        Ok(id)
    }
    fn frame(&mut self, now: u64, whole: &[u8]) {
        self.now = now;
        if whole.len() < 14 || (whole[..6] != self.me.1 && whole[..6] != EVERYBODY && self.wrong != Wrong::TakesFramesOfOthers) {
            return;
        }
        match whole[12..14] {
            [8, 6] if whole.len() >= 42 && whole[14..21] == [0, 1, 8, 0, 6, 4, 0] => {
                let Some((question, from, to)) = read_arp(whole) else { return };
                if to.0 == self.me.0 || self.wrong == Wrong::AnswersForAll {
                    if !question || self.wrong != Wrong::DoesNotLearn {
                        self.learn(from);
                    }
                    if question {
                        self.out.push(arp(false, (to.0, self.me.1), from));
                    }
                }
            }
            [8, 0] => {
                self.packet(whole);
                for tcp in self.tcp.iter_mut().filter(|tcp| tcp.end_heard && tcp.they_closed) {
                    tcp.over_at.get_or_insert(now);
                }
            }
            _ => {}
        }
    }
    fn udp_send(&mut self, id: usize, to: At, data: &[u8]) {
        let data = if data.len() <= 1_472 {
            data
        } else if self.wrong == Wrong::CutsLongOnes {
            &data[..1_472]
        } else {
            self.drops.too_long += 1;
            return;
        };
        let mut packet = super::udp((self.me.0, self.udp[id].local), to, 64, data);
        if self.wrong == Wrong::SendsNoSum {
            packet[26..28].fill(0);
        }
        self.send(packet);
    }
    fn udp_receive(&mut self, id: usize) -> Option<(At, Vec<u8>)> {
        self.udp[id].came.pop_front()
    }
    fn tcp_write(&mut self, id: usize, data: &[u8]) -> usize {
        let tcp = &mut self.tcp[id];
        if tcp.closing || tcp.state == Phase::Over {
            return 0;
        }
        let taken = data.len().min(2 * ROOM - tcp.data.len());
        tcp.data.extend(&data[..taken]);
        taken
    }
    fn tcp_read(&mut self, id: usize, most: usize) -> Vec<u8> {
        let tcp = &mut self.tcp[id];
        let most = most.min(tcp.got.len());
        tcp.got.drain(..most).collect()
    }
    fn tcp_state(&self, id: usize) -> State {
        let tcp = &self.tcp[id];
        match tcp.state {
            Phase::Listens | Phase::Asked | Phase::WasAsked => State::Waits,
            _ if !tcp.got.is_empty() => State::Open,
            Phase::Over => State::Over,
            Phase::Open if tcp.over_at.is_some() => State::Over,
            Phase::Open if tcp.they_closed => State::TheyClosed,
            Phase::Open => State::Open,
        }
    }
    fn close(&mut self, id: usize) {
        let tcp = &mut self.tcp[id];
        if matches!(tcp.state, Phase::Listens | Phase::Asked) {
            tcp.state = Phase::Over;
        }
        if self.wrong == Wrong::CloseThrowsAway {
            tcp.data.truncate(tcp.next.wrapping_sub(tcp.una) as usize);
        }
        tcp.closing = true;
    }
    fn ask(&mut self, id: usize) {
        let tcp = &self.tcp[id];
        let packet = segment(
            (self.me.0, tcp.local),
            tcp.peer.unwrap(),
            ACK,
            if self.wrong == Wrong::AsksWithANewNumber { tcp.most } else { tcp.una.wrapping_sub(1) },
            tcp.expects,
            tcp.told as u16,
            &[],
        );
        self.send(packet);
    }
    fn end(&mut self, id: usize) {
        if self.wrong == Wrong::EndsLikeAClose {
            return self.close(id);
        }
        let tcp = &mut self.tcp[id];
        let waits = matches!(tcp.state, Phase::Listens | Phase::Asked | Phase::Over);
        tcp.state = Phase::Over;
        let packet = tcp.peer.map(|peer| segment((self.me.0, tcp.local), peer, RST | ACK, tcp.most, tcp.expects, 0, &[]));
        if let Some(packet) = packet.filter(|_| !waits && self.wrong != Wrong::EndsInSilence) {
            self.send(packet);
        }
    }
    fn unconfirmed(&self, id: usize) -> usize {
        let tcp = &self.tcp[id];
        tcp.data.len() - if self.wrong == Wrong::CountsOnlyUnsent { tcp.next.wrapping_sub(tcp.una) as usize } else { 0 }
    }
    fn heard(&self, id: usize) -> u64 {
        self.tcp[id].heard
    }
    fn reaches(&mut self, to: Ip) -> bool {
        let hop = self.hop(to);
        let known = self.known.get(&hop).is_some_and(|(_, until)| *until > self.now);
        if !known {
            self.waits.entry(hop).or_default().held = self.wrong != Wrong::AsksOnlyOnce;
        }
        known || self.wrong == Wrong::ReachesEverybody
    }
    fn turn(&mut self, now: u64) -> (Vec<Vec<u8>>, Option<u64>) {
        self.now = now;
        for id in 0..self.tcp.len() {
            self.push(id);
            if self.wrong == Wrong::LosesUnread && self.tcp[id].over_at.is_some_and(|at| now >= at + 10 * S) {
                self.tcp[id].got.clear();
            }
        }
        for (id, from, data) in std::mem::take(&mut self.late) {
            self.udp[id].came.push_back((from, data));
        }
        self.give_up();
        let (me, wrong) = (self.me, self.wrong);
        let between = if wrong == Wrong::Impatient { S / 1_000 } else { S };
        let mut wake: Option<u64> = None;
        for (ip, waits) in &mut self.waits {
            if wrong == Wrong::OneQuestionForAll {
                // One question a second for the whole port, and the first address takes it
                if self.asked_at.is_none_or(|at| at + S <= now) {
                    self.asked_at = Some(now);
                    self.out.push(arp(true, me, (*ip, [0; 6])));
                }
                wake = self.asked_at.map(|at| at + S);
                break;
            }
            if waits.again <= now {
                self.out.push(arp(true, me, (*ip, [0; 6])));
                waits.again = now + between;
            }
            wake = wake.into_iter().chain([waits.again]).chain(waits.until).min();
        }
        let unread = self.tcp.iter().filter_map(|t| t.over_at).map(|at| at + 10 * S).filter(|at| *at > now && wrong == Wrong::LosesUnread);
        let timers = self.tcp.iter().filter(|t| t.state != Phase::Over).filter_map(|t| t.timer);
        let wake = wake.into_iter().chain(timers).chain(unread).min();
        (std::mem::take(&mut self.out), if wrong == Wrong::WakesInThePast { wake.map(|_| now) } else { wake })
    }
    fn dropped(&self) -> Drops {
        self.drops
    }
}
