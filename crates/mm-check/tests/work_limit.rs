//! The limit for the work of a check: a count of steps, and never a clock.

use mm_check::{Checker, Level, Places, Report, resolve};
use std::fs;
use std::path::{Path, PathBuf};

fn repository() -> PathBuf {
    resolve(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

fn checker() -> Checker {
    let root = repository();
    Checker::new(Places { core: root.join("library"), root, sources: None })
}

fn lines(checker: &mut Checker, file: &Path) -> Vec<String> {
    let mut report = Report::new();
    checker.check_file(file, &mut report);
    report.items().iter().map(ToString::to_string).collect()
}

/// A project with these lines, in a folder of its own.
fn project(name: &str, text: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("work_limit").join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let start = "format: 1\nkind: project\nname: p\nlibraries: { core: core }\nworld: { start: \"2026-06-01T10:00:00Z\", seed: 1 }\n";
    fs::write(folder.join("project.yaml"), format!("{start}{text}")).unwrap();
    resolve(&folder).join("project.yaml")
}

fn is_too_large(line: &str) -> bool {
    line.starts_with("error[too-large]")
}

/// The case that somebody else wrote from the design.
#[test]
fn a_small_limit_names_the_largest_link() {
    let case = fs::read_to_string(repository().join("crates/mm-check/tests/data/own/work-limit/case.txt")).unwrap();
    let value = |key: &str| case.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix(": ")).unwrap_or_else(|| panic!("the case has no '{key}'")).to_string();
    let link = value("link").split(',').next().unwrap().to_string();
    assert_eq!(value("expected"), "error | too-large | * | \"link\"");
    let mut report = Report::new();
    checker().with_work_limit(value("steps").parse().unwrap()).check_file(&repository().join(value("project")), &mut report);
    let found: Vec<_> = report.items().iter().filter(|item| item.rule == "too-large").collect();
    assert_eq!(found.len().to_string(), value("count"), "{found:?}");
    assert_eq!(found[0].level, Level::Error);
    assert_eq!(found[0].message, format!("this project needs more work than MechMesh allows; the largest part of it is the link {link}. The rest was not checked"));
}

/// Wherever the check stops, what it said before is true: the same findings come first when it goes on to the end.
#[test]
fn a_check_that_stops_says_nothing_else() {
    let mut stops = 0;
    for name in ["arm", "ground-robot", "draft4", "team"] {
        let file = repository().join("examples").join(name).join("project.yaml");
        // The entries of `accepted` change findings at the very end.
        let text = fs::read_to_string(&file).unwrap();
        let mut full_checker = checker();
        let full = lines(&mut full_checker, &file);
        let steps = full_checker.steps();
        assert!(!full.iter().any(|line| is_too_large(line)) && steps > 1000, "{name}: {steps} steps");
        for part in 0..60 {
            let limit = steps * part / 60;
            let mut cut = lines(&mut checker().with_work_limit(limit), &file);
            assert!(cut.pop().is_some_and(|last| is_too_large(&last)), "{name} with {limit} steps");
            let accepted = |line: &String| line.starts_with("accepted[") || text.contains("accepted:");
            for (is, wanted) in cut.iter().zip(&full) {
                assert!(is == wanted || accepted(wanted), "{name} with {limit} steps: {is}, and not {wanted}");
            }
            assert!(cut.len() < full.len());
            stops += 1;
        }
        assert_eq!(lines(&mut checker().with_work_limit(steps), &file), full, "{name}: exactly the limit is allowed");
        assert!(lines(&mut checker().with_work_limit(steps - 1), &file).last().is_some_and(|last| is_too_large(last)), "{name}");
    }
    assert_eq!(stops, 240);
}

/// All libraries together have a limit of their own. A library that was not read to its end says so, and nothing false.
#[test]
fn libraries_have_their_own_limit() {
    let file = repository().join("library/library.yaml");
    let full = lines(&mut checker(), &file);
    assert!(!full.iter().any(|line| is_too_large(line)));
    let mut stopped = 0;
    for limit in [0, 100, 1_000, 3_000, 10_000, 30_000, 100_000, 1_000_000] {
        let cut = lines(&mut checker().with_work_limits(100_000_000, limit), &file);
        let (says, others): (Vec<&String>, Vec<&String>) = cut.iter().partition(|line| is_too_large(line));
        assert!(says.len() <= 1 && others.iter().all(|line| full.contains(line)), "{limit}: {cut:?}");
        assert!(says.len() == 1 || cut == full, "{limit}: something is missing, and nobody says so");
        stopped += says.len();
    }
    assert!((3..8).contains(&stopped), "{stopped} of the limits stopped the check");
    // A project hears of it, because the parts that it uses were not checked.
    let of_project = lines(&mut checker().with_work_limits(100_000_000, 100), &repository().join("examples/arm/project.yaml"));
    assert_eq!(of_project.iter().filter(|line| is_too_large(line)).count(), 1, "{of_project:?}");
}

/// Ten thousand ports on one link that all differ: the real limit ends this, always at the same step.
#[test]
fn the_same_project_needs_the_same_steps() {
    let radios = |many: usize| {
        let parts: String =
            (0..many).map(|n| format!("  a{n}: {{ type: unknown, has_ports: {{ p: {{ type: rf-antenna, frequency: {}kHz, protocol: x-a }} }} }}\n", n + 1)).collect();
        let ports: Vec<String> = (0..many).map(|n| format!("a{n}.p")).collect();
        project(
            &format!("radios-{many}"),
            &format!(
                "components:\n{parts}links:\n  few: {{ air: core/radio-channel, ports: [a0.p, a1.p] }}\n  air: {{ air: core/radio-channel, ports: [{}] }}\n",
                ports.join(", ")
            ),
        )
    };
    let file = radios(1500);
    let run = || {
        let mut checker = checker();
        let found = lines(&mut checker, &file);
        (checker.steps(), found)
    };
    let (first, second) = (run(), run());
    assert_eq!(first, second);
    assert!(first.0 > 1_000_000, "{} steps", first.0);
    let found = lines(&mut checker(), &radios(10_000));
    let says: Vec<&String> = found.iter().filter(|line| is_too_large(line)).collect();
    assert_eq!(says.len(), 1, "{says:?}");
    assert!(says[0].contains("the largest part of it is the link air."), "{says:?}");
}

/// A clock would give other findings on a slow PC than on a fast one. Two equal runs could agree by luck, so the source is searched.
#[test]
fn no_clock_in_the_source() {
    let mut files = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    let mut read = 0;
    while let Some(path) = files.pop() {
        if path.is_dir() {
            files.extend(fs::read_dir(&path).unwrap().map(|entry| entry.unwrap().path()));
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        for word in ["Instant", "SystemTime", "UNIX_EPOCH", "std::time", "elapsed"] {
            assert!(!text.contains(word), "{} uses {word}", path.display());
        }
        read += 1;
    }
    assert!(read > 20, "{read} files");
}
