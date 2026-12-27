//! The record of positions.
//!
//! Every number was worked out by hand from the rules, or, for the bodies that are turned by three angles, with 60 digits in whole numbers of another
//! language; no code of this repository took part. Each rule runs on the product (not built yet), on a small right record of this file, and on wrong
//! ones, of which each must be caught.
//!
//! Ruled on 27 December 2026: the yaw and the roll of an *attached* body are above -180 and up to 180 degrees, its pitch from -90 to 90, because one turn must have one written form:
//! -20 and never 340, 180 and never -180. The angles of a body with a path of its own stay the numbers of the file, also above 360.

use mm_contract::{BodySpec, Moves, PathPoint, Pose, Value, Whole};
use mm_types::{ExactDecimal, Time};
use mm_world::{Bodies, NotYet, PositionSource, read_path};

const S: u64 = 1_000_000_000;

fn t(ns: u64) -> Time {
    Time::new(ns).unwrap()
}

/// Metres or degrees as text, in whole billionths.
fn nano(text: &str) -> i64 {
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    assert!(part.len() <= 9);
    format!("{whole}{part:0<9}").parse().unwrap()
}

/// Whole nanometres, whole billionths of a degree.
fn raw(place: [i64; 3], turned: [i64; 3]) -> Pose {
    let whole = |n: i64| Whole::try_from(n).unwrap();
    Pose::new(place.map(whole), turned.map(whole))
}

fn pose(place: [&str; 3], turned: [&str; 3]) -> Pose {
    raw(place.map(nano), turned.map(nano))
}

fn at_place(place: [&str; 3]) -> Pose {
    pose(place, ["0"; 3])
}

fn moving(name: &str, points: &[(u64, Pose)]) -> BodySpec {
    let mut body = BodySpec::new(name, at_place(["1", "2", "3"]));
    body.moves = Moves::Path { by: "mover".into(), points: points.iter().map(|(at, p)| PathPoint::new(t(*at), *p)).collect() };
    body
}

fn attached(name: &str, to: &str, place: Pose) -> BodySpec {
    let mut body = BodySpec::new(name, place);
    body.attached_to = Some(to.into());
    body
}

/// What the rules ask: the record of the product, or one of the tests.
trait Record {
    fn at(&self, name: &str, t: Time) -> Result<Pose, String>;
    fn corners(&self) -> Vec<Time>;
    fn value(&self, name: &str, value: &str, t: Time) -> Result<Option<Value>, String>;
}

type Make<'m> = &'m dyn Fn(&[BodySpec]) -> Result<Box<dyn Record>, String>;
type Rule = fn(Make);

// ---- the rules -------------------------------------------------------------------------------------------------------------------------

/// `p0 + (p1 - p0) · (t - t0) / (t1 - t0)`, rounded **down**. 10 nm in 3 s, asked 1 s and 2 s after the first point: 3.33 and 6.67. Downwards from 0:
/// -3.33 is -4. From 10 to 0: 6.67 is 6; who cuts the difference gets 7. From -10 to 0: -6.67 is -7; who cuts the sum gets -6.
fn rounded_down(make: Make) {
    let line = |from, to| {
        let bodies = make(&[moving("b", &[(S, raw([from; 3], [from; 3])), (4 * S, raw([to; 3], [to; 3]))])]).unwrap();
        [1, 2, 3, 4].map(|s| bodies.at("b", t(s * S)).unwrap())
    };
    for (from, to, seen) in [(0, 10, [0, 3, 6, 10]), (0, -10, [0, -4, -7, -10]), (10, 0, [10, 6, 3, 0]), (-10, 0, [-10, -7, -4, 0])] {
        assert_eq!(line(from, to), seen.map(|n| raw([n; 3], [n; 3])), "from {from} to {to}");
    }
}

/// The product does not fit into 64 bits: 9,000,000,000,000,000 nm · 4,500,000,000,000 ns. Half of the time is half of the way.
fn large_numbers(make: Make) {
    let far = 9_000_000_000_000_000;
    let bodies = make(&[moving("b", &[(0, raw([0; 3], [0; 3])), (9000 * S, raw([far, -far, 0], [0; 3]))])]).unwrap();
    assert_eq!(bodies.at("b", t(4500 * S)), Ok(raw([far / 2, -far / 2, 0], [0; 3])));
}

/// Before the first line the place of the first line, after the last the place of the last. The `place` of the project is not used.
fn before_and_after(make: Make) {
    let (first, last) = (pose(["1", "1", "1"], ["10", "0", "0"]), pose(["2", "1", "1"], ["20", "0", "0"]));
    let bodies = make(&[moving("b", &[(5 * S, first), (6 * S, last)])]).unwrap();
    for (at, seen) in [(0, first), (5 * S - 1, first), (5 * S, first), (6 * S, last), (6 * S + 1, last), (9_000_000 * S, last)] {
        assert_eq!(bodies.at("b", t(at)), Ok(seen), "at {at}");
    }
    let one = make(&[moving("b", &[(5 * S, first)])]).unwrap();
    assert_eq!([0, 7 * S].map(|at| one.at("b", t(at))), [Ok(first), Ok(first)]);
}

