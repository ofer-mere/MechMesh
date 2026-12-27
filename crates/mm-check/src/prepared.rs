use mm_contract::{Present, System, TestSpec};

/// A project that fits together, with one scenario chosen: all that the session needs to run it and to judge the run. Plain data.
///
/// The checker makes it, and nobody after the checker reads the project file again.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Prepared {
    /// What the engine runs, and what stands in the `run` record. [`System::events`] holds the events of the scenario.
    pub system: System,
    /// The tests of the scenario that stand in the file, in the order of the file. They are not in the recording.
    pub tests: Vec<TestSpec>,
    /// The program that tests, if the scenario names one: its file as the project writes it, seen from the folder of the project.
    pub script: Option<String>,
    /// For the schedule: what everything that can be changed is at the beginning.
    pub present: Present,
}

impl Prepared {
    /// Without tests and without a script.
    pub fn new(system: System, present: Present) -> Prepared {
        Prepared { system, tests: vec![], script: None, present }
    }
}
