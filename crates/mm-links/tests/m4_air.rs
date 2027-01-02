//! Rule tests of the air link: rules 1, 2, 5.1 and 15 of `docs/design/exact-rules.md`, and the judgement of a reception. For a radio that sends at `t`, and
//! another port `r` of the link:
//!
//! - **The places** are those at `t`. Reached: the distance is the range or less; the edge itself is inside.
//! - **`a`**, when the signal comes to `r`: `t` + the larger of the smallest delay (1,000 ns here) and the travel time + the condition `delay`. The travel time is
//!   the distance divided by 299,792,458 m/s, rounded down once.
//! - **`b`** = `a` + the air time. At `r` the signal exists in `[a, b)`. What came of it is decided at `b`, for `r` alone.
//! - **The reasons**, in their order, all of them: set differently, not listening, own sending, collision, the sender stopped, loss.
//! - A reception at a port that is set differently is counted as passed by, whatever else happened to it. Every other reason counts as lost. A port that is out
//!   of range is lost too if it is set alike, and is counted nowhere if it is set differently.
//!
//! Every packet here takes 10 ms on the air, unless a check says otherwise. At 100 m the travel is 333 ns, so the smallest delay counts: sent at 1 s, the
//! packet is at the receiver in `[1,000,001,000, 1,010,001,000)`.
//!
//! **Not judged, because the rules do not say it yet:** what a radio sends that retunes itself in the middle of its packet; a sender that stops exactly at the
//! end of its packet; how many receptions a packet counts that a port without power or plug offers.

mod m4_tools;

use m4_tools::forms::*;
use m4_tools::*;
use mm_contract::{ChangeError, Data, LinkChange, LinkFacts, PortName, Value};
use mm_types::{Count, Decimal, ExactDecimal, Seed, Share, Time};
use std::collections::BTreeMap;
use std::sync::Arc;

const AIR: u64 = 10 * MS;
const MHZ: u64 = 1_000_000;
const A: u64 = S + 1000;
const B: u64 = A + AIR;

fn sends(at: u64, from: &str, mark: u8) -> (u64, Do) {
    offer(at, from, air_offer(&[mark], AIR))
}
fn hertz(f: u64) -> Value {
    whole(f as i64)
}
/// On 433 MHz without a bandwidth, in this network.
fn in_network(id: i64) -> PortSpec {
    radio(433 * MHZ, None, &[("air_rate", whole(64_000)), ("network_id", whole(id))])
}
/// A range is a length, in metres.
fn channel<'a>(make: Make<'a>, range: &str, ends: Vec<(&str, PortSpec, [i64; 3])>) -> Plan<'a> {
    let places = places(&ends.iter().map(|(name, _, place)| (*name, *place)).collect::<Vec<_>>());
    let ends: Vec<_> = ends.into_iter().map(|(name, spec, _)| (port(name), spec)).collect();
    let mut spec = link_spec("air", "distance-and-airtime", 1000, ends.iter().map(|(name, _)| name.clone()).collect());
    spec.settings.insert("range".into(), exact(range));
    Plan { make, spec, ends, places: Some(places), seed: 1 }
}
fn metres(x: i64) -> [i64; 3] {
    [x * METRE, 0, 0]
}
/// `a`, `b` and `c` in one network, each 100 m from the others or nearer.
fn three(make: Make) -> Plan {
    channel(make, "2000", vec![("a.r", in_network(25), metres(0)), ("b.r", in_network(25), [0, 0, 100 * METRE]), ("c.r", in_network(25), [0, 100 * METRE, 0])])
}

// ---- What it is and what it refuses --------------------------------------------------------------------------------------------------------

fn what_an_air_link_is(make: Make) {
    let facts = three(make).link().facts();
    assert_eq!((facts.smallest_delay_ns, facts.ports_notice_cut, facts.sends_again), (1000, false, false));
    let refused = |words: &str, change: &dyn Fn(&mut Plan)| {
        let mut plan = three(make);
        change(&mut plan);
        plan.is_refused(words);
    };
    // No radio repeats by itself
    refused("", &|plan| plan.spec.sends_again = true);
    // What is not modelled is refused and never ignored. The sentence names the key
    for (key, value) in [("path_loss_exponent", exact("2")), ("capture", exact("6")), ("wave_speed", exact("1500"))] {
        refused(key, &|plan| drop(plan.spec.settings.insert(key.into(), value.clone())));
    }
    for (key, value) in [("jitter", whole(1000)), ("corrupt", exact("0.1"))] {
        refused(key, &|plan| drop(plan.spec.conditions.insert(key.into(), value.clone())));
    }
    refused("colour", &|plan| drop(plan.spec.settings.insert("colour".into(), whole(1))));
    refused("", &|plan| plan.ends[1].1 = service_end("b.r"));
    // A place is never guessed
    refused("", &|plan| plan.places = None);
    refused("b.r", &|plan| drop(plan.places.as_mut().unwrap().ways.remove("b.r")));
}

fn what_can_change(make: Make) {
    let plan = three(make);
    takes_the_common_changes(&plan, "a.r");
    let set = |key: &str, value: Value| plan.takes(&LinkChange::Set { key: key.into(), value, from: None });
    assert!(set("delay", whole(0)) && set("delay", whole(5)) && !set("delay", whole(-1)) && !set("delay", text("slow")));
    assert!(set("loss", exact("0")) && set("loss", exact("1")) && !set("loss", exact("1.01")) && !set("loss", exact("-0.1")));
    assert!(set("range", exact("0")) && set("range", exact("12.5")) && !set("range", exact("-1")) && !set("range", Value::Switch(true)));
    for (key, value) in [("path_loss_exponent", exact("2")), ("capture", exact("6")), ("wave_speed", exact("1500")), ("jitter", whole(1000)), ("corrupt", exact("0.1"))] {
        assert!(!set(key, value), "{key} is taken");
    }
    // "`frequency`, `bandwidth`, and every key that stands in `must_match` of that port. Any other key, or a value of another type: refused"
    let tunes = |key: &str, value: Value| plan.takes(&LinkChange::PortValue { port: port("a.r"), key: key.into(), value });
    assert!(tunes("frequency", hertz(434 * MHZ)) && tunes("bandwidth", hertz(125_000)) && tunes("network_id", whole(26)) && tunes("air_rate", whole(48_000)));
    assert!(!tunes("frequency", text("high")) && !tunes("network_id", text("mine")) && !tunes("tx_power", whole(20)) && !tunes("range", exact("5")));
}

/// An air time of 0, a packet while the same port still sends, and another kind of item: the part is at fault, and nothing of it is counted. At the end of
/// its packet the port may send again.
fn who_is_at_fault(make: Make) {
    let list = [
        offer(0, "a.r", air_offer(&[1], 0)),
        sends(S, "a.r", 2),
        sends(S + AIR - 1, "a.r", 3),
        sends(S + AIR, "a.r", 4),
        offer(2 * S, "a.r", packet_offer(vec![5], None)),
        offer(2 * S, "b.r", bytes_offer(&[6])),
    ];
    let said = three(make).run(&list, 3 * S);
    assert_eq!(said.only(&["fault"]), ["0 fault a.r", "1009999999 fault a.r", "2000000000 fault a.r", "2000000000 fault b.r"]);
    assert_eq!((said.at("b.r"), said.end()), (vec!["1010001000 02".to_string(), "1020001000 04".into()], [4, 0, 0, 0]));
}

// ---- When and how far ------------------------------------------------------------------------------------------------------------------------

/// | Distance | Travel | `a` | Arrives |
/// |---|---|---|---|
/// | 100 m | 333, so 1,000 counts | 1.000001000 s | 1.010001000 s |
/// | 1,000 m | 3,335.64 | 1.000003335 s | 1.010003335 s |
/// | 2,000 m | 6,671.28 | 1.000006671 s | 1.010006671 s |
fn when_it_arrives(make: Make) {
    for (distance, first) in [(100, 1000), (1000, 3335), (2000, 6671)] {
        let plan = channel(make, "2000", vec![("a.r", in_network(25), metres(0)), ("b.r", in_network(25), metres(distance))]);
        let said = plan.run(&[sends(S, "a.r", 7)], 2 * S);
        let arrives = S + first + AIR;
        assert_eq!(said.lines, [format!("1000000000 tx 0 a.r 07 > b.r@{arrives}"), format!("{arrives} rx 0 a.r>b.r 07 @1000000000")]);
        let air = |starts| Item::Air { data: Data::new([7]), starts: t(starts), ends: t(starts + AIR) };
        assert_eq!((&said.tx[0].1.item, said.rx[0].1.item.as_ref().unwrap()), (&air(S), &air(S + first)));
        // "`delay` is the condition of the link, on top"
        let mut plan = plan;
        plan.spec.conditions.insert("delay".into(), whole(20 * MS as i64));
        assert_eq!(plan.run(&[sends(S, "a.r", 7)], 2 * S).at("b.r"), [format!("{} 07", arrives + 20 * MS)]);
    }
}

/// The travel is one whole-number root, never a floating number. Light makes 299,792,458 nm in each ns. One nanometre less than 3,335 and than 10^10 of these
/// steps takes 3,334 and 9,999,999,999 ns; a floating number makes the second one 10^10.
fn travel_is_rounded_down_once(make: Make) {
    for (left, right, travel) in [(0, 999_807_847_429, 3334), (0, 999_807_847_430, 3335), (-1_498_962_289_999_999_999, 1_498_962_290_000_000_000, 9_999_999_999)] {
        let plan = channel(make, "3000000000", vec![("a.r", in_network(25), [left, 0, 0]), ("b.r", in_network(25), [right, 0, 0])]);
        assert_eq!(plan.run(&[sends(S, "a.r", 7)], 20 * S).at("b.r"), [format!("{} 07", S + travel + AIR)]);
    }
}

