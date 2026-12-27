//! The rules of the loop, as tests. They were written from `docs/design/exact-rules.md` and from the documentation of
//! `mm-contract` and `mm-engine`, before the engine existed.
//!
//! **Whoever writes the engine may delete `#[ignore]` lines here and nothing else.** If a test looks wrong, the text of
//! its source decides, not the engine.
//!
//! Each test begins with its source. A test looks only at records, at what a part was given, and at what the caller
//! gets. Nearly every test runs in five orders of calling and visiting, each with two orders of replies.

mod common;

use common::*;
use mm_contract::*;
use mm_engine::{CannotRun, Finish, Finished, Life, NotFinished, Order, RunError, WindowFn};
use mm_types::{Count, ExactDecimal, LONGEST_RUN, Rhythm, Time};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const S: u64 = 1_000_000_000;

fn crashed(outcome: &Outcome, part: &str, at: u64) {
    assert!(outcome.lines.contains(&format!("{at} life {part} crashed broke-contract")), "{:#?}", outcome.lines);
    assert_eq!(outcome.end.as_ref().unwrap().summary.verdict, Verdict::Failed(EndReason::Crashed));
}

fn passed(outcome: &Outcome) {
    assert_eq!(outcome.end.as_ref().unwrap().summary.verdict, Verdict::Passed, "{:#?}", outcome.lines);
    assert_eq!(outcome.error, None);
}

// ---- Rule 6: one pass per instant ------------------------------------------------------------------------------------------

/// Rule 6, test; `expected.md` 6a.
#[test]
#[ignore = "W2"]
fn three_instants_over_a_link_of_1_ns() {
    let net = || {
        Net::new(10 * S)
            .part("a", &["uart"], plan(vec![(5 * S, vec![send("uart", "q")])]))
            .part("b", &["uart"], on_arrival(vec![send("uart", "r")]))
            .link("w", pipe(&["a.uart", "b.uart"], 1))
    };
    in_every_order(net, |run| {
        assert_eq!(run.times(), [0, 5_000_000_000, 5_000_000_001, 5_000_000_002, 10_000_000_000]);
        let expected = [
            "5000000000 tx w #0 a.uart q -> b.uart@5000000001",
            "5000000001 rx w #0 b.uart",
            "5000000001 tx w #1 b.uart r -> a.uart@5000000002",
            "5000000002 rx w #1 a.uart",
            "10000000000 end passed w:2=2+0+0",
        ];
        assert_eq!(run.after_run(), expected);
        assert_eq!(run.turns("b"), [(5 * S + 1, vec!["uart:q".to_string()])]);
        let summary = &run.end.as_ref().unwrap().summary;
        assert_eq!((summary.time, summary.instants, summary.verdict), (t(10 * S), Count::from(5), Verdict::Passed));
    });
}

/// `Engine::counters`: "The counters of every link as they are now, by its name." So also in the middle of a run, and also of a link
/// that carried nothing yet.
#[test]
#[ignore = "W2"]
fn the_counters_during_a_run_are_those_of_now() {
    for order in ORDERS {
        let net = Net::new(200).part("a", &["uart"], plan(vec![(100, vec![send("uart", "q")])])).part("b", &["uart"], on_arrival(vec![send("uart", "rr")]));
        let net = net.part("c", &["uart"], plan(vec![(120, vec![send("uart", "x")])])).part("d", &["uart"], quiet());
        let mut run = net.link("w", pipe(&["a.uart", "b.uart"], 10)).link("v", pipe(&["c.uart", "d.uart"], 200)).sorted().start(order, false).unwrap();
        for (at, v, w) in [(0, "0=0+0+0", "0=0+0+0"), (100, "0=0+0+0", "1=0+0+1"), (110, "0=0+0+0", "3=1+0+2"), (120, "1=0+0+1", "3=3+0+0"), (200, "1=0+0+1", "3=3+0+0")] {
            run.go_to(at);
            let now: Vec<(String, String)> = run.engine.counters().iter().map(|(name, c)| (name.clone(), counters(c))).collect();
            assert_eq!(now, [("v".to_string(), v.to_string()), ("w".to_string(), w.to_string())], "at {at}");
        }
    }
}

/// Rule 6, test, and rule 6.2; `expected.md` 6b; `CannotRun::NoDelay`: "in its `LinkSpec` or in its own facts". A delay of 1 ns is
/// accepted: the test above.
#[test]
#[ignore = "W2"]
fn a_link_without_delay_is_refused() {
    for (spec, facts) in [(0, 0), (0, 1), (1, 0)] {
        let net = Net::new(10).part("a", &["uart"], plan(vec![])).part("b", &["uart"], quiet());
        let mut net = net.link("wire", pipe(&["a.uart", "b.uart"], facts));
        net.system.links[0].smallest_delay_ns = Count::from(spec);
        assert_eq!(refused(net), CannotRun::NoDelay { link: "wire".into() }, "{spec} and {facts}");
    }
}

/// Rule 6.2; `expected.md` 6b; `Next::Wake`: "which must be later than now". What does not follow the contract is
/// `CrashKind::BrokeContract`: "It sent something that the contract does not allow."
#[test]
#[ignore = "W2"]
fn a_wake_time_must_be_later_than_now() {
    let asks = |now: u64, wake: u64| move || Net::new(20).part("a", &[], plan(vec![(now, vec![wake_at(wake)])])).part("b", &[], quiet());
    for (now, wake) in [(0, 0), (5, 5), (5, 4), (5, 0)] {
        in_every_order(asks(now, wake), |run| {
            crashed(run, "a", now);
            assert_eq!(run.turns("a").len(), usize::from(now > 0), "a part that has crashed gets no more turns");
        });
    }
    for (now, turns) in [(0, vec![1]), (5, vec![5, 6])] {
        in_every_order(asks(now, now + 1), |run| {
            passed(run);
            assert_eq!(run.turns("a").iter().map(|(at, _)| *at).collect::<Vec<_>>(), turns);
        });
    }
}

/// Rule 6.1: nobody acts twice in an instant. `Done::next`: the last answer says when the next turn comes.
#[test]
#[ignore = "W2"]
fn an_arrival_and_a_wake_time_give_one_turn() {
    let net = |at: u64| {
        move || {
            let mut turn = 0;
            // `b` asks once, for 110. After its next turn it wants nothing more
            let b: Behaviour = Box::new(move |message| {
                turn += 1;
                match message {
                    ToPart::Stop(_) => ReplyKind::Stopped,
                    _ => ReplyKind::of(Done::new(message.part(), if turn == 1 { Next::Wake(t(110)) } else { Next::OnlyOnArrival })),
                }
            });
            Net::new(200).part("a", &["uart"], plan(vec![(at, vec![send("uart", "x")])])).part("b", &["uart"], b).link("w", pipe(&["a.uart", "b.uart"], 10))
        }
    };
    // It arrives together with the wake time, and before it: then the wake time is not wanted any more
    for (sent, arrives) in [(100, 110), (90, 100)] {
        in_every_order(net(sent), |run| {
            assert_eq!(run.turns("b"), [(arrives, vec!["uart:x".to_string()])]);
            assert_eq!(run.times(), [0, sent, arrives, 200]);
        });
    }
}

/// Rule 7.1, the order of the steps: data, then acts, then links. Rule 15.1: what is offered in an instant is not part of
/// it for anybody else.
#[test]
#[ignore = "W2"]
fn the_steps_of_one_instant_in_the_recording() {
    let net = || {
        Net::new(20)
            .part("a", &["free", "uart"], on_arrival(vec![out("got", 1), send("uart", "back"), send("free", "x")]))
            .part("b", &["uart"], plan(vec![(0, vec![send("uart", "1")]), (10, vec![out("late", 2), send("uart", "2")])]))
            .link("w", pipe(&["a.uart", "b.uart"], 10))
    };
    in_every_order(net, |run| {
        let expected = [
            "0 tx w #0 b.uart 1 -> a.uart@10",
            "10 rx w #0 a.uart",
            "10 part a got=1",
            "10 part b late=2",
            "10 no_link a.free x",
            "10 tx w #1 a.uart back -> b.uart@20",
            "10 tx w #2 b.uart 2 -> a.uart@20",
        ];
        assert_eq!(run.after_run()[..7], expected);
    });
}

// ---- Rule 8: order by name ----------------------------------------------------------------------------------------------

/// Rule 8.1 and 8.2, test; `expected.md` 8b.
#[test]
#[ignore = "W2"]
fn names_are_compared_as_text() {
    let names = ["robot_a/gps", "esc2", "robot2/gps", "robot/gps", "esc10"];
    let net = || names.iter().fold(Net::new(5), |net, name| net.part(name, &["free"], plan(vec![(5, vec![out("v", 1), send("free", "x")])])));
    in_every_order(net, |run| {
        let expected = [
            "5 part esc10 v=1",
            "5 part esc2 v=1",
            "5 part robot/gps v=1",
            "5 part robot2/gps v=1",
            "5 part robot_a/gps v=1",
            "5 no_link esc10.free x",
            "5 no_link esc2.free x",
            "5 no_link robot/gps.free x",
            "5 no_link robot2/gps.free x",
            "5 no_link robot_a/gps.free x",
        ];
        assert_eq!(run.after_run()[..10], expected);
    });
}

/// Rule 8.4 and the documentation of `Order`: it must not change any recording. The order of records in an instant is that
/// of the names of links and parts (`mm_contract::record`).
#[test]
#[ignore = "W2"]
fn no_order_of_calling_changes_the_recording() {
    // Three parts in a ring. All send on both ports at once, the later port first
    let both = || plan(vec![(100, vec![send("right", "R"), send("left", "L"), out("sent", 2)])]);
    let net = || {
        Net::new(200)
            .part("c", &["left", "right"], both())
            .part("a", &["left", "right"], both())
            .part("b", &["left", "right"], both())
            .link("w3", pipe(&["a.right", "b.left"], 10))
            .link("w1", pipe(&["b.right", "c.left"], 10))
            .link("w2", pipe(&["c.right", "a.left"], 10))
    };
    in_every_order(net, |run| {
        let at_100: Vec<&str> = run.lines.iter().map(String::as_str).filter(|l| l.starts_with("100 ")).collect();
        let expected = [
            "100 part a sent=2",
            "100 part b sent=2",
            "100 part c sent=2",
            "100 tx w1 #0 b.right R -> c.left@110",
            "100 tx w1 #1 c.left L -> b.right@110",
            "100 tx w2 #0 a.left L -> c.right@110",
            "100 tx w2 #1 c.right R -> a.left@110",
            "100 tx w3 #0 a.right R -> b.left@110",
            "100 tx w3 #1 b.left L -> a.right@110",
        ];
        assert_eq!(at_100, expected);
        // Every part hears at both ports at once: the name of the receiving port decides
        for part in ["a", "b", "c"] {
            assert_eq!(run.turns(part).last().unwrap(), &(110, vec!["left:R".to_string(), "right:L".to_string()]));
        }
        assert_eq!(only(&run.lines, &["end"]), ["200 end passed w1:2=2+0+0 w2:2=2+0+0 w3:2=2+0+0"]);
    });
}

fn into_a_careless_link() -> Net {
    let mut link = hub(&["c.in", "a.out", "b.out"], 10);
    link.careless = true;
    let sender = |bytes: &str| plan(vec![(100, vec![send("out", bytes)])]);
    Net::new(200).part("a", &["out"], sender("from-a")).part("b", &["out"], sender("from-b")).part("c", &["in"], quiet()).link("w", link)
}

/// `Link`, step 4: "The offers come in the order (sender's full name, sending order)." So even a link with such a mistake
/// gives equal runs. Test 15x of experiment 25.
#[test]
#[ignore = "W2"]
fn a_careless_link_gives_equal_runs_too() {
    in_every_order(into_a_careless_link, |run| assert_eq!(run.turns("c"), [(110, vec!["in:from-a".to_string()])]));
}

/// `Link`, step 4: "An item that the engine held until `t` takes its place among the others: the sender's name decides, and
/// for one sender the held item was sent first. All links get their offers before any link decides." `Engine::step`: the order is
/// a promise "to each link by itself", so the offers of each link are compared alone.
#[test]
#[ignore = "W2"]
fn held_and_new_items_are_offered_by_the_name_of_the_sender() {
    for order in ORDERS {
        // `b` and `d` run ahead at 100 and send for 150; `a`, `b` and `c` send at 150
        let ahead = |bytes: &str, new: Vec<Do>| plan(vec![(100, vec![send_at(150, "out", bytes)]), (150, new)]);
        let net = Net::new(200)
            .part("a", &["out"], plan(vec![(150, vec![send("out", "a-new")])]))
            .part("b", &["out"], ahead("b-held", vec![send("out", "b-new")]))
            .part("c", &["out"], plan(vec![(150, vec![send("out", "c-new"), send("out", "c-second")])]))
            .part("d", &["out"], ahead("d-held", vec![]))
            .part("r", &["x", "y"], quiet());
        // Both links write into one list. `b` and `d` are on the first one, `a` and `c` on the second
        let (mut first, mut second) = (hub(&["r.x", "b.out", "d.out"], 10), hub(&["r.y", "a.out", "c.out"], 10));
        second.calls = Arc::clone(&first.calls);
        first.careless = true;
        second.careless = true;
        let calls = Arc::clone(&first.calls);
        let mut net = net.link("w1", first).link("w2", second);
        net.window = Some(wide_window(&net.system, 100, 100));
        net.sorted().start(order, false).unwrap().run_to_the_end(Finish::AtEnd);
        let at_150: Vec<Call> = calls.lock().unwrap().iter().filter(|c| matches!(c, Call::Offer(150, ..) | Call::Decide(150))).cloned().collect();
        let offer = |from: &str, bytes: &str| Call::Offer(150, from.into(), bytes.into());
        let (offers, decisions) = at_150.split_at(at_150.len() - 2);
        assert_eq!(decisions, [Call::Decide(150), Call::Decide(150)], "all offers before any decision, {order:?}: {at_150:?}");
        let of = |senders: [&str; 2]| offers.iter().filter(|c| matches!(c, Call::Offer(_, from, _) if senders.contains(&from.as_str()))).cloned().collect::<Vec<_>>();
        assert_eq!(of(["b.out", "d.out"]), [offer("b.out", "b-held"), offer("b.out", "b-new"), offer("d.out", "d-held")], "w1, {order:?}");
        assert_eq!(of(["a.out", "c.out"]), [offer("a.out", "a-new"), offer("c.out", "c-new"), offer("c.out", "c-second")], "w2, {order:?}");
        assert_eq!(offers.len(), 6, "{order:?}: {offers:?}");
    }
}

