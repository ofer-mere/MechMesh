//! What the checker says about the projects and definitions that milestone 1 added, line for line.
//!
//! They have a list and expected files of their own, `tests/data/findings-m1/`, beside those of
//! `reference_findings.rs`: the Python prototype never saw them, so the Rust checker wrote them. A later example of
//! milestone 1 is one more line in `targets.txt` and one more file.

use mm_check::{Checker, Places, Report, resolve};
use std::path::{Path, PathBuf};

fn repository() -> PathBuf {
    resolve(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/findings-m1")
}

/// Each target with its expected file and what the command line prints for it today.
fn targets() -> Vec<(String, PathBuf, String)> {
    let root = repository();
    let list = std::fs::read_to_string(data().join("targets.txt")).unwrap();
    let one = |target: &str| {
        let mut checker = Checker::new(Places { root: root.clone(), core: root.join("library"), sources: None });
        let mut report = Report::new();
        checker.check_file(&resolve(&root.join(target)), &mut report);
        let mut out: Vec<String> = report.items().iter().map(ToString::to_string).collect();
        out.push(report.summary());
        out.push(format!("exit {}", i32::from(report.has_errors())));
        (target.to_string(), data().join(format!("{}.txt", target.replace('/', "__"))), out.join("\n") + "\n")
    };
    list.lines().filter(|t| !t.is_empty()).map(one).collect()
}

#[test]
fn the_findings_of_milestone_1_are_as_expected() {
    let targets = targets();
    assert!(targets.len() >= 4, "only {} targets", targets.len());
    for (target, file, got) in targets {
        assert_eq!(got, std::fs::read_to_string(file).unwrap(), "{target}");
    }
}

/// For a change that somebody decided: `cargo test -p mm-check --test milestone_1_findings -- --ignored`.
#[test]
#[ignore = "it writes the files that the other test compares with"]
fn write_the_expected_files() {
    for (_, file, got) in targets() {
        std::fs::write(file, got).unwrap();
    }
}
