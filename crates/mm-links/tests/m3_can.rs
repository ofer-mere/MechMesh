//! Rule tests of the CAN bus: rules 1, 2, 8, 10 and 12 of `docs/design/exact-rules.md`, and the documentation of `Link`.
//!
//! 500 kbit/s, so one bit is 2,000 ns; the smallest delay is 1,000 ns. A frame of S stuffed bits (they are compared with can-utils
//! in `mm-types/tests/m3_can_lengths.rs`) arrives (S + 9) bits and one delay after its begin, and the bus is free after S + 13 bits:
//!
//! | | S | arrives after | its own end after | bus free after |
//! |---|---|---|---|---|
//! | `A` 201 `01100e` | 63 | 145,000 | 146,000 | 152,000 |
//! | `B` 100 `01..08` | 109 | 237,000 | 238,000 | 244,000 |

mod m3_kit;
use m3_kit as kit;

use kit::*;
use mm_contract::*;
use mm_types::{BitRate, ExactDecimal, Seed, Share, Time};

const S: u64 = 1_000_000_000;
const MS: u64 = 1_000_000;

fn a() -> Offer {
    Offer::Can(OfferedCan::new(0x201, [0x01, 0x10, 0x0e]))
}
fn a_replacing() -> Offer {
    let mut frame = OfferedCan::new(0x201, [0x01, 0x10, 0x0e]);
    frame.replace = true;
    Offer::Can(frame)
}
fn b() -> Offer {
    Offer::Can(OfferedCan::new(0x100, [1, 2, 3, 4, 5, 6, 7, 8]))
}
/// A frame of as many bits as `B`'s table row says for 555: S = 99.
fn u() -> Offer {
    Offer::Can(OfferedCan::new(0x555, [0x55; 8]))
}

fn node(name: &str, rate: u64, queue: u64) -> (PortName, PortSpec) {
    (port(name), PortSpec::new("can", true, Some(Line::Can(CanLine::new(BitRate::new(rate).unwrap(), count(queue))))))
}

fn bus<'a>(make: Make<'a>, names: &[&str]) -> Plan<'a> {
    let ends: Vec<_> = names.iter().map(|name| node(name, 500_000, 14)).collect();
    let mut spec = LinkSpec::new("bus", "core/can-bus", "can-bus", count(1000), ends.iter().map(|(name, _)| name.clone()).collect());
    spec.sends_again = true;
    Plan { make, spec, ends, seed: 1 }
}

/// The first seed with which the attempts 0, 1, 2 .. of `a.can` are disturbed as `wanted` says, at a share of one half.
fn seed_with(wanted: &[bool]) -> u64 {
    let half = Share::new(ExactDecimal::parse("0.5").unwrap()).unwrap();
    let is = |seed: u64, n: usize| Seed::from(seed).for_link("bus", "disturbed", "a.can", n as u64, None).hits(half);
    (1..).find(|seed| wanted.iter().enumerate().all(|(n, hit)| is(*seed, n) == *hit)).unwrap()
}

// ---- What is made, and what is refused ------------------------------------------------------------------------------------------------------

/// `LinkFacts` and `make`: `can-bus` refuses `sends_again: false`, and nothing is ignored without a word.
fn what_a_bus_is(make: Make) {
    let good = bus(make, &["a.can", "b.can"]);
    let facts = good.link().facts();
    assert_eq!((facts.smallest_delay_ns, facts.keeps_order, facts.ports_notice_cut, facts.sends_again), (1000, true, false, true));
    let refused = |change: &dyn Fn(&mut Plan)| {
        let mut plan = bus(make, &["a.can", "b.can"]);
        change(&mut plan);
        assert!(plan.made().is_err_and(|sentence| !sentence.is_empty()));
    };
    refused(&|plan| plan.spec.sends_again = false);
    // CAN has no silent loss (F6)
    refused(&|plan| drop(plan.spec.conditions.insert("loss".into(), share("0.1"))));
    refused(&|plan| drop(plan.spec.settings.insert("colour".into(), whole(1))));
    refused(&|plan| plan.ends[1].1 = PortSpec::new("gpio", true, Some(Line::Signal(SignalLine::new(PinRole::Input)))));
    refused(&|plan| plan.ends[1].1 = PortSpec::new("can", true, None));
}

/// The last five rows come from the types: this bus carries classic data frames with 11 bits only. A fault is not counted.
fn what_a_bus_cannot_carry(make: Make) {
    let odd = |change: &dyn Fn(&mut OfferedCan)| {
        let mut frame = OfferedCan::new(0x7ff, [0; 8]);
        change(&mut frame);
        Offer::Can(frame)
    };
    let list = [
        offer(1, "a.can", Offer::level(Level::High)),
        offer(2, "a.can", odd(&|f| f.id = 0x800)),
        offer(3, "a.can", odd(&|f| f.data = Data::new([0; 9]))),
        offer(4, "a.can", odd(&|f| f.extended = true)),
        offer(5, "a.can", odd(&|f| f.remote = true)),
        offer(6, "a.can", odd(&|_| {})),
    ];
    let said = bus(make, &["a.can", "b.can"]).run(&list, S);
    assert_eq!(said.only(&["fault"]), ["1 fault a.can", "2 fault a.can", "3 fault a.can", "4 fault a.can", "5 fault a.can"]);
    assert_eq!((said.end(), said.tx[0].1.n), ((1, 0, 0), count(0)));
}

fn what_can_change(make: Make) {
    let plan = bus(make, &["a.can", "b.can"]);
    takes_the_common_changes(&plan, "a.can");
    let disturbed = |value: Value, from: Option<Sender>| plan.takes(&LinkChange::Set { key: "disturbed".into(), value, from });
    assert!(disturbed(share("0"), None) && disturbed(share("0.05"), None) && disturbed(share("1"), None));
    assert!(!disturbed(share("1.5"), None) && !disturbed(share("-0.1"), None) && !disturbed(Value::Switch(true), None));
    assert!(!disturbed(share("0.1"), Some(Sender::Side("left".into()))), "a bus has no sides");
}

// ---- Length, order, load -------------------------------------------------------------------------------------------------------------------

/// Delay with waiting, with every time that the records hold. Without the pause A arrives at 1,383,000, without stuff bits at
/// 1,357,000 (98 + 13 + 58 + 9 = 178 bits), first come first served (or by name) at 1,145,000.
fn two_frames_in_one_instant(make: Make) {
    let said = bus(make, &["a.can", "b.can"]).run(&[offer(MS, "a.can", a()), offer(MS, "b.can", b())], S);
    let can = |id, data: &[u8], starts, ends| Item::Can(Can::new(OfferedCan::new(id, data), t(starts), t(ends)));
    let long = [1, 2, 3, 4, 5, 6, 7, 8];
    let first = Sent::new(count(1), port("b.can"), can(0x100, &long, 1_000_000, 1_238_000), vec![Leg::new(port("a.can"), t(1_237_000))]);
    let second = Sent::new(count(0), port("a.can"), can(0x201, &[1, 0x10, 0x0e], 1_244_000, 1_390_000), vec![Leg::new(port("b.can"), t(1_389_000))]);
    assert_eq!(said.tx, [(1_000_000, first), (1_244_000, second)]);
    // At the receiver every time has the delay. A frame arrives before its own `ends`. `sent_at` is when the port got the frame, not 1,244,000
    let first = Delivery::new(count(1), port("b.can"), port("a.can"), t(MS), vec![can(0x100, &long, 1_001_000, 1_239_000)], vec![]);
    let second = Delivery::new(count(0), port("a.can"), port("b.can"), t(MS), vec![can(0x201, &[1, 0x10, 0x0e], 1_245_000, 1_391_000)], vec![]);
    assert_eq!(said.rx, [(1_237_000, first), (1_389_000, second)]);
}

/// 1,000 frames of 152,000 ns in each second are 15.2 %, in the first one too, and until 0.5 s (500 frames in 0.5 s). Without
/// stuff bits 14.2 %, without the pause 14.6 %.
fn load_of_a_thousand_frames(make: Make) {
    let mut list: Vec<_> = (0..2500).map(|k| offer(k * MS, "a.can", a())).collect();
    list.extend([S / 2, S, 3 * S / 2, 2 * S, 2 * S + 5].map(|at| look(at, &["load"])));
    let said = bus(make, &["a.can", "b.can"]).run(&list, 2 * S + 5);
    let shown = said.only(&["shows"]);
    assert_eq!(shown[1..], ["1000000000 shows load=0.152", "1500000000 shows load=0.152", "2000000000 shows load=0.152", "2000000005 shows load=0.152"]);
    assert_eq!(shown[0], "500000000 shows load=0.152");
}

/// "Share of the last whole second (grid from 0)": a frame from 0.9999 s to 1.000052 s belongs to both, 100 us to the first and 52 us to
/// the second. In the third second nobody sends.
fn load_over_the_edge_of_a_second(make: Make) {
    let list = [offer(S - 100_000, "a.can", a()), look(S + 1, &["load"]), look(2 * S, &["load"]), look(3 * S - 1, &["load"]), look(3 * S, &["load"])];
    let said = bus(make, &["a.can", "b.can"]).run(&list, 3 * S);
    assert_eq!(said.only(&["shows"]), ["1000000001 shows load=0.0001", "2000000000 shows load=0.000052", "2999999999 shows load=0.000052", "3000000000 shows load=0"]);
}

/// "The lowest identifier of all waiting frames, also inside one port", and rule 12.1: a frame that is offered in the very instant in which the
/// bus gets free competes. The port of `c` sends 201 before 100; 050 comes when the first frame leaves the bus free, at 152,000.
fn the_lowest_identifier_goes_first(make: Make) {
    let list = [offer(0, "a.can", a()), offer(1, "c.can", u()), offer(2, "c.can", a()), offer(3, "c.can", b()), offer(152_000, "a.can", Offer::Can(OfferedCan::new(0x050, [])))];
    let said = bus(make, &["a.can", "b.can", "c.can"]).run(&list, S);
    let order: Vec<_> = said.tx.iter().map(|(_, s)| (s.from.to_string(), item(&s.item))).collect();
    let words: Vec<_> = order.iter().map(|(from, item)| format!("{from} {item}")).collect();
    assert_eq!(words, ["a.can can 201:01100e", "a.can can 50:", "c.can can 100:0102030405060708", "c.can can 201:01100e", "c.can can 555:5555555555555555"]);
    assert_eq!(said.tx[1].0, 152_000);
    // Every frame reaches both other ports
    assert_eq!((said.rx.len(), said.end()), (10, (5, 0, 0)));
}