/// The same, seen in the recording: a careless link lets only the first offer through. The held item of `b` came to the engine
/// first, and the new one of `a` still goes first.
#[test]
#[ignore = "W2"]
fn a_new_item_goes_before_a_held_one_if_the_name_says_so() {
    let net = || {
        let mut link = hub(&["c.in", "a.out", "b.out"], 10);
        link.careless = true;
        let a = plan(vec![(150, vec![send("out", "new")])]);
        let mut net = Net::new(200).part("a", &["out"], a).part("b", &["out"], plan(vec![(100, vec![send_at(150, "out", "held")])])).part("c", &["in"], quiet()).link("w", link);
        net.window = Some(wide_window(&net.system, 100, 100));
        net
    };
    in_every_order(net, |run| assert_eq!(run.turns("c"), [(160, vec!["in:new".to_string()])]));
}

/// **Control** for the tests above: test 15x of experiment 25. Without the sorting the orders do give other results, so
/// these tests can see one.
#[test]
#[ignore = "W2"]
fn an_engine_that_sorts_nothing_is_found() {
    let heard = |net: Net, order| {
        let mut run = net.sorted().start(order, false).unwrap();
        run.engine = run.engine.unsorted_for_tests();
        run.run_to_the_end(Finish::AtEnd)
    };
    let c = |order| heard(into_a_careless_link(), order).turns("c");
    assert_eq!(c(Order::ByName), [(110, vec!["in:from-a".to_string()])]);
    assert_eq!(c(Order::Reversed), [(110, vec!["in:from-b".to_string()])]);
    let r = |order| heard(two_ports(100, 100), order).turns("r");
    assert_ne!(r(Order::ByName), r(Order::Reversed));

    // `Shuffled` is an order of its own, "another order in each instant": in ten instants the careless link, which lets only the first
    // offer through, also takes one that is neither the first nor the last by name
    let five = || {
        let mut link = hub(&["r.in", "a.out", "b.out", "c.out", "d.out", "e.out"], 5);
        link.careless = true;
        let sender = |name: &str| plan((1..=10).map(|i| (100 * i, vec![send("out", name)])).collect());
        let net = ["a", "b", "c", "d", "e"].iter().fold(Net::new(2000).part("r", &["in"], quiet()), |net, name| net.part(name, &["out"], sender(name)));
        net.link("w", link)
    };
    let through = |order| heard(five(), order).turns("r").into_iter().flat_map(|(_, items)| items).collect::<Vec<String>>();
    assert_eq!(through(Order::ByName), vec!["in:a"; 10]);
    assert_eq!(through(Order::Reversed), vec!["in:e"; 10]);
    for n in [1, 2, 77] {
        let through = through(Order::Shuffled(n));
        assert_eq!(through.len(), 10);
        assert!(through.iter().any(|item| item != "in:a" && item != "in:e"), "Shuffled({n}) is no order of its own: {through:?}");
    }

    // Step 4 visits the links in another order too: two links close an item in one instant
    let tx = |order| {
        let sender = |bytes: &str| plan(vec![(100, vec![send("out", bytes)])]);
        let net = Net::new(200).part("a", &["out"], sender("1")).part("b", &["out"], sender("2")).part("r", &["x", "y"], quiet());
        let run = heard(net.link("w1", pipe(&["a.out", "r.x"], 10)).link("w2", pipe(&["b.out", "r.y"], 10)), order);
        only(&run.lines, &["tx"]).into_iter().map(String::from).collect::<Vec<_>>()
    };
    let (first, second) = ("100 tx w1 #0 a.out 1 -> r.x@110", "100 tx w2 #0 b.out 2 -> r.y@110");
    assert_eq!(tx(Order::ByName), [first, second]);
    assert_eq!(tx(Order::Reversed), [second, first]);
}

// ---- Rule 10: the end ------------------------------------------------------------------------------------------------------

/// Rule 10.5 and 10.7, test; `expected.md` 10b.
#[test]
#[ignore = "W2"]
fn arrivals_around_the_end() {
    let sent_at = |at: u64| {
        move || {
            Net::new(10 * S)
                .part("a", &["uart"], plan(vec![(at, vec![send("uart", "f")])]))
                .part("b", &["uart"], on_arrival(vec![out("got", 1)]))
                .link("w", pipe(&["a.uart", "b.uart"], 100_000_000))
        }
    };
    in_every_order(sent_at(9_990_000_000), |run| {
        assert_eq!(run.times(), [0, 9_990_000_000, 10_000_000_000]);
        assert_eq!(run.after_run(), ["9990000000 tx w #0 a.uart f -> b.uart@10090000000", "10000000000 end passed w:1=0+0+1"]);
    });
    // Exactly at the end: it arrives, and the part still acts
    in_every_order(sent_at(9_900_000_000), |run| {
        let expected = ["9900000000 tx w #0 a.uart f -> b.uart@10000000000", "10000000000 rx w #0 b.uart", "10000000000 part b got=1", "10000000000 end passed w:1=1+0+0"];
        assert_eq!(run.after_run(), expected);
    });
    // 1 ns later: on its way, and not lost
    in_every_order(sent_at(9_900_000_001), |run| {
        assert_eq!(run.after_run(), ["9900000001 tx w #0 a.uart f -> b.uart@10000000001", "10000000000 end passed w:1=0+0+1"]);
        assert!(run.turns("b").is_empty());
    });
}

/// Rule 10.5: the instant at the end is worked through completely, and nothing later happens. A run of length 0 has one
/// instant: "time 0 first", and "the end is always an instant" (`mm_engine`).
#[test]
#[ignore = "W2"]
fn the_last_instant_is_complete() {
    let acts = || vec![out("v", 1), send("uart", "x")];
    let net =
        |end: u64| move || Net::new(end).part("a", &["uart"], plan(vec![(end, acts()), (end + 1, acts())])).part("b", &["uart"], quiet()).link("w", pipe(&["a.uart", "b.uart"], 1));
    in_every_order(net(7), |run| {
        assert_eq!(run.times(), [0, 7]);
        assert_eq!(run.after_run(), ["7 part a v=1", "7 tx w #0 a.uart x -> b.uart@8", "7 end passed w:1=0+0+1"]);
    });
    in_every_order(net(0), |run| {
        assert_eq!(run.times(), [0]);
        assert_eq!(run.after_run(), ["0 part a v=1", "0 tx w #0 a.uart x -> b.uart@1", "0 end passed w:1=0+0+1"]);
    });
}

/// Rule 10.2: data that is sent in the answer to `start` has the time 0.
#[test]
#[ignore = "W2"]
fn what_start_sends_has_the_time_0() {
    let net = || Net::new(5).part("a", &["uart"], plan(vec![(0, vec![out("v", 1), send("uart", "x")])])).part("b", &["uart"], quiet()).link("w", pipe(&["a.uart", "b.uart"], 3));
    in_every_order(net, |run| {
        assert_eq!(run.after_run(), ["0 part a v=1", "0 tx w #0 a.uart x -> b.uart@3", "3 rx w #0 b.uart", "5 end passed w:1=1+0+0"]);
        assert!(run.turns("a").is_empty());
    });
}

/// Design 2.4, "a rhythm is never a sum of rounded periods": beats 1, 2, 3 and 1000 at 3 Hz. The engine gives a part its
/// turn at exactly the moment that it asked for.
#[test]
#[ignore = "W2"]
fn beats_at_3_hz() {
    let mut run = {
        let rhythm = Rhythm::new(ExactDecimal::parse("3").unwrap(), Time::ZERO).unwrap();
        let mut beat = 0;
        let part: Behaviour = Box::new(move |message| {
            if matches!(message, ToPart::Stop(_)) {
                return ReplyKind::Stopped;
            }
            beat += 1;
            ReplyKind::of(Done::new(message.part(), rhythm.beat(beat).map_or(Next::OnlyOnArrival, Next::Wake)))
        });
        Net::new(334 * S).part("a", &[], part).sorted().start(Order::ByName, false).unwrap()
    };
    assert_eq!(run.go(), None);
    let turns = run.finish(Finish::AtEnd).turns("a");
    // Turn 0 is beat 1, because beat 0 is inside `start`
    assert_eq!([0, 1, 2, 999].map(|n| turns[n].0), [333_333_333, 666_666_666, 1_000_000_000, 333_333_333_333]);
}

// ---- Rule 13.4: simultaneous arrivals --------------------------------------------------------------------------------------

/// Two senders into one port. The link numbers them against their names, and hands them over from behind.
fn one_port(at_a: u64, at_b: u64, slower_b: u64) -> Net {
    let mut link = hub(&["c.in", "esc10.out", "esc2.out"], 10);
    link.closes_backwards = true;
    link.hands_over_backwards = true;
    link.slower.insert(port("esc2.out"), 10 + slower_b);
    let sender = |at: u64, bytes: &str| plan(vec![(at, vec![send("out", bytes)])]);
    Net::new(500).part("esc10", &["out"], sender(at_a, "ten")).part("esc2", &["out"], sender(at_b, "two")).part("c", &["in"], quiet()).link("w", link)
}

/// Rule 13.4; `expected.md` 13c; the documentation of `Delivery`: "ordered by `sent_at`; then, if the ports differ, by the
/// receiving port, else by the sender's full name; then by `n`". A `tie` only when a name decided.
#[test]
#[ignore = "W2"]
fn simultaneous_arrivals_at_one_port() {
    // Sent at the same moment: the sender's name, as text, and not the number of the item
    in_every_order(
        || one_port(100, 100, 0),
        |run| {
            assert_eq!(run.turns("c"), [(110, vec!["in:ten".to_string(), "in:two".to_string()])]);
            assert_eq!(only(&run.lines, &["tie"]), ["110 tie c: c.in<esc10.out c.in<esc2.out"]);
        },
    );
    // `esc2` sent earlier: it comes first against its name, and no name decided
    in_every_order(
        || one_port(100, 95, 5),
        |run| {
            assert_eq!(run.turns("c"), [(110, vec!["in:two".to_string(), "in:ten".to_string()])]);
            assert!(only(&run.lines, &["tie"]).is_empty());
        },
    );
}

/// Rule 13.4, "then by the order in which that sender sent them"; `expected.md` 13c.
#[test]
#[ignore = "W2"]
fn simultaneous_arrivals_from_one_sender() {
    let net = |b_too: bool| {
        move || {
            let mut link = hub(&["c.in", "a.out", "b.out"], 10);
            link.hands_over_backwards = true;
            let b = if b_too { vec![send("out", "z")] } else { vec![] };
            Net::new(200)
                .part("a", &["out"], plan(vec![(100, vec![send("out", "y"), send("out", "x")])]))
                .part("b", &["out"], plan(vec![(100, b)]))
                .part("c", &["in"], quiet())
                .link("w", link)
        }
    };
    in_every_order(net(false), |run| {
        assert_eq!(run.turns("c"), [(110, vec!["in:y".to_string(), "in:x".to_string()])]);
        assert!(only(&run.lines, &["tie"]).is_empty(), "no name decided");
    });
    in_every_order(net(true), |run| {
        assert_eq!(run.turns("c"), [(110, vec!["in:y".to_string(), "in:x".to_string(), "in:z".to_string()])]);
        assert_eq!(only(&run.lines, &["tie"]), ["110 tie c: c.in<a.out c.in<a.out c.in<b.out"]);
    });
}

