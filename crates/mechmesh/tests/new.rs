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
    assert_eq!(view["view"]["project"]["name"], name);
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

/// People keep project folders behind links. The project has the name that was typed, not that of the folder behind it.
#[cfg(unix)]
#[test]
fn a_folder_behind_a_link() {
    use std::os::unix::fs::symlink;
    let top = work("new-link");
    fs::create_dir(top.join("real")).unwrap();
    symlink("real", top.join("my-link")).unwrap();
    let output = run(&top, &["new", "my-link"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    is_good(&top.join("my-link"), "my-link");
    assert!(top.join("real/project.yaml").is_file() && top.join("my-link").symlink_metadata().unwrap().is_symlink());
    // A file of the project is never written through a link, also there: this one leads nowhere.
    let other = top.join("other");
    fs::create_dir(&other).unwrap();
    symlink("../elsewhere", other.join("project.yaml")).unwrap();
    symlink("other", top.join("other-link")).unwrap();
    assert_eq!(run(&top, &["new", "other-link"]).status.code(), Some(1));
    // A link that leads nowhere is no folder.
    symlink("nowhere", top.join("dangling")).unwrap();
    assert_eq!(run(&top, &["new", "dangling"]).status.code(), Some(1));
    assert!(!top.join("elsewhere").exists() && !top.join("nowhere").exists());
}

#[test]
fn the_name_of_the_folder_where_one_stands() {
    let top = work("new-here");
    for (at, typed) in [("one", "."), ("two", "../two"), ("three/below", "..")] {
        fs::create_dir_all(top.join(at)).unwrap();
        let output = run(&top.join(at), &["new", typed]);
        if typed == ".." {
            // There is a folder in it, so it is refused; the name is not looked at.
            assert_eq!(output.status.code(), Some(1), "{}", said(&output));
        } else {
            assert_eq!(output.status.code(), Some(0), "{}", said(&output));
            is_good(&top.join(at), at);
        }
    }
}

/// A folder that Git has made is empty for a person. Any other file is named, so that a hidden one is found.
#[test]
fn what_counts_as_empty() {
    let top = work("new-empty");
    fs::create_dir_all(top.join("fresh/.git")).unwrap();
    assert_eq!(run(&top, &["new", "fresh"]).status.code(), Some(0));
    assert!(top.join("fresh/project.yaml").is_file());
    let output = run(&top, &["new", "fresh"]);
    assert!(said(&output).contains("the first one is project.yaml"), "{}", said(&output));
    fs::create_dir_all(top.join("hidden")).unwrap();
    fs::write(top.join("hidden/.notes"), "mine").unwrap();
    let output = run(&top, &["new", "hidden"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(said(&output).contains("the folder has files in it, the first one is .notes"), "{}", said(&output));
}
