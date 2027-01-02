//! Rule tests of the Ethernet cable: rules 1, 2, 5.1 and 10 of `docs/design/exact-rules.md`, and the documentation of `Link`.
//!
//! 1 Gbit/s, so one byte is 8 ns; the smallest delay is 1,000 ns. On the wire stand 8 bytes in front, the frame filled up to 60 bytes, and 4 bytes
//! of check sum; then the port is busy for 12 more:
//!
//! | Frame | Last bit after | Arrives after | Port free after |
//! |---|---|---|---|
//! | 1014 bytes (1000 of content) | 1,026 * 8 = 8,208 | 9,208 | 8,304 |
//! | 60 bytes and less | 72 * 8 = 576 | 1,576 | 672 |

mod m3_kit;
use m3_kit as kit;

use kit::*;
use mm_contract::*;
use mm_types::{BitRate, Count, ExactDecimal, Seed, Share, Time, span};

const S: u64 = 1_000_000_000;
const MS: u64 = 1_000_000;
const GBIT: u64 = 1_000_000_000;

/// `length` bytes, of which the first one is `mark`.
fn frame(length: usize, mark: u8) -> Offer {
    Offer::ethernet(vec![mark; length])
}
fn long(mark: u8) -> Offer {
    frame(1014, mark)
}

/// A socket with room for `queue` bytes. Without `queue_bytes` there is no limit: see `a_queue_without_a_limit`.
fn socket(name: &str, rate: u64, queue: u64) -> (PortName, PortSpec) {
    let (name, mut facts) = socket_without_a_limit(name, rate);
    let Some(Line::Ethernet(line)) = &mut facts.line else { unreachable!() };
    line.queue_bytes = Some(count(queue));
    (name, facts)
}
fn socket_without_a_limit(name: &str, rate: u64) -> (PortName, PortSpec) {
    (port(name), PortSpec::new("ethernet", true, Some(Line::Ethernet(EthernetLine::new(BitRate::new(rate).unwrap(), "02:00:00:00:00:01")))))
}
/// Room for more than any test sends.
const WIDE: u64 = 1_000_000;
fn cable(make: Make) -> Plan {
    let ends = vec![socket("a.eth", GBIT, WIDE), socket("b.eth", GBIT, WIDE)];
    let spec = LinkSpec::new("cable", "core/ethernet-cable", "ethernet-wire", count(1000), ends.iter().map(|(name, _)| name.clone()).collect());
    Plan { make, spec, ends, seed: 1 }
}

fn what_a_cable_is(make: Make) {
    let facts = cable(make).link().facts();
    assert_eq!((facts.smallest_delay_ns, facts.keeps_order, facts.ports_notice_cut, facts.sends_again), (1000, true, true, false));
    let refused = |change: &dyn Fn(&mut Plan)| {
        let mut plan = cable(make);
        change(&mut plan);
        assert!(plan.made().is_err_and(|sentence| !sentence.is_empty()));
    };
    refused(&|plan| plan.spec.sends_again = true);
    refused(&|plan| drop(plan.spec.conditions.insert("colour".into(), share("0.1"))));
    refused(&|plan| drop(plan.spec.settings.insert("colour".into(), whole(1))));
    refused(&|plan| plan.ends[0].1 = PortSpec::new("gpio", true, Some(Line::Signal(SignalLine::new(PinRole::Input)))));
    refused(&|plan| {
        plan.ends.push(socket("c.eth", GBIT, WIDE));
        plan.spec.ends.push(port("c.eth"));
    });
    // A rate at which nothing could ever leave
    for rate in ["0", "-1"] {
        let mut plan = cable(make);
        plan.spec.conditions.insert("rate_limit".into(), share(rate));
        assert!(plan.made().is_err_and(|sentence| rate != "0" || sentence.contains(CUT_IT)));
    }
    // 8,208 bits at 100 Mbit/s are 82,080 ns
    let mut plan = cable(make);
    plan.spec.conditions.insert("rate_limit".into(), share("100000000"));
    assert_eq!(plan.run(&[offer(0, "a.eth", long(1))], S).heard("b.eth"), ["83080 frame 1014:01"]);
}
/// What the refusal of a rate of 0 tells the user to do.
const CUT_IT: &str = "to stop a link, cut it";

/// "`rate_limit` must be above 0", and the sentence names `cut`.
fn what_can_change(make: Make) {
    let plan = cable(make);
    takes_the_common_changes(&plan, "a.eth");
    let set = |key: &str, value: Value, from: Option<Sender>| plan.takes(&LinkChange::Set { key: key.into(), value, from });
    let of_a = || Some(Sender::Port(port("a.eth")));
    assert!(set("delay", whole(0), None) && set("delay", whole(5), of_a()) && !set("delay", whole(-1), None) && !set("delay", Value::Switch(true), None));
    assert!(set("loss", share("0"), None) && set("loss", share("1"), of_a()) && !set("loss", share("1.01"), None) && !set("loss", share("-1"), None));
    assert!(set("rate_limit", share("1000000"), None) && !set("rate_limit", share("-1"), None) && !set("rate_limit", Value::Text("fast".into()), None));
    assert!(!set("loss", share("0.5"), Some(Sender::Side("left".into()))) && !set("loss", share("0.5"), Some(Sender::Port(port("nobody.x")))));
    for from in [None, of_a()] {
        let nothing = LinkChange::Set { key: "rate_limit".into(), value: share("0"), from };
        assert!(!plan.takes(&nothing));
        assert!(plan.link().can_change(&nothing).is_err_and(|why| why.to_string().contains(CUT_IT)));
    }
    assert!(set("rate_limit", share("1"), None));
}

/// Two frames, with every time that the records hold. The second frame, offered in the same instant, begins when the port is free, at 8,304, and
/// arrives at 17,512; without the 12 byte times at 17,416.
fn two_frames(make: Make) {
    let said = cable(make).run(&[offer(0, "a.eth", long(1)), offer(0, "a.eth", long(2))], S);
    let on = |mark, starts, ends| Item::Ethernet(Ethernet::new(Data::new(vec![mark; 1014]), t(starts), t(ends)));
    let sent = |n, mark, starts, planned| Sent::new(count(n), port("a.eth"), on(mark, starts, starts + 8208), vec![Leg::new(port("b.eth"), t(planned))]);
    assert_eq!(said.tx, [(0, sent(0, 1, 0, 9208)), (8304, sent(1, 2, 8304, 17_512))]);
    // `sent_at` is the moment at which the port got the frame, also for the one that waited
    let arrived = |n, mark, starts| Delivery::new(count(n), port("a.eth"), port("b.eth"), t(0), vec![on(mark, starts, starts + 8208)], vec![]);
    assert_eq!(said.rx, [(9208, arrived(0, 1, 1000)), (17_512, arrived(1, 2, 9304))]);
}

/// "The frame filled up to 60 bytes": 14, 42 and 60 bytes last 72 byte times, 61 bytes last 73. The item itself is not filled.
fn short_frames_are_filled(make: Make) {
    for (length, arrives, second) in [(14, 1576, 672), (42, 1576, 672), (60, 1576, 672), (61, 1584, 680)] {
        let said = cable(make).run(&[offer(0, "a.eth", frame(length, 7)), offer(0, "a.eth", frame(length, 8))], S);
        assert_eq!(said.heard("b.eth"), [format!("{arrives} frame {length}:07"), format!("{} frame {length}:08", arrives + second)]);
    }
}

/// "The rate is the lower one of the two sockets, and `rate_limit` lowers it", never raises it. One division for each time: 8,208 bits at
/// 7 Mbit/s are 1,172,571.4 ns, and the port is free after 8,304 bits, 1,186,285.7 ns; the second frame begins then, at 1,186,285.
fn the_slower_socket_counts(make: Make) {
    let at = |rates: [u64; 2], limit: Option<&str>| {
        let mut plan = cable(make);
        plan.ends = vec![socket("a.eth", rates[0], WIDE), socket("b.eth", rates[1], WIDE)];
        let mut list = vec![offer(MS, "a.eth", long(1)), offer(MS, "a.eth", long(2))];
        list.extend(limit.map(|limit| set(0, "rate_limit", share(limit))));
        plan.run(&list, S).rx.iter().map(|(at, _)| at - MS).collect::<Vec<_>>()
    };
    let (gbit, fast) = (vec![9208, 17_512], vec![83_080, 166_120]);
    assert_eq!([at([GBIT, GBIT], None), at([GBIT, GBIT], Some("2000000000"))], [gbit.clone(), gbit]);
    assert_eq!([at([GBIT, GBIT / 10], None), at([GBIT / 10, GBIT], None), at([GBIT, GBIT], Some("100000000"))], [fast.clone(), fast.clone(), fast]);
    assert_eq!(at([GBIT, GBIT], Some("7000000")), [1_173_571, 1_186_285 + 1_173_571]);
}

