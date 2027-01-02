//! The results of tests. The source is the documentation of `Judge` and `TestRecord`.
//!
//! Each rule runs on the product (not built yet), on a small right judge of this file, and on wrong ones, of which each must be caught.
//!
//! Ruled on 27 December 2026: with `change` the `value` of a result is the difference; a floating number counts as the
//! shortest decimal that reads back to it; a run that ended early keeps what was certain already, and `at_end` has one look or none.
//!
//! Ruled on 2 January 2027: with `change` the look at the start of `during` only gives the beginning and does not count as a look; of several tests with
//! one name, a test that needs this name needs all of them.

use mm_contract::*;
use mm_scenario::{Judge, ScriptSaid, TestOutcome, Values};
use mm_types::{Count, ExactDecimal, Time};
use std::cmp::Ordering;

const S: u64 = 1_000_000_000;

fn t(ns: u64) -> Time {
    Time::new(ns).unwrap()
}

fn dec(text: &str) -> Value {
    Value::Decimal(ExactDecimal::parse(text).unwrap())
}

fn whole(n: i64) -> Value {
    Value::try_from(n).unwrap()
}

fn number(n: f64) -> Value {
    Value::try_from(n).unwrap()
}

/// The output `level` of the part `tank`: what most of these tests look at.
fn level() -> Looked {
    Looked::Part { part: "tank".into(), output: "level".into() }
}

/// `during` in whole seconds.
fn look(name: &str, is: Compare, must: Must, during: (u64, u64)) -> TestSpec {
    TestSpec::new(name, How::Look { at: level(), is, change: false, during: (t(during.0 * S), t(during.1 * S)), must })
}

fn changed(name: &str, is: Compare, must: Must, during: (u64, u64)) -> TestSpec {
    TestSpec::new(name, How::Look { at: level(), is, change: true, during: (t(during.0 * S), t(during.1 * S)), must })
}

fn needing(mut test: TestSpec, needs: &[&str]) -> TestSpec {
    test.needs = needs.iter().map(|n| n.to_string()).collect();
    test
}

fn script(name: &str) -> TestSpec {
    TestSpec::new(name, How::Script { file: format!("tests/{name}.py") })
}

/// Values as a function of the time in ns.
struct World<'w>(&'w dyn Fn(u64) -> Option<Value>, u64);

impl Values for World<'_> {
    fn value(&self, at: &Looked) -> Option<Value> {
        assert_eq!(*at, level(), "only what the tests name is asked for");
        (self.0)(self.1)
    }
}

trait Judging {
    fn moments(&self) -> Vec<Time>;
    fn look(&mut self, t: Time, now: &dyn Values);
    fn scripts(&self) -> Vec<(String, String)>;
    fn finish(self: Box<Self>, said: Vec<ScriptSaid>) -> Vec<TestOutcome>;
}

type Make<'m> = &'m dyn Fn(Vec<TestSpec>, Time) -> Box<dyn Judging>;
type Rule = fn(Make);

/// A run of 10 s with an instant at each whole second, which really ended at `ended` s. The judge is also called at the moments it asked for.
fn run_until(make: Make, tests: &[TestSpec], ended: u64, said: Vec<ScriptSaid>, world: &dyn Fn(u64) -> Option<Value>) -> Vec<TestOutcome> {
    let mut judge = make(tests.to_vec(), t(10 * S));
    let mut moments: Vec<u64> = (0..=10).map(|s| s * S).chain(judge.moments().iter().map(|m| m.ns())).filter(|m| *m <= ended * S).collect();
    moments.sort_unstable();
    moments.dedup();
    for now in moments {
        judge.look(t(now), &World(world, now));
    }
    let outcomes = judge.finish(said);
    assert_eq!(outcomes.iter().map(|o| &o.record.name).collect::<Vec<_>>(), tests.iter().map(|t| &t.name).collect::<Vec<_>>(), "the order of the tests");
    for o in &outcomes {
        assert!(o.sentence.contains(&o.record.name), "the sentence names the test: {}", o.sentence);
    }
    outcomes
}

fn run(make: Make, tests: &[TestSpec], world: &dyn Fn(u64) -> Option<Value>) -> Vec<TestOutcome> {
    run_until(make, tests, 10, vec![], world)
}

fn results(outcomes: &[TestOutcome]) -> Vec<TestResult> {
    outcomes.iter().map(|o| o.record.result).collect()
}

/// The result, how often it was looked at, the first moment in s, and the value.
type Row = (TestResult, u64, Option<u64>, Option<Value>);

fn row(outcome: &TestOutcome) -> Row {
    let r = &outcome.record;
    (r.result, r.looks.get(), r.first.map(|f| f.ns() / S), r.value.clone())
}

/// The seconds themselves: 0 at 0 s, 7 at 7 s.
fn seconds(now: u64) -> Option<Value> {
    Some(whole((now / S) as i64))
}

use TestResult::{Failed, Invalid, Passed};

// ---- the table of 8.1 ------------------------------------------------------------------------------------------------------------------

/// True at every look in `during`, both ends included. The value is that of the last look; of a failed one the first that was false.
fn always(make: Make) {
    let one = |is, during| row(&run(make, &[look("x", is, Must::Always, during)], &seconds)[0]);
    // 5, 6, 7: three looks. 4 and 8 lie outside and would be false
    assert_eq!(one(Compare::Between(whole(5), whole(7)), (5, 7)), (Passed, 3, None, Some(whole(7))));
    assert_eq!(one(Compare::Below(whole(6)), (5, 8)), (Failed, 4, Some(6), Some(whole(6))), "false at 6, 7 and 8: the first counts");
    // False only at the first moment, and only at the last
    assert_eq!(one(Compare::Above(whole(5)), (5, 7)), (Failed, 3, Some(5), Some(whole(5))));
    assert_eq!(one(Compare::Below(whole(7)), (5, 7)), (Failed, 3, Some(7), Some(whole(7))));
}

