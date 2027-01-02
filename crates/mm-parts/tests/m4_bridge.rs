//! Rule tests of the bridge between a serial port and an Ethernet, behaviour `serial-ip-bridge`.
//!
//! - **From the serial side:** bytes are collected. A packet closes when `pack_size` bytes are there, or when no byte came for `pack_gap`. With a gap of 0 it closes
//!   at the end of a run of bytes, and the arrival says whether more follow without a pause (`next_by`). What the network does not take waits in `buffer`,
//!   and so does what TCP has sent and the client has not confirmed: `buffer` is everything that has not safely left the bridge.
//! - **To the serial side:** a UDP datagram that does not fit whole into `buffer` is dropped. Of a TCP connection it reads only as much as fits, so the sender slows
//!   down and nothing is lost.
//! - **Modes:** `tcp-server` has one client, and drops what comes from the serial side while there is none. `tcp-client` connects to `remote` at the start and again
//!   1 s after each end, and drops what comes from the serial side while there is no connection. `udp` sends to `remote`, or to whoever wrote last if there is no
//!   `remote`. It takes what anybody writes.
//! - **When `buffer` is full, the new data is dropped.** Everything that is dropped is counted, in bytes, at the port that could not take it: `eth_dropped` is
//!   what came from the serial side, and `serial_dropped` what came from the network. When a connection breaks, what was not confirmed is dropped. So a byte that
//!   did arrive may be counted, and none that did not is hidden.
//! - **A client that vanishes:** when nothing came from it for `idle_timeout`, the bridge ends the connection. In the last half of that time it asks, so a client that
//!   is alive and silent stays. The same for the server of a `tcp-client`. `new_client` says what happens when a second one comes: it `replaces` the first, or it is `refused`.
//! - `send_queue` and `receive_buffer` are no settings of a bridge: they are refused, with the name of the right one.
//!
//! The bridge acts in the instant in which something arrives. All settings and addresses here are invented.
//!
//! **Not judged, because the rules do not say it:** a pause that is exactly as long as `pack_gap`; whether a packet that fits only in part into `buffer` is taken in
//! part with TCP.

mod m4_tools;

use m4_tools::small::{Block, IpSettings, Small, State, Wrong as Fault};
use m4_tools::*;
use std::collections::{BTreeMap, VecDeque};

// ---- What a bridge is ----------------------------------------------------------------------------------------------------------------------------------------

