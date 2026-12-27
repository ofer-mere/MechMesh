//! `mechmesh compare` on recordings of real runs: what it says and its exit code.

mod run_support;

use run_support::*;
use std::fs;

#[test]
fn a_changed_byte_is_named() {
    let place = Place::new("byte");
    let a = place.recorded(&projects()[0], "a", &[], 0);
    let text = String::from_utf8(bytes(&a)).unwrap();
    // The second byte of the first line: e becomes d
    let (at, _) = text.match_indices("\"data\":\"65\"").next().unwrap();
    let time = "\"time_ns\":2427044";
    assert!(text[..at].rsplit('\n').next().unwrap().contains(time));
    let b = place.write("b/recording.jsonl", &format!("{}\"data\":\"64\"{}", &text[..at], &text[at + 11..]));
    let said = place.compare(&a, &b);
    assert_eq!(said.status.code(), Some(1), "{}", words(&said));
    for part in ["0.002427044 s", "link cable", "from byte 0 on", "different"] {
        assert!(words(&said).contains(part), "{part}: {}", words(&said));
    }
}

#[test]
fn a_recording_that_was_cut_off() {
    let place = Place::new("cut");
    let a = place.recorded(&projects()[0], "a", &[], 0);
    let text = bytes(&a);
    for (name, length) in [("middle", text.len() / 2), ("before-the-end", text.len() - 1)] {
        let cut = place.write(&format!("{name}/recording.jsonl"), "");
        fs::write(&cut, &text[..length]).unwrap();
        for (one, other) in [(&a, &cut), (&cut, &a), (&cut, &cut)] {
            let said = place.compare(one, other);
            assert!(said.status.code().is_some_and(|code| code != 0) && words(&said).contains("did not finish"), "{name}: {}", words(&said));
        }
        assert_eq!(place.compare(&cut, &cut).status.code(), Some(2), "two unfinished runs are never equal");
    }
}

/// The first difference helps also then, but how the rest compares nobody knows. So the exit code is not the one of two whole runs.
#[test]
fn a_difference_before_the_end_of_a_run_that_did_not_finish() {
    let place = Place::new("both");
    let a = place.recorded(&projects()[0], "a", &[], 0);
    let text = String::from_utf8(bytes(&a)).unwrap();
    let changed = text.replacen("\"data\":\"65\"", "\"data\":\"64\"", 1);
    assert_ne!(text, changed);
    let cut = place.write("cut/recording.jsonl", &changed[..changed.len() / 2]);
    for (one, other) in [(&a, &cut), (&cut, &a)] {
        let said = place.compare(one, other);
        assert_eq!(said.status.code(), Some(2), "{}", words(&said));
        assert!(words(&said).contains("the first difference, at line") && words(&said).contains("did not finish"), "{}", words(&said));
    }
}

#[test]
fn a_different_start_is_named_and_the_records_are_still_compared() {
    let place = Place::new("start");
    let project = &projects()[1];
    let text = fs::read_to_string(project.join("project.yaml")).unwrap();
    let other = place.write("other/project.yaml", &text.replace("seed: 1", "seed: 2"));
    let said = place.compare(&place.recorded(project, "1", &[], 0), &place.recorded(&other, "2", &[], 0));
    assert_eq!(said.status.code(), Some(1));
    assert!(words(&said).contains("system.seed is \"1\"") && words(&said).contains("the first difference, at line"), "{}", words(&said));
}

#[test]
fn what_cannot_be_compared() {
    let place = Place::new("cannot");
    let a = place.recorded(&projects()[0], "a", &[], 0);
    let other = place.write("text.txt", "hello\n");
    for bad in [place.0.join("nothing"), other] {
        assert_eq!(place.compare(&a, &bad).status.code(), Some(2));
    }
}

#[test]
fn what_run_refuses_at_the_command_line() {
    let place = Place::new("words");
    let project = &projects()[0];
    let refused = |more: &[&str], word: &str| {
        let said = place.run(project).args(more).output().unwrap();
        assert!(said.status.code() == Some(2) && words(&said).contains(word), "{more:?}: {}", words(&said));
    };
    refused(&["--for", "10"], "is not a time");
    refused(&["--for", "2520h"], "104 days");
    refused(&["--scenario", "nothing"], "ten_seconds");
    refused(&["--order", "sideways"], "by-name");
    refused(&["--processes", "two"], "each");
    // A folder with something in it is never written into
    let full = place.write("full/notes.txt", "mine");
    refused(&["--out", full.parent().unwrap().to_str().unwrap()], "not empty");
    assert_eq!(fs::read_dir(full.parent().unwrap()).unwrap().count(), 1);
    // The hidden option is not in the help, and the exit codes are
    let help = words(&place.command("run").arg("--help").output().unwrap());
    assert!(!help.contains("--order") && help.contains("could not start"), "{help}");
}