/// `TieRecord`: "It holds only arrivals whose `sent_at` is equal. Two such groups at one part give two records." And "a piece
/// that was lost completely is no arrival, and is in no tie".
#[test]
#[ignore = "W2"]
fn every_tie_has_its_own_record() {
    // All arrive at 110. Two were sent at 90, one at 93, two at 95. The items get the numbers 0 to 4 in this order
    let senders = [("s5", 90), ("s4", 90), ("s3", 93), ("s2", 95), ("s1", 95)];
    let net = |loses: Option<u64>| {
        move || {
            let mut link = hub(&["c.in", "s1.out", "s2.out", "s3.out", "s4.out", "s5.out"], 10);
            link.loses = loses.map(|n| (n, vec![0])).into_iter().collect();
            let mut net = Net::new(200).part("c", &["in"], quiet());
            for (name, at) in senders {
                link.slower.insert(port(&format!("{name}.out")), 110 - at);
                net = net.part(name, &["out"], plan(vec![(at, vec![send("out", &name[1..])])]));
            }
            net.link("w", link)
        }
    };
    let (early, late) = ("110 tie c: c.in<s4.out c.in<s5.out", "110 tie c: c.in<s1.out c.in<s2.out");
    let heard = |bytes: &[&str]| [(110, bytes.iter().map(|b| format!("in:{b}")).collect::<Vec<_>>())];
    in_every_order(net(None), |run| {
        assert_eq!(run.turns("c"), heard(&["4", "5", "3", "1", "2"]));
        assert_eq!(only(&run.lines, &["tie"]), [early, late]);
    });
    // One of the first two is lost: then only the other tie is left
    in_every_order(net(Some(0)), |run| {
        assert_eq!(run.turns("c").last().unwrap().1.len(), 4);
        assert_eq!(only(&run.lines, &["tie"]), [late]);
    });
}

/// `TieRecord`: "Arrivals at a part that has crashed in an earlier instant give no record." What a link does goes on.
#[test]
#[ignore = "W2"]
fn arrivals_at_a_crashed_part_are_no_tie() {
    in_every_order(
        || one_port(100, 100, 0).replace("c", plan(vec![(50, vec![crash("panic", "why")])])),
        |run| {
            assert!(only(&run.lines, &["tie"]).is_empty());
            assert_eq!(only(&run.lines, &["rx"]).len(), 2);
        },
    );
}

/// The order of the records of one instant (`mm_contract::Record`): "by kind, in the order in which `Record` lists them (step 2: all
/// `rx`, then all `tie`; step 3: all `part`, then all `life`)"; "several `rx` of one link by `n`, then by the name of the receiving
/// port".
#[test]
#[ignore = "W2"]
fn records_are_ordered_by_kind_then_by_name_then_by_number() {
    let net = || {
        let sender = |bytes: &str, then: Do| plan(vec![(100, vec![send("io", bytes)]), (110, vec![then])]);
        let mut link = pipe(&["c.io", "b.io", "a.io"], 10);
        (link.to_all, link.hands_over_backwards) = (true, true);
        Net::new(200).part("a", &["io"], sender("x", crash("panic", ""))).part("b", &["io"], sender("y", out("v", 1))).part("c", &["io"], quiet()).link("a_link", link)
    };
    in_every_order(net, |run| {
        let expected = [
            "110 rx a_link #0 b.io",
            "110 rx a_link #0 c.io",
            "110 rx a_link #1 a.io",
            "110 rx a_link #1 c.io",
            "110 tie c: c.io<a.io c.io<b.io",
            "110 part b v=1",
            "110 life a crashed panic",
        ];
        assert_eq!(run.after_run()[2..9], expected);
    });
}

/// The same for step 2 alone: the tie at `a` comes after the `rx` of `z`, although its name comes first.
#[test]
#[ignore = "W2"]
fn all_rx_come_before_all_ties() {
    let net = || {
        let sender = || plan(vec![(100, vec![send("io", "x")])]);
        let net = Net::new(200).part("a", &["x", "y"], quiet()).part("b", &["io"], sender()).part("c", &["io"], sender());
        net.link("y", pipe(&["a.x", "b.io"], 10)).link("z", pipe(&["a.y", "c.io"], 10))
    };
    in_every_order(net, |run| assert_eq!(run.after_run()[2..5], ["110 rx y #0 a.x", "110 rx z #0 a.y", "110 tie a: a.x<b.io a.y<c.io"]));
}

/// `s2` sends over `wire_2` to `r.a`, and `s1` over `wire_1` to `r.b`: the names of links and senders say the opposite of the
/// names of the ports. Both arrive at 110.
fn two_ports(at_s2: u64, at_s1: u64) -> Net {
    let sender = |at: u64, bytes: &str| plan(vec![(at, vec![send("out", bytes)])]);
    Net::new(200)
        .part("s2", &["out"], sender(at_s2, "2"))
        .part("s1", &["out"], sender(at_s1, "1"))
        .part("r", &["a", "b"], quiet())
        .link("wire_2", pipe(&["s2.out", "r.a"], 110 - at_s2))
        .link("wire_1", pipe(&["s1.out", "r.b"], 110 - at_s1))
}

/// Rule 13.4: "if they arrive at different ports: the one sent earlier first, then the name of the receiving port. The name of
/// the cable never decides"; design section 9, `tie`.
#[test]
#[ignore = "W2"]
fn simultaneous_arrivals_at_two_ports() {
    in_every_order(
        || two_ports(100, 100),
        |run| {
            assert_eq!(run.turns("r"), [(110, vec!["a:2".to_string(), "b:1".to_string()])]);
            assert_eq!(only(&run.lines, &["tie"]), ["110 tie r: r.a<s2.out r.b<s1.out"]);
            assert_eq!(only(&run.lines, &["rx"]), ["110 rx wire_1 #0 r.b", "110 rx wire_2 #0 r.a"], "records follow the name of the link");
        },
    );
    in_every_order(
        || two_ports(100, 99),
        |run| {
            assert_eq!(run.turns("r"), [(110, vec!["b:1".to_string(), "a:2".to_string()])], "sent earlier wins over the port");
            assert!(only(&run.lines, &["tie"]).is_empty());
        },
    );
}

/// Rule 8.4 and `TieRecord`: a tie is about arrivals at one part.
#[test]
#[ignore = "W2"]
fn simultaneous_arrivals_at_two_parts_are_no_tie() {
    let net = || {
        Net::new(200)
            .part("a", &["uart"], plan(vec![(100, vec![send("uart", "x")])]))
            .part("b", &["uart"], plan(vec![(100, vec![send("uart", "y")])]))
            .link("w", pipe(&["a.uart", "b.uart"], 10))
    };
    in_every_order(net, |run| {
        assert_eq!((run.turns("a").last().unwrap(), run.turns("b").last().unwrap()), (&(110, vec!["uart:y".to_string()]), &(110, vec!["uart:x".to_string()])));
        assert!(only(&run.lines, &["tie"]).is_empty());
    });
}

/// `Delivery::items`: "a piece with lost bytes gives one item for each group that is left. Empty: all was lost."
/// `RxRecord` stands for what "would have arrived" too. `Advance::arrivals` holds what reached a port.
#[test]
#[ignore = "W2"]
fn a_piece_with_losses_reaches_the_part_in_groups() {
    let net = || {
        let mut link = pipe(&["a.uart", "b.uart"], 10);
        link.loses = BTreeMap::from([(0, vec![0, 2, 3]), (1, vec![0, 1])]);
        Net::new(200).part("a", &["uart"], plan(vec![(100, vec![send("uart", "abcdef")]), (150, vec![send("uart", "gh")])])).part("b", &["uart"], quiet()).link("w", link)
    };
    in_every_order(net, |run| {
        assert_eq!(only(&run.lines, &["rx"]), ["110 rx w #0 b.uart lost [0, 2, 3]", "160 rx w #1 b.uart lost [0, 1]"]);
        assert_eq!(run.turns("b"), [(110, vec!["uart:b".to_string(), "uart:ef".to_string()])], "nothing reached it at 160");
        assert_eq!(only(&run.lines, &["end"]), ["200 end passed w:8=3+5+0"]);
    });
}

// ---- Rule 13.5: the window --------------------------------------------------------------------------------------------------

/// One entry of each kind at the moment `at`. The line is what it must give in the recording.
fn entries(at: u64) -> [(Do, String); 4] {
    [
        (send_at(at, "uart", "x"), format!("{at} tx w #0 a.uart x -> b.uart@{}", at + 5)),
        (out_at(at, "v", 1), format!("{at} part a v=1")),
        (print_at(at, "hello"), format!("{at} part a printed hello")),
        (note_at(at, "seen"), format!("{at} part a noted seen")),
    ]
}

/// The window of part 0 is `ahead` ns long, with an `echo` of `echo` ns. That of every other part is much wider. Call it when the last
/// link stands: `Window::echo` promises "Every connected port stands here".
fn narrow_for_the_first(system: &System, ahead: u64, echo: u64) -> WindowFn {
    let (narrow, wide) = (wide_window(system, ahead, echo), wide_window(system, 100 * ahead, 100 * echo));
    Box::new(move |now, part| if part.0 == 0 { narrow(now, part) } else { wide(now, part) })
}

/// `a` does this at 1000. Its window is `ahead` ns long, with an `echo` of `echo` ns. That of `b` is much wider.
fn in_a_window(ahead: u64, echo: u64, dos: impl Fn() -> Vec<Do>) -> impl Fn() -> Net {
    move || {
        let net = Net::new(5000).part("a", &["uart"], plan(vec![(1000, dos())])).part("b", &["uart"], quiet());
        let mut net = net.link("w", pipe(&["a.uart", "b.uart"], 5));
        net.window = Some(narrow_for_the_first(&net.system, ahead, echo));
        net
    }
}

/// Rule 13.5, the check of the engine; `expected.md` 13d; `Advance::until`: "every `at` of the answer lies before it".
#[test]
#[ignore = "W2"]
fn until_is_the_first_moment_that_a_part_may_not_reach() {
    for kind in 0..4 {
        let entry = |at: u64| move || vec![entries(at).into_iter().nth(kind).unwrap().0];
        in_every_order(in_a_window(100, 50, entry(1099)), |run| {
            passed(run);
            assert!(run.lines.contains(&entries(1099)[kind].1), "{:#?}", run.lines);
        });
        in_every_order(in_a_window(100, 50, entry(1100)), |run| {
            crashed(run, "a", 1000);
            assert_eq!(run.lines.len(), 3, "the run, the life, the end: {:#?}", run.lines);
        });
    }
}

/// Rule 13.5; `expected.md` 13d; `Advance::echo`: after a send at `s` "no later entry may have an `at` of `s + echo` or more".
/// Here `s` is 1020 and `echo` is 30, and `until` is further away. It holds for every kind of entry, because rule 13.5 says that a
/// part "stops [...] after a send at s before s + `echo`", and that the engine checks "that no `at` is later than allowed".
#[test]
#[ignore = "W2"]
fn echo_ends_the_window_after_a_send() {
    for kind in 0..4 {
        let after_a_send = |at: u64| move || vec![send_at(1020, "uart", "s"), entries(at).into_iter().nth(kind).unwrap().0];
        // The second item on the link has the number 1
        let line = |at: u64| entries(at)[kind].1.replace("#0", "#1");
        in_every_order(in_a_window(100, 30, after_a_send(1049)), |run| {
            passed(run);
            assert!(run.lines.contains(&line(1049)), "{:#?}", run.lines);
        });
        in_every_order(in_a_window(100, 30, after_a_send(1050)), |run| {
            crashed(run, "a", 1000);
            assert!(!run.lines.iter().any(|l| l.starts_with("1050 ")), "{:#?}", run.lines);
        });
    }
}

/// `Advance::echo`: "Later means later in time, whatever the order of the list, and it holds for every kind of entry."
/// Each kind has a list of its own. Here the latest entry stands first in it, and an early one behind it.
#[test]
#[ignore = "W2"]
fn echo_does_not_look_at_the_order_of_the_list() {
    for kind in 0..4 {
        let entry = move |at: u64| entries(at).into_iter().nth(kind).unwrap().0;
        let backwards = |at: u64| move || vec![entry(at), entry(1030), send_at(1020, "uart", "early")];
        in_every_order(in_a_window(100, 30, backwards(1049)), |run| {
            passed(run);
            assert!(run.lines.contains(&entries(1049)[kind].1.replace("#0", "#2")), "{:#?}", run.lines);
        });
        in_every_order(in_a_window(100, 30, backwards(1050)), |run| crashed(run, "a", 1000));
    }
}

/// `PartError::at`: "The time of the turn. [...] An error with any other time breaks the contract at the instant of the answer": one
/// before now, one at `until`, and also a later one that the window allows.
#[test]
#[ignore = "W2"]
fn an_error_has_the_time_of_the_turn() {
    for at in [0, 999, 1001, 1050, 1099, 1100, 6000] {
        in_every_order(in_a_window(100, 50, || vec![crash_at(at, "panic")]), |run| {
            assert_eq!(run.after_run(), ["1000 life a crashed broke-contract", "5000 end failed Crashed w:0=0+0+0"], "{at}");
            assert_eq!(run.steps[1].lives.len(), 1);
        });
    }
    in_every_order(in_a_window(100, 50, || vec![crash_at(1000, "panic")]), |run| {
        assert_eq!(run.after_run(), ["1000 life a crashed panic", "5000 end failed Crashed w:0=0+0+0"]);
    });
    // The same in the answer to `start`, whose time is 0
    in_every_order(|| Net::new(20).part("a", &[], plan(vec![(0, vec![crash_at(1, "panic")])])), |run| crashed(run, "a", 0));
}

/// `Advance::until`: "no `at` lies before now, however wide the window is (rule 13.5)".
#[test]
#[ignore = "W2"]
fn nothing_lies_before_now() {
    for kind in 0..4 {
        let entry = |at: u64| move || vec![entries(at).into_iter().nth(kind).unwrap().0];
        in_every_order(in_a_window(100, 50, entry(999)), |run| {
            crashed(run, "a", 1000);
            assert_eq!(run.lines.len(), 3, "the run, the life, the end: {:#?}", run.lines);
        });
        in_every_order(in_a_window(100, 50, entry(1000)), passed);
    }
}

