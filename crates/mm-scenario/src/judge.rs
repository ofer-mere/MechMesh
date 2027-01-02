use crate::number::{Exact, at, compare};
use mm_contract::{Compare, How, Looked, Must, TestRecord, TestResult, TestSpec, Unit, Value};
use mm_types::{Count, Time};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

/// The values of a run as they are now, at the end of an instant. The session answers it from the engine and from the record of positions.
pub trait Values {
    /// None: there is no such value now, for example an output that the part has not put out yet.
    fn value(&self, at: &Looked) -> Option<Value>;
}

/// Looks at the values of a run and gives a result for each test.
///
/// - **When it looks.** A test looks at the end of an instant in which something happened, at the moments that belong to the whole run (each whole
///   multiple of 100 ms, the corners of the paths, the end), and at both ends of its own `during`. The caller knows which instants these are: it calls
///   [`Judge::look`] for the first two kinds, and [`Judge::look_at_ends`] for every other instant. So a part that only wakes up changes no result, and
///   neither does another test.
/// - The comparison is exact, and all kinds of numbers are compared as numbers. **A number of a part ([`Value::Number`]) counts as the shortest
///   decimal that reads back to the same number,** which is how it is printed: 0.1 equals 0.1. This holds for every comparison and for the
///   difference of `change`, and only this crate does it. The sentence of a result may round to 15 valid digits, the comparison never does.
/// - A test with `needs` counts only if each test in it passed. Else it is invalid, also if a needed one is invalid. Of several tests with one
///   name, as one of the project and one of the scenario, all must have passed.
/// - **Invalid is not passed.** A test at which there was nothing to look at has shown nothing.
/// - `change`: the value at the end of the instant `during.0` is the beginning, and only that: it is no look. If there was none, no look of this test
///   has a value.
pub struct Judge {
    tests: Vec<TestSpec>,
    /// One for each test.
    notes: Vec<Notes>,
    end: Time,
    /// The last moment that was looked at.
    until: Option<Time>,
}

/// What one test has seen so far. All values are those that were given, also with `change`.
#[derive(Default)]
struct Notes {
    /// With `change`: the value at the end of the instant `during.0`.
    begin: Option<Value>,
    looks: u64,
    /// The first time it was true, and the first time it was false.
    held: Option<(Time, Value)>,
    broken: Option<(Time, Value)>,
    last: Option<(Time, Value, bool)>,
}

/// What is compared: a value, or how much it has changed.
enum Amount {
    Value(Value),
    Change { by: Exact, whole: bool },
}

impl Amount {
    /// None: there is no beginning, or a text cannot change by a number.
    fn new(now: &Value, change: bool, begin: Option<&Value>) -> Option<Amount> {
        if !change {
            return Some(Amount::Value(now.clone()));
        }
        let begin = begin?;
        let whole = matches!((now, begin), (Value::Whole(_), Value::Whole(_)));
        Some(Amount::Change { by: Exact::of(now)?.minus(&Exact::of(begin)?), whole })
    }

    fn compare(&self, with: &Value) -> Option<Ordering> {
        match self {
            Amount::Value(value) => compare(value, with),
            Amount::Change { by, .. } => Some(by.cmp(&Exact::of(with)?)),
        }
    }

    /// A kind of comparison that this crate does not know never holds, so that nothing passes by it.
    fn holds(&self, is: &Compare) -> bool {
        let to = |value: &Value| self.compare(value);
        match is {
            Compare::Equals(v) => to(v) == Some(Ordering::Equal),
            Compare::Not(v) => to(v) != Some(Ordering::Equal),
            Compare::Above(v) => to(v) == Some(Ordering::Greater),
            Compare::Below(v) => to(v) == Some(Ordering::Less),
            Compare::AtLeast(v) => to(v).is_some_and(Ordering::is_ge),
            Compare::AtMost(v) => to(v).is_some_and(Ordering::is_le),
            Compare::Between(low, high) => to(low).is_some_and(Ordering::is_ge) && to(high).is_some_and(Ordering::is_le),
            _ => false,
        }
    }

    /// For the recording. A difference that no exact value can hold is written as the nearest floating number; one beyond the largest of them
    /// has no written form.
    fn value(&self) -> Option<Value> {
        match self {
            Amount::Value(value) => Some(value.clone()),
            Amount::Change { by, whole } => by.whole().filter(|_| *whole).or_else(|| by.decimal()).or_else(|| by.floating()),
        }
    }

    fn shown(&self, unit: Option<&Unit>) -> String {
        match self {
            Amount::Value(value) => shown(value, unit),
            Amount::Change { by, .. } => in_unit(by, unit),
        }
    }
}

