//! Rule tests of the engine for everything that changes during a run: events, power, what links say by themselves, a person or a script that acts,
//! looking, and the verdict with tests. From the documentation of `Engine`, `Link`, `Does`, `EventSource`, `Start`, `Host` and the records.
//!
//! The wires of these tests have 40 ns of delay, if nothing else stands there. A line `80 b in:x in:says-down` is what part `b` was told at 80.

mod m3_kit;
use m3_kit as kit;

use kit::*;
use mm_contract::*;
use mm_engine::*;
use mm_types::{Count, Time};
use std::collections::{BTreeMap, BTreeSet};

/// `a.out` sends to `b.in`.
fn pair(end: u64, a: Body) -> Net {
    Net::new(end).part("a", &["out"], a).part("b", &["in"], quiet()).wire("w", wire(&["a.out", "b.in"], 40))
}
fn crash_at(at_: u64) -> Body {
    at(vec![(at_, vec![Act::Crash])])
}

// ---- step 1 ---------------------------------------------------------------------------------------------------------------------------------

/// Step 1 comes before step 2: a cut in the instant of an arrival loses it. The records by step and kind; what the link says comes one delay later.
/// An engine that delivers first gives `40 rx`.
fn an_event_comes_before_an_arrival(make: Make) {
    let said = pair(1000, at(vec![(0, vec![send("out", "x")]), (100, vec![send("out", "y")])])).events(vec![(40, cut("w"))]).run(make);
    let expected = [
        "run",
        "0 tx w #0 a.out x",
        "40 asked #0 w cut",
        "40 event #0 w cut",
        "40 drop w #0 a.out Cut",
        "80 report w a.out down",
        "80 report w b.in down",
        "100 drop w #1 a.out Cut",
        "1000 end Passed w=0/2/0",
    ];
    assert_eq!(said.lines, expected);
    assert_eq!(said.told("b"), ["0 b start life=0", "80 b in:says-down", "stop b Finished"]);
}

/// "It writes all of `asked` in the given order, then applies the events of `out` in the given order. The engine takes it as given and never sorts."
fn the_source_gives_the_order(make: Make) {
    let wires = Net::new(100).part("a", &["p", "q"], quiet()).part("b", &["p", "q"], quiet());
    let wires = wires.wire("w1", wire(&["a.p", "b.p"], 40)).wire("w2", wire(&["a.q", "b.q"], 40));
    let said = wires.events(vec![(50, set("w2", "k", 1)), (50, note("hello")), (50, set("w1", "k", 2)), (50, set("w1", "j", 3))]).run(make);
    let words = ["#0 w2 k=1", "#1 note hello", "#2 w1 k=2", "#3 w1 j=3"];
    let expected: Vec<_> = ["asked", "event"].iter().flat_map(|kind| words.map(|word| format!("50 {kind} {word}"))).collect();
    assert_eq!(said.at(50), expected);
    assert_eq!(said.calls[0][..4], ["k=2 50", "drops 50", "j=3 50", "drops 50"]);
}

/// `Link`, points 2 to 5: the ports of a part in the order of their names, first all of power off and then all of power on, `drops` after each. A
/// link that was changed is due, though nothing arrives. What a link is called at other moments is not looked at: a link may be asked for nothing.
fn what_a_link_is_called(make: Make) {
    let net = Net::new(100).part("a", &["q", "p", "r"], quiet()).part("b", &["in", "r"], quiet());
    let net = net.wire("w1", wire(&["b.in", "a.q", "a.p"], 40)).wire("w2", wire(&["a.r", "b.r"], 40));
    let said = net.events(vec![(50, restart("a")), (70, set("w1", "k", 1))]).run(make);
    let changes = ["a.p off 50", "drops 50", "a.q off 50", "drops 50", "a.p on 50", "drops 50", "a.q on 50", "drops 50"];
    let due = |at: u64| ["deliver", "report", "drops", "decide", "drops"].map(|call| format!("{call} {at}"));
    let expected: Vec<_> = changes.map(String::from).into_iter().chain(due(50)).chain(["k=1 70".into(), "drops 70".into()]).chain(due(70)).collect();
    let at = |calls: &[String], moments: &[&str]| calls.iter().filter(|call| moments.iter().any(|at| call.ends_with(at))).cloned().collect::<Vec<_>>();
    assert_eq!(at(&said.calls[0], &[" 50", " 70"]), expected);
    assert_eq!(at(&said.calls[1], &[" 50"]), ["a.r off 50".into(), "drops 50".into(), "a.r on 50".into(), "drops 50".to_string()].into_iter().chain(due(50)).collect::<Vec<_>>());
}

/// An event at 0 comes before every `start`, and stands in it: "a part gets no `advance` at 0". One at the very end takes effect. One after it
/// never comes.
fn at_the_beginning_and_at_the_end(make: Make) {
    let events = vec![(0, setting("a", "gain", 3)), (0, cut("w")), (1000, setting("a", "gain", 4)), (1001, note("late"))];
    let said = pair(1000, at(vec![(0, vec![send("out", "x")])])).events(events).run(make);
    assert_eq!(said.told("a"), ["0 a start life=0 [gain=3]", "40 a out:says-down", "1000 a [gain=4]", "stop a Finished"]);
    assert_eq!(said.at(0), ["0 asked #0 a gain=3", "0 asked #1 w cut", "0 event #0 a gain=3", "0 event #1 w cut", "0 drop w #0 a.out Cut"]);
    assert_eq!(said.at(1000), ["1000 asked #2 a gain=4", "1000 event #2 a gain=4", "1000 end Passed w=0/1/0"]);
    assert_eq!(said.only(&["asked"]).len(), 3);
}

/// All changes of one instant in the order of the events, in one message with the arrivals.
fn changes_and_arrivals_in_one_turn(make: Make) {
    let events = vec![(40, setting("b", "limit", 5)), (40, port_value("b.in", "rate", 9)), (40, setting("b", "gain", 2)), (60, fault("b", "wobble", 7))];
    let said = pair(100, at(vec![(0, vec![send("out", "x")])])).events(events).run(make);
    assert_eq!(said.told("b"), ["0 b start life=0", "40 b [limit=5 in-rate=9 gain=2] in:x", "60 b [fault-wobble=7]", "stop b Finished"]);
    assert_eq!(said.calls[0].iter().filter(|call| call.starts_with("b.in")).collect::<Vec<_>>(), ["b.in.rate=9 40"]);
}

// ---- step 2: what links say by themselves -----------------------------------------------------------------------------------------------------

/// Reports come to a part after all deliveries, in the order of its ports, whatever the order in which the link gives them. They are recorded also
/// for a part that has crashed, which is told nothing, and no counter counts them.
fn reports_come_after_deliveries(make: Make) {
    let net = Net::new(200).part("a", &["o"], at(vec![(40, vec![send("o", "x")])])).part("b", &["p", "q"], quiet()).part("c", &["in"], crash_at(10));
    let mut net = net.wire("w", wire(&["a.o", "b.p", "b.q", "c.in"], 40)).events(vec![(40, restore("w"))]);
    net.system.expect_crash.insert("c".into());
    let said = net.run(make);
    let rx = ["80 rx w #0 b.p", "80 rx w #0 b.q", "80 rx w #0 c.in"];
    let reports = ["80 report w a.o up", "80 report w b.p up", "80 report w b.q up", "80 report w c.in up", "80 tie b"];
    assert_eq!(said.at(80), [&rx[..], &reports[..]].concat());
    assert_eq!(
        (said.told("b"), said.told("c")),
        (vec!["0 b start life=0".into(), "80 b p:x q:x p:says-up q:says-up".into(), "stop b Finished".to_string()], vec!["0 c start life=0".into(), "10 c".to_string()])
    );
    assert_eq!(said.end(), "200 end Passed w=3/0/0");
}

