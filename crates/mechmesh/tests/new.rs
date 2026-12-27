//! `mechmesh new`: the file that it makes is a good project, whatever the name is.

mod edit_help;

use edit_help::{edit, run, said, work};
use serde_json::Value as Json;
use std::fs;
use std::path::Path;

/// Names that YAML reads as a number, a truth value, nothing or a date when they stand without quotes.
const NOT_PLAIN: [&str; 14] = ["7", "123", "0", "null", "true", "false", "no", "yes", "on", "1e3", "010", "0x10", "0o17", "2026-06-01"];

/// The project is read by the checker and by `edit`, and it has this name.
fn is_good(folder: &Path, name: &str) {
    let checked = run(folder, &["check", "."]);
    assert_eq!(checked.status.code(), Some(0), "{name}: {}", said(&checked));
    let view: Json = serde_json::from_slice(&run(folder, &["view", "."]).stdout).unwrap();
    assert_eq!(view["view"]["project"]["name"], name, "{view}");
    let before = fs::read_to_string(folder.join("project.yaml")).unwrap();
    edit(folder, "add-part lib/gps-receiver --name gps");
    let after = fs::read_to_string(folder.join("project.yaml")).unwrap();
    assert_eq!(before.lines().find(|line| line.starts_with("name:")), after.lines().find(|line| line.starts_with("name:")));
    assert!(after.contains("gps:"), "{after}");
}

#[test]
fn a_name_that_yaml_reads_as_something_else() {
    let top = work("new-names");
    for name in NOT_PLAIN {
        let output = run(&top, &["new", name]);
        assert_eq!(output.status.code(), Some(0), "{name}: {}", said(&output));
        is_good(&top.join(name), name);
        let other = format!("by-name-{name}");
        let output = run(&top, &["new", &other, "--name", name]);
        assert_eq!(output.status.code(), Some(0), "{name}: {}", said(&output));
        is_good(&top.join(&other), name);
    }
}
