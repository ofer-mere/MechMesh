//! Every call that has to do with code from outside this program: its fingerprint, the user's mark, and the helper for parts in Python.

use crate::CannotStart;
use mm_host::{Launch, NoPermit, Permit, Program, Starts, Store, python_version};
use std::path::{Path, PathBuf};

/// SHA-256 of the code that a launch line starts. It refuses a link in the place of a file.
pub(crate) fn fingerprint(launch: &Launch) -> Result<String, String> {
    launch.fingerprint()
}

/// The user's permits for all of `starts`. This asks nobody and never gives a permit itself.
pub(crate) fn permits(starts: &Starts) -> Result<Vec<Permit>, CannotStart> {
    if starts.launches().is_empty() {
        return Ok(vec![]);
    }
    Store::of_the_user().map_err(CannotStart::Pc)?.permits(starts).map_err(|e| match e {
        NoPermit::NotTrusted => CannotStart::NotTrusted(Box::new(starts.clone())),
        NoPermit::BadStore(why) => CannotStart::Pc(why),
    })
}

/// The process of the part that this launch line starts.
pub(crate) fn program(launch: &Launch, permits: &[Permit], helper: Option<&Path>) -> Result<Program, String> {
    let permit = permits.iter().find(|p| p.launch() == launch);
    let permit = permit.ok_or_else(|| format!("this is a fault in MechMesh, not in the project: there is no permit for {}", launch.line()))?;
    let helper = helper.ok_or("the folder with MechMesh's helper for Python parts was not found beside the program. Name it with --python-helper")?;
    Program::python(permit.clone(), helper)
}

/// The interpreter of the Python parts and what it says about its version.
pub(crate) fn python(permits: &[Permit]) -> Option<(PathBuf, Result<String, String>)> {
    permits.first().map(|permit| (permit.interpreter().to_path_buf(), python_version(permit)))
}