/// Places go to 2^61 nm in each direction. From one corner to the opposite one it is the root of 3 * (2^62)^2 = 7,987,674,492,471,257,550 nm, which is
/// 7,987,674,492.47 m and 26,644,014,148 ns. One nanometre further out is refused: before the run if it is so at 0, and else when somebody sends.
fn the_largest_places(make: Make) {
    let end = 1i64 << 61;
    let pair = |range: &str, b| channel(make, range, vec![("a.r", in_network(25), [-end; 3]), ("b.r", in_network(25), b)]);
    let said = pair("7987674493", [end; 3]).run(&[sends(S, "a.r", 7)], 60 * S);
    assert_eq!(said.at("b.r"), [format!("{} 07", S + 26_644_014_148 + AIR)]);
    let said = pair("7987674492", [end; 3]).run(&[sends(S, "a.r", 7)], 60 * S);
    assert_eq!((said.only(&["tx"]), said.end()), (vec!["1000000000 tx 0 a.r 07 >  too far b.r"], [0, 1, 0, 0]));
    // Two radios in one corner are near each other, however far from the middle
    let near = [-end + 100 * METRE, -end, -end];
    assert_eq!(pair("2000", near).run(&[sends(S, "a.r", 7)], 2 * S).at("b.r"), ["1010001000 07"]);
    for out in [[end + 1, 0, 0], [0, -end - 1, 0], [0, 0, end + 1]] {
        pair("2000", out).is_refused("b.r");
        let mut plan = pair("2000", near);
        plan.places.as_mut().unwrap().ways.insert("b.r".into(), vec![(0, near), (S - 1, near), (S, out)]);
        assert_eq!(plan.run(&[sends(S, "a.r", 7)], 2 * S).lines, ["1000000000 no place b.r"]);
    }
}

/// A source of places that has not reached the moment: the run ends and the port is named. A place is never guessed.
fn a_place_that_is_not_known_yet(make: Make) {
    let mut plan = three(make);
    plan.places.as_mut().unwrap().until = Some(S);
    let said = plan.run(&[sends(S, "a.r", 1), sends(S + AIR, "a.r", 2), sends(3 * S, "a.r", 3)], 4 * S);
    assert_eq!(said.only(&["no", "tx"]).len(), 2, "{:?}", said.lines);
    assert!(said.lines.last().unwrap().starts_with("1010000000 no place "));
}

/// Range 2,000 m. The robot drives from 1,990 m at 0 s to 2,010 m at 20 s, 1 m/s. At 10 s it is exactly on the edge, and the packet counts although it ends
/// beyond the edge (rule 15.3).
fn the_edge_of_the_range(make: Make) {
    let mut plan = channel(make, "2000", vec![("base.r", in_network(25), metres(0)), ("robot.r", in_network(25), metres(1990))]);
    plan.places.as_mut().unwrap().ways.insert("robot.r".into(), vec![(0, metres(1990)), (20 * S, metres(2010))]);
    for (at, heard) in [(9_999 * MS, true), (10 * S, true), (10_001 * MS, false)] {
        let said = plan.run(&[sends(at, "robot.r", 7)], 20 * S);
        let expected = if heard { vec![format!("{} 07", at + 6671 + AIR)] } else { vec![] };
        assert_eq!((said.at("base.r"), said.end()), (expected, if heard { [1, 0, 0, 0] } else { [0, 1, 0, 0] }));
        assert_eq!(said.tx[0].1.too_far, if heard { vec![] } else { vec![port("base.r")] });
    }
}

/// Too far **and** set differently: no addressee at all, named and counted nowhere.
fn too_far_and_set_differently(make: Make) {
    let plan = channel(make, "2000", vec![("a.r", in_network(25), metres(0)), ("b.r", in_network(26), metres(3000)), ("c.r", in_network(25), metres(-3000))]);
    let said = plan.run(&[sends(S, "a.r", 7)], 2 * S);
    assert_eq!((said.lines.clone(), said.end()), (vec!["1000000000 tx 0 a.r 07 >  too far c.r".to_string()], [0, 1, 0, 0]));
}

/// Range, delay and loss have the value of the moment of sending (rule 2.1). In the instant of the change the new one counts (rule 2.5).
fn values_of_the_moment_of_sending(make: Make) {
    for (key, value, later) in [("range", exact("10"), None), ("loss", exact("1"), None), ("delay", whole(MS as i64), Some(B + MS))] {
        let heard =
            |at| three(make).run(&[sends(S, "a.r", 7), set(at, key, value.clone())], 2 * S).rx.iter().filter(|(_, d)| d.item.is_some()).map(|(at, _)| *at).collect::<Vec<_>>();
        assert_eq!(heard(S + 1), [B, B], "{key} changed after the sending");
        assert_eq!(heard(S), later.map_or(vec![], |at| vec![at, at]), "{key} changed in the instant of the sending");
    }
}

// ---- Who spoils whom ---------------------------------------------------------------------------------------------------------------------------

/// `a` and `b` 100 m from `c`. `a` is at `c` in [1.000001000, 1.010001000). `b` sent at 1.009999999 s is there from 1.010000999 s on: 1 ns in common, both
/// lost. Sent 1 ns later they only touch, and both arrive.
/// With `b` at 1,000 m its signal needs 3,335 ns: sent at 1.009997665 s it touches, at 1.009997664 s it overlaps. So the overlap is judged at the receiver.
fn an_overlap_of_one_nanosecond(make: Make) {
    for (distance, sent, both) in [(-100, 1_009_999_999, false), (-100, 1_010_000_000, true), (-1000, 1_009_997_665, true), (-1000, 1_009_997_664, false)] {
        let plan = channel(make, "2000", vec![("a.r", in_network(25), metres(100)), ("b.r", in_network(25), metres(distance)), ("c.r", in_network(25), metres(0))]);
        let said = plan.run(&[sends(S, "a.r", 1), sends(sent, "b.r", 2)], 2 * S);
        let second = sent + if distance == -100 { 1000 } else { 3335 } + AIR;
        let expected = if both { [format!("{B} 01"), format!("{second} 02")] } else { [format!("{B} lost collision"), format!("{second} lost collision")] };
        assert_eq!(said.at("c.r"), expected);
    }
}

/// A radio in range of both loses both; one that only one of them reaches hears that one. The hidden station: `a` and `b` do not hear each other.
fn only_what_reaches_a_port_disturbs_it(make: Make) {
    let plan = channel(
        make,
        "2000",
        vec![("a.r", in_network(25), metres(-1500)), ("b.r", in_network(25), metres(1500)), ("c.r", in_network(25), metres(0)), ("d.r", in_network(25), metres(-3000))],
    );
    let said = plan.run(&[sends(S, "a.r", 1), sends(S, "b.r", 2)], 2 * S);
    assert_eq!((said.at("c.r").len(), said.at("d.r"), said.at("a.r"), said.at("b.r")), (2, vec!["1010005003 01".to_string()], vec![], vec![]));
    assert!(said.at("c.r").iter().all(|what| what == "1010005003 lost collision"));
    // a: c lost, d heard, b too far. b: c lost, a and d too far
    assert_eq!(said.end(), [1, 5, 0, 0]);
}

/// Network 25 and 26 on one frequency. "Does not hear" is not "does not disturb".
/// - `a` alone with `b`: ten packets pass by, none is lost. During a packet `b` finds energy and no frame that it knows.
/// - With `c` in network 25: of twenty receptions ten arrive at `c` and ten pass by at `b`.
/// - If `b` sends at the same time, `c` loses the packet of `a`.
fn another_network_disturbs(make: Make) {
    let ten: Vec<_> = (0..10).map(|k| sends(S + k * 100 * MS, "a.r", k as u8)).collect();
    let (b, c) = (("b.r", in_network(26), metres(100)), ("c.r", in_network(25), [0, 100 * METRE, 0]));
    let alone = channel(make, "2000", vec![("a.r", in_network(25), metres(0)), b.clone()]);
    let mut list = ten.clone();
    list.extend([asks(S + MS, "b.r", AirQuestion::Energy), asks(S + MS, "b.r", AirQuestion::Frame)]);
    let said = alone.run(&list, 3 * S);
    assert_eq!((said.end(), said.only(&["asks"])), ([0, 0, 10, 0], vec!["1001000000 asks b.r energy: yes", "1001000000 asks b.r frame: no"]));
    assert_eq!(said.at("b.r")[0], format!("{B} lost set_differently"));
    let both = channel(make, "2000", vec![("a.r", in_network(25), metres(0)), b, c]);
    assert_eq!(both.run(&ten, 3 * S).end(), [10, 0, 10, 0]);
    let said = both.run(&[sends(S, "a.r", 1), sends(S + 5 * MS, "b.r", 2)], 2 * S);
    assert_eq!(said.at("c.r"), [format!("{B} lost collision"), format!("{} lost set_differently + collision", B + 5 * MS)]);
}

