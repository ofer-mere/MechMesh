//! The files and answers that hold one whole form each: `report-1` and `tests-1`, as `proto/` describes them.
//!
//! Each begins with its name and version in `form`, and a reader refuses any other. Nothing here computes anything.
//!
//! `actions-1` is a form of the checker, which makes it: [`mm_check::actions`].

use crate::Speed;
use crate::lines::given;
pub use crate::lines::{Files, LifeEvent, LinkState, Reason, VerdictWord};
use mm_contract::{Asked, AskedRecord, TestResult, Value};
use mm_types::{Count, Seed, Time};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::collections::BTreeMap;

/// `true` for what is left out.
fn none<T>(it: &Option<T>) -> bool {
    it.is_none()
}

// ---- the report ------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReportForm {
    #[default]
    #[serde(rename = "report-1")]
    One,
}

/// What came of one run, with everything that a page needs to show it. The file `report.json`, and the answer to the call `report`.
///
/// It is written in place of the older form by the package of the report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
pub struct ReportFile {
    pub form: ReportForm,
    /// The version of MechMesh.
    pub program: String,
    pub project: ProjectFacts,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub scenario: Option<String>,
    /// None: the recording has no last line. Such a run never counts as passed.
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub verdict: Option<VerdictWord>,
    /// Only with the verdict `failed`.
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub reason: Option<Reason>,
    /// The same as a sentence.
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub text: Option<String>,
    /// The last instant that was worked through.
    #[serde(rename = "time_ns", default, deserialize_with = "given", skip_serializing_if = "none")]
    pub time: Option<Time>,
    /// How far it should have gone.
    #[serde(rename = "end_ns")]
    pub end: Time,
    pub realism: RealismOf,
    /// Full names of the computers that did not run the user's programs, but a written list.
    pub stand_ins: Vec<String>,
    /// Given exactly when a body follows a written path.
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub about_paths: Option<String>,
    pub tests: Vec<TestLine>,
    /// Every event that began, as the recording has it.
    pub events: Vec<AskedRecord>,
    /// The events by hand, each as one line for `events` of a scenario. Pasted into the project file they give the same run.
    pub by_hand: Vec<String>,
    /// The events of the file whose moment lies after the end. They did nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub too_late: Vec<Asked>,
    /// Given exactly when MechMesh made this scenario itself, to break every link.
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub generated: Option<GeneratedPart>,
    /// The links that the generated scenario cannot break, each with a sentence that says why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_broken: Vec<NotBrokenLink>,
    pub links: BTreeMap<String, LinkState>,
    pub lives: Vec<LifeEvent>,
    pub notes: Vec<String>,
    pub findings: Vec<String>,
    pub hosting: Hosting,
    pub pc: Pc,
    pub real_time_ms: Count,
}

impl<'de> Deserialize<'de> for ReportFile {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<ReportFile, D::Error> {
        let report = ReportFile::deserialize(d)?;
        if report.reason.is_some() && report.verdict != Some(VerdictWord::Failed) {
            return Err(D::Error::custom("`reason` is given only with the verdict `failed`"));
        }
        Ok(report)
    }
}
impl Serialize for ReportFile {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        ReportFile::serialize(self, s)
    }
}

/// What the generated scenario did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeneratedPart {
    /// By moment.
    pub stretches: Vec<StretchLine>,
}

/// One link in one state for some time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StretchLine {
    pub link: String,
    pub kind: StretchWord,
    #[serde(rename = "from_ns")]
    pub from: Time,
    #[serde(rename = "to_ns")]
    pub to: Time,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StretchWord {
    Slow,
    Normal,
    Cut,
    Repaired,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotBrokenLink {
    pub link: String,
    pub why: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectFacts {
    pub name: String,
    /// With their fingerprints, as they were read.
    pub files: Files,
    pub seed: Seed,
}

/// By full name. A part or link without a label is not here.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RealismOf {
    pub parts: BTreeMap<String, Realism>,
    pub links: BTreeMap<String, Realism>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Realism {
    pub modelled: Modelled,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub checked: Option<String>,
    pub not_modelled: Vec<String>,
}

/// As the definition has it. Reading `untagged` is safe here, because neither form holds a number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Modelled {
    Word(String),
    Sides(BTreeMap<String, String>),
}

/// What came of one test.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestLine {
    pub name: String,
    pub result: TestResult,
    /// One sentence: what was wanted, and what was seen.
    pub text: String,
    pub looks: Count,
    #[serde(rename = "first_ns", default, deserialize_with = "given", skip_serializing_if = "none")]
    pub first: Option<Time>,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub value: Option<Value>,
    pub needs: Vec<String>,
}

