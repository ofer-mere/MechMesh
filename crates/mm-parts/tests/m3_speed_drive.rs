//! The motor drive, behaviour `speed-drive`: design of milestone 3, parts 3.1 and 10.5.
//!
//! Every number here was worked out by hand from those rules; the working stands beside it. Unless a test says something else, the drive has
//! the start offset 0, an acceleration of 3600 deg/s², which is 3.6 deg/s for each point of its grid of 1 ms, and a command timeout of 200 ms.
//!
//! **The names** (nobody else has fixed them): ports `can` and `stop`; settings `node_id`, `command_timeout`, `acceleration`, `replace`; the
//! message `State` in the only group of `Start::messages` that sends one, whose rate is the rate of the state message; fault `silent`; outputs
//! `position` and `velocity` (exact decimals, in deg and deg/s), `enabled`, `stopped`, `late` (switches).
//!
//! Each rule is a function that runs three times: on the product (not built yet), on a small right drive of this file, so that the rule can be
//! kept, and on wrong drives, of which each must be caught.

#[path = "m3_rig.rs"]
mod rig;

use mm_contract::*;
use mm_types::{BitRate, Count, ExactDecimal, Rhythm};
use rig::*;

// ---- what is fed in --------------------------------------------------------------------------------------------------------------------

fn drive() -> Start {
    let mut s = start("speed-drive");
    s.settings.insert("node_id".into(), whole(1));
    s.settings.insert("command_timeout".into(), whole(200_000_000));
    s.settings.insert("acceleration".into(), dec("3600"));
    s.settings.insert("replace".into(), true.into());
    let bus = Line::Can(CanLine::new(BitRate::new(500_000).unwrap(), Count::from(15)));
    s.ports.insert("can".into(), PortSpec::new("can", true, Some(bus)));
    s.ports.insert("stop".into(), stop_port(Some(Pull::Down), StopsAt::Low));
    states(s, "1")
}

fn stop_port(pull: Option<Pull>, stops_at: StopsAt) -> PortSpec {
    let mut line = SignalLine::new(PinRole::Input);
    line.pull = pull;
    line.stops_at = Some(stops_at);
    PortSpec::new("gpio", true, Some(Line::Signal(line)))
}

/// With this rate of the state message, in Hz.
fn states(mut s: Start, rate: &str) -> Start {
    let mut message = MessageSpec::new("can", "x-placeholder");
    message.sends.insert("State".into(), ExactDecimal::parse(rate).unwrap());
    s.messages.insert("drive".into(), message);
    s
}

fn with(mut s: Start, key: &str, value: Value) -> Start {
    s.settings.insert(key.into(), value);
    s
}

fn frame(at: u64, id: u32, data: &[u8]) -> (u64, In) {
    item(at, "can", Item::Can(Can::new(OfferedCan::new(id, data), t(at.saturating_sub(145 * US)), t(at + 2 * US))))
}

/// One command for node 1. `speed` in tenths of a degree per second.
fn command(at: u64, enable: bool, speed: i16) -> (u64, In) {
    let [low, high] = speed.to_le_bytes();
    frame(at, 0x201, &[u8::from(enable), low, high])
}

/// 145 us: the 72 bits of `01 10 0E` for 0x201 up to its arrival, at 500 kbit/s, and the delay of 1 us.
const WAY: u64 = 145 * US;

/// The same command each 10 ms, offered from `from` on and before `to`.
fn commands(from: u64, to: u64, enable: bool, speed: i16) -> Vec<(u64, In)> {
    (from..to).step_by(10 * MS as usize).map(|at| command(at + WAY, enable, speed)).collect()
}

/// The contact is closed from the beginning on: its level arrives after 1 us.
fn closed() -> (u64, In) {
    level(US, "stop", Level::High)
}

fn feed(parts: &[&[(u64, In)]]) -> Vec<(u64, In)> {
    parts.concat()
}

/// (position in 0.01 deg, speed in 0.1 deg/s, bits) of the state message of this moment.
#[track_caller]
fn state(log: &Log, at: u64) -> (i32, i16, u8) {
    let sent = log.sent_at(at);
    let [("can", Offer::Can(f))] = sent[..] else { panic!("at {at}: {sent:?}") };
    assert_eq!((f.id, f.extended, f.remote, f.data.data.len()), (0x181, false, false, 7));
    let d = &f.data.data;
    (i32::from_le_bytes([d[0], d[1], d[2], d[3]]), i16::from_le_bytes([d[4], d[5]]), d[6])
}

const ENABLED: u8 = 1;
const STOPPED: u8 = 2;
const LATE: u8 = 4;

fn switches(changes: &[(u64, bool)]) -> Vec<(u64, Value)> {
    changes.iter().map(|(at, on)| (*at, (*on).into())).collect()
}

// ---- the rules -------------------------------------------------------------------------------------------------------------------------

