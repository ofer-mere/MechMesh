//! What `place --forget` says at the terminal when it replaces a drawing that cannot be read.
//!
//! The old text stands only in the answer that `--json` prints, and `take-back` needs that answer. So an answer in words must not promise an undo:
//! it names `--json` and `take-back`. The refusal that sends a person to `place --forget` names `--json` too, while there is still time. With `--json`
//! nothing of this is said, because there the promise is true. Only these words are looked for, never whole sentences.

mod edit_help;

use edit_help::{run, said, walk_file, work};
use serde_json::Value as Json;
use std::fs;
use std::path::PathBuf;

const LAYOUT: &str = "project.layout.yaml";
const WRONG: &str = "format: 1\nkind: layout\ncomponents:\n  gps:\n    at: [\"a\", {}]\n";
const PROMISE: &str = "Undo brings it back";

fn folder(name: &str) -> PathBuf {
    let folder = work(&format!("forget-words-{name}"));
    fs::write(folder.join("project.yaml"), walk_file("05-connected.yaml")).unwrap();
    fs::write(folder.join(LAYOUT), WRONG).unwrap();
    folder
}

#[test]
fn in_words_only_json_holds_the_old_text() {
    let folder = folder("done");
    // The dry run first: it leaves the drawing for the second one
    for (more, stays) in [(&["--dry-run"][..], true), (&[][..], false)] {
        let output = run(&folder, &[&["edit", ".", "place", "--forget"], more].concat());
        let said = said(&output);
        assert_eq!(output.status.code(), Some(0), "{said}");
        assert_eq!(fs::read_to_string(folder.join(LAYOUT)).unwrap() == WRONG, stays, "{said}");
        assert!(said.contains("could not be read"), "{said}");
        assert!(!said.contains(PROMISE), "nothing holds the old text, but it says: {said}");
        assert!(said.contains("--json") && said.contains("take-back"), "{said}");
    }
}

#[test]
fn in_words_the_refusal_names_json_too() {
    let folder = folder("refused");
    for asked in [&["place", "gps", "3", "4"][..], &["rename", "gps", "g2"]] {
        let output = run(&folder, &[&["edit", "."], asked].concat());
        let said = said(&output);
        assert_eq!(output.status.code(), Some(1), "{said}");
        assert!(said.contains("place --forget") && said.contains("--json"), "{said}");
        assert_eq!(fs::read_to_string(folder.join(LAYOUT)).unwrap(), WRONG);
    }
}

#[test]
fn with_json_the_answer_is_as_before() {
    let folder = folder("json");
    let answer = |asked: &[&str], code: i32| -> Json {
        let output = run(&folder, &[&["edit", "."], asked, &["--json"]].concat());
        assert_eq!(output.status.code(), Some(code), "{}", said(&output));
        serde_json::from_slice(&output.stdout).unwrap()
    };
    let refusal = answer(&["place", "gps", "3", "4"], 1);
    let text = refusal["error"]["text"].as_str().unwrap();
    assert!(text.contains("place --forget") && !text.contains("--json"), "{text}");
    for asked in [&["place", "--forget", "--dry-run"][..], &["place", "--forget"]] {
        let done = answer(asked, 0);
        let note = done["ok"]["notes"][0].as_str().unwrap();
        assert!(note.starts_with("The old project.layout.yaml could not be read: ") && note.contains(PROMISE) && !note.contains("--json"), "{note}");
    }
    assert_ne!(fs::read_to_string(folder.join(LAYOUT)).unwrap(), WRONG);
}
