//! Rule tests of the network block: one Ethernet port with an address, UDP and TCP, for the parts that are models.
//!
//! The crate for it does not exist yet, so its interface stands in `m4_tools/small.rs`, as the design gives it; `real` joins the two.
//!
//! - **What of IP:** ARP, IPv4, one gateway, answers to `ping`, UDP, TCP. Pieces of packets are dropped and counted, and so are packets with a wrong checksum
//!   and packets for another address. More than 1,500 bytes do not go. A closed UDP port is answered with "port unreachable", a closed TCP port with a reset.
//! - **Time:** what arrived can be read before the turn ends. No wake in the past. A partner that is absent costs about one question a second.
//! - **A station that never answers:** three packets wait for it. For UDP the block asks at once, after 1 s and after 2 s, and after 3 s it gives up; every UDP
//!   packet that is lost so is counted in `no_neighbour`. A TCP connection goes on asking once a second as long as it wants to send.
//! - **After a loss** TCP waits 1 s, and then twice as long each time. Every byte arrives once and in order. After a cut of 20 s the data goes on within 12 s, and
//!   after any cut within 33 s, if nothing else is lost [measured: 11.0 s and 32.0 s with the library that is used].
//! - **Four faults of that library** must not show: two sides that both send never lock; "no room" that confirms nothing does not end the sending; an absent
//!   partner does not hide a present one; data that was not read stays after both sides closed.
//!
//! - **For a part that answers for what it keeps,** as the serial bridge: whether a station is there, what is not confirmed, when the other side last said
//!   something, a question whether it is still there, and an end at once.
//!
//! The expected bytes are written from RFC 768, 791, 792, 826, 1122 and 9293.
//!
//! **Not judged, because the rules do not say it:** how long a packet waits that comes while the block already asks for that station; how often a closed port
//! answers; two listeners on one port. The limit of 1,000 wakes of one microsecond in a row cannot be seen through this interface.

mod m4_tools;

use m4_tools::small::*;
use m4_tools::*;
use std::collections::BTreeMap;

type Check = fn(MakeBlock);

/// The real block. It is joined here when its crate exists.
fn real(_: &IpSettings, _: u64) -> Result<Box<dyn Block>, String> {
    unimplemented!("waits for the network block of milestone 4")
}

const ME: Station = ([192, 168, 7, 5], [2, 0, 0, 0, 7, 5]);
const PEER: Station = ([192, 168, 7, 10], [2, 0, 0, 0, 7, 10]);
const ROUTER: Station = ([192, 168, 7, 1], [2, 0, 0, 0, 7, 1]);
const ABSENT: Ip = [192, 168, 7, 99];
const FAR: Ip = [198, 51, 100, 2];
const THEM: At = (PEER.0, 5000);
const US_UDP: At = (ME.0, 6000);
const US_TCP: At = (ME.0, 7000);

fn settings() -> IpSettings {
    IpSettings { mac: ME.1, address: Some((ME.0, 24)), gateway: Some(ROUTER.0) }
}

// ---- One block, and the other side by hand -----------------------------------------------------------------------------------------------------------------

/// What a TCP segment says.
#[derive(Clone, Debug, PartialEq)]
struct Segment {
    from: At,
    to: At,
    flags: u8,
    seq: u32,
    ack: u32,
    window: u16,
    data: Vec<u8>,
}
fn long(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes.try_into().unwrap())
}
fn short(bytes: &[u8]) -> u16 {
    u16::from_be_bytes(bytes.try_into().unwrap())
}
/// The TCP segment in a frame.
fn read(frame: &[u8]) -> Option<Segment> {
    let packet = packet_in(frame).filter(|packet| packet[9] == TCP)?;
    let (from, to) = (packet[12..16].try_into().unwrap(), packet[16..20].try_into().unwrap());
    let body = &packet[20..];
    assert_eq!(checksum(&[&packet[12..20], &[0, TCP], &(body.len() as u16).to_be_bytes(), body]), 0, "a wrong sum of a segment");
    Some(Segment {
        from: (from, short(&body[..2])),
        to: (to, short(&body[2..4])),
        flags: body[13] & 0x3F & !8,
        seq: long(&body[4..8]),
        ack: long(&body[8..12]),
        window: short(&body[14..16]),
        data: body[usize::from(body[12] >> 4) * 4..].to_vec(),
    })
}
/// What the other side answers to a segment, 10 us later.
type Answers = Box<dyn FnMut(u64, &Segment) -> Vec<Vec<u8>>>;