/// 3.1: the grid, and points 1 to 4 in their order. The command arrives at 145 us and counts at the grid point 1 ms. From there 3.6 deg/s more at
/// each point: 360 at the 100th, 100 ms. The way until then is 0.0036 · (1 + 2 + … + 100) = 18.18 deg. After it 0.36 deg for each point: at 1 s
/// 18.18 + 0.36 · 900 = 342.18. If the position came before the ramp, it were 17.82 at 100 ms.
fn ramp(make: Make) {
    let log = play(make(), &states(drive(), "10"), &feed(&[&[closed()], &commands(0, S, true, 3600)]), S);
    assert_eq!(log.changes("enabled"), switches(&[(0, false), (MS, true)]));
    log.is("velocity", MS, dec("3.6"));
    log.is("position", MS, dec("0.0036"));
    let velocity = log.changes("velocity");
    assert_eq!(velocity.last(), Some(&(100 * MS, dec("360"))), "the end of the ramp is put out at its own time");
    log.is("position", 100 * MS, dec("18.18"));
    assert_eq!(state(&log, 100 * MS), (1818, 3600, ENABLED));
    assert_eq!(state(&log, S), (34218, 3600, ENABLED));
}

/// The ramp never goes past its target: 5 deg/s is 3.6 and then 5, not 7.2. And it turns round without a jump: from +360 to -360 deg/s in 200
/// points. The new command is taken at 201 ms, so the speed is 0 at 300 ms and -360 at 400 ms. The position is 18.18 + 0.36 · 100 = 54.18 at 200 ms,
/// + 17.82 = 72 at 300 ms, - 18.18 = 53.82 at 400 ms.
fn ramp_to_its_target(make: Make) {
    let log = play(make(), &drive(), &feed(&[&[closed()], &commands(0, 20 * MS, true, 50)]), 20 * MS);
    let velocity = log.changes("velocity");
    assert_eq!(velocity, [(0, dec("0")), (MS, dec("3.6")), (2 * MS, dec("5"))]);
    log.is("position", 2 * MS, dec("0.0086"));

    let turn = feed(&[&[closed()], &commands(0, 200 * MS, true, 3600), &commands(200 * MS, 500 * MS, true, -3600)]);
    let log = play(make(), &states(drive(), "10"), &turn, 500 * MS);
    assert_eq!([200, 300, 400].map(|ms| state(&log, ms * MS)), [(5418, 3600, ENABLED), (7200, 0, ENABLED), (5382, -3600, ENABLED)]);
    assert_eq!(log.changes("velocity").last(), Some(&(400 * MS, dec("-360"))));
}

/// Point (1): what arrives exactly at a grid point counts at that point; and of several commands the last one counts.
fn what_arrived_up_to_now(make: Make) {
    let log = play(make(), &drive(), &[closed(), command(7 * MS, true, 36)], 20 * MS);
    assert_eq!(log.changes("enabled"), switches(&[(0, false), (7 * MS, true)]));
    let log = play(make(), &drive(), &[closed(), command(7 * MS + 1, true, 36)], 20 * MS);
    assert_eq!(log.changes("enabled"), switches(&[(0, false), (8 * MS, true)]));
    let log = play(make(), &drive(), &[closed(), command(MS + 100, true, 36), command(MS + 200, true, -36)], 20 * MS);
    log.is("velocity", 2 * MS, dec("-3.6"));
}

/// 10.5: the last command that gets through arrives before 5.0004 s and is taken at 5.001 s. 200 ms later, at 5.201 s, it is no longer *less than*
/// 200 ms ago. Nothing arrives then, so the drive has to ask for that moment itself, and for 5.3 s, where the speed is 0. The position is
/// 18.18 + 0.36 · 5100 = 1854.18 at 5.200 s and 17.82 more, 1872, at 5.300 s.
///
/// It is not held: the next command ends it.
fn timeout(make: Make) {
    let until_cut = feed(&[&[closed()], &commands(0, 5 * S, true, 3600), &[command(5 * S + 395 * US, true, 3600)]]);
    let log = play(make(), &states(drive(), "10"), &until_cut, 5900 * MS);
    assert_eq!(log.changes("enabled"), switches(&[(0, false), (MS, true), (5201 * MS, false)]));
    assert_eq!(log.changes("late").last(), Some(&(5201 * MS, true.into())));
    log.is("late", 5200 * MS, false);
    log.is("velocity", 5201 * MS, dec("356.4"));
    assert_eq!(log.changes("velocity").last(), Some(&(5300 * MS, dec("0"))));
    log.is("position", 5300 * MS, dec("1872"));
    assert_eq!(state(&log, 5200 * MS), (185_418, 3600, ENABLED));
    assert_eq!(state(&log, 5300 * MS), (187_200, 0, LATE));

    // Its own setting: 50 ms. Taken at 1 ms, so 180 deg/s after 50 points at 50 ms, and 0 after 50 more at 100 ms. No message is near:
    // the drive has to ask for that moment too. The way is 0.0036 · 1275 = 4.59 up and 50 · 0.18 - 4.59 = 4.41 down
    let log = play(make(), &with(drive(), "command_timeout", whole(50_000_000)), &[closed(), command(WAY, true, 3600)], S);
    assert_eq!(log.changes("enabled"), switches(&[(0, false), (MS, true), (51 * MS, false)]));
    assert_eq!(log.changes("velocity").last(), Some(&(100 * MS, dec("0"))));
    log.is("position", 100 * MS, dec("9"));

    // A command that says "not enabled" is a command too
    let log = play(make(), &drive(), &feed(&[&[closed()], &commands(0, S, false, 0)]), S);
    log.is("late", 500 * MS, false);
    log.is("enabled", 500 * MS, false);
}