/// "The two directions know nothing of each other", and numbers in one instant go by the names of the ports.
fn two_directions(make: Make) {
    let said = cable(make).run(&[offer(0, "b.eth", long(2)), offer(0, "a.eth", long(1)), offer(1, "b.eth", long(3))], S);
    assert_eq!((said.heard("a.eth"), said.heard("b.eth")), (vec!["9208 frame 1014:02".to_string(), "17512 frame 1014:03".into()], vec!["9208 frame 1014:01".to_string()]));
    assert_eq!(said.tx.iter().map(|(_, s)| (s.n.get(), s.from.part())).collect::<Vec<_>>(), [(0, "a"), (1, "b"), (2, "b")]);
}

/// `LONGEST_ETHERNET_FRAME`: 1514 bytes pass, (8 + 1514 + 4) * 8 + 1,000 = 13,208. 1515 are a fault of the sender, and so is another kind of item.
fn the_longest_frame(make: Make) {
    let said = cable(make).run(&[offer(0, "a.eth", frame(1514, 1)), offer(0, "b.eth", frame(1515, 2)), offer(1, "b.eth", Offer::bytes([1]))], S);
    assert_eq!((said.only(&["fault"]), said.heard("b.eth")), (vec!["0 fault b.eth", "1 fault b.eth"], vec!["13208 frame 1514:01".to_string()]));
    assert_eq!(said.end(), (1, 0, 0));
}

/// Room for this many bytes at `a`, and what is offered there: when, and how long.
fn queue(make: Make, room: u64, offers: &[(u64, usize)]) -> Traffic {
    let mut plan = cable(make);
    plan.ends[0] = socket("a.eth", GBIT, room);
    let mut list: Vec<_> = (1..).zip(offers).map(|(mark, (at, length))| offer(*at, "a.eth", frame(*length, mark))).collect();
    list.push(look(MS, &["a.eth.dropped"]));
    plan.run(&list, S)
}

/// "If `send_queue` bytes would be passed, the new frame is dropped, `dropped` of the port counts, the sender gets `QueueFull`." The frame on the wire
/// takes its place "until its last bit has left; exactly full is allowed". Room for 2,060: 60 on the wire, until 576, and two of 1,000 that wait are
/// exactly that. So one of 14 is too much at 3, and one of 60 at 575. At 577 the first has left, and there is room for 60 again, though the port is
/// busy until 672.
fn a_full_queue(make: Make) {
    let said = queue(make, 2060, &[(0, 60), (1, 1000), (2, 1000), (3, 14), (575, 60), (577, 60), (MS, 1000)]);
    let refused = ["3 drop 3 a.eth queue_full", "575 drop 4 a.eth queue_full", "1003 says a.eth queue_full 1", "1575 says a.eth queue_full 1"];
    assert_eq!((said.only(&["drop", "says"]), said.only(&["shows"])), (refused.to_vec(), vec!["1000000 shows a.eth.dropped=2"]));
    // 1,012 bytes on the wire are 8,096 ns, and the port is free after 8,192: they begin at 672, 8,864 and 17,056
    let arrivals = [(1576, "60:01"), (672 + 9096, "1000:02"), (8864 + 9096, "1000:03"), (17_056 + 1576, "60:06"), (MS + 9096, "1000:07")];
    assert_eq!((said.heard("b.eth"), said.end()), (arrivals.map(|(at, frame)| format!("{at} frame {frame}")).to_vec(), (5, 2, 0)));
}

/// "Exactly this many are allowed. Counted is the frame as the part gave it": two of 14 bytes fit into 28 and not into 27, though 72 bytes stand on
/// the wire for each.
fn exactly_full(make: Make) {
    let refused = |room, offers: &[(u64, usize)]| queue(make, room, offers).only(&["drop"]).len();
    assert_eq!([refused(28, &[(0, 14), (0, 14)]), refused(27, &[(0, 14), (0, 14)])], [0, 1]);
    assert_eq!([refused(1014, &[(0, 1014)]), refused(1013, &[(0, 1014)])], [0, 1]);
    assert_eq!([refused(2000, &[(0, 1000), (1, 1000)]), refused(2000, &[(0, 1000), (1, 1001)])], [0, 1]);
}

/// A missing `queue_bytes` means no limit. 2,000 frames of 1,514 bytes in one instant are 3,028,000 bytes: none is refused, and all arrive in their
/// order. One is (8 + 1,514 + 4) * 8 = 12,208 ns on the wire and arrives 1,000 later; the next one begins after 12 more byte times, at 12,304.
fn a_queue_without_a_limit(make: Make) {
    let mut plan = cable(make);
    plan.ends[0] = socket_without_a_limit("a.eth", GBIT);
    let mut list: Vec<_> = (0..2000).map(|k| offer(0, "a.eth", frame(1514, k as u8))).collect();
    list.push(look(1, &["a.eth.dropped", "count"]));
    let said = plan.run(&list, S);
    assert_eq!(said.only(&["drop", "says", "shows"]), ["1 shows a.eth.dropped=0 count=0/0/2000"]);
    assert_eq!(said.heard("b.eth"), (0..2000u64).map(|k| format!("{} frame 1514:{:02x}", k * 12_304 + 13_208, k as u8)).collect::<Vec<_>>());
    assert_eq!((said.rx.iter().map(|(_, d)| d.n.get()).collect::<Vec<_>>(), said.end()), ((0..2000).collect(), (2000, 0, 0)));
}

/// "One report for each port and instant, with the sum": three frames in one instant and room for one. Each of the two others has its own number and
/// its own `drop`.
fn two_are_refused_in_one_instant(make: Make) {
    let said = queue(make, 1000, &[(0, 1000), (0, 1000), (0, 1000)]);
    assert_eq!(said.only(&["drop", "says"]), ["0 drop 1 a.eth queue_full", "0 drop 2 a.eth queue_full", "1000 says a.eth queue_full 2"]);
    assert_eq!((said.only(&["shows"]), said.end()), (vec!["1000000 shows a.eth.dropped=2"], (1, 2, 0)));
}

/// "A lost frame takes its place in the queue and its time on the wire, and has a `tx` and an `rx` that is lost", when it would have arrived; until
/// then it is in flight. The loss is over at 5,000, and the second frame begins at 8,304 all the same. With room for one frame it is refused.
fn a_frame_that_is_lost_by_luck(make: Make) {
    let list = [set(0, "loss", share("1")), offer(0, "a.eth", long(1)), set(5000, "loss", share("0")), offer(5001, "a.eth", long(2)), look(9000, &["count"])];
    let said = cable(make).run(&list, S);
    let expected = [
        "0 tx 0.0 a.eth frame 1014:01",
        "8304 tx 1.0 a.eth frame 1014:02",
        "9000 shows count=0/0/2",
        "9208 rx 0 a.eth>b.eth lost @0",
        "17512 rx 1 a.eth>b.eth frame 1014:02 @5001",
    ];
    assert_eq!((said.lines.iter().map(String::as_str).collect::<Vec<_>>(), said.end()), (expected.to_vec(), (1, 1, 0)));
    let mut plan = cable(make);
    plan.ends[0] = socket("a.eth", GBIT, 1014);
    assert_eq!(plan.run(&list, S).only(&["drop"]), ["5001 drop 1 a.eth queue_full"]);
}

