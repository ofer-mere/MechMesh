//! Rule tests of the satellite terminal, behaviour `leo-terminal`, and of the gateway on the ground, behaviour `ip-gateway`.
//!
//! - **Both forward:** look at the packet, lower its time to live by one and drop it at 0, make the checksum anew, and find the way: an address of the own network
//!   goes out on the Ethernet, everything else into the service. Never out of the side it came in: that is counted in `turned_away`. Options in the header
//!   stay as they are. A packet for the own address is dropped, a `ping` too.
//! - On the Ethernet they ask for the station first (ARP): at once, after 1 s and after 2 s, and after 3 s they give up. Up to 3 packets for each address wait for
//!   the answer. One more is dropped and counted in `no_neighbour`.
//! - **The gateway translates,** unless `address_translation` is off: what comes from the service gets the gateway's address and a port counted up from 49152. An
//!   entry belongs to the end of the service, the inner address and port, the protocol, and the far address and port. Only that far one may answer; everything
//!   else is counted in `kept_out`. An entry leaves after `idle_timeout` if there is one, and when more than 1,024 are there: the one unused for longest, counted
//!   in `forgotten`. A packet from either side is a use. The entry of a TCP connection that is over stays for 60 s, outside of the 1,024, so that a last packet
//!   that is repeated keeps its port. Pieces of packets cannot be translated: they are dropped and counted in `fragments`.
//!
//! The numbers and names of the networks here are invented.
//!
//! **Not judged, because the rules do not say it:** where packets are counted that waited until it gave up asking, and a packet for the own address; whether a
//! repeated last packet begins the 60 s anew; whether a new conversation takes the port of a connection that is over.

mod m4_tools;

use m4_tools::*;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

// The terminal and the computer behind it
const TERMINAL: Station = ([192, 168, 7, 1], [2, 0, 0, 0, 7, 1]);
const COMPUTER: Station = ([192, 168, 7, 10], [2, 0, 0, 0, 7, 10]);
const CAMERA: Station = ([192, 168, 7, 20], [2, 0, 0, 0, 7, 20]);
// The gateway and the laptop on the ground
const GATEWAY: Station = ([198, 51, 100, 1], [2, 0, 0, 0, 9, 1]);
const LAPTOP: Station = ([198, 51, 100, 2], [2, 0, 0, 0, 9, 2]);
const DESK: Station = ([198, 51, 100, 3], [2, 0, 0, 0, 9, 3]);
const INSIDE: At = (COMPUTER.0, 5000);
const OUTSIDE: At = (LAPTOP.0, 6000);
const FIRST: u16 = 49152;

fn terminal() -> Spec {
    Spec { behaviour: "leo-terminal", mac: TERMINAL.1, address: Some((TERMINAL.0, 24)), address_translation: false, idle_timeout: None }
}
fn gateway() -> Spec {
    Spec { behaviour: "ip-gateway", mac: GATEWAY.1, address: Some((GATEWAY.0, 24)), address_translation: true, idle_timeout: None }
}
fn from_computer(at: u64, packet: &[u8]) -> (u64, Came) {
    (at, Came::Frame(frame(TERMINAL.1, COMPUTER.1, 0x0800, packet)))
}
fn from_laptop(at: u64, packet: &[u8]) -> (u64, Came) {
    (at, Came::Frame(frame(GATEWAY.1, LAPTOP.1, 0x0800, packet)))
}
fn from_sky(at: u64, end: &'static str, packet: &[u8]) -> (u64, Came) {
    (at, Came::Packet(packet.to_vec(), end))
}
/// The terminal, with the computer and the camera on its network.
fn terminal_does(make: Make, list: &[(u64, Came)]) -> Log {
    play(make, &terminal(), &[COMPUTER, CAMERA], list, 1_000 * S)
}
fn gateway_does(make: Make, spec: &Spec, list: &[(u64, Came)]) -> Log {
    play(make, spec, &[LAPTOP, DESK], list, 100_000 * S)
}
/// What the gateway makes of the address of a sender.
fn outer(port: u16) -> At {
    (GATEWAY.0, port)
}
/// The ports that the gateway gave to the packets for the ground, in their order.
fn ports(said: &Log) -> Vec<u16> {
    said.out().iter().map(|(_, _, packet)| port_of(packet)).collect()
}

// ---- Forwarding, at the terminal -------------------------------------------------------------------------------------------------------------------------

