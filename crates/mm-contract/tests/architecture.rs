//! Which crate may know what: the table of the design as a test.
//!
//! The dependencies come from `cargo metadata`, so every way to write one is seen, also for one system only and for
//! tests. The source is searched as text. That finds mistakes; it cannot stop somebody who wants to hide something.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Rule {
    name: &'static str,
    /// Our own crates that it may use, also in tests.
    own: &'static [&'static str],
    /// Packages from outside.
    outside: &'static [&'static str],
    /// Packages from outside, in tests only.
    tests: &'static [&'static str],
}

const RULES: [Rule; 11] = [
    Rule { name: "mm-types", own: &[], outside: &["indexmap", "rust_decimal", "serde", "sha2"], tests: &[] },
    Rule { name: "mm-format", own: &["mm-types"], outside: &["indexmap", "regex", "rust_decimal", "saphyr-parser", "serde_json", "sha2"], tests: &[] },
    Rule { name: "mm-check", own: &["mm-types", "mm-format"], outside: &["indexmap", "regex", "rust_decimal", "serde", "serde_json", "sha2"], tests: &[] },
    Rule { name: "mm-contract", own: &["mm-types"], outside: &["serde"], tests: &["serde_json"] },
    Rule { name: "mm-engine", own: &["mm-types", "mm-contract"], outside: &[], tests: &[] },
    Rule { name: "mm-links", own: &["mm-types", "mm-contract"], outside: &[], tests: &[] },
    Rule { name: "mm-parts", own: &["mm-types", "mm-contract"], outside: &[], tests: &[] },
    Rule { name: "mm-host", own: &["mm-types", "mm-contract"], outside: &["serde", "serde_json", "sha2"], tests: &[] },
    Rule { name: "mm-record", own: &["mm-types", "mm-contract"], outside: &["serde", "serde_json"], tests: &[] },
    Rule {
        name: "mm-session",
        own: &["mm-types", "mm-format", "mm-check", "mm-contract", "mm-engine", "mm-links", "mm-parts", "mm-host", "mm-record"],
        outside: &["serde", "serde_json", "sha2"],
        tests: &[],
    },
    Rule { name: "mechmesh", own: &["mm-types", "mm-check", "mm-contract", "mm-host", "mm-parts", "mm-record", "mm-session"], outside: &["clap", "serde_json"], tests: &[] },
];

/// Only these read the clock of the PC: limits, pacing and the report.
const MAY_READ_THE_CLOCK: [&str; 2] = ["mm-host", "mm-session"];
/// Only this one starts a process.
const MAY_START_A_PROCESS: [&str; 1] = ["mm-host"];
/// The order of a hash map changes from run to run, so no recording may depend on one.
const NO_HASH_MAPS: [&str; 5] = ["mm-contract", "mm-engine", "mm-links", "mm-parts", "mm-record"];
/// These know no files, no processes, no network and nothing of the environment.
const NOTHING_OF_THE_PC: [&str; 5] = ["mm-types", "mm-contract", "mm-engine", "mm-links", "mm-parts"];

/// What is wrong with the dependencies `(crate, package, only for tests)`.
fn wrong_dependencies(found: &[(String, String, bool)]) -> Vec<String> {
    let mut wrong = vec![];
    for (name, package, test) in found {
        let Some(rule) = RULES.iter().find(|r| r.name == name) else {
            wrong.push(format!("{name} has no row in this test"));
            continue;
        };
        let package = package.as_str();
        if !(rule.own.contains(&package) || rule.outside.contains(&package) || (*test && rule.tests.contains(&package))) {
            wrong.push(format!("{name} must not use {package}"));
        }
    }
    wrong
}

/// Does this code (without comments and spaces) name `parent::child`, alone, in a group or with a star?
fn names(code: &str, parent: &str, child: &str) -> bool {
    code.match_indices(&format!("{parent}::")).any(|(at, found)| {
        let rest = &code[at + found.len()..];
        let Some(group) = rest.strip_prefix('{') else { return rest.starts_with('*') || words(rest).next() == Some(child) };
        let mut depth = 1;
        let end = group.find(|c| {
            depth += i32::from(c == '{') - i32::from(c == '}');
            depth == 0
        });
        let group = &group[..end.unwrap_or(group.len())];
        words(group).any(|w| w == child) || group.split(',').any(|w| w == "*")
    })
}

fn words(code: &str) -> impl Iterator<Item = &str> {
    code.split(|c: char| !(c.is_alphanumeric() || c == '_'))
}