/// True once. The value is that of the first time it was true; if it never was, there is no moment, and the value is that of the last look.
fn eventually(make: Make) {
    let one = |is, during| row(&run(make, &[look("x", is, Must::Eventually, during)], &seconds)[0]);
    assert_eq!(one(Compare::Above(whole(5)), (2, 9)), (Passed, 8, Some(6), Some(whole(6))));
    assert_eq!(one(Compare::Equals(whole(4)), (2, 9)), (Passed, 8, Some(4), Some(whole(4))), "it need not stay true");
    assert_eq!(one(Compare::Above(whole(9)), (2, 9)), (Failed, 8, None, Some(whole(9))), "10 comes too late");
    assert_eq!(one(Compare::Below(whole(2)), (2, 9)), (Failed, 8, None, Some(whole(9))), "1 was too early");
}

/// True at the end of `during`, whatever was before. Only that one look decides, so it counts one. No value at the end: invalid, with none, although
/// there were values before.
fn at_end(make: Make) {
    for (is, during, result, value) in [
        (Compare::Equals(whole(8)), (2, 8), Passed, 8),
        (Compare::Below(whole(8)), (2, 8), Failed, 8),
        (Compare::Equals(whole(9)), (2, 8), Failed, 8),
        (Compare::Equals(whole(10)), (0, 10), Passed, 10),
    ] {
        let got = &run(make, &[look("x", is.clone(), Must::AtEnd, during)], &seconds)[0].record;
        assert_eq!((got.result, got.first, got.value.clone()), (result, None, Some(whole(value))), "{is:?}");
        assert_eq!(got.looks.get(), 1, "{is:?}");
    }
    let got = run(make, &[look("x", Compare::AtLeast(whole(0)), Must::AtEnd, (2, 8))], &|now| seconds(now).filter(|_| now < 8 * S));
    assert_eq!((got[0].record.result, got[0].record.looks.get()), (Invalid, 0));
}

/// Nothing to look at: invalid, for each `must`. Moments without a value in between do not count, neither as true nor as false.
fn nothing_to_look_at(make: Make) {
    for must in [Must::Always, Must::Eventually, Must::AtEnd] {
        let none = run(make, &[look("x", Compare::Not(whole(-1)), must, (2, 5))], &|now| (now > 5 * S).then(|| whole(0)));
        assert_eq!(row(&none[0]), (Invalid, 0, None, None), "{must:?}");
    }
    let holes = |now: u64| (now / S % 2 == 1).then(|| whole((now / S) as i64));
    let some = run(make, &[look("x", Compare::Above(whole(0)), Must::Always, (2, 8))], &holes);
    assert_eq!(row(&some[0]), (Passed, 3, None, Some(whole(7))), "at 3, 5 and 7 s");
}

/// It is looked at also between two instants, because the judge says when: at both ends of each `during` and at the end.
fn the_moments(make: Make) {
    let mut test = look("a", Compare::Above(whole(0)), Must::Always, (3, 7));
    let How::Look { during, .. } = &mut test.how else { panic!() };
    *during = (t(3 * S + 5), t(7 * S + 1));
    let tests = [test, look("b", Compare::Above(whole(0)), Must::Always, (2, 10)), look("c", Compare::Above(whole(0)), Must::Always, (0, 2)), script("d")];
    let judge = make(tests.to_vec(), t(10 * S));
    assert_eq!(judge.moments(), [0, 2 * S, 3 * S + 5, 7 * S + 1, 10 * S].map(t));
    assert_eq!(make(vec![script("d")], t(10 * S)).moments(), [t(10 * S)]);
    assert_eq!(run(make, &tests[..1], &seconds)[0].record.looks.get(), 6, "3 s and 5 ns; 4, 5, 6, 7 s; 7 s and 1 ns");
}

// ---- comparing -------------------------------------------------------------------------------------------------------------------------