/// From 350 to 370 degrees turns by 20, from 350 to 10 turns back by 340. The numbers stay as they are, also above 360.
fn angles_go_straight_in_numbers(make: Make) {
    let turn = |from, to| {
        let points = [(0, pose(["0"; 3], [from; 3])), (2 * S, pose(["0"; 3], [to; 3]))];
        make(&[moving("b", &points)]).unwrap().at("b", t(S)).unwrap()
    };
    assert_eq!(turn("350", "370"), pose(["0"; 3], ["360"; 3]));
    assert_eq!(turn("350", "10"), pose(["0"; 3], ["180"; 3]));
}

/// Asked once or a million times, in any order: the same answer. A path that adds up from its last answer loses a part of a nanometre with each
/// question.
fn a_million_questions(make: Make) {
    let points = [(0, raw([0, 5, -7], [0; 3])), (3 * S, raw([1_000_003, -999_983, 11], [77; 3])), (7 * S, raw([-5, 0, 3], [-1; 3]))];
    let bodies = make(&[moving("b", &points)]).unwrap();
    let asked = [S + 1, 2 * S + 7, 6 * S + 123_456_789];
    // 1,000,003 · 1.000000001 / 3 = 333,334.33…, and so on
    let east = |at: u64| if at < 3 * S { floor(1_000_003 * i128::from(at), 3 * S) } else { 1_000_003 + floor(-1_000_008 * i128::from(at - 3 * S), 4 * S) };
    let before = asked.map(|at| bodies.at("b", t(at)).unwrap());
    assert_eq!(before.map(|p| i64::from(p.east)), asked.map(east));
    // 7 and 10^7 + 19 have no common factor with the length, so it jumps through the whole path
    let mut at = 1;
    for _ in 0..1_000_000 {
        at = (at * 7 + 10_000_019) % (7 * S);
        bodies.at("b", t(at)).unwrap();
    }
    assert_eq!(asked.map(|at| bodies.at("b", t(at)).unwrap()), before);
}

fn floor(product: i128, by: u64) -> i64 {
    product.div_euclid(i128::from(by)) as i64
}

/// Three examples. The carrier at (10, 20, 0) m:
///
/// - yaw 30°, attached at (2, 0, 0): (10 + 2 cos 30°, 20 + 2 sin 30°, 0) = (11.732050808, 21, 0).
/// - yaw 90°, pitch 90°, attached at (1, 0, 0.5): the nose points down, and what was above points to the front: (10, 20.5, -1).
/// - direction: yaw 90°, roll 90°, attached with pitch 45°: yaw 135°, pitch 0°, roll 90°.
fn the_examples_of_the_design(make: Make) {
    let carried = |turned, place, own| {
        let bodies = make(&[BodySpec::new("base", pose(["10", "20", "0"], turned)), attached("arm", "base", pose(place, own))]).unwrap();
        bodies.at("arm", t(0)).unwrap()
    };
    same(carried(["30", "0", "0"], ["2", "0", "0"], ["0"; 3]), ["11.732050808", "21", "0"], ["30", "0", "0"]);
    same(carried(["90", "90", "0"], ["1", "0", "0.5"], ["0"; 3]), ["10", "20.5", "-1"], ["90", "90", "0"]);
    same(carried(["90", "0", "90"], ["0"; 3], ["0", "45", "0"]), ["10", "20", "0"], ["135", "0", "90"]);
}

#[track_caller]
fn same(seen: Pose, place: [&str; 3], turned: [&str; 3]) {
    assert_eq!([seen.east, seen.north, seen.up].map(i64::from), place.map(nano), "the place");
    assert_eq!([seen.yaw, seen.pitch, seen.roll].map(i64::from), turned.map(nano), "the direction");
}

/// All three angles of both, worked out with 60 digits (`turn.mjs` of the hand calculations: a product of three turns, yaw · pitch · roll):
///
/// - (11.52002575585, 20.03573276800, 4.28010773664) m, turned by -20.56468174539, 52.86213008994, 37.07104481144;
/// - below zero: (-10.67870140835, -17.63087427311, -6.18283882608) m; its carrier has more than a full turn.
///
/// No digit after the ninth is near a half, so a right calculation with 60 bits cannot round to the other side.
fn all_three_angles(make: Make) {
    let base = |place, turned| BodySpec::new("base", pose(place, turned));
    let arm = attached("arm", "base", pose(["1.5", "-0.7", "0.3"], ["-50", "10", "25"]));
    let bodies = make(&[base(["10", "20", "5"], ["30", "20", "40"]), arm]).unwrap();
    same(bodies.at("arm", t(0)).unwrap(), ["11.520025756", "20.035732768", "4.280107737"], ["-20.564681745", "52.86213009", "37.071044811"]);
    let arm = attached("arm", "base", pose(["-1.5", "2.25", "-0.4"], ["0"; 3]));
    let bodies = make(&[base(["-10", "-20", "-5"], ["220", "-35", "-160"]), arm]).unwrap();
    same(bodies.at("arm", t(0)).unwrap(), ["-10.678701408", "-17.630874273", "-6.182838826"], ["-140", "-35", "-160"]);
}