/// 10.5: the bus is repaired at 5.907 s. The command that waited arrives at 5.907145 s and counts at 5.908 s: 1 ms after the repair. If it was lost,
/// the next one arrives at 5.910145 s and counts at 5.911 s. The ramp needs 100 points again: 360 deg/s at 6.007 s, after 1872 + 18.18 = 1890.18 deg.
fn recovery(make: Make) {
    let before = feed(&[&[closed()], &commands(0, 5 * S, true, 3600), &[command(5 * S + 395 * US, true, 3600)]]);
    let after = commands(5910 * MS, 7 * S, true, 3600);
    let log = play(make(), &drive(), &feed(&[&before, &[command(5907 * MS + WAY, true, 3600)], &after]), 7 * S);
    assert_eq!(log.changes("enabled")[2..], switches(&[(5201 * MS, false), (5908 * MS, true)]));
    assert_eq!(log.changes("late").last(), Some(&(5908 * MS, false.into())));
    assert_eq!(log.changes("velocity").last(), Some(&(6007 * MS, dec("360"))));
    log.is("position", 6007 * MS, dec("1890.18"));
    let log = play(make(), &drive(), &feed(&[&before, &after]), 7 * S);
    assert_eq!(log.changes("enabled")[2..], switches(&[(5201 * MS, false), (5911 * MS, true)]));
}

/// 10.5: pressed at 8 s, the level arrives at 8.000001 s and is seen at 8.001 s, and the speed is 0 at the 100th point, 8.100 s. The way is the sum of
/// (360 - 3.6 i) · 0.001 for i = 1 to 100 = 36 - 18.18 = 17.82 deg: from 18.18 + 0.36 · 7900 = 2862.18 at 8 s to 2880 deg.
///
/// Released at 9 s, the stop is held, although the commands go on. A command with enable = 0 ends it (10.01 s), and the next one with enable = 1
/// starts the drive (10.02 s).
fn stop(make: Make) {
    let pressed = [closed(), level(8 * S + US, "stop", Level::Low), level(9 * S + US, "stop", Level::High)];
    let all = feed(&[&pressed, &commands(0, 10 * S, true, 3600), &[command(10 * S + 9 * MS + WAY, false, 0)], &commands(10 * S + 19 * MS, 11 * S, true, 3600)]);
    let log = play(make(), &states(drive(), "10"), &all, 11 * S);
    let enabled = log.changes("enabled");
    assert_eq!(enabled, switches(&[(0, false), (MS, true), (8001 * MS, false), (10_020 * MS, true)]));
    log.is("stopped", 8 * S, false);
    log.is("stopped", 8001 * MS, true);
    log.is("stopped", 9900 * MS, true);
    assert_eq!(log.changes("stopped").last(), Some(&(10_010 * MS, false.into())));
    log.is("late", 9 * S, false);
    assert!(log.changes("velocity").contains(&(8100 * MS, dec("0"))), "seen as an output at that time");
    log.is("position", 8100 * MS, dec("2880"));
    log.is("position", 10 * S, dec("2880"));
    assert_eq!(state(&log, 8 * S), (286_218, 3600, ENABLED));
    assert_eq!(state(&log, 8100 * MS), (288_000, 0, STOPPED));
}

/// The stop is held only if the drive was enabled. Pressed while nobody drives, and released: the first command starts it. So the 1 us at time 0 in
/// which the pull gives the stop level holds nothing.
fn a_stop_that_met_nothing_is_not_held(make: Make) {
    let pressed = [closed(), level(100 * MS, "stop", Level::Low), level(200 * MS, "stop", Level::High)];
    let log = play(make(), &drive(), &feed(&[&pressed, &commands(300 * MS, S, true, 3600)]), S);
    assert_eq!(log.changes("enabled"), switches(&[(0, false), (301 * MS, true)]));
    log.is("stopped", 150 * MS, true);
    log.is("stopped", 250 * MS, false);
}

/// The input stops at the level that its port says, never at a level that the drive takes for granted. Without a word from outside it has the
/// level of its own pull.
fn the_level_that_stops(make: Make) {
    let go = commands(0, 500 * MS, true, 3600);
    let turns = |pull, stops_at, more: &[(u64, In)]| {
        let mut s = drive();
        s.ports.insert("stop".into(), stop_port(pull, stops_at));
        let log = play(make(), &s, &feed(&[more, &go]), 500 * MS);
        log.value("velocity", 500 * MS) == Some(&dec("360"))
    };
    // Nobody drives the wire
    assert!(!turns(Some(Pull::Down), StopsAt::Low, &[]), "with the defaults and an open plug the drive never turns");
    assert!(!turns(Some(Pull::Up), StopsAt::High, &[]), "the mirror image");
    assert!(turns(Some(Pull::Up), StopsAt::Low, &[]));
    assert!(turns(Some(Pull::Down), StopsAt::High, &[]));
    // Somebody does
    assert!(turns(Some(Pull::Up), StopsAt::High, &[level(US, "stop", Level::Low)]));
    assert!(!turns(Some(Pull::Up), StopsAt::Low, &[level(US, "stop", Level::Low)]));
}