/// "Same identifier from two nodes: the one offered first, then the sender's name." Rule 8.4: `tied_with` only where the name decided.
/// `B` keeps the bus until 1,244,000. `c.can` offered its 201 first; in the second part `a` and `c` offer in one instant.
///
/// `same_identifier` "goes up by 1 at each decision at which a frame of another port with the same identifier as the winner's is waiting too, also if
/// the two were offered at different moments": in both parts once.
fn one_identifier_from_two_ports(make: Make) {
    let plan = bus(make, &["a.can", "b.can", "c.can"]);
    let said = plan.run(&[offer(MS, "b.can", b()), offer(MS + 1, "c.can", a()), offer(MS + 2, "a.can", a()), look(S, &["same_identifier"])], S);
    assert_eq!(said.only(&["shows"]), ["1000000000 shows same_identifier=1"]);
    assert_eq!(said.only(&["tx"]), ["1000000 tx 0.0 b.can can 100:0102030405060708", "1244000 tx 1.0 c.can can 201:01100e", "1396000 tx 2.0 a.can can 201:01100e"]);
    let said = plan.run(&[offer(MS, "a.can", a()), offer(MS, "c.can", a()), look(S, &["same_identifier"])], S);
    assert_eq!(said.only(&["tx", "shows"]), ["1000000 tx 0.0 a.can can 201:01100e tie c.can", "1152000 tx 1.0 c.can can 201:01100e", "1000000000 shows same_identifier=1"]);
}

/// What `same_identifier` counts is decisions, and only frames that compete: two of one port do not count, and neither does one that comes when the
/// other is on the wire. If `a` has two and `c` one, `c` waits at both decisions for a frame of `a`.
fn how_often_one_identifier_from_two_ports(make: Make) {
    let count = |list: &[(u64, Do)]| {
        let said = bus(make, &["a.can", "b.can", "c.can"]).run(&[list, &[look(S, &["same_identifier"])]].concat(), S);
        said.only(&["shows"])[0].rsplit_once('=').unwrap().1.parse::<u32>().unwrap()
    };
    assert_eq!(count(&[offer(MS, "a.can", a()), offer(MS, "a.can", a())]), 0);
    assert_eq!(count(&[offer(MS, "a.can", a()), offer(MS + 5, "c.can", a())]), 0);
    assert_eq!(count(&[offer(MS, "a.can", a()), offer(MS, "a.can", a()), offer(MS, "c.can", a())]), 2);
    // Three identifiers
    assert_eq!(count(&[offer(MS, "a.can", a()), offer(MS, "a.can", u()), offer(MS, "c.can", b())]), 0);
}

/// "That port neither gets nor acknowledges frames": with a listener at the right speed the frame passes and `slow.can` hears nothing; without
/// one it waits for ever.
fn a_port_with_another_speed(make: Make) {
    let mut plan = bus(make, &["a.can", "b.can", "slow.can"]);
    plan.ends[2] = node("slow.can", 250_000, 14);
    let said = plan.run(&[offer(0, "a.can", a())], S);
    assert_eq!(said.only(&["rx"]), ["145000 rx 0 a.can>b.can can 201:01100e @0"]);
    let mut alone = bus(make, &["a.can", "slow.can"]);
    alone.ends[1] = node("slow.can", 250_000, 14);
    let said = alone.run(&[offer(0, "a.can", a())], S);
    assert_eq!((said.lines.len(), said.end()), (0, (0, 0, 1)));
}

// ---- Disturbed ----------------------------------------------------------------------------------------------------------------------------

/// A damaged attempt keeps the bus S + 20 = 83 bits = 166,000 ns. Disturbed once from 1 ms: arrival at 1,311,000. An attempt of
/// S + 13 + 20 bits (as experiment 24 had it) gives 1,337,000; a frame that is lost never arrives.
fn disturbed_once(make: Make) {
    let plan = Plan { seed: seed_with(&[true, false]), ..bus(make, &["a.can", "b.can"]) };
    let said = plan.run(&[set(0, "disturbed", share("0.5")), offer(MS, "a.can", a()), look(S, &["resent", "count"])], S);
    assert_eq!(said.only(&["tx"]), ["1000000 tx 0.0 a.can can 201:01100e", "1166000 tx 0.1 a.can can 201:01100e"]);
    assert_eq!(said.heard("b.can"), ["1311000 can 201:01100e"]);
    assert_eq!(said.only(&["shows"]), ["1000000000 shows resent=1 count=1/0/0"]);
}

/// "The `tx` is written when the attempt begins, so its `ends` and its legs are those of an attempt that succeeds. If it does not, no `rx` follows,
/// also none that says lost. The next `tx` with the same `n` and `attempt` + 1 shows it." The first attempt is damaged, or cut at 1.1 ms; the bus is
/// free or whole again at 1,166,000 in both cases, so the records are the same.
fn a_failed_attempt_has_no_rx(make: Make) {
    let disturbed = [set(0, "disturbed", share("1")), set(1_100_000, "disturbed", share("0"))];
    for spoils in [disturbed, [cut(1_100_000), restore(1_166_000)]] {
        let said = bus(make, &["a.can", "b.can", "c.can"]).run(&[&spoils[..], &[offer(MS, "a.can", a())]].concat(), S);
        let expected = [
            "1000000 tx 0.0 a.can can 201:01100e",
            "1166000 tx 0.1 a.can can 201:01100e",
            "1311000 rx 0 a.can>b.can can 201:01100e @1000000",
            "1311000 rx 0 a.can>c.can can 201:01100e @1000000",
        ];
        assert_eq!((said.lines.iter().map(String::as_str).collect::<Vec<_>>(), said.end()), (expected.to_vec(), (1, 0, 0)));
        let legs = |at| ["b.can", "c.can"].map(|name| Leg::new(port(name), t(at))).to_vec();
        for (sent, begins) in [(&said.tx[0].1, MS), (&said.tx[1].1, 1_166_000)] {
            let planned = Item::Can(Can::new(OfferedCan::new(0x201, [1, 0x10, 0x0e]), t(begins), t(begins + 146_000)));
            assert_eq!((&sent.item, &sent.legs), (&planned, &legs(begins + 145_000)));
        }
    }
}

/// One draw for each attempt, with the count of attempts of the **port**, not of the frame: two frames, and the attempts 0 to 4 of `a.can` go
/// wrong, right, right, wrong, right. So the first frame has two attempts, and the third one too. From the frame's count (0, 1; 0, 1; ..) every
/// first attempt would go wrong.
fn luck_counts_the_attempts_of_a_port(make: Make) {
    let plan = Plan { seed: seed_with(&[true, false, false, true, false]), ..bus(make, &["a.can", "b.can"]) };
    let said = plan.run(&[set(0, "disturbed", share("0.5")), offer(MS, "a.can", a()), offer(2 * MS, "a.can", a()), offer(3 * MS, "a.can", a())], S);
    assert_eq!(said.heard("b.can"), ["1311000 can 201:01100e", "2145000 can 201:01100e", "3311000 can 201:01100e"]);
}

/// "With the share that holds when the attempt begins, also for a frame that has waited." `A` waits from 1 ms to 1,244,000. The share is 1 from
/// 1,100,000 to 1,300,000, so exactly its first attempt goes wrong, 1,244,000 to 1,410,000, and `B`, which began before, does not. With the
/// share of the moment of the offer `A` would arrive at 1,389,000.
fn disturbed_while_a_frame_waits(make: Make) {
    let list = [offer(MS, "a.can", a()), offer(MS, "b.can", b()), set(1_100_000, "disturbed", share("1")), set(1_300_000, "disturbed", share("0"))];
    let said = bus(make, &["a.can", "b.can"]).run(&list, S);
    assert_eq!((said.heard("a.can"), said.heard("b.can")), (vec!["1237000 can 100:0102030405060708".to_string()], vec!["1555000 can 201:01100e".to_string()]));
}

/// `LinkChange::Set`, `from`: only the frames of `a.can` are disturbed; what was said last for a sender counts.
fn disturbed_for_one_sender(make: Make) {
    let plan = bus(make, &["a.can", "b.can"]);
    let from_a = |at, value| set_from(at, "disturbed", share(value), "a.can");
    let said = plan.run(&[from_a(0, "1"), offer(MS, "b.can", b()), offer(3 * MS, "a.can", a()), from_a(3_100_000, "0")], S);
    assert_eq!((said.heard("a.can"), said.heard("b.can")), (vec!["1237000 can 100:0102030405060708".to_string()], vec!["3311000 can 201:01100e".to_string()]));
    let said = plan.run(&[from_a(0, "1"), set(1, "disturbed", share("0")), offer(3 * MS, "a.can", a())], S);
    assert_eq!(said.heard("b.can"), ["3145000 can 201:01100e"]);
}

// ---- Cut, plug, power ------------------------------------------------------------------------------------------------------------------------

/// A frame that is cut goes back into its port and is sent again. A bus that loses the frame says lost 1 and nothing arrives. The frame is `in_flight` during the cut.
fn a_cut_inside_a_frame(make: Make) {
    let list = [offer(S, "a.can", a()), cut(S + 100_000), look(S + 5 * MS, &["count", "up"]), restore(S + 10 * MS), look(2 * S, &["count", "up"])];
    let said = bus(make, &["a.can", "b.can"]).run(&list, 2 * S);
    let expected = [
        "1000000000 tx 0.0 a.can can 201:01100e",
        "1005000000 shows count=0/0/1 up=false",
        "1010000000 tx 0.1 a.can can 201:01100e",
        "1010145000 rx 0 a.can>b.can can 201:01100e @1000000000",
        "2000000000 shows count=1/0/0 up=true",
    ];
    assert_eq!(said.lines, expected);
    assert_eq!(said.tx.iter().map(|(_, s)| s.attempt).collect::<Vec<_>>(), [0, 1]);
}

/// "The lost attempt also raises the count of attempts of that port that the draw of `disturbed` uses." The attempts go right, wrong, right:
/// after the repair the attempt 1 is disturbed (166,000 ns) and the attempt 2 arrives at 1.010311 s. With a count that stays at 0 it arrives at
/// 1.010145 s.
fn a_cut_attempt_counts_for_the_luck(make: Make) {
    let plan = Plan { seed: seed_with(&[false, true, false]), ..bus(make, &["a.can", "b.can"]) };
    let said = plan.run(&[set(0, "disturbed", share("0.5")), offer(S, "a.can", a()), cut(S + 100_000), restore(S + 10 * MS)], 2 * S);
    assert_eq!(said.heard("b.can"), ["1010311000 can 201:01100e"]);
    assert_eq!(said.tx.iter().map(|(_, s)| s.attempt).collect::<Vec<_>>(), [0, 1, 2]);
}