/// Numbers are compared as numbers, whatever kind they are, and exactly. A floating number counts as the shortest decimal that reads back to it, which is
/// how it is printed: the floating 0.1 holds 0.1000000000000000055…, and it is equal to 0.1 all the same. After that nothing is rounded:
/// 0.1 + 0.2 in floating numbers prints as 0.30000000000000004, and that is above 0.3.
fn numbers_are_numbers(make: Make) {
    use Compare::*;
    let holds = |value: Value, is: Compare| {
        let got = run(make, &[look("x", is, Must::Always, (0, 1))], &|_| Some(value.clone()));
        got[0].record.result == Passed
    };
    for value in [whole(2), dec("2"), dec("2.0"), number(2.0)] {
        for same in [whole(2), dec("2.00"), number(2.0)] {
            let all = [Equals(same.clone()), AtLeast(same.clone()), AtMost(same.clone()), Between(same.clone(), dec("2.5")), Between(dec("1.5"), same.clone())];
            assert_eq!(all.map(|is| holds(value.clone(), is)), [true; 5], "{value:?} is {same:?}");
            assert_eq!([Not(same.clone()), Above(same.clone()), Below(same.clone())].map(|is| holds(value.clone(), is)), [false; 3], "{value:?} is {same:?}");
        }
        assert_eq!(
            [Above(dec("1.999999999")), Below(dec("2.000000001")), AtLeast(whole(3)), AtMost(whole(1)), Between(whole(3), whole(4))].map(|is| holds(value.clone(), is)),
            [true, true, false, false, false]
        );
    }
    assert_eq!([Equals(dec("0.1")), Above(dec("0.1")), Below(dec("0.1"))].map(|is| holds(number(0.1), is)), [true, false, false]);
    assert_eq!([Equals(number(0.1)), Above(number(0.1)), Below(number(0.1))].map(|is| holds(dec("0.1"), is)), [true, false, false]);
    assert_eq!([Equals(dec("0.3")), Above(dec("0.3")), Below(dec("0.3"))].map(|is| holds(number(0.1 + 0.2), is)), [false, true, false]);
    // Two decimals that are one floating number stay two
    assert_eq!([Equals(dec("0.1")), Above(dec("0.1"))].map(|is| holds(dec("0.10000000000000000001"), is)), [false, true]);
    assert_eq!([Equals(dec("0.1000000000000000055")), Below(dec("0.1000000000000000055"))].map(|is| holds(number(0.1), is)), [false, true]);
    assert_eq!([Above(whole(-3)), Below(whole(-3)), Equals(dec("-2.5"))].map(|is| holds(number(-2.5), is)), [true, false, true]);
    assert_eq!([Equals("red".into()), Not("red".into()), Not("blue".into())].map(|is| holds("red".into(), is)), [true, false, true]);
    assert_eq!([Equals(true.into()), Equals(false.into()), Not(false.into())].map(|is| holds(true.into(), is)), [true, false, true]);
}

/// `change`: the difference to the value at the end of the instant `during.0`, both for whole numbers and for others. That moment itself only gives the
/// beginning: it is no look.
fn a_change(make: Make) {
    // 100 at 0 s, 110 at 1 s, ...; stands still from 5 to 7 s at 150
    let world = |now: u64| Some(whole(100 + 10 * [0, 1, 2, 3, 4, 5, 5, 5, 8, 9, 10][(now / S) as usize]));
    let one = |is, must, during| row(&run(make, &[changed("x", is, must, during)], &world)[0]);
    assert_eq!(one(Compare::Equals(whole(0)), Must::Always, (5, 7)), (Passed, 2, None, Some(whole(0))));
    assert_eq!(one(Compare::Equals(whole(0)), Must::Always, (4, 7)), (Failed, 3, Some(5), Some(whole(10))));
    assert_eq!(one(Compare::AtLeast(whole(30)), Must::Eventually, (2, 9)), (Passed, 7, Some(5), Some(whole(30))));
    let exact = |now: u64| Some(dec(&format!("0.{}", now / S)));
    let got = run(make, &[changed("x", Compare::Equals(dec("0.2")), Must::AtEnd, (1, 3))], &exact);
    assert_eq!((got[0].record.result, got[0].record.value.clone()), (Passed, Some(dec("0.2"))), "0.3 - 0.1");
}

/// The difference at the start is always 0, and it says nothing: it neither fulfils a test nor breaks one. A difference of 0 at a later look does.
fn the_start_of_a_change(make: Make) {
    let one = |is, must, during, world: &dyn Fn(u64) -> Option<Value>| row(&run(make, &[changed("x", is, must, during)], world)[0]);
    let zero = || Compare::Equals(whole(0));
    // 1, 2, 3 and 4 more than at the start, at 2, 3, 4 and 5 s
    assert_eq!(one(zero(), Must::Eventually, (1, 5), &seconds), (Failed, 4, None, Some(whole(4))), "0 at the start only");
    assert_eq!(one(Compare::Above(whole(0)), Must::Always, (1, 5), &seconds), (Passed, 4, None, Some(whole(4))), "not above 0 at the start only");
    assert_eq!(one(Compare::Below(whole(0)), Must::Always, (1, 5), &seconds), (Failed, 4, Some(2), Some(whole(1))), "the first false look is a later one");
    // 7 at the start, 9 at 2 and 3 s, and 7 again from 4 s on
    let back = |now: u64| Some(whole(if (2 * S..4 * S).contains(&now) { 9 } else { 7 }));
    assert_eq!(one(zero(), Must::Eventually, (1, 6), &back), (Passed, 5, Some(4), Some(whole(0))));
    assert_eq!(one(Compare::Not(whole(0)), Must::Always, (1, 6), &back), (Failed, 5, Some(4), Some(whole(0))));
    assert_eq!(one(zero(), Must::AtEnd, (1, 6), &back), (Passed, 1, None, Some(whole(0))));
}

/// Nothing to look at after the start: invalid, whatever is asked, with no look and no value. Also if the run ends there.
fn a_change_without_a_later_look(make: Make) {
    let until_three = |now: u64| (now <= 3 * S).then(|| whole(5));
    for must in [Must::Always, Must::Eventually, Must::AtEnd] {
        for is in [Compare::Equals(whole(0)), Compare::Above(whole(0))] {
            let test = changed("x", is.clone(), must, (3, 7));
            assert_eq!(row(&run(make, std::slice::from_ref(&test), &until_three)[0]), (Invalid, 0, None, None), "{must:?} {is:?}");
            assert_eq!(row(&run_until(make, &[test], 3, vec![], &seconds)[0]), (Invalid, 0, None, None), "{must:?} {is:?}, the run ended at the start");
            assert_eq!(row(&run(make, &[changed("x", is, must, (3, 3))], &seconds)[0]), (Invalid, 0, None, None), "{must:?}, the start is the end");
        }
    }
    // One later look is enough
    let hole = |now: u64| (now <= 3 * S || now == 5 * S).then(|| whole((now / S) as i64));
    assert_eq!(row(&run(make, &[changed("x", Compare::Equals(whole(2)), Must::Always, (3, 7))], &hole)[0]), (Passed, 1, None, Some(whole(2))));
}