/// "Bands overlap if the frequencies are equal, or if 2 * |f1 - f2| < w1 + w2. A port without a bandwidth counts as width 0." `c` listens to `a`; `b` sends
/// beside it. 125 kHz each: 125,000 apart they touch, 124,999 apart they overlap. With a width only at `a`, 62,500 and 62,499.
fn bands(make: Make) {
    let wide = Some(125_000);
    for (width_a, width_b, apart, spoiled) in [
        (wide, wide, MHZ, false),
        (wide, wide, 125_000, false),
        (wide, wide, 124_999, true),
        (wide, None, 62_500, false),
        (wide, None, 62_499, true),
        (None, None, 1, false),
        (None, None, 0, true),
    ] {
        for up in [true, false] {
            let other = if up { 433 * MHZ + apart } else { 433 * MHZ - apart };
            let plan = channel(
                make,
                "2000",
                vec![("a.r", radio(433 * MHZ, width_a, &[]), metres(0)), ("b.r", radio(other, width_b, &[]), metres(100)), ("c.r", radio(433 * MHZ, width_a, &[]), metres(50))],
            );
            let said = plan.run(&[sends(S, "a.r", 1), sends(S, "b.r", 2), asks(S + MS, "c.r", AirQuestion::Energy)], 2 * S);
            let of_a = said.rx.iter().find(|(_, d)| d.from == port("a.r") && d.to == port("c.r")).unwrap();
            assert_eq!(of_a.1.item.is_none(), spoiled, "{width_a:?} {width_b:?} {apart}");
            // Only `b` sends: is that energy for `c`?
            let said = plan.run(&[sends(S, "b.r", 2), asks(S + MS, "c.r", AirQuestion::Energy)], 2 * S);
            assert_eq!(said.only(&["asks"]), [format!("1001000000 asks c.r energy: {}", if spoiled { "yes" } else { "no" })]);
        }
    }
}

/// A radio that sends hears nothing. `c` has sent until 1.000001000 s, when the packet of `a` begins at it: they touch. Until 1 ns later: lost. The same at
/// the other edge, 1.010001000 s.
fn a_sender_does_not_hear(make: Make) {
    for (at, heard) in [(A - AIR, true), (A - AIR + 1, false), (S + 5 * MS, false), (B - 1, false), (B, true)] {
        let said = three(make).run(&[sends(S, "a.r", 1), sends(at, "c.r", 2)], 2 * S);
        let of_a = said.rx.iter().find(|(_, d)| d.from == port("a.r") && d.to == port("c.r")).unwrap();
        assert_eq!((of_a.0, &of_a.1.why), (B, &if heard { vec![] } else { vec![Why::OwnSending] }), "sent at {at}");
    }
}

// ---- Changes while something is on its way ------------------------------------------------------------------------------------------------------

/// A change of the receiver, in each step in which it can come, at each edge. The packet is at `c` in `[a, b)`.
///
/// | | in `a` | between | in `b` |
/// |---|---|---|---|
/// | a value, in step 1, 3 or 4 | the new value for the whole packet | not listening | received |
/// | cut, plug, power, in step 1 | not listening | not listening | lost |
/// | repaired | hears it whole | not listening | (was not listening) |
fn a_receiver_changes(make: Make) {
    let c_gets = |changes: &[(u64, Do)]| {
        let mut list = vec![sends(S, "a.r", 7)];
        list.extend_from_slice(changes);
        three(make).run(&list, 2 * S).at("c.r")
    };
    let good = vec![format!("{B} 07")];
    let lost = |why: &str| vec![format!("{B} lost {why}")];
    // The same change in step 1, in step 3 with a question, and in step 4 with the answer
    type Tunes = fn(u64, u64) -> (u64, Do);
    let steps: [Tunes; 3] = [
        |at, f| port_value(at, "c.r", "frequency", hertz(f)),
        |at, f| sets_and_asks(at, "c.r", "frequency", hertz(f), AirQuestion::Energy),
        |at, f| turns(at, "c.r", "frequency", hertz(f)),
    ];
    let (here, there) = (433 * MHZ, 434 * MHZ);
    for tunes in steps {
        for (at, away) in [(A - 1, lost("set_differently")), (A, lost("set_differently")), (A + 1, lost("not_listening")), (B - 1, lost("not_listening")), (B, good.clone())] {
            assert_eq!(c_gets(&[tunes(at, there)]), away, "tuned away at {at}");
        }
        for (at, back) in [(A - 1, good.clone()), (A, good.clone()), (A + 1, lost("set_differently + not_listening")), (B, lost("set_differently"))] {
            assert_eq!(c_gets(&[tunes(0, there), tunes(at, here)]), back, "tuned to it at {at}");
        }
        assert_eq!(c_gets(&[tunes(A + 1, there), tunes(A + 2, here)]), lost("not_listening"), "changed back later");
        assert_eq!(c_gets(&[tunes(A + 1, here)]), good, "a change to the value that is there is no change");
        for back in steps {
            assert_eq!(c_gets(&[tunes(A + 1, there), back(A + 1, here)]).len(), 1);
        }
    }
    // There and back in one instant is no change, in whichever steps
    for (away, back) in [(0, 0), (0, 1), (0, 2), (1, 2), (2, 2)] {
        assert_eq!(c_gets(&[steps[away](A + MS, there), steps[back](A + MS, here)]), good, "away in step {away}, back in {back}");
    }
    // A value that must match counts like the frequency
    assert_eq!(c_gets(&[port_value(A, "c.r", "network_id", whole(26))]), lost("set_differently"));
    assert_eq!(c_gets(&[port_value(A + 1, "c.r", "network_id", whole(26))]), lost("not_listening"));
    for (away, back) in
        [((|at| plug(at, "c.r", false)) as fn(u64) -> (u64, Do), (|at| plug(at, "c.r", true)) as fn(u64) -> (u64, Do)), (|at| power(at, "c.r", false), |at| power(at, "c.r", true))]
    {
        for at in [A - 1, A, A + 1, B - 1, B] {
            assert_eq!(c_gets(&[away(at)]), lost("not_listening"), "gone at {at}");
        }
        assert_eq!(c_gets(&[away(B + 1)]), good);
        for (at, heard) in [(A - 1, good.clone()), (A, good.clone()), (A + 1, lost("not_listening")), (B - 1, lost("not_listening"))] {
            assert_eq!(c_gets(&[away(5), back(at)]), heard, "back at {at}");
        }
        assert_eq!(c_gets(&[away(A + 1), back(A + 2)]), lost("not_listening"), "back before the end");
    }
}

/// The sender stops in the middle, at 1.005 s: by its plug, its power or a cut of the whole link. What has left travels on, so the signal is at `c` until
/// 1.005001000 s, spoiled. The reception is judged when it would have ended. A packet of `b` that comes to `c` from that moment on arrives; 1 ns earlier it
/// does not. Stopped in the very instant in which its last bit leaves, the packet is broken off too. Stopped 1 ns later, it has left, and arrives.
fn a_sender_stops(make: Make) {
    for stop in [(|at| plug(at, "a.r", false)) as fn(u64) -> (u64, Do), |at| power(at, "a.r", false)] {
        for (at, heard) in [(S + 1, false), (S + 5 * MS, false), (S + AIR - 1, false), (S + AIR, false), (S + AIR + 1, true), (B, true)] {
            let said = three(make).run(&[sends(S, "a.r", 1), stop(at)], 2 * S);
            assert_eq!(said.at("c.r"), [if heard { format!("{B} 01") } else { format!("{B} lost sender_stopped") }], "stopped at {at}");
        }
        for (at, heard) in [(S + 5 * MS, true), (S + 5 * MS - 1, false)] {
            let said = three(make).run(&[sends(S, "a.r", 1), stop(S + 5 * MS), sends(at, "b.r", 2)], 2 * S);
            assert_eq!(said.at("c.r")[1], if heard { format!("{} 02", at + 1000 + AIR) } else { format!("{} lost collision", at + 1000 + AIR) });
        }
    }
    let said = three(make).run(&[sends(S, "a.r", 1), cut(S + 5 * MS), look(S + 5 * MS, &["up"]), restore(S + 6 * MS), look(S + 6 * MS, &["up"])], 2 * S);
    assert_eq!(said.only(&["shows"]), ["1005000000 shows up=false", "1006000000 shows up=true"]);
    assert_eq!(said.at("c.r"), [format!("{B} lost not_listening + sender_stopped")]);
}

/// What has left the antenna does not change: a radio that tunes to another network in the middle of its own packet sends it to the end with the values with
/// which it began. Its next packet has the new ones.
fn a_sender_retunes(make: Make) {
    let tunes = |at: u64, to: i64| port_value(at, "a.r", "network_id", whole(to));
    for (id, change) in [(25, tunes(S + 5 * MS, 26)), (25, tunes(S + 1, 26))] {
        let said = three(make).run(&[tunes(0, id), sends(S, "a.r", 1), change, sends(S + 20 * MS, "a.r", 2)], 2 * S);
        assert_eq!(said.at("c.r"), [format!("{B} 01"), format!("{} lost set_differently", B + 20 * MS)]);
    }
    let said = three(make).run(&[tunes(0, 26), sends(S, "a.r", 1), tunes(S + 5 * MS, 25)], 2 * S);
    assert_eq!(said.at("c.r"), [format!("{B} lost set_differently")]);
}

/// The packets of one sender stay in order, and do not disturb each other, also when `delay` becomes smaller: the later one begins at a port when the earlier
/// one has ended there. 100 ms of delay, the first packet is at `c` from 1.100001000 s to 1.110001000 s. The second is sent at 1.020 s. Without delay it
/// would come at 1.020001000 s, with 85 ms at 1.105001000 s, in the middle of the first. Both times it ends at 1.120001000 s. Another sender waits for nobody.
fn a_later_packet_waits_behind(make: Make) {
    for delay in [0, 85] {
        let mut plan = three(make);
        plan.spec.conditions.insert("delay".into(), whole(100 * MS as i64));
        let list = [sends(S, "a.r", 1), set(S + 15 * MS, "delay", whole(delay * MS as i64)), sends(S + 20 * MS, "a.r", 2)];
        let said = plan.run(&list, 2 * S);
        assert_eq!(said.at("c.r"), [format!("{} 01", B + 100 * MS), format!("{} 02", B + 110 * MS)]);
    }
    let mut plan = three(make);
    plan.spec.conditions.insert("delay".into(), whole(100 * MS as i64));
    let said = plan.run(&[sends(S, "a.r", 1), set(S + 15 * MS, "delay", whole(0)), sends(S + 20 * MS, "b.r", 2)], 2 * S);
    assert_eq!(said.at("c.r"), [format!("{} 02", B + 20 * MS), format!("{} 01", B + 100 * MS)]);
}