/// To the nearest nanometre, the same above and below zero: 2 cos 30° = 1.7320508076 m.
fn to_the_nearest_nanometre(make: Make) {
    for (place, seen) in [("2", ["1.732050808", "1", "0"]), ("-2", ["-1.732050808", "-1", "0"])] {
        let bodies = make(&[BodySpec::new("base", pose(["0"; 3], ["30", "0", "0"])), attached("arm", "base", at_place([place, "0", "0"]))]).unwrap();
        same(bodies.at("arm", t(0)).unwrap(), seen, ["30", "0", "0"]);
    }
}

/// With the nose straight down or up, yaw and roll turn around the same axis. The roll is 0 by agreement, and the yaw has the whole turn: 30 - 20 with
/// the nose down, 30 + 20 with the nose up.
fn straight_down_and_up(make: Make) {
    for (pitch, yaw) in [("90", "10"), ("-90", "50")] {
        let bodies = make(&[BodySpec::new("base", pose(["0"; 3], ["30", pitch, "20"])), attached("arm", "base", at_place(["0"; 3]))]).unwrap();
        same(bodies.at("arm", t(0)).unwrap(), ["0"; 3], [yaw, pitch, "0"]);
    }
}

/// A body on a body on a body, and the first one moves. Carrier at (t, 0, 0) m with yaw 90°; the arm at (1, 0, 0) on it with yaw 90° more: (t, 1, 0),
/// yaw 180°; the tool at (0, 2, 0) on the arm: (t, 1 - 2, 0).
fn carried_by_one_that_is_carried(make: Make) {
    let way = [(0, pose(["0"; 3], ["90", "0", "0"])), (10 * S, pose(["10", "0", "0"], ["90", "0", "0"]))];
    let arm = attached("arm", "base", pose(["1", "0", "0"], ["90", "0", "0"]));
    // The names are not in the order of the carriers
    let bodies = make(&[attached("a-tool", "arm", at_place(["0", "2", "0"])), arm, moving("base", &way)]).unwrap();
    for (at, east) in [(0, "0"), (4 * S, "4"), (20 * S, "10")] {
        same(bodies.at("arm", t(at)).unwrap(), [east, "1", "0"], ["180", "0", "0"]);
        same(bodies.at("a-tool", t(at)).unwrap(), [east, "-1", "0"], ["180", "0", "0"]);
    }
}

fn metres(text: &str) -> Result<Option<Value>, String> {
    Ok(Some(Value::Decimal(ExactDecimal::parse(text).unwrap())))
}

fn number(n: f64) -> Result<Option<Value>, String> {
    Ok(Some(Value::try_from(n).unwrap()))
}

/// The values for tests. The path is at (0, 0, 0) at 10 s, (3, 4, 0) at 20 s, (3, 4, 12) at 30 s and still there at 40 s: 5 m, then 12 m, then none.
/// `speed` is that of the piece that begins at `t` or before it, so at a corner the new one counts. Before the first point and from the last one on the
/// body stands.
fn values(make: Make) {
    let points = [(10 * S, ["0", "0", "0"]), (20 * S, ["3", "4", "0"]), (30 * S, ["3", "4", "12"]), (40 * S, ["3", "4", "12"])].map(|(at, p)| (at, at_place(p)));
    let bodies = make(&[moving("b", &points), attached("on", "b", at_place(["0", "0", "1"])), BodySpec::new("still", at_place(["-1.5", "0", "0.000000001"]))]).unwrap();
    let speeds = [(0, 0.0, 0.0), (10, 0.5, 0.0), (15, 0.5, 2.5), (20, 1.2, 5.0), (25, 1.2, 11.0), (30, 0.0, 17.0), (40, 0.0, 17.0), (99, 0.0, 17.0)];
    for (at, speed, moved) in speeds {
        for body in ["b", "on"] {
            assert_eq!(bodies.value(body, "speed", t(at * S)), number(speed), "the speed of {body} at {at} s");
            assert_eq!(bodies.value(body, "moved", t(at * S)), number(moved), "the way of {body} at {at} s");
        }
    }
    assert_eq!(bodies.value("b", "east", t(15 * S)), metres("1.5"));
    assert_eq!(bodies.value("b", "north", t(15 * S)), metres("2"));
    assert_eq!(bodies.value("on", "height", t(25 * S)), metres("7"), "its own place counts here");
    for (what, seen) in [("east", metres("-1.5")), ("height", metres("0.000000001")), ("speed", number(0.0)), ("moved", number(0.0))] {
        assert_eq!(bodies.value("still", what, t(S)), seen, "{what}");
    }
    assert_eq!(bodies.value("still", "colour", t(S)), Ok(None));
    assert!(bodies.value("nobody", "east", t(S)).is_err());
    assert!(bodies.at("nobody", t(S)).is_err());
}

