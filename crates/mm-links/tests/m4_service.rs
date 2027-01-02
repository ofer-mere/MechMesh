//! Rule tests of the satellite service: rules 1, 2, 5.1 and 12.3 of `docs/design/exact-rules.md`, and the rules of the service itself. It carries whole IP
//! packets between two sides, `space` with terminals and `ground` with one gateway.
//!
//! - From `space` a packet goes to the only ground end, from `ground` to the end with the name that the packet gives. What can go nowhere is dropped at once.
//! - **Each direction is one waiting line for the whole service.** A packet leaves in `bits / rate`, counted from the start of a run of packets without a pause, so
//!   that roundings never add up. Without a rate it leaves in 0 ns. The line holds the bytes that wait, not the packet that leaves.
//! - It arrives at the end of leaving + the smallest delay (1 ms here) + `delay` + the jitter. If the service keeps the order, never before the one in front of it.
//!
//! The numbers: 1,000 bytes in UDP are 1,028 bytes of IP, 8,224 bits. At 10 Mbit/s they leave in 822,400 ns; with a delay of 25 ms they arrive 26,000,000 later.
//!
//! - For the receiver only its plug and its power at the arrival count. On its way the packet is with the service, and not on a wire to the port.

mod m4_tools;

use m4_tools::forms::*;
use m4_tools::*;
use mm_contract::{ChangeError, Data, LinkChange, LinkFacts, PortName, Sender, Value};
use mm_types::{BitRate, Seed, Share, Time, span};
use std::collections::BTreeMap;
use std::sync::Arc;

const MBIT: i64 = 1_000_000;
/// Smallest delay and `delay` together.
const WAY: u64 = 26 * MS;

/// 1,028 bytes, of which the first one is `mark`.
fn packet(at: u64, from: &str, mark: u8, to: Option<&str>) -> (u64, Do) {
    offer(at, from, packet_offer(vec![mark; 1028], to))
}
fn up(at: u64, mark: u8) -> (u64, Do) {
    packet(at, "t1.sat", mark, None)
}
fn down(at: u64, mark: u8, to: &str) -> (u64, Do) {
    packet(at, "gw.feed", mark, Some(to))
}
/// Terminals `t1` and, if wanted, `t2`, with the service names `one` and `two`; the gateway is `ground`. Delay 25 ms, no rate, no loss.
fn sky(make: Make, terminals: usize) -> Plan {
    let all = [(port("t1.sat"), service_end("one")), (port("t2.sat"), service_end("two"))];
    let mut ends = all[..terminals].to_vec();
    let space = ends.iter().map(|(name, _)| name.clone()).collect();
    ends.push((port("gw.feed"), service_end("ground")));
    let mut spec = link_spec("sky", "leo-broadband", MS, ends.iter().map(|(name, _)| name.clone()).collect());
    spec.sides = [("space".to_string(), space), ("ground".to_string(), vec![port("gw.feed")])].into();
    spec.conditions.insert("delay".into(), whole(25 * MS as i64));
    Plan { make, spec, ends, places: None, seed: 1 }
}
fn with<'a>(mut plan: Plan<'a>, conditions: &[(&str, Value)]) -> Plan<'a> {
    plan.spec.conditions.extend(conditions.iter().map(|(key, value)| (key.to_string(), value.clone())));
    plan
}
fn at_10_mbit(make: Make) -> Plan {
    with(sky(make, 1), &[("rate_limit", whole(10 * MBIT))])
}
/// When something good arrived at this port, and its mark.
fn arrivals(said: &Traffic, name: &str) -> Vec<(u64, u8)> {
    let good = |(at, d): &(u64, Delivery)| match &d.item {
        Some(Item::Packet { data, .. }) if d.to == port(name) => Some((*at, data.data[0])),
        _ => None,
    };
    said.rx.iter().filter_map(good).collect()
}

// ---- What it is ----------------------------------------------------------------------------------------------------------------------------------

fn what_a_service_is(make: Make) {
    for keeps in [true, false] {
        let mut plan = sky(make, 2);
        plan.spec.keeps_order = keeps;
        let facts = plan.link().facts();
        assert_eq!((facts.smallest_delay_ns, facts.keeps_order, facts.ports_notice_cut, facts.sends_again), (MS, keeps, false, false));
    }
    let refused = |words: &str, change: &dyn Fn(&mut Plan)| {
        let mut plan = sky(make, 1);
        change(&mut plan);
        plan.is_refused(words);
    };
    // TCP sends again, but that is the program in the part and not the port
    refused("", &|plan| plan.spec.sends_again = true);
    refused("trace", &|plan| drop(plan.spec.settings.insert("trace".into(), text("delays.csv"))));
    refused("colour", &|plan| drop(plan.spec.conditions.insert("colour".into(), whole(1))));
    refused("", &|plan| drop(plan.spec.conditions.insert("rate_limit".into(), whole(0))));
    refused("", &|plan| plan.ends[0].1 = radio(433, None, &[]));
    // Two ends on the ground, and none
    refused("", &|plan| {
        plan.ends.push((port("gw2.feed"), service_end("ground2")));
        plan.spec.ends.push(port("gw2.feed"));
        plan.spec.sides.get_mut("ground").unwrap().push(port("gw2.feed"));
    });
    refused("", &|plan| {
        plan.ends.pop();
        plan.spec.ends.pop();
        plan.spec.sides.get_mut("ground").unwrap().clear();
    });
}