/// Commands every 10 ms, cut at 5.007 s, repaired at 5.907 s. Ninety wait (5.010 to 5.900 s), each replaces the one before: 89 lost,
/// 1 kept, and it arrives at 5.907145 s. A port that does not send again keeps none, and the next one arrives at 5.910145 s; a drive that looks
/// at every ms then works again at 5.911 s in place of 5.908 s.
fn commands_that_replace_each_other_over_a_cut(make: Make) {
    let mut list: Vec<_> = (0..=600).map(|k| offer(k * 10 * MS, "a.can", a_replacing())).collect();
    list.extend([cut(5007 * MS), restore(5907 * MS), look(5906 * MS, &["count"]), look(6 * S, &["count"])]);
    let said = bus(make, &["a.can", "b.can"]).run(&list, 6 * S);
    assert_eq!(said.only(&["shows"])[0], "5906000000 shows count=501/89/1");
    let after: Vec<_> = said.heard("b.can").into_iter().filter(|line| line.split(' ').next().unwrap().parse::<u64>().unwrap() > 5007 * MS).collect();
    assert_eq!(after[..2], ["5907145000 can 201:01100e", "5910145000 can 201:01100e"]);
    let drops = said.only(&["drop"]);
    // The frame 501 (5.010 s) is replaced at 5.020 s
    assert_eq!((drops.len(), drops[0], drops[88]), (89, "5020000000 drop 501 a.can replaced", "5900000000 drop 589 a.can replaced"));
}

/// Commands that do not replace each other: 14 wait, the 15th (5.150 s) and all later ones are refused: 90 - 14 = 76. Each refusal is a drop at once and a
/// report one delay later. After the repair 14 old frames leave one after the other, 152,000 ns apart, before the command of 5.910 s.
fn fourteen_old_frames_after_a_repair(make: Make) {
    let mut list: Vec<_> = (500..=591).map(|k| offer(k * 10 * MS, "a.can", a())).collect();
    list.extend([cut(5007 * MS), restore(5907 * MS), look(5906 * MS, &["count", "a.can.dropped"])]);
    let said = bus(make, &["a.can", "b.can"]).run(&list, 6 * S);
    let (drops, reports) = (said.only(&["drop"]), said.only(&["says"]));
    // The first of this list is the frame of 5.000 s, so the one of 5.150 s has the number 15
    assert_eq!((drops.len(), drops[0]), (76, "5150000000 drop 15 a.can queue_full"));
    assert_eq!((reports.len(), reports[0]), (76, "5150001000 says a.can queue_full 1"));
    assert_eq!(said.only(&["shows"]), ["5906000000 shows count=1/76/14 a.can.dropped=76"]);
    let mut expected = vec!["5000145000 can 201:01100e".to_string()];
    expected.extend((0..14).map(|k| format!("{} can 201:01100e", 5_907_145_000u64 + k * 152_000)));
    expected.push("5910145000 can 201:01100e".into());
    assert_eq!(said.heard("b.can"), expected);
    let old: Vec<_> = said.rx[1..15].iter().map(|(_, d)| d.sent_at.ns()).collect();
    assert_eq!(old, (0..14).map(|k| 5_010_000_000 + k * 10 * MS).collect::<Vec<_>>());
}

/// "How many frames can wait in this port, the one on the wire included": with room for 2, one on the wire and one that waits, the third is
/// refused. As soon as the first has arrived there is room again.
fn the_frame_on_the_wire_takes_a_place(make: Make) {
    let mut plan = bus(make, &["a.can", "b.can"]);
    plan.ends[0] = node("a.can", 500_000, 2);
    let said = plan.run(&[offer(0, "a.can", a()), offer(1, "a.can", a()), offer(2, "a.can", a()), offer(160_000, "a.can", a())], S);
    assert_eq!(said.only(&["drop", "says"]), ["2 drop 2 a.can queue_full", "1002 says a.can queue_full 1"]);
    assert_eq!(said.end(), (3, 1, 0));
}

/// "One `QueueFull` for each port and instant, with the sum in `count`. Its own `n` and its own `drop` for each frame." `a` has room for 2 and offers
/// 4, `c` has room for 1 and offers 2.
fn two_are_refused_in_one_instant(make: Make) {
    let mut plan = bus(make, &["a.can", "b.can", "c.can"]);
    (plan.ends[0], plan.ends[2]) = (node("a.can", 500_000, 2), node("c.can", 500_000, 1));
    let list = ["a.can", "a.can", "a.can", "a.can", "c.can", "c.can"].map(|name| offer(MS, name, a()));
    let said = plan.run(&[&list[..], &[look(S, &["a.can.dropped", "c.can.dropped"])]].concat(), S);
    let drops = ["1000000 drop 2 a.can queue_full", "1000000 drop 3 a.can queue_full", "1000000 drop 5 c.can queue_full"];
    let reports = ["1001000 says a.can queue_full 2", "1001000 says c.can queue_full 1"];
    assert_eq!((said.only(&["drop"]), said.only(&["says"])), (drops.to_vec(), reports.to_vec()));
    assert_eq!((said.only(&["shows"]), said.end()), (vec!["1000000000 shows a.can.dropped=2 c.can.dropped=1"], (3, 3, 0)));
}

/// "A frame that is on the wire is never replaced", only "what still waits in this port with the same identifier": not another identifier, not
/// another port. A newer frame finds room in a full port, because it throws the old one away first.
fn what_is_replaced(make: Make) {
    let mut plan = bus(make, &["a.can", "b.can"]);
    plan.ends[0] = node("a.can", 500_000, 3);
    let list = [offer(0, "a.can", a()), offer(1, "a.can", a()), offer(2, "a.can", u()), offer(3, "b.can", a()), offer(4, "a.can", a_replacing())];
    let said = plan.run(&list, S);
    assert_eq!(said.only(&["drop", "says"]), ["4 drop 1 a.can replaced"]);
    assert_eq!((said.end(), said.tx.len()), ((4, 1, 0), 4));
}

/// `Link::drops`: a frame that went back into its port after a failed attempt can be given up there. It has a `tx` with the same `n`.
fn a_frame_that_went_back_can_be_replaced(make: Make) {
    let said = bus(make, &["a.can", "b.can"]).run(&[offer(S, "a.can", a()), cut(S + 100_000), offer(S + MS, "a.can", a_replacing()), restore(S + 2 * MS)], 2 * S);
    let expected = [
        "1000000000 tx 0.0 a.can can 201:01100e",
        "1001000000 drop 0 a.can replaced",
        "1002000000 tx 1.0 a.can can 201:01100e",
        "1002145000 rx 1 a.can>b.can can 201:01100e @1001000000",
    ];
    assert_eq!(said.lines, expected);
}

/// "Without a listener it waits in its port. As soon as there is one, all waiting frames compete", the lowest identifier first. A plug counts at
/// once, power from the next nanosecond on (`Link::change`: "until the end of the instant `t` the port still counts as one without power").
fn a_frame_waits_for_a_listener(make: Make) {
    let plan = bus(make, &["a.can", "b.can"]);
    let waiting = [offer(1, "a.can", u()), offer(2, "a.can", a()), offer(3, "a.can", b())];
    for (away, back, begins) in [(plug(0, "b.can", false), plug(MS, "b.can", true), MS), (power(0, "b.can", false), power(MS, "b.can", true), MS + 1)] {
        let mut list = waiting.to_vec();
        list.extend([away, back]);
        let said = plan.run(&list, S);
        // 100 needs 244,000 and 201 needs 152,000 until the bus is free
        let begins = [begins, begins + 244_000, begins + 396_000];
        assert_eq!(said.tx.iter().map(|(at, _)| *at).collect::<Vec<_>>(), begins);
        let arrivals = [(begins[0] + 237_000, "100:0102030405060708"), (begins[1] + 145_000, "201:01100e"), (begins[2] + 217_000, "555:5555555555555555")];
        assert_eq!(said.heard("b.can"), arrivals.map(|(at, frame)| format!("{at} can {frame}")));
    }
}

/// "A cut, an unplugged port or a missing listener puts the frame back into its port": here the plug of the sender, inside a frame. "What a port
/// whose plug is out offers counts as sent and lost": the second frame.
fn the_sender_is_unplugged(make: Make) {
    let list = [offer(0, "a.can", a()), plug(100_000, "a.can", false), offer(200_000, "a.can", u()), look(300_000, &["count"]), plug(MS, "a.can", true)];
    let said = bus(make, &["a.can", "b.can"]).run(&list, S);
    let expected = [
        "0 tx 0.0 a.can can 201:01100e",
        "200000 drop 1 a.can cut",
        "300000 shows count=0/1/1",
        "1000000 tx 0.1 a.can can 201:01100e",
        "1145000 rx 0 a.can>b.can can 201:01100e @0",
    ];
    assert_eq!(said.lines, expected);
}

/// The only listener goes away inside a frame and comes back at 10 ms: nobody acknowledged, so the frame is sent again and arrives once.
fn the_listener_goes_away_inside_a_frame(make: Make) {
    for (off, on, arrives) in
        [(plug(100_000, "b.can", false), plug(10 * MS, "b.can", true), 10_145_000), (power(100_000, "b.can", false), power(10 * MS, "b.can", true), 10_145_001)]
    {
        let said = bus(make, &["a.can", "b.can"]).run(&[offer(0, "a.can", a()), off, on, look(5 * MS, &["count"])], S);
        assert_eq!(said.heard("b.can"), [format!("{arrives} can 201:01100e")]);
        assert_eq!(said.only(&["shows"]), ["5000000 shows count=0/0/1"]);
        assert_eq!((said.end(), said.tx.last().unwrap().1.attempt), ((1, 0, 0), 1));
    }
}

/// "If another listener still gets the frame, it is delivered, and the one that went away gets an `rx` that is lost. If no listener is left, the
/// attempt has failed: back into the port, no `rx`." `b` goes away at 100,000; in the second part `c` too, at 120,000, and `b` comes back at 1 ms.
fn listeners_go_away_one_after_the_other(make: Make) {
    let plan = bus(make, &["a.can", "b.can", "c.can"]);
    for (gone, begins) in [(plug as fn(u64, &str, bool) -> (u64, Do), MS), (power, MS + 1)] {
        let first = [offer(0, "a.can", a()), gone(100_000, "b.can", false)];
        let said = plan.run(&first, S);
        let expected = ["0 tx 0.0 a.can can 201:01100e", "145000 rx 0 a.can>b.can lost @0", "145000 rx 0 a.can>c.can can 201:01100e @0"];
        assert_eq!((said.lines.iter().map(String::as_str).collect::<Vec<_>>(), said.end()), (expected.to_vec(), (1, 0, 0)));
        let said = plan.run(&[&first[..], &[gone(120_000, "c.can", false), look(MS / 2, &["count"]), gone(MS, "b.can", true)]].concat(), S);
        let expected = [
            "0 tx 0.0 a.can can 201:01100e".to_string(),
            "500000 shows count=0/0/1".into(),
            format!("{begins} tx 0.1 a.can can 201:01100e"),
            format!("{} rx 0 a.can>b.can can 201:01100e @0", begins + 145_000),
        ];
        // `c` is not there when the second attempt begins, so it is no listener of it and has no `rx`
        assert_eq!((said.lines.clone(), said.end()), (expected.to_vec(), (1, 0, 0)));
    }
}