struct Rig {
    block: Box<dyn Block>,
    wake: Option<u64>,
    coming: BTreeMap<u64, Vec<Vec<u8>>>,
    there: Vec<Station>,
    answers: Option<Answers>,
    sent: Vec<(u64, Vec<u8>)>,
    turns: usize,
}
impl Rig {
    /// A block that knows the peer already, because that one has asked for it.
    fn new(make: MakeBlock) -> Rig {
        let mut rig = Rig::cold(make, 1);
        rig.give(0, arp(true, PEER, (ME.0, [0; 6])));
        rig.sent.clear();
        rig
    }
    fn cold(make: MakeBlock, luck: u64) -> Rig {
        let block = make(&settings(), luck).unwrap_or_else(|why| panic!("it is refused: {why}"));
        Rig { block, wake: None, coming: BTreeMap::new(), there: vec![PEER, ROUTER], answers: None, sent: vec![], turns: 0 }
    }
    /// The end of each turn.
    fn turn(&mut self, now: u64) {
        let (frames, wake) = self.block.turn(now);
        self.turns += 1;
        assert!(wake.is_none_or(|wake| wake > now), "it wants to be woken at {wake:?}, and it is {now}");
        self.wake = wake;
        for frame in frames {
            assert_eq!(frame[6..12], ME.1, "a frame from another station");
            if let Some((true, from, to)) = read_arp(&frame)
                && let Some(host) = self.there.iter().find(|(ip, _)| *ip == to.0)
            {
                self.coming.entry(now + 10 * US).or_default().push(arp(false, *host, from));
            }
            if let Some(packet) = packet_in(&frame) {
                assert!(packet[0] == 0x45 && checksum(&[&packet[..20]]) == 0 && packet.len() <= 1_500, "a wrong packet: {packet:02X?}");
                if let (Some(answers), Some(segment)) = (&mut self.answers, read(&frame)) {
                    self.coming.entry(now + 10 * US).or_default().extend(answers(now, &segment));
                }
            }
            self.sent.push((now, frame));
        }
    }
    /// Everything up to this moment, and what belongs to it.
    fn until(&mut self, end: u64) {
        for turns in 0.. {
            assert!(turns < 1_000_000, "it does not come to rest");
            let Some(now) = self.coming.keys().next().copied().into_iter().chain(self.wake).min().filter(|now| *now <= end) else { break };
            for frame in self.coming.remove(&now).unwrap_or_default() {
                self.block.frame(now, &frame);
            }
            self.turn(now);
        }
    }
    fn give(&mut self, at: u64, frame: Vec<u8>) {
        self.coming.entry(at).or_default().push(frame);
        self.until(at);
    }
    /// A packet from the peer.
    fn packet(&mut self, at: u64, packet: &[u8]) {
        self.give(at, frame(ME.1, PEER.1, 0x0800, packet));
    }
    /// The program does something.
    fn program<T>(&mut self, at: u64, does: impl FnOnce(&mut dyn Block) -> T) -> T {
        self.until(at);
        let said = does(&mut *self.block);
        self.turn(at);
        said
    }
    fn packets(&self) -> Vec<(u64, Mac, Vec<u8>)> {
        self.sent.iter().filter_map(|(at, frame)| packet_in(frame).map(|packet| (*at, frame[..6].try_into().unwrap(), packet.to_vec()))).collect()
    }
    fn questions(&self) -> Vec<(u64, Ip)> {
        self.sent.iter().filter_map(|(at, frame)| read_arp(frame).filter(|(question, ..)| *question).map(|(_, _, to)| (*at, to.0))).collect()
    }
    /// The TCP segments since the last look.
    fn segments(&mut self) -> Vec<(u64, Segment)> {
        std::mem::take(&mut self.sent).into_iter().filter_map(|(at, frame)| read(&frame).map(|segment| (at, segment))).collect()
    }
    /// The peer opens a connection to our port 7000. `first`: its first number. Gives the connection and our first number.
    fn opened(&mut self, at: u64, first: u32, window: u16) -> (usize, u32) {
        let id = self.program(at, |block| block.tcp_listen(US_TCP.1)).unwrap();
        self.packet(at, &segment(THEM, US_TCP, SYN, first, 0, window, &[]));
        self.until(at + MS);
        let said = self.segments();
        let [(_, answer)] = &said[..] else { panic!("one answer to an opening, not {said:?}") };
        assert_eq!((answer.from, answer.to, answer.flags, answer.ack), (US_TCP, THEM, SYN | ACK, first.wrapping_add(1)));
        assert_eq!(self.block.tcp_state(id), State::Waits);
        self.packet(at + 2 * MS, &segment(THEM, US_TCP, ACK, first.wrapping_add(1), answer.seq.wrapping_add(1), window, &[]));
        assert_eq!((self.block.tcp_state(id), self.segments()), (State::Open, vec![]));
        (id, answer.seq)
    }
}
/// A peer that takes what comes in order, and confirms it. `room`: what it says about its window at a moment.
/// `taken` gets what arrived.
fn taker(ours: u32, theirs: u32, taken: std::rc::Rc<std::cell::RefCell<Vec<u8>>>, mut room: impl FnMut(u64) -> u16 + 'static) -> Answers {
    Box::new(move |now, said| {
        let mut taken = taken.borrow_mut();
        let window = room(now);
        let next = ours.wrapping_add(1).wrapping_add(taken.len() as u32);
        let old = next.wrapping_sub(said.seq) as usize;
        if said.data.is_empty() && said.seq == next {
            return vec![];
        }
        if old < said.data.len() {
            let new = &said.data[old..];
            taken.extend(&new[..new.len().min(usize::from(window))]);
        }
        let confirmed = ours.wrapping_add(1).wrapping_add(taken.len() as u32);
        vec![frame(ME.1, PEER.1, 0x0800, &segment(THEM, US_TCP, ACK, theirs, confirmed, window, &[]))]
    })
}
/// Bytes that do not repeat soon.
fn bytes(length: usize, luck: u64) -> Vec<u8> {
    let mut dice = Dice(luck);
    (0..length).map(|_| dice.below(256) as u8).collect()
}
/// A row of numbers that looks like luck and is always the same (SplitMix64).
struct Dice(u64);
impl Dice {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut x = self.0;
        x = (x ^ x >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ x >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        (x ^ x >> 31) % limit
    }
}

// ---- ARP, UDP, ping ----------------------------------------------------------------------------------------------------------------------------------------

/// The answer goes to the one who asked, in the same instant. Who asked is known from then on. A question for another address is not ours.
fn who_has_this_address(make: MakeBlock) {
    let mut rig = Rig::cold(make, 1);
    let port = rig.block.udp(US_UDP.1).unwrap();
    rig.give(S, arp(true, PEER, (ABSENT, [0; 6])));
    assert_eq!(rig.sent, []);
    rig.give(2 * S, arp(true, PEER, (ME.0, [0; 6])));
    let (at, answer) = &rig.sent[0];
    assert_eq!((*at, &answer[..42], rig.sent.len()), (2 * S, &arp(false, ME, PEER)[..42], 1));
    rig.program(3 * S, |block| block.udp_send(port, THEM, b"x"));
    assert_eq!((rig.questions().len(), rig.packets().len()), (0, 1));
}

/// One packet, in the same instant, to the station of the peer, with both checksums. Number and time to live are free.
fn a_datagram_goes_out(make: MakeBlock) {
    let mut rig = Rig::new(make);
    rig.program(S, |block| {
        let port = block.udp(US_UDP.1).unwrap();
        block.udp_send(port, THEM, b"ping");
    });
    let said = rig.packets();
    let [(S, mac, packet)] = &said[..] else { panic!("one packet: {said:?}") };
    let good = udp(US_UDP, THEM, 64, b"ping");
    assert_eq!((mac, packet.len(), packet[8] > 0, packet[9], &packet[12..]), (&PEER.1, 32, true, UDP, &good[12..]));
    assert_eq!(rig.questions(), []);
}

/// It can be read at once, before the turn ends, and without what fills the frame up. "An all zero transmitted checksum value means that the transmitter generated
/// no checksum" (RFC 768): such a one is taken too.
fn a_datagram_comes_in(make: MakeBlock) {
    let mut rig = Rig::new(make);
    let port = rig.block.udp(US_UDP.1).unwrap();
    let good = udp(THEM, US_UDP, 64, b"pong");
    let mut without = good.clone();
    without[26..28].fill(0);
    for (k, packet) in [good, without].iter().enumerate() {
        let at = (k as u64 + 1) * S;
        rig.until(at);
        rig.block.frame(at, &frame(ME.1, PEER.1, 0x0800, packet));
        assert_eq!(rig.block.udp_receive(port), Some((THEM, b"pong".to_vec())), "before the turn ends");
        assert_eq!(rig.block.udp_receive(port), None);
        rig.turn(at);
    }
    assert_eq!((rig.sent.len(), rig.block.dropped()), (0, Drops::default()));
}

/// A station that it does not know is asked for first. For an address outside of the own network that is the gateway, and the packet keeps its address.
fn the_first_packet_costs_a_question(make: MakeBlock) {
    for (to, hop) in [(PEER.0, PEER), (FAR, ROUTER)] {
        let mut rig = Rig::cold(make, 1);
        rig.program(S, |block| {
            let port = block.udp(US_UDP.1).unwrap();
            block.udp_send(port, (to, 5000), b"ping");
        });
        rig.until(20 * S);
        assert_eq!(rig.questions(), [(S, hop.0)]);
        assert_eq!(rig.sent[0].1[..42], arp(true, ME, (hop.0, [0; 6]))[..42]);
        let said: Vec<_> = rig.packets().into_iter().map(|(at, mac, packet)| (at, mac, packet[16..20].to_vec())).collect();
        assert_eq!(said, [(S + 10 * US, hop.1, to.to_vec())]);
    }
}

/// Without an address it is refused before the run, with a sentence.
fn no_address(make: MakeBlock) {
    let why = make(&IpSettings { address: None, ..settings() }, 1).err().expect("it is refused");
    assert!(why.contains("address"), "{why}");
}