fn what_can_change(make: Make) {
    let plan = at_10_mbit(make);
    takes_the_common_changes(&plan, "t1.sat");
    let set = |key: &str, value: Value, from: Option<Sender>| plan.takes(&LinkChange::Set { key: key.into(), value, from });
    let side = |name: &str| Some(Sender::Side(name.into()));
    for from in [None, side("space"), side("ground")] {
        assert!(set("delay", whole(0), from.clone()) && set("jitter", whole(5), from.clone()) && set("loss", exact("0.5"), from.clone()));
        assert!(set("rate_limit", whole(1), from.clone()) && set("queue", whole(0), from.clone()));
        assert!(!set("delay", whole(-1), from.clone()) && !set("jitter", whole(-1), from.clone()) && !set("loss", exact("1.1"), from.clone()));
        assert!(!set("rate_limit", whole(0), from.clone()) && !set("queue", whole(-1), from.clone()) && !set("delay", text("long"), from.clone()));
        assert!(!set("corrupt", exact("0.1"), from.clone()) && !set("trace", text("delays.csv"), from));
    }
    assert!(!set("delay", whole(5), side("left")) && !set("delay", whole(5), Some(Sender::Port(port("nobody.x")))));
}

/// Another kind of item is the fault of the part. Nothing of it is counted.
fn who_is_at_fault(make: Make) {
    let said = sky(make, 1).run(&[offer(0, "t1.sat", air_offer(&[1], 5)), offer(5, "gw.feed", bytes_offer(&[1])), up(5, 2)], S);
    assert_eq!((said.only(&["fault"]), said.end()), (vec!["0 fault t1.sat", "5 fault gw.feed"], [1, 0, 0, 0]));
}

// ---- How long --------------------------------------------------------------------------------------------------------------------------------------

/// 822,400 to leave and 26,000,000 on the way: 26,822,400. Twelve at once: number k arrives at k * 822,400 + 26,000,000, the tenth at 34,224,000. The packet is
/// unchanged, and it says who sent it. Without a rate there is no time to leave.
fn how_long_it_takes(make: Make) {
    let said = at_10_mbit(make).run(&[up(0, 7)], S);
    assert_eq!(said.only(&["rx"]), ["26822400 rx 0 t1.sat>gw.feed 1028:07 of one @0"]);
    let Some(Item::Packet { data, .. }) = &said.rx[0].1.item else { panic!() };
    assert_eq!(*data, Data::new(vec![7; 1028]));
    let twelve: Vec<_> = (0..12).map(|k| up(0, k)).collect();
    let said = at_10_mbit(make).run(&twelve, S);
    assert_eq!(arrivals(&said, "gw.feed"), (0..12).map(|k| ((k + 1) * 822_400 + WAY, k as u8)).collect::<Vec<_>>());
    assert_eq!(arrivals(&sky(make, 1).run(&twelve, S), "gw.feed"), (0..12).map(|k| (WAY, k)).collect::<Vec<_>>());
    // 1,028 bytes at 7 Mbit/s: 1,174,857.14
    assert_eq!(arrivals(&with(sky(make, 1), &[("rate_limit", whole(7 * MBIT))]).run(&[up(5, 1)], S), "gw.feed"), [(5 + 1_174_857 + WAY, 1)]);
}

/// A thousand packets without a pause at 7 Mbit/s: the last one ends at 8,224,000 bits / 7 Mbit/s = 1,174,857,142 ns. Rounded times added up give
/// 1,174,857,000. After a pause a new run begins: its first packet ends 1,174,857 after its own start, and its second 2,349,714.
fn roundings_never_add_up(make: Make) {
    let plan = with(sky(make, 1), &[("rate_limit", whole(7 * MBIT))]);
    let mut list: Vec<_> = (0..1000).map(|_| up(0, 1)).collect();
    list.extend([up(2 * S + 1, 2), up(2 * S + 1, 3)]);
    let said = arrivals(&plan.run(&list, 3 * S), "gw.feed");
    assert_eq!((said.len(), said[999].0, said[1000].0, said[1001].0), (1002, 1_174_857_142 + WAY, 2 * S + 1 + 1_174_857 + WAY, 2 * S + 1 + 2_349_714 + WAY));
}

/// A queue of 10,000 bytes: of twelve at once one leaves and nine wait, 9,252 bytes; ten would be 10,280. Ten arrive, two are dropped at once. Exactly 9,252 is
/// enough for the same, with 9,251 eight wait. Later there is room again.
fn what_fits_into_the_queue(make: Make) {
    for (queue, good) in [(10_000, 10), (9_252, 10), (9_251, 9), (0, 1)] {
        let plan = with(at_10_mbit(make), &[("queue", whole(queue))]);
        let mut list: Vec<_> = (0..12).map(|k| up(0, k)).collect();
        list.push(up(20 * MS, 99));
        let said = plan.run(&list, S);
        let mut expected: Vec<_> = (0..good).map(|k| ((k + 1) * 822_400 + WAY, k as u8)).collect();
        expected.push((20 * MS + 822_400 + WAY, 99));
        assert_eq!((arrivals(&said, "gw.feed"), said.end()), (expected, [good + 1, 12 - good, 0, 0]));
        assert_eq!(said.only(&["drop"]), (good..12).map(|n| format!("0 drop {n} t1.sat queue_full")).collect::<Vec<_>>());
    }
    // The packet that leaves does not wait. At 822,399 the second one still waits, at 822,400 it begins to leave and its
    // place is free
    for (at, fits) in [(822_399, false), (822_400, true), (822_401, true)] {
        let said = with(at_10_mbit(make), &[("queue", whole(1028))]).run(&[up(0, 0), up(0, 1), up(at, 2)], S);
        assert_eq!(arrivals(&said, "gw.feed").len(), if fits { 3 } else { 2 });
    }
}

