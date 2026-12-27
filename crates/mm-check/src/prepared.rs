use crate::Checker;
use crate::system::Checked;
use mm_contract::{Present, System, TestSpec};
use mm_types::Time;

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
    /// The program of the scenario that asks for events while the run goes on (`script:` of a scenario): its file as the project writes it, seen
    /// from the folder of the project. A program that judges the recording is no such thing: it stands in `tests`, as
    /// [`How::Script`](mm_contract::How::Script).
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

impl Checker {
    /// Turns a project that was read and checked into what a run needs, with one scenario chosen.
    ///
    /// `checked`: from [`Checker::system`], without an error in its report. `scenario`: a name. None: the only one of the project, or none if the
    /// project has none; with several it is refused. `end`: the last moment of the run in place of the duration of the scenario; needed if there is
    /// no scenario.
    ///
    /// The error is a list of plain sentences for the user, each with the name of the thing: everything that stands in the way, not only the first.
    /// It says only what the files say. Whether this program has a behaviour or a kind of link is asked later, by the session.
    pub fn prepared(&self, checked: &Checked, scenario: Option<&str>, end: Option<Time>) -> Result<Prepared, Vec<String>> {
        let _ = (checked, scenario, end);
        todo!("milestone 3, the package of the checker")
    }
}