// ---- power ----------------------------------------------------------------------------------------------------------------------------------

/// Off at 25, on at 47, a beat every 10. Nothing is called between, the wake at 30 is forgotten, the host is told nothing at 25, and the new life
/// begins with beat 0 at 47. What had left before arrives. The part that is on at the end gets its `stop`.
fn power_off_and_on(make: Make) {
    let net = Net::new(70).part("a", &["out"], rhythm(10, Some("out"))).part("b", &["in"], quiet()).wire("w", wire(&["a.out", "b.in"], 7));
    let (said, power) = net.events(vec![(25, off("a")), (47, on("a"))]).run_with(make, |going| {
        [24, 25, 46, 47].map(|at| {
            going.to(at);
            going.runs.powered()["a"]
        })
    });
    assert_eq!(power, [true, false, false, true]);
    assert_eq!(said.told("a"), ["0 a start life=0", "10 a", "20 a", "47 a start life=1", "57 a", "67 a", "stop a Finished"]);
    let beats = ["0 part a beat=0", "10 part a beat=1", "20 part a beat=2", "47 part a beat=0", "57 part a beat=1", "67 part a beat=2"];
    assert_eq!(said.only(&["part"]), beats);
    assert_eq!(said.told("b")[1..6], ["7 b in:0", "17 b in:1", "27 b in:2", "54 b in:0", "64 b in:1"]);
    assert_eq!(said.end(), "70 end Passed w=5/0/1");
}

/// "A part without power gets no `stop`."
fn no_stop_without_power(make: Make) {
    let said = pair(70, rhythm(10, None)).events(vec![(25, off("a"))]).run(make);
    assert_eq!(said.told("a"), ["0 a start life=0", "10 a", "20 a"]);
    assert_eq!(said.told("b").last().unwrap(), "stop b Finished");
}

/// "Entries of a part that lost its power are dropped": what it had said for a later moment is never sent. Without the loss it is, at 30.
/// `Summary::dropped` says how many there were, whoever caused it: here the item and the value.
fn what_was_held_goes_with_the_power(make: Make) {
    let net = || pair(100, at(vec![(10, vec![Act::Put("n", 1), Act::SendAt(30, "out", Offer::bytes(*b"x")), Act::PutAt(35, "n", 2)])])).ahead(50);
    let after = |events| {
        let said = net().events(events).run(make);
        (said.only(&["part", "tx"]).join(", "), said.end.unwrap().dropped.get())
    };
    assert_eq!(after(vec![]), ("10 part a n=1, 30 tx w #0 a.out x, 35 part a n=2".into(), 0));
    assert_eq!(after(vec![(20, off("a"))]), ("10 part a n=1".into(), 2));
    assert_eq!(after(vec![(20, restart("a"))]), ("10 part a n=1".into(), 2));
    // Only what was still held: the item had left at 30
    assert_eq!(after(vec![(32, off("a"))]), ("10 part a n=1, 30 tx w #0 a.out x".into(), 1));
}

/// `Restart`: one new `start` and no other turn in that instant, also for a part that has crashed and for one without power. What arrives in it is
/// lost. A crash before it still makes the run fail.
fn a_restart(make: Make) {
    let net = Net::new(45).part("a", &["in"], rhythm(10, None)).part("c", &[], crash_at(10)).part("d", &[], rhythm(100, None));
    let net = net.part("s", &["out"], at(vec![(13, vec![send("out", "x")])])).wire("w", wire(&["a.in", "s.out"], 7));
    let said = net.events(vec![(5, off("d")), (15, restart("c")), (20, restart("a")), (22, restart("d"))]).run(make);
    assert_eq!(said.told("a"), ["0 a start life=0", "10 a", "20 a start life=1", "30 a", "40 a", "stop a Finished"]);
    assert_eq!(said.told("c"), ["0 c start life=0", "10 c", "15 c start life=1", "stop c Finished"]);
    assert_eq!(said.told("d"), ["0 d start life=0", "22 d start life=1", "stop d Finished"]);
    assert_eq!(said.at(20), ["20 asked #2 a restart", "20 event #2 a restart", "20 rx w #0 a.in lost", "20 part a beat=0"]);
    assert_eq!(said.end(), "45 end Failed(Crashed) w=0/1/0");
}

/// "`Power` on for a part that has power changes nothing, and neither does `Power` off for one that has none", also for a part that has crashed. The
/// links hear nothing of it. The event is recorded all the same.
fn power_twice(make: Make) {
    let net = Net::new(60).part("a", &["out"], rhythm(10, None)).part("b", &["in"], quiet()).part("c", &["x"], crash_at(2)).part("d", &["x"], quiet());
    let mut net = net.wire("v", wire(&["c.x", "d.x"], 40)).wire("w", wire(&["a.out", "b.in"], 40));
    net.system.expect_crash.insert("c".into());
    let said = net.events(vec![(5, on("a")), (15, off("a")), (17, off("a")), (19, on("c"))]).run(make);
    assert_eq!(said.told("a"), ["0 a start life=0", "10 a"]);
    assert_eq!(said.told("c"), ["0 c start life=0", "2 c"]);
    let changes = |calls: &[String]| calls.iter().filter(|call| call.contains(" o")).cloned().collect::<Vec<_>>();
    assert_eq!((changes(&said.calls[0]), changes(&said.calls[1])), (vec![], vec!["a.out off 15".to_string()]));
    assert_eq!((said.only(&["asked"]).len(), said.only(&["event"]).len()), (4, 4));
}

/// `Start::changes`: "everything that is different now from the beginning of the run, each thing once, in the order in which it was last changed".
/// `limit` was 1 at the beginning and is 1 again, and the plug is inside again: both are missing. `gain` changed while the part was off.
fn what_a_new_life_is_told(make: Make) {
    let changes = [
        setting("a", "gain", 2),
        setting("a", "limit", 7),
        setting("a", "gain", 3),
        unplug("a.out"),
        plug_in("a.out"),
        setting("a", "limit", 1),
        fault("a", "wobble", 5),
        port_value("a.out", "rate", 9),
    ];
    let mut events: Vec<_> = (5..).zip(changes).collect();
    events.extend([(14, off("a")), (15, setting("a", "gain", 4)), (20, on("a")), (30, unplug("a.out")), (35, restart("a"))]);
    let told = pair(50, quiet()).events(events).run(make).told("a");
    let alive = ["5 a [gain=2]", "6 a [limit=7]", "7 a [gain=3]", "8 a [out-out]", "9 a [out-in]", "10 a [limit=1]", "11 a [fault-wobble=5]", "12 a [out-rate=9]"];
    assert_eq!(told[1..9], alive);
    assert_eq!(told[9..12], ["20 a start life=1 [fault-wobble=5 out-rate=9 gain=4]", "30 a [out-out]", "35 a start life=2 [fault-wobble=5 out-rate=9 gain=4 out-out]"]);
}

/// What the end of `for` set back is as at the beginning, and a new life is told nothing of it: a fault (`wobble`, back at 15), a setting that the
/// project does not write (`extra`, back at 10) and a value of a port (`rate`, back at 40, so the life of 20 is told it and that of 45 is not).
/// `odd` is not in [`Present`]: an event set it, so it always counts as changed.
fn a_new_life_after_the_end_of_for(make: Make) {
    let events = vec![(5, fault("a", "wobble", 5)), (6, port_value("a.out", "rate", 9)), (7, fault("a", "odd", 1)), (8, setting("a", "extra", 7))];
    let net = pair(60, quiet()).events([events, vec![(20, restart("a")), (45, restart("a"))]].concat()).lasting(&[(5, 10), (6, 34), (8, 2)]);
    let said = net.run(make);
    let lives = ["20 a start life=1 [out-rate=9 fault-odd=1]", "40 a [out-rate=1]", "45 a start life=2 [fault-odd=1]", "stop a Finished"];
    assert_eq!(said.told("a")[5..], [&["10 a [extra=1]", "15 a [fault-wobble=0]"][..], &lives[..]].concat());
    assert_eq!(said.only(&["event"])[4..7], ["10 event #3 a extra=1 again", "15 event #0 a fault-wobble=0 again", "20 event #4 a restart"]);
}