/// A whole frame by hand. IP: 20 + 8 + 4 = 32 bytes, number 1, time to live 64, UDP; the words 4500 0020 0001 0000 4011 C0A8 070A C633 6402 add up to 27719,
/// so 771B, and the checksum is 88E4. One less in the time to live: 89E4. UDP: with the addresses, 0011 and 000C the words 1388 1770 000C 7069 6E67 add up
/// to 2FBD8, so FBDA, and the checksum is 0425. The frame is filled up to 60 bytes, and that is no part of the packet. It leaves in the same instant.
fn from_the_computer_into_the_service(make: Make) {
    #[rustfmt::skip]
    let whole = [
        2, 0, 0, 0, 7, 1, 2, 0, 0, 0, 7, 10, 0x08, 0x00,
        0x45, 0, 0, 0x20, 0, 1, 0, 0, 0x40, 0x11, 0x88, 0xE4, 192, 168, 7, 10, 198, 51, 100, 2,
        0x13, 0x88, 0x17, 0x70, 0, 0x0C, 0x04, 0x25, b'p', b'i', b'n', b'g',
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    assert_eq!(frame(TERMINAL.1, COMPUTER.1, 0x0800, &udp(INSIDE, OUTSIDE, 64, b"ping")), whole);
    let mut leaves = whole[14..46].to_vec();
    (leaves[8], leaves[10]) = (0x3F, 0x89);
    let said = terminal_does(make, &[(S, Came::Frame(whole.to_vec()))]);
    assert_eq!(said.packets(), [(S, leaves, None)]);
    assert!(said.frames().is_empty());
}

/// The first packet costs a question. Afterwards the station is known, and the answer comes in the same instant.
fn from_the_service_to_the_computer(make: Make) {
    let said = terminal_does(make, &[from_sky(S, "ground", &udp(OUTSIDE, INSIDE, 62, b"one")), from_sky(2 * S, "ground", &udp(OUTSIDE, INSIDE, 62, b"two"))]);
    assert_eq!(said.questions(), [(S, COMPUTER.0)]);
    let question = said.frames()[0].1;
    assert_eq!((&question[..6], read_arp(question).unwrap().1), (&EVERYBODY[..], TERMINAL));
    let at = |at: u64, data: &[u8]| (at, COMPUTER.1, udp(OUTSIDE, INSIDE, 61, data));
    assert_eq!(said.out(), [at(S + 10 * US, b"one"), at(2 * S, b"two")]);
    assert!(said.packets().is_empty());
}

/// It answers questions for its own address and for no other. Who asks it is known from then on (RFC 826: the pair goes into the table "before the opcode is
/// looked at").
fn who_has_this_address(make: Make) {
    let asks = |at: u64, ip: Ip| (at, Came::Frame(arp(true, COMPUTER, (ip, [0; 6]))));
    let said = terminal_does(make, &[asks(S, CAMERA.0), asks(2 * S, TERMINAL.0), from_sky(3 * S, "ground", &udp(OUTSIDE, INSIDE, 62, b"one"))]);
    let frames = said.frames();
    assert_eq!((frames[0].0, &frames[0].1[..6], read_arp(frames[0].1)), (2 * S, &COMPUTER.1[..], Some((false, TERMINAL, COMPUTER))));
    assert_eq!((said.out(), frames.len()), (vec![(3 * S, COMPUTER.1, udp(OUTSIDE, INSIDE, 61, b"one"))], 2));
}

/// Nobody answers: three questions, at once, after 1 s and after 2 s. 3 s after the first one it gives up: what waited is lost, also if the station speaks then,
/// and a later packet asks again.
fn it_asks_again_and_gives_up(make: Make) {
    let late = ([192, 168, 7, 99], [2, 0, 0, 0, 7, 99]);
    let to = |mark: u8| udp(OUTSIDE, (late.0, 5000), 62, &[mark]);
    let asked = |said: &Log| said.questions().iter().map(|(at, ip)| (*ip == late.0).then_some(*at)).collect::<Option<Vec<u64>>>().unwrap();
    let said = terminal_does(make, &[from_sky(S, "ground", &to(1)), from_sky(60 * S, "ground", &to(2))]);
    assert_eq!((asked(&said), said.out()), (vec![S, 2 * S, 3 * S, 60 * S, 61 * S, 62 * S], vec![]));
    // The player does not know this station, so it speaks only here. Each answer comes 2.9 s after the first question, or 3.1 s
    let speaks = |at: u64| (at, Came::Frame(arp(false, late, TERMINAL)));
    let out = |said: &Log| said.out().iter().map(|(at, _, packet)| (*at, packet[28])).collect::<Vec<_>>();
    let said = terminal_does(make, &[from_sky(S, "ground", &to(1)), from_sky(3 * S + MS, "ground", &to(2)), speaks(3_900 * MS)]);
    assert_eq!((asked(&said), out(&said)), (vec![S, 2 * S, 3 * S], vec![(3_900 * MS, 1), (3_900 * MS, 2)]), "both waited");
    let said = terminal_does(make, &[from_sky(S, "ground", &to(1)), from_sky(4_050 * MS, "ground", &to(2)), speaks(4_100 * MS)]);
    assert_eq!((asked(&said), out(&said)), (vec![S, 2 * S, 3 * S, 4_050 * MS], vec![(4_100 * MS, 2)]), "it had given the first one up");
}

/// When an answer comes, what waits leaves in its order: the first three for each address. The others were dropped and counted, and no address takes the room of
/// another.
fn three_wait_for_each_address(make: Make) {
    let late = ([192, 168, 7, 99], [2, 0, 0, 0, 7, 99]);
    let to = |ip: Ip, mark: u8| udp(OUTSIDE, (ip, 5000), 62, &[mark]);
    let mut list: Vec<_> = (0..5).map(|k| from_sky(S + k, "ground", &to(late.0, k as u8))).collect();
    list.extend([from_sky(S, "ground", &to(CAMERA.0, 50)), (2 * S + MS, Came::Frame(arp(false, late, TERMINAL)))]);
    let said = terminal_does(make, &list);
    let marks = |mac: Mac| said.out().iter().filter(|(_, to, _)| *to == mac).map(|(at, _, packet)| (*at, packet[28])).collect::<Vec<_>>();
    assert_eq!(marks(late.1), [0, 1, 2].map(|mark| (2 * S + MS, mark)));
    assert_eq!(marks(CAMERA.1), [(S + 10 * US, 50)]);
    assert_eq!(said.questions().iter().filter(|(_, ip)| *ip == late.0).map(|(at, _)| *at).collect::<Vec<_>>(), [S, 2 * S]);
    assert_eq!(said.count("no_neighbour"), 2);
    // The gateway has the same rule: four conversations with one computer that is slow to answer
    let slow = ([198, 51, 100, 99], [2, 0, 0, 0, 9, 99]);
    let mut list: Vec<_> = (0..4).map(|k| from_sky(S + u64::from(k), "one", &udp((COMPUTER.0, 5000 + k), (slow.0, 6000), 63, b"x"))).collect();
    list.push((S + MS, Came::Frame(arp(false, slow, GATEWAY))));
    let said = gateway_does(make, &gateway(), &list);
    assert_eq!((ports(&said), said.count("no_neighbour")), (vec![FIRST, FIRST + 1, FIRST + 2], 1));
}

/// Neither of them has a program behind its own address: a `ping` and a UDP packet to it are dropped without an answer, from both sides.
fn for_its_own_address(make: Make) {
    for spec in [terminal(), gateway(), Spec { address_translation: false, ..gateway() }] {
        let me = spec.address.unwrap().0;
        let (near, far) = if spec.behaviour == "leo-terminal" { (COMPUTER, LAPTOP.0) } else { (LAPTOP, COMPUTER.0) };
        let list = [
            (S, Came::Frame(frame(spec.mac, near.1, 0x0800, &ping(true, near.0, me, 64, 7, 1)))),
            (2 * S, Came::Frame(frame(spec.mac, near.1, 0x0800, &udp((near.0, 5000), (me, 53), 64, b"x")))),
            from_sky(3 * S, "one", &ping(true, far, me, 63, 7, 1)),
            from_sky(4 * S, "one", &udp((far, 5000), (me, 53), 63, b"x")),
        ];
        assert_eq!(play(make, &spec, &[COMPUTER, LAPTOP], &list, 1_000 * S).went, [], "{}", spec.behaviour);
    }
}

/// The same packet with four bytes of options in its header, which is now 24 bytes long.
fn with_options(packet: &[u8], options: [u8; 4]) -> Vec<u8> {
    let mut all = [&packet[..20], &options, &packet[20..]].concat();
    (all[0], all[3]) = (0x46, all[3] + 4);
    all[10..12].fill(0);
    let sum = checksum(&[&all[..24]]);
    all[10..12].copy_from_slice(&sum.to_be_bytes());
    all
}

/// Options in the header pass as they are, in both directions. Ports and checksums stand behind them: who looks for them at byte 20 finds the options. Here the
/// options are two that do nothing, one more, and the end of the list (RFC 791: 1, 1, 1, 0), and then the "router alert" of RFC 2113 (148, 4, 0, 0).
fn options_in_the_header(make: Make) {
    for options in [[1, 1, 1, 0], [148, 4, 0, 0]] {
        let with = |packet: Vec<u8>| with_options(&packet, options);
        let said = terminal_does(make, &[from_computer(S, &with(udp(INSIDE, OUTSIDE, 64, b"ping"))), from_sky(2 * S, "ground", &with(udp(OUTSIDE, INSIDE, 62, b"pong")))]);
        assert_eq!(said.packets(), [(S, with(udp(INSIDE, OUTSIDE, 63, b"ping")), None)]);
        assert_eq!(said.out(), [(2 * S + 10 * US, COMPUTER.1, with(udp(OUTSIDE, INSIDE, 61, b"pong")))]);
        let list = [
            from_sky(S, "one", &with(udp(INSIDE, OUTSIDE, 64, b"ping"))),
            from_sky(2 * S, "one", &with(tcp(INSIDE, OUTSIDE, 64, SYN, 5, 0, &[]))),
            from_sky(3 * S, "one", &with(ping(true, COMPUTER.0, LAPTOP.0, 64, 77, 1))),
            from_laptop(4 * S, &with(udp(OUTSIDE, outer(FIRST), 64, b"pong"))),
        ];
        let said = gateway_does(make, &gateway(), &list);
        let out = [udp(outer(FIRST), OUTSIDE, 63, b"ping"), tcp(outer(FIRST + 1), OUTSIDE, 63, SYN, 5, 0, &[]), ping(true, GATEWAY.0, LAPTOP.0, 63, FIRST + 2, 1)].map(with);
        assert_eq!(said.out().into_iter().map(|(_, _, packet)| packet).collect::<Vec<_>>(), out);
        assert_eq!(said.packets(), [(4 * S, with(udp(OUTSIDE, INSIDE, 63, b"pong")), Some("one"))]);
    }
}

/// A time to live of 1 becomes 0: dropped, without a message to the sender. 2 goes on with 1, and 0 is dropped and does not become 255.
fn time_to_live(make: Make) {
    let list: Vec<_> = [0, 1, 2, 255].iter().enumerate().map(|(k, ttl)| from_computer(k as u64 * S, &udp(INSIDE, OUTSIDE, *ttl, b"x"))).collect();
    let said = terminal_does(make, &list);
    assert_eq!(said.packets(), [(2 * S, udp(INSIDE, OUTSIDE, 1, b"x"), None), (3 * S, udp(INSIDE, OUTSIDE, 254, b"x"), None)]);
    assert!(said.frames().is_empty());
}

/// Never out of the side it came in: from the computer to the camera on the same network, and from the service to a network that nobody here has. Otherwise such a
/// packet would travel between terminal and gateway until its time to live ends.
fn never_back(make: Make) {
    let strange = udp(OUTSIDE, ([10, 9, 8, 7], 5000), 62, b"x");
    let said = terminal_does(make, &[from_computer(S, &udp(INSIDE, (CAMERA.0, 5000), 64, b"x")), from_sky(2 * S, "ground", &strange)]);
    assert_eq!((said.went.len(), said.count("turned_away")), (0, 2));
    let said = gateway_does(make, &gateway(), &[from_sky(S, "one", &udp(INSIDE, ([192, 168, 8, 10], 5000), 63, b"x")), from_laptop(2 * S, &udp(OUTSIDE, (DESK.0, 1), 64, b"x"))]);
    assert_eq!((said.went.len(), said.count("turned_away"), said.count("kept_out")), (0, 2, 0));
}

/// A frame for another station, a wrong checksum of the header, another protocol, a packet that is shorter than it says, and one without a whole header.
/// A wrong checksum inside is not its business: the receiver finds it.
fn what_it_does_not_take(make: Make) {
    let good = udp(INSIDE, OUTSIDE, 64, b"ping");
    let with = |at: usize, byte: u8| {
        let mut other = good.clone();
        other[at] = byte;
        other
    };
    let mut longer = ip(UDP, INSIDE.0, OUTSIDE.0, 64, &[0; 60]);
    longer.truncate(50);
    let mut short = [&TERMINAL.1[..], &COMPUTER.1, &[8, 0]].concat();
    short.extend(&good[..12]);
    let to_me = |kind: u16, body: &[u8]| Came::Frame(frame(TERMINAL.1, COMPUTER.1, kind, body));
    let list = [
        Came::Frame(frame(CAMERA.1, COMPUTER.1, 0x0800, &good)),
        to_me(0x0800, &with(11, 0xE5)),
        to_me(0x86DD, &good),
        to_me(0x0800, &longer),
        Came::Frame(short),
        Came::Frame(vec![2, 0, 0]),
        Came::Frame(vec![]),
        Came::Packet(vec![], "ground"),
        Came::Packet(good[..19].to_vec(), "ground"),
    ];
    let said = terminal_does(make, &list.into_iter().enumerate().map(|(k, came)| (k as u64, came)).collect::<Vec<_>>());
    assert_eq!(said.went, []);
    let wrong_inside = with(31, b'G');
    assert_eq!(terminal_does(make, &[from_computer(0, &wrong_inside)]).packets()[0].1[20..], wrong_inside[20..]);
}

/// Pieces of a packet: the terminal passes them on. The gateway cannot translate them, because the later ones have no port numbers: it drops all and counts them.
/// Without translation it passes them on too.
fn pieces(make: Make) {
    let whole = udp(INSIDE, OUTSIDE, 64, &[7; 40]);
    // 24 bytes and the sign "more pieces"; then the rest, which begins at 3 times 8 bytes
    let cut = |ttl: u8| [ip_piece(UDP, INSIDE.0, OUTSIDE.0, ttl, 0x2000, &whole[20..44]), ip_piece(UDP, INSIDE.0, OUTSIDE.0, ttl, 3, &whole[44..])];
    let said = terminal_does(make, &[from_computer(1, &cut(64)[0]), from_computer(2, &cut(64)[1])]);
    assert_eq!(said.packets().into_iter().map(|(_, packet, _)| packet).collect::<Vec<_>>(), cut(63));
    let list = [from_sky(1, "one", &cut(63)[0]), from_sky(2, "one", &cut(63)[1])];
    let said = gateway_does(make, &gateway(), &list);
    assert_eq!((said.out(), said.packets()), (vec![], vec![]));
    assert_eq!(said.count("fragments"), 2);
    assert_eq!(said.count("kept_out") + said.count("turned_away") + said.count("forgotten"), 0);
    let said = gateway_does(make, &Spec { address_translation: false, ..gateway() }, &list);
    assert_eq!(said.out().into_iter().map(|(_, _, packet)| packet).collect::<Vec<_>>(), cut(62));
}

/// A part without an address on its Ethernet port is refused before the run, with a sentence.
fn no_address(make: Make) {
    for spec in [terminal(), gateway()] {
        let Err(why) = make(&Spec { address: None, ..spec }) else { panic!("it is taken without an address") };
        assert!(why.contains(' '), "{why:?} is no sentence");
    }
}

/// Ten thousand frames and packets with changed, missing and added bytes: it goes on, and a good one after them still passes. The player looks at each that leaves.
fn many_broken_frames(make: Make) {
    for (spec, good) in [(terminal(), udp(INSIDE, OUTSIDE, 64, b"ping")), (gateway(), udp(OUTSIDE, outer(FIRST), 64, b"pong"))] {
        let (station, mut luck) = (if spec.behaviour == "leo-terminal" { COMPUTER } else { LAPTOP }, 88172645463325252u64);
        let mut roll = |n: usize| {
            luck ^= luck << 13;
            luck ^= luck >> 7;
            luck ^= luck << 17;
            (luck % n as u64) as usize
        };
        let models = [
            frame(spec.mac, station.1, 0x0800, &good),
            arp(true, station, (spec.address.unwrap().0, [0; 6])),
            frame(spec.mac, station.1, 0x0800, &ping(true, INSIDE.0, LAPTOP.0, 9, 1, 1)),
        ];
        let mut list = vec![];
        for k in 0..10_000u64 {
            let mut bytes = models[roll(3)].clone();
            for _ in 0..roll(4) {
                let at = roll(bytes.len());
                bytes[at] = roll(256) as u8;
            }
            bytes.truncate(if roll(3) == 0 { roll(bytes.len()) } else { bytes.len() });
            list.push((k * US, if roll(2) == 0 || bytes.len() < 14 { Came::Frame(bytes) } else { Came::Packet(bytes[14..].to_vec(), "one") }));
        }
        list.push((100 * S, if spec.behaviour == "leo-terminal" { from_computer(0, &good).1 } else { from_sky(0, "one", &udp(INSIDE, OUTSIDE, 64, b"ping")).1 }));
        let said = play(make, &spec, &[COMPUTER, CAMERA, LAPTOP, DESK], &list, 200 * S);
        assert!(said.went.last().unwrap().0 >= 100 * S, "the last good one did not pass");
    }
}

// ---- Translation, at the gateway ------------------------------------------------------------------------------------------------------------------------

/// By hand, for the packet of the first check when it comes from the service with the time to live 64. IP: the words 4500 0020 0001 0000 3F11 C633 6401 C633 6402
/// add up to 2D89B, so D89D, checksum 2762. UDP: C633 6401 C633 6402 0011 000C C000 1770 000C 7069 6E67 add up to 40AD2, so 0AD6, checksum F529.
/// The answer goes the other way: to the end of the service from which the first packet came.
fn out_and_back(make: Make) {
    #[rustfmt::skip]
    let leaves = [
        0x45, 0, 0, 0x20, 0, 1, 0, 0, 0x3F, 0x11, 0x27, 0x62, 198, 51, 100, 1, 198, 51, 100, 2,
        0xC0, 0x00, 0x17, 0x70, 0, 0x0C, 0xF5, 0x29, b'p', b'i', b'n', b'g',
    ];
    assert_eq!(udp(outer(FIRST), OUTSIDE, 63, b"ping"), leaves);
    let list = [
        from_sky(S, "one", &udp(INSIDE, OUTSIDE, 64, b"ping")),
        from_laptop(2 * S, &udp(OUTSIDE, outer(FIRST), 64, b"pong")),
        from_sky(3 * S, "one", &udp(INSIDE, OUTSIDE, 64, b"again")),
    ];
    let said = gateway_does(make, &gateway(), &list);
    assert_eq!(said.out(), [(S + 10 * US, LAPTOP.1, leaves.to_vec()), (3 * S, LAPTOP.1, udp(outer(FIRST), OUTSIDE, 63, b"again"))]);
    assert_eq!(said.packets(), [(2 * S, udp(OUTSIDE, INSIDE, 63, b"pong"), Some("one"))]);
    assert_eq!((said.count("kept_out"), said.count("turned_away"), said.count("forgotten")), (0, 0, 0));
}

/// Only the far address and port to which a packet was sent may answer, with the same protocol. Another port, another computer, a port that was never given, and
/// a laptop that wants to open a connection to the robot by itself, at the outer or at the inner address: kept out and counted.
fn only_who_was_asked_may_answer(make: Make) {
    let call = |to: At| tcp((LAPTOP.0, 40_000), to, 64, SYN, 1, 0, &[]);
    let refused = [
        udp((LAPTOP.0, 6001), outer(FIRST), 64, b"x"),
        udp((DESK.0, 6000), outer(FIRST), 64, b"x"),
        udp(OUTSIDE, outer(FIRST + 1), 64, b"x"),
        tcp(OUTSIDE, outer(FIRST), 64, ACK, 1, 1, b"x"),
        call((GATEWAY.0, 20_108)),
        call((COMPUTER.0, 20_108)),
    ];
    let mut list = vec![from_sky(S, "one", &udp(INSIDE, OUTSIDE, 63, b"x"))];
    list.extend(refused.iter().enumerate().map(|(k, packet)| from_laptop((2 + k as u64) * S, packet)));
    list.push(from_laptop(20 * S, &udp(OUTSIDE, outer(FIRST), 64, b"good")));
    let said = gateway_does(make, &gateway(), &list);
    assert_eq!((said.packets(), said.count("kept_out")), (vec![(20 * S, udp(OUTSIDE, INSIDE, 63, b"good"), Some("one"))], 6));
    assert_eq!(said.out().len(), 1, "nothing goes back to the laptop");
}

/// The key of an entry has all its parts. Each of these packets differs in one of them from the first one and gets a port of its own, and each answer finds its way:
/// another port inside, another address inside, another robot with the same addresses, another port and another computer far away.
fn nothing_gets_mixed_up(make: Make) {
    let flows: [(&'static str, At, At); 6] = [
        ("one", INSIDE, OUTSIDE),
        ("one", (COMPUTER.0, 5001), OUTSIDE),
        ("one", (CAMERA.0, 5000), OUTSIDE),
        ("two", INSIDE, OUTSIDE),
        ("one", INSIDE, (LAPTOP.0, 6001)),
        ("one", INSIDE, (DESK.0, 6000)),
    ];
    let mut list: Vec<_> = flows.iter().enumerate().map(|(k, (end, from, to))| from_sky((k as u64 + 1) * S, end, &udp(*from, *to, 63, b"x"))).collect();
    list.extend(flows.iter().enumerate().map(|(k, (_, _, to))| from_laptop((k as u64 + 11) * S, &udp(*to, outer(FIRST + k as u16), 64, &[k as u8]))));
    let said = gateway_does(make, &gateway(), &list);
    assert_eq!(ports(&said), (0..6).map(|k| FIRST + k).collect::<Vec<_>>());
    let back: Vec<_> = flows.iter().enumerate().map(|(k, (end, from, to))| ((k as u64 + 11) * S, udp(*to, *from, 63, &[k as u8]), Some(*end))).collect();
    assert_eq!(said.packets(), back);
}

/// A ping has a number in place of a port. It is translated in the same way, and the answer gets its own number back.
fn a_ping(make: Make) {
    let list = [
        from_sky(S, "one", &ping(true, COMPUTER.0, LAPTOP.0, 64, 77, 1)),
        from_sky(2 * S, "two", &ping(true, COMPUTER.0, LAPTOP.0, 64, 77, 1)),
        from_laptop(3 * S, &ping(false, LAPTOP.0, GATEWAY.0, 64, FIRST, 1)),
        from_laptop(4 * S, &ping(false, LAPTOP.0, GATEWAY.0, 64, FIRST + 1, 1)),
        from_laptop(5 * S, &ping(false, DESK.0, GATEWAY.0, 64, FIRST, 1)),
    ];
    let said = gateway_does(make, &gateway(), &list);
    assert_eq!(said.out().into_iter().map(|(_, _, packet)| packet).collect::<Vec<_>>(), [FIRST, FIRST + 1].map(|id| ping(true, GATEWAY.0, LAPTOP.0, 63, id, 1)));
    let back = ping(false, LAPTOP.0, COMPUTER.0, 63, 77, 1);
    assert_eq!((said.packets(), said.count("kept_out")), (vec![(3 * S, back.clone(), Some("one")), (4 * S, back, Some("two"))], 1));
}

/// A UDP packet whose checksum is 0 has none, and that stays so. One whose new checksum would be 0 gets FFFF. A packet that was damaged before must not come out with a
/// good checksum: it is dropped or still wrong.
fn checksums_inside(make: Make) {
    let through = |packet: &[u8]| gateway_does(make, &gateway(), &[from_sky(S, "one", packet)]).out().pop().map(|(_, _, packet)| packet);
    let without = |mut packet: Vec<u8>| {
        packet[26..28].fill(0);
        packet
    };
    assert_eq!(through(&without(udp(INSIDE, OUTSIDE, 64, b"ping"))), Some(without(udp(outer(FIRST), OUTSIDE, 63, b"ping"))));
    // Two bytes that bring the sum to FFFF: what the checksum was with zeros in their place
    let zeros = udp(outer(FIRST), OUTSIDE, 63, &[0, 0]);
    let data = &zeros[26..28];
    let good = udp(outer(FIRST), OUTSIDE, 63, data);
    assert_eq!(good[26..28], [0xFF, 0xFF]);
    assert_eq!(through(&udp(INSIDE, OUTSIDE, 64, data)), Some(good));
    for (mut packet, at) in [(udp(INSIDE, OUTSIDE, 64, b"ping"), 31), (tcp(INSIDE, OUTSIDE, 64, SYN, 5, 0, b"ping"), 43)] {
        packet[at] ^= 1;
        let sound = |p: &[u8]| {
            let length = ((p.len() - 20) as u16).to_be_bytes();
            checksum(&[&p[12..20], &[0, p[9]], &length, &p[20..]]) == 0
        };
        assert!(!sound(&packet) && through(&packet).is_none_or(|packet| !sound(&packet)), "a damaged packet became a good one");
    }
}

/// A connection from the robot to a server on the ground, which ends when both have said that they are done and both have heard it. The last confirmation still
/// passes. Each packet: does it come from the robot, its signs, its number, what it confirms.
const A_CONNECTION: [(bool, u8, u32, u32); 7] = [
    (true, SYN, 100, 0),
    (false, SYN | ACK, 500, 101),
    (true, ACK, 101, 501),
    (true, FIN | ACK, 101, 501),
    (false, ACK, 501, 102),
    (false, FIN | ACK, 501, 102),
    (true, ACK, 102, 502),
];

/// The same packets for the gateway, one each millisecond from `at` on. `outside` is the port that it gives.
fn connection(at: u64, inside: At, outside: u16, packets: &[(bool, u8, u32, u32)]) -> Vec<(u64, Came)> {
    let one = |(k, (robot, flags, seq, ack)): (usize, &(bool, u8, u32, u32))| {
        let at = at + k as u64 * MS;
        if *robot { from_sky(at, "one", &tcp(inside, OUTSIDE, 63, *flags, *seq, *ack, &[])) } else { from_laptop(at, &tcp(OUTSIDE, outer(outside), 64, *flags, *seq, *ack, &[])) }
    };
    packets.iter().enumerate().map(one).collect()
}

/// An entry leaves at the end of its connection. Ten minutes later a packet from the ground is kept out. As long as only one side is done, the other one can go
/// on sending, for hours. A reset from either side ends it too.
fn the_end_of_a_connection(make: Make) {
    let late = |outside: u16| from_laptop(600 * S, &tcp(OUTSIDE, outer(outside), 64, ACK, 501, 102, b"late"));
    let run = |packets: &[(bool, u8, u32, u32)]| {
        let mut list = connection(S, INSIDE, FIRST, packets);
        list.push(late(FIRST));
        gateway_does(make, &gateway(), &list)
    };
    let said = run(&A_CONNECTION);
    assert_eq!(ports(&said), [FIRST; 4], "all packets of the robot, the last one too");
    assert_eq!((said.packets().len(), said.count("kept_out")), (3, 1));
    for half in [&A_CONNECTION[..3], &A_CONNECTION[..5]] {
        let said = run(half);
        assert_eq!((said.packets().last().unwrap().0, said.count("kept_out")), (600 * S, 0));
    }
    for reset in [(true, RST, 101, 0), (false, RST, 501, 0)] {
        let said = run(&[&A_CONNECTION[..3], &[reset]].concat());
        assert_eq!((said.packets().len() + said.out().len(), said.count("kept_out")), (4, 1), "the reset itself passes");
    }
}

/// The last confirmation of the robot was lost, so the ground says again that it is done, and the robot confirms again. Both pass for 60 s, and the robot keeps
/// its port: with a new one the computer on the ground would not know whose packet it is. Later the entry is gone.
fn a_last_packet_again(make: Make) {
    let [done, last] = [A_CONNECTION[5], A_CONNECTION[6]];
    let run = |at: u64| {
        let list = [connection(S, INSIDE, FIRST, &A_CONNECTION), connection(S + at, INSIDE, FIRST, &[done, last])].concat();
        gateway_does(make, &gateway(), &list)
    };
    for at in [S, 59 * S] {
        let said = run(at);
        assert_eq!((ports(&said), said.packets().len(), said.count("kept_out")), (vec![FIRST; 5], 4, 0), "{} s after it", at / S);
    }
    let said = run(61 * S);
    assert_eq!((said.packets().len(), said.count("kept_out")), (3, 1), "a minute is over");
    assert!(ports(&said)[4] != FIRST);
}

/// Connections that are over take no room from the 1,024: with as many conversations that go on, and ten that have just ended, nothing is forgotten. All go on, and
/// a last packet again still has its port.
fn many_entries_and_some_that_are_over(make: Make) {
    let mut list = vec![];
    for k in 0..10u16 {
        list.extend(connection(S + u64::from(k) * 10 * MS, (COMPUTER.0, 10_000 + k), FIRST + k, &A_CONNECTION));
    }
    list.extend((0..1_024).map(|k| from_sky(2 * S + u64::from(k) * MS, "one", &udp((COMPUTER.0, 1_000 + k), OUTSIDE, 63, b"x"))));
    list.extend(connection(10 * S, (COMPUTER.0, 10_000), FIRST, &A_CONNECTION[6..]));
    list.extend([0, 1_023].map(|k| from_laptop(11 * S + u64::from(k), &udp(OUTSIDE, outer(FIRST + 10 + k), 64, b"x"))));
    let said = gateway_does(make, &gateway(), &list);
    assert_eq!((said.count("forgotten"), said.count("kept_out")), (0, 0));
    assert_eq!((said.out().len(), ports(&said).last(), said.packets().len()), (4 * 10 + 1_024 + 1, Some(&FIRST), 3 * 10 + 2));
}

/// Two thousand connections, one each second. Each leaves at its end, so nothing is forgotten, and the first conversation, which goes on, never loses its entry.
fn many_connections(make: Make) {
    let mut list = vec![from_sky(1, "one", &udp(INSIDE, OUTSIDE, 63, b"x"))];
    for k in 0..2_000u16 {
        list.extend(connection((u64::from(k) + 1) * S, (COMPUTER.0, 10_000 + k), FIRST + 1 + k, &A_CONNECTION));
    }
    list.push(from_laptop(3_000 * S, &udp(OUTSIDE, outer(FIRST), 64, b"x")));
    let said = gateway_does(make, &gateway(), &list);
    assert_eq!((said.count("forgotten"), said.count("kept_out"), said.out().len(), said.packets().len()), (0, 0, 1 + 4 * 2_000, 3 * 2_000 + 1));
}

/// With 30 s an entry is gone when it was unused for so long; each packet begins a new time, from inside or from outside. Without a time it stays, also for a day.
fn an_unused_entry(make: Make) {
    let out = |at: u64| from_sky(at, "one", &udp(INSIDE, OUTSIDE, 63, b"x"));
    let back = |at: u64| from_laptop(at, &udp(OUTSIDE, outer(FIRST), 64, b"x"));
    let timed = Spec { idle_timeout: Some(30 * S), ..gateway() };
    for (spec, list, good) in [
        (&timed, vec![out(S), back(31 * S - MS)], (1, 0)),
        (&timed, vec![out(S), back(31 * S + MS)], (0, 1)),
        (&timed, vec![out(S), out(25 * S), back(50 * S)], (1, 0)),
        (&timed, vec![out(S), back(25 * S), back(50 * S), back(75 * S)], (3, 0)),
        (&timed, vec![out(S), back(25 * S), back(56 * S)], (1, 1)),
        (&gateway(), vec![out(S), back(86_400 * S)], (1, 0)),
    ] {
        let said = gateway_does(make, spec, &list);
        assert_eq!((said.packets().len(), said.count("kept_out")), good);
    }
}

/// 1,024 entries have room. The next one takes the place of the one that was unused for longest: not the oldest, when that was used again, and not the second,
/// when something came for it from outside.
fn many_entries(make: Make) {
    let out = |at: u64, k: u16| from_sky(at, "one", &udp((COMPUTER.0, 1_000 + k), OUTSIDE, 63, b"x"));
    let back = |at: u64, k: u16| from_laptop(at, &udp(OUTSIDE, outer(FIRST + k), 64, &k.to_be_bytes()));
    let mut list: Vec<_> = (0..1_024).map(|k| out(S + u64::from(k) * MS, k)).collect();
    list.push(out(10 * S, 0));
    list.push(back(10 * S + 1, 1));
    let said = gateway_does(make, &gateway(), &list);
    assert_eq!((said.count("forgotten"), said.out().len()), (0, 1_025));
    list.extend([out(11 * S, 1_024), back(12 * S, 0), back(13 * S, 1), back(14 * S, 2), back(15 * S, 3), back(16 * S, 1_024)]);
    let said = gateway_does(make, &gateway(), &list);
    assert_eq!((said.count("forgotten"), said.count("kept_out")), (1, 1));
    assert_eq!(said.packets().iter().map(|(at, ..)| at / S).collect::<Vec<_>>(), [10, 12, 13, 15, 16]);
}

/// Above 65535 there is no port. After 17,000 conversations the gateway has begun again at 49152, and it does not give a port away that is still in use: the
/// first conversation, which goes on all the time, keeps its own.
fn many_ports(make: Make) {
    let first = |at: u64| from_sky(at, "one", &udp(INSIDE, OUTSIDE, 63, b"first"));
    let mut list = vec![first(0)];
    for k in 0..17_000u64 {
        list.push(from_sky((k + 1) * MS, "two", &udp((COMPUTER.0, 1_000 + k as u16), OUTSIDE, 63, b"x")));
        if k % 500 == 0 {
            list.push(first((k + 1) * MS + US));
        }
    }
    list.push(from_laptop(20 * S, &udp(OUTSIDE, outer(FIRST), 64, b"x")));
    let said = gateway_does(make, &gateway(), &list);
    let of = |robot: &[u8]| said.out().iter().filter(|(_, _, packet)| &packet[28..] == robot).map(|(_, _, packet)| port_of(packet)).collect::<BTreeSet<_>>();
    assert_eq!(of(b"first"), [FIRST].into());
    let others = of(b"x");
    assert!(!others.contains(&FIRST) && others.iter().all(|port| *port > FIRST), "{:?}", others.first());
    assert_eq!(said.packets(), [(20 * S, udp(OUTSIDE, INSIDE, 63, b"x"), Some("one"))]);
}

/// `address_translation: false`, for users with public addresses: the addresses stay, and the ground can open a connection. The gateway has learned from what came
/// at which end an address is.
fn without_translation(make: Make) {
    let plain = Spec { address_translation: false, ..gateway() };
    let call = |ttl: u8| tcp((LAPTOP.0, 40_000), (CAMERA.0, 80), ttl, SYN, 1, 0, &[]);
    let list = [
        from_sky(S, "one", &udp(INSIDE, OUTSIDE, 63, b"x")),
        from_sky(2 * S, "two", &udp((CAMERA.0, 5000), OUTSIDE, 63, b"y")),
        from_laptop(3 * S, &call(64)),
        from_laptop(4 * S, &udp(OUTSIDE, INSIDE, 64, b"z")),
    ];
    let said = gateway_does(make, &plain, &list);
    assert_eq!(said.out().into_iter().map(|(_, _, packet)| packet).collect::<Vec<_>>(), [udp(INSIDE, OUTSIDE, 62, b"x"), udp((CAMERA.0, 5000), OUTSIDE, 62, b"y")]);
    assert_eq!(said.packets(), [(3 * S, call(63), Some("two")), (4 * S, udp(OUTSIDE, INSIDE, 63, b"z"), Some("one"))]);
}

m4_checks![
    from_the_computer_into_the_service,
    from_the_service_to_the_computer,
    who_has_this_address,
    it_asks_again_and_gives_up,
    three_wait_for_each_address,
    for_its_own_address,
    options_in_the_header,
    time_to_live,
    never_back,
    what_it_does_not_take,
    pieces,
    no_address,
    many_broken_frames,
    out_and_back,
    only_who_was_asked_may_answer,
    nothing_gets_mixed_up,
    a_ping,
    checksums_inside,
    the_end_of_a_connection,
    a_last_packet_again,
    many_connections,
    an_unused_entry,
    many_entries,
    many_entries_and_some_that_are_over,
    many_ports,
    without_translation,
];

// ---- A small terminal and gateway, right or wrong in one way ------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    KeepsTheTimeToLive,
    TimeToLiveOfZero,
    SendsWhatFillsUp,
    ForgetsToAsk,
    AsksEachTime,
    AnswersForAll,
    DoesNotLearn,
    AsksForEver,
    AsksOnce,
    KeepsOnePacket,
    WaitsWithoutEnd,
    OneRoomForAll,
    TurnsRound,
    TurnsRoundInSilence,
    TakesEveryFrame,
    HeaderNotLookedAt,
    LengthNotLookedAt,
    DropsPieces,
    TranslatesPieces,
    PiecesNotCounted,
    TakesNoAddress,
    AnybodyMayAnswer,
    AnyPortMayAnswer,
    KeptOutInSilence,
    ProtocolNotInTheKey,
    EndNotInTheKey,
    FarNotInTheKey,
    InnerAddressNotInTheKey,
    NewPortEachTime,
    PingsPass,
    ChecksumWhereNoneWas,
    ChecksumOfZero,
    MakesItGood,
    EndsWithTheFirstFin,
    EndsBeforeTheLastPacket,
    NeverEnds,
    ResetsPass,
    NoTime,
    TimeFromTheFirst,
    TimeWithoutASetting,
    ForgetsTheOldest,
    TakesNoMore,
    PortsGoOn,
    PortsTwice,
    AlwaysTranslates,
    LearnsNoEnds,
    AsksFourTimes,
    KeepsWhatItGaveUp,
    DropsTheOldest,
    DropsInSilence,
    AnswersPings,
    DropsOptions,
    PortsAtByte20,
    CutsOptions,
    GoneAtTheEnd,
    OverForEver,
    OverTakesRoom,
    OutsideIsNoUse,
}

struct Entry {
    end: String,
    inner: At,
    protocol: u8,
    far: At,
    outer: u16,
    made: u64,
    used: u64,
    /// For the robot and for the far side: the number behind its `FIN`, and whether the other one has confirmed it
    fins: [Option<(u32, bool)>; 2],
    /// Since when the connection is over
    over: Option<u64>,
}
struct Waits {
    packets: VecDeque<Vec<u8>>,
    asked: u32,
    again: u64,
}
struct Router {
    wrong: Wrong,
    mac: Mac,
    me: Ip,
    prefix: u8,
    translates: bool,
    idle: Option<u64>,
    stations: BTreeMap<Ip, Mac>,
    waits: BTreeMap<Ip, Waits>,
    entries: Vec<Entry>,
    next_port: u32,
    ends: BTreeMap<Ip, String>,
    counts: BTreeMap<&'static str, u64>,
    went: Vec<Went>,
}

fn router(wrong: Wrong, spec: &Spec) -> Result<Box<dyn Node>, String> {
    let (me, prefix) = match spec.address {
        None if wrong == Wrong::TakesNoAddress => ([0; 4], 0),
        None => return Err("The Ethernet port needs an address".into()),
        Some(address) => address,
    };
    Ok(Box::new(Router {
        wrong,
        mac: spec.mac,
        me,
        prefix,
        translates: spec.address_translation || (wrong == Wrong::AlwaysTranslates && spec.behaviour == "ip-gateway"),
        idle: spec.idle_timeout.or((wrong == Wrong::TimeWithoutASetting).then_some(65 * S)),
        stations: BTreeMap::new(),
        waits: BTreeMap::new(),
        entries: vec![],
        next_port: u32::from(FIRST),
        ends: BTreeMap::new(),
        counts: ["turned_away", "kept_out", "forgotten", "fragments", "no_neighbour"].map(|name| (name, 0)).into(),
        went: vec![],
    }))
}
fn at<const N: usize>(bytes: &[u8], from: usize) -> [u8; N] {
    bytes[from..from + N].try_into().unwrap()
}
/// Changes two bytes of what a checksum covers, and the checksum with them (RFC 1624, equation 3).
fn change(packet: &mut [u8], place: usize, new: [u8; 2], sum: Option<usize>) {
    let old: [u8; 2] = at(packet, place);
    packet[place..place + 2].copy_from_slice(&new);
    if let Some(sum) = sum {
        let [a, b] = [old, at(packet, sum)].map(|two| (!u16::from_be_bytes(two)).to_be_bytes());
        let good = checksum(&[&b, &a, &new]);
        packet[sum..sum + 2].copy_from_slice(&good.to_be_bytes());
    }
}

impl Router {
    fn count(&mut self, name: &'static str) {
        *self.counts.get_mut(name).unwrap() += 1;
    }
    fn is_mine(&self, ip: Ip) -> bool {
        let net = |ip: Ip| u32::from_be_bytes(ip) >> (32 - u32::from(self.prefix));
        net(ip) == net(self.me)
    }
    fn onto_ethernet(&mut self, now: u64, packet: Vec<u8>) {
        let ip: Ip = at(&packet, 16);
        let known = self.stations.get(&ip).copied().filter(|_| self.wrong != Wrong::AsksEachTime);
        if let Some(mac) = known.or((self.wrong == Wrong::ForgetsToAsk).then_some(EVERYBODY)) {
            self.went.push(Went::Frame(frame(mac, self.mac, 0x0800, &packet)));
            return;
        }
        let room = match self.wrong {
            Wrong::KeepsOnePacket => 1,
            Wrong::WaitsWithoutEnd => usize::MAX,
            _ => 3,
        };
        let waiting = if self.wrong == Wrong::OneRoomForAll { self.waits.values().map(|w| w.packets.len()).sum() } else { self.waits.get(&ip).map_or(0, |w| w.packets.len()) };
        if waiting >= room {
            if self.wrong != Wrong::DropsInSilence {
                self.count("no_neighbour");
            }
            if self.wrong != Wrong::DropsTheOldest {
                return;
            }
            self.waits.get_mut(&ip).unwrap().packets.pop_front();
        }
        let first = !self.waits.contains_key(&ip);
        self.waits.entry(ip).or_insert(Waits { packets: VecDeque::new(), asked: 1, again: now + S }).packets.push_back(packet);
        if first {
            self.went.push(Went::Frame(arp(true, (self.me, self.mac), (ip, [0; 6]))));
        }
    }
    fn on_arp(&mut self, frame: &[u8]) {
        if frame.len() < 42 || frame[14..21] != [0, 1, 8, 0, 6, 4, 0] || !(1..=2).contains(&frame[21]) {
            return;
        }
        let (question, from, to) = read_arp(frame).unwrap();
        let for_me = to.0 == self.me;
        if (for_me && !(question && self.wrong == Wrong::DoesNotLearn)) || self.stations.contains_key(&from.0) {
            self.stations.insert(from.0, from.1);
            for packet in self.waits.remove(&from.0).into_iter().flat_map(|w| w.packets) {
                self.went.push(Went::Frame(m4_tools::frame(from.1, self.mac, 0x0800, &packet)));
            }
        }
        if question && (for_me || self.wrong == Wrong::AnswersForAll) {
            self.went.push(Went::Frame(arp(false, (to.0, self.mac), from)));
        }
    }
    /// `end`: it came from the service, from this end.
    fn forward(&mut self, now: u64, packet: &[u8], end: Option<&str>) {
        if packet.len() < 20 || packet[0] >> 4 != 4 {
            return;
        }
        // The length of the header, with its options
        let head = usize::from(packet[0] & 15) * 4;
        if head < 20 || head > packet.len() || (head > 20 && self.wrong == Wrong::DropsOptions) {
            return;
        }
        let length = usize::from(u16::from_be_bytes(at(packet, 2)));
        if (length > packet.len() && self.wrong != Wrong::LengthNotLookedAt) || length < head {
            return;
        }
        let mut packet = if self.wrong == Wrong::SendsWhatFillsUp { packet.to_vec() } else { packet[..length.min(packet.len())].to_vec() };
        if (checksum(&[&packet[..head]]) != 0 && self.wrong != Wrong::HeaderNotLookedAt) || packet[8] == 0 {
            return;
        }
        if packet[8] == 1 && self.wrong != Wrong::TimeToLiveOfZero {
            return;
        }
        if self.wrong != Wrong::KeepsTheTimeToLive {
            packet[8] -= 1;
        }
        let (from, to): (Ip, Ip) = (at(&packet, 12), at(&packet, 16));
        let mut name = None;
        if to == self.me && self.wrong == Wrong::AnswersPings && packet[9] == ICMP && packet.len() > head + 8 && packet[head] == 8 {
            let answer = ip(ICMP, to, from, 64, &packet[head..]);
            self.went.push(if end.is_some() { Went::Packet { data: answer, to: None } } else { Went::Frame(frame(EVERYBODY, self.mac, 0x0800, &answer)) });
            return;
        }
        let mut head = head;
        if self.wrong == Wrong::CutsOptions && head > 20 {
            packet.drain(20..head);
            let length = (packet.len() as u16).to_be_bytes();
            packet[2..4].copy_from_slice(&length);
            (packet[0], head) = (0x45, 20);
        }
        if to != self.me || self.translates {
            let to_ethernet = self.is_mine(to) && to != self.me;
            if to_ethernet == end.is_none() && self.wrong != Wrong::TurnsRound {
                if self.wrong != Wrong::TurnsRoundInSilence {
                    self.count("turned_away");
                }
                return;
            }
            if let Some(end) = end {
                self.ends.insert(from, end.to_string());
            }
            let piece = u16::from_be_bytes(at(&packet, 6)) & 0x3FFF != 0;
            if piece && (self.wrong == Wrong::DropsPieces || (self.translates && self.wrong != Wrong::TranslatesPieces)) {
                if self.wrong != Wrong::PiecesNotCounted {
                    self.count("fragments");
                }
                return;
            }
            if self.translates {
                match self.translate(now, &mut packet, if self.wrong == Wrong::PortsAtByte20 { 20 } else { head }, end) {
                    Some(end) => name = Some(end),
                    None => return,
                }
            } else if end.is_none() {
                name = self.ends.get(&to).cloned().filter(|_| self.wrong != Wrong::LearnsNoEnds);
            }
            packet[10..12].fill(0);
            let sum = checksum(&[&packet[..head]]);
            packet[10..12].copy_from_slice(&sum.to_be_bytes());
            if to_ethernet || (self.wrong == Wrong::TurnsRound && self.is_mine(to)) {
                self.onto_ethernet(now, packet)
            } else {
                self.went.push(Went::Packet { data: packet, to: name })
            }
        }
    }
    /// The name of the end inside, or nothing if the packet goes no further.
    fn translate(&mut self, now: u64, packet: &mut [u8], head: usize, end: Option<&str>) -> Option<String> {
        let protocol = packet[9];
        let (least, sum, mine, far) = match protocol {
            UDP => (28, 26, if end.is_some() { 20 } else { 22 }, if end.is_some() { 22 } else { 20 }),
            TCP => (40, 36, if end.is_some() { 20 } else { 22 }, if end.is_some() { 22 } else { 20 }),
            ICMP if self.wrong == Wrong::PingsPass => return end.map(String::from),
            ICMP if packet.len() >= head + 8 && packet[head] == if end.is_some() { 8 } else { 0 } => (28, 22, 24, 24),
            _ => {
                if end.is_none() {
                    self.count("kept_out");
                }
                return None;
            }
        };
        // All of these stand behind the header
        let [least, sum, mine, far] = [least, sum, mine, far].map(|place| place + head - 20);
        if packet.len() < least {
            return None;
        }
        let port = |place: usize| u16::from_be_bytes(at(packet, place));
        let far_port = if protocol == ICMP { 0 } else { port(far) };
        let mine_port = port(mine);
        let (from, to): (Ip, Ip) = (at(packet, 12), at(packet, 16));
        let wrong = self.wrong;
        let idle = self.idle.filter(|_| wrong != Wrong::NoTime);
        let stays = if matches!(wrong, Wrong::GoneAtTheEnd | Wrong::EndsBeforeTheLastPacket) { 0 } else { 60 * S };
        self.entries.retain(|e| match e.over {
            Some(since) => now - since < stays || wrong == Wrong::OverForEver,
            None => idle.is_none_or(|idle| now - if wrong == Wrong::TimeFromTheFirst { e.made } else { e.used } < idle),
        });
        let same = |e: &Entry| e.protocol == protocol || wrong == Wrong::ProtocolNotInTheKey;
        let index = if let Some(end) = end {
            let key = |e: &Entry| {
                let inner = e.inner.1 == mine_port && (e.inner.0 == from || wrong == Wrong::InnerAddressNotInTheKey);
                let far = e.far == (to, far_port) || wrong == Wrong::FarNotInTheKey;
                inner && far && e.protocol == protocol && (e.end == end || wrong == Wrong::EndNotInTheKey)
            };
            match self.entries.iter().position(key).filter(|_| wrong != Wrong::NewPortEachTime) {
                Some(index) => index,
                None => {
                    let counts = |e: &Entry| e.over.is_none() || wrong == Wrong::OverTakesRoom;
                    if self.entries.iter().filter(|e| counts(e)).count() == 1_024 {
                        let oldest = (0..self.entries.len())
                            .filter(|k| counts(&self.entries[*k]))
                            .min_by_key(|k| if wrong == Wrong::ForgetsTheOldest { self.entries[*k].made } else { self.entries[*k].used })
                            .unwrap();
                        if wrong == Wrong::TakesNoMore {
                            return None;
                        }
                        self.entries.remove(oldest);
                        self.count("forgotten");
                    }
                    while wrong != Wrong::PortsTwice && self.entries.iter().any(|e| u32::from(e.outer) == self.next_port) {
                        self.next_port = if self.next_port == 65_535 { u32::from(FIRST) } else { self.next_port + 1 };
                    }
                    let outer = self.next_port as u16;
                    self.next_port = if self.next_port == 65_535 && wrong != Wrong::PortsGoOn { u32::from(FIRST) } else { (self.next_port + 1) % 65_536 };
                    self.entries.push(Entry { end: end.into(), inner: (from, mine_port), protocol, far: (to, far_port), outer, made: now, used: now, fins: [None; 2], over: None });
                    self.entries.len() - 1
                }
            }
        } else {
            let far = |e: &Entry| wrong == Wrong::AnybodyMayAnswer || (e.far.0 == from && (e.far.1 == far_port || wrong == Wrong::AnyPortMayAnswer));
            match self.entries.iter().position(|e| to == self.me && e.outer == mine_port && same(e) && far(e)) {
                Some(index) => index,
                None => {
                    if wrong != Wrong::KeptOutInSilence {
                        self.count("kept_out");
                    }
                    return None;
                }
            }
        };
        let entry = &mut self.entries[index];
        if end.is_some() || wrong != Wrong::OutsideIsNoUse {
            entry.used = now;
        }
        if protocol == TCP {
            let (flags, seq, ack) = (packet[head + 13], u32::from_be_bytes(at(packet, head + 4)), u32::from_be_bytes(at(packet, head + 8)));
            let (mine, other) = if end.is_some() { (0, 1) } else { (1, 0) };
            if flags & FIN != 0 {
                let data = (packet.len() as u32 - head as u32).wrapping_sub(u32::from(packet[head + 12] >> 4) * 4);
                entry.fins[mine] = Some((seq.wrapping_add(data).wrapping_add(1), false));
            }
            if let Some((number, heard)) = &mut entry.fins[other] {
                *heard |= flags & ACK != 0 && ack == *number;
            }
            let both = entry.fins.iter().all(|fin| fin.is_some_and(|(_, heard)| heard));
            let over = match wrong {
                Wrong::NeverEnds => false,
                Wrong::EndsWithTheFirstFin => entry.fins.iter().any(Option::is_some),
                Wrong::EndsBeforeTheLastPacket => entry.fins.iter().all(Option::is_some),
                _ => both,
            } || (flags & RST != 0 && wrong != Wrong::ResetsPass && wrong != Wrong::NeverEnds);
            entry.over = entry.over.or(over.then_some(now));
        }
        let (new_ip, new_port, place) = if end.is_some() { (self.me, entry.outer, 12) } else { (entry.inner.0, entry.inner.1, 16) };
        let name = entry.end.clone();
        let none = protocol == UDP && packet[sum..sum + 2] == [0, 0] && wrong != Wrong::ChecksumWhereNoneWas;
        // A ping has no addresses in its checksum
        let inside = (!none && protocol != ICMP).then_some(sum);
        change(packet, place, at(&new_ip, 0), inside);
        change(packet, place + 2, at(&new_ip, 2), inside);
        change(packet, mine, new_port.to_be_bytes(), (!none).then_some(sum));
        if wrong == Wrong::MakesItGood && !none && protocol != ICMP {
            packet[sum..sum + 2].fill(0);
            let good = checksum(&[&packet[12..20], &[0, protocol], &((packet.len() - head) as u16).to_be_bytes(), &packet[head..]]);
            packet[sum..sum + 2].copy_from_slice(&good.to_be_bytes());
        }
        if protocol == UDP && !none && packet[sum..sum + 2] == [0, 0] && wrong != Wrong::ChecksumOfZero {
            packet[sum..sum + 2].fill(0xFF);
        }
        Some(name)
    }
}

impl Node for Router {
    fn turn(&mut self, now: u64, came: &[Came]) -> (Vec<Went>, Option<u64>) {
        for one in came {
            match one {
                Came::Frame(frame) if frame.len() >= 14 && (frame[..6] == self.mac || frame[..6] == EVERYBODY || self.wrong == Wrong::TakesEveryFrame) => match frame[12..14] {
                    [8, 6] => self.on_arp(frame),
                    [8, 0] => self.forward(now, &frame[14..], None),
                    _ => {}
                },
                Came::Frame(_) => {}
                Came::Packet(packet, end) => self.forward(now, packet, Some(end)),
            }
        }
        let limit = match self.wrong {
            Wrong::AsksForEver => u32::MAX,
            Wrong::AsksOnce => 1,
            Wrong::AsksFourTimes => 4,
            _ => 3,
        };
        let me = (self.me, self.mac);
        let went = &mut self.went;
        self.waits.retain(|ip, waits| {
            if waits.again <= now {
                if waits.asked == limit {
                    waits.again = u64::MAX;
                    return self.wrong == Wrong::KeepsWhatItGaveUp;
                }
                waits.asked += 1;
                waits.again = now + S;
                went.push(Went::Frame(arp(true, me, (*ip, [0; 6]))));
            }
            true
        });
        (std::mem::take(&mut self.went), self.waits.values().map(|waits| waits.again).min().filter(|at| *at < u64::MAX))
    }
    fn outputs(&self) -> BTreeMap<String, u64> {
        self.counts.iter().map(|(name, n)| (name.to_string(), *n)).collect()
    }
}

#[test]
fn every_check_can_be_passed_and_finds_its_wrong_part() {
    macro_rules! wrong {
        ($($what:ident: $($check:ident),*;)*) => {
            &[$((stringify!($what), &|spec: &Spec| router(Wrong::$what, spec), &[$(stringify!($check)),*])),*]
        };
    }
    let wrong: &[(&str, Make, &[&str])] = wrong![
        KeepsTheTimeToLive: from_the_computer_into_the_service, time_to_live;
        TimeToLiveOfZero: time_to_live;
        SendsWhatFillsUp: from_the_computer_into_the_service;
        ForgetsToAsk: from_the_service_to_the_computer;
        AsksEachTime: from_the_service_to_the_computer;
        AnswersForAll: who_has_this_address;
        DoesNotLearn: who_has_this_address;
        AsksForEver: it_asks_again_and_gives_up;
        AsksOnce: it_asks_again_and_gives_up;
        KeepsOnePacket: three_wait_for_each_address;
        WaitsWithoutEnd: three_wait_for_each_address;
        OneRoomForAll: three_wait_for_each_address;
        TurnsRound: never_back;
        TurnsRoundInSilence: never_back;
        TakesEveryFrame: what_it_does_not_take;
        HeaderNotLookedAt: what_it_does_not_take;
        LengthNotLookedAt: what_it_does_not_take, many_broken_frames;
        DropsPieces: pieces;
        TranslatesPieces: pieces;
        PiecesNotCounted: pieces;
        TakesNoAddress: no_address;
        AnybodyMayAnswer: only_who_was_asked_may_answer, a_ping;
        AnyPortMayAnswer: only_who_was_asked_may_answer;
        KeptOutInSilence: only_who_was_asked_may_answer;
        ProtocolNotInTheKey: only_who_was_asked_may_answer;
        EndNotInTheKey: nothing_gets_mixed_up, a_ping;
        FarNotInTheKey: nothing_gets_mixed_up;
        InnerAddressNotInTheKey: nothing_gets_mixed_up;
        NewPortEachTime: out_and_back;
        PingsPass: a_ping;
        ChecksumWhereNoneWas: checksums_inside;
        ChecksumOfZero: checksums_inside;
        MakesItGood: checksums_inside;
        EndsWithTheFirstFin: the_end_of_a_connection;
        EndsBeforeTheLastPacket: the_end_of_a_connection;
        NeverEnds: the_end_of_a_connection, many_connections;
        ResetsPass: the_end_of_a_connection;
        NoTime: an_unused_entry;
        TimeFromTheFirst: an_unused_entry;
        TimeWithoutASetting: an_unused_entry;
        ForgetsTheOldest: many_entries;
        TakesNoMore: many_entries;
        PortsGoOn: many_ports;
        PortsTwice: many_ports;
        AlwaysTranslates: without_translation;
        LearnsNoEnds: without_translation;
        AsksFourTimes: it_asks_again_and_gives_up;
        KeepsWhatItGaveUp: it_asks_again_and_gives_up;
        DropsTheOldest: three_wait_for_each_address;
        DropsInSilence: three_wait_for_each_address;
        AnswersPings: for_its_own_address;
        DropsOptions: options_in_the_header;
        PortsAtByte20: options_in_the_header;
        CutsOptions: options_in_the_header;
        GoneAtTheEnd: a_last_packet_again, many_entries_and_some_that_are_over;
        OverForEver: a_last_packet_again, the_end_of_a_connection;
        OverTakesRoom: many_entries_and_some_that_are_over;
        OutsideIsNoUse: an_unused_entry, many_entries;
    ];
    try_checks(CHECKS, &|spec| router(Wrong::Nothing, spec), wrong);
}