/// Design 2.2, "in this milestone each `at_ns` equals `time_ns`, and the engine checks it", with the window of milestone 1.
#[test]
#[ignore = "W2"]
fn in_the_strict_window_everything_has_the_time_of_the_turn() {
    let strict = |dos: Do| {
        let dos = Arc::new(Mutex::new(Some(dos)));
        let net = Net::new(5000).part("a", &["uart"], plan(vec![(1000, vec![dos.lock().unwrap().take().unwrap()])])).part("b", &["uart"], quiet());
        net.link("w", pipe(&["a.uart", "b.uart"], 5)).sorted().start(Order::ByName, false).unwrap().run_to_the_end(Finish::AtEnd)
    };
    for kind in 0..4 {
        let entry = |at: u64| entries(at).into_iter().nth(kind).unwrap();
        let (now, line) = entry(1000);
        let run = strict(now);
        passed(&run);
        assert!(run.lines.contains(&line), "{:#?}", run.lines);
        crashed(&strict(entry(1001).0), "a", 1000);
        crashed(&strict(entry(999).0), "a", 1000);
    }
}

/// `Start::until`, `Advance::until`, `Advance::echo` and `WindowFn`: the part is told the same window that is checked. And
/// `Start` carries everything that the system says about the part.
#[test]
#[ignore = "W2"]
fn a_part_is_told_who_it_is_and_how_far_it_may_go() {
    let mut net = Net::new(5000).part("a", &["free", "uart"], quiet()).part("b", &["uart"], plan(vec![(40, vec![send("uart", "x")])]));
    net = net.link("w", pipe(&["a.uart", "b.uart"], 5));
    let part = &mut net.system.parts[0];
    part.settings.insert("rate".into(), Value::from(ExactDecimal::parse("0.5").unwrap()));
    let mut spec = MessageSpec::new("uart", "x-lines");
    spec.sends.insert("line".into(), ExactDecimal::parse("2").unwrap());
    part.messages.insert("lines".into(), spec);
    part.start_offset = t(17);
    part.behaviour = Some(BehaviourRef::new("core", "sensor", Code::BuiltIn));
    let part = part.clone();
    net.window = Some(wide_window(&net.system, 100, 30));
    let run = net.sorted().start(Order::ByName, false).unwrap().run_to_the_end(Finish::AtEnd);

    let echo = BTreeMap::from([("uart".to_string(), Count::from(30))]);
    let mut start = Start::new(PartId(0), "a", "sensor", mm_types::Seed::from(1), t(100));
    (start.settings, start.ports, start.messages, start.start_offset, start.echo) = (part.settings, part.ports, part.messages, t(17), echo.clone());
    let told: Vec<&ToPart> = run.heard.iter().filter(|(name, _)| name == "a").map(|(_, message)| message).collect();
    assert_eq!(told[0], &ToPart::Start(start));
    let ToPart::Advance(advance) = told[1] else { panic!("{told:?}") };
    assert_eq!((advance.part, advance.time, advance.until, &advance.echo), (PartId(0), t(45), t(145), &echo));
}

// ---- Rule 14.6: every entry has its own time ---------------------------------------------------------------------------------

/// Rule 14.6; design section 9, row 14.6: "used at that time and not before". The time of a held entry is an instant, and the
/// part gets no turn for it.
#[test]
#[ignore = "W2"]
fn entries_with_a_later_time_wait_for_it() {
    let ahead = || vec![send_at(1080, "uart", "s"), note_at(1070, "n"), print_at(1060, "p"), out_at(1050, "v", 7), out("v", 6)];
    in_every_order(in_a_window(100, 50, ahead), |run| {
        let expected = [
            "1000 part a v=6",
            "1050 part a v=7",
            "1060 part a printed p",
            "1070 part a noted n",
            "1080 tx w #0 a.uart s -> b.uart@1085",
            "1085 rx w #0 b.uart",
            "5000 end passed w:1=1+0+0",
        ];
        assert_eq!(run.after_run(), expected);
        assert_eq!(run.times(), [0, 1000, 1050, 1060, 1070, 1080, 1085, 5000]);
        assert_eq!(run.turns("a"), [(1000, vec![])]);
        let outputs: Vec<u64> = run.steps.iter().filter(|p| !p.outputs.is_empty()).map(|p| p.time.ns()).collect();
        assert_eq!(outputs, [1000, 1050]);
        assert_eq!(run.steps[2].outputs, BTreeMap::from([("a".to_string(), BTreeMap::from([("v".to_string(), Value::from(7))]))]));
    });
}

/// Rule 14.6, and `Link` step 4: "one offer for each item that was sent to it with the time `t`". So a link hears of an item
/// only at its time.
#[test]
#[ignore = "W2"]
fn a_link_gets_an_item_at_its_own_time() {
    let net = in_a_window(100, 50, || vec![send_at(1080, "uart", "s")]);
    let (calls, mut net) = (Shared::default(), net());
    net = net.part("c", &["uart"], quiet()).part("d", &["uart"], plan(vec![(1000, vec![send_at(1000, "uart", "now"), send_at(1007, "uart", "later")])]));
    let mut link = pipe(&["c.uart", "d.uart"], 5);
    link.calls = Arc::clone(&calls);
    let mut net = net.link("x", link).sorted();
    net.window = Some(narrow_for_the_first(&net.system, 100, 50));
    let run = net.start(Order::ByName, false).unwrap().run_to_the_end(Finish::AtEnd);
    passed(&run);
    let offer = |at: u64, bytes: &str| Call::Offer(at, "d.uart".into(), bytes.into());
    let expected = [
        Call::Facts,
        offer(1000, "now"),
        Call::Decide(1000),
        Call::Deliver(1005),
        Call::Decide(1005),
        offer(1007, "later"),
        Call::Decide(1007),
        Call::Deliver(1012),
        Call::Decide(1012),
    ];
    assert_eq!(*calls.lock().unwrap(), expected);
}

// ---- The documentation of `Link`: the six steps. `Pipe` also checks them in every other test. ---------------------------------

/// Runs one link between `a` and `b` in every order and gives what it was asked.
fn calls_of(end: u64, link: impl Fn() -> Pipe, a: impl Fn() -> Behaviour, b: impl Fn() -> Behaviour, expected: &[Call]) {
    let calls: Shared<Vec<Call>> = Shared::default();
    let net = || {
        calls.lock().unwrap().clear();
        let mut link = link();
        link.calls = Arc::clone(&calls);
        Net::new(end).part("a", &["uart"], a()).part("b", &["uart"], b()).link("w", link)
    };
    in_every_order(net, |_| assert_eq!(*calls.lock().unwrap(), expected));
}
fn offered(at: u64, from: &str, bytes: &str) -> Call {
    Call::Offer(at, from.into(), bytes.into())
}
fn wants(moments: &[u64]) -> Pipe {
    let mut link = pipe(&["a.uart", "b.uart"], 10);
    link.wants = moments.iter().map(|at| t(*at)).collect();
    link
}

/// Step 1: "Before the run it reads `facts` once."
#[test]
#[ignore = "W2"]
fn link_step_1_facts_are_read_once() {
    calls_of(50, || wants(&[]), quiet, quiet, &[Call::Facts]);
}

/// Steps 2, 3 and 5: a link that wants a moment gets `deliver` and `decide` for it, once, also if nothing arrives. "A new link
/// may already want a moment, also 0." "Moments after the end of the run never come."
#[test]
#[ignore = "W2"]
fn link_steps_2_and_3_a_moment_that_a_link_wants_comes() {
    let expected = [Call::Facts, Call::Deliver(0), Call::Decide(0), Call::Deliver(7), Call::Decide(7), Call::Deliver(50), Call::Decide(50)];
    calls_of(50, || wants(&[0, 7, 50, 51]), quiet, quiet, &expected);
}

/// Step 3: "No other link does." While parts act and other links work, a link that is not due hears nothing.
#[test]
#[ignore = "W2"]
fn link_step_3_a_link_that_is_not_due_is_left_alone() {
    let calls: Shared<Vec<Call>> = Shared::default();
    let net = || {
        calls.lock().unwrap().clear();
        let mut idle = pipe(&["c.uart", "d.uart"], 10);
        idle.calls = Arc::clone(&calls);
        Net::new(50)
            .part("a", &["uart"], plan(vec![(5, vec![send("uart", "x")]), (9, vec![out("v", 1)])]))
            .part("b", &["uart"], quiet())
            .part("c", &["uart"], plan(vec![(15, vec![out("v", 1)])]))
            .part("d", &["uart"], quiet())
            .link("v", pipe(&["a.uart", "b.uart"], 10))
            .link("w", idle)
    };
    in_every_order(net, |run| {
        assert_eq!(*calls.lock().unwrap(), [Call::Facts]);
        assert_eq!(run.times(), [0, 5, 9, 15, 50]);
    });
}

/// Step 4: one offer for each item, after `deliver`, and "offers from one port always come in the order in which the part
/// sent them". Step 5: `decide` once, after all offers.
#[test]
#[ignore = "W2"]
fn link_steps_4_and_5_offers_come_after_the_arrivals_and_before_the_decision() {
    let sends = || plan(vec![(20, vec![send("uart", "y"), send("uart", "x"), send("uart", "z")]), (30, vec![send("uart", "last")])]);
    let expected = [
        Call::Facts,
        offered(20, "a.uart", "y"),
        offered(20, "a.uart", "x"),
        offered(20, "a.uart", "z"),
        Call::Decide(20),
        Call::Deliver(30),
        offered(30, "a.uart", "last"),
        Call::Decide(30),
        Call::Deliver(40),
        Call::Decide(40),
    ];
    calls_of(50, || wants(&[]), sends, quiet, &expected);
}

/// Step 6, and `LinkError::NotLater`: "the engine ends the run". It is a fault to ask for now, and also for the past.
#[test]
#[ignore = "W2"]
fn link_step_6_a_link_must_want_a_later_moment() {
    for back in [0, 3] {
        let net = || {
            let mut link = pipe(&["a.uart", "b.uart"], 10);
            link.fault = Fault::StandsStill { at: 20, back };
            Net::new(50).part("a", &["uart"], plan(vec![(20, vec![send("uart", "x")])])).part("b", &["uart"], quiet()).link("w", link)
        };
        in_every_order(net, |run| {
            assert_eq!(run.error.as_ref().unwrap().error, RunError::Link { link: "w".into(), error: LinkError::NotLater });
            assert!(only(&run.lines, &["tx"]).is_empty());
            assert_eq!(run.end.as_ref().unwrap().summary.verdict, Verdict::Failed(EndReason::LinkFailed));
        });
    }
}

/// `Engine::step`: "If two links fail in one instant, the error names the one whose name comes first." Here `w1` is fed by the last
/// sender and `w2` by the first, so the order of the offers says the opposite. `Link`: "after an error nothing else is called on
/// this link": the test link finds it.
#[test]
#[ignore = "W2"]
fn of_two_links_that_fail_the_first_by_name_is_named() {
    let faults = [(Fault::Refuses(100, LinkError::TooLate), LinkError::TooLate, "0=0+0+0"), (Fault::StandsStill { at: 100, back: 0 }, LinkError::NotLater, "2=0+0+2")];
    for (fault, error, count) in faults {
        let net = || {
            let sender = || plan(vec![(100, vec![send("uart", "x"), send("uart", "y")])]);
            let broken = |ends: &[&str]| {
                let mut link = pipe(ends, 10);
                link.fault = fault.clone();
                link
            };
            let net = Net::new(200).part("a", &["uart"], sender()).part("b", &["uart"], quiet()).part("m", &["uart"], sender()).part("n", &["uart"], quiet());
            let net = net.part("y", &["uart"], quiet()).part("z", &["uart"], sender());
            net.link("w1", broken(&["z.uart", "y.uart"])).link("w2", broken(&["a.uart", "b.uart"])).link("w3", pipe(&["m.uart", "n.uart"], 10))
        };
        in_every_order(net, |run| {
            assert_eq!(run.error.as_ref().unwrap().error, RunError::Link { link: "w1".into(), error: error.clone() });
            assert_eq!(run.after_run(), [format!("100 end failed LinkFailed w1:{count} w2:{count} w3:2=0+0+2")]);
        });
    }
}

// ---- `NoLinkRecord`: a port without a link -------------------------------------------------------------------------------------

/// `NoLinkRecord`: "before every `tx` of that instant, in the order (full name of the port, sending order). An item without
/// bytes gives no record." `EndRecord::no_link`: "only ports that sent something". `Summary::no_link` is the same. The run
/// goes on, and the verdict does not change.
#[test]
#[ignore = "W2"]
fn what_is_sent_into_an_open_port_is_lost_at_once() {
    let net = || {
        let a = plan(vec![(100, vec![send("out", "o"), send("free", "111"), send("another", "2"), send("free", "33"), send("mute", "")])]);
        Net::new(200)
            .part("b", &["free", "in"], plan(vec![(100, vec![send("free", "b")]), (150, vec![send("free", "bb")])]))
            .part("a", &["another", "free", "mute", "out", "unused"], a)
            .link("w", pipe(&["a.out", "b.in"], 10))
    };
    in_every_order(net, |run| {
        let expected = [
            "100 no_link a.another 2",
            "100 no_link a.free 111",
            "100 no_link a.free 33",
            "100 no_link b.free b",
            "100 tx w #0 a.out o -> b.in@110",
            "110 rx w #0 b.in",
            "150 no_link b.free bb",
            "200 end passed w:1=1+0+0 no_link a.another:1 no_link a.free:5 no_link b.free:3",
        ];
        assert_eq!(run.after_run(), expected);
        let lost = [("a.another", 1), ("a.free", 5), ("b.free", 3)].map(|(name, n)| (port(name), Count::from(n)));
        assert_eq!(run.end.as_ref().unwrap().summary.no_link, BTreeMap::from(lost));
        passed(run);
    });
}