/// The waiting line belongs to the direction and not to the terminal: two terminals share the way up. The way down has its own line and its own values, which
/// win over the common ones.
fn one_line_for_each_direction(make: Make) {
    let plan = with(sky(make, 2), &[("rate_limit", whole(10 * MBIT))]);
    let list = [up(0, 1), packet(0, "t2.sat", 2, None), down(0, 3, "two"), up(0, 4)];
    let said = plan.run(&list, S);
    let up_there: Vec<u64> = arrivals(&said, "gw.feed").iter().map(|(at, _)| *at).collect();
    assert_eq!((up_there, arrivals(&said, "t2.sat")), (vec![822_400 + WAY, 2 * 822_400 + WAY, 3 * 822_400 + WAY], vec![(822_400 + WAY, 3)]));
    let mut plan = plan;
    plan.spec.from.insert("ground".into(), [("rate_limit".to_string(), whole(100 * MBIT)), ("delay".to_string(), whole(9 * MS as i64))].into());
    let said = plan.run(&list, S);
    assert_eq!((arrivals(&said, "gw.feed")[0].0, arrivals(&said, "t2.sat")), (822_400 + WAY, vec![(82_240 + 10 * MS, 3)]));
    // In a run the value that came last counts
    for (list, arrives) in [
        ([set_from(0, "delay", whole(0), Sender::Side("ground".into())), set(1, "delay", whole(5))], MS + 5),
        ([set(0, "delay", whole(5)), set_from(1, "delay", whole(0), Sender::Side("ground".into()))], MS),
    ] {
        let mut list = list.to_vec();
        list.extend([down(10, 3, "one"), up(10, 4)]);
        let said = sky(make, 1).run(&list, S);
        assert_eq!((arrivals(&said, "t1.sat"), arrivals(&said, "gw.feed")), (vec![(10 + arrives, 3)], vec![(10 + MS + 5, 4)]));
    }
}

// ---- Where to -----------------------------------------------------------------------------------------------------------------------------------------

/// From the ground to the end whose name is given; without a name only if there is one terminal. Nobody has the name: dropped at once. The name is that inside the
/// service and not that of the port. Two terminals both reach the ground, and neither reaches the other, whatever name it gives.
fn where_it_goes(make: Make) {
    let list = [
        down(0, 1, "two"),
        down(1, 2, "one"),
        down(2, 3, "three"),
        down(3, 4, "t1.sat"),
        packet(4, "gw.feed", 5, None),
        packet(5, "t1.sat", 6, Some("two")),
        packet(6, "t2.sat", 7, None),
    ];
    let said = sky(make, 2).run(&list, S);
    assert_eq!((arrivals(&said, "t1.sat"), arrivals(&said, "t2.sat"), arrivals(&said, "gw.feed")), (vec![(1 + WAY, 2)], vec![(WAY, 1)], vec![(5 + WAY, 6), (6 + WAY, 7)]));
    assert_eq!(said.only(&["drop"]), ["2 drop 2 gw.feed no_such_end", "3 drop 3 gw.feed no_such_end", "4 drop 4 gw.feed no_such_end"]);
    assert_eq!(said.end(), [4, 3, 0, 0]);
    let said = sky(make, 1).run(&[packet(0, "gw.feed", 1, None), down(0, 2, "one")], S);
    assert_eq!((arrivals(&said, "t1.sat"), said.only(&["rx"])[0]), (vec![(WAY, 1), (WAY, 2)], "26000000 rx 0 gw.feed>t1.sat 1028:01 of ground @0"));
}

// ---- Luck ------------------------------------------------------------------------------------------------------------------------------------------------

/// Jitter J is a whole number from 0 to J: floor(N * (J + 1) / 2^64), with N of rule 1, decision `jitter`. Seed 1, link `sky`, `t1.sat`, J = 10 ms: 3,950,333,
/// 1,706,744, 9,613,252 and 2,976,212 for the packets 0 to 3, sent 1 ms apart. The second and the fourth would overtake. With J = 1 the first four have 0, 0, 1, 0, and of
/// a thousand 497 have 1.
fn jitter(make: Make) {
    let four: Vec<_> = (0..4).map(|k| up(k * MS, k as u8)).collect();
    let (first, second, third, fourth) = (3_950_333 + WAY, MS + 1_706_744 + WAY, 2 * MS + 9_613_252 + WAY, 3 * MS + 2_976_212 + WAY);
    for (keeps, expected) in [(true, [(first, 0), (first, 1), (third, 2), (third, 3)]), (false, [(second, 1), (first, 0), (fourth, 3), (third, 2)])] {
        let mut plan = with(sky(make, 1), &[("jitter", whole(10 * MS as i64))]);
        plan.spec.keeps_order = keeps;
        assert_eq!(arrivals(&plan.run(&four, S), "gw.feed"), expected);
        // Another sender has its own luck and takes nothing from this one
        let mut more = four.clone();
        more.extend([down(0, 9, "one"), down(5, 9, "one")]);
        assert_eq!(arrivals(&plan.run(&more, S), "gw.feed"), expected);
    }
    // A packet that is lost by luck holds back those behind it all the same: luck for one never changes the time of another. At 50 % the third is lost
    let plan = with(sky(make, 1), &[("jitter", whole(10 * MS as i64)), ("loss", exact("0.5"))]);
    assert_eq!(arrivals(&plan.run(&four, S), "gw.feed"), [(first, 0), (first, 1), (third, 3)]);
    let plan = with(sky(make, 1), &[("jitter", whole(1))]);
    let said = arrivals(&plan.run(&(0..1000).map(|k| up(k * 10, 0)).collect::<Vec<_>>(), S), "gw.feed");
    let late: Vec<u64> = said.iter().enumerate().map(|(k, (at, _))| at - k as u64 * 10 - WAY).collect();
    assert_eq!((&late[..4], late.iter().sum::<u64>()), (&[0, 0, 1, 0][..], 497));
}

