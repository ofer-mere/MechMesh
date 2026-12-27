//! Small things that a review found: names, values with marks that nobody sees, and what the notes say.

mod edit_help;

use edit_help::{edit, repository, run, said, walk_file, work};
use serde_json::{Value as Json, json};
use std::fs;
use std::path::{Path, PathBuf};

fn folder(name: &str) -> PathBuf {
    let folder = work(name);
    fs::write(folder.join("project.yaml"), walk_file("05-connected.yaml")).unwrap();
    folder
}

fn text(folder: &Path) -> String {
    fs::read_to_string(folder.join("project.yaml")).unwrap()
}

fn refused(folder: &Path, words: &[&str], why: &str) {
    let before = text(folder);
    let output = run(folder, &[&["edit", "."], words].concat());
    assert_eq!(output.status.code(), Some(1), "{words:?}: {}", said(&output));
    assert!(said(&output).contains(why), "{words:?}: {}", said(&output));
    assert_eq!(text(folder), before);
}

/// Other programs refuse a file with such a mark, so it is written with its escape.
#[test]
fn a_mark_that_nobody_sees() {
    let folder = folder("notes-marks");
    for (typed, wanted) in [("a\u{1}b", "\"a\\u0001b\""), ("a\u{2028}b", "\"a\\u2028b\""), ("a\u{7f}", "\"a\\u007f\""), ("\u{feff}a", "\"\\ufeffa\"")] {
        let output = run(&folder, &["edit", ".", "set", "computer", "label", typed]);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        assert!(text(&folder).contains(&format!("label: {wanted}")), "{typed:?}: {}", text(&folder));
        let view = run(&folder, &["view", "."]);
        let view: Json = serde_json::from_slice(&view.stdout).unwrap();
        assert!(view.to_string().contains(&json!(typed).to_string()), "{typed:?}");
    }
}

#[test]
fn the_name_project() {
    let folder = folder("notes-project");
    refused(&folder, &["rename", "gps", "project"], "'project' stands for the project itself");
    refused(&folder, &["add-part", "lib/battery", "--name", "project"], "'project' stands for the project itself");
    refused(&folder, &["add-body", "--name", "project"], "'project' stands for the project itself");
    // A file that has such a part already.
    fs::write(folder.join("project.yaml"), text(&folder).replace("  battery: {", "  project: {").replace("battery.regulated", "project.regulated")).unwrap();
    edit(&folder, "set project description hello");
    edit(&folder, "set part:project label mine");
    assert!(text(&folder).contains("\ndescription: hello") && text(&folder).contains("label: mine"), "{}", text(&folder));
    edit(&folder, "rename part:project battery");
    assert!(text(&folder).contains("ports: [battery.regulated"), "{}", text(&folder));
}

#[test]
fn a_very_long_name() {
    let folder = folder("notes-long");
    let name = "a".repeat(201);
    for words in [["rename", "gps", &name], ["add-body", "--name", &name]] {
        refused(&folder, &words, "a name has at most 200 letters, and this one has 201");
    }
    edit(&folder, &format!("rename gps {}", &name[1..]));
}

/// A wrong value that the format refuses: the sentence is about the field.
#[test]
fn a_wrong_value_on_a_field() {
    let folder = folder("notes-field");
    refused(&folder, &["set", "gps.uart", "baud", "a: b"], "'baud' of gps.uart: 'a: b' is not a data-rate (example: 1bit/s)");
    refused(&folder, &["set", "gps.uart", "baud", "yes"], "'yes' is not a data-rate");
    refused(&folder, &["set", "project", "world", "seed", "many"], "'many' must be a whole number");
    refused(&folder, &["set", "project", "world", "origin", "latitude", "north"], "'north' is not");
}

/// `set` finds the value that `unset` finds.
#[test]
fn a_setting_inside_an_assembly() {
    let folder = work("notes-inside");
    edit_help::copy(&repository().join("examples/team"), &folder);
    fs::write(folder.join("project.yaml"), text(&folder).replace("../../library", "core")).unwrap();
    let line = |folder: &Path| text(folder).lines().find(|line| line.contains("gps.accuracy")).map(str::to_string);
    let before = line(&folder).unwrap();
    edit(&folder, "set robot5/gps accuracy 9m");
    let after = line(&folder).unwrap();
    assert!(after != before && after.contains("gps.accuracy: 9m"), "{after}");
    edit(&folder, "unset robot5/gps accuracy");
    assert_eq!(line(&folder), None);
}

/// The note about comments and scripts says in which lines.
#[test]
fn where_the_old_name_still_stands() {
    let folder = folder("notes-comments");
    let whole = format!("{}\n# The gps is on the roof.\n\nscenarios:\n  day:\n    # Not the gpsd.\n    duration: 10s # gps, too\n", text(&folder));
    fs::write(folder.join("project.yaml"), &whole).unwrap();
    fs::write(folder.join("project.layout.yaml"), "format: 1\nkind: layout\n# gps\n").unwrap();
    let line = |start: &str| whole.lines().position(|line| line.trim_start().starts_with(start)).unwrap() + 1;
    let output = run(&folder, &["edit", ".", "rename", "gps", "g2"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let wanted = format!(
        "Comments and scripts were not changed: a comment has the name in lines {}, {} of project.yaml; a comment has the name in line 3 of project.layout.yaml.",
        line("# The gps"),
        line("duration:")
    );
    assert!(said(&output).contains(&wanted), "{wanted}\n{}", said(&output));
}