fn in_unit(number: &Exact, unit: Option<&Unit>) -> String {
    unit.map_or_else(|| number.shown(), |unit| format!("{} {}", number.shown_in(unit.size()), unit.word()))
}

fn shown(value: &Value, unit: Option<&Unit>) -> String {
    match (value, Exact::of(value)) {
        (Value::Text(text), _) => format!("\"{text}\""),
        (Value::Switch(on), _) => on.to_string(),
        // A count is never rounded
        (Value::Whole(n), _) if unit.is_none() => n.get().to_string(),
        (_, Some(number)) => in_unit(&number, unit),
        (_, None) => String::new(),
    }
}

fn bounds(is: &Compare) -> Vec<&Value> {
    match is {
        Compare::Equals(v) | Compare::Not(v) | Compare::Above(v) | Compare::Below(v) | Compare::AtLeast(v) | Compare::AtMost(v) => vec![v],
        Compare::Between(low, high) => vec![low, high],
        _ => vec![],
    }
}

/// Goes on after "must".
fn in_words(is: &Compare, unit: Option<&Unit>) -> String {
    let show = |value: &Value| shown(value, unit);
    match is {
        Compare::Equals(v) => format!("equal {}", show(v)),
        Compare::Not(v) => format!("not be {}", show(v)),
        Compare::Above(v) => format!("be above {}", show(v)),
        Compare::Below(v) => format!("be below {}", show(v)),
        Compare::AtLeast(v) => format!("be at least {}", show(v)),
        Compare::AtMost(v) => format!("be at most {}", show(v)),
        Compare::Between(low, high) => format!("be between {} and {}", show(low), show(high)),
        _ => "be something that this version cannot compare".into(),
    }
}

/// As the project file names it.
fn name_of(looked: &Looked) -> String {
    match looked {
        Looked::Part { part, output } => format!("{part}.{output}"),
        Looked::Port { port, value } => format!("{port}.{value}"),
        Looked::Link { link, value } => format!("{link}.{value}"),
        Looked::Body { body, value } => format!("{body}.{value}"),
        _ => "the value".into(),
    }
}

/// What a test that is a program said.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScriptSaid {
    Passed,
    /// With the text of the failed assertion.
    Failed(String),
    /// It ended with another error, or did not answer.
    Invalid(String),
}

/// A result with its sentence. The record goes into the recording, both go into the report.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TestOutcome {
    pub record: TestRecord,
    /// For a person: "stopped failed: left.velocity was 0.4 rad/s at 5.2 s, and it must equal 0 rad/s".
    pub sentence: String,
}

impl TestOutcome {
    pub fn new(record: TestRecord, sentence: impl Into<String>) -> TestOutcome {
        TestOutcome { record, sentence: sentence.into() }
    }
}

impl Judge {
    /// In the order in which the results are wanted. `end`: the last moment of the run.
    pub fn new(tests: Vec<TestSpec>, end: Time) -> Judge {
        let notes = tests.iter().map(|_| Notes::default()).collect();
        Judge { tests, notes, end, until: None }
    }