/// Loss for each packet, by the sender's own count: 0.8501, 0.5531, 0.4328 and 0.7069 for the packets 0 to 3 of `t1.sat`. At 60 % the second and the third are
/// lost. The count goes on for a packet that was offered during a cut. The draw has no receiver in it, because there is only one.
fn loss(make: Make) {
    let plan = with(sky(make, 2), &[("loss", exact("0.6"))]);
    let four: Vec<_> = (0..4).map(|k| up(k * MS, k as u8)).collect();
    let said = plan.run(&four, S);
    assert_eq!((arrivals(&said, "gw.feed"), said.end()), (vec![(WAY, 0), (3 * MS + WAY, 3)], [2, 2, 0, 0]));
    assert_eq!(said.only(&["rx"])[1], "27000000 rx 1 t1.sat>gw.feed lost loss @1000000");
    let mut list = four.clone();
    list.extend([packet(0, "t2.sat", 9, None), cut(0), restore(1)]);
    assert_eq!(arrivals(&plan.run(&list, S), "gw.feed"), [(3 * MS + WAY, 3)]);
}

// ---- Changes -----------------------------------------------------------------------------------------------------------------------------------------------

/// Rule 2's test. 100 ms of delay in all; one packet at 0.95 s and one at 1.00 s. At 1.00 s the delay becomes 10 ms. Arrivals: 1.05 s and 1.01 s, the second
/// overtakes the first. A service that keeps the order gives 1.05 s for both, the first one first. With "loss 100 %" in place of the change the first arrives and the second
/// is lost; with a cut nothing arrives.
fn what_is_on_its_way_keeps_its_values(make: Make) {
    let run = |keeps: bool, change: (u64, Do)| {
        let mut plan = with(sky(make, 1), &[("delay", whole(99 * MS as i64))]);
        plan.spec.keeps_order = keeps;
        plan.run(&[up(950 * MS, 1), up(S, 2), change], 2 * S)
    };
    let faster = set(S, "delay", whole(9 * MS as i64));
    assert_eq!(arrivals(&run(false, faster.clone()), "gw.feed"), [(1_010 * MS, 2), (1_050 * MS, 1)]);
    assert_eq!(arrivals(&run(true, faster), "gw.feed"), [(1_050 * MS, 1), (1_050 * MS, 2)]);
    for keeps in [true, false] {
        let said = run(keeps, set(S, "loss", exact("1")));
        assert_eq!((arrivals(&said, "gw.feed"), said.end()), (vec![(1_050 * MS, 1)], [1, 1, 0, 0]));
        let said = run(keeps, cut(S));
        assert_eq!((arrivals(&said, "gw.feed"), said.end()), (vec![], [0, 2, 0, 0]));
    }
    // The same for the rate. Two at 10 Mbit/s; then 1 Mbit/s: the third needs 8,224,000, from the end of the second on
    let said = at_10_mbit(make).run(&[up(0, 1), up(0, 2), set(5, "rate_limit", whole(MBIT)), up(6, 3)], S);
    assert_eq!(arrivals(&said, "gw.feed"), [(822_400 + WAY, 1), (1_644_800 + WAY, 2), (1_644_800 + 8_224_000 + WAY, 3)]);
}

/// A cut loses what is inside the service, what waits too; what is offered during it is lost; afterwards new packets pass, and nothing of the old ones is in
/// their way.
fn a_cut(make: Make) {
    let mut list: Vec<_> = (0..12).map(|k| up(0, k)).collect();
    list.extend([cut(MS), look(MS, &["up"]), up(MS + 5, 50), restore(2 * MS), look(2 * MS, &["up"]), up(3 * MS, 60)]);
    let said = at_10_mbit(make).run(&list, S);
    assert_eq!((arrivals(&said, "gw.feed"), said.end()), (vec![(3 * MS + 822_400 + WAY, 60)], [1, 13, 0, 0]));
    assert_eq!(said.only(&["shows"]), ["1000000 shows up=false", "2000000 shows up=true"]);
    assert!(said.only(&["drop"]).contains(&"1000005 drop 12 t1.sat cut"));
    // A packet that would arrive in the instant of the cut is lost, and one that arrived 1 ns before is not
    for (at, good) in [(WAY, 0), (WAY + 1, 1)] {
        assert_eq!(arrivals(&sky(make, 1).run(&[up(0, 1), cut(at)], S), "gw.feed").len(), good);
    }
}