/// A cut wire or a pulled plug comes as a report of the link, with the level that the pull gives. It stops like the button.
fn a_level_that_the_link_reports(make: Make) {
    let cut = item(S + US, "stop", Item::Report(What::Level(Level::Low)));
    let log = play(make(), &drive(), &feed(&[&[closed(), cut], &commands(0, 2 * S, true, 3600)]), 2 * S);
    assert_eq!(log.changes("enabled"), switches(&[(0, false), (MS, true), (1001 * MS, false)]));
    assert!(log.changes("velocity").contains(&(1100 * MS, dec("0"))));
}

/// An input without a pull on which nobody drives has no level. **A reading (progress file of M3-W3, "For the lead"):** `open` is not the level that
/// stops, whichever that is, so it does not stop.
fn an_open_input_without_a_pull(make: Make) {
    for stops_at in [StopsAt::Low, StopsAt::High] {
        let mut s = drive();
        s.ports.insert("stop".into(), stop_port(None, stops_at));
        let log = play(make(), &s, &commands(0, 500 * MS, true, 3600), 500 * MS);
        assert_eq!(log.changes("enabled"), switches(&[(0, false), (MS, true)]), "{stops_at:?}");
    }
}

/// The five outputs have a value at the end of the first instant. **A reading:** `late` is true from the beginning, because no command came in time,
/// and `stopped` too, because the pull gives the stop level; both end by themselves.
fn the_beginning(make: Make) {
    let log = play(make(), &drive(), &[closed(), command(3 * MS, true, 3600)], 10 * MS);
    assert_eq!(log.names(), ["enabled", "late", "position", "stopped", "velocity"], "no other output exists");
    for (name, value) in [("position", dec("0")), ("velocity", dec("0")), ("enabled", false.into()), ("stopped", true.into()), ("late", true.into())] {
        log.is(name, 0, value);
    }
    assert_eq!(log.changes("stopped"), switches(&[(0, true), (MS, false)]));
    assert_eq!(log.changes("late"), switches(&[(0, true), (3 * MS, false)]));
    assert_eq!(state(&log, 0), (0, 0, STOPPED | LATE));
}

/// `State` goes out at each beat, the first at the beginning (decision 34). It holds the state of the last grid point: with 3 Hz the first beat is at
/// 333,333,333 ns, and the message says what was true at 333 ms: 18.18 + 0.36 · 233 = 102.06 deg.
fn state_between_two_points_of_the_grid(make: Make) {
    let log = play(make(), &states(drive(), "3"), &feed(&[&[closed()], &commands(0, S, true, 3600)]), S);
    let times: Vec<u64> = log.sent.iter().map(|(at, ..)| *at).collect();
    assert_eq!(times, [0, 333_333_333, 666_666_666, S]);
    assert_eq!(state(&log, 333_333_333), (10_206, 3600, ENABLED));
}

/// To the nearest unit, half away from zero. An acceleration of 5000 deg/s² gives 5 deg/s after one point and 0.005 deg: half a unit, so 1. Then
/// 0.010 is 1 and 0.015 is 2. An acceleration of 50 gives 0.05 deg/s: half a unit, so 1; then 1, and 0.15 is 2. The same below zero.
fn rounding_in_the_message(make: Make) {
    for sign in [1, -1] {
        let run = |acceleration: &str, speed: i16| {
            let s = with(states(drive(), "1000"), "acceleration", dec(acceleration));
            play(make(), &s, &[closed(), command(500 * US, true, speed)], 3 * MS)
        };
        let log = run("5000", 50 * sign);
        assert_eq!([1, 2, 3].map(|ms| state(&log, ms * MS).0), [1, 1, 2].map(|n| n * i32::from(sign)));
        let log = run("50", 50 * sign);
        assert_eq!([1, 2, 3].map(|ms| state(&log, ms * MS).1), [1, 1, 2].map(|n| n * sign));
    }
}

/// The position in the message wraps round at 32 bits; the output does not. At 3276.7 deg/s from the first point on, the position is
/// 8,000,000 · 3.2767 = 26,213,600 deg at 8000 s: 2,621,360,000 units, less 2^32 is -1,673,607,296.
fn the_position_wraps_in_the_message_only(make: Make) {
    let s = with(with(states(drive(), "0.000125"), "acceleration", dec("3276700")), "command_timeout", whole(9_000_000_000_000));
    let log = play(make(), &s, &[closed(), command(500 * US, true, 32767)], 8000 * S);
    assert_eq!(state(&log, 8000 * S), (-1_673_607_296, 32767, ENABLED));
    log.is("position", 8000 * S, dec("26213600"));
}

/// Test 9: **however often it is called, it does the same.** The second drive is also called at every ms and between, by frames that are not for it.
/// Its state messages are equal, and so is the value of every output at each moment at which the first one was called.
fn how_often_it_is_called_changes_nothing(make: Make) {
    let own = feed(&[
        &[closed(), level(2 * S + US, "stop", Level::Low), level(2 * S + 300 * MS, "stop", Level::High)],
        &commands(0, S, true, 1234),
        &commands(1300 * MS, 2200 * MS, true, -777),
        &[command(2500 * MS + 1, false, 0)],
        &commands(2600 * MS, 3 * S, true, 50),
    ]);
    let strangers: Vec<_> = (1..12_000).map(|i| frame(i * 250 * US, 0x202, &[1, 0x10, 0x0E])).collect();
    let few = play(make(), &states(drive(), "7"), &own, 3 * S);
    let many = play(make(), &states(drive(), "7"), &feed(&[&own, &strangers]), 3 * S);
    assert!(few.turns.len() < 1000 && many.turns.len() > 11_000);
    assert_eq!(few.sent, many.sent);
    for name in few.names() {
        for at in &few.turns {
            assert_eq!(few.value(name, *at), many.value(name, *at), "{name} at {at}");
        }
    }
    // It must have moved, or the comparison says nothing
    assert!(few.value("position", 3 * S) != Some(&dec("0")));
}

