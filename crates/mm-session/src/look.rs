//! What a project says about its runs before one starts: the scenarios, and the code that it would start.

use crate::lines::{Files, Scenario, Speed};
use crate::{CannotStart, Lists, Wishes, prepare};
use mm_check::{Checker, Places, resolve};
use mm_format::edit::fingerprint;
use mm_host::Starts;
use mm_types::Time;
use std::path::{Path, PathBuf};

/// A project that can be run in at least one way. Nothing of it has started.
pub struct Look {
    /// The name that the project gives itself.
    pub project: String,
    /// Everything that a run would start by a launch line.
    pub starts: Starts,
    pub(crate) scenarios: Vec<Scenario>,
    /// The speed that the project asks for.
    pub(crate) pace: Option<Speed>,
}

/// Reads the project from the disk, each time anew.
///
/// Every scenario of a project has the same parts, so one that can be run is enough to know what would start.
pub fn look(path: &Path, places: &Places, lists: &Lists) -> Result<Look, CannotStart> {
    let mut checker = Checker::new(places.clone());
    let scenarios: Vec<Scenario> = match checker.system(path).map_err(CannotStart::NoProject)?.system {
        Some(flat) => {
            let all = flat.project.map("scenarios");
            // One without a usable duration is refused when it is started, in words
            let duration = |s: &mm_types::Value| Time::new(u64::try_from(checker.units.nanoseconds(s.get("duration")?).ok()?).ok()?).ok();
            all.iter().map(|(name, s)| Scenario { name: name.clone(), duration: duration(s).unwrap_or(Time::ZERO) }).collect()
        }
        // `prepare` finds the same errors and says them
        None => vec![],
    };
    // The length is not the question here, so a project without a scenario has an answer too
    let ways = scenarios.iter().map(|s| Some(s.name.clone())).chain(scenarios.is_empty().then_some(None));
    let mut why = None;
    for scenario in ways {
        match prepare(path, &mut checker, &Wishes { scenario, end: Some(Time::ZERO) }, lists) {
            Ok(p) => return Ok(Look { project: p.system.project, starts: p.starts, scenarios, pace: p.pace }),
            Err(no) => why = why.or(Some(no)),
        }
    }
    Err(why.unwrap_or_else(|| CannotStart::NotYet(vec!["the project has no way to run".into()])))
}

/// The project file and its drawing as they lie on the disk now: name to fingerprint, as `mechmesh view` gives them.
pub(crate) fn files(path: &Path) -> Files {
    let path: PathBuf = resolve(path);
    let path = if path.is_dir() { path.join("project.yaml") } else { path };
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let layout = name.strip_suffix(".yaml").map(|name| format!("{name}.layout.yaml"));
    let print = |name: String| {
        let file = path.with_file_name(&name);
        // A drawing that is a link counts as missing: it may lead out of the folder
        let there = file == path || file.symlink_metadata().is_ok_and(|about| about.is_file());
        let print = there.then(|| std::fs::read(&file).ok()).flatten().map(|bytes| fingerprint(&bytes));
        (name, print)
    };
    std::iter::once(name.clone()).chain(layout).map(print).collect()
}
