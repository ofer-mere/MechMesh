//! A program that is stopped in the middle of an edit, at every call that changes a file: `--break-lock` brings both files
//! into one state, the old one or the new one, and says which.
//!
//! The program is stopped by a small library in C, `data/stop/shim.c`. Without a C compiler these tests are skipped.
#![cfg(target_os = "linux")]

mod edit_help;

use edit_help::{program, run, said, walk_file, work};
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

const LAYOUT: &str = "format: 1\nkind: layout\n\ncomponents:\n  gps: { at: [1, 2] }\n  computer: { at: [3, 4] }\n";

/// The library, built once. Nothing if there is no compiler.
fn shim() -> Option<&'static Path> {
    static SHIM: OnceLock<Option<PathBuf>> = OnceLock::new();
    let build = || {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/stop/shim.c");
        let library = work("stopped-shim").join("shim.so");
        let output = Command::new("cc").args(["-shared", "-fPIC", "-O1", "-o"]).arg(&library).arg(source).arg("-ldl").output();
        match output {
            Ok(output) => {
                assert!(output.status.success(), "{}", said(&output));
                Some(library)
            }
            Err(why) => {
                println!("skipped: there is no C compiler here ({why})");
                None
            }
        }
    };
    SHIM.get_or_init(build).as_deref()
}

/// The program with the shim. `at` is the variable and the number of the call.
fn disturbed(folder: &Path, words: &[&str], (what, n): (&str, usize)) -> Output {
    program(folder, words).env("LD_PRELOAD", shim().unwrap()).env(what, n.to_string()).output().unwrap()
}

type Folder = BTreeMap<String, String>;

fn read(folder: &Path) -> Folder {
    let entries = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path());
    entries.map(|path| (path.file_name().unwrap().to_string_lossy().into_owned(), fs::read_to_string(&path).unwrap())).collect()
}

fn write(folder: &Path, files: &Folder) {
    let _ = fs::remove_dir_all(folder);
    fs::create_dir_all(folder).unwrap();
    files.iter().for_each(|(name, text)| fs::write(folder.join(name), text).unwrap());
}

/// One edit: what the folder holds before and after it.
struct Case {
    folder: PathBuf,
    words: Vec<String>,
    old: Folder,
    new: Folder,
}

impl Case {
    fn new(test: &str, name: &str, layout: Option<&str>, words: &[&str]) -> Case {
        let folder = work(&format!("stopped-{test}-{name}"));
        fs::write(folder.join("project.yaml"), walk_file("05-connected.yaml")).unwrap();
        layout.into_iter().for_each(|text| fs::write(folder.join("project.layout.yaml"), text).unwrap());
        Case::of(folder, ["edit", "."].iter().chain(words).map(|word| word.to_string()).collect())
    }