/// A link that refuses in `change` what its `can_change` accepted. It is a fault in MechMesh and ends the run at once: no part is blamed, the byte
/// that was on its way stays on its way, and nobody can act any more. Also then the engine says so by itself and does not ask the source.
fn a_link_that_refuses_too_late(make: Make) {
    let net = pair(100, at(vec![(0, vec![send("out", "x")])])).events(vec![(20, set("w", "late", 1))]);
    let (said, error) = net.finish(
        make,
        |going| {
            let error = going.until_it_fails();
            assert_eq!(going.runs.next_time(), None);
            assert!(going.act(None, By::Hand, note("late")).is_err_and(|why| why.contains("the run is over then")));
            format!("{error:?}")
        },
        Finish::Stopped,
        &[],
    );
    let refused = LinkError::ChangeRefused(ChangeError::new("this wire has no late"));
    assert_eq!(error, format!("{:?}", RunError::Link { link: "w".into(), error: refused }));
    assert_eq!(said.end(), "20 end Failed(LinkFailed) w=0/0/1");
    assert_eq!((said.only(&["asked"]), said.only(&["life"])), (vec!["20 asked #0 w late=1"], vec![]));
    assert_eq!((said.told("b").last().unwrap().as_str(), said.added.len()), ("stop b Failed", 0));
}

/// `PartSpec::powered` false: its links are told before the events of 0, without a record. It gets no `start` at 0, and its first one, later, is
/// life 0: "0 at the first start, then one more with each".
fn without_power_at_the_beginning(make: Make) {
    let mut net = pair(30, rhythm(10, None));
    net.system.parts[0].powered = false;
    let (said, power) = net.events(vec![(0, set("w", "k", 1)), (5, on("a")), (12, restart("a"))]).run_with(make, |going| {
        going.to(0);
        going.runs.powered()
    });
    assert_eq!(power, BTreeMap::from([("a".into(), false), ("b".into(), true)]));
    assert_eq!(said.calls[0][..4], ["a.out off 0", "drops 0", "k=1 0", "drops 0"]);
    assert_eq!(said.told("a"), ["5 a start life=0", "12 a start life=1", "22 a", "stop a Finished"]);
    assert_eq!(said.at(0), ["0 asked #0 w k=1", "0 event #0 w k=1"]);
}

// ---- a part at fault --------------------------------------------------------------------------------------------------------------------------

/// `Link::offer`, a sending that the link cannot carry: the outputs of that turn and what was sent before it stand, later sendings and the wake are
/// thrown away, the part gets no further turn, the others go on, and the run is judged as failed. Its `life` stands before the `tx`.
fn a_part_sends_a_wrong_item(make: Make) {
    let wrong = || at(vec![(10, vec![Act::Put("n", 1), send("out", "x"), send("out", "!"), send("out", "y")]), (20, vec![Act::Put("n", 2)])]);
    let net = || pair(100, wrong()).part("c", &[], rhythm(10, None)).events(vec![(60, setting("a", "gain", 2)), (70, cut("w"))]);
    let said = net().run(make);
    assert_eq!(said.at(10), ["10 part a n=1", "10 part c beat=1", "10 life a broke-contract", "10 tx w #0 a.out x"]);
    assert_eq!(said.told("a"), ["0 a start life=0", "10 a"]);
    assert_eq!((said.told("b")[1].as_str(), said.told("c").len()), ("50 b in:x", 1 + 10 + 1));
    assert_eq!(said.end(), "100 end Failed(Crashed) w=1/0/0");
    let lives = said.steps.iter().filter(|step| !step.lives.is_empty()).map(|step| (step.time.ns(), step.lives[0].record.name.clone())).collect::<Vec<_>>();
    assert_eq!(lives, [(10, "a".to_string())]);
    let mut expected = net();
    expected.system.expect_crash.insert("a".into());
    assert_eq!(expected.run(make).end(), "100 end Passed w=1/0/0");
}

/// "The engine records a request on a port without a link as `no_link`" and never answers it: the side of the part does.
fn a_request_without_a_link(make: Make) {
    let ask = Offer::Request(OfferedRequest::new(count(7), 0x40, [1], 2));
    let said = Net::new(1000).part("a", &["bus"], at(vec![(5, vec![Act::Send("bus", ask)])])).run(make);
    assert_eq!(said.lines, ["run", "5 no_link a.bus ask7", "1000 end Passed no_link a.bus=1"]);
    assert_eq!(said.told("a"), ["0 a start life=0", "5 a", "stop a Finished"]);
}

// ---- looking and acting -----------------------------------------------------------------------------------------------------------------------

/// `look_at`: an instant at each moment, and "nothing in the recording shows them", also not the `until` that a part is given: here it is 100 ns
/// ahead. Moments that are over or after the end do nothing.
fn looking_changes_nothing(make: Make) {
    let net = pair(60, rhythm(10, Some("out"))).ahead(100);
    let plain = net.run(make);
    let (looked, _) = net.run_with(make, |going| {
        going.runs.look_at(&[15, 3, 10, 61].map(t));
        going.to(20);
        going.runs.look_at(&[5, 25].map(t));
    });
    assert_eq!((&plain.lines, &plain.heard), (&looked.lines, &looked.heard));
    let times = |said: &Said| said.steps.iter().map(|step| step.time.ns()).collect::<Vec<_>>();
    assert_eq!(times(&plain), [0, 10, 20, 30, 40, 50, 60]);
    assert_eq!(times(&looked), [0, 3, 10, 15, 20, 25, 30, 40, 50, 60]);
}

/// Before the first instant nothing is over: the source hears `after: None`, and an event can be at 0. So the answer of a script to its `start` can
/// act from 0.
fn acting_before_the_first_instant(make: Make) {
    let (said, at) = pair(50, quiet()).run_with(make, |going| (going.act(None, By::Script, setting("a", "gain", 3)), going.act(Some(0), By::Script, cut("w"))));
    assert_eq!((at, said.added.clone()), ((Ok(0), Ok(0)), vec![None, None]));
    assert_eq!(said.told("a")[0], "0 a start life=0 [gain=3]");
    assert_eq!(said.only(&["event"]), ["0 event #0 a gain=3", "0 event #1 w cut"]);
}

/// During the run the source hears the last finished instant, 20. So an event without a moment comes at 21, and `next_time` is earlier now. One at 20
/// is refused, and one at the end is not.
fn acting_during_the_run(make: Make) {
    let (said, answers) = pair(60, rhythm(10, None)).run_with(make, |going| {
        going.to(20);
        let answers = [None, Some(20), Some(35), Some(60)].map(|at| going.act(at, By::Hand, note("click")).ok());
        assert_eq!(going.runs.next_time(), Some(t(21)));
        answers
    });
    assert_eq!((answers, said.added.clone()), ([Some(21), None, Some(35), Some(60)], vec![Some(20); 4]));
    assert_eq!(said.only(&["asked"]), ["21 asked #0 note click", "35 asked #1 note click", "60 asked #2 note click"]);
}