/// `Command` is 512 + node, `State` 384 + node. It listens only to its own identifier.
fn the_node_id(make: Make) {
    let s = with(drive(), "node_id", whole(5));
    let log = play(make(), &s, &feed(&[&[closed()], &commands(0, 100 * MS, true, 3600)]), 100 * MS);
    log.is("enabled", 100 * MS, false);
    let [(0, port, Offer::Can(f))] = &log.sent[..] else { panic!("{:?}", log.sent) };
    assert_eq!((&**port, f.id, f.data.data.len()), ("can", 389, 7));
    let log = play(make(), &s, &[closed(), frame(WAY, 517, &[1, 0x10, 0x0E])], 100 * MS);
    log.is("enabled", 100 * MS, true);
}

/// The setting `replace` stands on every state message.
fn replace_is_a_setting(make: Make) {
    for on in [true, false] {
        let log = play(make(), &with(drive(), "replace", on.into()), &[closed()], 2 * S);
        let said: Vec<bool> = log.sent.iter().map(|(.., offer)| matches!(offer, Offer::Can(f) if f.replace)).collect();
        assert_eq!(said, [on; 3]);
    }
}

/// The fault `silent`: it sends nothing and still obeys. After it the message goes on with its own beats.
fn silent(make: Make) {
    let all = feed(&[&[closed(), fault(150 * MS, "silent", true), fault(450 * MS, "silent", false)], &commands(200 * MS, S, true, 3600)]);
    let log = play(make(), &states(drive(), "10"), &all, 600 * MS);
    let times: Vec<u64> = log.sent.iter().map(|(at, ..)| at / MS).collect();
    assert_eq!(times, [0, 100, 500, 600]);
    assert_eq!(log.changes("enabled"), switches(&[(0, false), (201 * MS, true)]));
    assert_eq!(state(&log, 500 * MS).1, 3600);
}

/// The grid begins at the start offset, here 300 us: its points are 0.3, 1.3, 2.3 ms. So do the beats of the message.
fn the_grid_begins_at_the_offset(make: Make) {
    let mut s = states(drive(), "10");
    s.start_offset = t(300 * US);
    let log = play(make(), &s, &[closed(), command(MS, true, 3600)], 250 * MS);
    assert_eq!(log.changes("enabled").last(), Some(&(201 * MS + 300 * US, false.into())));
    assert!(log.changes("enabled").contains(&(MS + 300 * US, true.into())));
    let times: Vec<u64> = log.sent.iter().map(|(at, ..)| at / US).collect();
    assert_eq!(times, [300, 100_300, 200_300]);
}

/// After a restart at 5 s the grid and the beats begin there, and the position is 0 again: what it held in memory is gone. The pull gives the stop
/// level until the link says something else.
fn a_later_start(make: Make) {
    let mut s = states(drive(), "10");
    (s.at, s.life, s.start_offset) = (t(5 * S + 7), Count::from(1), t(500 * US));
    let begin = 5 * S + 7 + 500 * US;
    let log = play(make(), &s, &[level(5 * S + 8, "stop", Level::High), command(5 * S + 2 * MS, true, 3600)], 5 * S + 150 * MS);
    let times: Vec<u64> = log.sent.iter().map(|(at, ..)| *at).collect();
    assert_eq!(times, [begin, begin + 100 * MS]);
    // Arrived at 5.002 s, so taken at the second point after the first one: begin + 2 ms
    assert!(log.changes("enabled").contains(&(begin + 2 * MS, true.into())));
    // 99 points of the ramp at begin + 100 ms: 0.0036 · 99 · 100 / 2 = 17.82 deg, 356.4 deg/s
    assert_eq!(state(&log, begin + 100 * MS), (1782, 3564, ENABLED));
}

/// `start.changes`: an event of time 0 counts before the first message.
fn a_change_at_the_start(make: Make) {
    let mut s = states(drive(), "10");
    s.changes = vec![Change::Part(PartChange::Fault { key: "silent".into(), value: true.into() })];
    let log = play(make(), &s, &[closed()], S);
    assert_eq!(log.sent, []);
}

const RULES: [Rule; 19] = [
    ramp,
    ramp_to_its_target,
    what_arrived_up_to_now,
    timeout,
    recovery,
    stop,
    a_stop_that_met_nothing_is_not_held,
    the_level_that_stops,
    a_level_that_the_link_reports,
    an_open_input_without_a_pull,
    the_beginning,
    state_between_two_points_of_the_grid,
    rounding_in_the_message,
    the_position_wraps_in_the_message_only,
    how_often_it_is_called_changes_nothing,
    the_node_id,
    replace_is_a_setting,
    silent,
    the_grid_begins_at_the_offset,
];

// ---- the product -----------------------------------------------------------------------------------------------------------------------

mod product {
    use super::*;

    fn real() -> Box<dyn Part> {
        mm_parts::make("speed-drive").unwrap()
    }