/// `NoLinkRecord`: "in the instant of its `at`".
#[test]
#[ignore = "W2"]
fn an_open_port_loses_an_item_at_its_own_time() {
    let mut net = Net::new(500).part("a", &["free"], plan(vec![(100, vec![send_at(130, "free", "x")])]));
    net.window = Some(wide_window(&net.system, 100, 50));
    let run = net.sorted().start(Order::ByName, false).unwrap().run_to_the_end(Finish::AtEnd);
    assert_eq!(run.after_run(), ["130 no_link a.free x", "500 end passed no_link a.free:1"]);
}

/// `Sending`: "a port that the part does not have breaks the contract."
#[test]
#[ignore = "W2"]
fn a_port_that_does_not_exist_breaks_the_contract() {
    in_every_order(
        || Net::new(20).part("a", &["uart"], plan(vec![(5, vec![send("usb", "x")])])),
        |run| {
            crashed(run, "a", 5);
            assert!(only(&run.lines, &["no_link"]).is_empty());
        },
    );
}

// ---- What a part does and does not do in a turn --------------------------------------------------------------------------------------

/// `Record::Part`: "If it did nothing of this, there is no record." A sent item is none of the three. An empty text is one.
#[test]
#[ignore = "W2"]
fn a_silent_turn_gives_no_part_record() {
    let net = || {
        let a = plan(vec![(100, vec![]), (120, vec![send("uart", "x")]), (140, vec![print_at(140, "")])]);
        Net::new(200).part("a", &["uart"], a).part("b", &["uart"], quiet()).link("w", pipe(&["a.uart", "b.uart"], 10))
    };
    in_every_order(net, |run| {
        assert_eq!(run.times(), [0, 100, 120, 130, 140, 200]);
        assert_eq!(run.after_run(), ["120 tx w #0 a.uart x -> b.uart@130", "130 rx w #0 b.uart", "140 part a printed ", "200 end passed w:1=1+0+0"]);
    });
}

/// `PartSpec::behaviour`: "None: the part has only ports, and is silent in a run. It gets no message at all, also no `start` and no
/// `stop`." The link does its work all the same.
#[test]
#[ignore = "W2"]
fn a_part_without_a_behaviour_gets_no_message() {
    let net = || Net::new(200).part("a", &["uart"], plan(vec![(100, vec![send("uart", "x")])])).silent("b", &["uart"]).silent("c", &[]).link("w", pipe(&["a.uart", "b.uart"], 10));
    in_every_order(net, |run| {
        assert_eq!(run.after_run(), ["100 tx w #0 a.uart x -> b.uart@110", "110 rx w #0 b.uart", "200 end passed w:1=1+0+0"]);
        assert!(run.heard.iter().all(|(name, _)| name == "a"));
        assert_eq!(run.stops(), [("a", StopReason::Finished)]);
    });
}

/// `Done::outputs`: "The same output twice for one moment breaks the contract. If an earlier answer already gave a value for this
/// moment, the newer answer wins."
#[test]
#[ignore = "W2"]
fn one_output_has_one_value_at_a_time() {
    let net = |steps: fn() -> Vec<(u64, Vec<Do>)>| {
        move || {
            let mut net = Net::new(5000).part("a", &[], plan(steps()));
            net.window = Some(wide_window(&net.system, 100, 100));
            net
        }
    };
    // Also with one value, and also for a later moment
    in_every_order(net(|| vec![(1000, vec![out("v", 1), out("v", 1)])]), |run| crashed(run, "a", 1000));
    in_every_order(net(|| vec![(1000, vec![out_at(1050, "v", 1), out("w", 3), out_at(1050, "v", 2)])]), |run| {
        crashed(run, "a", 1000);
        assert!(only(&run.lines, &["part"]).is_empty());
    });
    // A held value and a new one, in the turn of that moment and in one before it. `Summary::dropped`: "A held value that a newer
    // answer replaces is not counted: it was replaced, not lost."
    let none_dropped = |run: &Outcome| {
        let summary = &run.end.as_ref().unwrap().summary;
        assert_eq!((summary.held, summary.dropped), (Count::ZERO, Count::ZERO));
    };
    in_every_order(net(|| vec![(1000, vec![out_at(1050, "v", 1), out_at(1050, "w", 3)]), (1050, vec![out("v", 2)])]), |run| {
        assert_eq!(run.after_run(), ["1050 part a v=2 w=3", "5000 end passed"]);
        none_dropped(run);
        assert_eq!(run.steps[2].outputs["a"]["v"], Value::from(2));
    });
    in_every_order(net(|| vec![(1000, vec![out_at(1050, "v", 1)]), (1020, vec![out_at(1050, "v", 2)])]), |run| {
        assert_eq!(run.after_run(), ["1050 part a v=2", "5000 end passed"]);
        none_dropped(run);
    });
}

/// `Done`: "An answer that breaks the contract is not used at all, also not its good entries. What the engine still held from
/// earlier answers of this part is dropped, and the part is ended from this instant."
#[test]
#[ignore = "W2"]
fn nothing_is_left_of_a_part_that_broke_the_contract() {
    let net = || {
        let all_at = |at: u64| vec![out_at(at, "v", 1), print_at(at, "p"), note_at(at, "n"), send_at(at, "uart", "s"), send_at(at, "free", "f")];
        let mut bad = all_at(1020);
        bad.push(send("no-such-port", "x"));
        let a = plan(vec![(1000, all_at(1050)), (1020, bad), (1060, vec![out("v", 2)])]);
        let mut net = Net::new(5000).part("a", &["free", "uart"], a).part("b", &["uart"], quiet()).link("w", pipe(&["a.uart", "b.uart"], 5));
        net.window = Some(wide_window(&net.system, 100, 100));
        net
    };
    in_every_order(net, |run| {
        assert_eq!(run.after_run(), ["1020 life a crashed broke-contract", "5000 end failed Crashed w:0=0+0+0"]);
        assert_eq!(run.turns("a"), [(1000, vec![]), (1020, vec![])]);
    });
}

/// `ReplyKind`: `refuse` "as the answer to `advance`", and "a `Done::part` that is not the part that was asked", are faults of the
/// part. The run goes on without it.
#[test]
#[ignore = "W2"]
fn a_wrong_answer_is_a_fault_of_the_part() {
    let refuse = || ReplyKind::Refuse(Refuse::new(PartId(0), "why"));
    let of_another = || ReplyKind::Done(Done::new(PartId(1), Next::OnlyOnArrival));
    for what in [refuse(), of_another()] {
        let net = || {
            let a = answers_at(100, plan(vec![(100, vec![])]), what.clone());
            Net::new(200).part("a", &[], a).part("b", &[], plan(vec![(100, vec![out("v", 1)]), (150, vec![out("v", 2)])]))
        };
        in_every_order(net, |run| {
            assert_eq!(run.after_run(), ["100 part b v=1", "100 life a crashed broke-contract", "150 part b v=2", "200 end failed Crashed"]);
        });
    }
    let at_start = || Net::new(200).part("a", &[], answers_at(0, quiet(), of_another())).part("b", &[], quiet());
    in_every_order(at_start, |run| assert_eq!(run.after_run(), ["0 life a crashed broke-contract", "200 end failed Crashed"]));
}

/// `Summary::held`: "How many entries of parts (items, outputs, texts and notes) were still held when the run ended [...] They were
/// not offered and not recorded." At the end itself everything is used.
#[test]
#[ignore = "W2"]
fn what_is_still_held_at_the_end_is_counted() {
    let all_at = |at: u64| entries(at).into_iter().map(|(entry, _)| entry).collect::<Vec<Do>>();
    in_every_order(in_a_window(5000, 5000, || all_at(5001)), |run| {
        assert_eq!(run.after_run(), ["5000 end passed w:0=0+0+0"]);
        assert_eq!(run.end.as_ref().unwrap().summary.held, Count::from(4));
    });
    in_every_order(in_a_window(5000, 5000, || all_at(5000)), |run| {
        assert_eq!(run.after_run(), ["5000 part a v=1 printed hello noted seen", "5000 tx w #0 a.uart x -> b.uart@5005", "5000 end passed w:1=0+0+1"]);
        assert_eq!(run.end.as_ref().unwrap().summary.held, Count::ZERO);
    });
    // The user stops before the time of two entries has come
    let mut run = in_a_window(100, 100, || vec![out_at(1010, "v", 1), out_at(1050, "v", 2), note_at(1060, "n")])().sorted().start(Order::ByName, false).unwrap();
    run.go_to(1010);
    let run = run.finish(Finish::Stopped);
    assert_eq!(run.after_run(), ["1010 part a v=1", "1010 end stopped w:0=0+0+0"]);
    assert_eq!(run.end.unwrap().summary.held, Count::from(2));
}

/// `Sink::flush`: "The engine calls it at the first instant at or after each full simulated second, and at the end." Nobody looks at
/// time 0, and nobody at how often it is called in one instant. "It may call it more often": so other flushes are no fault. "After it,
/// every record written so far is safe, also those of this instant."
#[test]
#[ignore = "W2"]
fn the_recording_is_safe_at_every_full_second() {
    let net = || {
        let at = |tenths: u64| (tenths * S / 10, vec![out("v", 1)]);
        Net::new(6 * S).part("a", &[], plan([4, 9, 13, 16, 20, 21, 45, 46, 50, 55].map(at).into()))
    };
    let mut run = net().start(Order::ByName, false).unwrap();
    run.go_to(0);
    let mut flushed = vec![];
    while run.engine.next_time().is_some_and(|next| next < t(6 * S)) {
        let before = run.tape.0.lock().unwrap().flushes;
        run.step().unwrap();
        let tape = run.tape.0.lock().unwrap();
        if tape.flushes > before && tape.safe == tape.records.len() {
            flushed.push(run.steps.last().unwrap().time.ns() * 10 / S);
        }
    }
    for due in [13, 20, 45, 50] {
        assert!(flushed.contains(&due), "not everything is safe after {due} tenths of a second, only after {flushed:?}");
    }

    // A flush that fails there ends the run as every other does
    let mut run = net().start(Order::ByName, false).unwrap();
    run.go_to(9 * S / 10);
    run.tape.0.lock().unwrap().flush_fails = true;
    let error = run.step().unwrap_err();
    assert_eq!((error.error, error.progress.time), (RunError::Sink(full()), t(13 * S / 10)));
}

/// `Engine::flush`: "Makes the recording safe up to here: at a pause, and after a step by hand."
#[test]
#[ignore = "W2"]
fn a_flush_by_hand_makes_all_records_safe() {
    let net = Net::new(S).part("a", &[], plan(vec![(100, vec![out("v", 1)]), (200, vec![out("v", 2)])]));
    let mut run = net.start(Order::ByName, false).unwrap();
    for (at, records) in [(100, 2), (200, 3)] {
        run.go_to(at);
        run.engine.flush().unwrap();
        let tape = run.tape.0.lock().unwrap();
        assert_eq!((tape.records.len(), tape.safe), (records, records), "at {at}");
    }
    passed(&run.run_to_the_end(Finish::AtEnd));
}

/// `ReplyKind::Stopped`: "Only as the answer to `stop`. As any other answer it is a fault of the part: `broke-contract`."
#[test]
#[ignore = "W2"]
fn stopped_is_an_answer_only_to_stop() {
    for at in [0, 100] {
        let net = || {
            let a = answers_at(at, plan(vec![(100, vec![])]), ReplyKind::Stopped);
            Net::new(200).part("a", &[], a).part("b", &[], plan(vec![(150, vec![out("v", 1)])]))
        };
        in_every_order(net, |run| {
            assert_eq!(run.after_run(), [&format!("{at} life a crashed broke-contract"), "150 part b v=1", "200 end failed Crashed"]);
            assert_eq!(run.stops(), [("b", StopReason::Finished)]);
        });
    }
}