/// An end without power or plug gets nothing and sends nothing. The other ends go on. Away and back while the packet is on its way: it arrives.
fn an_end_is_gone(make: Make) {
    for there in [power, plug] {
        for back in [WAY - 1, WAY] {
            let said = sky(make, 1).run(&[down(0, 1, "one"), there(5, "t1.sat", false), there(back, "t1.sat", true)], S);
            assert_eq!(arrivals(&said, "t1.sat"), [(WAY, 1)]);
        }
    }
    for gone in [(|at| power(at, "t1.sat", false)) as fn(u64) -> (u64, Do), |at| plug(at, "t1.sat", false)] {
        let said = sky(make, 2).run(&[down(0, 1, "one"), down(0, 2, "two"), gone(WAY)], S);
        assert_eq!((arrivals(&said, "t1.sat"), arrivals(&said, "t2.sat"), said.end()), (vec![], vec![(WAY, 2)], [1, 1, 0, 0]));
        let said = sky(make, 2).run(&[down(0, 1, "one"), gone(WAY + 1), up(WAY + 2, 3), packet(WAY + 2, "t2.sat", 4, None)], S);
        assert_eq!((arrivals(&said, "t1.sat"), arrivals(&said, "gw.feed"), said.end()), (vec![(WAY, 1)], vec![(2 * WAY + 2, 4)], [2, 1, 0, 0]));
    }
}

m4_checks![
    what_a_service_is,
    what_can_change,
    who_is_at_fault,
    how_long_it_takes,
    roundings_never_add_up,
    what_fits_into_the_queue,
    one_line_for_each_direction,
    where_it_goes,
    jitter,
    loss,
    what_is_on_its_way_keeps_its_values,
    a_cut,
    an_end_is_gone,
];

// ---- A small service, right or wrong in one way -----------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    AddedTimes,
    RunNeverEnds,
    RoundsUp,
    QueueWithTheOneThatLeaves,
    FullAtTheLimit,
    WaitsWhenItLeaves,
    LostOnesHoldNobody,
    ABreakLoses,
    DropsTheOldest,
    LinePerTerminal,
    FirstOfferedFirst,
    OneLineForBoth,
    CommonValuesWin,
    SideForgotten,
    NameOfThePort,
    FirstTerminal,
    TerminalsReachEachOther,
    JitterWithoutItsEnd,
    JitterOfTheLink,
    LossOfTheReceiver,
    AlwaysKeepsOrder,
    NeverKeepsOrder,
    DelayOfTheArrival,
    RateOfTheLeaving,
    LossOfTheArrival,
    CutLosesNothing,
    CutKeepsTheQueue,
    CutNotCounted,
    DeadEndsHear,
    DeadEndsSend,
    SaysNobody,
    MadeOfAnything,
    TakesAnyChange,
    TakesAnyOffer,
}

#[derive(Clone)]
struct Values {
    rate: Option<BitRate>,
    queue: Option<u64>,
    delay: u64,
    jitter: u64,
    loss: Share,
}
impl Values {
    fn set(&mut self, key: &str, value: &Value) -> bool {
        let whole = || match value {
            Value::Whole(n) => u64::try_from(n.get()).ok(),
            _ => None,
        };
        match (key, value, whole()) {
            ("delay", _, Some(n)) => self.delay = n,
            ("jitter", _, Some(n)) => self.jitter = n,
            ("queue", _, Some(n)) => self.queue = Some(n),
            ("rate_limit", _, Some(n)) if n > 0 => self.rate = BitRate::new(n).ok(),
            ("loss", Value::Decimal(d), _) if Share::new(*d).is_ok() => self.loss = Share::new(*d).unwrap(),
            _ => return false,
        }
        true
    }
}
struct End {
    name: PortName,
    called: String,
    ground: bool,
    plugged: bool,
    power: bool,
    items: u64,
}
struct Packet {
    n: u64,
    from: usize,
    to: usize,
    at: u64,
    data: Data,
    line: usize,
    begins: u64,
    ends: u64,
    jitter: u64,
    arrives: u64,
    lost: bool,
    told: bool,
}
/// One direction: the run of packets without a pause.
#[derive(Clone, Default)]
struct WaitingLine {
    start: u64,
    bits: u64,
    rate: Option<BitRate>,
    ends: u64,
    last: u64,
}
struct Sky {
    wrong: Wrong,
    smallest: u64,
    keeps: bool,
    seed: Seed,
    ends: Vec<End>,
    /// From space and from the ground
    values: [Values; 2],
    lines: [WaitingLine; 4],
    /// What was offered in this instant: number, item of its sender, sender, receiver. The names decide who goes first
    new: Vec<(u64, u64, usize, usize, Data)>,
    packets: Vec<Packet>,
    offered: u64,
    counters: Counters,
    drops: Vec<Dropped>,
    cut: bool,
}