/// What cannot be is refused with a sentence, "and then nothing has happened and the run goes on". The link is asked first, so the source hears
/// nothing of it. After the end the sentence is "the run is over then": the engine says it by itself, because nobody else knows that a run has ended,
/// and the source hears nothing of that either.
fn refused_acts(make: Make) {
    let net = pair(60, rhythm(10, Some("out")));
    let plain = net.run(make);
    let (said, _) = net.run_with(make, |going| {
        going.to(20);
        assert_eq!(going.act(None, By::Hand, set("w", "none", 1)), Err("this wire has no none".into()));
        let names = [cut("v"), off("z"), restart("z"), setting("z", "gain", 1), fault("z", "wobble", 1), unplug("a.zz"), unplug("z.out"), port_value("a.zz", "rate", 1)];
        names.into_iter().for_each(|verb| assert!(going.act(None, By::Hand, verb.clone()).is_err_and(|why| !why.is_empty()), "{verb:?}"));
        going.to(60);
        let records = going.records();
        assert!(going.act(None, By::Hand, note("late")).is_err_and(|why| why.contains("the run is over then")));
        assert_eq!(going.records(), records);
    });
    assert_eq!((plain.lines, plain.heard), (said.lines, said.heard));
    assert!(said.added.is_empty(), "the source was asked for something that cannot be: {:?}", said.added);
    let (said, _) = net_without_source().run_with(make, |going| {
        going.to(20);
        assert!(going.act(None, By::Hand, note("x")).is_err_and(|why| !why.is_empty()));
    });
    assert_eq!(said.end(), "60 end Passed w=0/0/0");
}
fn net_without_source() -> Net {
    pair(60, quiet()).without_a_source()
}

// ---- what a client sees, and the end ------------------------------------------------------------------------------------------------------------

/// `link_outputs` as they are now, with an empty map for a link without outputs. "A part that has crashed has power."
fn outputs_and_power(make: Make) {
    let mut silent = wire(&["c.y", "d.x"], 40);
    silent.shows = false;
    let net = Net::new(60).part("a", &["out"], quiet()).part("b", &["in"], quiet()).part("c", &["y"], crash_at(5)).part("d", &["x"], quiet());
    let net = net.wire("v", silent).wire("w", wire(&["a.out", "b.in"], 40)).events(vec![(10, set("w", "k", 1)), (20, cut("w")), (20, off("b"))]);
    let (_, seen) = net.run_with(make, |going| {
        [10, 20].map(|at| {
            going.to(at);
            (going.runs.link_outputs(), going.runs.powered().into_iter().filter(|(_, on)| !on).map(|(name, _)| name).collect::<Vec<_>>())
        })
    });
    let outputs =
        |up| BTreeMap::from([("v".to_string(), BTreeMap::new()), ("w".to_string(), BTreeMap::from([("k".to_string(), whole(1)), ("up".to_string(), Value::Switch(up))]))]);
    assert_eq!(seen, [(outputs(true), vec![]), (outputs(false), vec!["b".to_string()])]);
}

/// `Progress` carries the events of the instant and every arrival but the lost ones, with the moment at which it was sent.
fn what_a_client_is_told(make: Make) {
    let net = pair(100, at(vec![(0, vec![send("out", "x")]), (10, vec![send("out", "y")])]));
    let said = net.events(vec![(40, note("hello")), (50, restart("b"))]).run(make);
    let step = |at: u64| said.steps.iter().find(|step| step.time == t(at)).unwrap();
    assert_eq!((step(40).asked.len(), step(40).events.len(), step(40).arrivals.clone()), (1, 1, vec![Arrived::new(0, t(0))]));
    assert_eq!((step(50).asked.len(), step(50).events.len(), step(50).arrivals.len()), (1, 1, 0));
    assert_eq!((step(10).asked.len(), step(10).events.len()), (0, 0));
}

/// The two rows for tests in the table of verdicts: after a crash, before `Stopped`. The tests stand before the last line in the order given.
fn the_verdict_with_tests(make: Make) {
    use TestResult::{Failed, Invalid, Passed};
    let run = |crash: bool, how, tests: &[(&str, TestResult)]| {
        let net = pair(60, if crash { crash_at(10) } else { quiet() }).events(vec![(20, note("x"))]);
        let (said, _) = net.finish(make, |going| going.to(20), how, tests);
        let last =
            said.lines.iter().skip_while(|line| !line.starts_with('-') && !line.contains(" end ")).map(|line| line.split(" w=").next().unwrap()).collect::<Vec<_>>().join(", ");
        (last, said.told("b").last().unwrap().clone(), said.end.unwrap().verdict)
    };
    let (finished, stopped) = ("stop b Finished".to_string(), "stop b Stopped".to_string());
    let failed = |why| Verdict::Failed(why);
    let all = [("z", Invalid), ("a", Failed), ("m", Passed)];
    let lines = "- test z Invalid, - test a Failed, - test m Passed";
    assert_eq!(run(false, Finish::AtEnd, &all), (format!("{lines}, 60 end Failed(TestFailed)"), finished.clone(), failed(EndReason::TestFailed)));
    assert_eq!(run(false, Finish::Stopped, &all), (format!("{lines}, 20 end Failed(TestFailed)"), stopped.clone(), failed(EndReason::TestFailed)));
    assert_eq!(run(true, Finish::Stopped, &all).2, failed(EndReason::Crashed));
    assert_eq!(run(true, Finish::AtEnd, &all).2, failed(EndReason::Crashed));
    let invalid = [("z", Passed), ("a", Invalid)];
    assert_eq!(run(false, Finish::AtEnd, &invalid), ("- test z Passed, - test a Invalid, 60 end Failed(TestInvalid)".into(), finished.clone(), failed(EndReason::TestInvalid)));
    assert_eq!(run(false, Finish::Stopped, &invalid).2, failed(EndReason::TestInvalid));
    assert_eq!(run(false, Finish::Stopped, &[("z", Passed)]), ("- test z Passed, 20 end Stopped".into(), stopped, Verdict::Stopped));
    assert_eq!(run(false, Finish::AtEnd, &[("z", Passed)]), ("- test z Passed, 60 end Passed".into(), finished, Verdict::Passed));
}

checks![
    an_event_comes_before_an_arrival,
    the_source_gives_the_order,
    what_a_link_is_called,
    at_the_beginning_and_at_the_end,
    changes_and_arrivals_in_one_turn,
    reports_come_after_deliveries,
    power_off_and_on,
    no_stop_without_power,
    what_was_held_goes_with_the_power,
    a_restart,
    power_twice,
    what_a_new_life_is_told,
    a_new_life_after_the_end_of_for,
    without_power_at_the_beginning,
    a_link_that_refuses_too_late,
    a_part_sends_a_wrong_item,
    a_request_without_a_link,
    looking_changes_nothing,
    acting_before_the_first_instant,
    acting_during_the_run,
    refused_acts,
    outputs_and_power,
    what_a_client_is_told,
    the_verdict_with_tests,
];

// ---- A small engine of our own, right and wrong ------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    EventsAfterDeliver,
    SortsEvents,
    AskedBesideEvent,
    ChangedIsNotDue,
    OffAndOnPortByPort,
    StartWithoutChanges,
    EndsBeforeTheLastEvent,
    ChangesFromBehind,
    ReportsFirst,
    ReportsAsGiven,
    NoReportForTheDead,
    KeepsTheWake,
    SameLife,
    StopAtPowerOff,
    StopWithoutPower,
    HeldStays,
    DeadStayDead,
    RestartIsATurn,
    OnStartsAgain,
    OffIsToldTwice,
    ToldEverything,
    OrderOfTheFirstChange,
    ForgetsChangesWhileOff,
    PowerAfterEvents,
    FirstLifeIsOne,
    FaultEndsTheRun,
    NothingOfTheTurnStands,
    LaterSendingsStand,
    WakeAfterAFault,
    AnswersRequests,
    IgnoresLooks,
    LookShortensUntil,
    NothingAtZero,
    ActInTheSameInstant,
    AsksNoLink,
    ChecksNoName,
    ActsAfterTheEnd,
    AsksTheSourceAfterTheEnd,
    KnowsOnlySettingsAndPlugs,
    UnknownIsUnchanged,
    CountsNoLostEntries,
    CountsWhatHadLeft,
    IgnoresALateRefusal,
    BlamesThePart,
    ForgetsSilentLinks,
    CrashedHasNoPower,
    TellsLostArrivals,
    TellsNoEvents,
    InvalidPasses,
    StoppedWins,
    TestsBeatACrash,
    SortsTests,
}