/// `Link`: "The links that have not failed still get all their offers, and `decide` if it is their turn, also when another link has
/// failed before. [...] It names the link whose name comes first among all that failed in this instant, in whatever step."
#[test]
#[ignore = "W2"]
fn a_link_that_failed_keeps_no_other_link_from_its_work() {
    let refuses = || Fault::Refuses(100, LinkError::TooLate);
    let stands_still = || Fault::StandsStill { at: 100, back: 0 };
    let cases = [
        // `w2` fails first, when it gets its offer, and `w1` later, when it decides
        (stands_still(), refuses(), LinkError::NotLater, "w1:1=0+0+1 w2:0=0+0+0"),
        (refuses(), stands_still(), LinkError::TooLate, "w1:0=0+0+0 w2:1=0+0+1"),
        (stands_still(), stands_still(), LinkError::NotLater, "w1:1=0+0+1 w2:1=0+0+1"),
    ];
    for (first, second, error, counts) in cases {
        for order in ORDERS {
            let link = |ends: &[&str], fault: &Fault| {
                let mut link = pipe(ends, 10);
                link.fault = fault.clone();
                link
            };
            let links = [link(&["c.uart", "d.uart"], &first), link(&["a.uart", "b.uart"], &second), link(&["e.uart", "f.uart"], &Fault::None)];
            let calls = links.each_ref().map(|link| Arc::clone(&link.calls));
            let mut net = Net::new(200);
            for name in ["a", "b", "c", "d", "e", "f"] {
                let sends = if ["a", "c", "e"].contains(&name) { vec![send("uart", "x")] } else { vec![] };
                net = net.part(name, &["uart"], plan(vec![(100, sends)]));
            }
            for (name, link) in ["w1", "w2", "w3"].into_iter().zip(links) {
                net = net.link(name, link);
            }
            let run = net.start(order, false).unwrap().run_to_the_end(Finish::AtEnd);
            assert_eq!(run.error.as_ref().unwrap().error, RunError::Link { link: "w1".into(), error: error.clone() }, "{order:?}");
            assert_eq!(run.after_run(), [format!("100 end failed LinkFailed {counts} w3:1=0+0+1")]);
            // Whoever did not refuse its offer decides
            let decided = calls.map(|calls| calls.lock().unwrap().contains(&Call::Decide(100)));
            assert_eq!(decided, [first != refuses(), second != refuses(), true], "{order:?}");
        }
    }
}

/// `Done`: "Every other crash drops it too: a program that died does not write later. That includes held entries for this very
/// instant." `Summary::dropped`: "They come from earlier answers; the entries of an answer that breaks the contract were never held,
/// and are not counted."
#[test]
#[ignore = "W2"]
fn what_a_crashed_part_had_held_is_dropped_and_counted() {
    let held = || vec![out_at(1020, "v", 1), out_at(1050, "v", 2), print_at(1050, "p"), note_at(1050, "n"), send_at(1050, "uart", "s"), send_at(1050, "free", "f")];
    let steps = move |last: Vec<Do>| plan(vec![(1000, held()), (1020, last)]);
    let by_itself = || steps(vec![crash("ValueError", "why")]);
    let by_the_host = || answers_at(1020, steps(vec![]), ReplyKind::Crashed { kind: CrashKind::Ended, text: "why".into() });
    let by_the_contract = || steps(vec![out("w", 3), out_at(1060, "w", 4), send("no-such-port", "x")]);
    let ways: [(&str, &dyn Fn() -> Behaviour); 3] = [("ValueError", &by_itself), ("ended", &by_the_host), ("broke-contract", &by_the_contract)];
    for (kind, a) in ways {
        let net = || {
            // `b` lives, and holds something at the end
            let b = plan(vec![(1000, vec![out_at(1050, "v", 5)]), (4990, vec![out_at(5001, "v", 6)])]);
            let mut net = Net::new(5000).part("a", &["free", "uart"], a()).part("b", &["uart"], b).link("w", pipe(&["a.uart", "b.uart"], 5));
            net.window = Some(wide_window(&net.system, 100, 100));
            net
        };
        in_every_order(net, |run| {
            let life = format!("1020 life a crashed {kind}");
            assert_eq!(run.after_run(), [life.as_str(), "1050 part b v=5", "5000 end failed Crashed w:0=0+0+0"]);
            let summary = &run.end.as_ref().unwrap().summary;
            assert_eq!((summary.dropped, summary.held), (Count::from(6), Count::from(1)));
        });
    }
}

/// `TieRecord`: "neither do arrivals at a part without a behaviour: nobody was handed anything. Their `rx` records are written all
/// the same."
#[test]
#[ignore = "W2"]
fn arrivals_at_a_part_without_a_behaviour_are_no_tie() {
    let net = || {
        let sender = || plan(vec![(100, vec![send("out", "x")])]);
        let net = Net::new(200).part("a", &["out"], sender()).part("b", &["out"], sender()).part("c", &["out"], sender()).silent("r", &["x", "y"]);
        net.link("w1", hub(&["r.x", "a.out", "b.out"], 10)).link("w2", pipe(&["c.out", "r.y"], 10))
    };
    in_every_order(net, |run| {
        assert_eq!(run.after_run()[3..], ["110 rx w1 #0 r.x", "110 rx w1 #1 r.x", "110 rx w2 #0 r.y", "200 end passed w1:2=2+0+0 w2:1=1+0+0"]);
    });
}

/// `Link`, step 4: "The sender's full name is the `PortName`, compared by its written text (rule 8.2). So two items of one part on two
/// ports of this link come in the order of the names of the ports, whatever the order of the list in the part's answer."
#[test]
#[ignore = "W2"]
fn offers_follow_the_written_name_of_the_port() {
    for order in ORDERS {
        // `gps` sent for its port `b` earlier. The port `z` of `gps10` and `a` of `gps2` say the opposite of the parts
        let gps = plan(vec![(100, vec![send_at(150, "b", "b-held")]), (150, vec![send("b", "b-1"), send("a", "a-1"), send("b", "b-2"), send("a", "a-2")])]);
        let sender = |port: &str| plan(vec![(150, vec![send(port, "x")])]);
        let link = hub(&["sink.in", "gps.a", "gps.b", "gps10.z", "gps2.a", "gps_2.a", "rover/gps.a", "rover2.a"], 10);
        let calls = Arc::clone(&link.calls);
        let net = Net::new(200).part("sink", &["in"], quiet()).part("gps", &["a", "b"], gps).part("gps10", &["z"], sender("z"));
        let net = net.part("gps2", &["a"], sender("a")).part("gps_2", &["a"], sender("a")).part("rover/gps", &["a"], sender("a")).part("rover2", &["a"], sender("a"));
        let mut net = net.link("w", link).sorted();
        net.window = Some(wide_window(&net.system, 100, 100));
        net.start(order, false).unwrap().run_to_the_end(Finish::AtEnd);
        let offers: Vec<String> = calls.lock().unwrap().iter().filter_map(|c| if let Call::Offer(150, from, bytes) = c { Some(format!("{from} {bytes}")) } else { None }).collect();
        let expected = ["gps.a a-1", "gps.a a-2", "gps.b b-held", "gps.b b-1", "gps.b b-2", "gps10.z x", "gps2.a x", "gps_2.a x", "rover/gps.a x", "rover2.a x"];
        assert_eq!(offers, expected, "{order:?}");
    }
}

// ---- A part that is gone ---------------------------------------------------------------------------------------------------------

/// Design 4.3: "after a crash the run goes on without the part". `Host`: "a part that has crashed gets no more messages".
/// `PartError`: only the kind goes into the recording, and the text to the caller. Both ways of a crash are the same.
#[test]
#[ignore = "W2"]
fn a_crash_does_not_end_the_run() {
    let by_itself = || plan(vec![(50, vec![crash("ValueError", "File /home/u/x")]), (60, vec![])]);
    let by_the_host = || answers_at(50, plan(vec![(50, vec![]), (60, vec![])]), ReplyKind::Crashed { kind: CrashKind::Ended, text: "File /home/u/x".into() });
    let ways: [(&str, &dyn Fn() -> Behaviour); 2] = [("ValueError", &by_itself), ("ended", &by_the_host)];
    for (kind, b) in ways {
        let net = || Net::new(200).part("a", &["uart"], plan(vec![(100, vec![send("uart", "x")])])).part("b", &["uart"], b()).link("w", pipe(&["a.uart", "b.uart"], 10));
        in_every_order(net, |run| {
            let life = format!("50 life b crashed {kind}");
            assert_eq!(run.after_run(), [life.as_str(), "100 tx w #0 a.uart x -> b.uart@110", "110 rx w #0 b.uart", "200 end failed Crashed w:1=1+0+0"]);
            assert_eq!(run.turns("b"), [(50, vec![])]);
            let lives: Vec<&Life> = run.steps.iter().flat_map(|p| &p.lives).collect();
            let kind = CrashKind::try_from(kind.to_string()).unwrap();
            assert_eq!(lives, [&Life::new(LifeRecord::new(t(50), "b", LifeKind::Crashed(kind)), "File /home/u/x")]);
            assert_eq!(run.stops(), [("a", StopReason::Finished)]);
        });
    }
}

// ---- The table at `Engine::step`: an instant that ends in an error ------------------------------------------------------------------

/// At 110 two items reach `r` in a tie. `r` crashes, `h1` and `h2` do what is asked for, `d` puts something out and
/// sends into its link and into an open port.
fn a_bad_instant(h1: ReplyKind, h2: ReplyKind) -> Net {
    let d = plan(vec![(110, vec![out("v", 1), send("uart", "x"), send("free", "y")])]);
    let mut net = two_ports(100, 100);
    let quiet_until = || plan(vec![(110, vec![])]);
    net = net.part("d", &["free", "uart"], d).part("e", &["uart"], quiet()).link("wire_0", pipe(&["d.uart", "e.uart"], 10));
    net = net.part("h1", &[], answers_at(110, quiet_until(), h1)).part("h2", &[], answers_at(110, quiet_until(), h2));
    net.replace("r", on_arrival(vec![crash("ValueError", "why r")]))
}

/// The row `NoAnswer`: all `rx` and `tie`; the `part` and `life` records of all, "first all `part`, then all `life`, each in the
/// order of the names"; no `no_link` and no `tx`. "What the parts sent in this instant goes to no link and is counted nowhere. All these lives, with their
/// texts, and the changed outputs are in the `Progress`; the error itself names the first part, by name."
#[test]
#[ignore = "W2"]
fn records_of_an_instant_without_an_answer() {
    in_every_order(
        || a_bad_instant(hangs("why h1"), hangs("why h2")),
        |run| {
            let at_110: Vec<String> = run.lines.iter().filter(|l| l.starts_with("110 ")).cloned().collect();
            assert_eq!(only(&at_110, &["rx"]), ["110 rx wire_1 #0 r.b", "110 rx wire_2 #0 r.a"]);
            assert_eq!(only(&at_110, &["tie"]), ["110 tie r: r.a<s2.out r.b<s1.out"]);
            let step_3 = ["110 part d v=1", "110 life h1 no-answer", "110 life h2 no-answer", "110 life r crashed ValueError"];
            let end = "110 end failed NoAnswer wire_0:0=0+0+0 wire_1:1=1+0+0 wire_2:1=1+0+0";
            assert_eq!(at_110[3..], [&step_3[..], &[end]].concat());

            let error = run.error.as_ref().unwrap();
            assert_eq!(error.error, RunError::NoAnswer { part: "h1".into(), text: "why h1".into() });
            let lives: Vec<(&str, &str)> = error.progress.lives.iter().map(|l| (l.record.name.as_str(), l.text.as_str())).collect();
            assert_eq!(lives, [("h1", "why h1"), ("h2", "why h2"), ("r", "why r")]);
            assert_eq!(error.progress.outputs, BTreeMap::from([("d".to_string(), BTreeMap::from([("v".to_string(), Value::from(1))]))]));
            let summary = &run.end.as_ref().unwrap().summary;
            assert_eq!((summary.instants, summary.no_link.len()), (Count::from(2), 0), "0 and 100 were worked through completely");
        },
    );
}

/// The row `Refused`, which can only happen at time 0. If one part refuses and another gives no answer, the first by name
/// decides what the error is.
#[test]
#[ignore = "W2"]
fn records_of_a_refusal() {
    let net = |c: fn() -> Behaviour| {
        move || {
            let at_once = || vec![out("v", 1), send("uart", "x"), send("free", "y")];
            let net = Net::new(50).part("a", &["free", "uart"], plan(vec![(0, at_once())])).part("e", &["uart"], quiet()).link("w", pipe(&["a.uart", "e.uart"], 10));
            net.part("d", &[], refuses("why d")).part("c", &[], c()).part("b", &[], plan(vec![(0, vec![crash("panic", "why b")])]))
        }
    };
    in_every_order(net(|| refuses("why c")), |run| {
        let expected = ["0 part a v=1", "0 life b crashed panic", "0 life c refused", "0 life d refused", "0 end failed Refused w:0=0+0+0"];
        assert_eq!(run.after_run(), expected);
        let error = run.error.as_ref().unwrap();
        assert_eq!(error.error, RunError::Refused { part: "c".into(), reason: "why c".into() });
        assert_eq!(error.progress.lives.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["why b", "why c", "why d"]);
        // To every part that got a `start` and has not crashed or refused
        assert_eq!(run.stops(), [("a", StopReason::Failed), ("e", StopReason::Failed)]);
        assert_eq!(run.end.as_ref().unwrap().summary.instants, Count::ZERO);
    });
    in_every_order(net(|| answers_at(0, quiet(), hangs("why c"))), |run| {
        assert_eq!(run.error.as_ref().unwrap().error, RunError::NoAnswer { part: "c".into(), text: "why c".into() });
        assert_eq!(only(&run.lines, &["end", "life"]), ["0 life b crashed panic", "0 life c no-answer", "0 life d refused", "0 end failed NoAnswer w:0=0+0+0"]);
    });
}

