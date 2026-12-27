//! Which crate may know what: the table of the design as a test.
//!
//! The dependencies come from `cargo metadata`, so every way to write one is seen, also for one system only and for
//! tests. The source is searched as text, in the whole folder of each crate: `src`, `build.rs`, `tests`, `examples` and
//! whatever else is there. That finds mistakes; it cannot stop somebody who wants to hide something.
//!
//! **Tests and examples have fewer rules.** They may read files, start processes and print, because a test has to. But a
//! test of a crate that takes part in a run may not know the clock, wait, or hang on the order of a hash map either: it
//! would not give the same result twice.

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

const RULES: [Rule; 13] = [
    Rule { name: "mm-types", own: &[], outside: &["indexmap", "rust_decimal", "serde", "sha2"], tests: &[] },
    Rule { name: "mm-format", own: &["mm-types"], outside: &["indexmap", "regex", "rust_decimal", "saphyr-parser", "serde_json", "sha2"], tests: &[] },
    Rule {
        name: "mm-check",
        own: &["mm-types", "mm-format", "mm-contract", "mm-world"],
        outside: &["indexmap", "regex", "rust_decimal", "serde", "serde_json", "sha2"],
        tests: &[],
    },
    Rule { name: "mm-contract", own: &["mm-types"], outside: &["serde"], tests: &["serde_json"] },
    Rule { name: "mm-engine", own: &["mm-types", "mm-contract"], outside: &[], tests: &[] },
    Rule { name: "mm-world", own: &["mm-types", "mm-contract"], outside: &[], tests: &[] },
    Rule { name: "mm-scenario", own: &["mm-types", "mm-contract"], outside: &[], tests: &[] },
    Rule { name: "mm-links", own: &["mm-types", "mm-contract"], outside: &[], tests: &[] },
    Rule { name: "mm-parts", own: &["mm-types", "mm-contract"], outside: &[], tests: &[] },
    Rule { name: "mm-host", own: &["mm-types", "mm-contract"], outside: &["landlock", "libc", "nix", "rustix", "serde", "serde_json", "sha2", "syscalls"], tests: &[] },
    Rule { name: "mm-record", own: &["mm-types", "mm-contract"], outside: &["serde", "serde_json"], tests: &[] },
    Rule {
        name: "mm-session",
        own: &["mm-types", "mm-format", "mm-check", "mm-contract", "mm-engine", "mm-links", "mm-parts", "mm-host", "mm-record", "mm-world", "mm-scenario"],
        outside: &["serde", "serde_json", "sha2"],
        tests: &[],
    },
    Rule { name: "mechmesh", own: &["mm-types", "mm-check", "mm-contract", "mm-host", "mm-parts", "mm-record", "mm-session"], outside: &["clap", "serde_json"], tests: &[] },
];

/// Only these read the clock of the PC or wait: limits, pacing and the report.
const MAY_READ_THE_CLOCK: [&str; 2] = ["mm-host", "mm-session"];
const CLOCK_AND_WAITING: [&str; 9] = ["Instant", "SystemTime", "UNIX_EPOCH", "elapsed", "Duration", "sleep", "park_timeout", "recv_timeout", "wait_timeout"];
/// One file more may wait, and only that. The lock of `mechmesh edit` is tried 20 times, 50 ms apart (design of milestone 2,
/// 2.4, point 3). It counts its tries and reads no clock, and no code of a run waits there.
const MAY_WAIT: (&str, [&str; 2]) = ("mechmesh/src/edit.rs", ["sleep", "Duration"]);
/// **The only file of the repository with `unsafe`:** the kernel calls of the fence that no crate offers.
const MAY_BE_UNSAFE: &str = "mm-host/src/fence/kernel.rs";
/// Only this one starts a process.
const MAY_START_A_PROCESS: [&str; 1] = ["mm-host"];
/// The order of a hash map changes from run to run, so no recording may depend on one.
const NO_HASH_MAPS: [&str; 8] = ["mm-types", "mm-contract", "mm-engine", "mm-links", "mm-parts", "mm-record", "mm-world", "mm-scenario"];
const HASH_MAPS: [&str; 3] = ["HashMap", "HashSet", "RandomState"];
/// These know no files, no processes, no network, no threads and nothing of the environment.
const NOTHING_OF_THE_PC: [&str; 7] = ["mm-types", "mm-contract", "mm-engine", "mm-links", "mm-parts", "mm-world", "mm-scenario"];
const THE_PC: [&str; 6] = ["fs", "process", "net", "env", "thread", "os"];
/// The process `mechmesh engine` writes nothing but control lines to standard output, so nothing in it may print.
const NEVER_PRINT: [&str; 10] = ["mm-types", "mm-contract", "mm-engine", "mm-links", "mm-parts", "mm-host", "mm-record", "mm-session", "mm-world", "mm-scenario"];
/// These work with every kind of link, so they know none by name. A new kind changes nothing in them.
const KNOW_NO_BUS: [&str; 3] = ["mm-engine", "mm-world", "mm-scenario"];
const BUSES: [&str; 3] = ["can", "i2c", "ethernet"];
/// Names in which `can` is an English word. Another one is added here by hand.
const NOT_A_BUS: [&str; 2] = ["can_change", "what_a_client_gets_can_be_built"];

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