/// Rule 1, points 3 and 4: the decision `loss`, the sending port, and the sender's own count, which "goes up for every item offered, also when loss
/// is 0 %, and also when the link is cut". One frame each ms; loss 0 until 5 ms, then one half; cut from 9.5 to 12.5 ms.
fn luck_counts_every_frame(make: Make) {
    let half = Share::new(ExactDecimal::parse("0.5").unwrap()).unwrap();
    for seed in 1..=5 {
        let plan = Plan { seed, ..cable(make) };
        let mut list: Vec<_> = (0..40).map(|k| offer(k * MS, "a.eth", frame(60, k as u8))).collect();
        // What the other side sends has its own count
        list.extend((0..40).map(|k| offer(k * MS + 7, "b.eth", frame(60, 99))));
        list.extend([set_from(5 * MS, "loss", share("0.5"), "a.eth"), cut(9 * MS + MS / 2), restore(12 * MS + MS / 2)]);
        let lost = |k: u64| (k >= 5 && Seed::from(seed).for_link("cable", "loss", "a.eth", k, None).hits(half)) || (10..13).contains(&k);
        let arrive: Vec<_> = (0..40).filter(|k| !lost(*k)).map(|k| format!("{} frame 60:{k:02x}", k * MS + 1576)).collect();
        let said = plan.run(&list, S);
        let heard: Vec<_> = said.heard("b.eth").into_iter().filter(|line| !line.contains("says")).collect();
        assert_eq!(heard, arrive);
        assert!((10..35).contains(&arrive.len()), "some of them, not {}", arrive.len());
        // All frames of the other side but the three during the cut
        assert_eq!((said.heard("a.eth").len(), said.end()), (37 + 2, (37 + arrive.len() as u64, 3 + 40 - arrive.len() as u64, 0)));
    }
}

/// The test of rule 2 with the wire's own times. Frames at 0.95 s (100 ms of delay) and at 1.00 s, when the delay becomes 10 ms. A cable keeps the
/// order: both arrive at 0.95 s + 8,208 + 1,000 + 100 ms = 1,050,009,208, the first one first. A cable on which frames overtake gives 1,010,009,208
/// for the second, and one that gives the new delay to what is on its way too for the first.
fn the_delay_changes(make: Make) {
    let list = [
        set(0, "delay", whole(100 * MS as i64)),
        offer(950 * MS, "a.eth", long(1)),
        set(S, "delay", whole(10 * MS as i64)),
        offer(S, "a.eth", long(2)),
        offer(2 * S, "a.eth", long(3)),
    ];
    let said = cable(make).run(&list, 3 * S);
    assert_eq!(said.heard("b.eth"), ["1050009208 frame 1014:01", "1050009208 frame 1014:02", "2010009208 frame 1014:03"]);
}

/// The rest of rule 2's test: with a loss of 100 % at 1.00 s the first frame arrives all the same and the second is lost; with a cut nothing arrives.
fn a_loss_of_all_is_no_cut(make: Make) {
    let list = |what| [set(0, "delay", whole(100 * MS as i64)), offer(950 * MS, "a.eth", long(1)), what, offer(S, "a.eth", long(2))];
    let said = cable(make).run(&list(set(S, "loss", share("1"))), 3 * S);
    assert_eq!((said.heard("b.eth"), said.end()), (vec!["1050009208 frame 1014:01".to_string()], (1, 1, 0)));
    let said = cable(make).run(&list(cut(S)), 3 * S);
    assert_eq!((said.heard("b.eth"), said.end()), (vec!["1000001000 says down".to_string()], (0, 2, 0)));
}

/// Rule 2, point 1: a frame counts as offered "when the port got it, also if it waits there". So the second frame, which waits until 8,304, keeps
/// the values of 0, although all three change at 5,000: loss, delay and rate limit. The third has the new ones; it begins at 16,608.
fn a_waiting_frame_keeps_its_values(make: Make) {
    let frames = |at| [offer(0, "a.eth", long(1)), offer(0, "a.eth", long(2)), offer(at, "a.eth", long(3))];
    let run = |key, value| cable(make).run(&[&frames(5000)[..], &[set(5000, key, value)]].concat(), S).heard("b.eth");
    let old = ["9208 frame 1014:01".to_string(), "17512 frame 1014:02".to_string()];
    assert_eq!(run("loss", share("1")), old);
    assert_eq!(run("delay", whole(MS as i64)), [&old[..], &["1025816 frame 1014:03".into()]].concat());
    assert_eq!(run("rate_limit", share("100000000")), [&old[..], &["99688 frame 1014:03".into()]].concat());
}

/// Table 2.6, "Cut": what is on the wire and what is offered during the cut is lost, the second without a `tx`. Both plugs notice it one delay
/// later. Step 1 comes before step 2: a frame that would arrive in the instant of the cut is lost (rule 2, point 5), and one that is offered in the
/// instant of the repair passes.
fn a_cut_and_a_repair(make: Make) {
    let list = [
        offer(0, "a.eth", long(1)),
        offer(MS, "a.eth", long(2)),
        cut(MS + 9208),
        offer(2 * MS, "a.eth", long(3)),
        look(2 * MS, &["up", "count"]),
        restore(3 * MS),
        offer(3 * MS, "a.eth", long(4)),
        look(3 * MS + 5, &["up"]),
    ];
    let said = cable(make).run(&list, S);
    assert_eq!(said.heard("b.eth"), ["9208 frame 1014:01", "1010208 says down", "3001000 says up", "3009208 frame 1014:04"]);
    assert_eq!(said.heard("a.eth"), ["1010208 says down", "3001000 says up"]);
    assert_eq!(said.only(&["drop", "shows"]), ["2000000 drop 2 a.eth cut", "2000000 shows up=false count=1/2/0", "3000005 shows up=true"]);
    assert_eq!(said.only(&["rx"])[1], "1009208 rx 1 a.eth>b.eth lost @1000000");
    assert_eq!((said.tx.iter().map(|(_, s)| s.n.get()).collect::<Vec<_>>(), said.end()), (vec![0, 1, 3], (2, 2, 0)));
}

/// At a cut "what waits in the port gives a `drop` with `Cut` and no `tx`; what is on the wire has its `tx` and gets an `rx` that is lost, at the
/// moment at which it would have arrived", also if the cable is whole again by then. The first counts as lost at the cut, the second with its `rx`.
/// The same if the plug of the sender is pulled out.
fn what_a_cut_leaves(make: Make) {
    for (off, on) in [(cut(4000), restore(5000)), (plug(4000, "a.eth", false), plug(5000, "a.eth", true))] {
        let list = [offer(0, "a.eth", long(1)), offer(0, "a.eth", long(2)), off, look(4000, &["count"]), on, look(9208, &["count"])];
        let said = cable(make).run(&list, S);
        let expected = ["0 tx 0.0 a.eth frame 1014:01", "4000 drop 1 a.eth cut", "4000 shows count=0/1/1", "9208 rx 0 a.eth>b.eth lost @0", "9208 shows count=0/2/0"];
        assert_eq!(said.only(&["tx", "rx", "drop", "shows"]), expected);
    }
}

/// "Unplugging or switching off one end is `Up(false)` for the other, and `Up(true)` when both are back and the cable is whole"; the end that comes
/// back is told too. The port that was unplugged hears `Up(false)` as after a cut; "a port without power is told nothing", also of a cut. What an
/// unplugged port sends is lost as a `drop`.
fn who_is_told(make: Make) {
    let told = |off, on| {
        let said = cable(make).run(&[off, on, offer(3 * MS, "a.eth", long(1))], S);
        assert_eq!(said.heard("a.eth"), ["1001000 says down", "2001000 says up"]);
        said.heard("b.eth")
    };
    let back = ["2001000 says up", "3009208 frame 1014:01"];
    assert_eq!(told(plug(MS, "b.eth", false), plug(2 * MS, "b.eth", true)), [&["1001000 says down"], &back[..]].concat());
    assert_eq!(told(power(MS, "b.eth", false), power(2 * MS, "b.eth", true)), back);
    let said = cable(make).run(&[power(MS, "b.eth", false), cut(2 * MS), restore(3 * MS)], S);
    assert_eq!(said.heard("b.eth"), Vec::<String>::new());
    let said = cable(make).run(&[plug(0, "a.eth", false), offer(5, "a.eth", long(1))], S);
    assert_eq!((said.only(&["drop", "tx", "rx"]), said.end()), (vec!["5 drop 0 a.eth cut"], (0, 1, 0)));
}