    /// Moments at which somebody must look, also if nothing happens then: both ends of each `during`, and the end. Sorted, each once. The session
    /// adds those of the whole run and gives all of them to the engine. None lies after the end.
    pub fn moments(&self) -> Vec<Time> {
        let ends = self.tests.iter().filter_map(|test| if let How::Look { during, .. } = &test.how { Some([during.0, during.1]) } else { None });
        let mut all: Vec<Time> = ends.flatten().filter(|t| *t <= self.end).chain([self.end]).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// The instant `t` is over, and every test looks that lasts then. With rising times, also between this and [`Judge::look_at_ends`].
    pub fn look(&mut self, t: Time, now: &dyn Values) {
        self.look_if(t, now, |during| during.0 <= t && t <= during.1);
    }

    /// The instant `t` is over, and nothing happened in it. Only those tests look that begin or end at `t`.
    pub fn look_at_ends(&mut self, t: Time, now: &dyn Values) {
        self.look_if(t, now, |during| during.0 == t || during.1 == t);
    }

    fn look_if(&mut self, t: Time, now: &dyn Values, looks: impl Fn(&(Time, Time)) -> bool) {
        self.until = Some(t);
        for (test, note) in self.tests.iter().zip(&mut self.notes) {
            let How::Look { at, is, change, during, .. } = &test.how else { continue };
            if !looks(during) {
                continue;
            }
            let value = now.value(at);
            if *change && t == during.0 {
                note.begin = value;
                continue;
            }
            let Some(value) = value else { continue };
            // Most values stay as they are for many instants
            let good = match &note.last {
                Some((_, last, good)) if *last == value => *good,
                _ => match Amount::new(&value, *change, note.begin.as_ref()) {
                    Some(amount) => amount.holds(is),
                    None => continue,
                },
            };
            note.looks += 1;
            let first = if good { &mut note.held } else { &mut note.broken };
            first.get_or_insert_with(|| (t, value.clone()));
            note.last = Some((t, value, good));
        }
    }

    /// The names and files of the tests that are programs. They run after the last instant.
    pub fn scripts(&self) -> Vec<(String, String)> {
        self.tests.iter().filter_map(|test| if let How::Script { file } = &test.how { Some((test.name.clone(), file.clone())) } else { None }).collect()
    }

    /// The results, in the order of [`Judge::new`]. `said`: what each program of [`Judge::scripts`] said, in that order; one that is missing
    /// counts as invalid.
    ///
    /// **A run that ended before its time** keeps the results that were already certain: `always` that was false once has failed, `eventually`
    /// that was true once has passed. Every other test whose `during` did not reach its end is invalid. If the run ended exactly at the end of
    /// `during`, that end was seen. `at_end` counts one look, or none if it is invalid.
    pub fn finish(self, said: Vec<ScriptSaid>) -> Vec<TestOutcome> {
        let mut said = said.into_iter();
        let scripts: Vec<Option<ScriptSaid>> = self.tests.iter().map(|test| if let How::Script { .. } = test.how { said.next() } else { None }).collect();
        let alone: Vec<TestResult> = self.tests.iter().zip(&self.notes).zip(&scripts).map(|((test, note), said)| self.alone(test, note, said.as_ref())).collect();
        let results = with_needs(&self.tests, &alone);
        let mut by_name: BTreeMap<&str, Vec<TestResult>> = BTreeMap::new();
        for (test, result) in self.tests.iter().zip(&results) {
            by_name.entry(&test.name).or_default().push(*result);
        }
        let mut outcomes = vec![];
        for (i, (test, note)) in self.tests.iter().zip(&self.notes).enumerate() {
            let result = results[i];
            let missing = test.needs.iter().find(|need| by_name.get(need.as_str()).is_none_or(|all| all.iter().any(|result| *result != TestResult::Passed)));
            let (record, why) = match &test.how {
                How::Look { .. } => self.looked(test, note, result),
                _ => (TestRecord::new(&test.name, result, Count::ZERO), of_a_program(scripts[i].as_ref())),
            };
            let why = match missing {
                None => why,
                Some(need) => {
                    let other = match by_name.get(need.as_str()) {
                        Some(all) if all.contains(&TestResult::Failed) => "it failed",
                        Some(_) => "it is invalid",
                        None => "there is no such test",
                    };
                    format!("it counts only if {need} passed, and {other}")
                }
            };
            let word = match result {
                TestResult::Passed => "passed",
                TestResult::Failed => "failed",
                _ => "invalid",
            };
            outcomes.push(TestOutcome::new(record, format!("{} {word}: {why}", test.name)));
        }
        outcomes
    }

    /// The result of a test without a look at those that it needs.
    fn alone(&self, test: &TestSpec, note: &Notes, said: Option<&ScriptSaid>) -> TestResult {
        let How::Look { during, must, .. } = &test.how else {
            return match said {
                Some(ScriptSaid::Passed) => TestResult::Passed,
                Some(ScriptSaid::Failed(_)) => TestResult::Failed,
                _ => TestResult::Invalid,
            };
        };
        let whole = self.until.is_some_and(|until| until >= during.1);
        match must {
            Must::Always if note.broken.is_some() => TestResult::Failed,
            Must::Always if note.held.is_some() && whole => TestResult::Passed,
            Must::Eventually if note.held.is_some() => TestResult::Passed,
            Must::Eventually if note.broken.is_some() && whole => TestResult::Failed,
            Must::AtEnd => match &note.last {
                Some((at, _, good)) if *at == during.1 => {
                    if *good {
                        TestResult::Passed
                    } else {
                        TestResult::Failed
                    }
                }
                _ => TestResult::Invalid,
            },
            _ => TestResult::Invalid,
        }
    }

    /// The record of a test with this result, and why it is so.
    fn looked(&self, test: &TestSpec, note: &Notes, result: TestResult) -> (TestRecord, String) {
        let How::Look { at: looked, is, change, during, must } = &test.how else { return (TestRecord::new(&test.name, result, Count::ZERO), String::new()) };
        let last = note.last.as_ref().map(|(t, value, _)| (*t, value)).filter(|(t, _)| *must != Must::AtEnd || *t == during.1);
        let first = match (must, result) {
            (Must::Always, TestResult::Failed) => &note.broken,
            (Must::Eventually, TestResult::Passed) => &note.held,
            _ => &None,
        };
        let first = first.as_ref().map(|(t, value)| (*t, value));
        let amount = first.or(last).and_then(|(t, value)| Some((t, Amount::new(value, *change, note.begin.as_ref())?)));
        let looks = if *must == Must::AtEnd { u64::from(last.is_some()) } else { note.looks };
        let mut record = TestRecord::new(&test.name, result, Count::new(looks).unwrap_or(Count::MAX));
        record.first = first.map(|(t, _)| t);
        record.value = amount.as_ref().and_then(|(_, amount)| amount.value());

        let unit = test.unit.as_ref();
        let (name, goal) = (name_of(looked), in_words(is, unit));
        let what = if *change { format!("the change of {name} since {}", at(during.0)) } else { name.clone() };
        let time = format!("from {} to {}", at(during.0), at(during.1));
        let why = match (result, must, &amount) {
            (TestResult::Passed, Must::Always, _) => {
                let looks = if looks == 1 { "at the only look".into() } else { format!("at each of {looks} looks") };
                format!("{what} must {goal} {time}, and this was so {looks}")
            }
            (TestResult::Passed, Must::Eventually, Some((t, amount))) => format!("{what} was {} at {}, and it must {goal} at least once {time}", amount.shown(unit), at(*t)),
            (TestResult::Failed, Must::Eventually, Some((t, amount))) => {
                let was = amount.shown(unit);
                let note = too_near(amount, &was, is, unit);
                format!("{what} must {goal} at least once {time}, and this never was so. At the last look, at {}, it was {was}{note}", at(*t))
            }
            (TestResult::Passed | TestResult::Failed, _, Some((t, amount))) => {
                let was = amount.shown(unit);
                let note = if result == TestResult::Failed { too_near(amount, &was, is, unit) } else { "" };
                format!("{what} was {was} at {}, and it must {goal}{note}", at(*t))
            }
            _ => match self.until {
                None => "the run never began".into(),
                Some(until) if until < during.1 => format!("the run ended at {}, and this test needs it until {}", at(until), at(during.1)),
                _ if *change && note.begin.as_ref().and_then(Exact::of).is_none() => format!("{name} had no number at {}, so nobody can say how it changed", at(during.0)),
                _ if *change => format!("there was no value of {name} after {}, so nobody can say how it changed", at(during.0)),
                _ if *must == Must::AtEnd => format!("there was no value of {name} at {}", at(during.1)),
                _ => format!("there was no value of {name} {time}"),
            },
        };
        (record, why)
    }
}

/// Two numbers that differ and look the same in a sentence.
fn too_near(amount: &Amount, was: &str, is: &Compare, unit: Option<&Unit>) -> &'static str {
    let same = |bound: &&Value| shown(bound, unit) == was && amount.compare(bound) != Some(Ordering::Equal);
    if bounds(is).iter().any(same) { ". The two differ, but not in the digits that are shown here" } else { "" }
}