/// Without power or with its plug out from 50,000 to 60,000, and there again long before the arrival at 145,000. A port gets a frame only if it had power
/// without a break since before the first bit reached it, and "what is on its way to a port when its plug is pulled is lost there, also if the plug is
/// back in time". Beside `c`, which gets the frame, `b` has an `rx` that is lost. As the only listener it leaves nobody: no `rx`, the attempt failed, and
/// the frame is sent again with the same `n` and `attempt` + 1.
///
/// The attempt that failed takes S + 20 bits, 166,000, as a damaged one. Not at 60,000, when `b` is back, and not at 152,000, when a good frame would be over.
fn a_listener_is_back_before_the_arrival(make: Make) {
    for gone in [plug as fn(u64, &str, bool) -> (u64, Do), power] {
        let list = [offer(0, "a.can", a()), gone(50_000, "b.can", false), gone(60_000, "b.can", true)];
        let said = bus(make, &["a.can", "b.can", "c.can"]).run(&list, S);
        let expected = ["0 tx 0.0 a.can can 201:01100e", "145000 rx 0 a.can>b.can lost @0", "145000 rx 0 a.can>c.can can 201:01100e @0"];
        assert_eq!((said.lines.iter().map(String::as_str).collect::<Vec<_>>(), said.end()), (expected.to_vec(), (1, 0, 0)));

        let said = bus(make, &["a.can", "b.can"]).run(&list, S);
        let expected = ["0 tx 0.0 a.can can 201:01100e", "166000 tx 0.1 a.can can 201:01100e", "311000 rx 0 a.can>b.can can 201:01100e @0"];
        assert_eq!((said.lines.iter().map(String::as_str).collect::<Vec<_>>(), said.end()), (expected.to_vec(), (1, 0, 0)));
    }
}

/// An attempt that nobody acknowledged takes S + 20 bits, whoever was away: until 166,000. The next one begins then, or when a listener is there if that is
/// later. It is the same for a cut and for the plug of the sender, because then too the sender hears no acknowledge.
fn when_a_frame_is_sent_again(make: Make) {
    let plan = bus(make, &["a.can", "b.can"]);
    let begins = |off, on| plan.run(&[offer(0, "a.can", a()), off, on], S).tx.iter().map(|(at, s)| (*at, s.attempt)).collect::<Vec<_>>();
    for (back, again) in [(60_000, 166_000), (150_000, 166_000), (166_000, 166_000), (170_000, 170_000)] {
        assert_eq!(begins(plug(50_000, "b.can", false), plug(back, "b.can", true)), [(0, 0), (again, 1)], "the listener is back at {back}");
        assert_eq!(begins(plug(50_000, "a.can", false), plug(back, "a.can", true)), [(0, 0), (again, 1)], "the sender is back at {back}");
        assert_eq!(begins(cut(50_000), restore(back)), [(0, 0), (again, 1)], "whole at {back}");
    }
    // A port with its power back counts one nanosecond later
    for (back, again) in [(165_999, 166_000), (166_000, 166_001)] {
        assert_eq!(begins(power(50_000, "b.can", false), power(back, "b.can", true)), [(0, 0), (again, 1)], "the power is back at {back}");
    }
    // Until then the bus is not free for anybody. `b` asks at 70,000 and waits too; then the lower identifier goes first, for 244,000
    let list = [offer(0, "a.can", a()), plug(50_000, "b.can", false), plug(60_000, "b.can", true), offer(70_000, "b.can", b())];
    let said = plan.run(&list, S);
    assert_eq!(said.only(&["tx"]), ["0 tx 0.0 a.can can 201:01100e", "166000 tx 1.0 b.can can 100:0102030405060708", "410000 tx 0.1 a.can can 201:01100e"]);
}

/// The sender loses its power inside its frame. The frame is lost and never sent again, but the attempt takes S + 20 bits all the same: nobody gets the bus
/// before 166,000, not `b`, which has waited since 1, and not `a` itself with its power back and a new frame.
fn a_dead_sender_has_the_bus_as_long_as_any_failure(make: Make) {
    let plan = bus(make, &["a.can", "b.can", "c.can"]);
    for off in [50_000, 140_000] {
        let said = plan.run(&[offer(0, "a.can", a()), offer(1, "b.can", b()), power(off, "a.can", false)], S);
        assert_eq!(said.only(&["tx"]), ["0 tx 0.0 a.can can 201:01100e", "166000 tx 1.0 b.can can 100:0102030405060708"], "no power from {off} on");
        assert_eq!((said.rx.iter().filter(|(at, d)| *at == 145_000 && d.items.is_empty()).count(), said.end()), (2, (1, 1, 0)));
    }
    let said = plan.run(&[offer(0, "a.can", a()), power(50_000, "a.can", false), power(60_000, "a.can", true), offer(70_000, "a.can", b())], S);
    assert_eq!(said.only(&["tx"]), ["0 tx 0.0 a.can can 201:01100e", "166000 tx 1.0 a.can can 100:0102030405060708"]);
}

/// A frame whose sender lost its power before the frame arrived is never delivered to anybody as a good one: not if the power is back in the same instant,
/// or long before the arrival, and not if it goes only in the instant of the arrival. Both listeners get an `rx` that is lost at the moment at which the frame
/// would have arrived, also if luck had damaged the attempt already, and nobody sends it again.
fn a_frame_of_a_dead_sender_reaches_nobody(make: Make) {
    let plan = bus(make, &["a.can", "b.can", "c.can"]);
    for off in [1, 999, 1000, 50_000, 144_999, 145_000] {
        for back in [None, Some(off), Some(off + 1), Some(200_000)] {
            for damaged in ["0", "1"] {
                let mut list = vec![set(0, "disturbed", share(damaged)), offer(0, "a.can", a()), power(off, "a.can", false)];
                list.extend(back.map(|at| power(at, "a.can", true)));
                let said = plan.run(&list, S);
                let expected = ["0 tx 0.0 a.can can 201:01100e", "145000 rx 0 a.can>b.can lost @0", "145000 rx 0 a.can>c.can lost @0"];
                let lines: Vec<_> = said.lines.iter().map(String::as_str).collect();
                assert_eq!((lines, said.end()), (expected.to_vec(), (0, 1, 0)), "off at {off}, back at {back:?}, disturbed {damaged}");
            }
        }
    }
}

/// The sender loses its power after its frame has arrived at 145,000 and before the bus is free. The attempt succeeded: the frame stays delivered, and the bus
/// is free at the normal end, 152,000, not at 166,000. `b` has waited since 1.
fn a_sender_dies_after_its_frame_has_arrived(make: Make) {
    for off in [145_001, 146_000, 146_001, 151_999] {
        let said = bus(make, &["a.can", "b.can", "c.can"]).run(&[offer(0, "a.can", a()), offer(1, "b.can", b()), power(off, "a.can", false)], S);
        assert_eq!(said.only(&["tx"]), ["0 tx 0.0 a.can can 201:01100e", "152000 tx 1.0 b.can can 100:0102030405060708"], "off at {off}");
        assert_eq!((said.heard("b.can"), said.end()), (vec!["145000 can 201:01100e".to_string()], (2, 0, 0)));
    }
}

/// The attempt failed, and the sender loses its power after the moment at which the frame would have arrived, 145,000, and not later than the end of the
/// attempt, 166,000. The moment for an `rx` is over, so the frame is dropped at the loss. The bus is free at 166,000 all the same.
fn a_sender_dies_late_in_a_failed_attempt(make: Make) {
    let plan = bus(make, &["a.can", "b.can", "c.can"]);
    let damaged = vec![set(0, "disturbed", share("1")), set(100_000, "disturbed", share("0"))];
    let nobody = ["b.can", "c.can"].into_iter().flat_map(|name| [plug(50_000, name, false), plug(60_000, name, true)]).collect();
    for ways in [damaged, nobody] {
        for off in [145_001, 150_000, 165_999, 166_000] {
            let list = [&[offer(0, "a.can", a()), offer(1, "b.can", b()), power(off, "a.can", false)], &ways[..]].concat();
            let said = plan.run(&list, S);
            let drop = format!("{off} drop 0 a.can no_power");
            let expected = ["0 tx 0.0 a.can can 201:01100e", &drop, "166000 tx 1.0 b.can can 100:0102030405060708"];
            assert_eq!(said.only(&["tx", "drop"]), expected);
            assert_eq!((said.only(&["rx"]), said.end()), (vec!["403000 rx 1 b.can>c.can can 100:0102030405060708 @1"], (1, 1, 0)));
        }
    }
}

/// What changes in the instant in which the frame would arrive, 145,000, comes before the arrival: the frame is not delivered. One nanosecond later it is,
/// and it stays delivered. Everything is back at 1 ms. `a` sends again then, but not after a loss of its own power.
fn the_instant_in_which_a_frame_arrives(make: Make) {
    let plan = bus(make, &["a.can", "b.can"]);
    let heard = |off, on| {
        let said = plan.run(&[offer(0, "a.can", a()), off, on], S);
        (said.heard("b.can"), said.tx.len(), said.end())
    };
    let taken = (vec!["145000 can 201:01100e".to_string()], 1, (1, 0, 0));
    for (at, good) in [(145_000, false), (145_001, true)] {
        let again = |begins: u64| if good { taken.clone() } else { (vec![format!("{} can 201:01100e", begins + 145_000)], 2, (1, 0, 0)) };
        assert_eq!(heard(cut(at), restore(MS)), again(MS), "cut at {at}");
        for name in ["a.can", "b.can"] {
            assert_eq!(heard(plug(at, name, false), plug(MS, name, true)), again(MS), "the plug of {name} at {at}");
        }
        assert_eq!(heard(power(at, "b.can", false), power(MS, "b.can", true)), again(MS + 1), "the power of the listener at {at}");
        let dead = if good { taken.clone() } else { (vec![], 1, (0, 1, 0)) };
        assert_eq!(heard(power(at, "a.can", false), power(MS, "a.can", true)), dead, "the power of the sender at {at}");
    }
}

/// A failed attempt ends at 166,000. A frame that is offered in that very instant competes, as at the end of a good frame: 100 goes before 201. One
/// nanosecond later the bus is taken, until 318,000.
fn a_frame_is_offered_in_the_instant_in_which_a_failure_ends(make: Make) {
    for (at, expected) in [
        (166_000, ["166000 tx 1.0 a.can can 100:0102030405060708", "410000 tx 0.1 a.can can 201:01100e"]),
        (166_001, ["166000 tx 0.1 a.can can 201:01100e", "318000 tx 1.0 a.can can 100:0102030405060708"]),
    ] {
        let list = [offer(0, "a.can", a()), plug(50_000, "b.can", false), plug(60_000, "b.can", true), offer(at, "a.can", b())];
        assert_eq!(bus(make, &["a.can", "b.can"]).run(&list, S).only(&["tx"])[1..], expected);
    }
}

