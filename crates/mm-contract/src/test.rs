//! Tests of a scenario. They are **not** part of [`System`](crate::System): the `run` record does not change because a test was added, and no
//! line about a part or a link does. What changes are the `test` lines and the verdict at the end of the recording.
//!
//! The project's checker makes them, `mm-scenario` judges them, and the engine only writes their [`TestRecord`]s.

use crate::{PortName, Value, strict};
use mm_types::{Count, Decimal, ExactDecimal, Time};
use serde::{Deserialize, Serialize};

/// One test. It has no written form, because it never leaves the program: the report has its own words.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TestSpec {
    pub name: String,
    /// This test counts only if the tests of these names passed; else it is invalid.
    pub needs: Vec<String>,
    pub how: How,
    /// The unit for the sentence of the result, which gives both values in it: see [`Unit`]. It is the one that the user wrote; of a
    /// [`Compare::Between`] that of the lower end. A quantity that was written without a unit gets the base unit. None: the value has no unit,
    /// it is a count, a text or a switch.
    pub unit: Option<Unit>,
}

/// A unit, and how large it is. The checker fills it from the table of units; whoever prints a value needs no table.
///
/// | Word | `size` | Why |
/// |---|---|---|
/// | `ms` | 1000000 | a time is a [`Value::Whole`] in nanoseconds |
/// | `%` | 0.01 | a share is a fraction from 0 to 1 |
/// | `rpm` | 6 | all others are in the base unit of the vocabulary, here deg/s |
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unit {
    word: String,
    size: ExactDecimal,
}

impl Unit {
    /// `size`: one of this unit, as a [`Value`] counts it. None if it is not above 0, so that nobody divides by 0.
    pub fn new(word: impl Into<String>, size: ExactDecimal) -> Option<Unit> {
        (size.get() > Decimal::ZERO).then(|| Unit { word: word.into(), size })
    }

    /// As it is written, `deg/s`.
    pub fn word(&self) -> &str {
        &self.word
    }

    /// The number to print is the value divided by this. **Only for printing:** the division may round, and a comparison never uses it. If two
    /// values differ and look the same, the sentence needs more digits.
    pub fn size(&self) -> ExactDecimal {
        self.size
    }
}

impl TestSpec {
    /// A test that needs no other, without a unit.
    pub fn new(name: impl Into<String>, how: How) -> TestSpec {
        TestSpec { name: name.into(), needs: vec![], how, unit: None }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum How {
    /// Looked at after each instant from `during.0` to `during.1`, both included.
    Look {
        at: Looked,
        is: Compare,
        /// Compare the difference between now and the end of the instant `during.0`, in place of the value.
        change: bool,
        during: (Time, Time),
        must: Must,
    },
    /// A program that is called once after the end. `file`: the path in the project folder, as the project writes it.
    Script { file: String },
}

/// Where a value is found.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Looked {
    Part {
        part: String,
        output: String,
    },
    /// First the output `<full name of the port>.<value>` of the link that ends at this port ([`Link::outputs`](crate::Link::outputs)). If the
    /// link has none of that name, the output `<port>.<value>` of the part, with the part's own name of the port.
    Port {
        port: PortName,
        value: String,
    },
    /// A counter (`sent`, `delivered`, `lost`, `in_flight`), an output of the link, or `delay_mean`, `delay_max`, `delivered_ratio`.
    Link {
        link: String,
        value: String,
    },
    /// `east`, `north`, `height`, `speed`, `moved`.
    Body {
        body: String,
        value: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Compare {
    Equals(Value),
    Not(Value),
    Above(Value),
    Below(Value),
    AtLeast(Value),
    AtMost(Value),
    /// Both ends included.
    Between(Value, Value),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Must {
    Always,
    Eventually,
    AtEnd,
}

/// How a test went. It is a line of the recording, before the last one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct TestRecord {
    pub name: String,
    pub result: TestResult,
    /// How often there was a value to look at. 0 for a test that is a program.
    pub looks: Count,
    /// Passed `eventually`: the first moment at which it was true. Failed `always`: the first at which it was false. Else missing: also for an
    /// `eventually` that was never true.
    #[serde(rename = "first_ns", default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub first: Option<Time>,
    /// The value at that moment. If `first` is missing, the value at the last look. Missing: nobody looked, or there was none.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

impl TestRecord {
    /// Without a moment and a value.
    pub fn new(name: impl Into<String>, result: TestResult, looks: Count) -> TestRecord {
        TestRecord { name: name.into(), result, looks, first: None, value: None }
    }
}

/// Invalid is not passed: nothing was shown, so it counts like a failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum TestResult {
    Passed,
    Failed,
    Invalid,
}