/// A packet holds 1,500 bytes, so a datagram 1,472. One more is not sent, also not in part, and counted.
fn the_longest_datagram(make: MakeBlock) {
    let mut rig = Rig::new(make);
    let port = rig.block.udp(US_UDP.1).unwrap();
    rig.program(S, |block| block.udp_send(port, THEM, &bytes(1_472, 1)));
    assert_eq!((rig.packets().len(), rig.packets()[0].2.len(), rig.block.dropped().too_long), (1, 1_500, 0));
    rig.program(2 * S, |block| block.udp_send(port, THEM, &bytes(1_473, 1)));
    rig.until(5 * S);
    assert_eq!((rig.packets().len(), rig.block.dropped().too_long), (1, 1));
}

/// One wrong bit in the header, in a UDP packet, in an opening, in a `ping`: nothing is delivered, nothing is answered, and each is counted.
fn wrong_sums(make: MakeBlock) {
    let damaged = |mut packet: Vec<u8>, at: usize| {
        packet[at] ^= 1;
        packet
    };
    let list = [
        damaged(udp(THEM, US_UDP, 64, b"pong"), 10),
        damaged(udp(THEM, US_UDP, 64, b"pong"), 30),
        damaged(segment(THEM, US_TCP, SYN, 1, 0, 1_000, &[]), 34),
        damaged(ping(true, PEER.0, ME.0, 64, 7, 1), 30),
    ];
    for (k, packet) in list.iter().enumerate() {
        let mut rig = Rig::new(make);
        let port = rig.block.udp(US_UDP.1).unwrap();
        rig.block.tcp_listen(US_TCP.1).unwrap();
        rig.packet(S, packet);
        rig.until(5 * S);
        assert_eq!((rig.block.udp_receive(port), rig.sent.len()), (None, 0), "number {k}");
        assert_eq!(rig.block.dropped(), Drops { bad_checksum: 1, ..Drops::default() }, "number {k}");
    }
}

/// A packet for another address that came to our station is counted. A frame for another station, which a switch sent everywhere, is not for us at all.
fn for_somebody_else(make: MakeBlock) {
    let mut rig = Rig::new(make);
    let port = rig.block.udp(US_UDP.1).unwrap();
    rig.packet(S, &udp(THEM, (ABSENT, US_UDP.1), 64, b"x"));
    rig.packet(S, &ping(true, PEER.0, ABSENT, 64, 7, 1));
    assert_eq!(rig.block.dropped(), Drops { not_ours: 2, ..Drops::default() });
    rig.give(2 * S, frame(ROUTER.1, PEER.1, 0x0800, &udp(THEM, US_UDP, 64, b"x")));
    rig.give(2 * S, frame(ROUTER.1, PEER.1, 0x0800, &ping(true, PEER.0, ME.0, 64, 7, 1)));
    rig.until(5 * S);
    assert_eq!((rig.block.udp_receive(port), rig.sent.len()), (None, 0));
}

/// Nobody opened this port: "port unreachable", type 3, code 3, with the header and the first 8 bytes of the packet behind four bytes of zeros (RFC 792; RFC 1122
/// allows more than 8). A packet to everybody is never answered like this (RFC 1122, 3.2.2).
fn a_closed_udp_port(make: MakeBlock) {
    let mut rig = Rig::new(make);
    let asked = udp(THEM, (ME.0, 9), 64, b"is somebody there");
    rig.packet(S, &asked);
    let said = rig.packets();
    let [(S, mac, packet)] = &said[..] else { panic!("one answer: {said:?}") };
    assert_eq!((*mac, packet[9], &packet[12..16], &packet[16..20]), (PEER.1, ICMP, &ME.0[..], &PEER.0[..]));
    let message = &packet[20..];
    assert_eq!((&message[..2], &message[4..8], checksum(&[message])), (&[3, 3][..], &[0; 4][..], 0));
    assert!(message[8..].starts_with(&asked[..28]) && asked.starts_with(&message[8..]), "{message:?}");
    rig.give(2 * S, frame(EVERYBODY, PEER.1, 0x0800, &udp(THEM, ([255; 4], 9), 64, b"is somebody there")));
    rig.until(5 * S);
    assert_eq!(rig.packets().len(), 1);
}

/// The same number, the same count and the same data come back, and a right sum.
fn a_ping(make: MakeBlock) {
    let mut rig = Rig::new(make);
    rig.packet(S, &ping(true, PEER.0, ME.0, 64, 77, 3));
    let said = rig.packets();
    let [(S, mac, packet)] = &said[..] else { panic!("one answer: {said:?}") };
    assert_eq!((*mac, &packet[12..]), (PEER.1, &ping(false, ME.0, PEER.0, 64, 77, 3)[12..]));
}

/// Pieces of a packet are not put together: both are dropped and counted, without an answer. The first piece of 16 bytes of UDP, and the one behind it.
fn pieces_of_packets(make: MakeBlock) {
    let mut rig = Rig::new(make);
    let port = rig.block.udp(US_UDP.1).unwrap();
    let whole = udp(THEM, US_UDP, 64, b"12345678abcdefgh");
    rig.packet(S, &ip_piece(UDP, PEER.0, ME.0, 64, 0x2000, &whole[20..36]));
    rig.packet(S, &ip_piece(UDP, PEER.0, ME.0, 64, 2, &whole[36..]));
    rig.packet(2 * S, &ip_piece(UDP, PEER.0, ME.0, 64, 0x2000, &udp(THEM, US_UDP, 64, b"")[20..]));
    rig.until(60 * S);
    assert_eq!((rig.block.udp_receive(port), rig.sent.len()), (None, 0));
    assert_eq!(rig.block.dropped(), Drops { fragments: 3, ..Drops::default() });
}

// ---- TCP, one side by hand -----------------------------------------------------------------------------------------------------------------------------------

/// RFC 9293, 3.5.2: an opening without a confirmation gets a reset with the number 0 that confirms it, so 1,000 + 1. A segment that confirms 555 gets one with that
/// number. A reset is never answered.
fn a_closed_tcp_port(make: MakeBlock) {
    let mut rig = Rig::new(make);
    rig.packet(S, &segment(THEM, US_TCP, SYN, 1_000, 0, 1_000, &[]));
    rig.packet(2 * S, &segment(THEM, US_TCP, ACK, 1_000, 555, 1_000, b"data"));
    rig.packet(3 * S, &segment(THEM, US_TCP, RST, 1_000, 0, 1_000, &[]));
    rig.packet(4 * S, &segment(THEM, US_TCP, RST | ACK, 1_000, 555, 1_000, &[]));
    rig.until(60 * S);
    let said = rig.segments();
    let [(S, first), (at, second)] = &said[..] else { panic!("two resets: {said:?}") };
    assert_eq!((first.to, first.flags, first.seq, first.ack), (THEM, RST | ACK, 0, 1_001));
    assert_eq!((*at, second.to, second.flags & RST, second.seq), (2 * S, THEM, RST, 555));
}