/// `resent` counts every attempt that begins again: each `tx` with `attempt` 1 or higher, whatever made the attempt before it fail. It goes up when the new
/// attempt begins, at 166,000, and not when the old one fails.
fn resent_counts_every_attempt_that_begins_again(make: Make) {
    let plan = bus(make, &["a.can", "b.can", "c.can"]);
    let resent = |list: &[(u64, Do)], sums: &[(u64, u64)]| {
        let looks: Vec<_> = sums.iter().map(|(at, _)| look(*at, &["resent"])).collect();
        let said = plan.run(&[list, &looks].concat(), S);
        assert_eq!(said.only(&["shows"]), sums.iter().map(|(at, sum)| format!("{at} shows resent={sum}")).collect::<Vec<_>>(), "{list:?}");
        // The same as anybody counts in the recording
        for (at, sum) in sums {
            assert_eq!(said.tx.iter().filter(|(begins, sent)| begins <= at && sent.attempt > 0).count() as u64, *sum);
        }
    };
    let both = |gone: fn(u64, &str, bool) -> (u64, Do), at, is| [gone(at, "b.can", is), gone(at, "c.can", is)];
    let once = [(165_999, 0), (166_000, 1), (S, 1)];
    for ways in [
        vec![set(0, "disturbed", share("1")), set(100_000, "disturbed", share("0"))],
        vec![cut(50_000), restore(60_000)],
        vec![plug(50_000, "a.can", false), plug(60_000, "a.can", true)],
        [both(plug, 50_000, false), both(plug, 60_000, true)].concat(),
        [both(power, 50_000, false), both(power, 60_000, true)].concat(),
    ] {
        resent(&[&[offer(0, "a.can", a())], &ways[..]].concat(), &once);
    }
    // Damaged, then cut inside the second attempt, which began at 166,000: the third one begins at 332,000
    let list = [set(0, "disturbed", share("1")), set(100_000, "disturbed", share("0")), offer(0, "a.can", a()), cut(200_000), restore(210_000)];
    resent(&list, &[(165_999, 0), (166_000, 1), (331_999, 1), (332_000, 2), (S, 2)]);
    // Two ports: 100 waited and begins for the first time at 166,000, for 244,000. Only 201 begins again, at 410,000
    resent(&[offer(0, "a.can", a()), offer(1, "b.can", b()), cut(50_000), restore(60_000)], &[(166_000, 0), (409_999, 0), (410_000, 1), (S, 1)]);
}

/// An attempt that failed and is followed by none adds nothing to `resent`: nobody listens any more, the sender has no power, or a newer frame took its place.
fn resent_does_not_count_what_never_begins_again(make: Make) {
    let plan = bus(make, &["a.can", "b.can"]);
    let newer = [cut(50_000), offer(70_000, "a.can", a_replacing()), restore(MS)];
    for (what, frames) in [(&[plug(50_000, "b.can", false)][..], 1), (&[power(50_000, "a.can", false), power(60_000, "a.can", true)], 1), (&newer, 2)] {
        let said = plan.run(&[&[offer(0, "a.can", a())], what, &[look(S, &["resent"])]].concat(), S);
        assert_eq!((said.only(&["shows"]), said.tx.len()), (vec!["1000000000 shows resent=0"], frames), "{what:?}");
    }
}

/// `load` counts the whole attempt that failed, for the bus is not free before its end: 166,000 of the first 1,000,000, whoever went away at 50,000.
/// Inside the attempt the bus has never been free. If the frame goes again at 500,000, its 152,000 are added.
fn load_after_a_failed_attempt(make: Make) {
    let load = |changes: &[(u64, Do)]| {
        let list = [&[offer(0, "a.can", a()), look(100_000, &["load"]), look(MS, &["load"])], changes].concat();
        bus(make, &["a.can", "b.can"]).run(&list, MS).only(&["shows"]).iter().map(|line| line.rsplit_once('=').unwrap().1.to_string()).collect::<Vec<_>>()
    };
    let ways = [
        [plug(50_000, "b.can", false), plug(500_000, "b.can", true)],
        [plug(50_000, "a.can", false), plug(500_000, "a.can", true)],
        [cut(50_000), restore(500_000)],
        [power(50_000, "b.can", false), power(500_000, "b.can", true)],
    ];
    for both in ways {
        assert_eq!((load(&both[..1]), load(&both)), (vec!["1".into(), "0.166".into()], vec!["1".into(), "0.318".into()]));
    }
    // A sender without power does not send again
    assert_eq!(load(&[power(50_000, "a.can", false), power(500_000, "a.can", true)]), ["1", "0.166"]);
}

/// The listeners of a frame are fixed when it begins, here at 10,000. Its first bit is at the others at 11,000. `b` comes at 10,500, or not at all: the `tx`
/// does not name it, so it gets nothing and has no `rx`, also none that says lost. It hears the next frame.
fn a_port_comes_after_the_begin_of_a_frame(make: Make) {
    for gone in [plug as fn(u64, &str, bool) -> (u64, Do), power] {
        for back in [Some(10_500), Some(100_000), None] {
            let mut list = vec![gone(0, "b.can", false), offer(10_000, "a.can", a()), offer(MS, "a.can", a())];
            list.extend(back.map(|at| gone(at, "b.can", true)));
            let said = bus(make, &["a.can", "b.can", "c.can"]).run(&list, S);
            let mut expected = vec!["155000 rx 0 a.can>c.can can 201:01100e @10000"];
            expected.extend(back.map(|_| "1145000 rx 1 a.can>b.can can 201:01100e @1000000"));
            expected.push("1145000 rx 1 a.can>c.can can 201:01100e @1000000");
            assert_eq!((said.only(&["rx"]), said.end()), (expected, (2, 0, 0)));
            assert_eq!(said.tx[0].1.legs, [Leg::new(port("c.can"), t(155_000))]);
        }
    }
}

/// The limit is the first bit at the listener, 1,000: "reached it", not "was sent". `b` starts again at 999: it gets the frame, also as the only listener.
/// At 1,000, the very moment of the first bit, it is too late.
fn when_a_listener_must_have_its_power(make: Make) {
    for (at, takes) in [(999, true), (1000, false)] {
        let list = [offer(0, "a.can", a()), power(at, "b.can", false), power(at, "b.can", true)];
        let said = bus(make, &["a.can", "b.can", "c.can"]).run(&list, S);
        let heard = if takes { "can 201:01100e" } else { "lost" };
        assert_eq!(said.only(&["rx"]), [format!("145000 rx 0 a.can>b.can {heard} @0"), "145000 rx 0 a.can>c.can can 201:01100e @0".into()]);
        let said = bus(make, &["a.can", "b.can"]).run(&list, S);
        assert_eq!((said.tx.len(), said.rx.len(), said.rx[0].0 == 145_000, said.end()), (if takes { 1 } else { 2 }, 1, takes, (1, 0, 0)));
    }
}

/// One of two listeners has no power, or gets it in the instant of the arrival (145,000): the frame is lost there and counts as delivered, because
/// `c.can` got it.
fn one_of_two_listeners_has_no_power(make: Make) {
    let plan = bus(make, &["a.can", "b.can", "c.can"]);
    for changes in [vec![power(100_000, "b.can", false)], vec![power(145_000, "b.can", false), power(145_000, "b.can", true)]] {
        let mut list = vec![offer(0, "a.can", a())];
        list.extend(changes);
        let said = plan.run(&list, S);
        assert_eq!(said.only(&["rx"]), ["145000 rx 0 a.can>b.can lost @0", "145000 rx 0 a.can>c.can can 201:01100e @0"]);
        assert_eq!((said.end(), said.tx.len()), ((1, 0, 0), 1));
    }
}

/// `Link::change`, the sender loses its power at `t`: what waited is dropped (`no_power`), what was on the wire is lost, with an `rx` at the moment
/// at which it would have arrived, and is never sent again. The frame of `b.can` that waited goes on.
fn the_sender_loses_its_power(make: Make) {
    let list =
        [offer(0, "a.can", a()), offer(1, "a.can", u()), power(100_000, "a.can", false), offer(100_001, "b.can", b()), power(MS, "a.can", true), offer(2 * MS, "a.can", a())];
    let said = bus(make, &["a.can", "b.can", "c.can"]).run(&list, S);
    assert_eq!(said.only(&["drop"]), ["100000 drop 1 a.can no_power"]);
    let of_a: Vec<_> = said.only(&["rx"]).into_iter().filter(|line| line.contains(" a.can>b.can ")).collect();
    assert_eq!(of_a, ["145000 rx 0 a.can>b.can lost @0", "2145000 rx 3 a.can>b.can can 201:01100e @2000000"]);
    assert_eq!((said.heard("c.can").len(), said.end()), (2, (2, 2, 0)));
}

/// Ruled on 2 January 2027: what broke off because its sender lost its power takes no place in the port any more, though the attempt still has the bus. With
/// room for one frame, `a` loses its power inside `A` and offers `B` after the restart. `B` is taken, and it begins when the attempt is over, after
/// 63 + 20 = 83 bits = 166,000. It arrives (109 + 9) bits and 1,000 later, at 403,000. Also if power off, power on and the offer are in one instant.
/// After the arrival, at 145,000, the frame has left: then the bus is free after 63 + 13 = 76 bits = 152,000.
fn a_restart_empties_the_port(make: Make) {
    let mut plan = bus(make, &["a.can", "b.can"]);
    plan.ends[0] = node("a.can", 500_000, 1);
    for (off, on, offered, begins, end) in
        [(50_000, 60_000, 70_000, 166_000, (1, 1, 0)), (100_000, 100_000, 100_000, 166_000, (1, 1, 0)), (145_001, 146_000, 147_000, 152_000, (2, 0, 0))]
    {
        let said = plan.run(&[offer(0, "a.can", a()), power(off, "a.can", false), power(on, "a.can", true), offer(offered, "a.can", b())], S);
        assert_eq!(said.only(&["drop", "says"]), [""; 0], "no power from {off} to {on}");
        assert_eq!(said.only(&["tx"]), ["0 tx 0.0 a.can can 201:01100e".to_string(), format!("{begins} tx 1.0 a.can can 100:0102030405060708")]);
        assert_eq!((said.rx[1].0, said.end()), (begins + 237_000, end));
    }
}