/// The corners of all bodies: sorted, each moment once.
fn corners(make: Make) {
    let path = |name, moments: &[u64]| moving(name, &moments.iter().map(|at| (at * S, at_place([if at % 2 == 0 { "0" } else { "1" }, "0", "0"]))).collect::<Vec<_>>());
    let bodies = make(&[path("b", &[2, 5, 9]), path("a", &[1, 5, 8]), BodySpec::new("still", at_place(["0"; 3]))]).unwrap();
    assert_eq!(bodies.corners(), [1, 2, 5, 8, 9].map(|s| t(s * S)));
    assert_eq!(make(&[BodySpec::new("still", at_place(["0"; 3]))]).unwrap().corners(), []);
}

/// Bodies that do not hold together are refused, and never followed for ever.
fn bad_bodies(make: Make) {
    let still = |name| BodySpec::new(name, at_place(["0"; 3]));
    let on = |name, to| attached(name, to, at_place(["0"; 3]));
    let cases = [
        ("a name twice", vec![still("a"), still("a")]),
        ("no such carrier", vec![on("a", "b")]),
        ("carried by itself", vec![on("a", "a")]),
        ("a circle", vec![on("a", "b"), on("b", "c"), on("c", "a")]),
        ("a path without a point", vec![moving("a", &[])]),
        ("a moment twice", vec![moving("a", &[(S, at_place(["0"; 3])), (S, at_place(["1"; 3]))])]),
        ("back in time", vec![moving("a", &[(2 * S, at_place(["0"; 3])), (S, at_place(["1"; 3]))])]),
    ];
    for (what, bodies) in cases {
        assert!(make(&bodies).is_err(), "{what}");
    }
}

// ---- a source that does not know yet: the trait alone -----------------------------------------------------------------------------------

/// Knows only what it was told so far, as the source of milestone 10. `Bodies` cannot take one yet: that constructor comes with
/// milestone 10, its first user, because a constructor without a user would be a guess (ruled on 27 December 2026).
struct Told(Vec<(Time, Pose)>);

impl PositionSource for Told {
    fn pose(&self, t: Time) -> Result<Pose, NotYet> {
        self.0.iter().rfind(|(at, _)| *at <= t).filter(|_| self.0.last().unwrap().0 >= t).map(|(_, pose)| *pose).ok_or(NotYet)
    }
}

/// Such a source can be written with the interface as it is; it knows no way and no corners unless it says so.
#[test]
fn a_source_can_say_not_yet() {
    let here = at_place(["1", "2", "3"]);
    let source: Box<dyn PositionSource> = Box::new(Told(vec![(t(0), here), (t(S), here)]));
    assert_eq!((source.pose(t(S)), source.pose(t(S + 1))), (Ok(here), Err(NotYet)));
    assert_eq!((source.way(t(S)), source.corners()), (None, vec![]));
}

// ---- the file --------------------------------------------------------------------------------------------------------------------------

/// Seven columns: time in s; east, north, up in m; yaw, pitch, roll in degrees. Exact: no number goes through a floating number.
fn a_path_file(read: Read) {
    let text = "0,0,0,0,0,0,0\n1.5,1.000000001,-2.5,3,350,-10.25,0.000000001\n2.000000001,9000000,0,0,370,0,0\n";
    let expected = [
        (0, pose(["0"; 3], ["0"; 3])),
        (1_500_000_000, pose(["1.000000001", "-2.5", "3"], ["350", "-10.25", "0.000000001"])),
        (2_000_000_001, pose(["9000000", "0", "0"], ["370", "0", "0"])),
    ];
    assert_eq!(read(text), Ok(expected.map(|(at, p)| PathPoint::new(t(at), p)).to_vec()));
    assert_eq!(read(text.trim_end()), read(text), "the last line may end without a line end");
}

/// What is allowed in a path file: spaces and tabs around a number, a line end of Windows, and empty lines. An empty line counts for the number of the
/// line and not for the limit.
fn a_path_file_as_it_is_written(read: Read) {
    let plain = read("0,0,0,0,0,0,0\n1,2.5,-3,0,90,0,0\n");
    assert!(plain.is_ok());
    for (what, text) in [
        ("spaces and tabs", " 0, 0,0\t,0,0,0,0 \n1 ,\t2.5, -3 ,0,90,0,0\n"),
        ("the line end of Windows", "0,0,0,0,0,0,0\r\n1,2.5,-3,0,90,0,0\r\n"),
        ("empty lines", "\n0,0,0,0,0,0,0\n\n\r\n1,2.5,-3,0,90,0,0\n\n"),
    ] {
        assert_eq!(read(text), plain, "{what}");
    }
    assert_eq!(read("\n0,0,0,0,0,0,0\n\nnorth\n").map(|_| ()), Err(Some(4)));
    assert_eq!(read("\n\n").map(|_| ()), Err(None), "no point at all");
    let many: String = (0..100_000).map(|k| format!("{k},0,0,0,0,0,0\n\n")).collect();
    assert_eq!(read(&many).map(|p| p.len()), Ok(100_000));
}