/// "What has completely left an antenna travels on." 100 ms of delay; the whole link is cut while nothing is at any antenna, and repaired before the packet
/// comes. It arrives. A cut is not "all lost".
fn what_is_between_the_antennas_survives_a_cut(make: Make) {
    let mut plan = three(make);
    plan.spec.conditions.insert("delay".into(), whole(100 * MS as i64));
    let said = plan.run(&[sends(S, "a.r", 1), cut(S + 20 * MS), restore(S + 90 * MS)], 2 * S);
    assert_eq!((said.at("b.r"), said.end()), (vec![format!("{} 01", B + 100 * MS)], [2, 0, 0, 0]));
}

/// A port without plug or power and a link that is cut radiate nothing. The packet is given up at once, and nobody hears or is disturbed by it.
/// It counts as one sent and one lost, however many would have heard it, as on every other link. The second lost one below is the packet of `b` at `a`.
fn a_dead_antenna_sends_nothing(make: Make) {
    for (stop, why) in [(plug(1, "a.r", false), "cut"), (power(1, "a.r", false), "no_power")] {
        let said = three(make).run(&[stop, sends(S, "a.r", 1), sends(S, "b.r", 2), asks(S + MS, "c.r", AirQuestion::Energy)], 2 * S);
        assert_eq!((said.only(&["drop"]), said.at("c.r")), (vec![format!("1000000000 drop 0 a.r {why}").as_str()], vec![format!("{B} 02")]));
        assert!(said.tx.iter().all(|(_, s)| s.from == port("b.r")));
        assert_eq!(said.end(), [1, 2, 0, 0]);
    }
    let said = three(make).run(&[cut(1), sends(S, "a.r", 1), asks(S + MS, "c.r", AirQuestion::Energy)], 2 * S);
    assert_eq!((said.only(&["drop", "rx", "tx"]), said.only(&["asks"])), (vec!["1000000000 drop 0 a.r cut"], vec!["1001000000 asks c.r energy: no"]));
    assert_eq!(said.end(), [0, 1, 0, 0]);
}

/// All reasons stand in the order of the judgement, and none hides another.
fn every_reason_is_named(make: Make) {
    let mut plan = three(make);
    plan.spec.conditions.insert("loss".into(), exact("1"));
    let list = [
        port_value(0, "c.r", "network_id", whole(26)),
        sends(S, "a.r", 1),
        sends(S + MS, "b.r", 2),
        plug(S + 2 * MS, "c.r", false),
        plug(S + 3 * MS, "c.r", true),
        sends(S + 4 * MS, "c.r", 3),
        power(S + 5 * MS, "a.r", false),
    ];
    let said = plan.run(&list, 2 * S);
    assert_eq!(said.at("c.r")[0], format!("{B} lost set_differently + not_listening + own_sending + collision + sender_stopped + loss"));
    // At `c` both pass by, whatever else happened. At `a` the packets of `b` and `c` are lost, or pass by at `b` if they come from the other network
    assert_eq!((said.end()[0], said.end()[2]), (0, 4));
}

// ---- Luck -----------------------------------------------------------------------------------------------------------------------------------------

/// Rule 1, with its own stored numbers: link `air`, decision `loss`, seed 1, sender `a.r`, receiver `c.r`. Item 0: 5034225625077965958 of 2^64, 0.2729, so at 50 %
/// it is lost. Item 1: 10403891273322975762, 0.5640, arrives. Without the receiver in the text item 0 would arrive (0.7098) and item 1 would be lost (0.4216).
/// The receiver `b.r` has its own luck: 0.4512, 0.3561, 0.6541 and 0.5623 for the items 0 to 3; `c.r` has 0.3586 and 0.7695 for the items 2 and 3.
fn the_luck_of_each_receiver(make: Make) {
    let mut plan = three(make);
    plan.spec.conditions.insert("loss".into(), exact("0.5"));
    let four: Vec<_> = (0..4).map(|k| sends(S + k * 100 * MS, "a.r", k as u8)).collect();
    let heard = |said: &Traffic, name: &str| said.rx.iter().filter(|(_, d)| d.to == port(name)).map(|(_, d)| d.item.is_some()).collect::<Vec<_>>();
    let said = plan.run(&four, 2 * S);
    assert_eq!((heard(&said, "b.r"), heard(&said, "c.r")), (vec![false, false, true, true], vec![false, true, false, true]));
    assert_eq!((said.at("c.r")[0].as_str(), said.end()), ("1010001000 lost loss", [4, 4, 0, 0]));
    // What becomes of a packet at one receiver, or of the packets of somebody else, changes nothing at the other receiver
    let mut more = four.clone();
    more.extend([plug(0, "b.r", false), sends(S + 50 * MS, "c.r", 9)]);
    assert_eq!(heard(&plan.run(&more, 2 * S), "c.r"), [false, true, false, true]);
    // "The item count goes up for every item offered, also when the link is cut", or when the packet fails for another reason: the second packet is item 1
    for trouble in [vec![cut(S - 1), restore(S + 1)], vec![sends(S, "b.r", 9)], vec![plug(S, "c.r", false), plug(S + 50 * MS, "c.r", true)]] {
        let mut list = four[..2].to_vec();
        list.extend(trouble);
        let said = plan.run(&list, 2 * S);
        assert_eq!(said.at("c.r").last().unwrap(), &format!("{} 01", B + 100 * MS));
    }
}

// ---- Questions -----------------------------------------------------------------------------------------------------------------------------------

/// A port notices what has reached it before step 4 of the instant: from `a` on, and at `b` no more. A radio that sends gets no answer to either question,
/// from 1 ns after it began until the instant in which it ends.
fn what_is_at_the_antenna(make: Make) {
    let ask = |at, who| vec![asks(at, who, AirQuestion::Energy), asks(at, who, AirQuestion::Frame)];
    let mut list = vec![sends(S, "a.r", 7)];
    list.extend([S, A - 1, A, B - 1, B].into_iter().flat_map(|at| ask(at, "c.r")));
    list.extend([S, S + 1, S + AIR - 1, S + AIR].into_iter().flat_map(|at| ask(at, "a.r")));
    let said = three(make).run(&list, 2 * S);
    let answers = |who: &str| said.only(&["asks"]).iter().filter(|line| line.contains(who)).map(|line| line.rsplit(' ').next().unwrap()).collect::<Vec<_>>();
    assert_eq!(answers("c.r"), ["no", "no", "no", "no", "yes", "yes", "yes", "yes", "no", "no"]);
    assert_eq!(answers("a.r"), ["no", "no", "sending", "sending", "sending", "sending", "no", "no"]);
    // A question changes nothing
    assert_eq!(said.at("c.r"), [format!("{B} 07")]);
}

/// Rule 15's test. Two radios ask at 1 s and then send. Both hear silence, and a third radio receives neither. With a transmitter of another network on
/// the air: energy yes, frame no.
fn two_ask_and_send_in_one_instant(make: Make) {
    let both = [asks(S, "a.r", AirQuestion::Energy), asks(S, "b.r", AirQuestion::Energy), sends(S, "a.r", 1), sends(S, "b.r", 2)];
    let said = three(make).run(&both, 2 * S);
    assert_eq!(said.only(&["asks"]), ["1000000000 asks a.r energy: no", "1000000000 asks b.r energy: no"]);
    assert_eq!(said.at("c.r"), vec![format!("{B} lost collision"); 2]);
}

/// "A radio that tunes and asks in one act gets the answer for the new frequency", and the link keeps the new value.
fn tune_and_ask(make: Make) {
    let plan = channel(make, "2000", vec![("a.r", in_network(25), metres(0)), ("b.r", in_network(25), metres(100))]);
    for (to, answer) in [(434 * MHZ, "no"), (433 * MHZ, "yes")] {
        let list = [
            port_value(0, "b.r", "frequency", hertz(867 * MHZ - to)),
            sends(S, "a.r", 7),
            sets_and_asks(S + MS, "b.r", "frequency", hertz(to), AirQuestion::Frame),
            asks(S + 2 * MS, "b.r", AirQuestion::Energy),
        ];
        let said = plan.run(&list, 2 * S);
        assert_eq!(said.only(&["asks"]), [format!("1001000000 asks b.r frame: {answer}"), format!("1002000000 asks b.r energy: {answer}")]);
    }
    let said = plan.run(&[sends(S, "a.r", 7), sets_and_asks(S + MS, "b.r", "network_id", whole(26), AirQuestion::Frame)], 2 * S);
    assert_eq!(said.only(&["asks"]), ["1001000000 asks b.r frame: no"]);
}

/// "Send, then change" sends with the old value and the reverse with the new one (rule 2.3). `b` listens on 433 MHz and `c` on 434.
fn send_then_tune(make: Make) {
    let plan = channel(
        make,
        "2000",
        vec![
            ("a.r", in_network(25), metres(0)),
            ("b.r", in_network(25), metres(100)),
            ("c.r", radio(434 * MHZ, None, &[("air_rate", whole(64_000)), ("network_id", whole(25))]), metres(50)),
        ],
    );
    let tunes = turns(S, "a.r", "frequency", hertz(434 * MHZ));
    for (list, b, c) in [([sends(S, "a.r", 7), tunes.clone()], "07", "lost set_differently"), ([tunes, sends(S, "a.r", 7)], "lost set_differently", "07")] {
        let said = plan.run(&list, 2 * S);
        assert_eq!((said.at("b.r"), said.at("c.r"), said.end()), (vec![format!("{B} {b}")], vec![format!("{B} {c}")], [1, 0, 1, 0]));
    }
}

