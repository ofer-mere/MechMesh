//! The good samples of the forms that the program writes: each one is made again and compared.
//! With `MECHMESH_WRITE_SAMPLES=1` they are written instead.

use serde_json::Value as Json;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Runs in the folder of the small project, so that no answer holds a path of this PC.
/// `member` is the part of the answer that the sample shows. Empty: all of it.
struct Sample {
    file: &'static str,
    arguments: &'static [&'static str],
    code: i32,
    member: &'static str,
}

const fn sample(file: &'static str, arguments: &'static [&'static str], code: i32, member: &'static str) -> Sample {
    Sample { file, arguments, code, member }
}

/// The samples of `edit` and `new` are still written by hand, because these commands do not exist yet.
const SAMPLES: [Sample; 14] = [
    sample("files/files/good/with-a-layout.json", &["view", "."], 0, "files"),
    sample("files/files/good/without-a-layout.json", &["view", "plain"], 0, "files"),
    sample("values/values/good/small.json", &["view", "."], 0, "values"),
    sample("values/values/good/cannot-be-read.json", &["view", "plain"], 0, "values"),
    sample("library/library-answer/good/small.json", &["library", "."], 0, ""),
    sample("library/library-answer/good/refused.json", &["library", "plain"], 1, ""),
    sample("fits/fits-answer/good/small.json", &["fits", ".", "station.uart"], 0, ""),
    sample("fits/fits-answer/good/an-antenna.json", &["fits", ".", "relay1.antenna"], 0, ""),
    sample("fits/fits-answer/good/without-a-link.json", &["fits", ".", "buoy.antenna", "--without", "sea"], 0, ""),
    sample("fits/fits-answer/good/refused.json", &["fits", ".", "station.can"], 1, ""),
    sample("fits/fits-answer/good/inside-an-assembly.json", &["fits", ".", "buoy/radio.uart"], 1, ""),
    sample("fits/fits-answer/good/all-copies.json", &["fits", ".", "relay.uart"], 1, ""),
    sample("fits/fits-answer/good/no-such-link.json", &["fits", ".", "station.uart", "--without", "land"], 1, ""),
    sample("fits/fits-answer/good/cannot-be-read.json", &["fits", "plain", "station.uart"], 1, ""),
];

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../proto/samples/m2")
}

fn made(sample: &Sample) -> String {
    let mut program = Command::new(env!("CARGO_BIN_EXE_mechmesh"));
    program.current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/m2")).env_remove("MECHMESH_CORE").env_remove("MECHMESH_SOURCES");
    let output = program.args(sample.arguments).output().unwrap();
    assert_eq!(output.status.code(), Some(sample.code), "{:?}: {}{}", sample.arguments, String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    let answer: Json = serde_json::from_slice(&output.stdout).unwrap();
    let shown = if sample.member.is_empty() { &answer } else { &answer[sample.member] };
    format!("{}\n", serde_json::to_string_pretty(shown).unwrap())
}

#[test]
fn every_good_sample_is_what_the_program_writes() {
    let mut old = Vec::new();
    for sample in &SAMPLES {
        let (path, is) = (folder().join(sample.file), made(sample));
        if std::env::var_os("MECHMESH_WRITE_SAMPLES").is_some() {
            std::fs::write(&path, &is).unwrap();
        }
        if std::fs::read_to_string(&path).ok().as_ref() != Some(&is) {
            old.push(sample.file);
        }
    }
    assert!(old.is_empty(), "these samples are old. Run this test with MECHMESH_WRITE_SAMPLES=1, and read what changed: {old:?}");
}

/// The project of the samples is right, so that they show what a person usually sees.
#[test]
fn the_project_of_the_samples_has_no_mistake() {
    let mut program = Command::new(env!("CARGO_BIN_EXE_mechmesh"));
    program.current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/m2")).env_remove("MECHMESH_CORE").env_remove("MECHMESH_SOURCES");
    let output = program.args(["check", "."]).output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stdout));
}

/// No good sample of these forms is written by hand.
#[test]
fn every_good_sample_has_a_recipe() {
    let mut there = BTreeSet::new();
    for form in ["files/files", "values/values", "library/library-answer", "fits/fits-answer"] {
        for file in std::fs::read_dir(folder().join(form).join("good")).unwrap() {
            there.insert(format!("{form}/good/{}", file.unwrap().file_name().to_str().unwrap()));
        }
    }
    assert_eq!(there, SAMPLES.iter().map(|sample| sample.file.to_string()).collect::<BTreeSet<_>>());
}