/// What is wrong with the source of a crate.
fn wrong_source(name: &str, source: &str) -> Vec<String> {
    let lines: Vec<&str> = source.lines().map(|l| l.split("//").next().unwrap_or("")).collect();
    let has = |word: &str| lines.iter().any(|l| words(l).any(|w| w == word));
    let code: String = lines.concat().split_whitespace().collect();
    let mut wrong = vec![];
    let mut say = |bad: bool, what: &str| {
        if bad {
            wrong.push(format!("{name} must not use {what}"));
        }
    };
    if !MAY_READ_THE_CLOCK.contains(&name) {
        for word in ["Instant", "SystemTime"] {
            say(has(word) || names(&code, "std::time", word), word);
        }
    }
    if !MAY_START_A_PROCESS.contains(&name) {
        say(code.contains("Command::new(") || names(&code, "process", "Command"), "process::Command");
    }
    if NO_HASH_MAPS.contains(&name) {
        for word in ["HashMap", "HashSet"] {
            say(has(word), word);
        }
    }
    if NOTHING_OF_THE_PC.contains(&name) {
        for module in ["fs", "process", "net", "env"] {
            say(names(&code, "std", module), &format!("std::{module}"));
        }
    }
    wrong
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn metadata() -> serde_json::Value {
    let out = Command::new(env!("CARGO")).args(["metadata", "--no-deps", "--offline", "--format-version", "1"]).current_dir(root()).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}

fn text(v: &serde_json::Value) -> String {
    v.as_str().unwrap().to_string()
}

fn rust_files(folder: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn every_crate_uses_only_what_it_may() {
    let data = metadata();
    let packages = data["packages"].as_array().unwrap();
    let found: BTreeSet<String> = packages.iter().map(|p| text(&p["name"])).collect();
    assert_eq!(found, RULES.iter().map(|r| r.name.to_string()).collect(), "every crate has one row in this test");
    let mut edges = vec![];
    for p in packages {
        for d in p["dependencies"].as_array().unwrap() {
            edges.push((text(&p["name"]), text(&d["name"]), d["kind"] == "dev"));
        }
    }
    assert!(edges.len() > 40, "only {} dependencies were read", edges.len());
    assert_eq!(wrong_dependencies(&edges), [""; 0]);
}

#[test]
fn clocks_processes_hash_maps_and_files_stay_in_their_places() {
    let mut wrong = vec![];
    let mut read = 0;
    for rule in &RULES {
        let mut files = vec![];
        rust_files(&root().join("crates").join(rule.name).join("src"), &mut files);
        files.sort();
        for file in files {
            read += 1;
            wrong.extend(wrong_source(rule.name, &fs::read_to_string(&file).unwrap()).into_iter().map(|w| format!("{}: {w}", file.display())));
        }
    }
    assert!(read > 40, "only {read} files were read");
    assert_eq!(wrong, [""; 0]);
}

/// Controls: the two tests above can fail.
#[test]
fn a_forbidden_dependency_is_found() {
    let edge = |a: &str, b: &str, test| wrong_dependencies(&[(a.into(), b.into(), test)]);
    assert_eq!(edge("mm-engine", "mm-contract", false), [""; 0]);
    assert_eq!(edge("mm-engine", "mm-links", true), ["mm-engine must not use mm-links"]);
    assert_eq!(edge("mm-parts", "mm-engine", false), ["mm-parts must not use mm-engine"]);
    assert_eq!(edge("mm-contract", "serde_json", true), [""; 0]);
    assert_eq!(edge("mm-contract", "serde_json", false), ["mm-contract must not use serde_json"]);
    assert_eq!(edge("mm-new", "serde", false), ["mm-new has no row in this test"]);
}

#[test]
fn forbidden_source_is_found() {
    for (name, source, what) in [
        ("mm-engine", "let t = std::time::SystemTime::now();", "SystemTime"),
        ("mm-check", "use std::time::{Duration, Instant};", "Instant"),
        ("mm-check", "use std::time::*;", "Instant"),
        ("mm-links", "use std::collections::HashMap;", "HashMap"),
        ("mm-record", "use std::collections::{\n    BTreeMap,\n    HashSet,\n};", "HashSet"),
        ("mechmesh", "use std::process::{Command, ExitCode};", "process::Command"),
        ("mechmesh", "std::process::Command\n    ::new(\"ls\")", "process::Command"),
        ("mm-parts", "use std::{collections::BTreeMap, fs};", "std::fs"),
        ("mm-types", "std::env::var(\"SEED\")", "std::env"),
    ] {
        assert!(wrong_source(name, source).contains(&format!("{name} must not use {what}")), "{name}: {source}");
    }
    for (name, source) in [
        ("mm-host", "use std::time::Instant; use std::process::Command; use std::collections::HashMap;"),
        ("mm-session", "let t = std::time::SystemTime::now();"),
        ("mm-engine", "// a HashMap or an Instant would be wrong here\nuse std::{collections::BTreeMap, fmt};"),
        ("mechmesh", "use std::process::ExitCode; enum Command { New } let c = Command::New;"),
        ("mm-types", "env!(\"CARGO_PKG_VERSION\"); use std::collections::HashMap;"),
    ] {
        assert_eq!(wrong_source(name, source), [""; 0], "{name}: {source}");
    }
}