// ---- What it shows -----------------------------------------------------------------------------------------------------------------------------------

/// `airtime`: the share of the last whole second in which at least one port was sending. `a` from 1.000 to 1.010 s and `b` from 1.005 to 1.015 s: 15 ms, not
/// 20, also if they cannot hear each other. A packet over the edge of a second counts in both, 5 ms in each. A sender that stops after 2 ms counts 2 ms.
fn how_much_of_the_time_somebody_sends(make: Make) {
    for range in ["2000", "1"] {
        let mut plan = three(make);
        plan.spec.settings.insert("range".into(), exact(range));
        let list = [
            sends(S, "a.r", 1),
            sends(S + 5 * MS, "b.r", 2),
            sends(3 * S - 5 * MS, "c.r", 3),
            sends(4 * S, "a.r", 4),
            plug(4 * S + 2 * MS, "a.r", false),
            look(2 * S, &["airtime"]),
            look(3 * S, &["airtime"]),
            look(4 * S, &["airtime"]),
            look(5 * S, &["airtime"]),
            look(6 * S, &["airtime"]),
        ];
        let shown: Vec<_> = plan.run(&list, 7 * S).only(&["shows"]).iter().map(|line| line.rsplit('=').next().unwrap().to_string()).collect();
        assert_eq!(shown, ["0.015", "0.005", "0.005", "0.002", "0"]);
    }
}

/// Who hears whom, for the picture: computed by the function that judges a packet, so picture and simulation agree. The edge is inside; ends with equal
/// frequency and equal values that must match are one group; the range stands at each end.
fn who_hears_whom(make: Make) {
    let far = [2000 * METRE, 1, 0];
    let ends = vec![
        ("a.r", in_network(25), metres(0)),
        ("b.r", in_network(25), metres(2000)),
        ("c.r", in_network(25), far),
        ("d.r", in_network(26), metres(300)),
        ("e.r", in_network(25), metres(400)),
    ];
    let plan = channel(make, "2000", ends);
    let mut link = plan.link();
    link.change(t(0), &LinkChange::Power { port: port("e.r"), on: false }).unwrap();
    let reach = link.reach(t(0)).unwrap();
    let end = |name: &str| reach.ends.iter().find(|e| e.port == port(name)).unwrap();
    assert!(reach.ends.len() == 5 && reach.ends.iter().all(|e| e.range_mm == 2_000_000 && e.on == (e.port != port("e.r"))));
    assert!(end("a.r").group == end("b.r").group && end("a.r").group != end("d.r").group);
    assert_eq!(reach.pairs.len(), 20, "each to each of the others");
    let pair = |from: &str, to: &str| reach.pairs.iter().find(|p| (&p.from, &p.to) == (&port(from), &port(to))).unwrap();
    assert!(pair("a.r", "b.r").hears && pair("b.r", "a.r").hears && pair("a.r", "b.r").distance_mm == 2_000_000);
    assert!(!pair("a.r", "c.r").hears && !pair("c.r", "a.r").hears, "one nanometre beyond the edge");
    assert!(!pair("a.r", "d.r").hears && pair("a.r", "d.r").distance_mm == 300_000, "another network");
    assert!(!pair("a.r", "e.r").hears && !pair("e.r", "a.r").hears, "without power");
    assert_eq!((pair("a.r", "b.r").why, pair("a.r", "c.r").why, pair("a.r", "d.r").why), (None, Some(Why::TooFar), Some(Why::SetDifferently)));
    assert!(reach.pairs.iter().all(|p| p.hears == p.why.is_none()), "a reason for each pair that does not hear");
    // The same as what arrives
    let said = plan.run(&[power(0, "e.r", false), sends(S, "a.r", 7)], 2 * S);
    let arrived: Vec<_> = said.rx.iter().filter(|(_, d)| d.item.is_some()).map(|(_, d)| d.to.clone()).collect();
    assert_eq!(arrived, reach.pairs.iter().filter(|p| p.from == port("a.r") && p.hears).map(|p| p.to.clone()).collect::<Vec<_>>());
}

// ---- Everything together ---------------------------------------------------------------------------------------------------------------------------------

struct Dice(u64);
impl Dice {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % n
    }
}

/// 1,000 runs by chance, with fixed seeds, each in three orders: four radios of two networks, packets, plugs, power, retuning and questions, often in the
/// very instants in which something begins or ends. The link must say the same as the small one in this file, which was written from the rules, and the sum of
/// the four counts must hold at every instant (the driver looks). What the rules leave open does not occur. Of several reasons only the class is compared.
fn a_thousand_runs(make: Make) {
    const NAMES: [&str; 4] = ["a.r", "b.r", "c.r", "d.r"];
    for seed in 1..=1000u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let ends = NAMES.iter().enumerate().map(|(i, name)| (*name, in_network(if dice.below(4) == 0 { 26 } else { 25 }), metres([0, 100, 900, 1900][i])));
        let mut plan = channel(make, "1500", ends.collect());
        plan.seed = seed;
        plan.spec.conditions.insert("loss".into(), exact(["0", "0.3"][dice.below(2) as usize]));
        let (mut list, mut moments) = (vec![], vec![S]);
        // Per port: when its last packet began and ends, and whether it is there
        let (mut began, mut busy) = ([0u64; 4], [0u64; 4]);
        let mut there = [true; 4];
        let mut now = S;
        for k in 0..30 {
            now = match dice.below(3) {
                0 => *moments.iter().filter(|m| **m >= now).min_by_key(|m| (**m ^ seed) % 7).unwrap_or(&now),
                1 => now + 1,
                _ => now + dice.below(4_000) * US,
            };
            let who = dice.below(4) as usize;
            let (name, sending) = (NAMES[who], now <= busy[who]);
            match dice.below(8) {
                0..=3 if there[who] && !sending => {
                    let air = (1 + dice.below(5)) * MS;
                    list.push(offer(now, name, air_offer(&[k as u8], air)));
                    (began[who], busy[who]) = (now, now + air);
                    moments.extend([1000, 2668, 3002, 3335, 6004, 6337].map(|travel| now + travel + dice.below(2) * air));
                }
                4 if now != busy[who] && now != began[who] => {
                    there[who] = !there[who];
                    // Away and back in one instant, and sent in the instant of a change, are not judged here
                    list.push(plug(now, name, there[who]));
                    now += 1;
                }
                5 if !sending && there[who] => list.push(port_value(now, name, "network_id", whole(25 + dice.below(2) as i64))),
                6 | 7 if there[who] => list.push(asks(now, name, if dice.below(2) == 0 { AirQuestion::Energy } else { AirQuestion::Frame })),
                _ => {}
            }
        }
        let says = |plan: &Plan| {
            let said = plan.run(&list, 2 * S);
            let class = |line: &String| match (line.contains(" lost "), line.contains("set_differently")) {
                (true, true) => line.split(" lost ").next().unwrap().to_string() + " passed by",
                (true, false) => line.split(" lost ").next().unwrap().to_string() + " lost",
                _ => line.clone(),
            };
            (said.lines.iter().map(class).collect::<Vec<_>>(), said.end())
        };
        let small = Plan { make: &|s, e, seed, p| air(Wrong::Nothing, s, e, seed, p), spec: plan.spec.clone(), ends: plan.ends.clone(), places: plan.places.clone(), seed };
        assert_eq!(says(&plan), says(&small), "run {seed}: {list:?}");
    }
}

m4_checks![
    what_an_air_link_is,
    what_can_change,
    who_is_at_fault,
    when_it_arrives,
    travel_is_rounded_down_once,
    the_largest_places,
    a_place_that_is_not_known_yet,
    the_edge_of_the_range,
    too_far_and_set_differently,
    values_of_the_moment_of_sending,
    an_overlap_of_one_nanosecond,
    only_what_reaches_a_port_disturbs_it,
    another_network_disturbs,
    bands,
    a_sender_does_not_hear,
    a_receiver_changes,
    a_sender_stops,
    a_sender_retunes,
    a_later_packet_waits_behind,
    what_is_between_the_antennas_survives_a_cut,
    a_dead_antenna_sends_nothing,
    every_reason_is_named,
    the_luck_of_each_receiver,
    what_is_at_the_antenna,
    two_ask_and_send_in_one_instant,
    tune_and_ask,
    send_then_tune,
    how_much_of_the_time_somebody_sends,
    who_hears_whom,
    a_thousand_runs,
];

// ---- A small air link, right or wrong in one way ------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    /// Travel with floating numbers
    Floats,
    /// Squares in 64 bits
    SmallSquares,
    /// The smallest delay on top of the travel
    DelaysAdd,
    StopAtTheEndIsLate,
    DropsAreNotCounted,
    DropsCountForEach,
    PacketsOvertake,
    RetunesItsPacket,
    /// `delay` in place of the smallest delay, when it is larger
    DelayInstead,
    EdgeIsOutside,
    PicturesAnotherEdge,
    PicturesNoDistance,
    TooFarPassesBy,
    TooFarIsSilent,
    PlaceOfTheEnd,
    GuessesThePlace,
    ValuesOfTheEnd,
    OverlapAtTheSenders,
    TouchingSpoils,
    CollisionInOneNetwork,
    EverybodyDisturbs,
    BandsTouch,
    BandsDoNotExist,
    SendersHear,
    OnlyTheStateAtTheEnd,
    ValueCountsInB,
    ChangeIsAlwaysAChange,
    CutInBIsTooLate,
    WholeSignalAfterAStop,
    StopAfterTheEndSpoils,
    CutLosesAll,
    DeadAntennasSend,
    OneReason,
    LossOfTheSender,
    CountsWhatWasHeard,
    AnswersWhileSending,
    HearsItsOwnSignal,
    FrameIsEnergy,
    SignalUntilB,
    AsksWithTheOldValue,
    SendsWithTheLastValue,
    AddsTheAirtime,
    AirtimeOfTheBegin,
    WholeAirtimeAfterAStop,
    EverythingIsLost,
    MadeOfAnything,
    TakesAnyChange,
    TakesAnyOffer,
}

