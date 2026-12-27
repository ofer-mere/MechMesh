use mm_contract::{Looked, TestRecord, TestSpec, Value};
use mm_types::Time;

/// The values of a run as they are now, at the end of an instant. The session answers it from the engine and from the record of positions.
pub trait Values {
    /// None: there is no such value now, for example an output that the part has not put out yet.
    fn value(&self, at: &Looked) -> Option<Value>;
}

/// Looks at the values after each instant and gives a result for each test.
///
/// - The comparison is exact, and all kinds of numbers are compared as numbers. **A number of a part ([`Value::Number`]) counts as the shortest
///   decimal that reads back to the same number,** which is how it is printed: 0.1 equals 0.1. This holds for every comparison and for the
///   difference of `change`, and only this crate does it. The sentence of a result may round to 15 valid digits, the comparison never does.
/// - A test with `needs` counts only if each test in it passed. Else it is invalid, also if a needed one is invalid.
/// - **Invalid is not passed.** A test at which there was nothing to look at has shown nothing.
/// - `change`: the first value is the one at the end of the instant `during.0`. If there was none, no look of this test has a value.
pub struct Judge {
    tests: Vec<TestSpec>,
    end: Time,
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
        Judge { tests, end }
    }

    /// Moments at which somebody must look, also if nothing happens then: both ends of each `during`, and the end. Sorted, each once. The session
    /// adds the corners of the paths and gives all of them to the engine.
    pub fn moments(&self) -> Vec<Time> {
        todo!("milestone 3, the package of the tests")
    }

    /// The instant `t` is over. Call it after every instant, with rising times.
    pub fn look(&mut self, t: Time, now: &dyn Values) {
        todo!("milestone 3, the package of the tests")
    }

    /// The names and files of the tests that are programs. They run after the last instant.
    pub fn scripts(&self) -> Vec<(String, String)> {
        todo!("milestone 3, the package of the tests")
    }

    /// The results, in the order of [`Judge::new`]. `said`: what each program of [`Judge::scripts`] said, in that order; one that is missing
    /// counts as invalid.
    ///
    /// **A run that ended before its time** keeps the results that were already certain: `always` that was false once has failed, `eventually`
    /// that was true once has passed. Every other test whose `during` did not reach its end is invalid. If the run ended exactly at the end of
    /// `during`, that end was seen. `at_end` counts one look, or none if it is invalid.
    pub fn finish(self, said: Vec<ScriptSaid>) -> Vec<TestOutcome> {
        todo!("milestone 3, the package of the tests")
    }
}