/// How the run was done. It changes no recording.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hosting {
    pub processes: ProcessesWord,
    /// `by-name`, `reversed`, or `shuffled:` and a number.
    pub order: String,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub speed: Option<Speed>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessesWord {
    One,
    Each,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pc {
    pub system: String,
    pub processor: String,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub processors: Option<u32>,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub python: Option<Python>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Python {
    pub program: String,
    pub version: String,
}

// ---- the list that `mechmesh test` leaves behind ---------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TestsForm {
    #[default]
    #[serde(rename = "tests-1")]
    One,
}

/// `tests.json`: one entry for each scenario that ran.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tests {
    pub form: TestsForm,
    pub scenarios: Vec<ScenarioResult>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScenarioResult {
    pub name: String,
    /// Where its recording and its report lie, seen from the folder of `tests.json`.
    pub folder: String,
    /// None: the run could not begin or did not end. That is not passed.
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub verdict: Option<VerdictWord>,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub reason: Option<Reason>,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub text: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines::{Answer, CallLine, EventLine};
    use mm_check::actions::Actions;
    use serde::de::DeserializeOwned;
    use serde_json::Value as Json;
    use std::fmt::Debug;
    use std::fs;
    use std::path::PathBuf;

    /// Every good sample is read, and written again as the same data. Every bad one is refused for its reason: the second word in
    /// `reasons.json`. Returns how many there were.
    fn check<T: DeserializeOwned + Serialize + PartialEq + Debug>(form: &str) -> (usize, usize) {
        let samples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../proto/samples/m3");
        let reasons: BTreeMap<String, Vec<String>> = serde_json::from_str(&fs::read_to_string(samples.join("reasons.json")).unwrap()).unwrap();
        let files = |kind: &str| {
            let folder = fs::read_dir(samples.join(form).join(kind)).unwrap().map(|e| e.unwrap().path());
            let mut all: Vec<_> = folder.map(|p| (format!("{form}/{kind}/{}", p.file_name().unwrap().to_str().unwrap()), fs::read_to_string(&p).unwrap())).collect();
            all.sort();
            all
        };
        let (good, bad, mut wrong) = (files("good"), files("bad"), vec![]);
        for (name, text) in &good {
            let read: T = serde_json::from_str(text).unwrap_or_else(|why| panic!("{name}: {why}"));
            let written = serde_json::to_string(&read).unwrap();
            let data = |text: &str| serde_json::from_str::<Json>(text).unwrap();
            assert_eq!(data(&written), data(text), "{name}");
            assert_eq!(serde_json::from_str::<T>(&written).unwrap(), read, "{name}");
        }
        for (name, text) in &bad {
            match (serde_json::from_str::<T>(text), reasons.get(name).and_then(|r| r.get(1))) {
                (Err(why), Some(word)) if why.to_string().contains(word.as_str()) => {}
                (said, word) => wrong.push(format!("{name}: expected {word:?}, got {:?}", said.map(drop).map_err(|why| why.to_string()))),
            }
        }
        assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
        (good.len(), bad.len())
    }

    #[test]
    fn the_samples_of_milestone_3() {
        assert_eq!(check::<Actions>("actions/actions"), (2, 5));
        assert_eq!(check::<ReportFile>("report/report"), (3, 8));
        assert_eq!(check::<Tests>("tests/tests"), (1, 2));
        assert_eq!(check::<CallLine>("control/call"), (4, 2));
        assert_eq!(check::<Answer>("control/answer"), (6, 3));
        assert_eq!(check::<EventLine>("control/event"), (5, 9));
    }
}