/// "`Up(true)` when all are back and the cable is whole": plugged in while the cable is cut, `b` hears that it is down, and `a` hears nothing new.
/// Only the repair brings both up.
fn a_plug_in_a_cut_cable(make: Make) {
    let said = cable(make).run(&[cut(0), plug(MS, "b.eth", false), plug(2 * MS, "b.eth", true), restore(3 * MS)], S);
    let late = |name: &str| said.heard(name).into_iter().filter(|line| line.split(' ').next().unwrap().parse::<u64>().unwrap() > 2 * MS).collect::<Vec<_>>();
    assert_eq!((late("a.eth"), late("b.eth")), (vec!["3001000 says up".to_string()], vec!["2001000 says down".to_string(), "3001000 says up".into()]));
}

/// `Link::change`, "What a port has on the wire when it loses its power at `t`": a frame whose last bit left before `t` arrives as usual. If the last
/// bit leaves exactly at `t`, all of it is lost, with an `rx` that says so when it would have arrived. What waited is dropped.
fn the_sender_loses_its_power(make: Make) {
    for (at, first) in [(8207, "lost"), (8208, "lost"), (8209, "frame 1014:01")] {
        let said = cable(make).run(&[offer(0, "a.eth", long(1)), offer(0, "a.eth", long(2)), power(at, "a.eth", false), look(8250, &["count"])], S);
        assert_eq!(said.only(&["drop", "rx"]), [format!("{at} drop 1 a.eth no_power"), format!("9208 rx 0 a.eth>b.eth {first} @0")]);
        assert_eq!(said.end(), if first == "lost" { (0, 2, 0) } else { (1, 1, 0) });
    }
}

/// A port gets a frame only if it had power without a break from the moment before the first bit reached it until the frame arrived. The first bit of
/// this one is at `b` at 0 + 1,000, and it arrives at 9,208. `b` starts again at 999: taken. At 1,000, the very moment of the first bit, it is too
/// late, and so is every later moment. Nobody sends the frame again.
fn the_receiver_gets_its_power(make: Make) {
    for (at, heard) in [(999, "frame 1014:01"), (1000, "lost"), (5000, "lost"), (9207, "lost"), (9208, "lost")] {
        let said = cable(make).run(&[offer(0, "a.eth", long(1)), power(at, "b.eth", false), power(at, "b.eth", true)], S);
        assert_eq!(said.only(&["tx", "rx", "drop"]), ["0 tx 0.0 a.eth frame 1014:01".to_string(), format!("9208 rx 0 a.eth>b.eth {heard} @0")], "power at {at}");
        assert_eq!(said.end(), if heard == "lost" { (0, 1, 0) } else { (1, 0, 0) });
    }
    // Away from 2,000 to 3,000, so it has power at both ends of the frame, but not without a break
    let said = cable(make).run(&[offer(0, "a.eth", long(1)), power(2000, "b.eth", false), power(3000, "b.eth", true)], S);
    assert_eq!(said.only(&["rx"]), ["9208 rx 0 a.eth>b.eth lost @0"]);
}

/// "Reached it", not "was sent". With 5 ms of delay the first bit of a frame of 0 is at `b` at 5,001,000, and the frame arrives at 5,009,208. What is
/// still far away when `b` has started again does arrive, also if `b` had no power at all when it was sent.
fn a_restart_while_the_frame_is_far_away(make: Make) {
    for (off, on, heard) in [
        (MS, 2 * MS, "frame 1014:01"),
        (0, 2 * MS, "frame 1014:01"),
        (MS, 5_000_999, "frame 1014:01"),
        (MS, 5_001_000, "lost"),
        (5_002_000, 5_003_000, "lost"),
        // Off in the instant of the arrival: step 1 comes before step 2
        (5_009_208, 6 * MS, "lost"),
        (5_009_209, 6 * MS, "frame 1014:01"),
    ] {
        let said = cable(make).run(&[set(0, "delay", whole(5 * MS as i64)), offer(0, "a.eth", long(1)), power(off, "b.eth", false), power(on, "b.eth", true)], S);
        assert_eq!(said.only(&["rx", "drop"]), [format!("5009208 rx 0 a.eth>b.eth {heard} @0")], "without power from {off} to {on}");
    }
}

/// "What is on its way to a port when its plug is pulled is lost there, also if the plug is back in time." Here also if not one bit of it is there yet.
fn the_plug_of_the_receiver_is_back_in_time(make: Make) {
    let said = cable(make).run(&[offer(0, "a.eth", long(1)), plug(5000, "b.eth", false), plug(6000, "b.eth", true)], S);
    assert_eq!((said.only(&["rx", "drop"]), said.end()), (vec!["9208 rx 0 a.eth>b.eth lost @0"], (0, 1, 0)));
    let list = [set(0, "delay", whole(5 * MS as i64)), offer(0, "a.eth", long(1)), plug(MS, "b.eth", false), plug(2 * MS, "b.eth", true)];
    assert_eq!(cable(make).run(&list, S).only(&["rx", "drop"]), ["5009208 rx 0 a.eth>b.eth lost @0"]);
}

/// A receiver that loses its plug or its power in the instant in which the frame would arrive, 9,208, gets nothing: the change comes first. One nanosecond later
/// the frame has arrived.
fn the_receiver_goes_away_in_the_instant_of_the_arrival(make: Make) {
    for gone in [plug as fn(u64, &str, bool) -> (u64, Do), power] {
        for (at, heard) in [(9208, "lost"), (9209, "frame 1014:01")] {
            let said = cable(make).run(&[offer(0, "a.eth", long(1)), gone(at, "b.eth", false)], S);
            assert_eq!(said.only(&["rx", "drop"]), [format!("9208 rx 0 a.eth>b.eth {heard} @0")], "away at {at}");
        }
    }
}

/// "The plug of the receiver must be in without a break from the sending to the arrival", so a longer outage never loses less. The plug is out from 0 on, and
/// a frame of 8,208 begins at 1 ms, with a delay of 5 ms: it is lost, also if the plug is back long before its first bit is there. In the instant of the
/// sending the plug is in time.
fn a_frame_is_sent_while_the_plug_is_out(make: Make) {
    for (back, heard) in [(MS, "frame 1014:01"), (MS + 1, "lost"), (2 * MS, "lost")] {
        let list = [set(0, "delay", whole(5 * MS as i64)), plug(0, "b.eth", false), offer(MS, "a.eth", long(1)), plug(back, "b.eth", true)];
        let said = cable(make).run(&list, S);
        assert_eq!(said.only(&["rx", "drop"]), [format!("6009208 rx 0 a.eth>b.eth {heard} @1000000")], "the plug is back at {back}");
        assert_eq!(said.end(), if heard == "lost" { (0, 1, 0) } else { (1, 0, 0) });
    }
}

/// "The same state twice changes nothing, and nobody is told anything."
fn the_same_state_twice(make: Make) {
    let plan = cable(make);
    let once = [offer(0, "a.eth", long(1)), cut(MS), restore(2 * MS), plug(3 * MS, "b.eth", false), plug(4 * MS, "b.eth", true), offer(4 * MS, "a.eth", long(2))];
    let twice: Vec<_> = once.iter().flat_map(|what| if matches!(what.1, Do::Change(_)) { vec![what.clone(), (what.0 + 5, what.1.clone())] } else { vec![what.clone()] }).collect();
    assert_eq!(plan.run(&once, S).lines, plan.run(&twice, S).lines);
    assert_eq!(plan.run(&[restore(1), plug(2, "b.eth", true), power(3, "a.eth", true)], S).lines.len(), 0);
}