struct Player {
    powered: bool,
    /// How many lives it had.
    lives: u64,
    runs: bool,
    /// It must be started in this instant.
    new: bool,
    wake: Option<Time>,
    sent: Vec<Sending>,
    puts: Vec<Output>,
    /// What differs, or was changed, in the order of the last change.
    changed: Vec<Change>,
    /// For this instant.
    now: Vec<Change>,
}

struct Small {
    wrong: Wrong,
    given: Given,
    players: Vec<Player>,
    events: Option<Box<dyn EventSource>>,
    present: Present,
    /// A link that refused too late.
    failed: Option<RunError>,
    /// How many held entries the power took with it. This small engine does not count those of a crash.
    dropped: u64,
    looks: BTreeSet<Time>,
    last: Option<Time>,
    over: bool,
    crashed: bool,
    no_link: BTreeMap<PortName, Count>,
}

fn same_thing(a: &Change, b: &Change) -> bool {
    match (a, b) {
        (Change::Part(PartChange::Setting { key: a, .. }), Change::Part(PartChange::Setting { key: b, .. })) => a == b,
        (Change::Part(PartChange::Fault { key: a, .. }), Change::Part(PartChange::Fault { key: b, .. })) => a == b,
        (Change::Port { port: p, change: PortChange::Plug { .. } }, Change::Port { port: q, change: PortChange::Plug { .. } }) => p == q,
        (Change::Port { port: p, change: PortChange::Value { key: a, .. } }, Change::Port { port: q, change: PortChange::Value { key: b, .. } }) => (p, a) == (q, b),
        _ => false,
    }
}

fn small(wrong: Wrong, given: Given) -> Box<dyn Runs> {
    let player = |p: &PartSpec| Player { powered: p.powered, lives: 0, runs: false, new: p.powered, wake: None, sent: vec![], puts: vec![], changed: vec![], now: vec![] };
    let players = given.system.parts.iter().map(player).collect();
    given.tape.clone().put(&Record::Run(RunRecord::new(given.system.clone()))).unwrap();
    Box::new(Small {
        wrong,
        given,
        players,
        events: None,
        present: Present::default(),
        failed: None,
        dropped: 0,
        looks: BTreeSet::new(),
        last: None,
        over: false,
        crashed: false,
        no_link: BTreeMap::new(),
    })
}