fn service(wrong: Wrong, spec: &LinkSpec, ends: &[(PortName, PortSpec)], seed: &Seed) -> Made {
    let strict = wrong != Wrong::MadeOfAnything;
    let values = Values { rate: None, queue: None, delay: 0, jitter: 0, loss: Share::NONE };
    let mut values = [values.clone(), values];
    for (key, value) in spec.settings.iter().chain(&spec.conditions) {
        for values in &mut values {
            if !values.set(key, value) && strict {
                return Err(format!("{key} cannot be given to this service, or not this value"));
            }
        }
    }
    for (side, own) in &spec.from {
        for (key, value) in own.iter().filter(|(key, _)| wrong != Wrong::CommonValuesWin || !spec.conditions.contains_key(*key)) {
            values[usize::from(side == "ground")].set(key, value);
        }
    }
    let side = |name: &str| spec.sides.get(name).cloned().unwrap_or_default();
    if strict && (spec.sends_again || side("ground").len() != 1) {
        return Err("one gateway is needed, and nothing is sent again".into());
    }
    let mut all = vec![];
    for (name, facts) in ends {
        let Some(Line::Service(line)) = &facts.line else {
            if strict {
                return Err(format!("{name} is no end of a service"));
            }
            continue;
        };
        all.push(End { name: name.clone(), called: line.name.clone(), ground: side("ground").contains(name), plugged: true, power: true, items: 0 });
    }
    Ok(Box::new(Sky {
        wrong,
        smallest: spec.smallest_delay_ns.get(),
        keeps: spec.keeps_order,
        seed: seed.clone(),
        ends: all,
        values,
        lines: Default::default(),
        new: vec![],
        packets: vec![],
        offered: 0,
        counters: Counters::default(),
        drops: vec![],
        cut: false,
    }))
}

impl Sky {
    fn is(&self, name: &PortName) -> Option<usize> {
        self.ends.iter().position(|e| e.name == *name)
    }
    fn away(&mut self, i: usize, gone: bool) {
        if self.wrong == Wrong::ABreakLoses && gone {
            self.packets.iter_mut().filter(|p| p.to == i).for_each(|p| p.lost = true);
        }
    }
    fn give_up(&mut self, n: u64, from: usize, why: Why) {
        self.drops.push(Dropped { n, from: self.ends[from].name.clone(), why });
        self.counters.lost += 1;
    }
    fn arrival(&self, ends: u64, jitter: u64, values: &Values, last: u64) -> u64 {
        let arrives = ends + self.smallest + values.delay + jitter;
        let keeps = (self.keeps || self.wrong == Wrong::AlwaysKeepsOrder) && self.wrong != Wrong::NeverKeepsOrder;
        if keeps { arrives.max(last) } else { arrives }
    }
    /// A packet takes its place in its line, and all its times are known.
    fn take(&mut self, now: u64, (n, item, from, to, data): (u64, u64, usize, usize, Data)) {
        let side = usize::from(self.ends[from].ground);
        let values = self.values[side].clone();
        let line = match self.wrong {
            Wrong::OneLineForBoth => 0,
            Wrong::LinePerTerminal => from,
            _ => side,
        };
        let bytes = data.data.len() as u64;
        let waits = |p: &&Packet| {
            p.line == line && (p.begins > now || (self.wrong == Wrong::WaitsWhenItLeaves && p.begins == now) || self.wrong == Wrong::QueueWithTheOneThatLeaves && p.ends > now)
        };
        let waiting: u64 = self.packets.iter().filter(waits).map(|p| p.data.data.len() as u64).sum();
        let free = self.lines[line].ends <= now;
        let limit = values.queue.unwrap_or(u64::MAX);
        let full = waiting + bytes > limit || (self.wrong == Wrong::FullAtTheLimit && waiting + bytes == limit);
        let sender = self.ends[from].name.to_string();
        if values.rate.is_some() && !free && full {
            if self.wrong == Wrong::DropsTheOldest {
                if let Some(old) = self.packets.iter().position(|p| p.line == line && p.begins > now) {
                    let old = self.packets.remove(old);
                    self.counters.in_flight -= 1;
                    self.give_up(old.n, old.from, Why::QueueFull);
                }
            } else {
                self.counters.in_flight -= 1;
                self.give_up(n, from, Why::QueueFull);
                return;
            }
        }
        let run = &mut self.lines[line];
        if (free && self.wrong != Wrong::RunNeverEnds) || run.rate != values.rate {
            (run.start, run.bits, run.rate) = (run.ends.max(now), 0, values.rate);
        }
        let begins = run.ends.max(now);
        let before = run.bits;
        run.bits += bytes * 8;
        let took = |bits: u64| values.rate.map_or(0, |rate| span(bits, rate).unwrap());
        run.ends = match self.wrong {
            Wrong::AddedTimes => begins + took(bytes * 8),
            Wrong::RoundsUp => run.start + took(before + bytes * 8) + u64::from(values.rate.is_some()),
            _ => run.start + took(run.bits),
        };
        let (ends, last) = (run.ends, run.last);
        let receiver = self.ends[to].name.to_string();
        let to_text = (self.wrong == Wrong::LossOfTheReceiver).then_some(receiver.as_str());
        let lost = self.seed.for_link("sky", "loss", &sender, item, to_text).hits(values.loss);
        let sides = values.jitter + u64::from(self.wrong != Wrong::JitterWithoutItsEnd);
        let whose = if self.wrong == Wrong::JitterOfTheLink { n } else { item };
        let jitter = self.seed.for_link("sky", "jitter", &sender, whose, None).below(sides);
        let arrives = self.arrival(ends, jitter, &values, last);
        if !(lost && self.wrong == Wrong::LostOnesHoldNobody) {
            self.lines[line].last = arrives;
        }
        self.packets.push(Packet { n, from, to, at: now, data, line, begins, ends, jitter, arrives, lost, told: false });
    }
}