/// The difference of two floating numbers is that of their decimals: 0.3 - 0.1 is 0.2. Floating arithmetic gives 0.19999999999999998.
fn a_change_of_floating_numbers(make: Make) {
    let world = |now: u64| Some(number([0.0, 0.1, 0.2, 0.3][(now / S).min(3) as usize]));
    let got = run(make, &[changed("x", Compare::Equals(dec("0.2")), Must::AtEnd, (1, 3)), changed("y", Compare::Below(dec("0.2")), Must::AtEnd, (1, 3))], &world);
    assert_eq!(results(&got), [Passed, Failed]);
    // It may be written as a decimal or as a floating number, but it is 0.2
    let value = got[0].record.value.clone().unwrap();
    assert_eq!(compare(Wrong::Nothing, &value, &dec("0.2")), Some(Ordering::Equal), "{value:?}");
}

/// No value at the end of the instant `during.0`: then no look has a value, also if there is one later.
fn a_change_without_a_beginning(make: Make) {
    let world = |now: u64| (now > 3 * S).then(|| whole(1));
    let got = run(make, &[changed("x", Compare::Equals(whole(0)), Must::Always, (3, 7))], &world);
    assert_eq!(row(&got[0]), (Invalid, 0, None, None));
}

// ---- needs -----------------------------------------------------------------------------------------------------------------------------

/// A test counts only if each test that it needs passed. A failed and an invalid one both make it invalid, also over others, whatever it saw itself, and
/// also if the needed one stands behind it in the list.
fn needs(make: Make) {
    let good = |name| look(name, Compare::AtLeast(whole(0)), Must::Always, (0, 10));
    let bad = |name| look(name, Compare::Below(whole(0)), Must::Always, (0, 10));
    let tests = [
        needing(good("a"), &["good"]),
        needing(good("b"), &["bad"]),
        needing(bad("c"), &["bad"]),
        needing(good("d"), &["b"]),
        needing(good("e"), &["good", "bad"]),
        needing(good("f"), &["good", "a"]),
        needing(bad("g"), &["good"]),
        good("good"),
        bad("bad"),
    ];
    let got = run(make, &tests, &seconds);
    assert_eq!(results(&got), [Passed, Invalid, Invalid, Invalid, Invalid, Passed, Failed, Passed, Failed]);
    assert!(got[1].sentence.contains("bad"), "it says which one is missing: {}", got[1].sentence);
}

/// A scenario may have a test with the name of a test of the project. Whoever needs this name needs each of them, wherever they stand.
fn needs_every_test_of_the_name(make: Make) {
    let good = |name| look(name, Compare::AtLeast(whole(0)), Must::Always, (0, 10));
    let bad = |name| look(name, Compare::Below(whole(0)), Must::Always, (0, 10));
    // No value at the end
    let nothing = |name| look(name, Compare::AtLeast(whole(0)), Must::AtEnd, (0, 10));
    let world = |now: u64| seconds(now).filter(|_| now < 10 * S);
    let twins = |a: TestSpec, b: TestSpec| {
        let all = [vec![needing(good("x"), &["twin"]), a.clone(), b.clone()], vec![a.clone(), needing(good("x"), &["twin"]), b.clone()], vec![a, b, needing(good("x"), &["twin"])]];
        all.map(|tests| run(make, &tests, &world).iter().find(|o| o.record.name == "x").unwrap().record.result)
    };
    assert_eq!(twins(good("twin"), good("twin")), [Passed; 3]);
    assert_eq!(twins(good("twin"), bad("twin")), [Invalid; 3]);
    assert_eq!(twins(bad("twin"), good("twin")), [Invalid; 3]);
    assert_eq!(twins(good("twin"), nothing("twin")), [Invalid; 3]);
    assert_eq!(twins(nothing("twin"), good("twin")), [Invalid; 3]);
    assert_eq!(twins(bad("twin"), bad("twin")), [Invalid; 3]);
}

// ---- programs --------------------------------------------------------------------------------------------------------------------------

/// Programs run after the last instant; their results come in the order of `scripts`, between the others in the order of the tests. A missing one is
/// invalid. Another test may need one.
fn programs(make: Make) {
    let all = || look("look", Compare::AtLeast(whole(0)), Must::Always, (0, 10));
    let tests = [script("p"), needing(all(), &["p"]), script("q"), needing(script("r"), &["q"]), script("s"), script("last")];
    let files = make(tests.to_vec(), t(10 * S)).scripts();
    assert_eq!(files, ["p", "q", "r", "s", "last"].map(|n| (n.to_string(), format!("tests/{n}.py"))));
    let said = vec![ScriptSaid::Passed, ScriptSaid::Failed("the tank was empty".into()), ScriptSaid::Passed, ScriptSaid::Invalid("no such file".into())];
    let got = run_until(make, &tests, 10, said, &seconds);
    assert_eq!(results(&got), [Passed, Passed, Failed, Invalid, Invalid, Invalid]);
    assert_eq!(row(&got[0]), (Passed, 0, None, None));
    assert!(got[2].sentence.contains("the tank was empty"), "{}", got[2].sentence);
    assert!(got[4].sentence.contains("no such file"), "{}", got[4].sentence);
}