/// The restart gives one place back and no more. The second new frame is refused while the first waits (80,000), and while the first is on the wire
/// (170,000). That one arrives at 403,000, so there is room at 404,000, and the bus is free (109 + 13) bits after 166,000, at 410,000.
fn a_port_after_a_restart_has_its_usual_room(make: Make) {
    let mut plan = bus(make, &["a.can", "b.can"]);
    plan.ends[0] = node("a.can", 500_000, 1);
    let mut list = vec![offer(0, "a.can", a()), power(50_000, "a.can", false), power(60_000, "a.can", true), offer(70_000, "a.can", b())];
    list.extend([80_000, 170_000, 404_000].map(|at| offer(at, "a.can", a())));
    let said = plan.run(&list, S);
    let refused = ["80000 drop 2 a.can queue_full", "81000 says a.can queue_full 1", "170000 drop 3 a.can queue_full", "171000 says a.can queue_full 1"];
    assert_eq!(said.only(&["drop", "says"]), refused);
    assert_eq!(said.only(&["tx"])[1..], ["166000 tx 1.0 a.can can 100:0102030405060708", "410000 tx 4.0 a.can can 201:01100e"]);
    assert_eq!(said.end(), (2, 3, 0));
}

/// The other side of that rule: without a loss of power the frame on the wire counts. Also when the plug was out: that frame is sent again, so it keeps its
/// place while it waits (70,000) and in its second attempt, which begins at 166,000 (170,000). It arrives at 311,000.
fn without_a_restart_the_frame_on_the_wire_keeps_its_place(make: Make) {
    let mut plan = bus(make, &["a.can", "b.can"]);
    plan.ends[0] = node("a.can", 500_000, 1);
    let pulled = [plug(50_000, "a.can", false), plug(60_000, "a.can", true)];
    for (pulled, offered, arrives) in [(&[][..], vec![10, 100_000], 145_000), (&pulled[..], vec![10, 70_000, 170_000], 311_000)] {
        let mut list = vec![offer(0, "a.can", a())];
        list.extend_from_slice(pulled);
        list.extend(offered.iter().map(|at| offer(*at, "a.can", b())));
        let said = plan.run(&list, S);
        let refused: Vec<_> = (1..).zip(&offered).map(|(n, at)| format!("{at} drop {n} a.can queue_full")).collect();
        assert_eq!(said.only(&["drop"]), refused);
        assert_eq!((said.heard("b.can"), said.end()), (vec![format!("{arrives} can 201:01100e")], (1, offered.len() as u64, 0)));
    }
}

/// "The same state twice changes nothing, and nobody is told anything."
fn the_same_state_twice(make: Make) {
    let plan = bus(make, &["a.can", "b.can"]);
    let once = [offer(0, "a.can", a()), cut(100_000), restore(MS), plug(2 * MS, "b.can", false), offer(2 * MS + 1, "a.can", b()), plug(3 * MS, "b.can", true)];
    let twice: Vec<_> = once.iter().flat_map(|what| if matches!(what.1, Do::Change(_)) { vec![what.clone(), (what.0 + 5, what.1.clone())] } else { vec![what.clone()] }).collect();
    assert_eq!(plan.run(&once, S).lines, plan.run(&twice, S).lines);
    let not_new = [restore(1), plug(2, "b.can", true), power(3, "a.can", true)];
    assert_eq!(plan.run(&not_new, S).lines.len(), 0);
}

checks![
    what_a_bus_is,
    what_a_bus_cannot_carry,
    what_can_change,
    two_frames_in_one_instant,
    load_of_a_thousand_frames,
    load_over_the_edge_of_a_second,
    the_lowest_identifier_goes_first,
    one_identifier_from_two_ports,
    how_often_one_identifier_from_two_ports,
    a_port_with_another_speed,
    disturbed_once,
    a_failed_attempt_has_no_rx,
    luck_counts_the_attempts_of_a_port,
    disturbed_while_a_frame_waits,
    disturbed_for_one_sender,
    a_cut_inside_a_frame,
    a_cut_attempt_counts_for_the_luck,
    commands_that_replace_each_other_over_a_cut,
    fourteen_old_frames_after_a_repair,
    the_frame_on_the_wire_takes_a_place,
    two_are_refused_in_one_instant,
    what_is_replaced,
    a_frame_that_went_back_can_be_replaced,
    a_frame_waits_for_a_listener,
    the_sender_is_unplugged,
    the_listener_goes_away_inside_a_frame,
    listeners_go_away_one_after_the_other,
    a_listener_is_back_before_the_arrival,
    when_a_frame_is_sent_again,
    a_dead_sender_has_the_bus_as_long_as_any_failure,
    a_frame_of_a_dead_sender_reaches_nobody,
    a_sender_dies_after_its_frame_has_arrived,
    a_sender_dies_late_in_a_failed_attempt,
    the_instant_in_which_a_frame_arrives,
    a_frame_is_offered_in_the_instant_in_which_a_failure_ends,
    resent_counts_every_attempt_that_begins_again,
    resent_does_not_count_what_never_begins_again,
    load_after_a_failed_attempt,
    a_port_comes_after_the_begin_of_a_frame,
    when_a_listener_must_have_its_power,
    one_of_two_listeners_has_no_power,
    the_sender_loses_its_power,
    the_same_state_twice,
];

/// Checks that wait for a repair of the real link.
const WAITING: &[(&str, Check)] = &[
    ("a_restart_empties_the_port", a_restart_empties_the_port),
    ("a_port_after_a_restart_has_its_usual_room", a_port_after_a_restart_has_its_usual_room),
    ("without_a_restart_the_frame_on_the_wire_keeps_its_place", without_a_restart_the_frame_on_the_wire_keeps_its_place),
];
mod waiting {
    #[test]
    #[ignore = "M3-W4d"]
    fn a_restart_empties_the_port() {
        super::a_restart_empties_the_port(&mm_links::make);
    }
    #[test]
    #[ignore = "M3-W4d"]
    fn a_port_after_a_restart_has_its_usual_room() {
        super::a_port_after_a_restart_has_its_usual_room(&mm_links::make);
    }
    #[test]
    #[ignore = "M3-W4d"]
    fn without_a_restart_the_frame_on_the_wire_keeps_its_place() {
        super::without_a_restart_the_frame_on_the_wire_keeps_its_place(&mm_links::make);
    }
}

// ---- A small bus of our own, right and wrong -------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    NoPause,
    NoStuffing,
    FirstComeFirstServed,
    NameBeforeIdentifier,
    LostAtTheCut,
    ShareOfTheOffer,
    CountOfTheFrame,
    CutAttemptNotCounted,
    LongError,
    LoadOfTheBegin,
    ReplacesOnTheWire,
    ReplacesNothing,
    QueueWithoutTheWire,
    BrokenFrameTakesAPlace,
    ReportAtOnce,
    ArrivesAtItsEnd,
    SentWhenItWon,
    PowerAtOnce,
    PowerAtTheArrival,
    PowerWhenItBegan,
    PlugBackInTime,
    AgainAtOnce,
    AgainAfterAGoodFrame,
    DeadSenderIsGoneAtOnce,
    DeadSenderIsBackInTime,
    DamagedAndDeadIsLate,
    DeadAfterTheArrivalFails,
    DamagedAndDeadHasAnRx,
    LoadEndsAtTheLoss,
    ResentIsDisturbed,
    ResentAtTheFailure,
    TooLateInThatInstant,
    ChangesLast,
    HearsFromTheFirstBit,
    WhoIsAwayHasAnRx,
    DeadCut,
    ForgetsNoPower,
    TakesAnything,
    TakesAnyChange,
    MadeOfAnything,
    PlugsInAgain,
    DamagedHasRx,
    PlansTheFailure,
    SameOnlyIfTied,
    SameInOnePort,
    OneReportEach,
    EverybodyMustListen,
    SaysNothingToWhoLeft,
    NobodyIsLost,
}

#[derive(Clone)]
struct Frame {
    n: u64,
    from: usize,
    at: Time,
    frame: OfferedCan,
    attempt: u32,
    share: Share,
}

struct Node {
    name: PortName,
    rate: BitRate,
    queue: u64,
    plugged: bool,
    /// None: no power. Some: from this moment on.
    power: Option<u64>,
    share: Share,
    attempts: u64,
    dropped: u64,
}

#[derive(Clone)]
struct OnWire {
    frame: Frame,
    arrives: u64,
    /// When it arrives if nothing happens to it
    planned: u64,
    good: bool,
    to: Vec<usize>,
    /// Who was unplugged while it was on its way
    left: Vec<usize>,
    /// The sender lost its power
    broken: bool,
}

struct Bus {
    wrong: Wrong,
    nodes: Vec<Node>,
    waiting: Vec<Frame>,
    wire: Option<OnWire>,
    free: u64,
    cut: bool,
    seed: Seed,
    /// Begin and end of each time in which the bus was not free
    busy: Vec<(u64, u64)>,
    offered: u64,
    delivered: u64,
    lost: u64,
    resent: i64,
    same: i64,
    drops: Vec<Dropped>,
    reports: Vec<(u64, Report)>,
    wake: Option<u64>,
    /// The last decision
    seen: u64,
}

const NONE: Share = Share::NONE;

fn wrong_bus(wrong: Wrong, spec: &LinkSpec, ends: &[(PortName, PortSpec)], seed: &Seed) -> Made {
    let anything = wrong == Wrong::MadeOfAnything;
    if !anything && (!spec.sends_again || !spec.conditions.is_empty() || spec.settings.keys().any(|k| k != "length")) {
        return Err("refused".into());
    }
    let node = |(name, facts): &(PortName, PortSpec)| match &facts.line {
        Some(Line::Can(line)) => {
            Ok(Node { name: name.clone(), rate: line.bitrate, queue: line.longest_queue.get(), plugged: true, power: Some(0), share: NONE, attempts: 0, dropped: 0 })
        }
        _ => Err("no CAN port".to_string()),
    };
    let nodes = ends.iter().map(node).collect::<Result<_, _>>()?;
    let bus = Bus {
        wrong,
        nodes,
        waiting: vec![],
        wire: None,
        free: 0,
        cut: false,
        seed: seed.clone(),
        busy: vec![],
        offered: 0,
        delivered: 0,
        lost: 0,
        resent: 0,
        same: 0,
        drops: vec![],
        reports: vec![],
        wake: None,
        seen: 0,
    };
    Ok(if wrong == Wrong::ChangesLast { Box::new(ChangesLast(Box::new(bus), vec![])) } else { Box::new(bus) })
}

/// S of the frames that these tests use, as counted in `mm-types/tests/m3_can_lengths.rs`; the rest from the smallest case.
fn stuffed(frame: &OfferedCan, stuffing: bool) -> u64 {
    match (frame.id, stuffing) {
        (0x201, true) => 63,
        (0x100, true) => 109,
        (0x555, true) => 99,
        _ => 34 + 8 * frame.data.data.len() as u64,
    }
}