/// The row `Link`: all of steps 2 and 3, and nothing of step 4. "One link that fails leaves no `tx` of that instant, also not of
/// another link", whether that one comes before or after it by name. "What was sent into open ports in that instant is not recorded and
/// not counted: the count in `EndRecord::no_link` is always the sum of the `no_link` records."
#[test]
#[ignore = "W2"]
fn records_of_an_instant_in_which_a_link_fails() {
    let faults = [(Fault::Refuses(100, LinkError::TooLate), LinkError::TooLate), (Fault::StandsStill { at: 100, back: 0 }, LinkError::NotLater)];
    for (fault, error) in faults {
        for order in ORDERS {
            let acts = |bytes: &str| plan(vec![(100, vec![out("v", 1), send("uart", bytes), send("free", "f")])]);
            let mut link = pipe(&["a.uart", "b.uart"], 10);
            link.fault = fault.clone();
            let ports = ["free", "uart"];
            let net = Net::new(200).part("a", &ports, acts("x")).part("b", &ports, quiet()).part("c", &ports, acts("y")).part("d", &ports, quiet());
            let net = net.part("e", &ports, acts("z")).part("f", &ports, plan(vec![(90, vec![send("uart", "early")])]));
            let net = net.link("w1", pipe(&["c.uart", "d.uart"], 10)).link("w2", link).link("w3", pipe(&["e.uart", "f.uart"], 10));
            let run = net.sorted().start(order, false).unwrap().run_to_the_end(Finish::AtEnd);
            // The other links got their offers, in every order of visiting. What `w2` itself refused is not counted
            let w2 = if error == LinkError::NotLater { "1=0+0+1" } else { "0=0+0+0" };
            let end = format!("100 end failed LinkFailed w1:1=0+0+1 w2:{w2} w3:6=5+0+1");
            let expected = ["90 tx w3 #0 f.uart early -> e.uart@100", "100 rx w3 #0 e.uart", "100 part a v=1", "100 part c v=1", "100 part e v=1", &end];
            assert_eq!(run.after_run(), expected);
            assert_eq!(run.error.as_ref().unwrap().error, RunError::Link { link: "w2".into(), error: error.clone() });
            assert!(run.stops().iter().all(|(_, reason)| *reason == StopReason::Failed) && run.stops().len() == 6);
        }
    }
}