enum Came {
    Frame(Vec<u8>),
    /// `next_by`: more bytes follow without a pause, and the next ones come at this moment at the latest
    Bytes {
        data: Vec<u8>,
        next_by: Option<u64>,
    },
}
enum Went {
    Frame(Vec<u8>),
    Bytes(Vec<u8>),
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Outputs {
    connected: bool,
    /// Bytes from the serial side that the network did not take, and the other way round
    eth_dropped: usize,
    serial_dropped: usize,
}
trait Bridge {
    fn turn(&mut self, now: u64, came: Vec<Came>) -> (Vec<Went>, Option<u64>);
    fn outputs(&self) -> Outputs;
}
#[derive(Clone, Debug)]
struct Spec {
    address: Option<(Ip, u8)>,
    mode: &'static str,
    local_port: u16,
    remote: &'static str,
    pack_gap: u64,
    pack_size: usize,
    buffer: usize,
    idle_timeout: u64,
    new_client: &'static str,
    /// Of the serial port. 10 bits for each byte
    baud: u64,
    /// Port keys that a bridge does not have
    send_queue: Option<u64>,
    receive_buffer: Option<u64>,
}
type MakeBridge<'a> = &'a dyn Fn(&Spec) -> Result<Box<dyn Bridge>, String>;
type Check = fn(MakeBridge);

/// The real bridge. It is joined here when it exists.
fn real(_: &Spec) -> Result<Box<dyn Bridge>, String> {
    unimplemented!("waits for the parts of milestone 4")
}

const BRIDGE: Station = ([192, 168, 7, 7], [2, 0, 0, 0, 7, 7]);
const HOSTS: [Station; 2] = [([192, 168, 7, 10], [2, 0, 0, 0, 7, 10]), ([192, 168, 7, 11], [2, 0, 0, 0, 7, 11])];
const PORT: u16 = 20_108;
/// Where the computers listen, and what they use for UDP
const THEIRS: u16 = 14_550;

/// The usual values, for one mode.
fn bridge(mode: &'static str) -> Spec {
    Spec {
        address: Some((BRIDGE.0, 24)),
        mode,
        local_port: PORT,
        remote: if mode == "tcp-server" { "" } else { "192.168.7.10:14550" },
        pack_gap: 0,
        pack_size: 1_000,
        buffer: 2_048,
        idle_timeout: 60 * S,
        new_client: "replaces",
        baud: 115_200,
        send_queue: None,
        receive_buffer: None,
    }
}

// ---- A bridge with two computers behind a switch -------------------------------------------------------------------------------------------------------------

#[derive(Clone)]
enum Do {
    Serial(Vec<u8>, Option<u64>),
    /// This computer asks for the address of the bridge, so that both know each other
    Meet(usize),
    /// It waits for connections from now on
    Listen(usize),
    Connect(usize),
    /// To its newest connection, or as one datagram
    Write(usize, Vec<u8>),
    Close(usize),
    Datagram(usize, Vec<u8>),
    /// Off: everything in it is gone, and nobody hears of it. On: a fresh start
    Power(usize, bool),
    /// The network cable of the bridge
    Cable(bool),
}
/// One connection, as a computer saw it.
#[derive(Clone, Debug, Default)]
struct Talk {
    id: usize,
    opened: Option<u64>,
    over: Option<u64>,
    heard: Vec<(u64, Vec<u8>)>,
}
impl Talk {
    fn all(&self) -> Vec<u8> {
        self.heard.iter().flat_map(|(_, data)| data.clone()).collect()
    }
}
struct Computer {
    me: Station,
    ip: Option<Small>,
    udp: usize,
    listens: bool,
    talks: Vec<Talk>,
    writes: VecDeque<u8>,
    closes: bool,
    datagrams: Vec<(u64, Vec<u8>)>,
    wake: Option<u64>,
    starts: u64,
}
impl Computer {
    fn start(&mut self) {
        self.starts += 1;
        let settings = IpSettings { mac: self.me.1, address: Some((self.me.0, 24)), gateway: None };
        let mut ip = Small::new(Fault::Nothing, &settings, 100 * self.starts + u64::from(self.me.0[3])).unwrap();
        self.udp = ip.udp(THEIRS).unwrap();
        (self.ip, self.listens, self.closes) = (Some(ip), false, false);
        self.writes.clear();
    }
    /// The program of the computer: it reads everything, and closes when the other side has closed.
    fn turn(&mut self, now: u64) -> Vec<Vec<u8>> {
        let Some(ip) = &mut self.ip else { return vec![] };
        if self.listens && !self.talks.iter().any(|talk| talk.over.is_none() && ip.tcp_state(talk.id) == State::Waits) {
            self.talks.push(Talk { id: ip.tcp_listen(THEIRS).unwrap(), ..Talk::default() });
        }
        while let Some((_, data)) = ip.udp_receive(self.udp) {
            self.datagrams.push((now, data));
        }
        for talk in self.talks.iter_mut().filter(|talk| talk.over.is_none()) {
            let data = ip.tcp_read(talk.id, usize::MAX);
            if !data.is_empty() {
                talk.heard.push((now, data));
            }
            match ip.tcp_state(talk.id) {
                State::Waits => continue,
                State::Open => {}
                State::TheyClosed => ip.close(talk.id),
                State::Over => talk.over = Some(now),
            }
            talk.opened.get_or_insert(now);
        }
        if let Some(talk) = self.talks.iter().rev().find(|talk| talk.opened.is_some() && talk.over.is_none()) {
            let taken = ip.tcp_write(talk.id, self.writes.make_contiguous());
            self.writes.drain(..taken);
            if self.closes && self.writes.is_empty() {
                ip.close(talk.id);
                self.closes = false;
            }
        }
        let (frames, wake) = ip.turn(now);
        self.wake = wake;
        frames
    }
}
/// What happened.
struct Seen {
    /// Bytes at the serial port of the bridge: when they were given, and the moment when the last of them has left
    serial: Vec<(u64, Vec<u8>, u64)>,
    hosts: [Computer; 2],
    /// Each change of `connected`
    connected: Vec<(u64, bool)>,
    outputs: Outputs,
    frames: Vec<(u64, Vec<u8>)>,
}
impl Seen {
    fn out(&self) -> Vec<u8> {
        self.serial.iter().flat_map(|(_, data, _)| data.clone()).collect()
    }
    /// The UDP datagrams of the bridge: when, for whom, and what.
    fn datagrams(&self) -> Vec<(u64, Ip, Vec<u8>)> {
        let udp = |(at, frame): &(u64, Vec<u8>)| packet_in(frame).filter(|p| p[9] == UDP).map(|p| (*at, p[16..20].try_into().unwrap(), p[28..].to_vec()));
        self.frames.iter().filter_map(udp).collect()
    }
}
/// Plays the list. A frame needs 10 us through the switch. Of what the bridge gives to its serial port, never more than `buffer` waits, and one byte on the wire.
fn play(make: MakeBridge, spec: &Spec, list: &[(u64, Do)], end: u64) -> Seen {
    let mut bridge = make(spec).unwrap_or_else(|why| panic!("it is refused: {why}"));
    let mut hosts =
        HOSTS.map(|me| Computer { me, ip: None, udp: 0, listens: false, talks: vec![], writes: VecDeque::new(), closes: false, datagrams: vec![], wake: None, starts: 0 });
    hosts.iter_mut().for_each(Computer::start);
    let (mut seen, mut frames, mut connected) = (vec![], vec![], vec![]);
    let (mut wake, mut free, mut cable) = (Some(0), 0, true);
    // Frames on their way: who gets them (0 and 1: the computers, 2: the bridge)
    let mut coming: BTreeMap<u64, Vec<(usize, Vec<u8>)>> = BTreeMap::new();
    let mut list = list.iter().peekable();
    for turns in 0.. {
        assert!(turns < 3_000_000, "it does not come to rest");
        let moments = [wake, hosts[0].wake, hosts[1].wake, coming.keys().next().copied(), list.peek().map(|(at, _)| *at)];
        let Some(now) = moments.into_iter().flatten().min().filter(|now| *now <= end) else { break };
        let mut for_bridge = vec![];
        let mut due = [hosts[0].wake == Some(now), hosts[1].wake == Some(now)];
        for (who, frame) in coming.remove(&now).unwrap_or_default() {
            match hosts.get_mut(who) {
                None => for_bridge.push(Came::Frame(frame)),
                Some(host) => {
                    if let Some(ip) = &mut host.ip {
                        ip.frame(now, &frame);
                        due[who] = true;
                    }
                }
            }
        }
        while let Some((_, does)) = list.next_if(|(at, _)| *at == now) {
            match does.clone() {
                Do::Serial(data, next_by) => for_bridge.push(Came::Bytes { data, next_by }),
                Do::Meet(who) => coming.entry(now + 10 * US).or_default().push((2, arp(true, HOSTS[who], (BRIDGE.0, [0; 6])))),
                Do::Cable(whole) => cable = whole,
                Do::Power(who, on) => {
                    let host = &mut hosts[who];
                    host.talks.iter_mut().for_each(|talk| _ = talk.over.get_or_insert(now));
                    (host.ip, host.wake) = (None, None);
                    if on {
                        host.start();
                    }
                }
                Do::Listen(who) => (hosts[who].listens, due[who]) = (true, true),
                Do::Write(who, data) => {
                    hosts[who].writes.extend(data);
                    due[who] = true;
                }
                Do::Close(who) => (hosts[who].closes, due[who]) = (true, true),
                Do::Connect(who) => {
                    let host = &mut hosts[who];
                    let id = host.ip.as_mut().unwrap().tcp_connect((BRIDGE.0, PORT)).unwrap();
                    host.talks.push(Talk { id, ..Talk::default() });
                    due[who] = true;
                }
                Do::Datagram(who, data) => {
                    let host = &mut hosts[who];
                    host.ip.as_mut().unwrap().udp_send(host.udp, (BRIDGE.0, PORT), &data);
                    due[who] = true;
                }
            }
        }
        for who in [0, 1] {
            if due[who] {
                hosts[who].wake = None;
                for frame in hosts[who].turn(now) {
                    if cable {
                        coming.entry(now + 10 * US).or_default().push((2, frame));
                    }
                }
            }
        }
        if wake != Some(now) && for_bridge.is_empty() {
            continue;
        }
        let (went, next) = bridge.turn(now, for_bridge);
        assert!(next.is_none_or(|next| next > now), "it wants to be woken at {next:?}, and it is {now}");
        wake = next;
        for one in went {
            match one {
                Went::Bytes(data) => {
                    free = now.max(free) + data.len() as u64 * 10 * S / spec.baud;
                    let waits = (free - now) * spec.baud / (10 * S);
                    assert!(waits <= spec.buffer as u64 + 1, "{waits} bytes wait for the serial cable");
                    seen.push((now, data, free));
                }
                Went::Frame(frame) => {
                    for (who, (_, mac)) in HOSTS.iter().enumerate() {
                        if cable && (frame[..6] == *mac || frame[..6] == EVERYBODY) {
                            coming.entry(now + 10 * US).or_default().push((who, frame.clone()));
                        }
                    }
                    frames.push((now, frame));
                }
            }
        }
        if connected.last().is_some_and(|(_, was)| *was) != bridge.outputs().connected {
            connected.push((now, bridge.outputs().connected));
        }
    }
    Seen { serial: seen, hosts, connected, outputs: bridge.outputs(), frames }
}

/// Bytes that do not repeat soon.
fn bytes(length: usize, luck: u64) -> Vec<u8> {
    let mut x = luck + 1;
    let next = |_| {
        x = x.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
        (x >> 56) as u8
    };
    (0..length).map(next).collect()
}
/// The data on the serial cable as it is there: pieces of `size` bytes, one each `between`.
fn pieces(from: u64, between: u64, size: usize, data: &[u8]) -> Vec<(u64, Do)> {
    data.chunks(size).enumerate().map(|(k, piece)| (from + k as u64 * between, Do::Serial(piece.to_vec(), None))).collect()
}
fn play_sorted(make: MakeBridge, spec: &Spec, mut list: Vec<(u64, Do)>, end: u64) -> Seen {
    list.sort_by_key(|(at, _)| *at);
    play(make, spec, &list, end)
}
fn hello() -> Vec<u8> {
    b"hello".to_vec()
}

// ---- Packing, seen with UDP ------------------------------------------------------------------------------------------------------------------------------------

/// 100 bytes at 115,200 baud: the last one ends at 1,000 bits * 10^9 / 115,200 = 8,680,555 ns and is there 1,000 ns later. One datagram in that instant, also
/// when the cable cuts the run in three. The bytes wait for the end of the run, and not for more.
fn one_run_is_one_datagram(make: MakeBridge) {
    let data = bytes(100, 1);
    let there = 8_681_555;
    let good = [(there, HOSTS[0].0, data.clone())];
    let seen = play(make, &bridge("udp"), &[(0, Do::Meet(0)), (there, Do::Serial(data.clone(), None))], S);
    assert_eq!(seen.datagrams(), good);
    let (a, b) = (2_778_777, 5_556_555);
    let list =
        [(0, Do::Meet(0)), (a, Do::Serial(data[..32].to_vec(), Some(b))), (b, Do::Serial(data[32..64].to_vec(), Some(there))), (there, Do::Serial(data[64..].to_vec(), None))];
    let seen = play(make, &bridge("udp"), &list, S);
    assert_eq!(seen.datagrams(), good);
    assert_eq!(seen.hosts[0].datagrams, [(there + 10 * US, data)]);
}

/// A run is announced to go on, and the rest never comes, because it was lost. At the announced moment it is over, and the datagram leaves then.
fn a_run_that_stops(make: MakeBridge) {
    let seen = play(make, &bridge("udp"), &[(0, Do::Meet(0)), (S, Do::Serial(hello(), Some(S + 3 * MS)))], 10 * S);
    let said = seen.datagrams();
    let [(at, _, data)] = &said[..] else { panic!("one datagram: {said:?}") };
    assert!((S + 3 * MS..=S + 3 * MS + US).contains(at) && *data == hello(), "{said:?}");
}

/// A gap of 2 ms: what comes within 2 ms of the last byte still belongs to it. The time begins anew with each byte. A run that goes on is no pause, also when its
/// pieces are 5 ms apart.
fn a_pause_closes_a_packet(make: MakeBridge) {
    let spec = Spec { pack_gap: 2 * MS, ..bridge("udp") };
    let say = |at: u64, text: &str| (at, Do::Serial(text.into(), None));
    let more = |at: u64, text: &str| (at, Do::Serial(text.into(), Some(at + 5 * MS)));
    let list = [
        (0, Do::Meet(0)),
        say(S, "a"),
        say(S + 1_500 * US, "b"),
        say(S + 3_000 * US, "c"),
        say(S + 5_500 * US, "d"),
        more(2 * S, "e"),
        more(2 * S + 5 * MS, "f"),
        say(2 * S + 10 * MS, "g"),
    ];
    let said: Vec<_> = play(make, &spec, &list, 10 * S).datagrams().into_iter().map(|(at, _, data)| (at, String::from_utf8(data).unwrap())).collect();
    assert_eq!(said, [(S + 5 * MS, "abc".into()), (S + 7_500 * US, "d".into()), (2 * S + 12 * MS, "efg".into())]);
}

/// `pack_size` bytes close a packet at once. What is left waits for the pause.
fn enough_bytes_close_a_packet(make: MakeBridge) {
    let data = bytes(250, 2);
    for (gap, rest) in [(0, S), (5 * MS, S + 5 * MS)] {
        let spec = Spec { pack_size: 100, pack_gap: gap, ..bridge("udp") };
        let said: Vec<_> = play(make, &spec, &[(0, Do::Meet(0)), (S, Do::Serial(data.clone(), None))], 10 * S).datagrams();
        let good = [(S, &data[..100]), (S, &data[100..200]), (rest, &data[200..])].map(|(at, data)| (at, HOSTS[0].0, data.to_vec()));
        assert_eq!(said, good);
    }
}

// ---- UDP ---------------------------------------------------------------------------------------------------------------------------------------------------------

/// Without `remote` the bytes go to whoever wrote last. As long as nobody has written they are dropped and counted.
fn to_whoever_wrote_last(make: MakeBridge) {
    let list = [
        (0, Do::Meet(0)),
        (0, Do::Meet(1)),
        (S, Do::Serial(hello(), None)),
        (2 * S, Do::Datagram(0, b"first".to_vec())),
        (3 * S, Do::Serial(b"to the first".to_vec(), None)),
        (4 * S, Do::Datagram(1, b"second".to_vec())),
        (5 * S, Do::Serial(b"to the second".to_vec(), None)),
    ];
    let seen = play(make, &Spec { remote: "", ..bridge("udp") }, &list, 10 * S);
    assert_eq!(seen.out(), b"firstsecond");
    let heard = |who: usize| seen.hosts[who].datagrams.iter().map(|(_, data)| data.clone()).collect::<Vec<_>>();
    assert_eq!((heard(0), heard(1)), (vec![b"to the first".to_vec()], vec![b"to the second".to_vec()]));
    assert_eq!((seen.outputs.eth_dropped, seen.outputs.serial_dropped), (5, 0));
}

/// Three datagrams of 1,000 bytes at once, and room for 2,048: the third one is dropped whole, and counted at the serial port. 2,000 bytes take 174 ms at 115,200
/// baud, so later there is room again.
fn a_datagram_that_does_not_fit(make: MakeBridge) {
    let data: Vec<_> = (0..4).map(|luck| bytes(1_000, luck)).collect();
    let mut list: Vec<_> = data[..3].iter().map(|data| (S, Do::Datagram(0, data.clone()))).collect();
    list.insert(0, (0, Do::Meet(0)));
    list.push((2 * S, Do::Datagram(0, data[3].clone())));
    let seen = play(make, &bridge("udp"), &list, 10 * S);
    assert_eq!(seen.out(), [&data[0][..], &data[1], &data[3]].concat());
    assert_eq!((seen.outputs.eth_dropped, seen.outputs.serial_dropped), (0, 1_000));
}

/// The computer is switched off, and the bridge cannot find it. 30 packets of 100 bytes come, and `buffer` holds 2,048: the first ones wait and arrive when it is
/// there again, the newer ones are dropped and counted. One packet of play, because one may be on its way inside the block.
fn what_waits_for_an_absent_computer(make: MakeBridge) {
    let data = bytes(3_000, 3);
    let mut list = vec![(0, Do::Power(0, false)), (20 * S, Do::Power(0, true)), (20 * S + MS, Do::Meet(0))];
    list.extend(pieces(S, 100 * MS, 100, &data));
    list.extend(pieces(30 * S, 100 * MS, 100, b"and then"));
    let seen = play_sorted(make, &bridge("udp"), list, 60 * S);
    let heard: Vec<u8> = seen.hosts[0].datagrams.iter().flat_map(|(_, data)| data.clone()).collect();
    let (old, new) = heard.split_at(heard.len() - 8);
    assert!(data.starts_with(old) && new == b"and then");
    assert!((1_900..=2_200).contains(&old.len()), "{} bytes waited", old.len());
    assert_eq!(seen.outputs.eth_dropped, 3_000 - old.len());
}

/// With a `remote` the bytes of the serial side go there and nowhere else. What somebody else writes is given to the serial side all the same.
fn somebody_else_writes(make: MakeBridge) {
    let list = [
        (0, Do::Meet(0)),
        (0, Do::Meet(1)),
        (S, Do::Datagram(1, b"stranger".to_vec())),
        (2 * S, Do::Serial(b"to the remote".to_vec(), None)),
        (3 * S, Do::Datagram(0, b"friend".to_vec())),
        (4 * S, Do::Datagram(1, b"again".to_vec())),
        (5 * S, Do::Serial(b"and more".to_vec(), None)),
    ];
    let seen = play(make, &bridge("udp"), &list, 10 * S);
    assert_eq!(seen.out(), b"strangerfriendagain");
    let heard = |who: usize| seen.hosts[who].datagrams.iter().map(|(_, data)| data.clone()).collect::<Vec<_>>();
    assert_eq!((heard(0), heard(1)), (vec![b"to the remote".to_vec(), b"and more".to_vec()], vec![]));
    assert_eq!(seen.outputs, Outputs::default());
}

// ---- tcp-server ----------------------------------------------------------------------------------------------------------------------------------------------------

/// A client comes, both sides speak, it closes. Before and after it there is nobody, so the bytes of the serial side are dropped and counted, and the next client
/// does not get them.
fn one_client_after_the_other(make: MakeBridge) {
    let list = [
        (S, Do::Serial(b"nobody".to_vec(), None)),
        (2 * S, Do::Connect(0)),
        (3 * S, Do::Serial(b"to the client".to_vec(), None)),
        (4 * S, Do::Write(0, b"to the cable".to_vec())),
        (5 * S, Do::Close(0)),
        (6 * S, Do::Serial(b"nobody again".to_vec(), None)),
        (7 * S, Do::Connect(1)),
        (8 * S, Do::Serial(b"to the next".to_vec(), None)),
    ];
    let seen = play(make, &bridge("tcp-server"), &list, 20 * S);
    assert_eq!(seen.out(), b"to the cable");
    assert_eq!((seen.hosts[0].talks[0].all(), seen.hosts[1].talks[0].all()), (b"to the client".to_vec(), b"to the next".to_vec()));
    assert!(seen.hosts[0].talks[0].over.is_some_and(|at| at < 6 * S), "the bridge closes too");
    assert_eq!(seen.connected.iter().map(|(at, yes)| (at / S, *yes)).collect::<Vec<_>>(), [(2, true), (5, false), (7, true)]);
    assert_eq!((seen.outputs.eth_dropped, seen.outputs.serial_dropped), (18, 0));
}

/// 200,000 bytes each way at the same time, at 1,000,000 baud. TCP slows the computer down to the speed of the cable, so nothing is dropped.
fn many_bytes_both_ways(make: MakeBridge) {
    let data = [bytes(200_000, 1), bytes(200_000, 2)];
    let mut list = vec![(0, Do::Connect(0)), (S, Do::Write(0, data[0].clone()))];
    list.extend(pieces(S, MS, 100, &data[1]));
    let seen = play_sorted(make, &Spec { baud: 1_000_000, ..bridge("tcp-server") }, list, 60 * S);
    assert!(seen.out() == data[0], "{} of 200,000 bytes at the cable", seen.out().len());
    assert!(seen.hosts[0].talks[0].all() == data[1], "{} of 200,000 bytes at the computer", seen.hosts[0].talks[0].all().len());
    assert_eq!((seen.outputs.eth_dropped, seen.outputs.serial_dropped), (0, 0));
    // 200,000 bytes of 10 bits take 2 s
    assert!(seen.serial.last().unwrap().2 < 5 * S, "it took {} ms", seen.serial.last().unwrap().2 / MS);
}

/// The client writes 5,000 bytes and closes. They need 434 ms on the cable, and `buffer` holds 2,048. All of them get there.
fn what_was_written_before_the_end(make: MakeBridge) {
    let data = bytes(5_000, 1);
    let seen = play(make, &bridge("tcp-server"), &[(S, Do::Connect(0)), (2 * S, Do::Write(0, data.clone())), (2 * S, Do::Close(0))], 20 * S);
    assert!(seen.out() == data, "{} of 5,000 bytes", seen.out().len());
    assert_eq!(seen.outputs, Outputs::default());
}

/// A second client comes while one is there. `replaces`: the first one is ended, and from then on only the second one is served. `refused`: the other way round.
fn a_second_client(make: MakeBridge) {
    for (new_client, loser) in [("replaces", 0), ("refused", 1)] {
        let list = [
            (S, Do::Connect(0)),
            (2 * S, Do::Serial(b"early".to_vec(), None)),
            (3 * S, Do::Connect(1)),
            (4 * S, Do::Serial(b"late".to_vec(), None)),
            (5 * S, Do::Write(1 - loser, b"still here".to_vec())),
        ];
        let seen = play(make, &Spec { new_client, ..bridge("tcp-server") }, &list, 50 * S);
        let talk = |who: usize| &seen.hosts[who].talks[0];
        assert!(talk(loser).over.is_some_and(|at| (3 * S..4 * S).contains(&at)) && talk(1 - loser).over.is_none(), "{new_client}");
        let good = if loser == 0 { ["early", "late"] } else { ["earlylate", ""] };
        assert_eq!([0, 1].map(|who| String::from_utf8(talk(who).all()).unwrap()), good, "{new_client}");
        assert_eq!((seen.out(), seen.outputs.connected), (b"still here".to_vec(), true), "{new_client}");
    }
}

/// What the serial side says from 2 s on: nothing, or 20 bytes each second.
fn busy_or_not(busy: bool) -> Vec<(u64, Do)> {
    let count = if busy { 120 } else { 0 };
    (0..count).map(|k| (2 * S + k * S + 300 * MS, Do::Serial(vec![k as u8; 20], None))).collect()
}

/// The client loses its power at 10 s and comes back at 12 s. It says nothing about it, so for the bridge it is still there. From 13 s on it tries every 5 s. With
/// `replaces` it gets in at once; with `refused` at the latest when 60 s have passed since its last word, so with the first try after 70 s. It may be earlier: the
/// bridge asks or repeats something, and the computer answers that it knows no such connection. Both with a silent and with a busy serial side.
fn a_client_that_loses_power(make: MakeBridge) {
    for (new_client, latest) in [("replaces", 15 * S), ("refused", 77 * S)] {
        for busy in [false, true] {
            let mut list = vec![(S, Do::Connect(0)), (9 * S, Do::Write(0, hello())), (10 * S, Do::Power(0, false)), (12 * S, Do::Power(0, true))];
            // One try is enough if it gets in at once; more of them would replace each other
            list.extend((0..if new_client == "replaces" { 1 } else { 20 }).map(|k| ((13 + 5 * k) * S, Do::Connect(0))));
            list.extend(busy_or_not(busy));
            list.push((130 * S, Do::Serial(b"good".to_vec(), None)));
            let seen = play_sorted(make, &Spec { new_client, ..bridge("tcp-server") }, list, 140 * S);
            let case = format!("{new_client}, busy: {busy}");
            let inside: Vec<_> = seen.hosts[0].talks.iter().filter(|talk| talk.all().ends_with(b"good")).collect();
            let [talk] = inside[..] else { panic!("{case}: it never got in") };
            assert!(talk.opened.unwrap() < latest, "{case}: it got in at {} ms", talk.opened.unwrap() / MS);
        }
    }
}

/// The client loses its power at 10 s and stays away. 60 s after its last word the bridge ends the connection, and with `refused` another computer, which tries
/// every 5 s, gets in then and not before. Its last word may be a confirmation shortly before 10 s. Both with a silent and with a busy serial side.
fn a_client_that_stays_away(make: MakeBridge) {
    for busy in [false, true] {
        let mut list = vec![(S, Do::Connect(0)), (9 * S + 500 * MS, Do::Write(0, hello())), (10 * S, Do::Power(0, false))];
        list.extend((0..20).map(|k| ((13 + 5 * k) * S, Do::Connect(1))));
        list.extend(busy_or_not(busy));
        list.push((130 * S, Do::Serial(b"good".to_vec(), None)));
        let seen = play_sorted(make, &Spec { new_client: "refused", ..bridge("tcp-server") }, list, 140 * S);
        let inside: Vec<_> = seen.hosts[1].talks.iter().filter(|talk| talk.all().ends_with(b"good")).collect();
        let [talk] = inside[..] else { panic!("busy: {busy}: it never got in") };
        assert!((69 * S..77 * S).contains(&talk.opened.unwrap()), "busy: {busy}: it got in at {} ms", talk.opened.unwrap() / MS);
        let ended = seen.connected.iter().find(|(_, yes)| !yes).unwrap().0;
        assert!((69 * S + 500 * MS..=71 * S).contains(&ended), "busy: {busy}: it ended at {} ms", ended / MS);
    }
}

/// A client that is alive and has nothing to say stays, here for 10 minutes. The bridge asks in the last half of the 60 s, not before, and not often.
fn a_silent_client_stays(make: MakeBridge) {
    let list = [(S, Do::Connect(0)), (2 * S, Do::Write(0, hello())), (600 * S, Do::Serial(b"still there".to_vec(), None)), (601 * S, Do::Write(0, hello()))];
    let seen = play(make, &bridge("tcp-server"), &list, 610 * S);
    assert_eq!((seen.out(), seen.hosts[0].talks[0].all()), (b"hellohello".to_vec(), b"still there".to_vec()));
    assert_eq!((seen.connected.len(), seen.hosts[0].talks[0].over), (1, None));
    let asked: Vec<u64> = seen.frames.iter().map(|(at, _)| *at).filter(|at| (3 * S..600 * S).contains(at)).collect();
    assert!((32 * S..62 * S).contains(&asked[0]), "it asks first at {} ms", asked[0] / MS);
    assert!(asked.len() < 200, "{} frames in 10 minutes", asked.len());
}

/// The cable is cut from 10 s to 30 s, and the serial side goes on with 10,000 bytes a second. Before the cut, and for 2,000 bytes after it, everything arrives. Then
/// the bridge is full, and newer bytes are dropped: 200,000 bytes come in the cut, more than any block holds. After the repair it takes at most 12 s until all goes
/// on. Each byte arrives once or is counted, and the order stays.
fn a_cut_of_the_network(make: MakeBridge) {
    let data = bytes(440_000, 5);
    let mut list = vec![(0, Do::Connect(0)), (10 * S, Do::Cable(false)), (30 * S, Do::Cable(true))];
    list.extend(pieces(S, 100 * MS, 1_000, &data));
    let seen = play_sorted(make, &bridge("tcp-server"), list, 100 * S);
    let heard = seen.hosts[0].talks[0].all();
    assert_eq!((heard.len() + seen.outputs.eth_dropped, seen.outputs.serial_dropped), (440_000, 0));
    let mut rest = data.iter();
    assert!(heard.iter().all(|byte| rest.any(|one| one == byte)), "another order, or bytes that nobody sent");
    assert!(heard.starts_with(&data[..92_000]), "what waited is lost");
    assert!(seen.outputs.eth_dropped > 0, "it has room without end");
    // The piece before the last one that came before the data went on. It was full long before, and the new bytes are dropped, not the old ones
    let on = seen.hosts[0].talks[0].heard.iter().find(|(at, _)| *at > 30 * S).unwrap().0;
    let piece = ((on - S) / (100 * MS) - 1) as usize * 1_000;
    let late = &data[piece..piece + 20];
    assert!(!heard.windows(20).any(|some| some == late), "it drops old bytes for new ones");
    assert!(heard.ends_with(&data[412_000..]), "it does not go on");
}

/// The setting limits what is kept in a cut, whatever the network block holds itself. The cable is cut at 10 s, and 5,000 bytes come after it, in pieces of 100.
/// With room for 2,048 the first 20 pieces are kept, and perhaps 48 bytes of the next one. With room for 10,000 all of them are kept.
fn the_buffer_limits_what_a_cut_keeps(make: MakeBridge) {
    let data = bytes(5_000, 6);
    for (buffer, kept) in [(2_048, 2_000..=2_048), (10_000, 5_000..=5_000)] {
        let mut list = vec![(S, Do::Connect(0)), (10 * S, Do::Cable(false)), (30 * S, Do::Cable(true))];
        list.extend(pieces(11 * S, 10 * MS, 100, &data));
        let seen = play_sorted(make, &Spec { buffer, ..bridge("tcp-server") }, list, 60 * S);
        let heard = seen.hosts[0].talks[0].all();
        assert!(data.starts_with(&heard) && kept.contains(&heard.len()), "{} bytes were kept, with room for {buffer}", heard.len());
        assert_eq!((seen.outputs.eth_dropped, seen.outputs.connected), (5_000 - heard.len(), true));
    }
}

/// The client loses its power, and 100 bytes come that it never confirms. They are counted when the connection ends: after 60 s without a word, or when the next
/// client replaces it. The next client does not get them, and what the first one had confirmed is not counted.
fn what_a_broken_connection_loses(make: MakeBridge) {
    for next in [80 * S, 13 * S] {
        let list = [
            (S, Do::Connect(0)),
            (2 * S, Do::Serial(hello(), None)),
            (10 * S, Do::Power(0, false)),
            (11 * S, Do::Serial(bytes(100, 7), None)),
            (next, Do::Connect(1)),
            (next + S, Do::Serial(b"good".to_vec(), None)),
        ];
        let seen = play(make, &bridge("tcp-server"), &list, 100 * S);
        assert_eq!((seen.hosts[0].talks[0].all(), seen.hosts[1].talks[0].all()), (hello(), b"good".to_vec()));
        assert_eq!((seen.outputs.eth_dropped, seen.outputs.serial_dropped), (100, 0), "the next one came at {} s", next / S);
    }
}

// ---- tcp-client ----------------------------------------------------------------------------------------------------------------------------------------------------

/// It connects at the start. The computer closes, and 1 s later the bridge is there again.
fn it_calls_and_calls_again(make: MakeBridge) {
    let list = [(0, Do::Listen(0)), (S, Do::Serial(b"one".to_vec(), None)), (2 * S, Do::Write(0, hello())), (3 * S, Do::Close(0)), (6 * S, Do::Serial(b"two".to_vec(), None))];
    let seen = play(make, &bridge("tcp-client"), &list, 10 * S);
    let talks: Vec<_> = seen.hosts[0].talks.iter().filter(|talk| talk.opened.is_some()).collect();
    let [first, second] = talks[..] else { panic!("{} connections", talks.len()) };
    assert_eq!((first.all(), second.all(), seen.out()), (b"one".to_vec(), b"two".to_vec(), hello()));
    assert!(first.opened.unwrap() < 10 * MS, "at the start");
    assert!((4 * S..4 * S + 20 * MS).contains(&second.opened.unwrap()), "again at {} ms", second.opened.unwrap() / MS);
    assert_eq!(seen.connected.iter().map(|(at, yes)| (at / S, *yes)).collect::<Vec<_>>(), [(0, true), (3, false), (4, true)]);
}

/// Nobody listens, so each call ends with a reset, and the next one comes 1 s later. When somebody listens, it gets in.
fn it_calls_until_somebody_listens(make: MakeBridge) {
    let seen = play(make, &bridge("tcp-client"), &[(10 * S + 500 * MS, Do::Listen(0))], 20 * S);
    let calls: Vec<u64> = seen.frames.iter().filter(|(_, frame)| packet_in(frame).is_some_and(|p| p[9] == TCP && p[33] == SYN)).map(|(at, _)| *at).collect();
    assert_eq!(calls.len(), 12, "at 0 to 11 s: {calls:?}");
    assert!(calls.windows(2).all(|two| (S..=S + 10 * MS).contains(&(two[1] - two[0]))), "{calls:?}");
    assert_eq!((seen.connected.len(), seen.outputs.connected), (1, true));
}

/// Nobody listens until 5 s, so what the serial side says at 2 s is dropped and counted, and the server does not get it later.
fn nobody_to_tell(make: MakeBridge) {
    let list = [(2 * S, Do::Serial(b"nobody".to_vec(), None)), (5 * S, Do::Listen(0)), (8 * S, Do::Serial(hello(), None))];
    let seen = play(make, &bridge("tcp-client"), &list, 10 * S);
    let heard: Vec<u8> = seen.hosts[0].talks.iter().flat_map(Talk::all).collect();
    assert_eq!((heard, seen.outputs.eth_dropped), (hello(), 6));
}

/// The server loses its power at 10 s, and its last word was shortly before. 60 s later the bridge ends the connection, and 1 s after that it calls again: with an
/// opening, or with the question for the station. The server is back at 75 s and gets the next call. Both with a silent and with a busy serial side.
fn a_server_that_vanishes(make: MakeBridge) {
    for busy in [false, true] {
        let mut list = vec![(0, Do::Listen(0)), (9 * S + 500 * MS, Do::Write(0, hello())), (10 * S, Do::Power(0, false)), (75 * S, Do::Power(0, true)), (75 * S, Do::Listen(0))];
        list.extend(busy_or_not(busy));
        let seen = play_sorted(make, &bridge("tcp-client"), list, 140 * S);
        let [(_, true), (ended, false), (again, true)] = seen.connected[..] else { panic!("busy: {busy}: {:?}", seen.connected) };
        assert!((69 * S + 500 * MS..=71 * S).contains(&ended), "busy: {busy}: it ended at {} ms", ended / MS);
        let call = |frame: &[u8]| matches!(read_arp(frame), Some((true, ..))) || packet_in(frame).is_some_and(|p| p[9] == TCP && p[33] == SYN);
        let first = seen.frames.iter().find(|(at, frame)| *at > ended && call(frame)).unwrap().0;
        assert!((ended + S..=ended + S + 20 * MS).contains(&first), "busy: {busy}: it calls {} ms later", (first - ended) / MS);
        assert!((75 * S..90 * S).contains(&again), "busy: {busy}: it is there again at {} ms", again / MS);
    }
}

/// The computer is off at the start, and comes at 30 s. The bridge finds it within 3 s, if it asks for it about once a second.
fn it_calls_until_somebody_is_there(make: MakeBridge) {
    let list = [(0, Do::Power(0, false)), (30 * S, Do::Power(0, true)), (30 * S, Do::Listen(0))];
    let seen = play(make, &bridge("tcp-client"), &list, 40 * S);
    assert!(matches!(seen.connected[..], [(at, true)] if (30 * S..33 * S).contains(&at)), "{:?}", seen.connected);
}

// ---- Settings --------------------------------------------------------------------------------------------------------------------------------------------------------

/// Refused before the run, each with a sentence that names what is wrong, or what to use in its place.
fn refused_settings(make: MakeBridge) {
    let server = || bridge("tcp-server");
    let mut list = vec![
        (Spec { send_queue: Some(1_000), ..server() }, "buffer"),
        (Spec { receive_buffer: Some(1_000), ..server() }, "buffer"),
        (Spec { address: None, ..server() }, "address"),
    ];
    for remote in ["", "somewhere", "192.168.7.10", "192.168.7.10:", "192.168.7.10:99999", "192.168.7.300:14550", "192.168.7.10:0"] {
        list.push((Spec { remote, ..bridge("tcp-client") }, "remote"));
        if !remote.is_empty() {
            list.push((Spec { remote, ..bridge("udp") }, "remote"));
        }
    }
    for (spec, word) in list {
        let why = make(&spec).err().unwrap_or_else(|| panic!("taken: {spec:?}"));
        assert!(why.contains(word), "{why:?} does not name {word}");
    }
}

// ---- The list, and the test of the tests -----------------------------------------------------------------------------------------------------------------------------

m4_checks![
    one_run_is_one_datagram,
    a_run_that_stops,
    a_pause_closes_a_packet,
    enough_bytes_close_a_packet,
    to_whoever_wrote_last,
    a_datagram_that_does_not_fit,
    what_waits_for_an_absent_computer,
    somebody_else_writes,
    one_client_after_the_other,
    many_bytes_both_ways,
    what_was_written_before_the_end,
    a_second_client,
    a_client_that_loses_power,
    a_client_that_stays_away,
    a_silent_client_stays,
    a_cut_of_the_network,
    the_buffer_limits_what_a_cut_keeps,
    what_a_broken_connection_loses,
    it_calls_and_calls_again,
    it_calls_until_somebody_listens,
    nobody_to_tell,
    a_server_that_vanishes,
    it_calls_until_somebody_is_there,
    refused_settings,
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    EachPieceAlone,
    HangsOnALostPiece,
    NoGap,
    GapFromTheFirstByte,
    PiecesAreAPause,
    NoSize,
    WaitsWithFullOnes,
    ToWhoeverWroteFirst,
    SilentWithoutPartner,
    CutsADatagram,
    CountsNoDatagram,
    NoLimit,
    DropsTheOldest,
    WaitsWithoutEnd,
    CountsNoBytes,
    DropsWhatTcpBrings,
    KeepsForTheNext,
    OneClientEver,
    ListensOnlyAlone,
    StaysConnected,
    LosesTheRest,
    AlwaysReplaces,
    AlwaysRefuses,
    ServesTheOldOne,
    NoTimeout,
    NeverAsks,
    AsksAllTheTime,
    CallsAtOnce,
    CallsOnce,
    GivesUp,
    TakesOtherKeys,
    TakesAnyRemote,
    TheBlockHasMoreRoom,
    HidesTheUnconfirmed,
    SavesForTheNext,
    DropsStrangers,
    AnswersStrangers,
    TrustsTheServer,
}

/// A small bridge, right or wrong in one way.
struct Model {
    spec: Spec,
    wrong: Wrong,
    ip: Small,
    udp: usize,
    remote: Option<At>,
    last: Option<At>,
    client: Option<usize>,
    spare: Option<usize>,
    served: bool,
    calls: Option<u64>,
    asked: u64,
    collected: Vec<u8>,
    closes: Option<u64>,
    waits: VecDeque<u8>,
    datagrams: VecDeque<(At, Vec<u8>)>,
    /// When the serial cable has sent everything
    free: u64,
    outputs: Outputs,
}
/// An address and a port, `192.168.7.10:14550`.
fn read_remote(text: &str) -> Option<At> {
    let to: std::net::SocketAddrV4 = text.parse().ok()?;
    (to.port() > 0).then(|| (to.ip().octets(), to.port()))
}
fn model(wrong: Wrong, spec: &Spec) -> Result<Box<dyn Bridge>, String> {
    if wrong != Wrong::TakesOtherKeys && (spec.send_queue.is_some() || spec.receive_buffer.is_some()) {
        return Err("a bridge has no send_queue and no receive_buffer: use its setting buffer".into());
    }
    let remote = read_remote(spec.remote);
    let needed = spec.mode == "tcp-client" || (spec.mode == "udp" && !spec.remote.is_empty());
    if remote.is_none() && needed && wrong != Wrong::TakesAnyRemote {
        return Err(format!("the remote {:?} is no address with a port", spec.remote));
    }
    let mut ip = Small::new(Fault::Nothing, &IpSettings { mac: BRIDGE.1, address: spec.address, gateway: None }, 7)?;
    let udp = if spec.mode == "udp" { ip.udp(spec.local_port)? } else { 0 };
    Ok(Box::new(Model {
        spec: spec.clone(),
        wrong,
        ip,
        udp,
        remote,
        last: None,
        client: None,
        spare: None,
        served: false,
        calls: (spec.mode == "tcp-client").then_some(0),
        asked: 0,
        collected: vec![],
        closes: None,
        waits: VecDeque::new(),
        datagrams: VecDeque::new(),
        free: 0,
        outputs: Outputs::default(),
    }))
}
impl Model {
    fn lose(&mut self, bytes: usize) {
        if self.wrong != Wrong::CountsNoBytes {
            self.outputs.eth_dropped += bytes;
        }
    }
    /// How much can still wait for the serial cable.
    fn room(&self, now: u64) -> usize {
        if self.wrong == Wrong::NoLimit {
            return usize::MAX;
        }
        // Rounded up: a byte that has not left whole still waits
        let waits = (self.free.saturating_sub(now) * self.spec.baud).div_ceil(10 * S) as usize;
        self.spec.buffer.saturating_sub(waits)
    }
    fn give_serial(&mut self, now: u64, data: Vec<u8>, out: &mut Vec<Went>) {
        if !data.is_empty() {
            self.free = self.free.max(now) + data.len() as u64 * 10 * S / self.spec.baud;
            out.push(Went::Bytes(data));
        }
    }
    fn close_packet(&mut self, length: usize) {
        let packet: Vec<u8> = self.collected.drain(..length).collect();
        if self.spec.mode == "udp" {
            let to = if self.wrong == Wrong::AnswersStrangers { self.last.or(self.remote) } else { self.remote.or(self.last) };
            let Some(to) = to else {
                if self.wrong != Wrong::SilentWithoutPartner {
                    self.lose(packet.len());
                }
                return;
            };
            let waits: usize = self.datagrams.iter().map(|(_, data)| data.len()).sum();
            self.datagrams.push_back((to, packet));
            if waits + length > self.spec.buffer && self.wrong != Wrong::WaitsWithoutEnd {
                let lost = if self.wrong == Wrong::DropsTheOldest { self.datagrams.pop_front() } else { self.datagrams.pop_back() };
                self.lose(lost.unwrap().1.len());
            }
        } else if self.client.is_none() && self.wrong != Wrong::KeepsForTheNext {
            self.lose(packet.len());
        } else {
            self.waits.extend(packet);
            // Everything that has not safely left
            let sent = match self.client {
                Some(client) if !matches!(self.wrong, Wrong::TheBlockHasMoreRoom | Wrong::DropsTheOldest) => self.ip.unconfirmed(client),
                _ => 0,
            };
            let over = (self.waits.len() + sent).saturating_sub(self.spec.buffer);
            if over > 0 && self.wrong != Wrong::WaitsWithoutEnd {
                if self.wrong == Wrong::DropsTheOldest {
                    self.waits.drain(..over);
                } else {
                    self.waits.truncate(self.waits.len().saturating_sub(over));
                }
                self.lose(over);
            }
        }
    }
    fn take_serial(&mut self, now: u64, data: &[u8], next_by: Option<u64>) {
        let wrong = self.wrong;
        let began = self.collected.is_empty();
        self.collected.extend(data);
        let size = if wrong == Wrong::NoSize { 1_400 } else { self.spec.pack_size };
        while self.collected.len() >= size && wrong != Wrong::WaitsWithFullOnes {
            self.close_packet(size);
        }
        let gap = if wrong == Wrong::NoGap { 0 } else { self.spec.pack_gap };
        let pause = if wrong == Wrong::GapFromTheFirstByte && !began { self.closes } else { Some(now + gap) };
        self.closes = match next_by {
            _ if wrong == Wrong::EachPieceAlone => Some(now),
            Some(_) if wrong == Wrong::HangsOnALostPiece => None,
            Some(next) if wrong != Wrong::PiecesAreAPause || gap == 0 => pause.max(Some(next)),
            _ => pause,
        };
    }
    /// The connection broke: nobody knows whether what was not confirmed has arrived.
    fn broke(&mut self, client: usize) {
        if self.wrong == Wrong::SavesForTheNext {
            return;
        }
        let lost = self.waits.len() + if self.wrong == Wrong::HidesTheUnconfirmed { 0 } else { self.ip.unconfirmed(client) };
        self.waits.clear();
        self.lose(lost);
    }
    fn gone(&mut self, now: u64) {
        self.client = None;
        if self.wrong != Wrong::StaysConnected {
            self.outputs.connected = false;
        }
        if self.wrong != Wrong::KeepsForTheNext {
            self.lose(self.waits.len());
            self.waits.clear();
        }
        if self.spec.mode == "tcp-client" && self.wrong != Wrong::CallsOnce {
            self.calls = Some(if self.wrong == Wrong::CallsAtOnce { now + MS } else { now + S });
        }
    }
    /// Who is there, and who comes.
    fn clients(&mut self, now: u64) {
        if self.spec.mode == "tcp-client" {
            if self.calls.is_some_and(|at| at <= now) {
                self.calls = None;
                self.spare = Some(self.ip.tcp_connect(self.remote.unwrap_or_default()).unwrap());
            }
            if let Some(call) = self.spare {
                match self.ip.tcp_state(call) {
                    State::Waits if self.wrong == Wrong::GivesUp && now >= 10 * S => {
                        self.ip.end(call);
                        self.spare = None;
                    }
                    State::Waits => {}
                    State::Over => {
                        self.spare = None;
                        self.gone(now);
                    }
                    _ => (self.client, self.spare, self.outputs.connected) = (Some(call), None, true),
                }
            }
            return;
        }
        let listens = match self.wrong {
            Wrong::OneClientEver => !self.served,
            Wrong::ListensOnlyAlone => self.client.is_none(),
            _ => true,
        };
        if self.spare.is_none() && listens {
            self.spare = Some(self.ip.tcp_listen(self.spec.local_port).unwrap());
        }
        let Some(new) = self.spare.filter(|new| self.ip.tcp_state(*new) != State::Waits) else { return };
        self.served = true;
        self.spare = (!matches!(self.wrong, Wrong::OneClientEver | Wrong::ListensOnlyAlone)).then(|| self.ip.tcp_listen(self.spec.local_port).unwrap());
        let refuse = match self.wrong {
            Wrong::AlwaysReplaces => false,
            Wrong::AlwaysRefuses => true,
            _ => self.spec.new_client == "refused",
        };
        match self.client {
            Some(_) if self.wrong == Wrong::ServesTheOldOne => {}
            Some(_) if refuse => self.ip.end(new),
            Some(old) => {
                self.broke(old);
                self.ip.end(old);
                self.client = Some(new);
            }
            None => (self.client, self.outputs.connected) = (Some(new), true),
        }
    }
}
impl Bridge for Model {
    fn turn(&mut self, now: u64, came: Vec<Came>) -> (Vec<Went>, Option<u64>) {
        let (wrong, tcp) = (self.wrong, self.spec.mode != "udp");
        let (mut out, mut wake) = (vec![], vec![]);
        for one in came {
            match one {
                Came::Frame(frame) => self.ip.frame(now, &frame),
                Came::Bytes { data, next_by } => self.take_serial(now, &data, next_by),
            }
        }
        if tcp {
            self.clients(now);
        } else {
            while let Some((from, mut data)) = self.ip.udp_receive(self.udp) {
                if wrong == Wrong::DropsStrangers && self.remote.is_some_and(|remote| remote != from) {
                    continue;
                }
                if self.last.is_none() || wrong != Wrong::ToWhoeverWroteFirst {
                    self.last = Some(from);
                }
                let room = self.room(now);
                if data.len() > room {
                    let lost = if wrong == Wrong::CutsADatagram { data.len() - room } else { data.len() };
                    data.truncate(data.len() - lost);
                    self.outputs.serial_dropped += if wrong == Wrong::CountsNoDatagram { 0 } else { lost };
                }
                self.give_serial(now, data, &mut out);
            }
        }
        if self.closes.is_some_and(|at| at <= now) {
            self.closes = None;
            while !self.collected.is_empty() {
                let length = self.collected.len().min(1_400);
                self.close_packet(length);
            }
        }
        wake.extend(self.closes);
        while let Some((to, _)) = self.datagrams.front()
            && self.ip.reaches(to.0)
        {
            let (to, data) = self.datagrams.pop_front().unwrap();
            self.ip.udp_send(self.udp, to, &data);
        }
        if let Some(client) = self.client {
            let room = self.room(now);
            let data = if wrong == Wrong::DropsWhatTcpBrings { usize::MAX } else { room };
            let mut data = self.ip.tcp_read(client, data);
            if data.len() == room {
                wake.push(now.max(self.free) - self.free.saturating_sub(now) / 2 + US);
            }
            self.outputs.serial_dropped += data.len().saturating_sub(room);
            data.truncate(room);
            self.give_serial(now, data, &mut out);
            let taken = self.ip.tcp_write(client, self.waits.make_contiguous());
            self.waits.drain(..taken);
            let heard = self.ip.heard(client);
            let trusts = wrong == Wrong::NoTimeout || (wrong == Wrong::TrustsTheServer && self.spec.mode == "tcp-client");
            let (asks, ends) = (heard + self.spec.idle_timeout / 2, heard + self.spec.idle_timeout);
            let asks = if wrong == Wrong::AsksAllTheTime { heard + S } else { asks };
            if self.ip.tcp_state(client) == State::TheyClosed || (wrong == Wrong::LosesTheRest && self.ip.they_closed(client)) {
                self.ip.close(client);
                self.gone(now);
            } else if self.ip.tcp_state(client) == State::Over {
                self.broke(client);
                self.gone(now);
            } else if now >= ends && !trusts {
                self.broke(client);
                self.ip.end(client);
                self.gone(now);
            } else {
                if now >= asks && now >= self.asked + 5 * S.min(asks - heard) && wrong != Wrong::NeverAsks {
                    self.asked = now;
                    self.ip.ask(client);
                }
                wake.push(asks.max(self.asked + 5 * S.min(asks - heard)));
                wake.extend((!trusts).then_some(ends));
            }
        }
        wake.extend(self.calls);
        let (frames, next) = self.ip.turn(now);
        out.extend(frames.into_iter().map(Went::Frame));
        (out, wake.into_iter().chain(next).filter(|at| *at > now).min())
    }
    fn outputs(&self) -> Outputs {
        self.outputs
    }
}

#[test]
fn every_check_can_be_passed_and_finds_its_wrong_bridge() {
    macro_rules! wrong {
        ($($what:ident: $($check:ident),*;)*) => {
            &[$((Wrong::$what, &[$(stringify!($check)),*])),*]
        };
    }
    let wrong: &[(Wrong, &[&str])] = wrong![
        EachPieceAlone: one_run_is_one_datagram;
        HangsOnALostPiece: a_run_that_stops;
        NoGap: a_pause_closes_a_packet;
        GapFromTheFirstByte: a_pause_closes_a_packet;
        PiecesAreAPause: a_pause_closes_a_packet;
        NoSize: enough_bytes_close_a_packet;
        WaitsWithFullOnes: enough_bytes_close_a_packet;
        ToWhoeverWroteFirst: to_whoever_wrote_last;
        SilentWithoutPartner: to_whoever_wrote_last;
        CutsADatagram: a_datagram_that_does_not_fit;
        CountsNoDatagram: a_datagram_that_does_not_fit;
        NoLimit: a_datagram_that_does_not_fit, many_bytes_both_ways;
        DropsTheOldest: what_waits_for_an_absent_computer, a_cut_of_the_network;
        WaitsWithoutEnd: what_waits_for_an_absent_computer, a_cut_of_the_network;
        CountsNoBytes: what_waits_for_an_absent_computer, one_client_after_the_other, a_cut_of_the_network;
        DropsWhatTcpBrings: many_bytes_both_ways, what_was_written_before_the_end;
        KeepsForTheNext: one_client_after_the_other;
        OneClientEver: one_client_after_the_other;
        ListensOnlyAlone: a_second_client;
        StaysConnected: one_client_after_the_other;
        LosesTheRest: what_was_written_before_the_end;
        AlwaysReplaces: a_second_client;
        AlwaysRefuses: a_second_client, a_client_that_loses_power;
        ServesTheOldOne: a_second_client, a_client_that_loses_power;
        NoTimeout: a_client_that_stays_away;
        NeverAsks: a_silent_client_stays;
        AsksAllTheTime: a_silent_client_stays;
        CallsAtOnce: it_calls_and_calls_again, it_calls_until_somebody_listens;
        CallsOnce: it_calls_and_calls_again, it_calls_until_somebody_listens;
        GivesUp: it_calls_until_somebody_is_there;
        TakesOtherKeys: refused_settings;
        TakesAnyRemote: refused_settings;
        TheBlockHasMoreRoom: the_buffer_limits_what_a_cut_keeps;
        HidesTheUnconfirmed: what_a_broken_connection_loses;
        SavesForTheNext: what_a_broken_connection_loses;
        DropsStrangers: somebody_else_writes;
        AnswersStrangers: somebody_else_writes;
        KeepsForTheNext: nobody_to_tell;
        TrustsTheServer: a_server_that_vanishes;
    ];
    let names: Vec<_> = CHECKS.iter().map(|(name, _)| *name).collect();
    let texts: Vec<_> = wrong.iter().map(|(what, _)| format!("{what:?}")).collect();
    let listed: Vec<_> = wrong.iter().zip(&texts).map(|((_, named), text)| (&text[..], *named)).collect();
    try_all(&names, &listed, &|check, which| {
        let wrong = which.map_or(Wrong::Nothing, |k| wrong[k].0);
        CHECKS[check].1(&move |spec| model(wrong, spec));
    });
}