/// What a port is set to, and whether its antenna is alive, from one instant on.
#[derive(Clone, PartialEq)]
struct State {
    from: u64,
    line: AirLine,
    plugged: bool,
    power: bool,
}
struct Radio {
    name: PortName,
    /// The last state of each instant in which something was changed
    states: Vec<State>,
    /// What the line was before the last change. Only for a wrong link
    before: AirLine,
    items: u64,
}
struct Signal {
    n: u64,
    from: usize,
    at: u64,
    air: u64,
    stop: Option<u64>,
    line: AirLine,
    data: Data,
    /// Receiver, the first moment there, whether luck loses it
    legs: Vec<(usize, u64, bool)>,
    too_far: Vec<usize>,
    told: bool,
}
impl Signal {
    fn sent_until(&self) -> u64 {
        self.stop.unwrap_or(self.at + self.air)
    }
}
struct Air {
    wrong: Wrong,
    smallest: u64,
    seed: Seed,
    places: Arc<dyn Places>,
    radios: Vec<Radio>,
    signals: Vec<Signal>,
    cut: bool,
    /// From when on the link is cut or whole
    cuts: Vec<(u64, bool)>,
    range: i128,
    delay: u64,
    /// When the last packet of a sender has ended at a port: sender, receiver
    behind: BTreeMap<(usize, usize), u64>,
    loss: Share,
    offered: u64,
    counters: Counters,
    drops: Vec<Dropped>,
}

const LIMIT: i64 = 1 << 61;

fn nanometres(value: &Value) -> Option<i128> {
    let metres: Decimal = match value {
        Value::Decimal(d) => d.get(),
        Value::Whole(n) => n.get().into(),
        _ => return None,
    };
    (metres >= Decimal::ZERO).then(|| i128::try_from((metres * Decimal::from(METRE)).trunc()).unwrap())
}
fn is_share(value: &Value) -> Option<Share> {
    match value {
        Value::Decimal(d) => Share::new(*d).ok(),
        _ => None,
    }
}
fn count_of(value: &Value) -> Option<u64> {
    match value {
        Value::Whole(n) => n.get().try_into().ok(),
        _ => None,
    }
}
fn root(n: i128) -> i128 {
    let (mut low, mut high) = (0i128, 1i128 << 63);
    while low < high {
        let middle = (low + high + 1) / 2;
        if middle * middle <= n { low = middle } else { high = middle - 1 }
    }
    low
}

fn air(wrong: Wrong, spec: &LinkSpec, ends: &[(PortName, PortSpec)], seed: &Seed, places: Option<Arc<dyn Places>>) -> Made {
    let strict = wrong != Wrong::MadeOfAnything;
    let known = |key: &String| ["range", "delay", "loss"].contains(&key.as_str());
    if let Some(key) = spec.settings.keys().chain(spec.conditions.keys()).find(|key| !known(key) && strict) {
        return Err(format!("{}: {key} is not modelled", spec.name));
    }
    if spec.sends_again && strict {
        return Err("no radio sends again by itself".into());
    }
    let places = match places {
        Some(places) => places,
        None if strict => return Err("nobody knows where the antennas are".into()),
        None => Arc::new(Ways::default()),
    };
    let mut radios = vec![];
    for (name, facts) in ends {
        let line = match &facts.line {
            Some(Line::Air(line)) => line.clone(),
            _ if strict => return Err(format!("{name} is no antenna")),
            _ => continue,
        };
        let place = places.place(name, t(0));
        if strict && !place.as_ref().is_ok_and(|p| p.iter().all(|x| (-LIMIT..=LIMIT).contains(x))) {
            return Err(format!("{name} has no place"));
        }
        let state = State { from: 0, line: line.clone(), plugged: true, power: true };
        radios.push(Radio { name: name.clone(), states: vec![state], before: line, items: 0 });
    }
    radios.sort_by_key(|r| r.name.to_string());
    let mut link = Air {
        wrong,
        smallest: spec.smallest_delay_ns.get(),
        seed: seed.clone(),
        places,
        radios,
        signals: vec![],
        cut: false,
        cuts: vec![(0, false)],
        range: 0,
        delay: 0,
        behind: BTreeMap::new(),
        loss: Share::NONE,
        offered: 0,
        counters: Counters::default(),
        drops: vec![],
    };
    for (key, value) in spec.settings.iter().chain(&spec.conditions).filter(|(key, _)| known(key)) {
        link.change(t(0), &LinkChange::Set { key: key.clone(), value: value.clone(), from: None }).map_err(|e| e.to_string())?;
    }
    Ok(Box::new(link))
}

fn touch(wrong: Wrong, one: &AirLine, other: &AirLine) -> bool {
    let (f, g) = (one.frequency_hz.get(), other.frequency_hz.get());
    let width = |line: &AirLine| line.bandwidth_hz.map_or(0, Count::get);
    let (apart, widths) = (2 * f.abs_diff(g), width(one) + width(other));
    f == g || (wrong != Wrong::BandsDoNotExist && (apart < widths || (wrong == Wrong::BandsTouch && apart == widths)))
}
fn alike(one: &AirLine, other: &AirLine) -> bool {
    one.frequency_hz == other.frequency_hz && one.must_match == other.must_match
}

impl Air {
    fn is(&self, name: &PortName) -> Option<usize> {
        self.radios.iter().position(|r| r.name == *name)
    }
    fn state(&self, i: usize, at: u64) -> &State {
        self.radios[i].states.iter().rev().find(|s| s.from <= at).unwrap()
    }
    fn now(&self, i: usize) -> &State {
        self.radios[i].states.last().unwrap()
    }
    fn whole(&self, at: u64) -> bool {
        !self.cuts.iter().rev().find(|(from, _)| *from <= at).unwrap().1
    }
    /// Alive in `a`, between, and after step 1 of `b`.
    fn alive(&self, i: usize, a: u64, b: u64) -> bool {
        let last = if self.wrong == Wrong::CutInBIsTooLate { b - 1 } else { b };
        let good = |s: &State| s.plugged && s.power;
        if self.wrong == Wrong::OnlyTheStateAtTheEnd {
            return good(self.state(i, last)) && self.whole(last);
        }
        let inside = |from: u64| from > a && from <= last;
        good(self.state(i, a)) && self.whole(a) && self.radios[i].states.iter().filter(|s| inside(s.from)).all(good) && self.cuts.iter().all(|(from, cut)| !inside(*from) || !cut)
    }
    fn retuned(&self, i: usize, a: u64, b: u64) -> bool {
        let last = if self.wrong == Wrong::ValueCountsInB { b } else { b - 1 };
        let states = &self.radios[i].states;
        self.wrong != Wrong::OnlyTheStateAtTheEnd && states.windows(2).any(|w| w[1].from > a && w[1].from <= last && w[0].line != w[1].line)
            || self.wrong == Wrong::ChangeIsAlwaysAChange && states.iter().any(|s| s.from > a && s.from <= last)
    }
    fn place(&self, i: usize, at: Time) -> Result<[i64; 3], LinkError> {
        let name = &self.radios[i].name;
        let fail = |why: String| LinkError::NoPlace { port: name.clone(), why };
        let place = match self.places.place(name, at) {
            Err(_) if self.wrong == Wrong::GuessesThePlace => return Ok([0; 3]),
            place => place.map_err(fail)?,
        };
        if place.iter().all(|x| (-LIMIT..=LIMIT).contains(x)) || self.wrong == Wrong::GuessesThePlace { Ok(place) } else { Err(fail("is too far out".into())) }
    }
    /// The square of the distance, in square nanometres.
    fn square(&self, from: [i64; 3], to: [i64; 3]) -> i128 {
        let small = |x: i128| if self.wrong == Wrong::SmallSquares { i128::from(x as i64) } else { x };
        small((0..3).map(|i| small((i128::from(from[i]) - i128::from(to[i])).pow(2))).sum())
    }
    fn reached(&self, square: i128) -> bool {
        let edge = self.range * self.range;
        square < edge || (square == edge && self.wrong != Wrong::EdgeIsOutside)
    }
    fn travel(&self, square: i128) -> u64 {
        const C: i128 = 299_792_458;
        if self.wrong == Wrong::Floats { ((square as f64).sqrt() / C as f64) as u64 } else { root(square / (C * C)) as u64 }
    }
    /// When a signal is at a port: `[first, last)`.
    fn at_port(&self, signal: &Signal, leg: &(usize, u64, bool)) -> (u64, u64) {
        let until = if self.wrong == Wrong::WholeSignalAfterAStop { signal.at + signal.air } else { signal.sent_until() };
        (leg.1, leg.1 + until - signal.at)
    }
    fn overlap(&self, one: (u64, u64), other: (u64, u64)) -> bool {
        if self.wrong == Wrong::TouchingSpoils { one.0 <= other.1 && other.0 <= one.1 } else { one.0 < other.1 && other.0 < one.1 }
    }
    fn judge(&self, signal: &Signal, leg: &(usize, u64, bool)) -> Vec<Why> {
        let (i, a, b) = (leg.0, leg.1, leg.1 + signal.air);
        let mut why = vec![];
        let set = match self.wrong {
            Wrong::ValuesOfTheEnd | Wrong::OnlyTheStateAtTheEnd => &self.state(i, b).line,
            _ => &self.state(i, a).line,
        };
        if !alike(set, &signal.line) {
            why.push(Why::SetDifferently);
        }
        if !self.alive(i, a, b) || self.retuned(i, a, b) {
            why.push(Why::NotListening);
        }
        if self.wrong != Wrong::SendersHear && self.signals.iter().any(|own| own.from == i && self.overlap((own.at, own.sent_until()), (a, b))) {
            why.push(Why::OwnSending);
        }
        let disturbs = |other: &Signal| {
            if other.n == signal.n
                || other.from == i
                || !touch(self.wrong, &signal.line, &other.line)
                || (self.wrong == Wrong::CollisionInOneNetwork && !alike(&signal.line, &other.line))
            {
                return false;
            }
            if self.wrong == Wrong::OverlapAtTheSenders {
                return self.overlap((signal.at, signal.at + signal.air), (other.at, other.sent_until()));
            }
            if self.wrong == Wrong::EverybodyDisturbs {
                return self.overlap((a, b), (other.at + 1000, other.sent_until() + 1000));
            }
            other.legs.iter().any(|leg| leg.0 == i && self.overlap((a, b), self.at_port(other, leg)))
        };
        if self.signals.iter().any(disturbs) {
            why.push(Why::Collision);
        }
        if signal.stop.is_some() {
            why.push(Why::SenderStopped);
        }
        if leg.2 {
            why.push(Why::Loss);
        }
        if self.wrong == Wrong::OneReason {
            why.truncate(1);
        }
        why
    }
    fn open(&self) -> impl Iterator<Item = (&Signal, &(usize, u64, bool))> {
        self.signals.iter().flat_map(|s| s.legs.iter().map(move |leg| (s, leg)))
    }
    fn count(&mut self, lost: bool, why: &[Why]) {
        let c = &mut self.counters;
        match (lost, why.contains(&Why::SetDifferently) && self.wrong != Wrong::EverythingIsLost) {
            (false, _) => c.delivered += 1,
            (true, true) => c.passed_by += 1,
            (true, false) => c.lost += 1,
        }
    }
}