    fn of(folder: PathBuf, words: Vec<String>) -> Case {
        let old = read(&folder);
        let output = run(&folder, &words.iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!(output.status.code(), Some(0), "{words:?}: {}", said(&output));
        let new = read(&folder);
        assert_ne!(old, new);
        Case { folder, words, old, new }
    }

    fn words(&self) -> Vec<&str> {
        self.words.iter().map(String::as_str).collect()
    }
}

/// Edits that change both files, one of them, make the layout, and take it away.
fn cases(test: &str) -> Vec<Case> {
    let request = |name: &str, ops: serde_json::Value, layout: Option<&str>| {
        let folder = work(&format!("stopped-{test}-{name}"));
        fs::write(folder.join("project.yaml"), walk_file("05-connected.yaml")).unwrap();
        layout.into_iter().for_each(|text| fs::write(folder.join("project.layout.yaml"), text).unwrap());
        fs::write(folder.join("request.json"), json!({ "form": "edit-1", "ops": ops }).to_string()).unwrap();
        Case::of(folder, ["edit", ".", "--request", "request.json"].map(str::to_string).to_vec())
    };
    let place = json!({ "place": { "places": [{ "on": { "kind": "part", "path": "gps" }, "at": [5, 5] }] } });
    let mut all = vec![
        Case::new(test, "rename", Some(LAYOUT), &["rename", "gps", "g2"]),
        Case::new(test, "remove", Some(LAYOUT), &["remove", "gps", "--with-uses"]),
        Case::new(test, "set", Some(LAYOUT), &["set", "gps.uart", "baud", "115200"]),
        Case::new(test, "place", Some(LAYOUT), &["place", "gps", "5", "5"]),
        request("first-place", json!([place, { "add-body": { "name": "x" } }]), None),
    ];
    // Undo of the last one: the project changes, and the layout goes away.
    let folder = work(&format!("stopped-{test}-undo"));
    fs::write(folder.join("project.yaml"), walk_file("05-connected.yaml")).unwrap();
    let ops = json!({ "form": "edit-1", "ops": [place, { "add-body": { "name": "x" } }] }).to_string();
    fs::write(folder.join("request.json"), ops).unwrap();
    let answer = run(&folder, &["edit", ".", "--request", "request.json"]).stdout;
    fs::write(folder.join("answer.json"), answer).unwrap();
    let undo = Case::of(folder, ["edit", ".", "take-back", "answer.json"].map(str::to_string).to_vec());
    assert!(undo.old.contains_key("project.layout.yaml") && !undo.new.contains_key("project.layout.yaml"));
    all.push(undo);
    all
}

const BREAK: [&str; 3] = ["edit", ".", "--break-lock"];

/// After `--break-lock`: one state, nothing left beside it, and the words say which state it is.
fn is_one_state(case: &Case, output: &Output, when: &str) -> bool {
    assert_eq!(output.status.code(), Some(0), "{when}: {}", said(output));
    let now = read(&case.folder);
    let is_new = now == case.new;
    assert!(is_new || now == case.old, "{when}: neither old nor new: {now:#?}\n{}", said(output));
    let words = said(output);
    if !words.contains("There was no lock") {
        assert!(words.contains(if is_new { "as after the edit" } else { "as before the edit" }), "{when}: {words}");
    }
    is_new
}

#[test]
fn stopped_at_every_call() {
    if shim().is_none() {
        return;
    }
    for case in cases("every") {
        for how in ["STOP_AT", "STOP_HALF"] {
            let mut ends = [0, 0];
            let mut n = 1;
            loop {
                write(&case.folder, &case.old);
                let output = disturbed(&case.folder, &case.words(), (how, n));
                if output.status.signal().is_none() {
                    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
                    assert_eq!(read(&case.folder), case.new);
                    break;
                }
                let when = format!("{:?} with {how}={n}", case.words);
                let left = read(&case.folder);
                let unfinished = left.iter().any(|(name, text)| name.ends_with(".mechmesh-next") && !text.is_empty());
                let output = run(&case.folder, &BREAK);
                let is_new = is_one_state(&case, &output, &when);
                // The only copy of a text is not deleted without a word.
                assert!(is_new || !unfinished || said(&output).contains("What the edit had written so far is gone"), "{when}: {}", said(&output));
                ends[usize::from(is_new)] += 1;
                n += 1;
            }
            println!("{:?} {how}: {} stops ended with the old files, {} with the new ones", case.words, ends[0], ends[1]);
            assert!(ends[0] > 0 && ends[1] > 0, "{:?}: the test does not reach both states: {ends:?}", case.words);
        }
    }
}

/// `--break-lock` itself can be stopped too. The next one goes on.
#[test]
fn stopped_again_while_it_repairs() {
    if shim().is_none() {
        return;
    }
    let case = &cases("again")[0];
    let mut count = 0;
    for first in 1.. {
        write(&case.folder, &case.old);
        if disturbed(&case.folder, &case.words(), ("STOP_AT", first)).status.signal().is_none() {
            break;
        }
        let left = read(&case.folder);
        for second in 1.. {
            write(&case.folder, &left);
            if disturbed(&case.folder, &BREAK, ("STOP_AT", second)).status.signal().is_none() {
                break;
            }
            count += 1;
            is_one_state(case, &run(&case.folder, &BREAK), &format!("stopped at {first}, and again at {second}"));
        }
    }
    assert!(count > 10, "{count}");
}

/// A call that fails: the program ends by itself, says so, and both files are old. Or the edit was done.
#[test]
fn every_call_fails_once() {
    if shim().is_none() {
        return;
    }
    for case in cases("fails") {
        for n in 1.. {
            write(&case.folder, &case.old);
            let output = disturbed(&case.folder, &case.words(), ("FAIL_AT", n));
            let when = format!("{:?} with FAIL_AT={n}", case.words);
            let now = read(&case.folder);
            let files = |all: &Folder| -> Folder { all.iter().filter(|(name, _)| !name.contains(".mechmesh-")).map(|(name, text)| (name.clone(), text.clone())).collect() };
            match output.status.code() {
                Some(0) => assert_eq!(files(&now), files(&case.new), "{when}"),
                Some(2) => assert_eq!(files(&now), files(&case.old), "{when}: {}", said(&output)),
                _ => panic!("{when}: {}", said(&output)),
            }
            if now != case.old && now != case.new {
                // A lock or a text that could not be taken away.
                is_one_state(&case, &run(&case.folder, &BREAK), &when);
            } else if output.status.code() == Some(0) && n > 20 {
                break;
            }
            if n > 60 {
                break;
            }
        }
    }
}

/// Somebody changed a file by hand after the stop: nothing is put over it, and nothing is deleted.
#[test]
fn a_file_that_changed_after_the_stop() {
    if shim().is_none() {
        return;
    }
    let case = &cases("changed")[0];
    let mut seen = 0;
    for n in 1.. {
        for name in ["project.yaml", "project.layout.yaml"] {
            write(&case.folder, &case.old);
            if disturbed(&case.folder, &case.words(), ("STOP_AT", n)).status.signal().is_none() {
                assert!(seen > 0);
                return;
            }
            let path = case.folder.join(name);
            fs::write(&path, fs::read_to_string(&path).unwrap() + "# mine\n").unwrap();
            let left = read(&case.folder);
            let output = run(&case.folder, &BREAK);
            assert!(fs::read_to_string(&path).unwrap().ends_with("# mine\n"));
            if output.status.code() != Some(0) {
                seen += 1;
                assert_eq!(output.status.code(), Some(1), "{}", said(&output));
                assert!(said(&output).contains("was changed after the edit was stopped"), "{}", said(&output));
                assert_eq!(read(&case.folder), left);
            }
        }
    }
}

/// `new` that fails leaves nothing, and one that was stopped leaves a file that the next one explains.
#[test]
fn a_new_project_that_fails_or_is_stopped() {
    if shim().is_none() {
        return;
    }
    let top = work("stopped-new");
    let mut stops = 0;
    for n in 1.. {
        let output = disturbed(&top, &["new", "a/b"], ("FAIL_AT", n));
        if output.status.code() == Some(0) {
            break;
        }
        assert_eq!(output.status.code(), Some(2), "{}", said(&output));
        // The one call that cannot be undone is the last one: taking the left file away.
        assert!(!top.join("a").exists() || top.join("a/b/project.yaml.mechmesh-next").exists(), "FAIL_AT={n}: {}", said(&output));
        let _ = fs::remove_dir_all(top.join("a"));
    }
    for n in 1.. {
        let _ = fs::remove_dir_all(top.join("a"));
        if disturbed(&top, &["new", "a/b"], ("STOP_AT", n)).status.signal().is_none() {
            break;
        }
        stops += 1;
        let output = run(&top, &["new", "a/b"]);
        if top.join("a/b/project.yaml.mechmesh-next").exists() {
            assert_eq!(output.status.code(), Some(1), "{}", said(&output));
            assert!(said(&output).contains("holds project.yaml.mechmesh-next, which a MechMesh that was stopped has left"), "{}", said(&output));
        } else {
            assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        }
    }
    assert!(stops > 2);
}