impl Small {
    fn is(&self, wrong: Wrong) -> bool {
        self.wrong == wrong
    }
    fn put(&mut self, record: Record) {
        self.given.tape.put(&record).unwrap();
    }
    fn part(&self, name: &str) -> Option<usize> {
        self.given.system.parts.iter().position(|p| p.name == name)
    }
    fn name(&self, link: usize) -> String {
        self.given.system.links[link].name.clone()
    }
    fn link_at(&self, port: &PortName) -> Option<usize> {
        self.given.system.links.iter().position(|l| l.ends.contains(port))
    }
    fn change_links(&mut self, now: Time, does: &Does, drops: &mut Vec<(usize, Dropped)>, touched: &mut BTreeSet<usize>) {
        let mut changes = does.for_links(&self.given.system);
        if self.is(Wrong::OffAndOnPortByPort) {
            changes.sort_by_key(|(link, change)| (*link, if let LinkChange::Power { port, .. } = change { port.to_string() } else { String::new() }));
        }
        for (link, change) in changes {
            if let (Err(why), false) = (self.given.links[link].change(now, &change), self.is(Wrong::IgnoresALateRefusal)) {
                let error = match self.wrong {
                    Wrong::BlamesThePart => LinkError::AtFault { port: self.given.system.links[link].ends[0].clone(), why: why.to_string() },
                    _ => LinkError::ChangeRefused(why),
                };
                self.failed = Some(RunError::Link { link: self.name(link), error });
                return;
            }
            let mut out = vec![];
            self.given.links[link].drops(now, &mut out);
            drops.extend(out.into_iter().map(|d| (link, d)));
            touched.insert(link);
        }
    }
    fn write_drops(&mut self, now: Time, drops: &mut Vec<(usize, Dropped)>) {
        drops.sort_by_key(|(link, d)| (*link, d.n));
        for (link, d) in std::mem::take(drops) {
            let name = self.name(link);
            self.put(Record::Drop(DropRecord::new(now, name, d)));
        }
    }
    /// A change that a part is told, now or at its next start.
    fn tell(&mut self, part: usize, change: Change) {
        let spec = &self.given.system.parts[part];
        let name = spec.name.clone();
        let of = |on: Target, value: &Value| match self.present.values.iter().find(|(target, _)| *target == on) {
            Some((_, beginning)) => beginning == value,
            None => self.is(Wrong::UnknownIsUnchanged),
        };
        let begins = match &change {
            Change::Port { change: PortChange::Plug { inside }, .. } => *inside,
            Change::Part(PartChange::Setting { key, value }) if self.is(Wrong::KnowsOnlySettingsAndPlugs) => spec.settings.get(key) == Some(value),
            _ if self.is(Wrong::KnowsOnlySettingsAndPlugs) => false,
            Change::Part(PartChange::Setting { key, value }) => of(Target::Setting { part: name, key: key.clone() }, value),
            Change::Part(PartChange::Fault { key, value }) => of(Target::Fault { part: name, key: key.clone() }, value),
            Change::Port { port, change: PortChange::Value { key, value } } => of(Target::Port { port: PortName::new(&name, port).unwrap(), key: key.clone() }, value),
            _ => false,
        };
        let wrong = self.wrong;
        let player = &mut self.players[part];
        if player.runs {
            player.now.push(change.clone());
        }
        if wrong == Wrong::ForgetsChangesWhileOff && !player.powered {
            return;
        }
        let was = player.changed.iter().position(|c| same_thing(c, &change));
        match (was, wrong) {
            (Some(was), Wrong::OrderOfTheFirstChange) if !begins => player.changed[was] = change,
            (_, Wrong::ToldEverything) => player.changed.push(change),
            _ => {
                player.changed.retain(|c| !same_thing(c, &change));
                if !begins {
                    player.changed.push(change);
                }
            }
        }
    }
    fn power_down(&mut self, part: usize) {
        let (keeps, held) = (self.is(Wrong::KeepsTheWake), self.is(Wrong::HeldStays));
        let player = &mut self.players[part];
        (player.powered, player.runs, player.new) = (false, keeps && player.runs, false);
        player.now.clear();
        if !keeps {
            player.wake = None;
        }
        if !held {
            self.dropped += (player.sent.len() + player.puts.len()) as u64;
            (player.sent, player.puts) = (vec![], vec![]);
        }
    }
    fn apply(&mut self, now: Time, event: Event, progress: &mut Progress, drops: &mut Vec<(usize, Dropped)>, touched: &mut BTreeSet<usize>) {
        let record = EventRecord::new(event.clone());
        if !self.is(Wrong::TellsNoEvents) {
            progress.events.push(record.clone());
        }
        self.put(Record::Event(record));
        match &event.does {
            Does::Power { part, on } => {
                let i = self.part(part).unwrap();
                let again = *on && self.is(Wrong::OnStartsAgain) || !*on && self.is(Wrong::OffIsToldTwice);
                if self.players[i].powered == *on && !again {
                    return;
                }
                self.change_links(now, &event.does, drops, touched);
                if *on {
                    (self.players[i].powered, self.players[i].new) = (true, true);
                } else {
                    self.power_down(i);
                    if self.is(Wrong::StopAtPowerOff) {
                        self.given.host.exchange(vec![ToPart::Stop(Stop::new(PartId(i as u32), StopReason::Stopped))]);
                    }
                }
            }
            Does::Restart { part } => {
                let i = self.part(part).unwrap();
                let dead = self.players[i].powered && !self.players[i].runs && now != Time::ZERO;
                self.change_links(now, &event.does, drops, touched);
                if dead && self.is(Wrong::DeadStayDead) {
                    return;
                }
                if self.is(Wrong::RestartIsATurn) && self.players[i].runs {
                    self.players[i].wake = Some(now);
                    return;
                }
                self.power_down(i);
                (self.players[i].powered, self.players[i].new) = (true, true);
            }
            other => {
                self.change_links(now, other, drops, touched);
                match other {
                    Does::Part { part, change } => self.tell(self.part(part).unwrap(), Change::Part(change.clone())),
                    Does::Port { port, change } => self.tell(self.part(port.part()).unwrap(), Change::Port { port: port.port().into(), change: change.clone() }),
                    _ => (),
                }
            }
        }
    }
    fn step_1(&mut self, now: Time, progress: &mut Progress) -> BTreeSet<usize> {
        let (mut drops, mut touched) = (vec![], BTreeSet::new());
        let power = |small: &mut Small, drops: &mut _, touched: &mut _| {
            let names: Vec<_> = small.given.system.parts.iter().filter(|p| !p.powered).map(|p| p.name.clone()).collect();
            names.into_iter().for_each(|part| small.change_links(now, &Does::Power { part, on: false }, drops, touched));
        };
        if self.last.is_none() && !self.is(Wrong::PowerAfterEvents) {
            power(self, &mut drops, &mut touched);
        }
        if self.events.as_ref().is_some_and(|e| e.next() == Some(now)) {
            let (mut asked, mut out) = (vec![], vec![]);
            self.events.as_mut().unwrap().take(now, &mut asked, &mut out);
            progress.asked.clone_from(&asked);
            if self.is(Wrong::SortsEvents) {
                out.sort_by_key(|event| format!("{:?}", event.does));
            }
            if self.is(Wrong::AskedBesideEvent) {
                for (asked, event) in asked.into_iter().zip(out) {
                    self.put(Record::Asked(asked));
                    self.apply(now, event, progress, &mut drops, &mut touched);
                }
            } else {
                asked.into_iter().for_each(|asked| self.put(Record::Asked(asked)));
                out.into_iter().for_each(|event| self.apply(now, event, progress, &mut drops, &mut touched));
            }
        }
        if self.last.is_none() && self.is(Wrong::PowerAfterEvents) {
            power(self, &mut drops, &mut touched);
        }
        self.write_drops(now, &mut drops);
        touched
    }
    fn step_2(&mut self, now: Time, due: &BTreeSet<usize>, progress: &mut Progress) -> BTreeMap<usize, Vec<Arrival>> {
        let (mut rx, mut reports, mut drops) = (vec![], vec![], vec![]);
        for link in due {
            let (mut deliveries, mut says, mut gone) = (vec![], vec![], vec![]);
            self.given.links[*link].deliver(now, &mut deliveries);
            self.given.links[*link].report(now, &mut says);
            self.given.links[*link].drops(now, &mut gone);
            rx.extend(deliveries.into_iter().map(|d| (*link, d)));
            if !self.is(Wrong::ReportsAsGiven) {
                says.sort_by(|a, b| a.to.cmp(&b.to));
            }
            reports.extend(says.into_iter().map(|r| (*link, r)));
            drops.extend(gone.into_iter().map(|d| (*link, d)));
        }
        rx.sort_by(|(l, a), (m, b)| (l, a.n, &a.to).cmp(&(m, b.n, &b.to)));
        for (link, d) in &rx {
            let record = RxRecord::new(now, self.name(*link), d.n, d.to.clone(), d.lost.clone());
            self.put(Record::Rx(record));
            if !d.items.is_empty() || self.is(Wrong::TellsLostArrivals) {
                progress.arrivals.push(Arrived::new(*link, d.sent_at));
            }
        }
        for (link, r) in &reports {
            let alive = self.players[self.part(r.to.part()).unwrap()].runs;
            if alive || !self.is(Wrong::NoReportForTheDead) {
                let record = ReportRecord::new(now, self.name(*link), r.clone());
                self.put(Record::Report(record));
            }
        }
        let mut heard: BTreeMap<usize, Vec<Arrival>> = BTreeMap::new();
        let mut says: BTreeMap<usize, Vec<Arrival>> = BTreeMap::new();
        rx.sort_by(|(_, a), (_, b)| (a.sent_at, &a.to, &a.from, a.n).cmp(&(b.sent_at, &b.to, &b.from, b.n)));
        for (i, part) in self.given.system.parts.clone().iter().enumerate().filter(|(i, _)| self.players[*i].runs).collect::<Vec<_>>() {
            let mine: Vec<_> = rx.iter().map(|r| &r.1).filter(|d| d.to.part() == part.name && !d.items.is_empty()).collect();
            if mine.windows(2).any(|two| two[0].sent_at == two[1].sent_at && (&two[0].to, &two[0].from) != (&two[1].to, &two[1].from)) {
                let order = mine.iter().map(|d| TiePlace::new(d.to.clone(), d.from.clone())).collect();
                self.put(Record::Tie(TieRecord::new(now, &part.name, order)));
            }
            heard.entry(i).or_default().extend(mine.iter().flat_map(|d| d.items.iter().map(|item| Arrival::new(d.to.port(), item.clone()))));
            let reports = reports.iter().filter(|(_, r)| r.to.part() == part.name);
            says.entry(i).or_default().extend(reports.map(|(_, r)| Arrival::new(r.to.port(), Item::Report(r.what.clone()))));
        }
        self.write_drops(now, &mut drops);
        let (first, second) = if self.is(Wrong::ReportsFirst) { (says, heard) } else { (heard, says) };
        first.into_iter().zip(second.into_values()).map(|((i, a), b)| (i, [a, b].concat())).filter(|(_, all)| !all.is_empty()).collect()
    }
    fn step_3(&mut self, now: Time, mut heard: BTreeMap<usize, Vec<Arrival>>, progress: &mut Progress) {
        let mut batch = vec![];
        for i in 0..self.players.len() {
            let id = PartId(i as u32);
            let mut window = (self.given.window)(now, id);
            if let (true, Some(look)) = (self.is(Wrong::LookShortensUntil), self.looks.range(t(now.ns() + 1)..).next()) {
                window.until = window.until.min(*look);
            }
            let wrong = self.wrong;
            let player = &mut self.players[i];
            let mut changes = std::mem::take(&mut player.now);
            if wrong == Wrong::ChangesFromBehind {
                changes.reverse();
            }
            if player.new {
                let spec = &self.given.system.parts[i];
                let mut start = Start::new(id, &spec.name, "test", self.given.system.seed.clone(), window.until);
                (start.at, start.settings, start.ports, start.echo) = (now, spec.settings.clone(), spec.ports.clone(), window.echo);
                start.life = count(if wrong == Wrong::SameLife { 0 } else { player.lives + u64::from(wrong == Wrong::FirstLifeIsOne && now != Time::ZERO && player.lives == 0) });
                if wrong != Wrong::StartWithoutChanges {
                    start.changes.clone_from(&player.changed);
                }
                (player.new, player.runs, player.lives) = (false, true, player.lives + 1);
                batch.push(ToPart::Start(start));
            } else if player.runs && (player.wake == Some(now) || heard.contains_key(&i) || !changes.is_empty()) {
                let mut advance = Advance::new(id, now, heard.remove(&i).unwrap_or_default(), window.until, window.echo);
                advance.changes = changes;
                batch.push(ToPart::Advance(advance));
            } else {
                continue;
            }
            player.wake = None;
        }
        let mut lives = vec![];
        for reply in if batch.is_empty() { vec![] } else { self.given.host.exchange(batch) } {
            let (i, ReplyKind::Done(done)) = (reply.part.0 as usize, reply.what) else { panic!("the parts of these tests answer") };
            let player = &mut self.players[i];
            if done.error().is_some() {
                player.runs = false;
                lives.push((i, CrashKind::Panic));
                continue;
            }
            player.wake = if let Next::Wake(at) = done.next { Some(at) } else { None };
            player.sent.extend(done.sent);
            player.puts.extend(done.outputs);
        }
        for i in 0..self.players.len() {
            let puts: Vec<_> = take_if(&mut self.players[i].puts, |p| p.at == now);
            if !puts.is_empty() {
                let mut record = PartRecord::new(now, &self.given.system.parts[i].name);
                record.outputs = puts.into_iter().map(|p| (p.name, p.value)).collect();
                progress.outputs.insert(record.name.clone(), record.outputs.clone());
                self.put(Record::Part(record));
            }
        }
        lives.sort_by_key(|life| life.0);
        lives.into_iter().for_each(|(i, kind)| self.falls(now, i, kind, progress));
    }
    fn falls(&mut self, now: Time, part: usize, kind: CrashKind, progress: &mut Progress) {
        let name = self.given.system.parts[part].name.clone();
        self.crashed |= !self.given.system.expect_crash.contains(&name);
        self.players[part].runs = self.is(Wrong::WakeAfterAFault) && kind == CrashKind::BrokeContract;
        if !self.players[part].runs {
            self.players[part].wake = None;
        }
        (self.players[part].sent, self.players[part].puts) = (vec![], vec![]);
        let record = LifeRecord::new(now, name, LifeKind::Crashed(kind));
        progress.lives.push(Life::new(record.clone(), ""));
        self.put(Record::Life(record));
    }
    fn step_4(&mut self, now: Time, due: &BTreeSet<usize>, progress: &mut Progress) -> Result<(), RunError> {
        let mut deciding = due.clone();
        let (mut no_link, mut faults) = (vec![], vec![]);
        for i in 0..self.players.len() {
            let mut sent: Vec<_> = take_if(&mut self.players[i].sent, |s| s.at == now);
            sent.sort_by(|a, b| a.port.cmp(&b.port));
            if self.is(Wrong::NothingOfTheTurnStands) && sent.iter().any(|s| s.item == Offer::bytes(*b"!")) {
                faults.push((i, 0));
                continue;
            }
            for sending in sent {
                let from = PortName::new(&self.given.system.parts[i].name, &sending.port).unwrap();
                let Some(link) = self.link_at(&from) else {
                    no_link.push((from, sending.item));
                    continue;
                };
                deciding.insert(link);
                if let Err(error) = self.given.links[link].offer(now, &from, &sending.item) {
                    faults.push((i, link));
                    if self.is(Wrong::FaultEndsTheRun) {
                        return Err(RunError::Link { link: self.name(link), error });
                    }
                    if !self.is(Wrong::LaterSendingsStand) {
                        break;
                    }
                }
            }
        }
        for (from, offer) in no_link {
            let sum = self.no_link.entry(from.clone()).or_default();
            *sum = sum.plus(offer.amount()).unwrap();
            if self.is(Wrong::AnswersRequests) {
                let i = self.part(from.part()).unwrap();
                self.players[i].wake = Some(t(now.ns() + 1));
            }
            self.put(Record::NoLink(NoLinkRecord::new(now, from, offer)));
        }
        faults.into_iter().for_each(|(i, _)| self.falls(now, i, CrashKind::BrokeContract, progress));
        let mut drops = vec![];
        for link in deciding {
            let (mut out, mut gone) = (vec![], vec![]);
            self.given.links[link].decide(now, &mut out);
            self.given.links[link].drops(now, &mut gone);
            drops.extend(gone.into_iter().map(|d| (link, d)));
            for sent in out {
                let record = TxRecord::of(now, self.name(link), sent);
                self.put(Record::Tx(record));
            }
        }
        self.write_drops(now, &mut drops);
        Ok(())
    }
}

