//! Shared by the tests of `edit` and `new`: a work folder with copies of the examples, and the real program.
#![allow(dead_code)]

use serde_json::Value as Json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

pub fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

pub fn walk_file(name: &str) -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/walk").join(name)).unwrap()
}

pub fn copy(from: &Path, to: &Path) {
    if from.is_dir() {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            copy(&entry.path(), &to.join(entry.file_name()));
        }
    } else {
        fs::copy(from, to).unwrap();
    }
}

/// An empty work folder of this name.
pub fn work(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("edit").join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

/// The program in this folder, with the core library of the repository.
pub fn program(folder: &Path, arguments: &[&str]) -> Command {
    let mut program = Command::new(env!("CARGO_BIN_EXE_mechmesh"));
    program.current_dir(folder).env("MECHMESH_CORE", repository().join("library")).env_remove("MECHMESH_SOURCES").args(arguments);
    program
}

pub fn run(folder: &Path, arguments: &[&str]) -> Output {
    program(folder, arguments).output().unwrap()
}

pub fn said(output: &Output) -> String {
    format!("{:?} {}{}", output.status.code(), String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

/// `mechmesh edit . <words>` must work.
pub fn edit(folder: &Path, words: &str) {
    let mut arguments = vec!["edit", "."];
    arguments.extend(words.split(' '));
    let output = run(folder, &arguments);
    assert_eq!(output.status.code(), Some(0), "{words}: {}", said(&output));
}

/// Send a request on the standard input. Returns the exit code and the answer.
pub fn request(folder: &Path, target: &str, request: &str) -> (Option<i32>, Json) {
    let mut child = program(folder, &["edit", target, "--request", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), request.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    (output.status.code(), serde_json::from_slice(&output.stdout).unwrap_or_else(|_| Json::String(said(&output))))
}