/// A whole connection. The peer opens it, says "hello", hears "world", and closes. We can still send, and close too. Each confirmation comes within 20 ms.
fn a_connection_by_hand(make: MakeBlock) {
    let mut rig = Rig::new(make);
    let (id, ours) = rig.opened(S, 1_000, 8_000);
    let say = |flags: u8, seq: u32, heard: u32, data: &[u8]| segment(THEM, US_TCP, flags, seq, ours.wrapping_add(1 + heard), 8_000, data);
    rig.until(2 * S);
    rig.block.frame(2 * S, &frame(ME.1, PEER.1, 0x0800, &say(ACK, 1_001, 0, b"hello")));
    assert_eq!(rig.block.tcp_read(id, 100), b"hello", "before the turn ends");
    rig.turn(2 * S);
    rig.until(2 * S + 20 * MS);
    assert_eq!(rig.segments().last().map(|(_, said)| (said.flags, said.seq, said.ack)), Some((ACK, ours.wrapping_add(1), 1_006)));
    assert_eq!(rig.program(3 * S, |block| block.tcp_write(id, b"world")), 5);
    let said = rig.segments();
    let [(at, world)] = &said[..] else { panic!("one segment: {said:?}") };
    assert_eq!((*at, world.seq, world.ack, &world.data[..]), (3 * S, ours.wrapping_add(1), 1_006, &b"world"[..]));
    rig.packet(3 * S + MS, &say(ACK, 1_006, 5, b""));
    rig.packet(4 * S, &say(FIN | ACK, 1_006, 5, b"bye"));
    assert_eq!((rig.block.tcp_state(id), rig.block.tcp_read(id, 100)), (State::Open, b"bye".to_vec()));
    assert_eq!(rig.block.tcp_state(id), State::TheyClosed);
    rig.until(4 * S + 20 * MS);
    assert_eq!(rig.segments().last().map(|(_, said)| (said.flags, said.ack)), Some((ACK, 1_010)), "three bytes and the end");
    rig.program(5 * S, |block| {
        block.tcp_write(id, b"last words");
        block.close(id);
    });
    let said = rig.segments();
    let words: Vec<u8> = said.iter().flat_map(|(_, said)| said.data.clone()).collect();
    assert_eq!((&words[..], said.last().unwrap().1.flags), (&b"last words"[..], FIN | ACK));
    rig.packet(5 * S + MS, &say(ACK, 1_010, 16, b""));
    assert_eq!(rig.block.tcp_state(id), State::Over);
    rig.until(60 * S);
    assert_eq!((rig.segments(), rig.block.dropped()), (vec![], Drops::default()), "nothing is said again");
}

/// Closing with much left to send: everything that was written goes out, and the end behind it.
fn close_sends_the_rest(make: MakeBlock) {
    let mut rig = Rig::new(make);
    let (id, ours) = rig.opened(S, 1_000, 1_000);
    let taken = std::rc::Rc::default();
    rig.answers = Some(taker(ours, 1_001, std::rc::Rc::clone(&taken), |_| 1_000));
    let data = bytes(5_000, 3);
    let wrote = rig.program(2 * S, |block| {
        let wrote = block.tcp_write(id, &data);
        block.close(id);
        wrote
    });
    rig.until(30 * S);
    assert!(wrote > 1_000, "the block has room for more than one window: {wrote}");
    assert_eq!(*taken.borrow(), data[..wrote]);
    assert!(rig.segments().iter().any(|(_, said)| said.flags & FIN != 0 && said.seq.wrapping_add(said.data.len() as u32) == ours.wrapping_add(1 + wrote as u32)));
}

/// How long a segment may be is said by the other side in its opening: 700 bytes here. Who says nothing takes 536 (RFC 9293, 3.7.1).
fn the_longest_segment(make: MakeBlock) {
    for (options, longest) in [(&[2, 4, 0x02, 0xBC][..], 700), (&[], 536), (&[1, 1, 1, 0], 536)] {
        let mut rig = Rig::new(make);
        let id = rig.block.tcp_listen(US_TCP.1).unwrap();
        rig.packet(S, &segment_with(THEM, US_TCP, SYN, 1_000, 0, 8_000, options, &[]));
        rig.until(S + MS);
        let ours = rig.segments()[0].1.seq;
        rig.packet(S + 2 * MS, &segment(THEM, US_TCP, ACK, 1_001, ours.wrapping_add(1), 8_000, &[]));
        let taken = std::rc::Rc::default();
        rig.answers = Some(taker(ours, 1_001, std::rc::Rc::clone(&taken), |_| 8_000));
        let data = bytes(2_500, 3);
        assert_eq!(rig.program(2 * S, |block| block.tcp_write(id, &data)), 2_500);
        rig.until(30 * S);
        assert_eq!(*taken.borrow(), data);
        assert_eq!(rig.segments().iter().map(|(_, said)| said.data.len()).max(), Some(longest));
    }
}

/// The numbers of a connection go round at 2^32, here in the middle of the second segment.
fn the_numbers_go_round(make: MakeBlock) {
    let mut rig = Rig::new(make);
    let first = 0xFFFF_FFF8;
    let (id, ours) = rig.opened(S, first, 8_000);
    for (k, data) in [b"abcd", b"efgh", b"ijkl"].iter().enumerate() {
        rig.packet((2 + k as u64) * S, &segment(THEM, US_TCP, ACK, first.wrapping_add(1 + 4 * k as u32), ours.wrapping_add(1), 8_000, &data[..]));
    }
    rig.until(5 * S);
    assert_eq!(rig.block.tcp_read(id, 100), b"abcdefghijkl");
    assert_eq!(rig.segments().last().map(|(_, said)| said.ack), Some(5), "-8, 1 for the opening, 12 bytes");
}

/// What comes early does not come out early, what comes twice does not come out twice, and of a segment that is old in front only the rest is new.
fn early_and_twice(make: MakeBlock) {
    let mut rig = Rig::new(make);
    let (id, ours) = rig.opened(S, 1_000, 8_000);
    let say = |from: u32, data: &[u8]| segment(THEM, US_TCP, ACK, 1_001 + from, ours.wrapping_add(1), 8_000, data);
    rig.packet(2 * S, &say(4, b"efgh"));
    assert_eq!(rig.block.tcp_read(id, 100), b"");
    rig.packet(3 * S, &say(0, b"abcd"));
    rig.packet(4 * S, &say(4, b"efgh"));
    rig.packet(5 * S, &say(0, b"abcd"));
    rig.packet(6 * S, &say(2, b"cdefghij"));
    rig.until(7 * S);
    assert_eq!(rig.block.tcp_read(id, 100), b"abcdefghij");
    assert_eq!(rig.segments().last().map(|(_, said)| said.ack), Some(1_011));
}

/// Nobody confirms: the same bytes again after 1 s, and then after 2, 4, 8 and 16 s more. 20 ms of play, because the block may count in milliseconds. When the
/// peer speaks again, everything goes on.
fn it_waits_twice_as_long_each_time(make: MakeBlock) {
    let mut rig = Rig::new(make);
    let (id, ours) = rig.opened(S, 1_000, 8_000);
    rig.program(2 * S, |block| block.tcp_write(id, b"are you there"));
    rig.until(40 * S);
    let said = rig.segments();
    for (_, said) in &said {
        assert_eq!((said.seq, &said.data[..]), (ours.wrapping_add(1), &b"are you there"[..]));
    }
    let after: Vec<u64> = said.iter().map(|(at, _)| at - 2 * S).collect();
    let good = [0, S, 3 * S, 7 * S, 15 * S, 31 * S];
    assert!(after.len() == good.len() && after.iter().zip(good).all(|(at, good)| (good..=good + 20 * MS).contains(at)), "{after:?}");
    rig.packet(40 * S, &segment(THEM, US_TCP, ACK, 1_001, ours.wrapping_add(14), 8_000, &[]));
    rig.program(41 * S, |block| block.tcp_write(id, b"good"));
    assert_eq!(rig.segments().iter().map(|(at, said)| (*at, said.data.clone())).collect::<Vec<_>>(), [(41 * S, b"good".to_vec())]);
}