impl Bus {
    fn is(&self, name: &PortName) -> Option<usize> {
        self.nodes.iter().position(|n| n.name == *name)
    }
    fn alive(&self, i: usize, now: u64) -> bool {
        self.nodes[i].plugged && self.nodes[i].power.is_some_and(|from| from <= now)
    }
    fn listeners(&self, from: usize, now: u64) -> Vec<usize> {
        let mut all: Vec<usize> = (0..self.nodes.len()).filter(|i| *i != from && self.nodes[*i].rate == self.nodes[from].rate && self.alive(*i, now)).collect();
        all.sort_by_key(|i| self.nodes[*i].name.to_string());
        all
    }
    fn give_up(&mut self, frame: &Frame, why: Why) {
        self.lost += 1;
        self.drops.push(Dropped::new(count(frame.n), self.nodes[frame.from].name.clone(), why));
    }
    /// The frame on the wire did not make it: back into its port.
    fn back(&mut self, now: u64) {
        let Some(mut wire) = self.wire.take() else { return };
        self.fails(&wire, now);
        if self.wrong == Wrong::LostAtTheCut {
            self.lost += 1;
            return;
        }
        if self.wrong == Wrong::CutAttemptNotCounted {
            self.nodes[wire.frame.from].attempts -= 1;
        }
        wire.frame.attempt += 1;
        self.resent += i64::from(self.wrong == Wrong::ResentAtTheFailure);
        self.waiting.push(wire.frame);
    }
    /// Nobody acknowledged: the attempt takes S + 20 bits.
    fn fails(&mut self, wire: &OnWire, now: u64) {
        let bit = 1_000_000_000 / self.nodes[wire.frame.from].rate.get();
        let busy = self.busy.last_mut().unwrap();
        self.free = match self.wrong {
            Wrong::AgainAtOnce | Wrong::PlugsInAgain | Wrong::ReplacesOnTheWire => now,
            Wrong::AgainAfterAGoodFrame => busy.1,
            _ => busy.0 + (stuffed(&wire.frame.frame, self.wrong != Wrong::NoStuffing) + 20) * bit,
        };
        busy.1 = if self.wrong == Wrong::LoadEndsAtTheLoss { now } else { self.free };
    }
}

impl Bus {
    /// Two wrong buses act when a port comes: one lets it hear the frame whose first bit is not there yet, the other sends again at once.
    fn comes(&mut self, now: u64, i: usize, there: bool) {
        let begin = self.busy.last().map_or(0, |b| b.0);
        let Some(wire) = self.wire.as_mut().filter(|w| there && w.frame.from != i) else { return };
        if self.wrong == Wrong::HearsFromTheFirstBit && now < begin + 1000 && !wire.to.contains(&i) {
            wire.to.insert(0, i);
        }
        if self.wrong == Wrong::AgainAtOnce && wire.to == [i] {
            self.back(now);
        }
    }
}

