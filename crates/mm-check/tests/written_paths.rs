//! All written paths of a project together: a limit of ours, counted once for each part that follows a file.

use mm_check::{Checker, Places, Report};
use std::fs;
use std::path::Path;

/// The errors of a project with two robots on one file of so many points, and a cart on a file of one point.
fn errors(points: usize) -> Vec<String> {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("written_paths_{points}"));
    fs::create_dir_all(&folder).unwrap();
    // An empty line and a Windows line end are no point more.
    let path = |points: usize| (0..points).map(|k| format!("{k},0,0,0,0,0,0\r\n")).collect::<String>() + "\r\n";
    let project = "format: 1\nkind: project\nname: p\nlibraries: { lib: core }\nworld: { start: \"2026-06-01T10:00:00Z\", seed: 1 }\nbodies: { f: { motion: { by: legs } } }
components:
  legs: { type: lib/cart, run: { files: { path: ./short.csv } } }
  walk: { type: lib/own-path, count: 2, settings: { route: ./long.csv } }\n";
    for (name, text) in [("project.yaml", project), ("long.csv", &path(points)), ("short.csv", &path(1))] {
        fs::write(folder.join(name), text).unwrap();
    }
    let mut checker = Checker::new(Places { root: folder.clone(), core: Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/m3/core"), sources: None });
    let mut report = Report::new();
    checker.check_file(&folder.join("project.yaml"), &mut report);
    fs::remove_dir_all(&folder).unwrap();
    report.errors().map(ToString::to_string).collect()
}

#[test]
fn the_points_of_all_paths_are_counted() {
    assert_eq!(errors(99_999), [""; 0]);
    let found = errors(100_000);
    assert_eq!(found.len(), 1, "{found:?}");
    for word in ["path-file", "200001 points", "200000 is the limit", "long.csv with 100000 points"] {
        assert!(found[0].contains(word), "{word} is not in {found:?}");
    }
}