/// The peer has room for 100 bytes: not one more goes out. Then it has none, and its word that there is room again is lost. So the block must ask, and the rest
/// arrives. Room comes back at 10 s, and the questions become rarer: 1, 3, 7, 15 s.
fn no_more_than_there_is_room(make: MakeBlock) {
    let mut rig = Rig::new(make);
    let (id, ours) = rig.opened(S, 1_000, 100);
    let data = bytes(1_000, 4);
    assert_eq!(rig.program(2 * S, |block| block.tcp_write(id, &data)), 1_000);
    let said = rig.segments();
    assert_eq!(said.iter().map(|(_, said)| said.data.len()).sum::<usize>(), 100);
    let taken = std::rc::Rc::new(std::cell::RefCell::new(data[..100].to_vec()));
    rig.answers = Some(taker(ours, 1_001, std::rc::Rc::clone(&taken), |now| if now < 10 * S { 0 } else { 8_000 }));
    rig.packet(2 * S + MS, &segment(THEM, US_TCP, ACK, 1_001, ours.wrapping_add(101), 0, &[]));
    rig.until(9 * S);
    let asked = rig.segments();
    assert!(!asked.is_empty() && asked.len() <= 8 && asked.iter().all(|(_, said)| said.data.len() <= 1), "{asked:?}");
    rig.until(70 * S);
    assert_eq!(*taken.borrow(), data);
}

/// Data is on its way, and the peer answers "no room" and confirms nothing. Its word that there is room again is lost. The data must go out again all the same.
fn no_room_that_confirms_nothing(make: MakeBlock) {
    let mut rig = Rig::new(make);
    let (id, ours) = rig.opened(S, 1_000, 8_000);
    let data = bytes(3_000, 5);
    assert_eq!(rig.program(2 * S, |block| block.tcp_write(id, &data)), 3_000);
    let taken = std::rc::Rc::default();
    rig.answers = Some(taker(ours, 1_001, std::rc::Rc::clone(&taken), |now| if now < 5 * S { 0 } else { 8_000 }));
    rig.packet(2 * S + MS, &segment(THEM, US_TCP, ACK, 1_001, ours.wrapping_add(1), 0, &[]));
    rig.until(130 * S);
    assert_eq!(*taken.borrow(), data);
}

/// Our program does not read, so the peer fills us up, until we say "no room". When the program reads, we say that there is room again without being asked.
fn room_again(make: MakeBlock) {
    let mut rig = Rig::new(make);
    let (id, ours) = rig.opened(S, 1_000, 8_000);
    let data = bytes(200_000, 6);
    let (mut sent, mut room) = (0, usize::MAX);
    for k in 0.. {
        let length = room.min(1_000);
        if length == 0 {
            break;
        }
        rig.packet(2 * S + k * 20 * MS, &segment(THEM, US_TCP, ACK, 1_001 + sent as u32, ours.wrapping_add(1), 8_000, &data[sent..sent + length]));
        sent += length;
        rig.until(2 * S + k * 20 * MS + 19 * MS);
        let said = rig.segments();
        let (_, last) = said.last().expect("each segment is confirmed");
        assert_eq!(last.ack, 1_001 + sent as u32);
        room = usize::from(last.window);
    }
    assert!(sent < data.len(), "it has room without end");
    let read = rig.program(30 * S, |block| block.tcp_read(id, usize::MAX));
    assert_eq!(read, data[..sent]);
    rig.until(30 * S + 20 * MS);
    assert!(rig.segments().last().is_some_and(|(_, said)| said.window > 0), "nobody hears that there is room");
}

/// The peer sends 1,000 bytes and closes, and so do we. Our program reads a minute later, and everything is there.
fn unread_data_stays(make: MakeBlock) {
    let mut rig = Rig::new(make);
    let (id, ours) = rig.opened(S, 1_000, 8_000);
    let data = bytes(1_000, 7);
    rig.packet(2 * S, &segment(THEM, US_TCP, ACK | FIN, 1_001, ours.wrapping_add(1), 8_000, &data));
    rig.program(2 * S + 20 * MS, |block| block.close(id));
    rig.packet(2 * S + 30 * MS, &segment(THEM, US_TCP, ACK, 2_002, ours.wrapping_add(2), 8_000, &[]));
    assert_eq!(rig.program(62 * S, |block| block.tcp_read(id, usize::MAX)), data);
    assert_eq!(rig.block.tcp_state(id), State::Over);
}

/// The first number of a connection comes from the luck of the part: another luck gives another one, the same gives the same frames.
fn the_first_number(make: MakeBlock) {
    let run = |luck: u64| {
        let mut rig = Rig::cold(make, luck);
        rig.program(S, |block| block.tcp_connect((PEER.0, 7000))).unwrap();
        rig.program(S + 100 * MS, |block| block.tcp_connect((PEER.0, 7001))).unwrap();
        rig.until(S + 200 * MS);
        rig.sent
    };
    let first = |frames: &[(u64, Vec<u8>)]| frames.iter().filter_map(|(_, frame)| read(frame)).map(|said| said.seq).collect::<Vec<_>>();
    let (one, again, other) = (run(1), run(1), run(2));
    assert_eq!((first(&one).len(), &one), (2, &again));
    assert!(first(&one)[0] != first(&other)[0] && first(&one)[1] != first(&other)[1] && first(&one)[0] != first(&one)[1]);
}

/// Two partners, and the first one is switched off. The other one gets its packet and its connection all the same, within 2 s.
fn an_absent_one_hides_nobody(make: MakeBlock) {
    // Its address is before and behind the others, should they stand in a table
    for absent in [[192, 168, 7, 3], ABSENT] {
        let mut rig = Rig::cold(make, 1);
        rig.program(S, |block| {
            block.tcp_connect((absent, 7000)).unwrap();
            block.tcp_connect((PEER.0, 7000)).unwrap();
        });
        rig.until(3 * S);
        assert!(rig.segments().iter().any(|(_, said)| said.to == (PEER.0, 7000) && said.flags == SYN));
        let mut rig = Rig::cold(make, 1);
        rig.program(S, |block| {
            let port = block.udp(US_UDP.1).unwrap();
            block.udp_send(port, (absent, 5000), b"x");
            block.udp_send(port, (PEER.0, 5000), b"x");
        });
        rig.until(3 * S);
        assert_eq!(rig.packets().iter().map(|(_, mac, _)| *mac).collect::<Vec<_>>(), [PEER.1]);
    }
}

