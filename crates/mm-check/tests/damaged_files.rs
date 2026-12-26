//! Damaged copies of the example files. The checker may find anything in them, but it must not panic.

use mm_check::{Checker, Places, Report, resolve};
use serde_json::Value as Json;
use std::collections::HashSet;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

/// A small generator of random numbers (SplitMix64). The same seed gives the same files on every PC.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn one<'t, T>(&mut self, of: &'t [T]) -> &'t T {
        &of[self.below(of.len())]
    }
}

/// Values that are allowed somewhere and wrong nearly everywhere else.
const VALUES: [&str; 32] = [
    "0",
    "1",
    "-1",
    "2.0",
    "1.5",
    "1000",
    "10000",
    "4294967296",
    "9223372036854775808",
    "170141183460469231731687303715884105727",
    "99999999999999999999999999999.9",
    "0x1F",
    "true",
    "\"\"",
    "a",
    "x-y",
    "a.b.c",
    "lib/x",
    "this/x",
    "$(name)",
    "$(index)",
    "../x",
    "0V",
    "3.3V",
    "1e",
    "10ms",
    "0Hz",
    "100%",
    "[]",
    "{}",
    "[1, 2, 3]",
    "{ a: 1 }",
];

/// Change one or two places of a file so that it is still YAML most of the time.
fn damage(text: &str, random: &mut Random) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    for _ in 0..1 + random.below(2) {
        let at = random.below(lines.len());
        let line = lines[at].clone();
        match random.below(6) {
            // Another value after a key.
            0..=2 => {
                let ends: Vec<usize> = line.match_indices(": ").map(|(i, _)| i + 2).collect();
                if !ends.is_empty() {
                    let from = *random.one(&ends);
                    let to = line[from..].find([',', '}', ']']).map_or(line.len(), |n| from + n);
                    lines[at] = format!("{}{} {}", &line[..from], random.one(&VALUES), &line[to..]);
                }
            }
            // A word from another place of the same file.
            3 => {
                let words: Vec<&str> = text.split(|c: char| !c.is_ascii_alphanumeric() && !"_-./".contains(c)).filter(|w| w.len() > 1).collect();
                let (old, new) = (*random.one(&words), *random.one(&words));
                lines[at] = line.replacen(old, new, 1);
                if lines[at] == line {
                    lines = lines.join("\n").replacen(old, new, 1).lines().map(str::to_string).collect();
                }
            }
            4 => {
                lines.remove(at);
            }
            // A line twice, or in another place.
            _ => {
                let to = random.below(lines.len());
                lines.insert(to, line);
            }
        }
        if lines.is_empty() {
            break;
        }
    }
    lines.join("\n") + "\n"
}

fn repository() -> PathBuf {
    resolve(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

/// All YAML files below a folder, sorted, so that the test is the same on every PC.
fn yaml_files(folder: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            yaml_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "yaml") {
            out.push(path);
        }
    }
}

/// Copy a folder, only its YAML files.
fn copy(from: &Path, to: &Path) {
    let mut files = Vec::new();
    yaml_files(from, &mut files);
    for file in files {
        let new = to.join(file.strip_prefix(from).unwrap());
        fs::create_dir_all(new.parent().unwrap()).unwrap();
        fs::copy(&file, new).unwrap();
    }
}

/// The view of a project: it can be read, it holds the same findings, and every finding is about something that is there.
fn check_view(checker: &mut Checker, target: &Path, found: &[String]) {
    let Ok(view) = checker.view(target) else {
        // Not a project. A file that cannot be read has a view, so nothing is hidden here.
        assert!(!fs::read_to_string(target).unwrap().lines().any(|line| line == "kind: project"));
        return;
    };
    assert_eq!(view.report().items().iter().map(ToString::to_string).collect::<Vec<_>>(), found);
    let mut text = Vec::new();
    view.write(&mut text).unwrap();
    let all: Json = serde_json::from_slice(&text).unwrap();
    let mut things: HashSet<(&str, String)> = HashSet::from([("project", String::new())]);
    for (list, kind) in [("parts", "part"), ("links", "link"), ("bodies", "body")] {
        for thing in all["view"][list].as_array().unwrap() {
            let path = thing["path"].as_str().unwrap();
            assert!(!path.is_empty());
            assert!(things.insert((kind, path.to_string())), "two of {kind} {path}");
            for port in thing["ports"].as_array().into_iter().flatten() {
                assert!(things.insert(("port", format!("{path}.{}", port["name"].as_str().unwrap()))), "two ports with one name in {path}");
            }
        }
    }
    for link in all["view"]["links"].as_array().unwrap() {
        for end in link["ends"].as_array().unwrap() {
            let port = format!("{}.{}", end["part"].as_str().unwrap(), end["port"].as_str().unwrap());
            assert!(things.contains(&("port", port)), "an end that leads nowhere: {end}");
        }
    }
    for finding in all["findings"]["findings"].as_array().unwrap() {
        let on = &finding["on"];
        assert!(things.contains(&(on["kind"].as_str().unwrap(), on["path"].as_str().unwrap().to_string())), "{finding}");
    }
}

/// Damage the files in `of` one at a time in a copy of `library/` and `examples/`, and check the file and what uses it.
fn check_damaged(name: &str, seed: u64, rounds: usize, of: &str, also: &[&str]) {
    let top = std::env::temp_dir().join(format!("mm-damaged-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&top);
    fs::create_dir_all(&top).unwrap();
    let top = resolve(&top);
    for part in ["library", "examples"] {
        copy(&repository().join(part), &top.join(part));
    }
    let mut files = Vec::new();
    yaml_files(&top.join(of), &mut files);
    assert!(!files.is_empty());
    let mut random = Random(seed);
    let mut understood = 0;
    for round in 0..rounds {
        let file = random.one(&files).clone();
        let good = fs::read_to_string(&file).unwrap();
        let bad = damage(&good, &mut random);
        fs::write(&file, &bad).unwrap();
        for target in std::iter::once(file.clone()).chain(also.iter().map(|a| top.join(a))) {
            let run = || {
                let new_checker = || Checker::new(Places { root: top.clone(), core: top.join("library"), sources: None });
                let mut checker = new_checker();
                let mut report = Report::new();
                checker.check_file(&target, &mut report);
                let lines = report.items().iter().map(ToString::to_string).collect::<Vec<_>>();
                check_view(&mut new_checker(), &target, &lines);
                lines
            };
            match catch_unwind(AssertUnwindSafe(run)) {
                Ok(lines) => {
                    assert!(lines.iter().all(|l| !l.contains('\n')));
                    understood += usize::from(!lines.iter().any(|l| l.contains("error[yaml]") || l.contains("error[schema]")));
                }
                Err(_) => panic!("round {round}: the checker panics, or its view is wrong, on {} with {} damaged like this:\n{bad}", target.display(), file.display()),
            }
        }
        fs::write(&file, &good).unwrap();
    }
    // If the shape check refuses nearly every file, the test says little about the rules behind it.
    assert!(understood * 10 > rounds, "only {understood} checks of {rounds} rounds got past the shape check");
    let _ = fs::remove_dir_all(&top);
}

#[test]
fn damaged_projects() {
    check_damaged("projects", 11, 300, "examples/ground-robot", &[]);
    check_damaged("arm", 12, 150, "examples/arm", &[]);
    check_damaged("team", 13, 150, "examples/team", &[]);
}

#[test]
fn damaged_definitions() {
    check_damaged("definitions", 14, 150, "library", &["examples/ground-robot/project.yaml"]);
}