// ---- a run that ended too early ----------------------------------------------------------------------------------------------------------

/// The run ended at 4 s and not at 10. A result that is certain already stands; everything else whose `during` did not reach its end is invalid, so half
/// of an `always` is no promise. An end at exactly 4 s was seen.
fn a_run_that_ended_early(make: Make) {
    let tests = [
        look("seen", Compare::Equals(whole(2)), Must::Eventually, (1, 9)),
        look("whole", Compare::Below(whole(9)), Must::Always, (1, 4)),
        look("false", Compare::Below(whole(3)), Must::Always, (1, 9)),
        look("later", Compare::AtLeast(whole(0)), Must::Always, (5, 9)),
        look("end", Compare::AtLeast(whole(0)), Must::AtEnd, (1, 9)),
        look("half", Compare::AtLeast(whole(0)), Must::Always, (1, 9)),
        look("not yet", Compare::Above(whole(100)), Must::Eventually, (1, 9)),
        look("never", Compare::Above(whole(100)), Must::Eventually, (1, 4)),
        look("just", Compare::Equals(whole(4)), Must::AtEnd, (1, 4)),
    ];
    let got = run_until(make, &tests, 4, vec![], &seconds);
    assert_eq!(results(&got), [Passed, Passed, Failed, Invalid, Invalid, Invalid, Invalid, Failed, Passed]);
    assert_eq!([&got[4], &got[8]].map(|o| o.record.looks.get()), [0, 1]);
}

// ---- the sentence ----------------------------------------------------------------------------------------------------------------------

/// As in the documentation: "stopped failed: left.velocity was 0.4 rad/s at 5.2 s, and it must equal 0 rad/s". Both values in the unit of the user.
/// 1 rpm is 6 deg/s, so 2.4 deg/s are 0.4 rpm.
fn the_sentence(make: Make) {
    let mut test = look("stopped", Compare::Equals(whole(0)), Must::Always, (5, 10));
    test.unit = Unit::new("rpm", ExactDecimal::parse("6").unwrap());
    let sentence = |value: Value| run(make, std::slice::from_ref(&test), &|now| Some(if now == 6 * S { value.clone() } else { whole(0) })).remove(0).sentence;
    let said = sentence(dec("2.4"));
    for words in ["stopped failed", "tank.level", "0.4 rpm", "at 6 s", "0 rpm"] {
        assert!(said.contains(words), "{words} is not in: {said}");
    }
    // A share of 0.05 is 5 %, and 1.5 ms are 1,500,000
    for (unit, size, value, words) in [("%", "0.01", dec("0.05"), "5 %"), ("ms", "1000000", whole(1_500_000), "1.5 ms")] {
        test.unit = Unit::new(unit, ExactDecimal::parse(size).unwrap());
        let said = run(make, std::slice::from_ref(&test), &|_| Some(value.clone())).remove(0).sentence;
        assert!(said.contains(words), "{words} is not in: {said}");
    }
    // A very small number is not 0, and the sentence must not say so
    test.unit = Unit::new("rpm", ExactDecimal::parse("6").unwrap());
    let said = run(make, std::slice::from_ref(&test), &|_| Some(number(6e-13))).remove(0).sentence;
    assert!(!said.contains("was 0 rpm"), "{said}");
    // Rounded to 15 valid digits, if it does not end before: 1 and 2 in a unit of 3. A floating number is printed as its decimal
    for (size, value, words) in [("3", whole(1), "0.333333333333333 x"), ("3", whole(2), "0.666666666666667 x"), ("1", number(0.1), "was 0.1 x")] {
        test.unit = Unit::new("x", ExactDecimal::parse(size).unwrap());
        let said = run(make, std::slice::from_ref(&test), &|_| Some(value.clone())).remove(0).sentence;
        assert!(said.contains(words), "{words} is not in: {said}");
    }
}

const RULES: [Rule; 16] = [
    always,
    eventually,
    at_end,
    nothing_to_look_at,
    the_moments,
    numbers_are_numbers,
    a_change,
    the_start_of_a_change,
    a_change_of_floating_numbers,
    a_change_without_a_beginning,
    a_change_without_a_later_look,
    needs,
    needs_every_test_of_the_name,
    programs,
    a_run_that_ended_early,
    the_sentence,
];

mod product {
    use super::*;

    impl Judging for Judge {
        fn moments(&self) -> Vec<Time> {
            Judge::moments(self)
        }
        fn look(&mut self, t: Time, now: &dyn Values) {
            Judge::look(self, t, now);
        }
        fn scripts(&self) -> Vec<(String, String)> {
            Judge::scripts(self)
        }
        fn finish(self: Box<Self>, said: Vec<ScriptSaid>) -> Vec<TestOutcome> {
            Judge::finish(*self, said)
        }
    }

    fn real(tests: Vec<TestSpec>, end: Time) -> Box<dyn Judging> {
        Box::new(Judge::new(tests, end))
    }