impl Link for Bus {
    fn facts(&self) -> LinkFacts {
        let mut facts = LinkFacts::new(1000);
        facts.sends_again = true;
        facts
    }
    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        let i = self.is(from).ok_or_else(|| LinkError::NotMyPort(from.clone()))?;
        let frame = match item {
            Offer::Can(f) if self.wrong == Wrong::TakesAnything || (f.id < 0x800 && f.data.data.len() < 9 && !f.extended && !f.remote) => f.clone(),
            _ => return Err(LinkError::AtFault { port: from.clone(), why: "sent what this bus cannot carry".into() }),
        };
        let new = Frame { n: self.offered, from: i, at, frame, attempt: 0, share: self.nodes[i].share };
        self.offered += 1;
        if !self.nodes[i].plugged {
            self.give_up(&new, Why::Cut);
            return Ok(());
        }
        if new.frame.replace && self.wrong != Wrong::ReplacesNothing {
            let old: Vec<Frame> = take_if(&mut self.waiting, |f| f.from == i && f.frame.id == new.frame.id);
            old.iter().for_each(|f| self.give_up(f, Why::Replaced));
            if self.wrong == Wrong::ReplacesOnTheWire && self.wire.as_ref().is_some_and(|w| w.frame.from == i && w.frame.frame.id == new.frame.id) {
                self.back(at.ns());
                let old = self.waiting.pop().unwrap();
                self.give_up(&old, Why::Replaced);
            }
        }
        let on_wire =
            self.wire.as_ref().is_some_and(|w| w.frame.from == i && (!w.broken || self.wrong == Wrong::BrokenFrameTakesAPlace)) && self.wrong != Wrong::QueueWithoutTheWire;
        if self.waiting.iter().filter(|f| f.from == i).count() as u64 + u64::from(on_wire) >= self.nodes[i].queue {
            self.give_up(&new, Why::QueueFull);
            self.nodes[i].dropped += 1;
            let later = if self.wrong == Wrong::ReportAtOnce { 1 } else { 1000 };
            let when = at.ns() + later;
            let mine = |r: &&mut (u64, Report)| r.0 == when && r.1.to == *from;
            match self.reports.iter_mut().find(mine) {
                Some((_, Report { what: What::QueueFull { count: sum }, .. })) if self.wrong != Wrong::OneReportEach => *sum = sum.plus(1).unwrap(),
                _ => self.reports.push((when, Report::new(from.clone(), What::QueueFull { count: count(1) }))),
            }
            return Ok(());
        }
        self.waiting.push(new);
        Ok(())
    }
    fn decide(&mut self, t: Time, out: &mut Vec<Sent>) {
        let now = t.ns();
        (self.wake, self.seen) = (None, now);
        if self.cut || self.wire.is_some() || self.free > now {
            return;
        }
        let sends = |f: &Frame, at| self.nodes[f.from].plugged && self.nodes[f.from].power.is_some() && !self.listeners(f.from, at).is_empty();
        let name = |f: &Frame| self.nodes[f.from].name.to_string();
        let key = |f: &Frame| match self.wrong {
            Wrong::FirstComeFirstServed => (f.at.ns(), 0, 0, name(f)),
            Wrong::NameBeforeIdentifier => (0, 0, 0, name(f)),
            _ => (u64::from(f.frame.id), f.at.ns(), 0, name(f)),
        };
        let late = |f: &Frame| self.wrong == Wrong::TooLateInThatInstant && f.at == t && self.waiting.iter().any(|f| f.at < t);
        let first = (0..self.waiting.len()).filter(|i| sends(&self.waiting[*i], now) && !late(&self.waiting[*i])).min_by_key(|i| key(&self.waiting[*i]));
        let Some(first) = first else {
            // A port gets its power for the others one nanosecond later
            self.wake = self.waiting.iter().any(|f| sends(f, now + 1)).then_some(now + 1);
            return;
        };
        let frame = self.waiting.remove(first);
        self.resent += i64::from(frame.attempt > 0 && !matches!(self.wrong, Wrong::ResentIsDisturbed | Wrong::ResentAtTheFailure));
        let mut tied: Vec<PortName> =
            self.waiting.iter().filter(|f| f.frame.id == frame.frame.id && f.at == frame.at && f.from != frame.from).map(|f| self.nodes[f.from].name.clone()).collect();
        tied.sort_by_key(|p| p.to_string());
        self.same += i64::from(match self.wrong {
            Wrong::SameOnlyIfTied => !tied.is_empty(),
            Wrong::SameInOnePort => self.waiting.iter().any(|f| f.frame.id == frame.frame.id),
            _ => self.waiting.iter().any(|f| f.frame.id == frame.frame.id && f.from != frame.from),
        });
        let node = &mut self.nodes[frame.from];
        let tries = if self.wrong == Wrong::CountOfTheFrame { frame.attempt.into() } else { node.attempts };
        node.attempts += 1;
        let share = if self.wrong == Wrong::ShareOfTheOffer { frame.share } else { node.share };
        let good = !self.seed.for_link("bus", "disturbed", &node.name.to_string(), tries, None).hits(share);
        let bit = 1_000_000_000 / node.rate.get();
        let s = stuffed(&frame.frame, self.wrong != Wrong::NoStuffing);
        let bits = match (good, self.wrong) {
            (true, Wrong::NoPause) => s + 10,
            (true, _) => s + 13,
            (false, Wrong::LongError) => s + 33,
            (false, _) => s + 20,
        };
        self.free = now + bits * bit;
        self.busy.push((now, self.free));
        let arrives = now + (s + if self.wrong == Wrong::ArrivesAtItsEnd { 10 } else { 9 }) * bit + 1000;
        let to = self.listeners(frame.from, now);
        let (ends, there) = if self.wrong == Wrong::PlansTheFailure && !good { (self.free, self.free) } else { (now + (s + 10) * bit, arrives) };
        let item = Item::Can(Can::new(frame.frame.clone(), t, kit::t(ends)));
        let legs = to.iter().map(|i| Leg::new(self.nodes[*i].name.clone(), kit::t(there))).collect();
        let mut sent = Sent::new(count(frame.n), self.nodes[frame.from].name.clone(), item, legs);
        (sent.attempt, sent.tied_with) = (frame.attempt, tied);
        out.push(sent);
        let (planned, arrives) = (arrives, if good { arrives } else { self.free });
        self.wire = Some(OnWire { frame, arrives, planned, good, to, left: vec![], broken: false });
    }
    fn next(&self) -> Option<Time> {
        let free = (!self.waiting.is_empty() && !self.cut && self.free > self.seen).then_some(self.free);
        [free, self.wire.as_ref().map(|w| w.arrives), self.wake, self.reports.iter().map(|r| r.0).min()].into_iter().flatten().min().map(kit::t)
    }
    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>) {
        let now = t.ns();
        if self.wire.as_ref().is_none_or(|w| w.arrives != now) {
            return;
        }
        let Some(wire) = self.wire.take() else { return };
        let OnWire { mut frame, good, to, left, mut broken, .. } = wire.clone();
        broken &= self.wrong != Wrong::DeadSenderIsBackInTime || self.nodes[frame.from].power.is_none();
        let from = self.nodes[frame.from].name.clone();
        let gone = |i: &usize| Delivery::new(count(frame.n), from.clone(), self.nodes[*i].name.clone(), frame.at, vec![], vec![0]);
        if !good && !broken {
            if self.wrong == Wrong::DamagedHasRx {
                out.extend(to.iter().map(gone));
            }
            frame.attempt += 1;
            self.resent += i64::from(matches!(self.wrong, Wrong::ResentIsDisturbed | Wrong::ResentAtTheFailure));
            self.waiting.push(frame);
            return;
        }
        let begin = self.busy.last().unwrap().0;
        // Since when a listener must have had its power: before the first bit was there
        let since = match self.wrong {
            Wrong::PowerAtOnce => begin + 1001,
            Wrong::PowerAtTheArrival => now,
            Wrong::PowerWhenItBegan => begin,
            _ => begin + 1000,
        };
        let stayed = |i: &usize| self.nodes[*i].plugged && (!left.contains(i) || self.wrong == Wrong::PlugBackInTime);
        let alive = |i: &usize| stayed(i) && self.nodes[*i].power.is_some_and(|from| from <= since);
        if self.wrong == Wrong::NobodyIsLost && !broken && !to.iter().any(alive) {
            out.extend(to.iter().map(gone));
            self.lost += 1;
            return;
        }
        if !broken && (!to.iter().any(alive) || self.wrong == Wrong::EverybodyMustListen && !to.iter().all(alive)) {
            self.fails(&wire, now);
            frame.attempt += 1;
            self.resent += i64::from(self.wrong == Wrong::ResentAtTheFailure);
            self.waiting.push(frame);
            return;
        }
        *(if broken { &mut self.lost } else { &mut self.delivered }) += 1;
        let bit = 1_000_000_000 / self.nodes[frame.from].rate.get();
        let s = stuffed(&frame.frame, self.wrong != Wrong::NoStuffing);
        for i in to.iter().filter(|i| self.wrong != Wrong::SaysNothingToWhoLeft || broken || alive(i)) {
            let item = Item::Can(Can::new(frame.frame.clone(), kit::t(begin + 1000), kit::t(begin + (s + 10) * bit + 1000)));
            let sent_at = if self.wrong == Wrong::SentWhenItWon { kit::t(begin) } else { frame.at };
            let (items, lost) = if !broken && alive(i) { (vec![item], vec![]) } else { (vec![], vec![0]) };
            out.push(Delivery::new(count(frame.n), self.nodes[frame.from].name.clone(), self.nodes[*i].name.clone(), sent_at, items, lost));
        }
        if self.wrong == Wrong::WhoIsAwayHasAnRx {
            out.extend((0..self.nodes.len()).filter(|i| *i != frame.from && !to.contains(i)).map(|i| gone(&i)));
        }
    }
    fn counters(&self) -> Counters {
        Counters::new(count(self.delivered), count(self.lost), count(self.offered - self.delivered - self.lost)).unwrap()
    }
    fn change(&mut self, t: Time, change: &LinkChange) -> Result<(), ChangeError> {
        self.can_change(change)?;
        let now = t.ns();
        match change {
            LinkChange::Cut if self.wrong == Wrong::DeadCut => {}
            LinkChange::Cut => {
                self.cut = true;
                self.back(now);
            }
            LinkChange::Restore => self.cut = false,
            LinkChange::Plug { port, inside } => {
                let i = self.is(port).unwrap();
                self.nodes[i].plugged = *inside;
                self.comes(now, i, *inside);
                if let Some(wire) = self.wire.as_mut().filter(|_| !inside) {
                    wire.left.push(i);
                }
                let mine = self.wire.as_ref().is_some_and(|w| w.frame.from == i);
                if (!inside && mine) || (*inside && self.wrong == Wrong::PlugsInAgain) {
                    self.back(now);
                }
            }
            LinkChange::Power { port, on: true } => {
                let i = self.is(port).unwrap();
                self.nodes[i].power.get_or_insert(now + 1);
                self.comes(now, i, true);
            }
            LinkChange::Power { port, on: false } => {
                let i = self.is(port).unwrap();
                self.nodes[i].power = None;
                if self.wrong == Wrong::ForgetsNoPower {
                    return Ok(());
                }
                if let Some(mut wire) = self.wire.take_if(|w| w.frame.from == i) {
                    wire.broken = wire.planned >= now || self.wrong == Wrong::DamagedAndDeadHasAnRx;
                    if wire.planned >= now && self.wrong != Wrong::DamagedAndDeadIsLate {
                        wire.arrives = wire.planned;
                    }
                    self.fails(&wire, now);
                    if self.wrong == Wrong::DeadSenderIsGoneAtOnce {
                        self.free = now;
                    }
                    if wire.broken {
                        self.wire = Some(wire);
                    } else {
                        self.give_up(&wire.frame, Why::NoPower);
                    }
                }
                if self.wrong == Wrong::DeadAfterTheArrivalFails && now < self.free {
                    self.free = self.busy.last().unwrap().0 + 166_000;
                }
                let gone: Vec<Frame> = take_if(&mut self.waiting, |f| f.from == i);
                gone.iter().for_each(|f| self.give_up(f, Why::NoPower));
            }
            LinkChange::Set { value: Value::Decimal(share), from, .. } => {
                let share = Share::new(*share).unwrap();
                let all = |n: &&mut Node| from.as_ref().is_none_or(|from| *from == Sender::Port(n.name.clone()));
                self.nodes.iter_mut().filter(all).for_each(|n| n.share = share);
            }
            _ => unreachable!(),
        }
        Ok(())
    }
    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError> {
        let good = match change {
            LinkChange::Cut | LinkChange::Restore => true,
            LinkChange::Plug { port, .. } | LinkChange::Power { port, .. } => self.is(port).is_some(),
            LinkChange::Set { key, value: Value::Decimal(share), from } => {
                key == "disturbed" && Share::new(*share).is_ok() && from.as_ref().is_none_or(|from| matches!(from, Sender::Port(p) if self.is(p).is_some()))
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
    fn outputs(&self, t: Time, out: &mut std::collections::BTreeMap<String, Value>) {
        let second = t.ns() / S;
        let (begin, end) = if second == 0 { (0, t.ns().max(1)) } else { ((second - 1) * S, second * S) };
        let part = |(from, to): &(u64, u64)| match self.wrong {
            Wrong::LoadOfTheBegin => {
                if (begin..end).contains(from) {
                    to - from
                } else {
                    0
                }
            }
            _ => (*to).min(end).saturating_sub((*from).max(begin)),
        };
        let load = mm_types::Decimal::from(self.busy.iter().map(part).sum::<u64>()) / mm_types::Decimal::from(end - begin);
        out.insert("load".into(), Value::Decimal(load.into()));
        out.insert("resent".into(), whole(self.resent));
        out.insert("same_identifier".into(), whole(self.same));
        out.insert("up".into(), Value::Switch(!self.cut));
        for node in &self.nodes {
            out.insert(format!("{}.dropped", node.name), whole(node.dropped as i64));
        }
    }
}

#[test]
fn every_check_can_be_passed_and_finds_its_wrong_bus() {
    macro_rules! wrong {
        ($($what:ident: $($check:ident),*;)*) => {
            &[$((stringify!($what), &|s: &LinkSpec, e: &[(PortName, PortSpec)], seed: &Seed| wrong_bus(Wrong::$what, s, e, seed), &[$(stringify!($check)),*])),*]
        };
    }
    let wrong: &[(&str, Make, &[&str])] = wrong![
        NoPause: two_frames_in_one_instant, load_of_a_thousand_frames, fourteen_old_frames_after_a_repair;
        NoStuffing: two_frames_in_one_instant, load_of_a_thousand_frames;
        FirstComeFirstServed: the_lowest_identifier_goes_first, a_frame_waits_for_a_listener;
        NameBeforeIdentifier: two_frames_in_one_instant, the_lowest_identifier_goes_first;
        LostAtTheCut: a_cut_inside_a_frame, the_sender_is_unplugged;
        ShareOfTheOffer: disturbed_while_a_frame_waits;
        CountOfTheFrame: luck_counts_the_attempts_of_a_port;
        CutAttemptNotCounted: a_cut_attempt_counts_for_the_luck;
        LongError: disturbed_once, disturbed_while_a_frame_waits;
        LoadOfTheBegin: load_over_the_edge_of_a_second;
        ReplacesOnTheWire: what_is_replaced;
        ReplacesNothing: commands_that_replace_each_other_over_a_cut, what_is_replaced;
        QueueWithoutTheWire: the_frame_on_the_wire_takes_a_place, a_port_after_a_restart_has_its_usual_room, without_a_restart_the_frame_on_the_wire_keeps_its_place;
        BrokenFrameTakesAPlace: a_restart_empties_the_port, a_port_after_a_restart_has_its_usual_room;
        DeadSenderIsGoneAtOnce: a_restart_empties_the_port;
        ReportAtOnce: fourteen_old_frames_after_a_repair;
        ArrivesAtItsEnd: two_frames_in_one_instant;
        SentWhenItWon: two_frames_in_one_instant, fourteen_old_frames_after_a_repair;
        PowerAtOnce: when_a_listener_must_have_its_power;
        PowerAtTheArrival: a_listener_is_back_before_the_arrival, when_a_listener_must_have_its_power;
        PowerWhenItBegan: when_a_listener_must_have_its_power;
        PlugBackInTime: a_listener_is_back_before_the_arrival;
        AgainAtOnce: a_listener_is_back_before_the_arrival, when_a_frame_is_sent_again;
        AgainAfterAGoodFrame: a_listener_is_back_before_the_arrival, when_a_frame_is_sent_again, a_dead_sender_has_the_bus_as_long_as_any_failure, load_after_a_failed_attempt;
        DeadSenderIsGoneAtOnce: a_dead_sender_has_the_bus_as_long_as_any_failure;
        DeadSenderIsBackInTime: a_frame_of_a_dead_sender_reaches_nobody;
        DamagedAndDeadIsLate: a_frame_of_a_dead_sender_reaches_nobody;
        DeadAfterTheArrivalFails: a_sender_dies_after_its_frame_has_arrived;
        DamagedAndDeadHasAnRx: a_sender_dies_late_in_a_failed_attempt;
        LoadEndsAtTheLoss: load_after_a_failed_attempt;
        ResentIsDisturbed: resent_counts_every_attempt_that_begins_again;
        ResentAtTheFailure: resent_counts_every_attempt_that_begins_again, resent_does_not_count_what_never_begins_again;
        TooLateInThatInstant: a_frame_is_offered_in_the_instant_in_which_a_failure_ends;
        ChangesLast: the_instant_in_which_a_frame_arrives, a_frame_of_a_dead_sender_reaches_nobody;
        HearsFromTheFirstBit: a_port_comes_after_the_begin_of_a_frame;
        WhoIsAwayHasAnRx: a_port_comes_after_the_begin_of_a_frame, listeners_go_away_one_after_the_other;
        DeadCut: a_cut_inside_a_frame, commands_that_replace_each_other_over_a_cut;
        ForgetsNoPower: the_sender_loses_its_power;
        TakesAnything: what_a_bus_cannot_carry;
        TakesAnyChange: what_can_change;
        MadeOfAnything: what_a_bus_is;
        PlugsInAgain: the_same_state_twice;
        DamagedHasRx: a_failed_attempt_has_no_rx;
        PlansTheFailure: a_failed_attempt_has_no_rx;
        LostAtTheCut: a_failed_attempt_has_no_rx;
        SameOnlyIfTied: one_identifier_from_two_ports;
        SameInOnePort: how_often_one_identifier_from_two_ports;
        OneReportEach: two_are_refused_in_one_instant;
        EverybodyMustListen: listeners_go_away_one_after_the_other, a_listener_is_back_before_the_arrival;
        SaysNothingToWhoLeft: listeners_go_away_one_after_the_other, a_listener_is_back_before_the_arrival, one_of_two_listeners_has_no_power;
        NobodyIsLost: listeners_go_away_one_after_the_other, a_listener_is_back_before_the_arrival;
    ];
    try_checks(&[CHECKS, WAITING].concat(), &|s, e, seed| wrong_bus(Wrong::Nothing, s, e, seed), wrong);
}