impl Link for Air {
    fn facts(&self) -> LinkFacts {
        LinkFacts::new(self.smallest)
    }
    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        let fault = |why: &str| Err(LinkError::AtFault { port: from.clone(), why: why.into() });
        let i = self.is(from).unwrap();
        let now = at.ns();
        let Offer::Air(what) = item else {
            return if self.wrong == Wrong::TakesAnyOffer { Ok(()) } else { fault("sends what is no transmission") };
        };
        let air = what.air_time_ns.get();
        if self.wrong != Wrong::TakesAnyOffer && (air == 0 || self.signals.iter().any(|s| s.from == i && s.sent_until() > now)) {
            return fault("sends in no time, or twice at once");
        }
        let (n, item) = (self.offered, self.radios[i].items);
        self.offered += 1;
        let alive = |link: &Air, i: usize| link.now(i).plugged && link.now(i).power && !link.cut;
        if !alive(self, i) && self.wrong != Wrong::DeadAntennasSend {
            if self.wrong != Wrong::CountsWhatWasHeard {
                self.radios[i].items += 1;
            }
            let why = if self.now(i).power { Why::Cut } else { Why::NoPower };
            self.drops.push(Dropped { n, from: from.clone(), why });
            let many = match self.wrong {
                Wrong::DropsAreNotCounted => 0,
                Wrong::DropsCountForEach => self.radios.len() as u64 - 1,
                _ => 1,
            };
            self.counters.lost += many;
            self.counters.sent += many;
            return Ok(());
        }
        self.radios[i].items += 1;
        let line = self.now(i).line.clone();
        let place_at = if self.wrong == Wrong::PlaceOfTheEnd { t(now + air) } else { at };
        let here = self.place(i, place_at)?;
        let (mut legs, mut too_far) = (vec![], vec![]);
        for r in (0..self.radios.len()).filter(|r| *r != i) {
            let square = self.square(here, self.place(r, place_at)?);
            if !self.reached(square) {
                if alike(&line, &self.now(r).line) {
                    too_far.push(r);
                } else if self.wrong == Wrong::TooFarPassesBy {
                    self.counters.passed_by += 1;
                    self.counters.sent += 1;
                }
                continue;
            }
            let way = match self.wrong {
                Wrong::DelaysAdd => self.smallest + self.travel(square) + self.delay,
                Wrong::DelayInstead => self.smallest.max(self.travel(square)).max(self.delay),
                _ => self.smallest.max(self.travel(square)) + self.delay,
            };
            let to = self.radios[r].name.to_string();
            let to = (self.wrong != Wrong::LossOfTheSender).then_some(to.as_str());
            let hit = self.seed.for_link("air", "loss", &from.to_string(), item, to).hits(self.loss);
            let mut begins = now + way;
            if self.wrong != Wrong::PacketsOvertake {
                let before = self.behind.entry((i, r)).or_default();
                begins = begins.max(*before);
                *before = begins + air;
            }
            legs.push((r, begins, hit));
        }
        if self.wrong == Wrong::TooFarIsSilent {
            too_far.clear();
        }
        self.counters.lost += too_far.len() as u64;
        self.counters.sent += (too_far.len() + legs.len()) as u64;
        self.counters.in_flight += legs.len() as u64;
        self.signals.push(Signal { n, from: i, at: now, air, stop: None, line, data: what.data.clone(), legs, too_far, told: false });
        Ok(())
    }
    fn decide(&mut self, _: Time, out: &mut Vec<Sent>) {
        let (names, lines): (Vec<_>, Vec<_>) = self.radios.iter().map(|r| (r.name.clone(), r.states.last().unwrap().line.clone())).unzip();
        for s in self.signals.iter_mut().filter(|s| !s.told) {
            s.told = true;
            if self.wrong == Wrong::SendsWithTheLastValue {
                s.line = lines[s.from].clone();
            }
            out.push(Sent {
                n: s.n,
                from: names[s.from].clone(),
                item: Item::Air { data: s.data.clone(), starts: t(s.at), ends: t(s.at + s.air) },
                legs: s.legs.iter().map(|(r, a, _)| (names[*r].clone(), t(a + s.air))).collect(),
                too_far: s.too_far.iter().map(|r| names[*r].clone()).collect(),
            });
        }
    }
    fn next(&self) -> Option<Time> {
        // What was judged before is never due again: `deliver` takes its leg out of the list of open ones
        self.open().filter(|(_, leg)| leg.0 != usize::MAX).map(|(s, leg)| leg.1 + s.air).filter(|b| *b > self.last()).min().map(t)
    }
    fn deliver(&mut self, at: Time, out: &mut Vec<Delivery>) {
        let now = at.ns();
        let mut said = vec![];
        for (s, leg) in self.open().filter(|(s, leg)| leg.1 + s.air == now) {
            let why = self.judge(s, leg);
            let item = why.is_empty().then(|| Item::Air { data: s.data.clone(), starts: t(leg.1), ends: at });
            said.push(Delivery { n: s.n, from: self.radios[s.from].name.clone(), to: self.radios[leg.0].name.clone(), sent_at: t(s.at), item, why });
        }
        for d in &said {
            self.counters.in_flight -= 1;
            self.count(d.item.is_none(), &d.why);
        }
        self.cuts.push((now, self.cut));
        out.extend(said);
    }
    fn counters(&self) -> Counters {
        self.counters
    }
    fn change(&mut self, at: Time, change: &LinkChange) -> Result<(), ChangeError> {
        self.can_change(change)?;
        let now = at.ns();
        let mut stops = vec![];
        match change {
            LinkChange::Cut | LinkChange::Restore => {
                self.cut = *change == LinkChange::Cut;
                self.cuts.push((now, self.cut));
                if self.cut {
                    stops.extend(0..self.radios.len());
                }
                if self.cut && self.wrong == Wrong::CutLosesAll {
                    self.signals.iter_mut().filter(|s| s.legs.iter().any(|leg| leg.1 + s.air > now)).for_each(|s| s.stop = Some(now.min(s.at + s.air)));
                }
            }
            LinkChange::Set { key, value, .. } => match key.as_str() {
                "range" => self.range = nanometres(value).unwrap(),
                "delay" => self.delay = count_of(value).unwrap(),
                "loss" => self.loss = is_share(value).unwrap(),
                _ => {}
            },
            LinkChange::Plug { port, .. } | LinkChange::Power { port, .. } | LinkChange::PortValue { port, .. } => {
                let Some(i) = self.is(port) else { return Ok(()) };
                let mut state = self.now(i).clone();
                let radio = &mut self.radios[i];
                if state.from < now || radio.states.len() == 1 {
                    radio.before = state.line.clone();
                }
                match change {
                    LinkChange::Plug { inside, .. } => state.plugged = *inside,
                    LinkChange::Power { on, .. } => state.power = *on,
                    LinkChange::PortValue { key, value, .. } => match (key.as_str(), count_of(value)) {
                        ("frequency", Some(f)) => state.line.frequency_hz = Count::new(f).unwrap(),
                        ("bandwidth", Some(w)) => state.line.bandwidth_hz = Some(Count::new(w).unwrap()),
                        _ => drop(state.line.must_match.insert(key.clone(), value.clone())),
                    },
                    _ => unreachable!(),
                }
                state.from = now;
                if self.wrong == Wrong::RetunesItsPacket {
                    let line = state.line.clone();
                    self.signals.iter_mut().filter(|s| s.from == i && s.at + s.air > now).for_each(|s| s.line = line.clone());
                }
                if !(state.plugged && state.power) {
                    stops.push(i);
                }
                let states = &mut self.radios[i].states;
                if now > 0 && states.last().is_some_and(|last| last.from == now) {
                    states.pop();
                }
                states.push(state);
            }
            _ => {}
        }
        for s in self.signals.iter_mut().filter(|s| stops.contains(&s.from) && s.stop.is_none()) {
            if now < s.at + s.air || (now == s.at + s.air && self.wrong != Wrong::StopAtTheEndIsLate) {
                s.stop = Some(now);
            } else if self.wrong == Wrong::StopAfterTheEndSpoils && s.legs.iter().any(|leg| leg.1 + s.air > now) {
                s.stop = Some(s.at + s.air);
            }
        }
        Ok(())
    }
    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError> {
        let good = match change {
            LinkChange::Cut | LinkChange::Restore => true,
            LinkChange::Plug { port, .. } | LinkChange::Power { port, .. } => self.is(port).is_some(),
            LinkChange::Set { key, value, from: None } => match key.as_str() {
                "range" => nanometres(value).is_some(),
                "delay" => count_of(value).is_some(),
                "loss" => is_share(value).is_some(),
                _ => false,
            },
            LinkChange::PortValue { port, key, value } => self.is(port).is_some_and(|i| match key.as_str() {
                "frequency" | "bandwidth" => count_of(value).is_some(),
                key => self.now(i).line.must_match.get(key).is_some_and(|old| std::mem::discriminant(old) == std::mem::discriminant(value)),
            }),
            _ => false,
        };
        if good || self.wrong == Wrong::TakesAnyChange { Ok(()) } else { Err(ChangeError::new("this channel cannot do that")) }
    }
    fn report(&mut self, _: Time, _: &mut Vec<(PortName, bool)>) {}
    fn drops(&mut self, _: Time, out: &mut Vec<Dropped>) {
        out.append(&mut self.drops);
    }
    fn outputs(&self, at: Time, out: &mut BTreeMap<String, Value>) {
        let second = at.ns() / S;
        let (begin, end) = if second == 0 { (0, at.ns().max(1)) } else { ((second - 1) * S, second * S) };
        let sent = |s: &Signal| if self.wrong == Wrong::WholeAirtimeAfterAStop { s.at + s.air } else { s.sent_until() };
        let mut spans: Vec<(u64, u64)> = self.signals.iter().map(|s| (s.at.max(begin), sent(s).min(end))).filter(|(from, to)| from < to).collect();
        if self.wrong == Wrong::AirtimeOfTheBegin {
            spans = self.signals.iter().filter(|s| (begin..end).contains(&s.at)).map(|s| (s.at, sent(s))).collect();
        }
        spans.sort();
        let (mut busy, mut until) = (0, 0);
        for (from, to) in spans {
            let from = if self.wrong == Wrong::AddsTheAirtime { from } else { from.max(until) };
            busy += to.saturating_sub(from);
            until = until.max(to);
        }
        let share: ExactDecimal = (Decimal::from(busy) / Decimal::from(end - begin)).into();
        out.insert("airtime".into(), Value::Decimal(share));
        out.insert("up".into(), Value::Switch(!self.cut));
    }
    fn ask(&self, at: Time, name: &PortName, question: AirQuestion) -> Result<AnswerIs, LinkError> {
        let (i, now) = (self.is(name).unwrap(), at.ns());
        let sending = self.signals.iter().any(|s| s.from == i && s.at < now && now < s.sent_until());
        if sending && self.wrong != Wrong::AnswersWhileSending {
            return Ok(AnswerIs::YouAreSending);
        }
        if !(self.now(i).plugged && self.now(i).power) || self.cut {
            return Ok(AnswerIs::Yes(false));
        }
        let line = if self.wrong == Wrong::AsksWithTheOldValue { &self.radios[i].before } else { &self.now(i).line };
        let here = |(s, leg): (&Signal, &(usize, u64, bool))| {
            let (first, last) = self.at_port(s, leg);
            let last = if self.wrong == Wrong::SignalUntilB { last + 1 } else { last };
            let known = question == AirQuestion::Energy || self.wrong == Wrong::FrameIsEnergy || alike(line, &s.line);
            leg.0 == i && first <= now && now < last && touch(self.wrong, line, &s.line) && known
        };
        let own = self.wrong == Wrong::HearsItsOwnSignal && self.signals.iter().any(|s| s.from == i && s.at + 1000 <= now && now < s.sent_until() + 1000);
        Ok(AnswerIs::Yes(own || self.open().any(here)))
    }
    fn reach(&self, at: Time) -> Option<Reach> {
        let on = |i: usize| self.now(i).plugged && self.now(i).power && !self.cut;
        let n = self.radios.len();
        let group = |i: usize| (0..n).find(|j| alike(&self.now(i).line, &self.now(*j).line)).unwrap() as u64;
        let range_mm = u64::try_from(self.range / 1_000_000).unwrap();
        let ends = (0..n).map(|i| End { port: self.radios[i].name.clone(), on: on(i), group: group(i), range_mm }).collect();
        let mut pairs = vec![];
        for (i, j) in (0..n).flat_map(|i| (0..n).map(move |j| (i, j))).filter(|(i, j)| i != j) {
            let square = self.square(self.place(i, at).ok()?, self.place(j, at).ok()?);
            let distance_mm = u64::try_from(root(square) / 1_000_000).unwrap();
            let inside = if self.wrong == Wrong::PicturesAnotherEdge { distance_mm <= range_mm } else { self.reached(square) };
            let why = match (on(i) && on(j), inside, group(i) == group(j)) {
                (false, ..) => Some(Why::NotListening),
                (_, false, _) => Some(if self.wrong == Wrong::PicturesNoDistance { Why::NotListening } else { Why::TooFar }),
                (.., false) => Some(Why::SetDifferently),
                _ => None,
            };
            pairs.push(Pair { from: self.radios[i].name.clone(), to: self.radios[j].name.clone(), distance_mm, hears: why.is_none(), why });
        }
        Some(Reach { ends, pairs })
    }
}
impl Air {
    /// The last instant in which something was delivered or changed.
    fn last(&self) -> u64 {
        self.cuts.last().unwrap().0
    }
}