/// Refused, with the number of the line, counted from 1.
fn a_bad_path_file(read: Read) {
    let good = "0,0,0,0,0,0,0\n1,0,0,0,0,0,0\n";
    let long = format!("2,0,0,0,0,0,{}", "0".repeat(1100));
    for (what, line) in [
        ("a time that does not rise", "1,0,0,0,0,0,0"),
        ("a time that falls back", "0.5,0,0,0,0,0,0"),
        ("a time below zero", "-1,0,0,0,0,0,0"),
        ("six columns", "2,0,0,0,0,0"),
        ("eight columns", "2,0,0,0,0,0,0,0"),
        ("a word", "2,0,north,0,0,0,0"),
        ("a comment", "# the second part"),
        ("a comment behind the numbers", "2,0,0,0,0,0,0 # here"),
        ("an exponent", "2,1e3,0,0,0,0,0"),
        ("ten digits after the point", "2,0.0000000001,0,0,0,0,0"),
        ("ten digits after the point, the last one 0", "2,0.1000000000,0,0,0,0,0"),
        ("a space inside a number", "2,1 000,0,0,0,0,0"),
        ("semicolons", "2;0;0;0;0;0;0"),
        ("no number", "2,0,,0,0,0,0"),
        ("not a number", "2,nan,0,0,0,0,0"),
        ("no end", "2,inf,0,0,0,0,0"),
        ("more than 2^53 nm", "2,9007200,0,0,0,0,0"),
        ("far too large", "2,1e300,0,0,0,0,0"),
        ("a time after the last possible one", "9007200,0,0,0,0,0,0"),
        ("a line of more than 1024 bytes", &long),
    ] {
        let said = read(&format!("{good}{line}\n3,0,0,0,0,0,0\n"));
        assert_eq!(said.map(|_| ()), Err(Some(3)), "{what}");
    }
    assert_eq!(read("").map(|_| ()), Err(None), "no point at all");
    assert_eq!(read(&format!("t,east,north,up,yaw,pitch,roll\n{good}")).map(|_| ()), Err(Some(1)), "a header line");
}

/// At most 100,000 lines.
fn the_longest_path(read: Read) {
    let mut text: String = (0..100_000).map(|k| format!("{k},0,0,0,0,0,0\n")).collect();
    assert_eq!(read(&text).map(|p| p.len()), Ok(100_000));
    text += "100000,0,0,0,0,0,0\n";
    assert!(read(&text).is_err());
}

/// The error is the number of the line.
type Read = fn(&str) -> Result<Vec<PathPoint>, Option<usize>>;

// ---- the product -----------------------------------------------------------------------------------------------------------------------

mod product {
    use super::*;

    impl Record for Bodies {
        fn at(&self, name: &str, t: Time) -> Result<Pose, String> {
            Bodies::at(self, name, t).map_err(|e| e.to_string())
        }
        fn corners(&self) -> Vec<Time> {
            Bodies::corners(self)
        }
        fn value(&self, name: &str, value: &str, t: Time) -> Result<Option<Value>, String> {
            Bodies::value(self, name, value, t).map_err(|e| e.to_string())
        }
    }

    fn real(bodies: &[BodySpec]) -> Result<Box<dyn Record>, String> {
        Bodies::new(bodies).map(|b| Box::new(b) as Box<dyn Record>).map_err(|e| e.to_string())
    }

    fn read(text: &str) -> Result<Vec<PathPoint>, Option<usize>> {
        read_path(text).map_err(|bad| {
            assert!(!bad.why.is_empty());
            bad.line
        })
    }