    #[test]
    #[ignore = "waits for W8a"]
    fn always() {
        super::always(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn eventually() {
        super::eventually(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn at_end() {
        super::at_end(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn nothing_to_look_at() {
        super::nothing_to_look_at(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn the_moments() {
        super::the_moments(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn numbers_are_numbers() {
        super::numbers_are_numbers(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn a_change() {
        super::a_change(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn the_start_of_a_change() {
        super::the_start_of_a_change(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn a_change_of_floating_numbers() {
        super::a_change_of_floating_numbers(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn a_change_without_a_beginning() {
        super::a_change_without_a_beginning(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn a_change_without_a_later_look() {
        super::a_change_without_a_later_look(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn needs() {
        super::needs(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn needs_every_test_of_the_name() {
        super::needs_every_test_of_the_name(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn programs() {
        super::programs(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn a_run_that_ended_early() {
        super::a_run_that_ended_early(&real);
    }
    #[test]
    #[ignore = "waits for W8a"]
    fn the_sentence() {
        super::the_sentence(&real);
    }
}

// ---- the controls ----------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    EndNotIncluded,
    KeepsTheLastFalse,
    EventuallyMustStay,
    AtEndIsEventually,
    NothingIsPassed,
    NothingIsFalse,
    ForgetsTheMoments,
    ThroughFloats,
    KindsDiffer,
    ChangeFromTheFirstValue,
    ChangeToTheLookBefore,
    OnlyFailedNeeds,
    NeedsOnlyBefore,
    MissingProgramPassed,
    EndIsTheLastLook,
    NoUnit,
    RoundsTheSentence,
    WhatAFloatHolds,
    RoundsAFloat,
    FloatingDifference,
    CountsEveryLook,
    HalfIsEnough,
    EarlyIsInvalid,
    AllDigits,
    TwelveDigits,
    TheStartIsALook,
    TheStartIsCounted,
    TheStartIsEnough,
    NoLaterZero,
    NeedsTheFirstOfAName,
    NeedsTheLastOfAName,
    NeedsOneOfAName,
}

#[derive(Default)]
struct Notes {
    begin: Option<Value>,
    before: Option<Value>,
    looks: u64,
    holds: Option<(u64, Value)>,
    fails: Option<(u64, Value)>,
    last: Option<(u64, Value, bool)>,
    /// Of a change, and only for the one that is wrong about it.
    start: Option<(u64, Value)>,
}

struct Model {
    wrong: Wrong,
    tests: Vec<TestSpec>,
    end: Time,
    notes: Vec<Notes>,
    /// The last moment at which it looked.
    until: u64,
}

/// As a fraction: the digits, and a power of ten below them. A floating number is printed as the shortest decimal that reads back to it.
fn fraction(value: &Value) -> Option<(i128, i128)> {
    let text = match value {
        Value::Whole(n) => i64::from(*n).to_string(),
        Value::Decimal(d) => d.to_string(),
        Value::Number(n) => n.get().to_string(),
        _ => return None,
    };
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    Some((format!("{whole}{part}").parse().unwrap(), 10i128.pow(part.len() as u32)))
}

/// What a floating number really holds: it is whole after some doublings. Those of these tests need no more than 60.
fn held(value: &Value) -> Option<(i128, i128)> {
    let Value::Number(_) = value else { return fraction(value) };
    let (mut n, mut below) = (float(value), 1);
    while n.fract() != 0.0 {
        (n, below) = (n * 2.0, below * 2);
    }
    Some((n as i128, below))
}

fn float(value: &Value) -> f64 {
    match value {
        Value::Number(n) => n.get(),
        Value::Whole(n) => i64::from(*n) as f64,
        Value::Decimal(d) => d.to_string().parse().unwrap(),
        _ => panic!("{value:?} is no number"),
    }
}

fn compare(wrong: Wrong, a: &Value, b: &Value) -> Option<Ordering> {
    if wrong == Wrong::KindsDiffer && std::mem::discriminant(a) != std::mem::discriminant(b) {
        return None;
    }
    let read = |v: &Value| match (wrong, v) {
        (Wrong::WhatAFloatHolds, _) => held(v),
        (Wrong::RoundsAFloat, Value::Number(n)) => fraction(&number(format!("{:.14e}", n.get()).parse().unwrap())),
        _ => fraction(v),
    };
    let (Some((n, below)), Some((m, under))) = (read(a), read(b)) else { return (a == b).then_some(Ordering::Equal) };
    if wrong == Wrong::ThroughFloats { float(a).partial_cmp(&float(b)) } else { Some((n * under).cmp(&(m * below))) }
}

fn holds(wrong: Wrong, value: &Value, is: &Compare) -> bool {
    let to = |other: &Value| compare(wrong, value, other);
    match is {
        Compare::Equals(v) => to(v) == Some(Ordering::Equal),
        Compare::Not(v) => to(v) != Some(Ordering::Equal),
        Compare::Above(v) => to(v) == Some(Ordering::Greater),
        Compare::Below(v) => to(v) == Some(Ordering::Less),
        Compare::AtLeast(v) => to(v).is_some_and(Ordering::is_ge),
        Compare::AtMost(v) => to(v).is_some_and(Ordering::is_le),
        Compare::Between(a, b) => to(a).is_some_and(Ordering::is_ge) && to(b).is_some_and(Ordering::is_le),
        _ => panic!(),
    }
}

fn difference(wrong: Wrong, a: &Value, b: &Value) -> Value {
    match (a, b) {
        (Value::Whole(a), Value::Whole(b)) => whole(i64::from(*a) - i64::from(*b)),
        (Value::Number(a), Value::Number(b)) if wrong == Wrong::FloatingDifference => number(a.get() - b.get()),
        _ => {
            let ((n, below), (m, under)) = (fraction(a).unwrap(), fraction(b).unwrap());
            let all = below.max(under);
            let (n, places) = (n * (all / below) - m * (all / under), all.ilog10() as usize);
            dec(&format!("{}{}.{:0places$}", if n < 0 { "-" } else { "" }, n.abs() / all, n.abs() % all))
        }
    }
}

impl Judging for Model {
    fn moments(&self) -> Vec<Time> {
        let ends = self.tests.iter().filter_map(|t| if let How::Look { during, .. } = &t.how { Some([during.0, during.1]) } else { None });
        let mut all: Vec<Time> = ends.flatten().chain([self.end]).collect();
        all.sort_unstable();
        all.dedup();
        if self.wrong == Wrong::ForgetsTheMoments { vec![self.end] } else { all }
    }

    fn look(&mut self, t: Time, now: &dyn Values) {
        self.until = t.ns();
        for (test, note) in self.tests.iter().zip(&mut self.notes) {
            let How::Look { at, is, change, during, .. } = &test.how else { continue };
            if t < during.0 || t > during.1 || (t == during.1 && self.wrong == Wrong::EndNotIncluded) {
                continue;
            }
            let mut value = now.value(at);
            if *change {
                if t == during.0 || (self.wrong == Wrong::ChangeFromTheFirstValue && note.begin.is_none()) {
                    note.begin = value.clone();
                }
                let from =
                    if self.wrong == Wrong::ChangeToTheLookBefore { note.before.replace(value.clone().unwrap_or(whole(0))).or(note.begin.clone()) } else { note.begin.clone() };
                value = value.and_then(|v| Some(difference(self.wrong, &v, &from?)));
            }
            if self.wrong == Wrong::NothingIsFalse && value.is_none() {
                note.fails.get_or_insert((t.ns(), whole(0)));
            }
            let Some(value) = value else { continue };
            if *change && t == during.0 && self.wrong != Wrong::TheStartIsALook {
                note.looks += u64::from(self.wrong == Wrong::TheStartIsCounted);
                if self.wrong == Wrong::TheStartIsEnough {
                    note.start = Some((t.ns(), value));
                }
                continue;
            }
            if *change && self.wrong == Wrong::NoLaterZero && compare(Wrong::Nothing, &value, &whole(0)) == Some(Ordering::Equal) {
                continue;
            }
            let good = holds(self.wrong, &value, is);
            note.looks += 1;
            if good {
                note.holds.get_or_insert((t.ns(), value.clone()));
            } else if note.fails.is_none() || self.wrong == Wrong::KeepsTheLastFalse {
                note.fails = Some((t.ns(), value.clone()));
            }
            note.last = Some((t.ns(), value, good));
        }
    }

    fn scripts(&self) -> Vec<(String, String)> {
        self.tests.iter().filter_map(|t| if let How::Script { file } = &t.how { Some((t.name.clone(), file.clone())) } else { None }).collect()
    }

    fn finish(self: Box<Self>, said: Vec<ScriptSaid>) -> Vec<TestOutcome> {
        let mut said = said.into_iter();
        let mut all: Vec<TestOutcome> = vec![];
        for (test, note) in self.tests.iter().zip(&self.notes) {
            let How::Look { is, during, must, .. } = &test.how else {
                let (result, why) = match said.next() {
                    Some(ScriptSaid::Passed) => (Passed, String::new()),
                    Some(ScriptSaid::Failed(why)) => (Failed, why),
                    Some(ScriptSaid::Invalid(why)) => (Invalid, why),
                    None if self.wrong == Wrong::MissingProgramPassed => (Passed, String::new()),
                    _ => (Invalid, "it did not answer".into()),
                };
                all.push(TestOutcome::new(TestRecord::new(&test.name, result, Count::ZERO), format!("{}: {why}", test.name)));
                continue;
            };
            let at_end = note.last.as_ref().filter(|(at, ..)| *at == during.1.ns() || self.wrong == Wrong::EndIsTheLastLook);
            let good = match must {
                Must::Always => note.fails.is_none(),
                Must::Eventually if self.wrong == Wrong::EventuallyMustStay => note.last.as_ref().is_some_and(|l| l.2),
                Must::AtEnd if self.wrong != Wrong::AtEndIsEventually => at_end.is_some_and(|l| l.2),
                _ => note.holds.is_some(),
            };
            let nothing = (note.looks == 0 && note.start.is_none()) || (*must == Must::AtEnd && at_end.is_none());
            // What is not certain yet needs the end of `during`
            let certain = match must {
                Must::Always => note.fails.is_some(),
                Must::Eventually => note.holds.is_some(),
                _ => false,
            };
            let early = self.until < during.1.ns() && *must != Must::AtEnd;
            let half = match self.wrong {
                Wrong::HalfIsEnough => false,
                Wrong::EarlyIsInvalid => early,
                _ => early && !certain,
            };
            let result = match (nothing, good) {
                (true, _) if self.wrong != Wrong::NothingIsPassed => Invalid,
                _ if half => Invalid,
                (_, true) => Passed,
                _ if nothing => Passed,
                _ => Failed,
            };
            let first = match (must, result) {
                (Must::Always, Failed) => note.fails.clone(),
                (Must::Eventually, Passed) => note.holds.clone(),
                _ => None,
            };
            let mut record = TestRecord::new(
                &test.name,
                result,
                Count::new(if *must == Must::AtEnd && self.wrong != Wrong::CountsEveryLook { u64::from(!nothing) } else { note.looks }).unwrap(),
            );
            record.first = first.as_ref().map(|(at, _)| t(*at));
            let shown = first.or(note.last.clone().map(|(at, v, _)| (at, v)));
            record.value = shown.as_ref().map(|(_, v)| v.clone());
            let print = |value: &Value| match (&test.unit, fraction(value)) {
                (Some(unit), Some(_)) => {
                    let size: f64 = if self.wrong == Wrong::NoUnit { 1.0 } else { unit.size().to_string().parse().unwrap() };
                    let n = float(value) / size;
                    let n = if self.wrong == Wrong::RoundsTheSentence { (n * 1e6).round() / 1e6 } else { n };
                    // 15 valid digits: the others are only dust of the division
                    let text = if self.wrong == Wrong::AllDigits {
                        n
                    } else if self.wrong == Wrong::TwelveDigits {
                        format!("{n:.11e}").parse().unwrap()
                    } else {
                        format!("{n:.14e}").parse::<f64>().unwrap()
                    };
                    format!("{text} {}", unit.word())
                }
                _ => format!("{value:?}"),
            };
            let goal = if let Compare::Equals(v) = is { print(v) } else { format!("{is:?}") };
            let word = match result {
                Passed => "passed",
                Failed => "failed",
                _ => "invalid",
            };
            let was = shown.map(|(at, v)| format!("tank.level was {} at {} s, and it must equal {goal}", print(&v), at as f64 / 1e9)).unwrap_or("there was no value".into());
            all.push(TestOutcome::new(record, format!("{} {word}: {was}", test.name)));
        }
        // Until nothing changes any more: a needed test may stand behind, and may itself need one
        for _ in 0..self.tests.len() {
            for (i, test) in self.tests.iter().enumerate() {
                for need in &test.needs {
                    let mut named: Vec<usize> = (0..self.tests.len()).filter(|j| self.tests[*j].name == *need).collect();
                    match self.wrong {
                        Wrong::NeedsTheFirstOfAName => named.truncate(1),
                        Wrong::NeedsTheLastOfAName => named = named.split_off(named.len() - 1),
                        Wrong::NeedsOneOfAName if named.iter().any(|j| all[*j].record.result == Passed) => continue,
                        _ => {}
                    }
                    let missing = |j: &usize| {
                        let (other, seen) = (all[*j].record.result, self.wrong != Wrong::NeedsOnlyBefore || *j < i);
                        seen && other != Passed && !(other == Invalid && self.wrong == Wrong::OnlyFailedNeeds)
                    };
                    if named.iter().any(missing) {
                        all[i].record.result = Invalid;
                        all[i].sentence = format!("{} invalid: it needs {need}, which did not pass", test.name);
                    }
                }
            }
        }
        all
    }
}

fn model(wrong: Wrong) -> impl Fn(Vec<TestSpec>, Time) -> Box<dyn Judging> {
    move |tests, end| {
        let notes = tests.iter().map(|_| Notes::default()).collect();
        Box::new(Model { wrong, tests, end, notes, until: 0 }) as Box<dyn Judging>
    }
}

#[test]
fn a_right_judge_passes() {
    for rule in RULES {
        rule(&model(Wrong::Nothing));
    }
}

#[test]
fn every_wrong_judge_is_caught() {
    let cases: [(Wrong, Rule); 34] = [
        (Wrong::EndNotIncluded, always),
        (Wrong::KeepsTheLastFalse, always),
        (Wrong::EventuallyMustStay, eventually),
        (Wrong::AtEndIsEventually, at_end),
        (Wrong::NothingIsPassed, nothing_to_look_at),
        (Wrong::NothingIsFalse, nothing_to_look_at),
        (Wrong::ForgetsTheMoments, the_moments),
        (Wrong::ThroughFloats, numbers_are_numbers),
        (Wrong::KindsDiffer, numbers_are_numbers),
        (Wrong::ChangeToTheLookBefore, a_change),
        (Wrong::ChangeFromTheFirstValue, a_change_without_a_beginning),
        (Wrong::OnlyFailedNeeds, needs),
        (Wrong::NeedsOnlyBefore, needs),
        (Wrong::MissingProgramPassed, programs),
        (Wrong::EndIsTheLastLook, a_run_that_ended_early),
        (Wrong::NoUnit, the_sentence),
        (Wrong::RoundsTheSentence, the_sentence),
        (Wrong::WhatAFloatHolds, numbers_are_numbers),
        (Wrong::RoundsAFloat, numbers_are_numbers),
        (Wrong::FloatingDifference, a_change_of_floating_numbers),
        (Wrong::CountsEveryLook, at_end),
        (Wrong::HalfIsEnough, a_run_that_ended_early),
        (Wrong::EarlyIsInvalid, a_run_that_ended_early),
        (Wrong::AllDigits, the_sentence),
        (Wrong::TwelveDigits, the_sentence),
        (Wrong::TheStartIsALook, a_change),
        (Wrong::TheStartIsALook, the_start_of_a_change),
        (Wrong::TheStartIsALook, a_change_without_a_later_look),
        (Wrong::TheStartIsCounted, the_start_of_a_change),
        (Wrong::TheStartIsEnough, a_change_without_a_later_look),
        (Wrong::NoLaterZero, the_start_of_a_change),
        (Wrong::NeedsTheFirstOfAName, needs_every_test_of_the_name),
        (Wrong::NeedsTheLastOfAName, needs_every_test_of_the_name),
        (Wrong::NeedsOneOfAName, needs_every_test_of_the_name),
    ];
    for (wrong, rule) in cases {
        let caught = std::panic::catch_unwind(|| rule(&model(wrong))).is_err();
        assert!(caught, "{wrong:?} was not caught");
    }
}