impl Runs for Small {
    fn set_events(&mut self, events: Box<dyn EventSource>, present: &Present) {
        (self.events, self.present) = (Some(events), present.clone());
    }
    fn look_at(&mut self, moments: &[Time]) {
        if !self.is(Wrong::IgnoresLooks) {
            self.looks.extend(moments.iter().filter(|m| self.last.is_none_or(|last| last < **m) && **m <= self.given.system.end));
        }
    }
    fn act(&mut self, asked: Asked) -> Result<Time, ChangeError> {
        if self.over && !self.is(Wrong::ActsAfterTheEnd) && !self.is(Wrong::AsksTheSourceAfterTheEnd) {
            return Err(ChangeError::new("the run is over then"));
        }
        let does = asked.verb.does();
        let system = &self.given.system;
        let known = match &does {
            Does::Link { link, .. } => system.links.iter().any(|l| l.name == *link),
            Does::Part { part, .. } | Does::Power { part, .. } | Does::Restart { part } => self.part(part).is_some(),
            Does::Port { port, .. } => system.port(port).is_some(),
            _ => true,
        };
        if !known && !self.is(Wrong::ChecksNoName) {
            return Err(ChangeError::new("there is no such thing"));
        }
        if !self.is(Wrong::AsksNoLink) {
            for (link, change) in does.for_links(system) {
                self.given.links[link].can_change(&change)?;
            }
        }
        let after = match self.wrong {
            Wrong::ActsAfterTheEnd if self.over => None,
            Wrong::NothingAtZero => self.last.or(Some(Time::ZERO)),
            Wrong::ActInTheSameInstant => self.last.and_then(|last| last.ns().checked_sub(1)).map(t),
            _ => self.last,
        };
        let Some(events) = &mut self.events else { return Err(ChangeError::new("nothing can change in this run")) };
        let at = events.add(asked, after)?;
        if self.over {
            self.put(Record::Asked(AskedRecord::new(at, Count::ZERO, kit::asked(None, By::Hand, note("late")))));
        }
        Ok(at)
    }
    fn link_outputs(&self) -> BTreeMap<String, BTreeMap<String, Value>> {
        let mut all = BTreeMap::new();
        for (i, link) in self.given.links.iter().enumerate() {
            let mut out = BTreeMap::new();
            link.outputs(self.last.unwrap_or_default(), &mut out);
            if !out.is_empty() || !self.is(Wrong::ForgetsSilentLinks) {
                all.insert(self.name(i), out);
            }
        }
        all
    }
    fn powered(&self) -> BTreeMap<String, bool> {
        let on = |p: &Player| p.powered && (p.runs || !self.is(Wrong::CrashedHasNoPower));
        self.given.system.parts.iter().zip(&self.players).map(|(spec, p)| (spec.name.clone(), on(p))).collect()
    }
    fn next_time(&self) -> Option<Time> {
        if self.over {
            return None;
        }
        let Some(last) = self.last else { return Some(Time::ZERO) };
        let players = self.players.iter().flat_map(|p| p.wake.into_iter().chain(p.sent.iter().map(|s| s.at)).chain(p.puts.iter().map(|p| p.at)));
        let all = players.chain(self.given.links.iter().filter_map(|l| l.next())).chain(self.events.as_ref().and_then(|e| e.next())).chain(self.looks.iter().copied());
        all.chain([self.given.system.end]).filter(|at| *at > last).min()
    }
    fn step(&mut self) -> Result<Progress, Box<StepError>> {
        let now = self.next_time().unwrap();
        let mut progress = Progress::new(now);
        self.looks.remove(&now);
        let late = self.is(Wrong::EventsAfterDeliver);
        let ends = now == self.given.system.end;
        let mut touched = if late || ends && self.is(Wrong::EndsBeforeTheLastEvent) { BTreeSet::new() } else { self.step_1(now, &mut progress) };
        if self.is(Wrong::ChangedIsNotDue) {
            touched.clear();
        }
        if let Some(error) = self.failed.clone() {
            (self.last, self.over) = (Some(now), true);
            return Err(Box::new(StepError::new(error, progress)));
        }
        touched.extend((0..self.given.links.len()).filter(|l| self.given.links[*l].next() == Some(now)));
        let heard = self.step_2(now, &touched, &mut progress);
        if late {
            self.step_1(now, &mut progress);
        }
        self.step_3(now, heard, &mut progress);
        let result = self.step_4(now, &touched, &mut progress);
        (self.last, self.over) = (Some(now), ends);
        match result {
            Ok(()) => Ok(progress),
            Err(error) => Err(Box::new(StepError::new(error, progress))),
        }
    }
    fn finish_with(mut self: Box<Self>, how: Finish, mut tests: Vec<TestRecord>) -> Result<Summary, RunError> {
        let stopped = how == Finish::Stopped && !self.over;
        let reason = if self.failed.is_some() {
            StopReason::Failed
        } else if stopped {
            StopReason::Stopped
        } else {
            StopReason::Finished
        };
        let gets = |p: &Player| p.runs || !p.powered && self.is(Wrong::StopWithoutPower);
        let stops: Vec<_> = (0..).zip(&self.players).filter(|(_, p)| gets(p)).map(|(i, _)| ToPart::Stop(Stop::new(PartId(i), reason))).collect();
        self.given.host.exchange(stops);
        let has = |result| tests.iter().any(|test| test.result == result);
        let of_tests = match (has(TestResult::Failed), has(TestResult::Invalid)) {
            (true, _) => Some(EndReason::TestFailed),
            (_, true) if !self.is(Wrong::InvalidPasses) => Some(EndReason::TestInvalid),
            _ => None,
        };
        let verdict = match of_tests {
            _ if self.failed.is_some() => Verdict::Failed(EndReason::LinkFailed),
            Some(why) if self.is(Wrong::TestsBeatACrash) => Verdict::Failed(why),
            _ if self.crashed => Verdict::Failed(EndReason::Crashed),
            _ if stopped && self.is(Wrong::StoppedWins) => Verdict::Stopped,
            Some(why) => Verdict::Failed(why),
            None if stopped => Verdict::Stopped,
            None => Verdict::Passed,
        };
        if self.is(Wrong::SortsTests) {
            tests.sort_by(|a, b| a.name.cmp(&b.name));
        }
        tests.into_iter().for_each(|test| self.put(Record::Test(test)));
        let links: BTreeMap<_, _> = self.given.links.iter().enumerate().map(|(i, link)| (self.name(i), link.counters())).collect();
        let mut end = EndRecord::new(self.last.unwrap_or_default(), verdict, links.clone());
        end.no_link.clone_from(&self.no_link);
        self.put(Record::End(end));
        let dropped = match self.wrong {
            Wrong::CountsNoLostEntries => Count::ZERO,
            Wrong::CountsWhatHadLeft if self.dropped > 0 => count(2),
            _ => count(self.dropped),
        };
        Ok(Summary::new(verdict, self.last.unwrap_or_default(), links, self.no_link, Count::ZERO, Count::ZERO, dropped))
    }
}

