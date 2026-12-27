use mm_contract::{Asked, AskedRecord, ChangeError, Event, EventSource, PortName, Target, Value};
use mm_types::Time;
use std::collections::BTreeSet;
use std::fmt;

/// What everything that can be changed is at the beginning of the run. From the checker, which has the definitions with their defaults: every
/// condition, setting and fault that may change in a run, whether an event of the file names it or not. `for` needs it to know what to go
/// back to, and `over` where to begin.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Present {
    /// With `from: None` for the keys of links.
    pub values: Vec<(Target, Value)>,
    /// The full names of the parts that have no power at the beginning.
    pub off: BTreeSet<String>,
}

/// The list of events of the project makes no sense: two that change one thing at once, `over` on something that is no number, `for` that is not
/// longer than `over`, a target that [`Present`] does not have, an event without a moment. The checker finds all of these before, with the
/// place in the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadSchedule(pub String);

impl fmt::Display for BadSchedule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for BadSchedule {}

/// All events of a run, in the order of their moments: those of the file or of the generated scenario, and those that a script or a person adds.
///
/// It knows the present value of everything in [`Present`], because every change goes through it. The rules:
///
/// 1. **The value to go back to is read when the event is applied,** after the undos of that instant.
/// 2. **`over`:** step k of 100 is at `at + floor(k * over / 100)` with the value `v0 + (v1 - v0) * k / 100`. A decimal number stays exact, a whole one
///    is rounded to the nearest, half away from zero. Step 100 is exactly the goal. At `at` itself nothing changes yet. Of several steps in one
///    nanosecond only the last one counts.
/// 3. **`for`:** at `at + for` the thing goes back in one jump. For a cut, a loss of power and a pulled plug the undo is the opposite event, and
///    nothing if the thing was already like that before.
/// 4. **Inside one instant:** first all undos, then steps and new events, each group by the full name of what it changes (the text
///    `can.disturbed`, `left.can.answer_delay`; for a cut the link, for power the part, for a plug the port), then by number.
/// 5. An event whose moment lies after the end does nothing: see [`Schedule::too_late`].
/// 6. **An event that is added** is accepted exactly if [`overlap`](mm_contract::overlap) finds nothing in the list of all events, past and
///    future, with this one in it, and if the rest of it makes sense. Else the sentence says what is in the way: "can.disturbed is changed until 70 s
///    by the event at 60 s".
pub struct Schedule {
    present: Present,
    asked: Vec<Asked>,
    end: Time,
}

impl Schedule {
    /// `events`: [`System::events`](mm_contract::System::events), each with a moment. `end`: the last moment of the run.
    pub fn new(events: Vec<Asked>, present: Present, end: Time) -> Result<Schedule, BadSchedule> {
        todo!("milestone 3, the package of the schedule")
    }

    /// The events of the file whose moment lies after the end, for the report.
    pub fn too_late(&self) -> Vec<Asked> {
        todo!("milestone 3, the package of the schedule")
    }
}

impl EventSource for Schedule {
    fn next(&self) -> Option<Time> {
        todo!("milestone 3, the package of the schedule")
    }

    fn take(&mut self, t: Time, asked: &mut Vec<AskedRecord>, out: &mut Vec<Event>) {
        todo!("milestone 3, the package of the schedule")
    }

    fn add(&mut self, asked: Asked, after: Option<Time>) -> Result<Time, ChangeError> {
        todo!("milestone 3, the package of the schedule")
    }

    fn now_is(&mut self, port: &PortName, key: &str, value: &Value) {
        todo!("milestone 3, the package of the schedule")
    }
}