    #[test]
    #[ignore = "waits for W6"]
    fn rounded_down() {
        super::rounded_down(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn large_numbers() {
        super::large_numbers(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn before_and_after() {
        super::before_and_after(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn angles_go_straight_in_numbers() {
        super::angles_go_straight_in_numbers(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn a_million_questions() {
        super::a_million_questions(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn the_examples_of_the_design() {
        super::the_examples_of_the_design(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn all_three_angles() {
        super::all_three_angles(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn to_the_nearest_nanometre() {
        super::to_the_nearest_nanometre(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn straight_down_and_up() {
        super::straight_down_and_up(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn carried_by_one_that_is_carried() {
        super::carried_by_one_that_is_carried(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn values() {
        super::values(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn corners() {
        super::corners(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn bad_bodies() {
        super::bad_bodies(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn a_path_file() {
        super::a_path_file(read);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn a_bad_path_file() {
        super::a_bad_path_file(read);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn a_path_file_as_it_is_written() {
        super::a_path_file_as_it_is_written(read);
    }
    /// Whoever writes a header line is told what is wrong.
    #[test]
    #[ignore = "waits for W6"]
    fn the_sentence_about_a_header_line() {
        let bad = read_path("t,east,north,up,yaw,pitch,roll\n0,0,0,0,0,0,0\n").unwrap_err();
        assert!(bad.why.contains("the file has no header line; begin with the first point"), "{bad}");
    }
    #[test]
    #[ignore = "waits for W6"]
    fn the_longest_path() {
        super::the_longest_path(read);
    }
}

// ---- the controls ----------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    CutsTheDifference,
    CutsTheSum,
    RoundsToTheNearest,
    SixtyFourBits,
    StandsAtThePlaceBefore,
    ShortestWayRound,
    AddsUp,
    RollAndYawExchanged,
    PitchUp,
    TurnsInTheOtherOrder,
    PlaceIsNotTurned,
    CutsTheTurnedPlace,
    AddsTheAngles,
    KeepsTheRoll,
    OneCarrierOnly,
    SpeedOfThePieceBefore,
    OwnSpeed,
    CornersOfEachBody,
    TakesEveryBody,
    AnglesFromZero,
    HalfATurnBelowZero,
}

/// A small record for the tests. The turned places go through floating numbers of 64 bits, which is good enough for these cases and not for the
/// product: another PC may give another last digit.
struct Model {
    wrong: Wrong,
    bodies: Vec<BodySpec>,
    /// Only for the wrong one that adds up: the last question and its answer.
    last: std::sync::Mutex<Option<(u64, [f64; 6])>>,
}

fn numbers(p: &Pose) -> [i64; 6] {
    [p.east, p.north, p.up, p.yaw, p.pitch, p.roll].map(i64::from)
}

fn of(n: [i64; 6]) -> Pose {
    raw([n[0], n[1], n[2]], [n[3], n[4], n[5]])
}

type Matrix = [[f64; 3]; 3];

fn product(a: &Matrix, b: &Matrix) -> Matrix {
    [0, 1, 2].map(|i| [0, 1, 2].map(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

impl Model {
    fn between(&self, from: i64, to: i64, since: u64, long: u64) -> i64 {
        let whole = i128::from(to - from) * i128::from(since);
        let long = i128::from(long);
        match self.wrong {
            Wrong::CutsTheDifference => from + (whole / long) as i64,
            Wrong::CutsTheSum => ((i128::from(from) * long + whole) / long) as i64,
            Wrong::RoundsToTheNearest => from + (whole * 2 + long).div_euclid(long * 2) as i64,
            Wrong::SixtyFourBits => from + (to - from).wrapping_mul(since as i64).div_euclid(long as i64),
            _ => from + whole.div_euclid(long) as i64,
        }
    }

    fn own(&self, body: &BodySpec, at: u64) -> Pose {
        let Moves::Path { points, .. } = &body.moves else { return body.place };
        let first = &points[0];
        if at < first.at.ns() {
            return if self.wrong == Wrong::StandsAtThePlaceBefore { body.place } else { first.pose };
        }
        let k = points.iter().rposition(|p| p.at.ns() <= at).unwrap();
        let Some(next) = points.get(k + 1) else { return points[k].pose };
        let (a, mut b) = (numbers(&points[k].pose), numbers(&next.pose));
        if self.wrong == Wrong::ShortestWayRound {
            let full = 360 * S as i64;
            (3..6).for_each(|i| b[i] = a[i] + (b[i] - a[i] + full / 2).rem_euclid(full) - full / 2);
        }
        let (since, long) = (at - points[k].at.ns(), next.at.ns() - points[k].at.ns());
        if self.wrong == Wrong::AddsUp {
            let mut last = self.last.lock().unwrap();
            let (from, value) = last.unwrap_or((points[k].at.ns(), a.map(|n| n as f64)));
            let value = [0, 1, 2, 3, 4, 5].map(|i| (value[i] + (b[i] - a[i]) as f64 * (at as f64 - from as f64) / long as f64).floor());
            *last = Some((at, value));
            return of(value.map(|n| n as i64));
        }
        of([0, 1, 2, 3, 4, 5].map(|i| self.between(a[i], b[i], since, long)))
    }

    fn turn(&self, p: &Pose) -> Matrix {
        let [.., yaw, pitch, roll] = numbers(p).map(|n| (n as f64 / 1e9).to_radians());
        let (yaw, roll) = if self.wrong == Wrong::RollAndYawExchanged { (roll, yaw) } else { (yaw, roll) };
        let pitch = if self.wrong == Wrong::PitchUp { -pitch } else { pitch };
        let (sy, cy) = yaw.sin_cos();
        let (sp, cp) = pitch.sin_cos();
        let (sr, cr) = roll.sin_cos();
        let z = [[cy, -sy, 0.0], [sy, cy, 0.0], [0.0, 0.0, 1.0]];
        let y = [[cp, 0.0, sp], [0.0, 1.0, 0.0], [-sp, 0.0, cp]];
        let x = [[1.0, 0.0, 0.0], [0.0, cr, -sr], [0.0, sr, cr]];
        if self.wrong == Wrong::TurnsInTheOtherOrder { product(&product(&x, &y), &z) } else { product(&product(&z, &y), &x) }
    }

    fn carried(&self, carrier: &Pose, place: &Pose) -> Pose {
        let m = self.turn(carrier);
        let (c, p) = (numbers(carrier), numbers(place));
        let turned = [0, 1, 2].map(|i| {
            let way: f64 = if self.wrong == Wrong::PlaceIsNotTurned { p[i] as f64 } else { (0..3).map(|k| m[i][k] * p[k] as f64).sum() };
            // 2 cos 60 is a hair below 1 here, so a cut needs a little help
            c[i] + if self.wrong == Wrong::CutsTheTurnedPlace { (way + way.signum() * 1e-3).trunc() } else { way.round() } as i64
        });
        if self.wrong == Wrong::AddsTheAngles {
            return raw(turned, [c[3] + p[3], c[4] + p[4], c[5] + p[5]]);
        }
        let d = product(&m, &self.turn(place));
        let straight = d[0][0].hypot(d[1][0]) < 1e-12;
        let (yaw, roll) = match (straight, self.wrong == Wrong::KeepsTheRoll) {
            (false, _) => (d[1][0].atan2(d[0][0]), d[2][1].atan2(d[2][2])),
            (true, false) => ((-d[0][1]).atan2(d[1][1]), 0.0),
            (true, true) => ((c[3] as f64 / 1e9).to_radians(), (c[5] as f64 / 1e9).to_radians()),
        };
        let pitch = (-d[2][0]).atan2(d[0][0].hypot(d[1][0]));
        let half = 180 * S as i64;
        let turn = |n: i64| match self.wrong {
            Wrong::AnglesFromZero => n.rem_euclid(2 * half),
            Wrong::HalfATurnBelowZero if n == half => -half,
            // A hair below 180 may come out as -180
            _ if n == -half => half,
            _ => n,
        };
        let [yaw, pitch, roll] = [yaw, pitch, roll].map(|r| (r.to_degrees() * 1e9).round() as i64);
        raw(turned, [turn(yaw), pitch, turn(roll)])
    }

    fn body(&self, name: &str) -> Result<&BodySpec, String> {
        self.bodies.iter().find(|b| b.name == name).ok_or(format!("no {name}"))
    }

    /// The pieces that begin at `at` or before, each with its length in m, and how much of it is done.
    fn way(&self, body: &BodySpec, at: u64) -> (f64, f64) {
        let Moves::Path { points, .. } = &body.moves else { return (0.0, 0.0) };
        let (mut speed, mut way) = (0.0, 0.0);
        for pair in points.windows(2) {
            let (a, b) = (numbers(&pair[0].pose), numbers(&pair[1].pose));
            let length = (0..3).map(|i| ((b[i] - a[i]) as f64).powi(2)).sum::<f64>().sqrt();
            let (from, to) = (pair[0].at.ns(), pair[1].at.ns());
            if at > from || (at == from && self.wrong != Wrong::SpeedOfThePieceBefore) {
                let still = at > to || (at == to && self.wrong != Wrong::SpeedOfThePieceBefore);
                speed = if still { 0.0 } else { length / (to - from) as f64 };
                way += length * (at.min(to) - from) as f64 / (to - from) as f64;
            }
        }
        (speed, way / 1e9)
    }
}

impl Record for Model {
    fn at(&self, name: &str, at: Time) -> Result<Pose, String> {
        let body = self.body(name)?;
        let own = self.own(body, at.ns());
        let Some(carrier) = &body.attached_to else { return Ok(own) };
        let carrier = if self.wrong == Wrong::OneCarrierOnly { self.own(self.body(carrier)?, at.ns()) } else { self.at(carrier, at)? };
        Ok(self.carried(&carrier, &own))
    }

    fn corners(&self) -> Vec<Time> {
        let mut all: Vec<Time> = self.bodies.iter().flat_map(|b| if let Moves::Path { points, .. } = &b.moves { points.iter().map(|p| p.at).collect() } else { vec![] }).collect();
        if self.wrong != Wrong::CornersOfEachBody {
            all.sort_unstable();
            all.dedup();
        }
        all
    }

    fn value(&self, name: &str, value: &str, at: Time) -> Result<Option<Value>, String> {
        let pose = numbers(&self.at(name, at)?);
        let mut body = self.body(name)?;
        while let (Some(carrier), false) = (&body.attached_to, self.wrong == Wrong::OwnSpeed) {
            body = self.body(carrier)?;
        }
        let (speed, way) = self.way(body, at.ns());
        let metre = |n: i64| metres(&format!("{}{}.{:09}", if n < 0 { "-" } else { "" }, n.abs() / S as i64, n.abs() % S as i64));
        match value {
            "east" => metre(pose[0]),
            "north" => metre(pose[1]),
            "height" => metre(pose[2]),
            "speed" => number(speed),
            "moved" => number(way),
            _ => Ok(None),
        }
    }
}

fn model(wrong: Wrong) -> impl Fn(&[BodySpec]) -> Result<Box<dyn Record>, String> {
    move |bodies| {
        let place = |name: &str| bodies.iter().position(|b| b.name == name);
        let good = bodies.iter().enumerate().all(|(i, b)| {
            let mut carriers = std::iter::successors(b.attached_to.clone(), |name| place(name).and_then(|i| bodies[i].attached_to.clone())).take(bodies.len() + 1);
            let path = if let Moves::Path { points, .. } = &b.moves { !points.is_empty() && points.windows(2).all(|w| w[0].at < w[1].at) } else { true };
            path && place(&b.name) == Some(i) && carriers.clone().count() <= bodies.len() && carriers.all(|c| c != b.name && place(&c).is_some())
        });
        if !good && wrong != Wrong::TakesEveryBody {
            return Err("these bodies do not hold together".into());
        }
        Ok(Box::new(Model { wrong, bodies: bodies.to_vec(), last: std::sync::Mutex::new(None) }) as Box<dyn Record>)
    }
}

#[test]
fn a_right_record_passes() {
    let rules: [Rule; 13] = [
        rounded_down,
        large_numbers,
        before_and_after,
        angles_go_straight_in_numbers,
        a_million_questions,
        the_examples_of_the_design,
        all_three_angles,
        to_the_nearest_nanometre,
        straight_down_and_up,
        carried_by_one_that_is_carried,
        values,
        corners,
        bad_bodies,
    ];
    for rule in rules {
        rule(&model(Wrong::Nothing));
    }
}

#[test]
fn every_wrong_record_is_caught() {
    let cases: [(Wrong, Rule); 22] = [
        (Wrong::CutsTheDifference, rounded_down),
        (Wrong::CutsTheSum, rounded_down),
        (Wrong::RoundsToTheNearest, rounded_down),
        (Wrong::SixtyFourBits, large_numbers),
        (Wrong::StandsAtThePlaceBefore, before_and_after),
        (Wrong::ShortestWayRound, angles_go_straight_in_numbers),
        (Wrong::AddsUp, a_million_questions),
        (Wrong::RollAndYawExchanged, the_examples_of_the_design),
        (Wrong::PitchUp, the_examples_of_the_design),
        (Wrong::AddsTheAngles, the_examples_of_the_design),
        (Wrong::PlaceIsNotTurned, the_examples_of_the_design),
        (Wrong::TurnsInTheOtherOrder, all_three_angles),
        (Wrong::RollAndYawExchanged, all_three_angles),
        (Wrong::CutsTheTurnedPlace, to_the_nearest_nanometre),
        (Wrong::KeepsTheRoll, straight_down_and_up),
        (Wrong::OneCarrierOnly, carried_by_one_that_is_carried),
        (Wrong::SpeedOfThePieceBefore, values),
        (Wrong::OwnSpeed, values),
        (Wrong::CornersOfEachBody, corners),
        (Wrong::TakesEveryBody, bad_bodies),
        (Wrong::AnglesFromZero, all_three_angles),
        (Wrong::HalfATurnBelowZero, carried_by_one_that_is_carried),
    ];
    for (wrong, rule) in cases {
        let caught = std::panic::catch_unwind(|| rule(&model(wrong))).is_err();
        assert!(caught, "{wrong:?} was not caught");
    }
}

/// A reader for the tests. `count`: from which number it counts the lines.
fn read_as<const COUNT: usize, const FLOATS: bool, const LAX: bool, const STRICT: bool>(text: &str) -> Result<Vec<PathPoint>, Option<usize>> {
    let mut points: Vec<PathPoint> = vec![];
    for (i, line) in text.lines().enumerate().filter(|(_, line)| STRICT || !line.is_empty()) {
        let bad = Some(i + COUNT);
        let read = |word: &str| {
            let word = if STRICT { word } else { word.trim_matches([' ', '\t']) };
            let good = word.len() < 30
                && word.starts_with(|c: char| c.is_ascii_digit() || c == '-')
                && word.split_once('.').is_none_or(|(_, d)| d.len() <= 9 || LAX)
                && (LAX || word.chars().all(|c| c.is_ascii_digit() || c == '-' || c == '.'));
            let n =
                if FLOATS { (word.parse::<f64>().ok()? as f32 * 1e9) as i64 } else { good.then(|| word.parse::<f64>().ok())?.filter(|n| n.abs() < 1e10).map(|_| nano(word))? };
            (good && n.unsigned_abs() <= 1 << 53).then_some(n)
        };
        let n: Vec<i64> = line.split(',').map(|w| read(w).ok_or(bad)).collect::<Result<_, _>>()?;
        let n: [i64; 7] = n.try_into().map_err(|_| bad)?;
        let at = Time::new(u64::try_from(n[0]).map_err(|_| bad)?).map_err(|_| bad)?;
        if points.last().is_some_and(|p| p.at >= at) && !LAX || points.len() == 100_000 && !LAX {
            return Err(bad);
        }
        points.push(PathPoint::new(at, raw([n[1], n[2], n[3]], [n[4], n[5], n[6]])));
    }
    if points.is_empty() { Err(None) } else { Ok(points) }
}

#[test]
fn a_right_reader_passes_and_every_wrong_one_is_caught() {
    for rule in [a_path_file, a_path_file_as_it_is_written, a_bad_path_file, the_longest_path] {
        rule(read_as::<1, false, false, false>);
    }
    let caught = |rule: fn(Read), read: Read| std::panic::catch_unwind(|| rule(read)).is_err();
    assert!(caught(a_path_file, read_as::<1, true, false, false>), "through floating numbers");
    assert!(caught(a_bad_path_file, read_as::<0, false, false, false>), "counts from 0");
    assert!(caught(a_bad_path_file, read_as::<1, false, true, false>), "takes every time");
    assert!(caught(a_path_file_as_it_is_written, read_as::<1, false, false, true>), "refuses spaces and empty lines");
    assert!(caught(the_longest_path, read_as::<1, false, true, false>), "has no limit");
}