#[test]
fn every_check_can_be_passed_and_finds_its_wrong_engine() {
    macro_rules! wrong {
        ($($what:ident: $($check:ident),*;)*) => {
            &[$((stringify!($what), &|given: Given| small(Wrong::$what, given), &[$(stringify!($check)),*])),*]
        };
    }
    let wrong: &[(&str, Make, &[&str])] = wrong![
        EventsAfterDeliver: an_event_comes_before_an_arrival, a_restart;
        SortsEvents: the_source_gives_the_order;
        AskedBesideEvent: the_source_gives_the_order;
        ChangedIsNotDue: what_a_link_is_called;
        OffAndOnPortByPort: what_a_link_is_called;
        StartWithoutChanges: at_the_beginning_and_at_the_end, what_a_new_life_is_told;
        EndsBeforeTheLastEvent: at_the_beginning_and_at_the_end;
        ChangesFromBehind: changes_and_arrivals_in_one_turn;
        ReportsFirst: reports_come_after_deliveries;
        ReportsAsGiven: reports_come_after_deliveries;
        NoReportForTheDead: reports_come_after_deliveries;
        KeepsTheWake: power_off_and_on;
        SameLife: power_off_and_on, a_restart;
        StopAtPowerOff: power_off_and_on;
        StopWithoutPower: no_stop_without_power;
        HeldStays: what_was_held_goes_with_the_power;
        DeadStayDead: a_restart;
        RestartIsATurn: a_restart;
        OnStartsAgain: power_twice;
        OffIsToldTwice: power_twice;
        ToldEverything: what_a_new_life_is_told;
        OrderOfTheFirstChange: what_a_new_life_is_told;
        ForgetsChangesWhileOff: what_a_new_life_is_told;
        PowerAfterEvents: without_power_at_the_beginning;
        FirstLifeIsOne: without_power_at_the_beginning;
        FaultEndsTheRun: a_part_sends_a_wrong_item;
        NothingOfTheTurnStands: a_part_sends_a_wrong_item;
        LaterSendingsStand: a_part_sends_a_wrong_item;
        WakeAfterAFault: a_part_sends_a_wrong_item;
        AnswersRequests: a_request_without_a_link;
        IgnoresLooks: looking_changes_nothing;
        LookShortensUntil: looking_changes_nothing;
        NothingAtZero: acting_before_the_first_instant;
        ActInTheSameInstant: acting_during_the_run;
        AsksNoLink: refused_acts;
        ChecksNoName: refused_acts;
        ActsAfterTheEnd: refused_acts;
        AsksTheSourceAfterTheEnd: refused_acts, a_link_that_refuses_too_late;
        KnowsOnlySettingsAndPlugs: a_new_life_after_the_end_of_for;
        UnknownIsUnchanged: a_new_life_after_the_end_of_for;
        CountsNoLostEntries: what_was_held_goes_with_the_power;
        CountsWhatHadLeft: what_was_held_goes_with_the_power;
        IgnoresALateRefusal: a_link_that_refuses_too_late;
        BlamesThePart: a_link_that_refuses_too_late;
        ForgetsSilentLinks: outputs_and_power;
        CrashedHasNoPower: outputs_and_power;
        TellsLostArrivals: what_a_client_is_told;
        TellsNoEvents: what_a_client_is_told;
        InvalidPasses: the_verdict_with_tests;
        StoppedWins: the_verdict_with_tests;
        TestsBeatACrash: the_verdict_with_tests;
        SortsTests: the_verdict_with_tests;
    ];
    try_checks(CHECKS, &|given| small(Wrong::Nothing, given), wrong);
}