/// Ruled on 2 January 2027. Four datagrams for a station that is not there: three wait, and the fourth one is lost at once. Questions at 0, 1 and 2 s, and at 3 s
/// the three are lost too. Nothing more is asked until the next datagram, and that one begins anew. If the station comes in time, the three leave in their order.
fn an_absent_station_costs_three_questions(make: MakeBlock) {
    let mut rig = Rig::cold(make, 1);
    let port = rig.block.udp(US_UDP.1).unwrap();
    let to = (ABSENT, 5000);
    rig.program(S, |block| (1..=4).for_each(|mark| block.udp_send(port, to, &[mark])));
    assert_eq!(rig.block.dropped(), Drops { no_neighbour: 1, ..Drops::default() });
    rig.until(4 * S - 1);
    assert_eq!(rig.block.dropped().no_neighbour, 1, "it gives up too early");
    rig.until(4 * S + MS);
    assert_eq!(rig.block.dropped(), Drops { no_neighbour: 4, ..Drops::default() });
    rig.until(20 * S);
    assert_eq!(rig.questions(), [S, 2 * S, 3 * S].map(|at| (at, ABSENT)));
    rig.program(20 * S, |block| (5..=8).for_each(|mark| block.udp_send(port, to, &[mark])));
    rig.there.push((ABSENT, [2, 0, 0, 0, 7, 99]));
    rig.until(40 * S);
    assert_eq!(rig.questions()[3..], [(20 * S, ABSENT), (21 * S, ABSENT)]);
    let went: Vec<_> = rig.packets().into_iter().map(|(at, _, packet)| (at, packet[28])).collect();
    assert_eq!((went, rig.block.dropped().no_neighbour), ([5, 6, 7].map(|mark| (21 * S + 10 * US, mark)).to_vec(), 5));
}

/// A connection asks for its absent partner once a second, also when a datagram for the same station was given up, and only as long as it wants to send: after it
/// was closed there are no more questions. Its own packets are not counted, because nothing of it is lost.
fn a_connection_goes_on_asking(make: MakeBlock) {
    let mut rig = Rig::cold(make, 1);
    let port = rig.block.udp(US_UDP.1).unwrap();
    let id = rig.program(S, |block| {
        block.udp_send(port, (ABSENT, 5000), b"x");
        block.tcp_connect((ABSENT, 7000)).unwrap()
    });
    rig.until(30 * S - 1);
    assert_eq!((rig.questions(), rig.block.dropped().no_neighbour), ((1..30).map(|k| (k * S, ABSENT)).collect::<Vec<_>>(), 1));
    rig.program(30 * S - 1, |block| block.close(id));
    rig.until(60 * S);
    assert!(rig.questions().len() <= 30, "{} questions for a connection that is over", rig.questions().len());
}

/// Who keeps what it wants to send asks first whether the station is there. If not, the block asks for it once a second until it answers, and nothing is lost or
/// counted. From then on a packet leaves at once, without a question.
fn is_the_station_there(make: MakeBlock) {
    let mut rig = Rig::cold(make, 1);
    let port = rig.block.udp(US_UDP.1).unwrap();
    assert!(!rig.program(S, |block| block.reaches(PEER.0) && block.reaches(ABSENT)), "nobody has answered yet");
    assert!(!rig.program(S + MS, |block| block.reaches(ABSENT)));
    rig.until(10 * S - 1);
    let asked = |rig: &Rig, whom: Ip| rig.questions().iter().filter(|(_, ip)| *ip == whom).map(|(at, _)| *at).collect::<Vec<_>>();
    assert_eq!(asked(&rig, PEER.0), [S]);
    let late = asked(&rig, ABSENT);
    assert!(late.len() == 9 && late.windows(2).all(|two| two[1] - two[0] == S), "{late:?}");
    rig.give(10 * S, arp(false, (ABSENT, [2, 0, 0, 0, 7, 99]), ME));
    rig.sent.clear();
    assert!(rig.program(20 * S, |block| block.reaches(ABSENT) && block.reaches(PEER.0)));
    rig.program(20 * S, |block| block.udp_send(port, (ABSENT, 5000), b"x"));
    rig.until(30 * S);
    assert_eq!((rig.packets().len(), rig.questions(), rig.block.dropped()), (1, vec![], Drops::default()));
}

/// What was written and not confirmed, whether or not it was sent: 3,000 bytes, and the window of the peer is 2,000. And when the peer last said something, a
/// confirmation without data too.
fn what_is_not_confirmed(make: MakeBlock) {
    let mut rig = Rig::new(make);
    let (id, ours) = rig.opened(S, 500, 2_000);
    assert_eq!((rig.block.unconfirmed(id), rig.block.heard(id)), (0, S + 2 * MS));
    assert_eq!(rig.program(2 * S, |block| block.tcp_write(id, &bytes(3_000, 1))), 3_000);
    assert_eq!((rig.block.unconfirmed(id), rig.block.heard(id)), (3_000, S + 2 * MS));
    let confirms = |bytes: u32| segment(THEM, US_TCP, ACK, 501, ours.wrapping_add(1 + bytes), 2_000, &[]);
    rig.packet(2 * S + MS, &confirms(1_460));
    assert_eq!((rig.block.unconfirmed(id), rig.block.heard(id)), (1_540, 2 * S + MS));
    rig.packet(2 * S + 2 * MS, &confirms(3_000));
    assert_eq!((rig.block.unconfirmed(id), rig.block.heard(id)), (0, 2 * S + 2 * MS));
}

/// Nothing was said for a while. The question is one segment with the number before the next one: the peer has that byte already, so it must answer (RFC 9293,
/// 3.8.4). One byte in it is allowed. The answer counts as a word of the peer and changes nothing else.
fn are_you_still_there(make: MakeBlock) {
    let mut rig = Rig::new(make);
    let (id, ours) = rig.opened(S, 500, 2_000);
    rig.program(30 * S, |block| block.ask(id));
    rig.until(30 * S + MS);
    let said = rig.segments();
    let [(_, question)] = &said[..] else { panic!("one segment: {said:?}") };
    assert_eq!((question.to, question.flags & !8, question.seq, question.ack, question.data.len() <= 1), (THEM, ACK, ours, 501, true));
    assert_eq!(rig.block.heard(id), S + 2 * MS);
    rig.packet(30 * S + 2 * MS, &segment(THEM, US_TCP, ACK, 501, ours.wrapping_add(1), 2_000, &[]));
    assert_eq!((rig.block.heard(id), rig.block.tcp_state(id), rig.segments()), (30 * S + 2 * MS, State::Open, vec![]));
}

/// An end at once: one reset with the next number, so that the peer believes it. What was not confirmed is never sent again.
fn an_end_at_once(make: MakeBlock) {
    let mut rig = Rig::new(make);
    let (id, ours) = rig.opened(S, 500, 2_000);
    rig.program(2 * S, |block| block.tcp_write(id, b"never confirmed"));
    rig.segments();
    rig.program(2 * S + MS, |block| block.end(id));
    assert_eq!(rig.block.tcp_state(id), State::Over);
    rig.until(200 * S);
    let said: Vec<_> = rig.segments().into_iter().map(|(at, said)| (at, said.flags & RST, said.seq, said.data)).collect();
    assert_eq!(said, [(2 * S + MS, RST, ours.wrapping_add(16), vec![])]);
}