/// Ruled on 2 January 2027: nothing overtakes on a cable, and a lost frame holds the next one up like any other, by luck, by a cut or by a pulled plug. Only
/// one that broke off, because its sender lost its power before the last bit had left, holds nothing up.
/// Frame 1 of 60 bytes has left at 576 and has 1 ms of delay: 1,001,576. From 50,000 on the delay is 0, so frame 2, of 100,000, would arrive at 101,576
/// if it were alone.
fn a_lost_frame_holds_up_the_next_one(make: Make) {
    let gone = |off, on, name| vec![plug(off, name, false), plug(on, name, true)];
    let dark = |off| vec![power(off, "a.eth", false), power(60_000, "a.eth", true)];
    let (held, alone) = (1_001_576, 101_576);
    // What happens, whether frame 1 arrives, and when frame 2 does
    type Case = (&'static str, Vec<(u64, Do)>, bool, u64);
    let cases: [Case; 9] = [
        ("nothing", vec![], true, held),
        ("luck", vec![set(0, "loss", share("1")), set(50_000, "loss", share("0"))], false, held),
        ("a cut", vec![cut(50_000), restore(60_000)], false, held),
        ("the plug of the receiver", gone(50_000, 60_000, "b.eth"), false, held),
        ("the plug of the receiver, out before", gone(0, 60_000, "b.eth"), false, held),
        ("the plug of the sender", gone(50_000, 60_000, "a.eth"), false, held),
        ("no power inside the frame", dark(300), false, alone),
        ("no power in the instant of its last bit", dark(576), false, alone),
        ("no power after its last bit", dark(577), true, held),
    ];
    for (what, happens, arrives, second) in cases {
        let mut list = vec![set(0, "delay", whole(MS as i64)), offer(0, "a.eth", frame(60, 1)), set(50_000, "delay", whole(0)), offer(100_000, "a.eth", frame(60, 2))];
        list.extend(happens);
        let said = cable(make).run(&list, S);
        let of = |n: u64| said.rx.iter().filter(|(_, d)| d.n.get() == n).map(|(at, d)| (*at, !d.items.is_empty())).collect::<Vec<_>>();
        assert_eq!((of(0), of(1)), (vec![(held, arrives)], vec![(second, true)]), "{what}");
        let order: Vec<_> = said.rx.iter().map(|(_, d)| d.n.get()).collect();
        assert_eq!(order, if second == held { [0, 1] } else { [1, 0] }, "{what}");
    }
}

/// So luck decides what arrives and never when. 20 frames, one each 100,000 ns, with a delay that goes 1 ms, 0, 300,000, 0 and again: with a loss of one half
/// every frame, lost or not, has its `rx` in the moment in which it has it without loss.
fn luck_changes_no_arrival(make: Make) {
    let frames = (0..20).flat_map(|k| [set(k * 100_000, "delay", whole([1_000_000, 0, 300_000, 0][k as usize % 4])), offer(k * 100_000, "a.eth", frame(60, k as u8))]);
    let moments = |said: &Traffic| said.rx.iter().map(|(at, d)| (d.n.get(), *at)).collect::<Vec<_>>();
    let list: Vec<_> = frames.collect();
    let whole = cable(make).run(&list, S);
    // By hand: each fourth frame has 1 ms of delay and holds up the three after it: frame 0 is planned for 1,001,576, frame 4 for 1,401,576, and so on.
    // Alone the others would arrive earlier, frame 2 at 501,576
    let by_hand = (0..20u64).map(|k| (k, [1_001_576, 1_401_576, 1_801_576, 2_201_576, 2_601_576][k as usize / 4])).collect::<Vec<_>>();
    assert_eq!(moments(&whole), by_hand);
    let mut lost = 0;
    for seed in 1..=40 {
        let said = Plan { seed, ..cable(make) }.run(&[&[set(0, "loss", share("0.5"))], &list[..]].concat(), S);
        assert_eq!(moments(&said), by_hand, "seed {seed}");
        lost += said.end().1;
    }
    assert!((300..500).contains(&lost), "about half of 800, not {lost}");
}

/// Ruled on 2 January 2027: a frame has 14 bytes in front, two addresses and a type. A shorter one is a fault of the port that sends it, and is not carried.
/// 14 bytes are a frame: 72 byte times and the delay, and 14 bytes arrive.
fn a_frame_without_its_head_is_a_fault(make: Make) {
    for length in [0, 1, 13] {
        let said = cable(make).run(&[offer(5, "a.eth", frame(length, 1))], S);
        assert_eq!((said.lines.clone(), said.end()), (vec!["5 fault a.eth".to_string()], (0, 0, 0)), "{length} bytes");
    }
    let said = cable(make).run(&[offer(0, "a.eth", frame(14, 1))], S);
    assert_eq!((said.only(&["fault"]).len(), said.heard("b.eth"), said.end()), (0, vec!["1576 frame 14:01".to_string()], (1, 0, 0)));
}

/// It is looked at before plug, power and queue: the port hears the same fault, and nothing is dropped.
fn such_a_fault_comes_before_everything_else(make: Make) {
    for gone in [plug as fn(u64, &str, bool) -> (u64, Do), power] {
        let said = cable(make).run(&[gone(0, "a.eth", false), offer(5, "a.eth", frame(13, 1))], S);
        assert_eq!((said.only(&["fault", "drop", "tx"]), said.end()), (vec!["5 fault a.eth"], (0, 0, 0)));
    }
    // 14 bytes on the wire until 576, and room for 14
    let said = queue(make, 14, &[(0, 14), (1, 13)]);
    assert_eq!((said.only(&["fault", "drop", "says", "shows"]), said.end()), (vec!["1 fault a.eth", "1000000 shows a.eth.dropped=0"], (1, 0, 0)));
}

/// It takes no number, no place in the queue and no draw of luck: without the lines of the faults everything is as if they had not been sent. Room for three
/// frames of 14 bytes, which come in one instant each 10,000 ns, and a loss of one half.
fn such_a_fault_leaves_no_trace(make: Make) {
    let good: Vec<_> = (0..30).map(|k| offer(k / 3 * 10_000, "a.eth", frame(14, k as u8))).collect();
    let bad: Vec<_> = (0..10).map(|k| offer(k * 10_000, "a.eth", frame(13, 99))).collect();
    for seed in 1..=5 {
        let mut plan = Plan { seed, ..cable(make) };
        plan.ends[0] = socket("a.eth", GBIT, 42);
        let run = |offers: &[(u64, Do)]| plan.run(&[&[set(0, "loss", share("0.5"))], offers].concat(), S);
        let (without, with) = (run(&good), run(&[&bad[..], &good[..]].concat()));
        assert_eq!((with.only(&["fault"]).len(), without.only(&["drop"]).len()), (10, 0));
        assert_eq!((with.only(&["tx", "rx", "drop", "says"]), with.end()), (without.only(&["tx", "rx", "drop", "says"]), without.end()), "seed {seed}");
    }
}

checks![
    what_a_cable_is,
    what_can_change,
    two_frames,
    short_frames_are_filled,
    the_slower_socket_counts,
    two_directions,
    the_longest_frame,
    a_full_queue,
    exactly_full,
    a_queue_without_a_limit,
    two_are_refused_in_one_instant,
    a_frame_that_is_lost_by_luck,
    luck_counts_every_frame,
    the_delay_changes,
    a_loss_of_all_is_no_cut,
    a_waiting_frame_keeps_its_values,
    a_cut_and_a_repair,
    what_a_cut_leaves,
    who_is_told,
    a_plug_in_a_cut_cable,
    the_sender_loses_its_power,
    the_receiver_gets_its_power,
    a_restart_while_the_frame_is_far_away,
    the_plug_of_the_receiver_is_back_in_time,
    a_frame_is_sent_while_the_plug_is_out,
    the_receiver_goes_away_in_the_instant_of_the_arrival,
    the_same_state_twice,
];

/// Checks that wait for a repair of the real link.
const WAITING: &[(&str, Check)] = &[
    ("a_lost_frame_holds_up_the_next_one", a_lost_frame_holds_up_the_next_one),
    ("luck_changes_no_arrival", luck_changes_no_arrival),
    ("a_frame_without_its_head_is_a_fault", a_frame_without_its_head_is_a_fault),
    ("such_a_fault_comes_before_everything_else", such_a_fault_comes_before_everything_else),
    ("such_a_fault_leaves_no_trace", such_a_fault_leaves_no_trace),
];
mod waiting {
    #[test]
    #[ignore = "M3-W4d"]
    fn a_lost_frame_holds_up_the_next_one() {
        super::a_lost_frame_holds_up_the_next_one(&mm_links::make);
    }
    #[test]
    #[ignore = "M3-W4d"]
    fn luck_changes_no_arrival() {
        super::luck_changes_no_arrival(&mm_links::make);
    }
    #[test]
    #[ignore = "M3-W4d"]
    fn a_frame_without_its_head_is_a_fault() {
        super::a_frame_without_its_head_is_a_fault(&mm_links::make);
    }
    #[test]
    #[ignore = "M3-W4d"]
    fn such_a_fault_comes_before_everything_else() {
        super::such_a_fault_comes_before_everything_else(&mm_links::make);
    }
    #[test]
    #[ignore = "M3-W4d"]
    fn such_a_fault_leaves_no_trace() {
        super::such_a_fault_leaves_no_trace(&mm_links::make);
    }
}

// ---- A small cable of our own, right and wrong -----------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    NoPauseBetween,
    NotFilled,
    OwnSocketOnly,
    AddsRoundedBits,
    OneWire,
    NoLongest,
    NoQueue,
    AUsualRoom,
    RefusesWithoutARoom,
    WireTakesNoPlace,
    PlaceUntilThePortIsFree,
    FullIsTooMuch,
    CountsWhatStandsOnTheWire,
    OneReportEach,
    LostBeforeTheWire,
    LostTakesNoTime,
    CutLeavesNoRx,
    LostOnlyIfStillCut,
    SilentForTheUnplugged,
    TellsThePowerless,
    TakesARateOfNothing,
    MadeWithARateOfNothing,
    SaysNothingOfCut,
    CountsOnlyDraws,
    Overtakes,
    DelayOfNow,
    LossOnTheWay,
    ValuesOfTheBegin,
    DeadCut,
    SentInACut,
    TellsNobody,
    ComesUpInACut,
    LastBitPasses,
    WaitingStays,
    PowerAtOnce,
    PowerAtTheArrival,
    PowerWhenItWasSent,
    PlugBackInTime,
    PlugOnlyAtTheArrival,
    ChangesLast,
    CutTwice,
    TakesAnyChange,
    MadeOfAnything,
    LuckHoldsNothingUp,
    CutHoldsNothingUp,
    BrokenOffHoldsUp,
    NoShortest,
    ShortestIs15,
    PlugBeforeTheLength,
    QueueBeforeTheLength,
    FaultCountsForTheLuck,
    FaultTakesANumber,
    FaultTakesAPlace,
}

