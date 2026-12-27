//! `rename` and `remove` know the places that came with stand-in lists and with tests that need each other.

use mm_check::{Checker, Places};
use serde_json::{Value as Json, json};
use std::fs;
use std::path::{Path, PathBuf};

const PROJECT: &str = "format: 1
kind: project
name: p
libraries: { lib: core }
world: { start: \"2026-06-01T10:00:00Z\", seed: 1 }
components:
  a:
    type: lib/board
    stand_in:
      video: { port: e0, every: 10ms, ethernet: { to: b.e0, type: 0x88B5, size: 100 } }
      hello: { port: s0, at: [1s], text: x }
  b: { type: lib/board }
links:
  w: { cable: lib/cord, ports: [a.e0, b.e0] }
tests:
  runs: { check: b.open, equals: true }
  later: { check: a.open, equals: true, needs: [runs] }
  last: { check: a.open, equals: true, needs: [later] }
  own: { check: a.open, equals: true }
scenarios:
  s:
    duration: 10s
    tests:
      own: { check: b.open, equals: true }
      inside: { check: a.open, equals: true, needs: [own] }
      outside: { check: a.open, equals: true, needs: [last] }
      free: { check: a.open, equals: true }
";

fn project(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("uses_{name}"));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("project.yaml"), PROJECT.replace("b.open", "b.e0.open").replace("a.open", "a.e0.open")).unwrap();
    folder.join("project.yaml")
}

fn ask(file: &Path, op: Json) -> Result<Json, Json> {
    let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/m3/core");
    let mut checker = Checker::new(Places { root: file.parent().unwrap().to_path_buf(), core, sources: None });
    let (answer, is_ok) = checker.edit(file, &json!({ "form": "edit-1", "ops": [op] }).to_string(), false, &mut || {}).unwrap();
    let mut answer: Json = serde_json::from_str(&answer).unwrap();
    if is_ok { Ok(answer["ok"].take()) } else { Err(answer["error"].take()) }
}

#[test]
fn a_new_name_reaches_the_list_of_a_stand_in() {
    let file = project("rename");
    ask(&file, json!({ "rename": { "on": { "kind": "part", "path": "b" }, "name": "camera" } })).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("to: camera.e0") && !text.contains("b.e0"), "{text}");
    assert!(text.contains("needs: [later]"), "{text}");
}

/// Everything that needs a test that goes is in the one list that the user sees, also over others.
#[test]
fn a_part_that_goes_takes_the_tests_that_need_its_tests() {
    let file = project("remove");
    let things = json!([{ "kind": "part", "path": "b" }]);
    let error = ask(&file, json!({ "remove": { "things": things } })).unwrap_err();
    assert_eq!(error["code"], "has-uses");
    let told: Vec<&str> = error["uses"].as_array().unwrap().iter().map(|one| one["text"].as_str().unwrap()).collect();
    for wanted in [
        "the entry video in the list of a sends to b.e0",
        "the test runs checks b.e0.open",
        "the test later needs the test runs",
        "the test last needs the test later",
        "the test outside of the scenario s needs the test last",
        "the test inside of the scenario s needs the test own",
    ] {
        assert!(told.contains(&wanted), "{wanted} is not in {told:#?}");
    }
    ask(&file, json!({ "remove": { "things": things, "with_uses": true } })).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    for gone in ["video", "runs", "later", "last", "inside", "outside", "needs"] {
        assert!(!text.contains(gone), "{gone} is still there:\n{text}");
    }
    // `own` of the project stays, because only the one of the scenario checks the part.
    for stays in ["hello", "  own: { check: a.e0.open", "free"] {
        assert!(text.contains(stays), "{stays} is gone:\n{text}");
    }
}