/// A partner that is absent costs about one frame and one turn a second, no more. When it is there at last, the connection opens within 2 s.
fn a_silent_partner(make: MakeBlock) {
    let mut rig = Rig::cold(make, 1);
    let id = rig.program(S, |block| block.tcp_connect((ABSENT, 7000))).unwrap();
    rig.until(61 * S - 1);
    assert!((1..=65).contains(&rig.sent.len()) && rig.turns <= 130, "{} frames in {} turns", rig.sent.len(), rig.turns);
    rig.there.push((ABSENT, [2, 0, 0, 0, 7, 99]));
    rig.answers = Some(Box::new(|_, said| {
        let answer = segment(said.to, said.from, SYN | ACK, 9, said.seq.wrapping_add(1), 8_000, &[]);
        if said.flags == SYN { vec![frame(ME.1, [2, 0, 0, 0, 7, 99], 0x0800, &answer)] } else { vec![] }
    }));
    rig.until(63 * S);
    assert_eq!(rig.block.tcp_state(id), State::Open);
}

/// An opening from the address 0.0.0.0 is not answered, and the port still listens.
fn an_opening_from_nowhere(make: MakeBlock) {
    let mut rig = Rig::new(make);
    rig.block.tcp_listen(US_TCP.1).unwrap();
    rig.packet(S, &segment(([0; 4], 5000), US_TCP, SYN, 1_000, 0, 1_000, &[]));
    rig.until(5 * S);
    assert_eq!(rig.sent, []);
    rig.packet(6 * S, &segment(THEM, US_TCP, SYN, 1_000, 0, 1_000, &[]));
    assert_eq!(rig.segments().iter().map(|(_, said)| said.flags).collect::<Vec<_>>(), [SYN | ACK]);
}

/// 30,000 frames that are cut off, changed or made up, most of them with right sums, at a UDP port, a listening port and an open connection: it never ends with a
/// crash, always comes to rest, and then still opens a connection.
fn many_broken_frames(make: MakeBlock) {
    let mut rig = Rig::new(make);
    let mut dice = Dice(9);
    let port = rig.block.udp(US_UDP.1).unwrap();
    let (id, ours) = rig.opened(S, 1_000, 8_000);
    rig.block.tcp_listen(7_001).unwrap();
    for k in 0..30_000u64 {
        let to = [US_TCP, (ME.0, 7_001), (ME.0, 9)][dice.below(3) as usize];
        let (seq, ack) = (1_001u32.wrapping_add(dice.below(20) as u32 * 1_000).wrapping_sub(5_000), ours.wrapping_add(dice.below(40) as u32).wrapping_sub(10));
        let data = bytes(dice.below(50) as usize, k);
        let options = bytes(4 * dice.below(4) as usize, k + 1);
        let mut packet = match dice.below(4) {
            0 => udp(THEM, (ME.0, [6000, 9][dice.below(2) as usize]), 64, &data),
            1 => ping(true, PEER.0, ME.0, 64, 7, 1),
            // No reset and no end, else the connection is soon over
            _ => segment_with(THEM, to, [ACK, SYN, SYN | ACK, 0][dice.below(4) as usize], seq, ack, dice.below(9_000) as u16, &options, &data),
        };
        match dice.below(4) {
            0 => {
                let at = dice.below(20) as usize;
                packet[at] = dice.below(256) as u8;
                packet[10..12].fill(0);
                let head = (usize::from(packet[0] & 15) * 4).clamp(12, packet.len());
                let sum = checksum(&[&packet[..head]]);
                packet[10..12].copy_from_slice(&sum.to_be_bytes());
            }
            1 => {
                let at = dice.below(packet.len() as u64) as usize;
                packet[at] = dice.below(256) as u8;
            }
            _ => {}
        }
        let mut whole = [&ME.1[..], &PEER.1, &[8, if dice.below(10) == 0 { 6 } else { 0 }], &packet].concat();
        if dice.below(5) == 0 {
            whole.truncate(dice.below(whole.len() as u64 + 1) as usize);
        }
        rig.give(2 * S + k * MS, whole);
        rig.sent.clear();
        rig.block.udp_receive(port);
        rig.block.tcp_read(id, 1_000);
    }
    rig.block.tcp_listen(7_002).unwrap();
    rig.packet(100 * S, &segment(THEM, (ME.0, 7_002), SYN, 1_000, 0, 1_000, &[]));
    rig.until(102 * S);
    assert!(rig.segments().iter().any(|(_, said)| said.from.1 == 7_002 && said.flags == SYN | ACK));
}

// ---- Two blocks ----------------------------------------------------------------------------------------------------------------------------------------------

/// What happens next on a cable: at which side, and the frame that arrives there. None: it wanted to be woken.
type Event = (usize, Option<Vec<u8>>);

/// Two blocks on a cable of 10 Mbit/s with 5 ms of delay. The first one opens a connection, each side sends its data and reads everything at once.
/// `lost`: whether a frame from this side, at this moment, is lost. Gives when each side had heard everything, or none if that had not happened at `end`.
fn two(make: MakeBlock, luck: u64, data: [&[u8]; 2], lost: &mut dyn FnMut(usize, u64) -> bool, end: u64) -> [Option<u64>; 2] {
    let side = |(ip, mac): Station, luck: u64| make(&IpSettings { mac, address: Some((ip, 24)), gateway: None }, luck).unwrap();
    let mut blocks = [side(ME, luck), side(PEER, luck + 1_000)];
    let ids = [blocks[0].tcp_connect(THEM).unwrap(), blocks[1].tcp_listen(THEM.1).unwrap()];
    let (mut wrote, mut heard, mut all, mut free) = ([0; 2], [vec![], vec![]], [None; 2], [0; 2]);
    let mut coming: BTreeMap<(u64, u64), Event> = BTreeMap::from([((0, 0), (0, None)), ((0, 1), (1, None))]);
    let mut wakes = [None; 2];
    let mut number = 2;
    while let Some(((now, _), (who, frame))) = coming.pop_first() {
        // No run needs 100,000 frames. Who sends so many goes round in a circle
        if now > end || number > 100_000 || all.iter().all(Option::is_some) {
            break;
        }
        if frame.is_none() && now > 0 && wakes[who] != Some(now) {
            continue;
        }
        let block = &mut blocks[who];
        if let Some(frame) = frame {
            block.frame(now, &frame);
        }
        heard[who].extend(block.tcp_read(ids[who], usize::MAX));
        assert!(data[1 - who].starts_with(&heard[who]), "other bytes than were sent");
        if heard[who].len() == data[1 - who].len() && all[who].is_none() {
            all[who] = Some(now);
        }
        wrote[who] += block.tcp_write(ids[who], &data[who][wrote[who]..]);
        let (frames, wake) = block.turn(now);
        assert!(wake.is_none_or(|wake| wake > now));
        wakes[who] = wake;
        if let Some(wake) = wake {
            coming.insert((wake, number), (who, None));
            number += 1;
        }
        for frame in frames {
            // 800 ns for each byte, and 24 bytes around each frame
            free[who] = free[who].max(now) + 800 * (frame.len().max(60) as u64 + 24);
            if !lost(who, now) {
                coming.insert((free[who] + 5 * MS, number), (1 - who, Some(frame)));
                number += 1;
            }
        }
    }
    all
}

