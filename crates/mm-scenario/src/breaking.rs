use crate::{TestOutcome, Values};
use mm_contract::{Asked, Rises, System};
use mm_types::Time;
use std::collections::BTreeMap;

/// The first pass: the project runs without its events, and for each link the longest gap between two rises of what it shows
/// ([`BreakTest::shows`](mm_contract::BreakTest::shows)) is measured, from 0 to the end. A link that never rises has no gap:
/// its windows get the shortest length, 1 s each, and 3 s for [`StretchKind::Repaired`].
pub struct Quiet {
    system: System,
    longest: BTreeMap<String, Time>,
}

impl Quiet {
    /// How long this pass is: 10 s. A choice of MechMesh.
    pub const LENGTH_NS: u64 = 10_000_000_000;

    /// `system`: with its events. The caller runs the same system without them, for [`Quiet::LENGTH_NS`].
    pub fn new(system: &System) -> Quiet {
        todo!("milestone 3, the package of the generated scenario")
    }

    /// The instant `t` is over.
    pub fn look(&mut self, t: Time, now: &dyn Values) {
        todo!("milestone 3, the package of the generated scenario")
    }
}

/// The scenario that breaks every link, one after the other in the order of their names.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Generated {
    /// [`By::Generated`](mm_contract::By::Generated), each with its moment. What slows a link comes from its
    /// [`Slow`](mm_contract::Slow): one event for the link with `Set`, one for each port in `ports` with `EachPort`. The words of the event
    /// ([`Asked::written`]) take `to` from `written` there, because this crate knows no units. A link whose `ports` are empty gets no slow
    /// stretch, as one without `slow`.
    pub events: Vec<Asked>,
    pub end: Time,
    pub stretches: Vec<Stretch>,
    /// Links that this test cannot break.
    pub not_broken: Vec<NotBroken>,
}

/// One link in one state for some time.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Stretch {
    pub link: String,
    pub kind: StretchKind,
    /// With [`Rises::WhileWorking`] it is compared with the first look from 50 ms later on; with [`Rises::AtCutAndRepair`] with the value at the
    /// end of the instant `from`. What rises in the instant `from` belongs to the stretch before.
    pub from: Time,
    pub to: Time,
    pub shows: String,
    pub rises: Rises,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum StretchKind {
    Slow,
    Normal,
    Cut,
    Repaired,
}

/// A link that cannot be broken by this test, with a sentence that says why.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct NotBroken {
    pub link: String,
    pub why: String,
}

/// Makes the scenario from what the first pass saw. The same input always gives the same scenario, so it can be written down and run again
/// without the first pass.
pub fn generate(quiet: Quiet) -> Generated {
    todo!("milestone 3, the package of the generated scenario")
}

/// Looks at the second pass and says for each link whether it broke and healed as it should. A link on which nothing was offered is never called
/// broken: it is invalid.
pub struct Breaking {
    generated: Generated,
}

impl Breaking {
    pub fn new(generated: Generated) -> Breaking {
        Breaking { generated }
    }

    /// Moments at which somebody must look: 50 ms after the beginning of each stretch, and its end. Sorted, each once.
    pub fn moments(&self) -> Vec<Time> {
        todo!("milestone 3, the package of the generated scenario")
    }

    /// The instant `t` is over.
    pub fn look(&mut self, t: Time, now: &dyn Values) {
        todo!("milestone 3, the package of the generated scenario")
    }

    /// One result for each link that was broken, by name. The name of the test is that of the link.
    pub fn finish(self) -> Vec<TestOutcome> {
        todo!("milestone 3, the package of the generated scenario")
    }
}
