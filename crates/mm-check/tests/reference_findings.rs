//! The whole checker against the reference checker, on every file of `library/` and `examples/`.
//!
//! `tests/data/findings/` holds, for each target, what the reference (the Python prototype)
//! prints: one line per finding, the summary and the exit code. The targets are the core
//! library, every definition file on its own, every example project and its helper files,
//! and the 165 files of `examples/broken`, each of which is wrong in exactly one way.
//!
//! Level, rule, place, words and order must all be the same. The reference ran without the
//! stored copies of makers' documents, as this test does, so quotes are reported as
//! "not compared" on both sides.
//!
//! The expected files were written by the reference; `docs/checker/README.md` says what that means today.

use mm_check::{Checker, Places, Report, resolve};
use std::path::{Path, PathBuf};

fn repository() -> PathBuf {
    resolve(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

/// What the command line prints for one target.
fn output(target: &str) -> String {
    let root = repository();
    let mut checker = Checker::new(Places { root: root.clone(), core: root.join("library"), sources: None });
    let mut report = Report::new();
    checker.check_file(&resolve(&root.join(target)), &mut report);
    let mut out: Vec<String> = report.items().iter().map(ToString::to_string).collect();
    out.push(report.summary());
    out.push(format!("exit {}", i32::from(report.has_errors())));
    out.join("\n") + "\n"
}

#[test]
fn agrees_with_the_reference_checker() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/findings");
    let targets = std::fs::read_to_string(data.join("targets.txt")).unwrap();
    let mut wrong = Vec::new();
    let mut total = 0;
    for target in targets.lines().filter(|t| !t.is_empty()) {
        total += 1;
        let expected = std::fs::read_to_string(data.join(format!("{}.txt", target.replace('/', "__")))).unwrap();
        let got = output(target);
        if got != expected {
            let first = expected
                .lines()
                .zip(got.lines())
                .find(|(a, b)| a != b)
                .map(|(a, b)| format!("\n  reference: {a}\n  here:      {b}"))
                .unwrap_or_else(|| "\n  one has more lines".to_string());
            wrong.push(format!("{target}: {} lines in the reference, {} here; first difference:{first}", expected.lines().count(), got.lines().count()));
        }
    }
    assert!(wrong.is_empty(), "{} of {total} targets differ from the reference:\n{}", wrong.len(), wrong[..wrong.len().min(10)].join("\n"));
    assert_eq!(total, 229);
}

/// All expected files as one number (FNV-1a, 64 bits), so that a change of a single character shows.
fn sum_of<'t>(texts: impl Iterator<Item = &'t str>) -> u64 {
    texts.flat_map(|text| text.bytes().chain([0])).fold(0xcbf2_9ce4_8422_2325, |sum, byte| (sum ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

/// `docs/checker/changed-findings.md` lists each line that differs from what the prototype wrote.
/// With all entries taken back, the files must be the ones of the prototype.
#[test]
fn the_list_of_changes_is_complete() {
    const OF_THE_PROTOTYPE: u64 = 0x7ff6_fbca_fd67_2e38;
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/findings");
    let targets = std::fs::read_to_string(data.join("targets.txt")).unwrap();
    let mut texts: Vec<(&str, Vec<String>)> = targets
        .lines()
        .filter(|t| !t.is_empty())
        .map(|t| (t, std::fs::read_to_string(data.join(format!("{}.txt", t.replace('/', "__")))).unwrap().lines().map(str::to_string).collect()))
        .collect();
    let list = std::fs::read_to_string(repository().join("docs/checker/changed-findings.md")).unwrap();
    // An old line "nothing" means that the line is new. A new line "nothing" says where the old one stood, or that the whole file is gone.
    let line_of = |text: &str| text.strip_prefix('`').and_then(|text| text.strip_suffix('`')).map(str::to_string);
    let (mut target, mut old, mut entries, mut from) = ("", None, 0, 0);
    for line in list.lines() {
        if let Some(name) = line.strip_prefix("### ") {
            (target, from) = (name, 0);
            if !texts.iter().any(|(known, _)| *known == name) {
                // A file that left. The targets of one folder stand in the order of their names.
                let folder = |path: &str| path.rsplit_once('/').map(|(folder, _)| folder.to_string());
                let at = texts.iter().position(|(other, _)| folder(other) == folder(name) && *other > name);
                texts.insert(at.unwrap_or_else(|| panic!("there is no target {name}, and no place where it stood")), (name, Vec::new()));
            }
        } else if let Some(text) = line.strip_prefix("- old: ") {
            old = line_of(text);
        } else if let Some(text) = line.strip_prefix("  - new: ") {
            entries += 1;
            let (_, lines) = texts.iter_mut().find(|(name, _)| *name == target).unwrap_or_else(|| panic!("there is no target {target}"));
            if text == "nothing, the file is gone" {
                lines.push(old.take().unwrap());
                continue;
            }
            if let Some(next) = text.strip_prefix("nothing, it stood before ") {
                let next = line_of(next).unwrap();
                let at = from + lines[from..].iter().position(|line| *line == next).unwrap_or_else(|| panic!("{target} does not have the line {next}"));
                lines.insert(at, old.take().unwrap());
                from = at + 1;
                continue;
            }
            let new = line_of(text);
            let at = new.as_ref().map(|new| from + lines[from..].iter().position(|line| line == new).unwrap_or_else(|| panic!("{target} does not have the line {new}")));
            match (at, old.take()) {
                (Some(at), Some(old)) => {
                    lines[at] = old;
                    from = at + 1;
                }
                (Some(at), None) => {
                    lines.remove(at);
                    from = at;
                }
                _ => panic!("{target}: a line that is gone needs the words 'nothing, it stood before' and the next line"),
            }
        }
    }
    assert!(list.contains(&format!("**Entries: {entries}.**")), "the list has {entries} entries, and says something else");
    let texts: Vec<String> = texts.into_iter().map(|(_, lines)| lines.join("\n") + "\n").collect();
    assert_eq!(sum_of(texts.iter().map(String::as_str)), OF_THE_PROTOTYPE, "a line of tests/data/findings changed, and docs/checker/changed-findings.md does not say so");
}

/// Writes the expected files again, for a change that somebody decided. Each changed line then needs an entry in
/// `docs/checker/changed-findings.md`. Run it with `cargo test -p mm-check --test reference_findings -- --ignored`.
#[test]
#[ignore = "it writes the files that the other tests compare with"]
fn write_the_expected_files() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/findings");
    let targets = std::fs::read_to_string(data.join("targets.txt")).unwrap();
    for target in targets.lines().filter(|t| !t.is_empty()) {
        let file = data.join(format!("{}.txt", target.replace('/', "__")));
        let new = output(target);
        if std::fs::read_to_string(&file).ok().as_ref() != Some(&new) {
            std::fs::write(file, new).unwrap();
        }
    }
}

/// Every file of `examples/broken` says in its first line which rule it must break. It must break exactly that one.
#[test]
fn each_broken_file_fails_with_its_rule() {
    let root = repository();
    let mut names: Vec<String> = std::fs::read_dir(root.join("examples/broken"))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".yaml"))
        .collect();
    names.sort();
    assert_eq!(names.len(), 165);
    let mut wrong = Vec::new();
    for name in &names {
        let text = std::fs::read_to_string(root.join("examples/broken").join(name)).unwrap();
        let first = text.lines().next().unwrap_or("");
        let (level, expected) = match first.strip_prefix("# expect").and_then(|rest| rest.split_once(": ")) {
            Some((level, rule)) => (level.trim_start_matches('-'), rule.split_whitespace().next().unwrap_or("")),
            None => panic!("{name}: the first line does not say what to expect"),
        };
        let level = if level.is_empty() { "error" } else { level };
        let out = output(&format!("examples/broken/{name}"));
        let rules = |wanted: &str| -> Vec<String> {
            let mut found: Vec<String> =
                out.lines().filter_map(|l| l.strip_prefix(&format!("{wanted}["))).filter_map(|l| l.split_once(']')).map(|(rule, _)| rule.to_string()).collect();
            found.sort();
            found.dedup();
            found
        };
        let errors = rules("error");
        let mut got = rules(level);
        got.extend(errors.clone());
        got.sort();
        got.dedup();
        if level == "not-checked" && !["weak-evidence", "source-variant"].contains(&expected) {
            // these two come from a library part that the example uses
            got.retain(|r| r != "weak-evidence" && r != "source-variant");
        }
        if expected != "source-copy" {
            // this test runs without the stored copies of makers' documents, and the checker says so
            got.retain(|r| r != "source-copy");
        }
        let good = got == [expected] || (level == "notice" && got.iter().any(|r| r == expected) && errors.is_empty());
        if !good {
            wrong.push(format!("{name}: expected {level} {expected}, got {got:?}"));
        }
    }
    assert!(wrong.is_empty(), "{} broken files do not fail as they say:\n{}", wrong.len(), wrong.join("\n"));
}