/// The row `BadHost`: `rx` and `tie`, and nothing after them. "The host gave a wrong number of replies, or a reply for a
/// part that was not asked." The table at `finish`: no `stop`, no last line, and the sink comes back.
#[test]
#[ignore = "W2"]
fn records_of_an_instant_with_a_bad_host() {
    type Wrong = (&'static str, fn(&mut Vec<Reply>));
    let spoils: [Wrong; 5] = [
        ("one is missing", |replies| drop(replies.pop())),
        ("all are missing", |replies| replies.clear()),
        ("one comes twice", |replies| replies.push(replies[0].clone())),
        ("one is for a part that was not asked", |replies| replies[0].part = PartId(99)),
        ("one comes twice and another one not at all", |replies| {
            assert_eq!(replies.len(), 2);
            replies[0] = replies[1].clone();
        }),
    ];
    for (what, spoil) in spoils {
        for how in [Finish::AtEnd, Finish::Stopped] {
            let net = || {
                let mut net = two_ports(100, 100).part("d", &["free"], plan(vec![(110, vec![out("v", 1), send("free", "x")])]));
                net.spoil = Some(Box::new(move |batch, replies| {
                    let at_110 = batch.iter().any(|m| matches!(m, ToPart::Advance(a) if a.time == t(110)));
                    if at_110 {
                        spoil(replies);
                    }
                }));
                net
            };
            ends_in_every_order(how, net, |run| {
                let error = run.error.as_ref().unwrap();
                assert!(matches!(error.error, RunError::BadHost(_)), "{what}: {error:?}");
                let last: Vec<&str> = run.lines.iter().map(String::as_str).filter(|l| l.starts_with("110 ")).collect();
                assert_eq!(last.len(), 3, "{what}: two `rx` and a `tie`: {last:?}");
                assert_eq!(only(&run.lines, &["part", "life", "no_link", "end"]), Vec::<&str>::new(), "{what}");
                assert!(run.stops().is_empty(), "{what}");
                let Err(NotFinished { error, links, .. }) = &run.end else { panic!("{what}") };
                assert!(matches!(error, RunError::BadHost(_)), "{what}: {error:?}");
                assert_eq!(links.iter().map(|(name, c)| format!("{name}:{}", counters(c))).collect::<Vec<_>>(), ["wire_1:1=1+0+0", "wire_2:1=1+0+0"]);
            });
        }
    }
}

/// The row `Sink`: "those before the one that could not be written", for every record of the instant. The table at `finish`:
/// `failed` in `stop`, no last line, and the sink comes back.
#[test]
#[ignore = "W2"]
fn records_of_an_instant_that_cannot_be_written() {
    // One instant with every kind of record: at 110 there are two `rx`, a `tie`, a `part`, a `life`, a `no_link` and a `tx`
    let net = || {
        let d = plan(vec![(110, vec![out("v", 1), send("uart", "x"), send("free", "y")])]);
        let net = two_ports(100, 100).part("d", &["free", "uart"], d).part("e", &["uart"], quiet()).part("g", &[], plan(vec![(110, vec![crash("panic", "")])]));
        net.link("wire_0", pipe(&["d.uart", "e.uart"], 10)).sorted()
    };
    let whole = net().start(Order::ByName, false).unwrap().run_to_the_end(Finish::AtEnd).records;
    let kinds = lines(&whole);
    assert_eq!(
        only(&kinds, &["part", "life", "no_link", "tx"])[2..],
        ["110 part d v=1", "110 life g crashed panic", "110 no_link d.free y", "110 tx wire_0 #0 d.uart x -> e.uart@120"]
    );
    let (first, last) = (1, whole.len() - 1);
    for k in first..last {
        for how in [Finish::AtEnd, Finish::Stopped] {
            let net = net();
            net.sink.0.lock().unwrap().fails_at = Some(k);
            let run = net.start(Order::ByName, false).unwrap().run_to_the_end(how);
            assert_eq!(run.records, whole[..k], "record {k}");
            assert_eq!(run.error.as_ref().unwrap().error, RunError::Sink(full()));
            assert!(!run.stops().is_empty() && run.stops().iter().all(|(_, reason)| *reason == StopReason::Failed));
            let Err(NotFinished { error, sink, .. }) = &run.end else { panic!("record {k}") };
            assert_eq!((error, sink.lines()), (&RunError::Sink(full()), lines(&whole[..k])));
        }
    }
}

/// `Engine::step`: "Every error but `WrongState` ends the run"; `StepError::progress`: after `WrongState` "it is empty, with the
/// time of the last one". The table at `finish`: an earlier `WrongState` "changes nothing here".
#[test]
#[ignore = "W2"]
fn a_step_after_the_end_changes_nothing() {
    let net = |b: Behaviour| Net::new(50).part("a", &[], plan(vec![(20, vec![out("v", 1)])])).part("b", &[], b).sorted();
    let mut run = net(quiet()).start(Order::ByName, false).unwrap();
    assert_eq!(run.go(), None);
    let before = run.tape.lines();
    let error = *run.engine.step().unwrap_err();
    assert_eq!((error.error, error.progress), (RunError::WrongState, mm_engine::Progress::new(t(50))));
    assert_eq!((run.engine.next_time(), run.tape.lines()), (None, before));
    passed(&run.finish(Finish::AtEnd));

    let mut run = net(answers_at(20, plan(vec![(20, vec![])]), hangs(""))).start(Order::ByName, false).unwrap();
    assert!(run.go().is_some());
    let error = *run.engine.step().unwrap_err();
    assert_eq!((error.error, error.progress), (RunError::WrongState, mm_engine::Progress::new(t(20))));
    assert_eq!(run.finish(Finish::AtEnd).end.unwrap().summary.verdict, Verdict::Failed(EndReason::NoAnswer));
}

// ---- The table at `Engine::finish`, row by row ----------------------------------------------------------------------------------------

/// Two parts that live, one that crashes at 10 and one that gives no answer at 30, if they are wished. The end is at 50.
fn life_and_death(crash_at_10: bool, hang_at_30: bool) -> Net {
    let b = if crash_at_10 { vec![crash("panic", "why")] } else { vec![] };
    let c = plan(vec![(30, vec![])]);
    let c = if hang_at_30 { answers_at(30, c, hangs("why")) } else { c };
    Net::new(50)
        .part("a", &["uart"], plan(vec![(20, vec![])]))
        .part("b", &[], plan(vec![(10, b)]))
        .part("c", &[], c)
        .part("d", &["uart"], quiet())
        .link("w", pipe(&["a.uart", "d.uart"], 1))
}

const HOWS: [Finish; 2] = [Finish::AtEnd, Finish::Stopped];

/// What `finish` must do: the last line, and the reason in `stop` for those who get one.
fn ends_with(run: &Outcome, line: &str, stops: &[&str], reason: StopReason) {
    let Ok(Finished { summary, sink, .. }) = &run.end else { panic!("{:?}", run.end) };
    assert_eq!(run.lines.last().unwrap(), line);
    assert_eq!(only(&run.lines, &["end"]).len(), 1);
    assert_eq!(run.stops(), stops.iter().map(|name| (*name, reason)).collect::<Vec<_>>());
    // `Summary`: "the same as in the last line of the recording"
    let Some(Record::End(end)) = run.records.last() else { panic!() };
    assert_eq!((summary.verdict, summary.time, &summary.links, &summary.no_link), (end.verdict, end.time, &end.links, &end.no_link));
    let tape = sink.0.lock().unwrap();
    assert_eq!((tape.records.len(), tape.safe), (run.records.len(), run.records.len()), "`finish` flushes the sink and gives it back");
}

/// Nothing of a last line: `finish` gives the error and the sink, and the reason in `stop` was `failed`.
fn ends_without_a_line(run: &Outcome, error: &RunError, stops: &[&str]) {
    let Err(end) = &run.end else { panic!("{:?}", run.end) };
    assert_eq!((&end.error, end.sink.lines()), (error, run.lines.clone()));
    assert!(only(&run.lines, &["end"]).is_empty());
    assert_eq!(run.stops(), stops.iter().map(|name| (*name, StopReason::Failed)).collect::<Vec<_>>());
    assert_eq!(end.links.keys().collect::<Vec<_>>(), ["w"]);
}

/// Row 1, `NoAnswer`. It counts before a crash that nobody expected (row 5), and "the time in the last line is that of the last
/// instant, also if an error ended the run in the middle of it". Refusals: `records_of_a_refusal`; links:
/// `records_of_an_instant_in_which_a_link_fails`.
#[test]
#[ignore = "W2"]
fn finish_row_1_after_an_error() {
    for how in HOWS {
        ends_in_every_order(how, || life_and_death(false, true), |run| ends_with(run, "30 end failed NoAnswer w:0=0+0+0", &["a", "b", "d"], StopReason::Failed));
        ends_in_every_order(how, || life_and_death(true, true), |run| ends_with(run, "30 end failed NoAnswer w:0=0+0+0", &["a", "d"], StopReason::Failed));
    }
}

/// Row 1 for the other two errors, with both words of the caller.
#[test]
#[ignore = "W2"]
fn finish_row_1_after_a_refusal_and_a_broken_link() {
    for how in HOWS {
        ends_in_every_order(
            how,
            || life_and_death(false, false).replace("b", refuses("why")),
            |run| ends_with(run, "0 end failed Refused w:0=0+0+0", &["a", "c", "d"], StopReason::Failed),
        );
        let broken = || {
            let mut link = pipe(&["a.uart", "d.uart"], 1);
            link.fault = Fault::StandsStill { at: 0, back: 0 };
            link.wants = [t(0)].into();
            Net::new(50).part("a", &["uart"], quiet()).part("d", &["uart"], quiet()).link("w", link)
        };
        ends_in_every_order(how, broken, |run| ends_with(run, "0 end failed LinkFailed w:0=0+0+0", &["a", "d"], StopReason::Failed));
    }
}

/// Row 2, when `flush` fails: "an error ends the run". When a record fails: `records_of_an_instant_that_cannot_be_written`.
#[test]
#[ignore = "W2"]
fn finish_row_2_the_recording_cannot_be_written() {
    for how in HOWS {
        let mut run = life_and_death(false, false).sorted().start(Order::ByName, false).unwrap();
        run.go_to(10);
        run.tape.0.lock().unwrap().flush_fails = true;
        assert_eq!(run.engine.flush(), Err(RunError::Sink(full())));
        assert_eq!(run.engine.next_time(), None);
        run.tape.0.lock().unwrap().flush_fails = false;
        ends_without_a_line(&run.finish(how), &RunError::Sink(full()), &["a", "b", "c", "d"]);
    }
}

// Row 3, a bad host: `records_of_an_instant_with_a_bad_host`.

/// Row 4: `AtEnd` before the end. It counts before a crash that nobody expected (row 5). Also if the run never began: then
/// nobody got a `start`, so nobody gets a `stop`.
#[test]
#[ignore = "W2"]
fn finish_row_4_at_end_before_the_end() {
    for (crash, stops) in [(false, &["a", "b", "c", "d"][..]), (true, &["a", "c", "d"])] {
        let mut run = life_and_death(crash, false).sorted().start(Order::ByName, false).unwrap();
        run.go_to(20);
        ends_without_a_line(&run.finish(Finish::AtEnd), &RunError::WrongState, stops);
    }
    let run = life_and_death(false, false).sorted().start(Order::ByName, false).unwrap();
    ends_without_a_line(&run.finish(Finish::AtEnd), &RunError::WrongState, &[]);
}

/// Row 5: a crash that nobody expected. "So a crash is never hidden, also not by a user who stops the run after it."
#[test]
#[ignore = "W2"]
fn finish_row_5_a_crash_that_nobody_expected() {
    for how in HOWS {
        ends_in_every_order(how, || life_and_death(true, false), |run| ends_with(run, "50 end failed Crashed w:0=0+0+0", &["a", "c", "d"], StopReason::Finished));
        // Another name is no excuse
        ends_in_every_order(how, || life_and_death(true, false).may_crash("a"), |run| ends_with(run, "50 end failed Crashed w:0=0+0+0", &["a", "c", "d"], StopReason::Finished));
    }
    let mut run = life_and_death(true, false).sorted().start(Order::ByName, false).unwrap();
    run.go_to(20);
    ends_with(&run.finish(Finish::Stopped), "20 end failed Crashed w:0=0+0+0", &["a", "c", "d"], StopReason::Stopped);
}

/// Row 6: the user stops before the end. "It is 0 if the run never began." An expected crash changes nothing.
#[test]
#[ignore = "W2"]
fn finish_row_6_the_user_stops() {
    let mut run = life_and_death(false, false).sorted().start(Order::ByName, false).unwrap();
    run.go_to(20);
    ends_with(&run.finish(Finish::Stopped), "20 end stopped w:0=0+0+0", &["a", "b", "c", "d"], StopReason::Stopped);

    let mut run = life_and_death(true, false).may_crash("b").sorted().start(Order::ByName, false).unwrap();
    run.go_to(20);
    ends_with(&run.finish(Finish::Stopped), "20 end stopped w:0=0+0+0", &["a", "c", "d"], StopReason::Stopped);

    let run = life_and_death(false, false).sorted().start(Order::ByName, false).unwrap();
    ends_with(&run.finish(Finish::Stopped), "0 end stopped w:0=0+0+0", &[], StopReason::Stopped);
}

/// Row 7: "A `Stopped` that comes after the end changes nothing any more." An expected crash passes, and "an expected crash
/// that did not happen changes nothing".
#[test]
#[ignore = "W2"]
fn finish_row_7_passed() {
    for how in HOWS {
        for (crash, stops) in [(false, &["a", "b", "c", "d"][..]), (true, &["a", "c", "d"])] {
            ends_in_every_order(how, || life_and_death(crash, false).may_crash("b"), |run| ends_with(run, "50 end passed w:0=0+0+0", stops, StopReason::Finished));
        }
        ends_in_every_order(how, || life_and_death(false, false), |run| ends_with(run, "50 end passed w:0=0+0+0", &["a", "b", "c", "d"], StopReason::Finished));
    }
}

/// "A refusal and a missing answer cannot be expected."
#[test]
#[ignore = "W2"]
fn only_a_crash_can_be_expected() {
    in_every_order(|| life_and_death(false, true).may_crash("c"), |run| assert_eq!(run.end.as_ref().unwrap().summary.verdict, Verdict::Failed(EndReason::NoAnswer)));
    in_every_order(
        || life_and_death(false, false).replace("b", refuses("why")).may_crash("b"),
        |run| assert_eq!(run.end.as_ref().unwrap().summary.verdict, Verdict::Failed(EndReason::Refused)),
    );
}

/// "What comes back changes neither the recording nor the verdict."
#[test]
#[ignore = "W2"]
fn answers_to_stop_change_nothing() {
    for what in [ReplyKind::Crashed { kind: CrashKind::Panic, text: "why".into() }, hangs("why")] {
        let falls_at_stop = move |message: &ToPart| match message {
            ToPart::Stop(_) => what.clone(),
            _ => ReplyKind::of(Done::new(message.part(), Next::OnlyOnArrival)),
        };
        let run = life_and_death(false, false).replace("a", Box::new(falls_at_stop)).sorted().start(Order::ByName, false).unwrap().run_to_the_end(Finish::AtEnd);
        ends_with(&run, "50 end passed w:0=0+0+0", &["a", "b", "c", "d"], StopReason::Finished);
        assert!(only(&run.lines, &["life"]).is_empty());
    }
}

/// "If the last line cannot be written or flushed, the answer is `NotFinished` with `RunError::Sink`."
#[test]
#[ignore = "W2"]
fn a_last_line_that_cannot_be_written() {
    for flush in [false, true] {
        let mut run = life_and_death(false, false).sorted().start(Order::ByName, false).unwrap();
        assert_eq!(run.go(), None);
        {
            let mut tape = run.tape.0.lock().unwrap();
            // Records that were written so far are the number of the next one, if none has failed
            (tape.flush_fails, tape.fails_at) = (flush, if flush { None } else { Some(tape.records.len()) });
        }
        let Err(end) = run.finish(Finish::AtEnd).end else { panic!("flush: {flush}") };
        assert_eq!(end.error, RunError::Sink(full()));
    }
}

// ---- `CannotRun`: a system that does not hold together ----------------------------------------------------------------------------------

/// The system is refused, and "nothing is written, also not the first line".
fn refused(net: Net) -> CannotRun {
    let tape = net.sink.clone();
    let why = net.start(Order::ByName, false).err().expect("this must be refused");
    assert!(tape.lines().is_empty());
    why
}

/// It does not hold together. The sentence must hold this word.
fn bad_system(net: Net, word: &str) {
    match refused(net) {
        CannotRun::BadSystem(why) => assert!(why.contains(word), "{why}"),
        other => panic!("{word}: {other:?}"),
    }
}

fn two_joined_parts() -> Net {
    Net::new(10).part("a", &["free", "uart"], quiet()).part("b", &["uart"], quiet()).link("w", pipe(&["a.uart", "b.uart"], 1))
}

/// `PortSpec::connected`: "The engine refuses a system in which the two differ." `CannotRun::BadSystem`: "the text names the port".
/// This one runs already: `Engine::new` checks it before anything else.
#[test]
fn marks_and_ends_must_agree() {
    let mark = |part: usize, port: &str, connected: bool| {
        let mut net = two_joined_parts();
        net.system.parts[part].ports.get_mut(port).unwrap().connected = connected;
        net
    };
    bad_system(mark(0, "free", true), "a.free");
    bad_system(mark(0, "uart", false), "a.uart");
    bad_system(mark(1, "uart", false), "b.uart");
    let mut gone = two_joined_parts();
    gone.system.parts[1].ports.clear();
    bad_system(gone, "b.uart");
}

/// `CannotRun::BadSystem`: "parts or links not in the order of their names, another number of links, a name in `expect_crash` that
/// is no part". The order is that of rule 8: `esc10` before `esc2`.
#[test]
#[ignore = "W2"]
fn a_system_must_hold_together() {
    let natural = || Net::new(10).part("esc2", &[], quiet()).part("esc10", &[], quiet());
    bad_system(natural(), "");
    assert!(natural().sorted().start(Order::ByName, false).is_ok());

    let links = |first: &str, second: &str| {
        let net = Net::new(10).part("a", &["x", "y"], quiet()).part("b", &["x", "y"], quiet());
        net.link(first, pipe(&["a.x", "b.x"], 1)).link(second, pipe(&["a.y", "b.y"], 1))
    };
    bad_system(links("w2", "w10"), "");
    assert!(links("w10", "w2").start(Order::ByName, false).is_ok());

    for keep in [0, 2] {
        bad_system(two_joined_parts().with_so_many_links(keep), "");
    }
    bad_system(two_joined_parts().may_crash("nobody"), "nobody");
}

/// `CannotRun::TooLong` and `System::end`: "at most `LONGEST_RUN`".
#[test]
#[ignore = "W2"]
fn a_run_can_last_104_days() {
    let longest = LONGEST_RUN.ns();
    assert_eq!(refused(Net::new(longest + 1).part("a", &[], quiet())), CannotRun::TooLong);
    let run = Net::new(longest).part("a", &[], plan(vec![(longest, vec![out("v", 1)])])).start(Order::ByName, false).unwrap().run_to_the_end(Finish::AtEnd);
    assert_eq!(run.after_run(), ["8985600000000000 part a v=1", "8985600000000000 end passed"]);
}

/// `RunRecord`: "the first line" holds the system. `CannotRun::Sink`: "the first line of the recording cannot be written".
#[test]
#[ignore = "W2"]
fn the_first_line_is_the_system() {
    let net = two_joined_parts();
    let system = net.system.clone();
    let run = net.start(Order::ByName, false).unwrap().run_to_the_end(Finish::AtEnd);
    assert_eq!(run.records[0], Record::Run(RunRecord::new(system)));
    assert_eq!(only(&run.lines, &["run"]).len(), 1);

    let net = two_joined_parts();
    net.sink.0.lock().unwrap().fails_at = Some(0);
    assert_eq!(net.start(Order::ByName, false).err(), Some(CannotRun::Sink(full())));
}

// ---- The test links themselves. These run without the engine. ------------------------------------------------------------------------------

/// Offers two items in this order at 100 and gives what arrives at 110, with the numbers and what is lost.
fn by_hand(mut link: Pipe, offers: [(&str, &str); 2]) -> Vec<String> {
    for (from, bytes) in offers {
        link.offer(t(100), &port(from), &Offer::bytes(bytes.as_bytes())).unwrap();
    }
    let (mut sent, mut arrived) = (vec![], vec![]);
    link.decide(t(100), &mut sent);
    assert_eq!((sent.len(), link.next(), counters(&link.counters())), (2, Some(t(110)), "2=0+0+2".into()));
    link.deliver(t(110), &mut arrived);
    arrived.iter().map(|d| format!("{} #{} lost {:?}", d.from, d.n, d.lost)).collect()
}

/// The careful test link gives the same for both orders of offers, and the careless one does not. So a test with it can see an
/// order of offers.
#[test]
fn only_the_careless_test_link_hangs_on_the_order_of_offers() {
    let (ab, ba) = ([("a.out", "A"), ("b.out", "B")], [("b.out", "B"), ("a.out", "A")]);
    let link = || hub(&["c.in", "a.out", "b.out"], 10);
    assert_eq!(by_hand(link(), ab), ["a.out #0 lost []", "b.out #1 lost []"]);
    assert_eq!(by_hand(link(), ba), by_hand(link(), ab));
    let careless = || {
        let mut link = link();
        link.careless = true;
        link
    };
    assert_eq!(by_hand(careless(), ab), ["a.out #0 lost []", "b.out #1 lost [0]"]);
    assert_eq!(by_hand(careless(), ba), ["b.out #0 lost []", "a.out #1 lost [0]"]);
    let mut backwards = link();
    (backwards.closes_backwards, backwards.hands_over_backwards) = (true, true);
    assert_eq!(by_hand(backwards, ab), ["a.out #1 lost []", "b.out #0 lost []"]);
}

/// A test link stops the test when it is not called by the six steps of `Link`.
#[test]
fn a_test_link_finds_wrong_calls() {
    fn offer(link: &mut Pipe, at: u64) {
        link.offer(t(at), &port("a.uart"), &Offer::bytes(*b"x")).unwrap();
    }
    type Wrong = (&'static str, &'static str, fn(&mut Pipe));
    // An offer that the link refuses, or a moment that it cannot get past; then one more offer
    fn once_more(link: &mut Pipe, at: Time, from: &str) {
        link.wants.clear();
        let refused = link.offer(at, &port(from), &Offer::bytes(*b"x"));
        assert!(refused.is_err(), "{refused:?}");
        let _ = link.offer(at, &port("a.uart"), &Offer::bytes(*b"x"));
    }
    let wrong: [Wrong; 11] = [
        ("deliver, not due", "step 3", |link| link.deliver(t(5), &mut vec![])),
        ("decide, not due", "step 5", |link| link.decide(t(5), &mut vec![])),
        ("decide before deliver", "step 5", |link| link.decide(t(7), &mut vec![])),
        ("an offer before deliver", "step 3", |link| offer(link, 7)),
        ("a moment missed", "step 3", |link| offer(link, 8)),
        ("decide missing", "step 5", |link| {
            link.deliver(t(7), &mut vec![]);
            link.deliver(t(9), &mut vec![]);
        }),
        ("an offer after decide", "step 5", |link| {
            offer(link, 5);
            link.decide(t(5), &mut vec![]);
            offer(link, 5);
        }),
        ("an offer after `NotMyPort`", "after an error", |link| once_more(link, t(5), "c.uart")),
        ("an offer after `TooLate`", "after an error", |link| once_more(link, Time::MAX, "a.uart")),
        ("an offer after an error on purpose", "after an error", |link| {
            link.fault = Fault::Refuses(5, LinkError::TooLate);
            once_more(link, t(5), "a.uart");
        }),
        ("an offer after `NotLater`", "after an error", |link| {
            link.fault = Fault::StandsStill { at: 5, back: 0 };
            offer(link, 5);
            link.decide(t(5), &mut vec![]);
            offer(link, 6);
        }),
    ];
    for (what, step, call) in wrong {
        let panic = std::panic::catch_unwind(move || call(&mut wants(&[7, 9]))).unwrap_err();
        let text = panic.downcast_ref::<String>().cloned().or_else(|| panic.downcast_ref::<&str>().map(ToString::to_string)).unwrap();
        assert!(text.contains(step), "{what}: {text}");
    }
}