fn of_a_program(said: Option<&ScriptSaid>) -> String {
    match said {
        Some(ScriptSaid::Passed) => "its program found nothing wrong".into(),
        Some(ScriptSaid::Failed(why) | ScriptSaid::Invalid(why)) if why.trim().is_empty() => "its program did not say why".into(),
        Some(ScriptSaid::Failed(why) | ScriptSaid::Invalid(why)) => why.clone(),
        None => "its program said nothing".into(),
    }
}

/// A test counts only if each test that it needs passed, and so on through all that these need.
fn with_needs(tests: &[TestSpec], alone: &[TestResult]) -> Vec<TestResult> {
    let mut results = alone.to_vec();
    let mut needed_by: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, test) in tests.iter().enumerate() {
        test.needs.iter().for_each(|need| needed_by.entry(need).or_default().push(i));
    }
    let of =
        |passed: bool| tests.iter().zip(alone).filter(move |(_, result)| (**result == TestResult::Passed) == passed).map(|(test, _)| test.name.as_str()).collect::<BTreeSet<_>>();
    let (passed, others) = (of(true), of(false));
    let mut missing: Vec<&str> = needed_by.keys().copied().filter(|name| !passed.contains(name) || others.contains(name)).collect();
    while let Some(name) = missing.pop() {
        for i in needed_by.remove(name).unwrap_or_default() {
            if results[i] == TestResult::Passed {
                missing.push(&tests[i].name);
            }
            results[i] = TestResult::Invalid;
        }
    }
    results
}