/// Source without comments and without what stands in texts. So a word in a sentence is not found, and a `//` in a text
/// does not hide the rest of its line.
fn without_texts(source: &str) -> String {
    code_and_texts(source).0
}

/// The same, and what stands in the texts.
fn code_and_texts(source: &str) -> (String, Vec<&str>) {
    let mut texts = vec![];
    let mut out = String::new();
    let mut rest = source;
    while let Some(c) = rest.chars().next() {
        let raw = rest.trim_start_matches(['b', 'c']).strip_prefix('r').map(|r| (r, r.len() - r.trim_start_matches('#').len()));
        let word_before = out.ends_with(|c: char| c.is_alphanumeric() || c == '_');
        if rest.starts_with("//") {
            rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
        } else if rest.starts_with("/*") {
            let mut depth = 0;
            while !rest.is_empty() {
                let step = if rest.starts_with("/*") {
                    depth += 1;
                    2
                } else if rest.starts_with("*/") {
                    depth -= 1;
                    2
                } else {
                    rest.chars().next().map_or(1, char::len_utf8)
                };
                rest = &rest[step..];
                if depth == 0 {
                    break;
                }
            }
            out.push(' ');
        } else if let Some((text, hashes)) = raw.filter(|(r, hashes)| !word_before && r[*hashes..].starts_with('"')) {
            let end = format!("\"{}", "#".repeat(hashes));
            let text = &text[hashes + 1..];
            let at = text.find(&end).unwrap_or(text.len());
            texts.push(&text[..at]);
            rest = text.get(at + end.len()..).unwrap_or("");
            out.push_str("\"\"");
        } else if c == '"' {
            let after = after_quote(&rest[1..], '"');
            texts.push(rest[1..rest.len() - after.len()].trim_end_matches('"'));
            rest = after;
            out.push_str("\"\"");
        } else if c == '\'' && is_character(&rest[1..]) {
            rest = after_quote(&rest[1..], '\'');
            out.push_str("' '");
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    (out, texts)
}

/// What follows the closing quote. A `\` takes the next character with it.
fn after_quote(text: &str, quote: char) -> &str {
    let mut taken = false;
    for (at, c) in text.char_indices() {
        if taken {
            taken = false;
        } else if c == '\\' {
            taken = true;
        } else if c == quote {
            return &text[at + 1..];
        }
    }
    ""
}

/// After a `'`: a character like `'x'`, or the name of a lifetime?
fn is_character(rest: &str) -> bool {
    let mut next = rest.chars();
    next.next() == Some('\\') || next.next() == Some('\'')
}

/// The names of buses in this source: in `CanLine`, in `can_id`, in `time_of_can`, and in a text without a space such as "can-bus". `can` is an
/// English word too, so names in which it is one stand in [`NOT_A_BUS`], and a sentence for the user names no bus.
fn names_of_buses(source: &str) -> BTreeSet<&'static str> {
    let (code, texts) = code_and_texts(source);
    let mut found = BTreeSet::new();
    for bus in BUSES {
        let capital = format!("{}{}", bus[..1].to_uppercase(), &bus[1..]);
        let in_code = words(&code).any(|word| {
            let snake = !NOT_A_BUS.contains(&word) && word.split('_').any(|part| part.to_lowercase() == bus);
            // A capital word ends where the next one begins: `CanLine`, but not `Cancel`
            snake || word.match_indices(&capital).any(|(at, _)| !word[at + bus.len()..].starts_with(|c: char| c.is_ascii_lowercase()))
        });
        let in_texts = texts.iter().any(|text| !text.contains(char::is_whitespace) && words(text).any(|word| word.split('_').any(|part| part.to_lowercase() == bus)));
        if in_code || in_texts {
            found.insert(bus);
        }
    }
    found
}

/// What is wrong with the source of a crate. `test`: it is a test or an example.
fn wrong_source(name: &str, source: &str, test: bool) -> Vec<String> {
    let buses = if KNOW_NO_BUS.contains(&name) && !test { names_of_buses(source) } else { BTreeSet::new() };
    let source = without_texts(source);
    let has = |word: &str| words(&source).any(|w| w == word);
    let code: String = source.split_whitespace().collect();
    let mut wrong = vec![];
    let mut say = |bad: bool, what: &str| {
        if bad {
            wrong.push(format!("{name} must not use {what}"));
        }
    };
    if NO_HASH_MAPS.contains(&name) || (!test && !MAY_READ_THE_CLOCK.contains(&name)) {
        for word in CLOCK_AND_WAITING {
            say(has(word) || names(&code, "std::time", word) || names(&code, "std::thread", word), word);
        }
    }
    if NO_HASH_MAPS.contains(&name) {
        for word in HASH_MAPS {
            say(has(word), word);
        }
    }
    for bus in buses {
        say(true, &format!("the name of a bus: {bus}"));
    }
    // Code from another place would not be read here
    say(code.contains("include!"), "include!");
    say(code.contains("#[path=") || code.split("cfg_attr(").skip(1).any(|c| c.split(']').next().is_some_and(|c| c.contains(",path="))), "#[path]");
    if test {
        return wrong;
    }
    if !MAY_START_A_PROCESS.contains(&name) {
        say(code.contains("Command::new(") || names(&code, "process", "Command"), "process::Command");
    }
    if NOTHING_OF_THE_PC.contains(&name) {
        for module in THE_PC {
            say(names(&code, "std", module), &format!("std::{module}"));
        }
    }
    if NEVER_PRINT.contains(&name) {
        for word in ["print!", "println!"] {
            say(code.match_indices(word).any(|(at, _)| !code[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_')), word);
        }
    }
    wrong
}

/// The same for one file of the crate, for example `src/main.rs`.
fn wrong_file(name: &str, file: &str, source: &str, test: bool) -> Vec<String> {
    let may_wait = format!("{name}/{file}") == MAY_WAIT.0;
    let is_waiting = |wrong: &String| MAY_WAIT.1.iter().any(|word| *wrong == format!("{name} must not use {word}"));
    let mut wrong: Vec<String> = wrong_source(name, source, test).into_iter().filter(|wrong| !(may_wait && is_waiting(wrong))).collect();
    let code: String = without_texts(source).split_whitespace().collect();
    let allows = ["allow(unsafe_code", "expect(unsafe_code", "warn(unsafe_code"].iter().any(|a| code.contains(a));
    if format!("{name}/{file}") != MAY_BE_UNSAFE && (allows || words(&without_texts(source)).any(|w| w == "unsafe")) {
        wrong.push(format!("{name} must not use unsafe"));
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
    // The next test reads the folder of each crate, so nothing of a crate may be built from another folder
    for p in packages {
        // Real paths: `a/../b.rs` begins with `a` as text
        let real = |path: &Path| fs::canonicalize(path).unwrap();
        let folder = real(Path::new(p["manifest_path"].as_str().unwrap()).parent().unwrap());
        for target in p["targets"].as_array().unwrap() {
            assert!(real(Path::new(target["src_path"].as_str().unwrap())).starts_with(&folder), "{}: {} lies outside its folder", p["name"], target["src_path"]);
        }
    }
}

#[test]
fn clocks_processes_hash_maps_and_files_stay_in_their_places() {
    let mut wrong = vec![];
    let mut read = 0;
    for rule in &RULES {
        let mut files = vec![];
        let folder = root().join("crates").join(rule.name);
        rust_files(&folder, &mut files);
        files.sort();
        for file in files {
            read += 1;
            let test = ["tests", "examples", "benches"].iter().any(|t| file.starts_with(folder.join(t)));
            let inside = file.strip_prefix(&folder).unwrap().to_string_lossy();
            wrong.extend(wrong_file(rule.name, &inside, &fs::read_to_string(&file).unwrap(), test).into_iter().map(|w| format!("{}: {w}", file.display())));
        }
    }
    assert!(read > 60, "only {read} files were read");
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
        ("mm-types", "use std::collections::HashMap;", "HashMap"),
        ("mm-engine", "std::time::UNIX_EPOCH.elapsed()", "UNIX_EPOCH"),
        ("mm-engine", "use std::thread::*;", "sleep"),
        ("mm-parts", "std::thread::sleep(pause)", "sleep"),
        ("mm-record", "from.recv_timeout(core::time::Duration::ZERO)", "recv_timeout"),
        ("mm-record", "from.recv_timeout(core::time::Duration::ZERO)", "Duration"),
        ("mm-engine", "started.elapsed()", "elapsed"),
        ("mm-record", "ready.wait_timeout(guard, limit)", "wait_timeout"),
        ("mm-links", "std::thread::spawn(work)", "std::thread"),
        ("mm-links", "use std::os::unix::net::UnixStream;", "std::os"),
        ("mm-engine", "std::hash::RandomState::new()", "RandomState"),
        ("mm-engine", "println!(\"here\")", "println!"),
        ("mm-session", "print!(\"here\")", "print!"),
        ("mm-links", "let a = \"http://x\"; use std::collections::HashMap;", "HashMap"),
        ("mm-links", "let a = ('\"', r#\"\"//\"#, '\\''); use std::collections::HashMap;", "HashMap"),
        ("mm-links", "fn a<'a>(b: &'a str) { /* \" /* */ */ HashMap::new() }", "HashMap"),
        ("mm-links", "#[path = \"../../other.rs\"]\nmod other;", "#[path]"),
        ("mm-links", "#[cfg_attr(unix, path = \"../other.rs\")]\nmod other;", "#[path]"),
        ("mm-links", "include!(\"../../other.rs\");", "include!"),
    ] {
        assert!(wrong_source(name, source, false).contains(&format!("{name} must not use {what}")), "{name}: {source}");
    }
    for (name, source) in [
        ("mm-host", "use std::time::Instant; use std::process::Command; use std::collections::HashMap;"),
        ("mm-session", "let t = std::time::SystemTime::now();"),
        ("mm-engine", "// a HashMap or an Instant would be wrong here\nuse std::{collections::BTreeMap, fmt};"),
        ("mechmesh", "use std::process::ExitCode; enum Command { New } let c = Command::New;"),
        ("mm-types", "env!(\"CARGO_PKG_VERSION\"); include_str!(\"units.yaml\"); eprintln!(\"x\");"),
        ("mm-links", "let why = \"no HashMap, no \\\"Instant\\\", no println!\"; let c = b'\"'; let r = r\"sleep\";"),
    ] {
        assert_eq!(wrong_source(name, source, false), [""; 0], "{name}: {source}");
    }
    // A test may read files, start processes and print. It may not wait or hang on the order of a hash map
    assert_eq!(wrong_source("mm-links", "use std::{fs, process::Command}; println!(\"x\");", true), [""; 0]);
    assert_eq!(wrong_source("mm-links", "std::thread::sleep(pause); HashSet::new()", true), ["mm-links must not use sleep", "mm-links must not use HashSet"]);
}

/// Also in a test, and also in another file of the fence.
#[test]
fn a_second_unsafe_is_found() {
    let source = "fn a() { unsafe { b() } }";
    assert_eq!(wrong_file("mm-host", "src/fence/kernel.rs", source, false), [""; 0]);
    for (name, file, test) in
        [("mm-host", "src/fence/keeper.rs", false), ("mm-host", "tests/fence.rs", true), ("mm-links", "src/fence/kernel.rs", false), ("mechmesh", "src/main.rs", false)]
    {
        for source in [source, "#![allow(unsafe_code)]", "#[expect(unsafe_code, reason = \"\")]\nfn a() {}", "unsafe extern \"C\" { fn a(); }"] {
            assert_eq!(wrong_file(name, file, source, test), [format!("{name} must not use unsafe")], "{file}: {source}");
        }
        for source in ["#![forbid(unsafe_code)]", "#![deny(unsafe_code)] // unsafe", "let why = \"unsafe\";"] {
            assert_eq!(wrong_file(name, file, source, test), [""; 0], "{file}: {source}");
        }
    }
}

/// The engine, the record of places and the scenarios work with every link. Control: a bus that is added to one of them is found.
#[test]
fn a_bus_in_the_engine_is_found() {
    let bus = |name: &str, source: &str| wrong_source(name, source, false).iter().map(|w| w.rsplit(' ').next().unwrap().to_string()).collect::<Vec<_>>();
    for name in KNOW_NO_BUS {
        for (source, found) in [
            ("match item { Item::Can(frame) => (), _ => () }", "can"),
            ("if let Some(Line::Can(CanLine { .. })) = line {}", "can"),
            ("mod can;", "can"),
            ("fn time_of_can(bits: u64) {}", "can"),
            ("let a = can_id;", "can"),
            ("mod can_bus;", "can"),
            ("const CAN_QUEUE: u64 = 1;", "can"),
            ("name == b\"CAN\"", "can"),
            ("if spec.behaviour == \"can-bus\" {}", "can"),
            ("let port = r\"can\";", "can"),
            ("let a: OfferedEthernet;", "ethernet"),
            ("if ethernet_rate > 0 {}", "ethernet"),
            ("const I2C_CLOCK: u64 = 1;", "i2c"),
            ("fn a(line: &I2cLine) {}", "i2c"),
        ] {
            assert_eq!(bus(name, source), [found], "{name}: {source}");
        }
        for source in [
            "link.can_change(&change)?; // a CanLine of the ethernet",
            "let why = \"it can not be cut: no i2c here\";",
            "enum Kind { Cancel, Canvas } let scan = cannot(candidate);",
            "Offer::Bytes(_) => ()",
        ] {
            assert_eq!(bus(name, source), [""; 0], "{name}: {source}");
        }
    }
    assert_eq!(bus("mm-links", "mod can; mod ethernet;"), [""; 0]);
    assert_eq!(names_of_buses("let a = \"x\\\"\"; Item::Can(\"can\")"), BTreeSet::from(["can"]));
}

/// The one exception holds for one file and two words.
#[test]
fn only_the_lock_of_edit_may_wait() {
    let waits = "std::thread::sleep(std::time::Duration::from_millis(50))";
    let both = |name: &str| ["Duration", "sleep"].map(|word| format!("{name} must not use {word}")).to_vec();
    assert_eq!(wrong_file("mechmesh", "src/edit.rs", waits, false), [""; 0]);
    assert_eq!(wrong_file("mechmesh", "src/new.rs", waits, false), both("mechmesh"));
    assert_eq!(wrong_file("mechmesh", "src/edit/more.rs", waits, false), both("mechmesh"));
    assert_eq!(wrong_file("mm-check", "src/edit.rs", waits, false), both("mm-check"));
    assert_eq!(wrong_file("mechmesh", "src/edit.rs", "std::time::Instant::now()", false), ["mechmesh must not use Instant"]);
}