#[test]
fn every_check_can_be_passed_and_finds_its_wrong_link() {
    macro_rules! wrong {
        ($($what:ident: $($check:ident),*;)*) => {
            &[$((stringify!($what), &|s: &LinkSpec, e: &[(PortName, PortSpec)], seed: &Seed, p: Option<Arc<dyn Places>>| air(Wrong::$what, s, e, seed, p), &[$(stringify!($check)),*])),*]
        };
    }
    let wrong: &[(&str, Make, &[&str])] = wrong![
        Floats: travel_is_rounded_down_once;
        SmallSquares: the_largest_places;
        DelaysAdd: when_it_arrives;
        DelayInstead: when_it_arrives;
        EdgeIsOutside: the_edge_of_the_range, who_hears_whom;
        PicturesAnotherEdge: who_hears_whom;
        PicturesNoDistance: who_hears_whom;
        DropsAreNotCounted: a_dead_antenna_sends_nothing;
        DropsCountForEach: a_dead_antenna_sends_nothing;
        StopAtTheEndIsLate: a_sender_stops;
        PacketsOvertake: a_later_packet_waits_behind;
        RetunesItsPacket: a_sender_retunes;
        TooFarPassesBy: too_far_and_set_differently;
        TooFarIsSilent: the_edge_of_the_range, the_largest_places;
        PlaceOfTheEnd: the_edge_of_the_range;
        GuessesThePlace: a_place_that_is_not_known_yet, the_largest_places;
        ValuesOfTheEnd: a_receiver_changes, a_thousand_runs;
        OverlapAtTheSenders: an_overlap_of_one_nanosecond, only_what_reaches_a_port_disturbs_it, a_thousand_runs;
        TouchingSpoils: an_overlap_of_one_nanosecond, a_sender_does_not_hear;
        CollisionInOneNetwork: another_network_disturbs;
        EverybodyDisturbs: only_what_reaches_a_port_disturbs_it;
        BandsTouch: bands;
        BandsDoNotExist: bands;
        SendersHear: a_sender_does_not_hear;
        OnlyTheStateAtTheEnd: a_receiver_changes;
        ValueCountsInB: a_receiver_changes;
        ChangeIsAlwaysAChange: a_receiver_changes;
        CutInBIsTooLate: a_receiver_changes;
        WholeSignalAfterAStop: a_sender_stops, a_thousand_runs;
        StopAfterTheEndSpoils: a_sender_stops;
        CutLosesAll: what_is_between_the_antennas_survives_a_cut;
        DeadAntennasSend: a_dead_antenna_sends_nothing;
        OneReason: every_reason_is_named;
        LossOfTheSender: the_luck_of_each_receiver, a_thousand_runs;
        CountsWhatWasHeard: the_luck_of_each_receiver;
        AnswersWhileSending: what_is_at_the_antenna;
        HearsItsOwnSignal: what_is_at_the_antenna;
        FrameIsEnergy: another_network_disturbs, tune_and_ask;
        SignalUntilB: what_is_at_the_antenna, a_thousand_runs;
        AsksWithTheOldValue: tune_and_ask;
        SendsWithTheLastValue: send_then_tune;
        AddsTheAirtime: how_much_of_the_time_somebody_sends;
        AirtimeOfTheBegin: how_much_of_the_time_somebody_sends;
        WholeAirtimeAfterAStop: how_much_of_the_time_somebody_sends;
        EverythingIsLost: another_network_disturbs, send_then_tune;
        MadeOfAnything: what_an_air_link_is;
        TakesAnyChange: what_can_change;
        TakesAnyOffer: who_is_at_fault;
    ];
    try_checks(CHECKS, &|s, e, seed, p| air(Wrong::Nothing, s, e, seed, p), wrong);
}