#[derive(Clone)]
struct Values {
    delay: u64,
    loss: Share,
    limit: Option<u64>,
}

struct Frame {
    n: u64,
    at: u64,
    data: Data,
    with: Values,
    /// Set when it begins
    starts: u64,
    ends: u64,
    arrives: u64,
    lost: bool,
    /// Lost by luck
    luck: bool,
    /// Its sender lost its power before its last bit had left
    broke: bool,
}

struct Way {
    name: PortName,
    rate: u64,
    /// None: no limit
    room: Option<u64>,
    plugged: bool,
    power: Option<u64>,
    values: Values,
    waiting: Vec<Frame>,
    going: Vec<Frame>,
    free: u64,
    count: u64,
    dropped: i64,
}

struct Cable {
    wrong: Wrong,
    ways: Vec<Way>,
    seed: Seed,
    cut: bool,
    offered: u64,
    delivered: u64,
    lost: u64,
    drops: Vec<Dropped>,
    reports: Vec<(u64, Report)>,
}

fn wrong_cable(wrong: Wrong, spec: &LinkSpec, ends: &[(PortName, PortSpec)], seed: &Seed) -> Made {
    if wrong != Wrong::MadeOfAnything && (spec.sends_again || !spec.settings.is_empty() || ends.len() != 2) {
        return Err("refused".into());
    }
    let way = |(name, facts): &(PortName, PortSpec)| match &facts.line {
        Some(Line::Ethernet(line)) => Ok(Way {
            name: name.clone(),
            rate: line.rate.get(),
            room: match (line.queue_bytes, wrong) {
                (None, Wrong::AUsualRoom) => Some(WIDE),
                (None, Wrong::RefusesWithoutARoom) => return Err("no queue".into()),
                (room, _) => room.map(Count::get),
            },
            plugged: true,
            power: Some(0),
            values: Values { delay: 0, loss: Share::NONE, limit: None },
            waiting: vec![],
            going: vec![],
            free: 0,
            count: 0,
            dropped: 0,
        }),
        _ => Err("no socket".to_string()),
    };
    let ways = ends.iter().map(way).collect::<Result<_, _>>()?;
    let mut cable = Cable { wrong, ways, seed: seed.clone(), cut: false, offered: 0, delivered: 0, lost: 0, drops: vec![], reports: vec![] };
    for (key, value) in &spec.conditions {
        let begins = LinkChange::Set { key: key.clone(), value: value.clone(), from: None };
        if let Err(why) = cable.change(Time::ZERO, &begins) {
            if wrong != Wrong::MadeOfAnything && (wrong != Wrong::MadeWithARateOfNothing || key != "rate_limit") {
                return Err(why.to_string());
            }
        }
    }
    Ok(if wrong == Wrong::ChangesLast { Box::new(ChangesLast(Box::new(cable), vec![])) } else { Box::new(cable) })
}

impl Cable {
    fn is(&self, name: &PortName) -> Option<usize> {
        self.ways.iter().position(|w| w.name == *name)
    }
    fn up(&self) -> bool {
        (!self.cut || self.wrong == Wrong::ComesUpInACut) && self.ways.iter().all(|w| w.plugged && w.power.is_some())
    }
    fn tell(&mut self, now: u64, i: usize, up: bool) {
        if self.wrong != Wrong::TellsNobody && (self.ways[i].power.is_some() || self.wrong == Wrong::TellsThePowerless) {
            self.reports.push((now + 1000, Report::new(self.ways[i].name.clone(), What::Up(up))));
        }
    }
    /// What is on its way in this direction is lost when it would have arrived, and what waits at once.
    fn lose(&mut self, i: usize) {
        let way = &mut self.ways[i];
        match self.wrong {
            Wrong::CutLeavesNoRx => self.lost += std::mem::take(&mut way.going).len() as u64,
            Wrong::LostOnlyIfStillCut => (),
            _ => way.going.iter_mut().for_each(|f| f.lost = true),
        }
        for f in std::mem::take(&mut way.waiting) {
            self.lost += 1;
            self.drops.push(Dropped::new(count(f.n), way.name.clone(), Why::Cut));
        }
    }
}