    #[test]
    #[ignore = "waits for W6"]
    fn ramp() {
        super::ramp(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn ramp_to_its_target() {
        super::ramp_to_its_target(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn what_arrived_up_to_now() {
        super::what_arrived_up_to_now(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn timeout() {
        super::timeout(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn recovery() {
        super::recovery(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn stop() {
        super::stop(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn a_stop_that_met_nothing_is_not_held() {
        super::a_stop_that_met_nothing_is_not_held(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn the_level_that_stops() {
        super::the_level_that_stops(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn a_level_that_the_link_reports() {
        super::a_level_that_the_link_reports(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn an_open_input_without_a_pull() {
        super::an_open_input_without_a_pull(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn the_beginning() {
        super::the_beginning(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn state_between_two_points_of_the_grid() {
        super::state_between_two_points_of_the_grid(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn rounding_in_the_message() {
        super::rounding_in_the_message(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn the_position_wraps_in_the_message_only() {
        super::the_position_wraps_in_the_message_only(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn how_often_it_is_called_changes_nothing() {
        super::how_often_it_is_called_changes_nothing(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn the_node_id() {
        super::the_node_id(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn replace_is_a_setting() {
        super::replace_is_a_setting(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn silent() {
        super::silent(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn the_grid_begins_at_the_offset() {
        super::the_grid_begins_at_the_offset(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn a_later_start() {
        super::a_later_start(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn a_change_at_the_start() {
        super::a_change_at_the_start(&real);
    }
}

// ---- the controls ----------------------------------------------------------------------------------------------------------------------

/// What a wrong drive does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    AddsBeforeTheRamp,
    PassesTheTarget,
    TakesAtTheArrival,
    TheFirstCommandCounts,
    TimeoutOnePointLater,
    ForgetsToWakeForTheTimeout,
    ForgetsToWakeForTheRamp,
    HoldsTheTimeout,
    DoesNotHoldTheStop,
    HoldsEveryStop,
    LowStopsAlways,
    ForgetsItsPull,
    IgnoresReports,
    OpenStops,
    StateBeforeTheFirstPoint,
    FirstMessageAfterOnePeriod,
    StateOfTheNextPoint,
    RoundsHalfToEven,
    RoundsDown,
    DoesNotWrap,
    IntegratesBetweenCalls,
    IgnoresItsNode,
    NeverReplaces,
    SilentDoesNotObey,
    SilentIsForgotten,
    GridFromZero,
    KeepsTimeFromZero,
    IgnoresChangesAtTheStart,
}

/// A drive for the tests, slow and plain. Speeds in millionths of deg/s, positions in billionths of deg.
struct Model {
    wrong: Wrong,
    node: u32,
    timeout: u64,
    /// For each point of the grid.
    step: i64,
    replace: bool,
    stops_at: Level,
    level: Level,
    /// The next point of the grid that is not done yet, and the last one that is.
    next_point: u64,
    done_point: u64,
    speed: i64,
    position: i128,
    waiting: Vec<(u64, Item)>,
    /// Enable, target, taken at.
    command: Option<(bool, i64, u64)>,
    held: bool,
    enabled: bool,
    stopped: bool,
    late: bool,
    silent: bool,
    beats: Option<Rhythm>,
    beat: u64,
    shown: Vec<(&'static str, Value)>,
}

fn model(wrong: Wrong) -> impl Fn() -> Box<dyn Part> {
    move || {
        Box::new(Model {
            wrong,
            node: 0,
            timeout: 0,
            step: 0,
            replace: false,
            stops_at: Level::Low,
            level: Level::Open,
            next_point: 0,
            done_point: 0,
            speed: 0,
            position: 0,
            waiting: vec![],
            command: None,
            held: false,
            enabled: false,
            stopped: false,
            late: false,
            silent: false,
            beats: None,
            beat: 0,
            shown: vec![],
        })
    }
}

fn number(v: &Value) -> i64 {
    match v {
        Value::Whole(w) => i64::from(*w),
        Value::Decimal(d) => d.to_string().parse().unwrap(),
        other => panic!("{other:?}"),
    }
}

/// `n` divided by 10^places, exactly.
fn decimal(n: i128, places: usize) -> Value {
    let digits = format!("{:0>1$}", n.unsigned_abs(), places + 1);
    let (whole, part) = digits.split_at(digits.len() - places);
    dec(&format!("{}{whole}.{part}", if n < 0 { "-" } else { "" }))
}

impl Model {
    fn rounded(&self, n: i128, unit: i128) -> i128 {
        let (whole, rest) = (n / unit, (n % unit).abs() * 2);
        let up = match self.wrong {
            Wrong::RoundsHalfToEven => rest > unit || (rest == unit && whole % 2 != 0),
            Wrong::RoundsDown => false,
            _ => rest >= unit,
        };
        whole + if up { n.signum() } else { 0 }
    }

    fn change(&mut self, change: &Change) {
        if let Change::Part(PartChange::Fault { key, value }) = change {
            assert_eq!(key, "silent");
            self.silent = *value == true.into() && self.wrong != Wrong::SilentIsForgotten;
        }
    }

    fn take(&mut self, at: u64, item: &Item) {
        match item {
            Item::Can(f) if f.id == 512 + self.node || (self.wrong == Wrong::IgnoresItsNode && f.id >= 512) => {
                if self.silent && self.wrong == Wrong::SilentDoesNotObey {
                    return;
                }
                let d = &f.data.data;
                self.command = Some((d[0] & 1 == 1, i64::from(i16::from_le_bytes([d[1], d[2]])) * 100_000, at));
                if d[0] & 1 == 0 {
                    self.held = false;
                }
            }
            Item::Level(level) => self.level = *level,
            Item::Report(What::Level(level)) if self.wrong != Wrong::IgnoresReports => self.level = *level,
            _ => {}
        }
    }

    fn target(&self) -> i64 {
        if self.enabled { self.command.unwrap().1 } else { 0 }
    }

    /// One point of the grid.
    fn point(&mut self, now: u64) {
        let mut waiting = std::mem::take(&mut self.waiting);
        if self.wrong == Wrong::TheFirstCommandCounts {
            waiting.reverse();
        }
        for (_, item) in waiting {
            self.take(now, &item);
        }
        let more = u64::from(self.wrong == Wrong::TimeoutOnePointLater);
        self.late = self.command.is_none_or(|(.., taken)| now - taken >= self.timeout + more);
        if self.late && self.wrong == Wrong::HoldsTheTimeout && self.command.is_some() {
            self.timeout = 0;
        }
        let stop_level = if self.wrong == Wrong::LowStopsAlways { Level::Low } else { self.stops_at };
        let pressed = self.level == stop_level || (self.level == Level::Open && self.wrong == Wrong::OpenStops);
        self.held |= pressed && (self.enabled || self.wrong == Wrong::HoldsEveryStop) && self.wrong != Wrong::DoesNotHoldTheStop;
        self.stopped = pressed || self.held;
        self.enabled = self.command.is_some_and(|(on, ..)| on) && !self.stopped && !self.late;
        if self.wrong == Wrong::AddsBeforeTheRamp {
            self.position += i128::from(self.speed);
        }
        let far = self.target() - self.speed;
        self.speed += if self.wrong == Wrong::PassesTheTarget { far.signum() * self.step } else { far.clamp(-self.step, self.step) };
        if self.wrong == Wrong::IntegratesBetweenCalls {
            // The speed of now for the whole time since the last call
            self.position += i128::from(self.speed) * i128::from((now - self.done_point) / MS);
        } else if self.wrong != Wrong::AddsBeforeTheRamp {
            self.position += i128::from(self.speed);
        }
        self.done_point = now;
    }

    fn turn(&mut self, now: u64) -> Turn {
        let mut points = 0;
        while self.next_point <= now {
            if self.wrong != Wrong::IntegratesBetweenCalls || self.next_point + MS > now {
                self.point(self.next_point);
                points += 1;
            }
            self.next_point += MS;
        }
        if self.wrong == Wrong::TakesAtTheArrival && points == 0 && !self.waiting.is_empty() {
            self.point(now);
        }
        let mut done = Done::new(ME, Next::OnlyOnArrival);
        let values = [
            ("position", decimal(self.position, 9)),
            ("velocity", decimal(self.speed.into(), 6)),
            ("enabled", self.enabled.into()),
            ("stopped", self.stopped.into()),
            ("late", self.late.into()),
        ];
        for (name, value) in values {
            if !self.shown.contains(&(name, value.clone())) {
                self.shown.retain(|(n, _)| *n != name);
                self.shown.push((name, value.clone()));
                done.outputs.push(Output::new(t(now), name, value));
            }
        }
        let beat = |k| self.beats.and_then(|r| r.beat(k)).map(|b| b.ns());
        if beat(self.beat) == Some(now) {
            self.beat += 1;
            if !self.silent {
                done.sent.push(Sending::new("can", t(now), self.message()));
            }
        }
        let mut wakes = vec![beat(self.beat)];
        if !self.waiting.is_empty() {
            wakes.push(Some(self.next_point));
        }
        if let (Some((.., taken)), false) = (self.command, self.late || self.wrong == Wrong::ForgetsToWakeForTheTimeout) {
            let more = u64::from(self.wrong == Wrong::TimeoutOnePointLater);
            wakes.push(Some((taken + self.timeout + more).max(self.next_point)));
        }
        if self.speed != self.target() && self.wrong != Wrong::ForgetsToWakeForTheRamp {
            let points = (self.target() - self.speed).unsigned_abs().div_ceil(self.step.unsigned_abs());
            wakes.push(Some(self.next_point + (points - 1) * MS));
        }
        if let Some(wake) = wakes.into_iter().flatten().min() {
            done.next = Next::Wake(t(wake));
        }
        Turn::Done(done)
    }

    fn message(&self) -> Offer {
        let (mut position, speed) = (self.position, self.speed);
        if self.wrong == Wrong::StateOfTheNextPoint {
            position += i128::from(speed);
        }
        let units = self.rounded(position, 10_000_000);
        let units = if self.wrong == Wrong::DoesNotWrap { units.clamp(i32::MIN.into(), i32::MAX.into()) as i32 } else { units as i32 };
        let speed = self.rounded(speed.into(), 100_000) as i16;
        let mut data = units.to_le_bytes().to_vec();
        data.extend(speed.to_le_bytes());
        data.push(u8::from(self.enabled) | u8::from(self.stopped) << 1 | u8::from(self.late) << 2);
        let mut f = OfferedCan::new(384 + self.node, data);
        f.replace = self.replace && self.wrong != Wrong::NeverReplaces;
        Offer::Can(f)
    }
}

impl Part for Model {
    fn start(&mut self, start: &Start) -> Result<Turn, Refuse> {
        self.node = number(&start.settings["node_id"]) as u32;
        self.timeout = number(&start.settings["command_timeout"]) as u64;
        self.step = number(&start.settings["acceleration"]) * 1000;
        self.replace = start.settings["replace"] == true.into();
        let Some(Line::Signal(line)) = &start.ports["stop"].line else { panic!() };
        self.stops_at = if line.stops_at == Some(StopsAt::High) { Level::High } else { Level::Low };
        self.level = match line.pull {
            Some(Pull::Up) => Level::High,
            Some(Pull::Down) => Level::Low,
            _ => Level::Open,
        };
        if self.wrong == Wrong::ForgetsItsPull {
            self.level = Level::Open;
        }
        let begin = if self.wrong == Wrong::KeepsTimeFromZero { start.start_offset.ns() } else { start.at.ns() + start.start_offset.ns() };
        self.next_point = begin;
        while self.next_point < start.at.ns() {
            self.next_point += MS;
        }
        if self.wrong == Wrong::GridFromZero {
            self.next_point = start.at.ns();
        }
        self.done_point = self.next_point;
        if self.wrong != Wrong::IgnoresChangesAtTheStart {
            start.changes.iter().for_each(|c| self.change(c));
        }
        self.beats = Some(Rhythm::new(start.messages["drive"].sends["State"], t(begin)).unwrap());
        self.beat = u64::from(self.wrong == Wrong::FirstMessageAfterOnePeriod);
        while self.beats.unwrap().beat(self.beat).unwrap() < start.at {
            self.beat += 1;
        }
        if self.wrong == Wrong::StateBeforeTheFirstPoint {
            let too_early = self.message();
            let Turn::Done(mut done) = self.turn(start.at.ns());
            done.sent[0].item = too_early;
            return Ok(Turn::Done(done));
        }
        Ok(self.turn(start.at.ns()))
    }

    fn advance(&mut self, advance: &Advance) -> Turn {
        let now = advance.time.ns();
        // What was before now happened without what arrives now
        while self.next_point < now && self.wrong != Wrong::IntegratesBetweenCalls {
            self.point(self.next_point);
            self.next_point += MS;
        }
        advance.changes.iter().for_each(|c| self.change(c));
        self.waiting.extend(advance.arrivals.iter().map(|a| (now, a.item.clone())));
        self.turn(now)
    }
}

/// The rules can be kept: a drive that does what they say passes all of them. So no two of them contradict each other.
#[test]
fn a_right_drive_passes() {
    for rule in RULES {
        rule(&model(Wrong::Nothing));
    }
    a_later_start(&model(Wrong::Nothing));
    a_change_at_the_start(&model(Wrong::Nothing));
}

/// Each wrong drive is caught, by the rule that is there for it.
#[test]
fn every_wrong_drive_is_caught() {
    let cases: [(Wrong, Rule); 28] = [
        (Wrong::AddsBeforeTheRamp, stop),
        (Wrong::PassesTheTarget, ramp_to_its_target),
        (Wrong::TakesAtTheArrival, what_arrived_up_to_now),
        (Wrong::TheFirstCommandCounts, what_arrived_up_to_now),
        (Wrong::TimeoutOnePointLater, timeout),
        (Wrong::ForgetsToWakeForTheTimeout, timeout),
        (Wrong::ForgetsToWakeForTheRamp, timeout),
        (Wrong::HoldsTheTimeout, recovery),
        (Wrong::DoesNotHoldTheStop, stop),
        (Wrong::HoldsEveryStop, a_stop_that_met_nothing_is_not_held),
        (Wrong::LowStopsAlways, the_level_that_stops),
        (Wrong::ForgetsItsPull, the_level_that_stops),
        (Wrong::IgnoresReports, a_level_that_the_link_reports),
        (Wrong::OpenStops, an_open_input_without_a_pull),
        (Wrong::StateBeforeTheFirstPoint, the_beginning),
        (Wrong::FirstMessageAfterOnePeriod, state_between_two_points_of_the_grid),
        (Wrong::StateOfTheNextPoint, state_between_two_points_of_the_grid),
        (Wrong::RoundsHalfToEven, rounding_in_the_message),
        (Wrong::RoundsDown, rounding_in_the_message),
        (Wrong::DoesNotWrap, the_position_wraps_in_the_message_only),
        (Wrong::IntegratesBetweenCalls, how_often_it_is_called_changes_nothing),
        (Wrong::IgnoresItsNode, the_node_id),
        (Wrong::NeverReplaces, replace_is_a_setting),
        (Wrong::SilentDoesNotObey, silent),
        (Wrong::SilentIsForgotten, silent),
        (Wrong::GridFromZero, the_grid_begins_at_the_offset),
        (Wrong::KeepsTimeFromZero, a_later_start),
        (Wrong::IgnoresChangesAtTheStart, a_change_at_the_start),
    ];
    for (wrong, rule) in cases {
        assert!(catches(rule, &model(wrong)), "{wrong:?} was not caught");
    }
}