/// Both send 200,000 bytes at the same time, and the cable is cut for 2 s in the middle: that never locks them, whatever the luck and the moment.
/// 200,000 bytes take about 0.17 s.
fn many_cuts_while_both_send(make: MakeBlock) {
    let data = [bytes(200_000, 1), bytes(200_000, 2)];
    for luck in 0..40 {
        let cut = 20 * MS + luck * 3 * MS;
        let heard = two(make, luck, [&data[0], &data[1]], &mut |_, now| (cut..cut + 2 * S).contains(&now), 1_000 * S);
        assert!(heard.iter().all(Option::is_some), "locked with luck {luck}: {heard:?}");
    }
}

/// The same with each tenth frame lost by luck, in both directions.
fn many_losses_while_both_send(make: MakeBlock) {
    let data = [bytes(60_000, 1), bytes(60_000, 2)];
    for luck in 0..40 {
        let mut dice = Dice(luck);
        let heard = two(make, luck, [&data[0], &data[1]], &mut |_, _| dice.below(10) == 0, 5_000 * S);
        assert!(heard.iter().all(Option::is_some), "locked with luck {luck}: {heard:?}");
    }
}

/// One sends, and the cable is cut for a while. A cut of 20 s: after the repair it takes at most 12 s until everything is there. Any other: at most 33 s. Without a
/// cut 300,000 bytes take about a quarter of a second; here 2 s are allowed for what is left.
fn many_lengths_of_a_cut(make: MakeBlock) {
    let data = bytes(300_000, 1);
    for (length, limit) in [(1, 33), (5, 33), (14, 33), (20, 12), (30, 33), (31, 33), (45, 33), (64, 33), (130, 33)] {
        let (cut, back) = (100 * MS, 100 * MS + length * S);
        let heard = two(make, 1, [&data, b""], &mut |_, now| (cut..back).contains(&now), 1_000 * S);
        let at = heard[1].unwrap_or_else(|| panic!("nothing more after a cut of {length} s"));
        assert!(at > back && at <= back + (limit + 2) * S, "after a cut of {length} s it took {} ms", (at - back) / MS);
    }
}

// ---- The list, and the test of the tests --------------------------------------------------------------------------------------------------------------------

m4_checks![
    who_has_this_address,
    a_datagram_goes_out,
    a_datagram_comes_in,
    the_first_packet_costs_a_question,
    no_address,
    the_longest_datagram,
    wrong_sums,
    for_somebody_else,
    a_closed_udp_port,
    a_ping,
    pieces_of_packets,
    a_closed_tcp_port,
    a_connection_by_hand,
    close_sends_the_rest,
    the_longest_segment,
    the_numbers_go_round,
    early_and_twice,
    it_waits_twice_as_long_each_time,
    no_more_than_there_is_room,
    no_room_that_confirms_nothing,
    room_again,
    unread_data_stays,
    the_first_number,
    an_absent_one_hides_nobody,
    an_absent_station_costs_three_questions,
    a_connection_goes_on_asking,
    is_the_station_there,
    what_is_not_confirmed,
    are_you_still_there,
    an_end_at_once,
    a_silent_partner,
    an_opening_from_nowhere,
    many_broken_frames,
    many_cuts_while_both_send,
    many_losses_while_both_send,
    many_lengths_of_a_cut,
];

#[test]
fn every_check_can_be_passed_and_finds_its_wrong_block() {
    macro_rules! wrong {
        ($($what:ident: $($check:ident),*;)*) => {
            &[$((Wrong::$what, &[$(stringify!($check)),*])),*]
        };
    }
    let wrong: &[(Wrong, &[&str])] = wrong![
        NoAddressIsFine: no_address;
        AnswersForAll: who_has_this_address;
        DoesNotLearn: who_has_this_address;
        AsksForFarAddresses: the_first_packet_costs_a_question;
        TakesFramesOfOthers: for_somebody_else;
        DoesNotCountOthers: for_somebody_else;
        NoLookAtTheHeader: wrong_sums;
        NoLookAtUdp: wrong_sums;
        NoLookAtTcp: wrong_sums;
        NoLookAtPings: wrong_sums;
        CountsNoSums: wrong_sums;
        UdpNeedsASum: a_datagram_comes_in;
        SendsNoSum: a_datagram_goes_out;
        ReadsWhatFillsUp: a_datagram_comes_in;
        OneTurnLate: a_datagram_comes_in;
        CutsLongOnes: the_longest_datagram;
        TakesPieces: pieces_of_packets;
        CountsNoPieces: pieces_of_packets;
        SilentAtClosedUdp: a_closed_udp_port;
        AnswersEverybody: a_closed_udp_port;
        EmptyUnreachable: a_closed_udp_port;
        SilentAtClosedTcp: a_closed_tcp_port;
        ResetsAReset: a_closed_tcp_port;
        ResetWithoutNumber: a_closed_tcp_port;
        NoPing: a_ping;
        PingWithoutData: a_ping;
        OpensForZero: an_opening_from_nowhere;
        FirstNumberIsFixed: the_first_number;
        EndOfNumbers: the_numbers_go_round;
        AddsWhatComesEarly: early_and_twice;
        AddsItTwice: early_and_twice;
        IgnoresTheWindow: no_more_than_there_is_room;
        NoDoubling: it_waits_twice_as_long_each_time;
        NeverAgain: it_waits_twice_as_long_each_time, many_lengths_of_a_cut;
        OldNumbers: many_cuts_while_both_send, many_losses_while_both_send;
        SleepsAtWindowZero: no_room_that_confirms_nothing;
        NeverAsksForRoom: no_more_than_there_is_room;
        LosesUnread: unread_data_stays;
        OneQuestionForAll: an_absent_one_hides_nobody;
        Impatient: a_silent_partner;
        CloseThrowsAway: close_sends_the_rest;
        TrustsTheLength: many_broken_frames;
        LargeForAll: the_longest_segment;
        SilentAboutRoom: room_again;
        WaitsForEver: an_absent_station_costs_three_questions;
        ManyWait: an_absent_station_costs_three_questions;
        SilentAboutTheAbsent: an_absent_station_costs_three_questions, a_connection_goes_on_asking;
        CountsOnlyTheFourth: an_absent_station_costs_three_questions;
        GivesUpTcp: a_connection_goes_on_asking;
        AsksForTheClosed: a_connection_goes_on_asking;
        ReachesEverybody: is_the_station_there;
        AsksOnlyOnce: is_the_station_there;
        CountsOnlyUnsent: what_is_not_confirmed;
        HearsOnlyData: what_is_not_confirmed, are_you_still_there;
        AsksWithANewNumber: are_you_still_there;
        EndsLikeAClose: an_end_at_once;
        EndsInSilence: an_end_at_once;
        WakesInThePast: it_waits_twice_as_long_each_time, a_silent_partner;
    ];
    let names: Vec<_> = CHECKS.iter().map(|(name, _)| *name).collect();
    let texts: Vec<_> = wrong.iter().map(|(what, _)| format!("{what:?}")).collect();
    let listed: Vec<_> = wrong.iter().zip(&texts).map(|((_, named), text)| (&text[..], *named)).collect();
    try_all(&names, &listed, &|check, model| {
        let wrong = model.map_or(Wrong::Nothing, |k| wrong[k].0);
        CHECKS[check].1(&move |settings, luck| small_with(wrong, settings, luck));
    });
}