impl Link for Cable {
    fn facts(&self) -> LinkFacts {
        let mut facts = LinkFacts::new(1000);
        facts.ports_notice_cut = true;
        facts
    }
    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        let i = self.is(from).ok_or_else(|| LinkError::NotMyPort(from.clone()))?;
        if let Offer::Ethernet(f) = item {
            let (length, way) = (f.frame.data.len() as u64, &mut self.ways[i]);
            let waits = way.waiting.iter().chain(way.going.iter().filter(|f| at.ns() < f.ends)).map(|f| f.data.data.len() as u64).sum::<u64>();
            let hidden = match self.wrong {
                Wrong::NoShortest => true,
                Wrong::PlugBeforeTheLength => !way.plugged || way.power.is_none(),
                Wrong::QueueBeforeTheLength => way.room.is_some_and(|room| waits + length > room),
                _ => false,
            };
            if length < if self.wrong == Wrong::ShortestIs15 { 15 } else { 14 } && !hidden {
                way.count += u64::from(self.wrong == Wrong::FaultCountsForTheLuck);
                self.offered += u64::from(self.wrong == Wrong::FaultTakesANumber);
                self.lost += u64::from(self.wrong == Wrong::FaultTakesANumber);
                if let (Wrong::FaultTakesAPlace, Some(room)) = (self.wrong, &mut way.room) {
                    *room = room.saturating_sub(length);
                }
                return Err(LinkError::AtFault { port: from.clone(), why: "a frame has 14 bytes in front".into() });
            }
        }
        let data = match item {
            Offer::Ethernet(f) if f.frame.data.len() <= 1514 || self.wrong == Wrong::NoLongest => f.frame.clone(),
            _ => return Err(LinkError::AtFault { port: from.clone(), why: "sent what this cable cannot carry".into() }),
        };
        let cut = self.cut && self.wrong != Wrong::DeadCut && self.wrong != Wrong::SentInACut;
        let n = self.offered;
        self.offered += 1;
        let way = &mut self.ways[i];
        let hit = self.seed.for_link("cable", "loss", &from.to_string(), way.count, None).hits(way.values.loss);
        way.count += u64::from(self.wrong != Wrong::CountsOnlyDraws || way.values.loss != Share::NONE);
        let wrong = self.wrong;
        let length = |data: &Data| match data.data.len() as u64 {
            length if wrong == Wrong::CountsWhatStandsOnTheWire => 8 + length.max(60) + 4,
            length => length,
        };
        let on_the_wire = |f: &&Frame| match wrong {
            Wrong::WireTakesNoPlace => false,
            Wrong::PlaceUntilThePortIsFree => at.ns() < f.ends + 96,
            _ => at.ns() < f.ends,
        };
        let full = way.waiting.iter().chain(way.going.iter().filter(on_the_wire)).map(|f| length(&f.data)).sum::<u64>() + length(&data);
        let why = if cut || !way.plugged {
            Why::Cut
        } else if hit && wrong == Wrong::LostBeforeTheWire {
            Why::Loss
        } else if way.room.is_some_and(|room| full > room || full == room && wrong == Wrong::FullIsTooMuch) && wrong != Wrong::NoQueue {
            way.dropped += 1;
            let when = at.ns() + 1000;
            let mine = |r: &&mut (u64, Report)| r.0 == when && r.1.to == *from && matches!(r.1.what, What::QueueFull { .. });
            match self.reports.iter_mut().find(mine) {
                Some((_, Report { what: What::QueueFull { count: sum }, .. })) if wrong != Wrong::OneReportEach => *sum = sum.plus(1).unwrap(),
                _ => self.reports.push((when, Report::new(from.clone(), What::QueueFull { count: count(1) }))),
            }
            Why::QueueFull
        } else {
            way.waiting.push(Frame { n, at: at.ns(), data, with: way.values.clone(), starts: 0, ends: 0, arrives: 0, lost: hit, luck: hit, broke: false });
            return Ok(());
        };
        self.lost += 1;
        self.drops.push(Dropped::new(count(n), from.clone(), why));
        Ok(())
    }
    fn decide(&mut self, t: Time, out: &mut Vec<Sent>) {
        let now = t.ns();
        let slower = self.ways.iter().map(|w| w.rate).min().unwrap();
        let taken = self.ways.iter().map(|w| w.free).max().unwrap();
        for i in 0..self.ways.len() {
            let (to, there) = (self.ways[1 - i].name.clone(), self.ways[1 - i].plugged || self.wrong == Wrong::PlugOnlyAtTheArrival);
            let free = if self.wrong == Wrong::OneWire { taken.max(self.ways[0].free) } else { self.ways[i].free };
            let way = &mut self.ways[i];
            if free > now || way.waiting.is_empty() {
                continue;
            }
            let mut f = way.waiting.remove(0);
            f.lost |= !there;
            if self.wrong == Wrong::ValuesOfTheBegin {
                f.with = way.values.clone();
            }
            let rate = if self.wrong == Wrong::OwnSocketOnly { way.rate } else { slower };
            let rate = BitRate::new(f.with.limit.map_or(rate, |l| l.min(rate))).unwrap();
            let filled = f.data.data.len().max(if self.wrong == Wrong::NotFilled { 0 } else { 60 }) as u64;
            let bytes = 8 + filled + 4;
            let time = |bytes: u64| if self.wrong == Wrong::AddsRoundedBits { bytes * 8 * span(1, rate).unwrap() } else { span(bytes * 8, rate).unwrap() };
            (f.starts, f.ends) = (now, now + time(bytes));
            way.free = now + time(bytes + if self.wrong == Wrong::NoPauseBetween { 0 } else { 12 });
            if f.lost && self.wrong == Wrong::LostTakesNoTime {
                way.free = now + 1;
            }
            f.arrives = f.ends + 1000 + f.with.delay;
            if self.wrong != Wrong::Overtakes {
                let holds = |g: &&Frame| match self.wrong {
                    Wrong::BrokenOffHoldsUp => true,
                    Wrong::LuckHoldsNothingUp => !g.broke && !g.luck,
                    Wrong::CutHoldsNothingUp => !g.broke && (!g.lost || g.luck),
                    _ => !g.broke,
                };
                f.arrives = f.arrives.max(way.going.iter().filter(holds).map(|g| g.arrives).max().unwrap_or(0));
            }
            let item = Item::Ethernet(Ethernet::new(f.data.clone(), t, kit::t(f.ends)));
            out.push(Sent::new(count(f.n), way.name.clone(), item, vec![Leg::new(to, kit::t(f.arrives))]));
            way.going.push(f);
        }
    }
    fn next(&self) -> Option<Time> {
        let of = |w: &Way| w.going.iter().map(|f| f.arrives).chain((!w.waiting.is_empty()).then_some(w.free)).collect::<Vec<_>>();
        self.ways.iter().flat_map(of).chain(self.reports.iter().map(|r| r.0)).min().map(kit::t)
    }
    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>) {
        let now = t.ns();
        for i in 0..self.ways.len() {
            let there = &self.ways[1 - i];
            let (takes, power, wrong) = (!(self.cut && self.wrong == Wrong::LostOnlyIfStillCut) && there.plugged, there.power, self.wrong);
            let (to, way) = (there.name.clone(), &mut self.ways[i]);
            for f in take_if(&mut way.going, |f| f.arrives == now) {
                let later = now - f.ends;
                // Since when it must have had its power: before the first bit was there
                let since = match wrong {
                    Wrong::PowerAtOnce => f.starts + later + 1,
                    Wrong::PowerAtTheArrival => now,
                    Wrong::PowerWhenItWasSent => f.starts,
                    _ => f.starts + later,
                };
                let good = takes && !f.lost && power.is_some_and(|from| from <= since);
                *(if good { &mut self.delivered } else { &mut self.lost }) += 1;
                let item = Item::Ethernet(Ethernet::new(f.data, kit::t(f.starts + later), t));
                let (items, lost) = if good { (vec![item], vec![]) } else { (vec![], vec![0]) };
                out.push(Delivery::new(count(f.n), way.name.clone(), to.clone(), kit::t(f.at), items, lost));
            }
        }
    }
    fn counters(&self) -> Counters {
        Counters::new(count(self.delivered), count(self.lost), count(self.offered - self.delivered - self.lost)).unwrap()
    }
    fn change(&mut self, t: Time, change: &LinkChange) -> Result<(), ChangeError> {
        self.can_change(change)?;
        let now = t.ns();
        let was = self.up();
        match change {
            LinkChange::Cut | LinkChange::Restore => {
                let cut = matches!(change, LinkChange::Cut);
                let same = self.cut == cut && self.wrong != Wrong::CutTwice;
                self.cut = cut;
                if same || self.wrong == Wrong::DeadCut {
                    return Ok(());
                }
                if cut && self.wrong != Wrong::SentInACut {
                    (0..2).for_each(|i| self.lose(i));
                }
                let up = self.up();
                (0..2).for_each(|i| self.tell(now, i, up));
            }
            LinkChange::Plug { port, inside } => {
                let i = self.is(port).unwrap();
                if self.ways[i].plugged == *inside {
                    return Ok(());
                }
                self.ways[i].plugged = *inside;
                if !inside {
                    self.lose(i);
                    if self.wrong != Wrong::PlugBackInTime {
                        self.ways[1 - i].going.iter_mut().for_each(|f| f.lost = true);
                    }
                }
                if !inside && was && self.wrong != Wrong::SilentForTheUnplugged {
                    self.tell(now, i, false);
                }
                self.joined(now, i, *inside, was);
            }
            LinkChange::Power { port, on } => {
                let i = self.is(port).unwrap();
                if self.ways[i].power.is_some() == *on {
                    return Ok(());
                }
                self.ways[i].power = on.then_some(now + 1);
                if !on && was && self.wrong == Wrong::TellsThePowerless {
                    self.tell(now, i, false);
                }
                if !on && self.wrong != Wrong::WaitingStays {
                    let way = &mut self.ways[i];
                    let early = u64::from(self.wrong == Wrong::LastBitPasses);
                    way.going.iter_mut().filter(|f| f.ends >= now + early).for_each(|f| (f.lost, f.broke) = (true, true));
                    for f in std::mem::take(&mut way.waiting) {
                        self.lost += 1;
                        self.drops.push(Dropped::new(count(f.n), way.name.clone(), Why::NoPower));
                    }
                }
                self.joined(now, i, *on, was);
            }
            LinkChange::Set { key, value, from } => {
                for way in self.ways.iter_mut().filter(|w| from.as_ref().is_none_or(|from| *from == Sender::Port(w.name.clone()))) {
                    match (key.as_str(), value) {
                        ("delay", Value::Whole(ns)) => {
                            way.values.delay = ns.get() as u64;
                            if self.wrong == Wrong::DelayOfNow {
                                way.going.iter_mut().for_each(|f| f.arrives = f.ends + 1000 + way.values.delay);
                                way.going.retain(|f| f.arrives > now);
                            }
                        }
                        ("loss", Value::Decimal(share)) => {
                            way.values.loss = Share::new(*share).unwrap();
                            if self.wrong == Wrong::LossOnTheWay && way.values.loss != Share::NONE {
                                way.going.iter_mut().for_each(|f| f.lost = true);
                            }
                        }
                        (_, Value::Decimal(rate)) => way.values.limit = Some(rate.get().to_string().parse().unwrap()),
                        _ => unreachable!(),
                    }
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }
    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError> {
        if matches!(change, LinkChange::Set { key, value: Value::Decimal(rate), .. } if key == "rate_limit" && rate.get().is_zero()) && self.wrong != Wrong::TakesARateOfNothing {
            return Err(ChangeError::new(if self.wrong == Wrong::SaysNothingOfCut { "no" } else { "nothing could ever leave; to stop a link, cut it" }));
        }
        let good = match change {
            LinkChange::Cut | LinkChange::Restore => true,
            LinkChange::Plug { port, .. } | LinkChange::Power { port, .. } => self.is(port).is_some(),
            LinkChange::Set { key, value, from } => {
                let value = match (key.as_str(), value) {
                    ("delay", Value::Whole(ns)) => ns.get() >= 0,
                    ("loss", Value::Decimal(share)) => Share::new(*share).is_ok(),
                    ("rate_limit", Value::Decimal(rate)) => rate.get() >= mm_types::Decimal::ZERO,
                    _ => false,
                };
                value && from.as_ref().is_none_or(|from| matches!(from, Sender::Port(p) if self.is(p).is_some()))
            }
            _ => false,
        };
        if good || self.wrong == Wrong::TakesAnyChange { Ok(()) } else { Err(ChangeError::new("no")) }
    }
    fn report(&mut self, t: Time, out: &mut Vec<Report>) {
        out.extend(take_if(&mut self.reports, |r| r.0 == t.ns()).into_iter().map(|r| r.1));
    }
    fn drops(&mut self, _: Time, out: &mut Vec<Dropped>) {
        self.drops.sort_by_key(|d| d.n);
        out.append(&mut self.drops);
    }
    fn outputs(&self, _: Time, out: &mut std::collections::BTreeMap<String, Value>) {
        out.insert("up".into(), Value::Switch(!self.cut));
        for way in &self.ways {
            out.insert(format!("{}.dropped", way.name), whole(way.dropped));
        }
    }
}

impl Cable {
    /// One end came or went.
    fn joined(&mut self, now: u64, i: usize, came: bool, was: bool) {
        let up = self.up();
        if came {
            self.tell(now, i, up);
        }
        if up != was {
            self.tell(now, 1 - i, up);
        }
    }
}

#[test]
fn every_check_can_be_passed_and_finds_its_wrong_cable() {
    macro_rules! wrong {
        ($($what:ident: $($check:ident),*;)*) => {
            &[$((stringify!($what), &|s: &LinkSpec, e: &[(PortName, PortSpec)], seed: &Seed| wrong_cable(Wrong::$what, s, e, seed), &[$(stringify!($check)),*])),*]
        };
    }
    let wrong: &[(&str, Make, &[&str])] = wrong![
        NoPauseBetween: two_frames, short_frames_are_filled;
        NotFilled: short_frames_are_filled;
        OwnSocketOnly: the_slower_socket_counts;
        AddsRoundedBits: the_slower_socket_counts;
        OneWire: two_directions;
        NoLongest: the_longest_frame;
        NoQueue: a_full_queue, exactly_full;
        AUsualRoom: a_queue_without_a_limit;
        RefusesWithoutARoom: a_queue_without_a_limit;
        WireTakesNoPlace: a_full_queue, exactly_full, a_frame_that_is_lost_by_luck;
        PlaceUntilThePortIsFree: a_full_queue;
        FullIsTooMuch: a_full_queue, exactly_full;
        CountsWhatStandsOnTheWire: a_full_queue, exactly_full;
        OneReportEach: two_are_refused_in_one_instant;
        LostBeforeTheWire: a_frame_that_is_lost_by_luck;
        LostTakesNoTime: a_frame_that_is_lost_by_luck;
        CutLeavesNoRx: a_cut_and_a_repair, what_a_cut_leaves;
        LostOnlyIfStillCut: what_a_cut_leaves;
        SilentForTheUnplugged: who_is_told;
        TellsThePowerless: who_is_told;
        TakesARateOfNothing: what_can_change;
        MadeWithARateOfNothing: what_a_cable_is;
        SaysNothingOfCut: what_a_cable_is, what_can_change;
        CountsOnlyDraws: luck_counts_every_frame;
        Overtakes: the_delay_changes;
        DelayOfNow: the_delay_changes;
        LossOnTheWay: a_loss_of_all_is_no_cut;
        ValuesOfTheBegin: a_waiting_frame_keeps_its_values;
        DeadCut: a_cut_and_a_repair, a_loss_of_all_is_no_cut;
        SentInACut: a_cut_and_a_repair;
        TellsNobody: a_cut_and_a_repair, who_is_told;
        ComesUpInACut: a_plug_in_a_cut_cable;
        LastBitPasses: the_sender_loses_its_power;
        WaitingStays: the_sender_loses_its_power;
        PowerAtOnce: the_receiver_gets_its_power, a_restart_while_the_frame_is_far_away;
        PowerAtTheArrival: the_receiver_gets_its_power, a_restart_while_the_frame_is_far_away;
        PowerWhenItWasSent: the_receiver_gets_its_power, a_restart_while_the_frame_is_far_away;
        PlugBackInTime: the_plug_of_the_receiver_is_back_in_time;
        PlugOnlyAtTheArrival: a_frame_is_sent_while_the_plug_is_out;
        ChangesLast: the_receiver_goes_away_in_the_instant_of_the_arrival, a_cut_and_a_repair;
        CutTwice: the_same_state_twice;
        TakesAnyChange: what_can_change;
        MadeOfAnything: what_a_cable_is;
        LuckHoldsNothingUp: a_lost_frame_holds_up_the_next_one, luck_changes_no_arrival;
        CutHoldsNothingUp: a_lost_frame_holds_up_the_next_one;
        BrokenOffHoldsUp: a_lost_frame_holds_up_the_next_one;
        LastBitPasses: a_lost_frame_holds_up_the_next_one;
        NoShortest: a_frame_without_its_head_is_a_fault, such_a_fault_comes_before_everything_else;
        ShortestIs15: a_frame_without_its_head_is_a_fault;
        PlugBeforeTheLength: such_a_fault_comes_before_everything_else;
        QueueBeforeTheLength: such_a_fault_comes_before_everything_else;
        FaultCountsForTheLuck: such_a_fault_leaves_no_trace;
        FaultTakesANumber: such_a_fault_leaves_no_trace;
        FaultTakesAPlace: such_a_fault_leaves_no_trace;
    ];
    try_checks(&[CHECKS, WAITING].concat(), &|s, e, seed| wrong_cable(Wrong::Nothing, s, e, seed), wrong);
}
