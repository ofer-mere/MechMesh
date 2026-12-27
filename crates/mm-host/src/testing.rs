//! Help for the unit tests of this crate.

use std::path::PathBuf;

/// An empty folder for one test, beside the test program, so that nothing is written outside the build folder.
pub fn folder(name: &str) -> PathBuf {
    let program = std::env::current_exe().unwrap();
    let folder = program.parent().unwrap().join(format!("mm-host-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder.canonicalize().unwrap()
}
