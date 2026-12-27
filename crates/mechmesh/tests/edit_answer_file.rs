//! `take-back` with a file that a person hands over: what is wrong with it is said about that file. And the layout file
//! has the same limit as the project.

mod edit_help;

use edit_help::{edit, run, said, walk_file, work};
use serde_json::{Value as Json, json};
use std::fs;
use std::path::{Path, PathBuf};

fn folder(name: &str) -> PathBuf {
    let folder = work(name);
    fs::write(folder.join("project.yaml"), walk_file("05-connected.yaml")).unwrap();
    folder
}

/// Do the edit, and keep its answer as a person would.
fn keep(folder: &Path, words: &[&str]) -> Json {
    let output = run(folder, &[&["edit", ".", "--json"], words].concat());
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    fs::write(folder.join("answer.json"), &output.stdout).unwrap();
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn a_fault_in_the_file_has_the_name_of_the_file() {
    let folder = folder("answer-fault");
    let good = keep(&folder, &["add-body", "--name", "mast"]);
    let project = fs::read(folder.join("project.yaml")).unwrap();
    let patch = "/ok/patch";
    let faults: [(&str, &str, Json, i32); 6] = [
        ("no list of files", patch, json!({ "form": "patch-1" }), 2),
        ("no patch at all", patch, json!([1]), 2),
        ("a key too many", "/ok/patch/files/0/file", json!({ "x": 1 }), 2),
        ("a number for a text", "/ok/patch/files/0/splices/0/old", json!(1), 2),
        ("another file", "/ok/patch/files/0/file", json!("../evil.yaml"), 1),
        ("a splice beyond the end", "/ok/patch/files/0/splices/0/at", json!(1_000_000), 1),
    ];
    for (what, place, value, code) in faults {
        let mut wrong = good.clone();
        *wrong.pointer_mut(place).unwrap() = value;
        fs::write(folder.join("answer.json"), wrong.to_string()).unwrap();
        let output = run(&folder, &["edit", ".", "take-back", "answer.json"]);
        let words = said(&output);
        assert_eq!(output.status.code(), Some(code), "{what}: {words}");
        assert!(words.contains("mechmesh: answer.json"), "{what}: {words}");
        // The person never saw the request that the program makes of it.
        assert!(!words.contains("request") && !words.contains("column"), "{what}: {words}");
        assert_eq!(fs::read(folder.join("project.yaml")).unwrap(), project);
    }
    // This is no fault of the file.
    fs::write(folder.join("answer.json"), good.to_string()).unwrap();
    edit(&folder, "add-body --name other");
    let words = said(&run(&folder, &["edit", ".", "take-back", "answer.json"]));
    assert!(words.contains("mechmesh: project.yaml was changed since"), "{words}");
}

#[test]
fn the_places_that_are_gone_are_said() {
    let folder = folder("answer-places");
    keep(&folder, &["place", "gps", "1", "2"]);
    let output = run(&folder, &["edit", ".", "take-back", "answer.json"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(said(&output).contains("Note: project.layout.yaml is gone, and with it all places of the drawing"), "{}", said(&output));
    assert!(!folder.join("project.layout.yaml").exists());
    // Not when only some of them go back.
    edit(&folder, "place gps 1 2");
    keep(&folder, &["place", "gps", "3", "4"]);
    let output = run(&folder, &["edit", ".", "take-back", "answer.json"]);
    assert!(!said(&output).contains("Note:"), "{}", said(&output));
}

#[test]
fn a_layout_that_would_be_too_large() {
    let folder = folder("answer-large");
    let file = folder.join("project.layout.yaml");
    let begin = "format: 1\nkind: layout\n#";
    fs::write(&file, format!("{begin}{}\n", "x".repeat(8 * 1024 * 1024 - begin.len() - 5))).unwrap();
    let before = fs::read(&file).unwrap();
    let output = run(&folder, &["edit", ".", "place", "gps", "1", "2"]);
    assert_eq!(output.status.code(), Some(1), "{}", said(&output));
    assert!(said(&output).contains("project.layout.yaml would be larger than 8 MiB"), "{}", said(&output));
    assert!(fs::read(&file).unwrap() == before);
    edit(&folder, "add-body");
}