impl Link for Sky {
    fn facts(&self) -> LinkFacts {
        let mut facts = LinkFacts::new(self.smallest);
        facts.keeps_order = self.keeps;
        facts
    }
    fn offer(&mut self, _: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        let i = self.is(from).unwrap();
        let Offer::Packet(offer) = item else {
            return if self.wrong == Wrong::TakesAnyOffer { Ok(()) } else { Err(LinkError::AtFault { port: from.clone(), why: "sends what is no packet".into() }) };
        };
        let n = self.offered;
        self.offered += 1;
        self.ends[i].items += 1;
        self.counters.sent += 1;
        let gone = !self.ends[i].plugged || !self.ends[i].power;
        if self.cut || (gone && self.wrong != Wrong::DeadEndsSend) {
            if self.wrong == Wrong::CutNotCounted {
                self.ends[i].items -= 1;
            }
            self.give_up(n, i, if self.ends[i].power { Why::Cut } else { Why::NoPower });
            return Ok(());
        }
        let (space, ground): (Vec<usize>, Vec<usize>) = (0..self.ends.len()).partition(|e| !self.ends[*e].ground);
        let called = |name: &str| {
            let is = |e: &&usize| if self.wrong == Wrong::NameOfThePort { self.ends[**e].name.to_string() == name } else { self.ends[**e].called == name };
            space.iter().find(is).copied()
        };
        let to = match (self.ends[i].ground, offer.to.as_deref()) {
            (false, Some(name)) if self.wrong == Wrong::TerminalsReachEachOther => called(name),
            (false, _) => Some(ground[0]),
            (true, Some(name)) => called(name),
            (true, None) if space.len() == 1 || self.wrong == Wrong::FirstTerminal => Some(space[0]),
            (true, None) => None,
        };
        match to {
            Some(to) => {
                self.counters.in_flight += 1;
                self.new.push((n, self.ends[i].items - 1, i, to, offer.data.clone()));
            }
            None => self.give_up(n, i, Why::NoSuchEnd),
        }
        Ok(())
    }
    fn decide(&mut self, at: Time, out: &mut Vec<Sent>) {
        let mut new = std::mem::take(&mut self.new);
        if self.wrong != Wrong::FirstOfferedFirst {
            new.sort_by_key(|(_, item, from, ..)| (self.ends[*from].name.to_string(), *item));
        }
        new.into_iter().for_each(|packet| self.take(at.ns(), packet));
        for p in self.packets.iter_mut().filter(|p| !p.told && p.begins <= at.ns()) {
            p.told = true;
            let item = Item::Packet { data: p.data.clone(), from: self.ends[p.from].called.clone(), starts: t(p.begins), ends: t(p.ends) };
            out.push(Sent { n: p.n, from: self.ends[p.from].name.clone(), item, legs: vec![(self.ends[p.to].name.clone(), t(p.arrives))], too_far: vec![] });
        }
    }
    fn next(&self) -> Option<Time> {
        let begins = self.packets.iter().filter(|p| !p.told).map(|p| p.begins);
        self.packets.iter().map(|p| p.arrives).chain(begins).min().map(t)
    }
    fn deliver(&mut self, at: Time, out: &mut Vec<Delivery>) {
        for p in take_if(&mut self.packets, |p| p.arrives == at.ns()) {
            let (from, to) = (&self.ends[p.from], &self.ends[p.to]);
            let mut why = vec![];
            if (!to.plugged || !to.power) && self.wrong != Wrong::DeadEndsHear {
                why.push(Why::NotListening);
            }
            let late = self.wrong == Wrong::LossOfTheArrival && self.values[p.line % 2].loss.threshold() > u128::from(u64::MAX);
            if p.lost || late {
                why.push(Why::Loss);
            }
            let called = if self.wrong == Wrong::SaysNobody { String::new() } else { from.called.clone() };
            let way = at.ns() - p.ends;
            let item = why.is_empty().then(|| Item::Packet { data: p.data.clone(), from: called, starts: t(p.begins + way), ends: at });
            *(if item.is_some() { &mut self.counters.delivered } else { &mut self.counters.lost }) += 1;
            self.counters.in_flight -= 1;
            out.push(Delivery { n: p.n, from: from.name.clone(), to: to.name.clone(), sent_at: t(p.at), item, why });
        }
    }
    fn counters(&self) -> Counters {
        self.counters
    }
    fn change(&mut self, at: Time, change: &LinkChange) -> Result<(), ChangeError> {
        self.can_change(change)?;
        let now = at.ns();
        match change {
            LinkChange::Cut => {
                self.cut = true;
                if self.wrong == Wrong::CutLosesNothing {
                    return Ok(());
                }
                for p in std::mem::take(&mut self.packets) {
                    self.counters.in_flight -= 1;
                    self.give_up(p.n, p.from, Why::Cut);
                }
                if self.wrong != Wrong::CutKeepsTheQueue {
                    self.lines = Default::default();
                }
            }
            LinkChange::Restore => self.cut = false,
            LinkChange::Set { key, value, from } => {
                for (i, values) in self.values.iter_mut().enumerate() {
                    let mine = match from {
                        Some(Sender::Side(side)) => (side == "ground") == (i == 1),
                        Some(Sender::Port(_)) => false,
                        _ => true,
                    };
                    if mine || self.wrong == Wrong::SideForgotten {
                        values.set(key, value);
                    }
                }
                if self.wrong == Wrong::DelayOfTheArrival {
                    for i in 0..self.packets.len() {
                        let p = &self.packets[i];
                        self.packets[i].arrives = self.arrival(p.ends, p.jitter, &self.values[p.line % 2], 0).max(now);
                    }
                }
                if let (Wrong::RateOfTheLeaving, Some(rate)) = (self.wrong, self.values[0].rate) {
                    let mut ends = now;
                    for p in self.packets.iter_mut().filter(|p| p.line == 0) {
                        if p.begins > now {
                            p.begins = ends;
                            p.ends = ends + span(p.data.data.len() as u64 * 8, rate).unwrap();
                            p.arrives = p.ends + self.smallest + self.values[0].delay;
                        }
                        ends = p.ends;
                    }
                    self.lines[0].ends = ends;
                }
            }
            LinkChange::Plug { port, inside } => {
                if let Some(i) = self.is(port) {
                    self.ends[i].plugged = *inside;
                    self.away(i, !inside);
                }
            }
            LinkChange::Power { port, on } => {
                if let Some(i) = self.is(port) {
                    self.ends[i].power = *on;
                    self.away(i, !on);
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError> {
        let good = match change {
            LinkChange::Cut | LinkChange::Restore => true,
            LinkChange::Plug { port, .. } | LinkChange::Power { port, .. } => self.is(port).is_some(),
            LinkChange::Set { key, value, from } => {
                let known = match from {
                    None => true,
                    Some(Sender::Side(side)) => side == "space" || side == "ground",
                    Some(Sender::Port(port)) => self.is(port).is_some(),
                    _ => false,
                };
                known && self.values[0].clone().set(key, value)
            }
            _ => false,
        };
        if good || self.wrong == Wrong::TakesAnyChange { Ok(()) } else { Err(ChangeError::new("this service cannot do that")) }
    }
    fn report(&mut self, _: Time, _: &mut Vec<(PortName, bool)>) {}
    fn drops(&mut self, _: Time, out: &mut Vec<Dropped>) {
        self.drops.sort_by_key(|d| d.n);
        out.append(&mut self.drops);
    }
    fn outputs(&self, _: Time, out: &mut BTreeMap<String, Value>) {
        out.insert("up".into(), Value::Switch(!self.cut));
    }
    fn ask(&self, _: Time, port: &PortName, _: AirQuestion) -> Result<AnswerIs, LinkError> {
        Err(LinkError::AtFault { port: port.clone(), why: "asks a link that answers no questions".into() })
    }
    fn reach(&self, _: Time) -> Option<Reach> {
        None
    }
}

#[test]
fn every_check_can_be_passed_and_finds_its_wrong_link() {
    macro_rules! wrong {
        ($($what:ident: $($check:ident),*;)*) => {
            &[$((stringify!($what), &|s: &LinkSpec, e: &[(PortName, PortSpec)], seed: &Seed, _: Option<Arc<dyn Places>>| service(Wrong::$what, s, e, seed), &[$(stringify!($check)),*])),*]
        };
    }
    let wrong: &[(&str, Make, &[&str])] = wrong![
        AddedTimes: roundings_never_add_up;
        RunNeverEnds: roundings_never_add_up;
        RoundsUp: how_long_it_takes;
        QueueWithTheOneThatLeaves: what_fits_into_the_queue;
        FullAtTheLimit: what_fits_into_the_queue;
        WaitsWhenItLeaves: what_fits_into_the_queue;
        LostOnesHoldNobody: jitter;
        ABreakLoses: an_end_is_gone;
        DropsTheOldest: what_fits_into_the_queue;
        LinePerTerminal: one_line_for_each_direction;
        FirstOfferedFirst: one_line_for_each_direction;
        OneLineForBoth: one_line_for_each_direction;
        CommonValuesWin: one_line_for_each_direction;
        SideForgotten: one_line_for_each_direction;
        NameOfThePort: where_it_goes;
        FirstTerminal: where_it_goes;
        TerminalsReachEachOther: where_it_goes;
        JitterWithoutItsEnd: jitter;
        JitterOfTheLink: jitter;
        LossOfTheReceiver: loss;
        AlwaysKeepsOrder: jitter, what_is_on_its_way_keeps_its_values;
        NeverKeepsOrder: jitter, what_is_on_its_way_keeps_its_values;
        DelayOfTheArrival: what_is_on_its_way_keeps_its_values;
        RateOfTheLeaving: what_is_on_its_way_keeps_its_values;
        LossOfTheArrival: what_is_on_its_way_keeps_its_values;
        CutLosesNothing: a_cut, what_is_on_its_way_keeps_its_values;
        CutKeepsTheQueue: a_cut;
        CutNotCounted: loss;
        DeadEndsHear: an_end_is_gone;
        DeadEndsSend: an_end_is_gone;
        SaysNobody: how_long_it_takes, where_it_goes;
        MadeOfAnything: what_a_service_is;
        TakesAnyChange: what_can_change;
        TakesAnyOffer: who_is_at_fault;
    ];
    try_checks(CHECKS, &|s, e, seed, _| service(Wrong::Nothing, s, e, seed), wrong);
}
