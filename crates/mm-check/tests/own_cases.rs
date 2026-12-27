//! Cases written from the descriptions of the rules, by someone who did not read the checker.
//!
//! `tests/data/own/<case>/` holds a small project (`project.yaml`, or the file named in `check.txt`),
//! `expected.txt`, `why.md` (the sentence that makes it right) and sometimes `twin/`, the same project
//! with the mistake repaired. The folders directly below `own/` are named after rules, `decided/` holds
//! points that the lead decided, and `s72/` the rows of the table of design 7.2.
//! `work-limit/` is data only: the test that runs it needs a function that does not exist yet.
//!
//! `expected.txt`, one entry per line:
//!
//! - `level | rule | place | "words"`: one finding. `level` and `rule` may list several, with commas.
//!   `rule` `*` is any rule. `place` `*` is any place, `~text` a place that holds the text.
//! - `errors`: every finding of level `error` must be listed. `watch RULE`: every finding of this rule.
//!   `at PREFIX`: every error and warning whose place starts so. The rules of the lines are watched too.
//!
//! `known-red.txt` lists the cases that wait for a repair of the checker, each with the decision it waits for. A listed
//! case that fails is waiting. A listed case that passes fails the test, so the list can only become shorter.
//!
//! Findings that no line and no directive asks for are not looked at, because no description speaks of them.

use mm_check::rules::RULES;
use mm_check::{Checker, Places, Report, resolve};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The 24 rules that no fixed target triggered when the cases were written.
const THE_24: [&str; 24] = [
    "after-the-end",
    "attached-to",
    "duplicate-id",
    "id-is-file-name",
    "ip-networks-differ",
    "library",
    "lock",
    "missing-setting",
    "name-clash",
    "needs-body",
    "port-used-twice",
    "power-voltage",
    "service-side",
    "stale-layout",
    "unknown-body",
    "unknown-component",
    "unknown-copy",
    "unknown-library",
    "unknown-port-type",
    "unknown-substitution",
    "unknown-type",
    "unknown-value-type",
    "unknown-way",
    "unknown-world-item",
];

/// The rows of the table of design 7.2 that are cases in `s72/`. O17 (time) is the heavy tests and `work-limit/`.
const ROWS: [&str; 20] =
    ["o1", "o2", "o3", "o4", "o5", "o6", "o7", "o8", "o9", "o10", "o11", "o12", "o13", "o14", "o15", "o16", "libfolders", "helperlinks", "planned", "bodyless"];

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn own() -> PathBuf {
    manifest().join("tests/data/own")
}

/// An empty folder that this test may fill.
fn scratch(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("own_cases").join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    resolve(&folder)
}

#[derive(Clone, Debug)]
struct Finding {
    level: String,
    rule: String,
    place: String,
    message: String,
}

fn parse_finding(line: &str) -> Finding {
    let (level, rest) = line.split_once('[').unwrap_or_else(|| panic!("not a finding: {line}"));
    let (rule, rest) = rest.split_once("] ").unwrap_or_else(|| panic!("not a finding: {line}"));
    let (place, message) = rest.split_once(": ").unwrap_or((rest, ""));
    Finding { level: level.to_string(), rule: rule.to_string(), place: place.to_string(), message: message.to_string() }
}

fn show(findings: &[&Finding]) -> String {
    findings.iter().map(|f| format!("      {}[{}] {}: {}\n", f.level, f.rule, f.place, f.message)).collect()
}

/// What the checker says about a target, with `root` as the folder that places are counted from.
/// A file `core.txt` names another folder as the core library.
fn findings(root: &Path, target: &str) -> Vec<Finding> {
    let core = match fs::read_to_string(root.join("core.txt")) {
        Ok(name) => root.join(name.trim()),
        Err(_) => resolve(&manifest().join("../../library")),
    };
    let mut checker = Checker::new(Places { root: root.to_path_buf(), core, sources: None });
    let mut report = Report::new();
    checker.check_file(&root.join(target), &mut report);
    report.items().iter().map(|item| parse_finding(&item.to_string())).collect()
}

fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_folder(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// The findings of the case in this folder. A case with `links.txt` is copied first and gets its symbolic links;
/// a file `x.up` of it goes one folder above the project as `x`.
fn run_case(folder: &Path) -> Vec<Finding> {
    let target = fs::read_to_string(folder.join("check.txt")).map(|t| t.trim().to_string()).unwrap_or_else(|_| "project.yaml".to_string());
    let Ok(links) = fs::read_to_string(folder.join("links.txt")) else {
        return findings(&resolve(folder), &target);
    };
    let outer = scratch(&format!("links-{}", folder.file_name().unwrap().to_string_lossy()));
    let root = outer.join("case");
    copy_folder(folder, &root);
    for entry in fs::read_dir(folder).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        if let Some(plain) = name.strip_suffix(".up") {
            fs::copy(folder.join(&name), outer.join(plain)).unwrap();
        }
    }
    for line in links.lines().filter(|l| !l.is_empty()) {
        let (link, to) = line.split_once(" -> ").unwrap();
        let _ = fs::remove_file(root.join(link));
        make_link(Path::new(to), &root.join(link));
    }
    findings(&root, &target)
}

#[cfg(unix)]
fn make_link(to: &Path, link: &Path) {
    std::os::unix::fs::symlink(to, link).unwrap();
}

#[cfg(not(unix))]
fn make_link(_: &Path, _: &Path) {
    panic!("this case needs symbolic links, and these tests run on Linux");
}

struct Line {
    levels: Vec<String>,
    rules: Vec<String>,
    place: String,
    words: Vec<String>,
}

#[derive(Default)]
struct Expected {
    lines: Vec<Line>,
    errors: bool,
    watched: Vec<String>,
    at: Vec<String>,
}

fn parse_expected(text: &str) -> Expected {
    let mut expected = Expected::default();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if line == "errors" {
            expected.errors = true;
        } else if let Some(rule) = line.strip_prefix("watch ") {
            expected.watched.push(rule.to_string());
        } else if let Some(prefix) = line.strip_prefix("at ") {
            expected.at.push(prefix.to_string());
        } else {
            let parts: Vec<&str> = line.split(" | ").collect();
            assert!(parts.len() == 3 || parts.len() == 4, "a line of expected.txt that cannot be read: {line}");
            let list = |s: &str| s.split(',').map(str::to_string).collect::<Vec<_>>();
            let words = parts
                .get(3)
                .map(|w| {
                    let w = w.strip_prefix('"').and_then(|w| w.strip_suffix('"')).unwrap_or_else(|| panic!("words without quotes: {line}"));
                    w.split("\" \"").map(str::to_string).collect()
                })
                .unwrap_or_default();
            expected.lines.push(Line { levels: list(parts[0]), rules: list(parts[1]), place: parts[2].to_string(), words });
        }
    }
    for line in &expected.lines {
        expected.watched.extend(line.rules.iter().filter(|r| *r != "*").cloned());
    }
    assert!(!expected.lines.is_empty() || expected.errors || !expected.watched.is_empty() || !expected.at.is_empty(), "expected.txt asks for nothing");
    expected
}

fn fits(line: &Line, finding: &Finding) -> bool {
    line.levels.contains(&finding.level)
        && line.rules.iter().any(|r| r == "*" || *r == finding.rule)
        && match line.place.strip_prefix('~') {
            Some(part) => finding.place.contains(part),
            None => line.place == "*" || line.place == finding.place,
        }
        && line.words.iter().all(|w| finding.message.contains(w.as_str()))
}

/// Can each line have a finding of its own?
fn pair(lines: &[Line], findings: &[&Finding], used: &mut Vec<bool>) -> bool {
    let Some((first, rest)) = lines.split_first() else { return true };
    for n in 0..findings.len() {
        if !used[n] && fits(first, findings[n]) {
            used[n] = true;
            if pair(rest, findings, used) {
                return true;
            }
            used[n] = false;
        }
    }
    false
}

/// What is wrong with these findings, or nothing.
fn judge(expected: &str, findings: &[Finding]) -> Result<(), String> {
    let expected = parse_expected(expected);
    let asked: Vec<&Finding> = findings
        .iter()
        .filter(|f| {
            (expected.errors && f.level == "error")
                || expected.watched.contains(&f.rule)
                || (matches!(f.level.as_str(), "error" | "warning") && expected.at.iter().any(|p| f.place.starts_with(p.as_str())))
        })
        .collect();
    if asked.len() == expected.lines.len() && pair(&expected.lines, &asked, &mut vec![false; asked.len()]) {
        return Ok(());
    }
    let all: Vec<&Finding> = findings.iter().filter(|f| matches!(f.level.as_str(), "error" | "warning" | "not-checked")).collect();
    Err(format!("{} lines expected, {} findings asked about:\n{}    all errors, warnings and not-checked:\n{}", expected.lines.len(), asked.len(), show(&asked), show(&all)))
}

/// The twin must not give the rule of its case, and has otherwise the same errors and warnings.
fn twin_problems(expected: &str, case: &[Finding], twin: &[Finding]) -> Result<(), String> {
    let expected = parse_expected(expected);
    let rules: Vec<&String> = expected.lines.iter().flat_map(|l| &l.rules).collect();
    let still: Vec<&Finding> = twin.iter().filter(|f| expected.lines.iter().any(|l| l.rules.contains(&f.rule) && l.levels.contains(&f.level))).collect();
    if !still.is_empty() {
        return Err(format!("the twin still gives the rule:\n{}", show(&still)));
    }
    let others = |all: &[Finding]| {
        let mut rest: Vec<String> =
            all.iter().filter(|f| matches!(f.level.as_str(), "error" | "warning") && !rules.contains(&&f.rule)).map(|f| format!("{}[{}] {}", f.level, f.rule, f.place)).collect();
        rest.sort();
        rest
    };
    let (a, b) = (others(case), others(twin));
    if a != b {
        return Err(format!("other errors and warnings differ: case {a:?}, twin {b:?}"));
    }
    Ok(())
}

/// The case folders directly inside this folder, by name.
fn cases(folder: &Path) -> Vec<(String, PathBuf)> {
    let mut all: Vec<(String, PathBuf)> = fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.join("expected.txt").is_file())
        .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), p))
        .collect();
    all.sort();
    all
}

/// The cases that wait for a repair: the name from `own/` on, or `heavy/` and the name of a heavy test. After it the decision.
fn known_red() -> Vec<(String, String)> {
    let text = fs::read_to_string(own().join("known-red.txt")).unwrap();
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    lines.map(|l| l.split_once(": ").unwrap_or_else(|| panic!("no decision in this line of known-red.txt: {l}"))).map(|(name, why)| (name.to_string(), why.to_string())).collect()
}

fn is_listed(name: &str) -> bool {
    known_red().iter().any(|(listed, _)| listed == name)
}

#[derive(Debug, PartialEq)]
enum Verdict {
    Passes,
    /// It fails, and the list says that it waits for a repair.
    Waits,
    Fails,
    /// It passes, so it must leave the list.
    IsRepaired,
}

fn verdict(is_listed: bool, passes: bool) -> Verdict {
    match (is_listed, passes) {
        (false, true) => Verdict::Passes,
        (true, false) => Verdict::Waits,
        (false, false) => Verdict::Fails,
        (true, true) => Verdict::IsRepaired,
    }
}

/// Run every case, print what passes and what fails, and fail at the end.
fn run_all(folder: &Path, least: usize) {
    let all = cases(folder);
    assert!(all.len() >= least, "only {} cases in {}", all.len(), folder.display());
    let (mut passes, mut waits, mut fails) = (Vec::new(), Vec::new(), Vec::new());
    for (name, path) in &all {
        let expected = fs::read_to_string(path.join("expected.txt")).unwrap();
        assert!(path.join("why.md").is_file(), "{name} does not say why");
        let got = run_case(path);
        let mut problems = Vec::new();
        if let Err(problem) = judge(&expected, &got) {
            problems.push(problem);
        }
        // Design 7.2, O14: no message says this, whatever the case is about.
        if got.iter().any(|f| f.message.contains("is a voltages")) {
            problems.push("a message says 'is a voltages'".to_string());
        }
        let twin = path.join("twin");
        if twin.is_dir() {
            if let Err(problem) = twin_problems(&expected, &got, &run_case(&twin)) {
                problems.push(format!("twin: {problem}"));
            }
        }
        let listed = path.strip_prefix(own()).unwrap().to_string_lossy().into_owned();
        match verdict(is_listed(&listed), problems.is_empty()) {
            Verdict::Passes => passes.push(name.clone()),
            Verdict::Waits => waits.push(name.clone()),
            Verdict::Fails => fails.push((name.clone(), problems.join("\n    "))),
            Verdict::IsRepaired => fails.push((name.clone(), "it passes: take it out of known-red.txt".to_string())),
        }
    }
    println!("passes ({}): {}", passes.len(), passes.join(", "));
    println!("waiting ({}): {}", waits.len(), waits.join(", "));
    println!("fails ({}): {}", fails.len(), fails.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", "));
    for (name, problem) in &fails {
        println!("\n--- {name}\n    {problem}");
    }
    assert!(fails.is_empty(), "{} of {} cases fail", fails.len(), all.len());
}

#[test]
fn cases_of_the_rules() {
    run_all(&own(), 28);
}

#[test]
fn cases_of_the_decisions() {
    run_all(&own().join("decided"), 25);
}

#[test]
fn cases_of_design_7_2() {
    run_all(&own().join("s72"), 40);
}

/// The names that no case has: no folder of their own, and no fixed target gives them.
fn uncovered<'a>(names: &[&'a str], folders: &[String], targets: &str) -> Vec<&'a str> {
    names.iter().copied().filter(|n| !folders.iter().any(|f| f == n) && !targets.contains(&format!("[{n}] "))).collect()
}

fn old_findings() -> String {
    let targets = fs::read_to_string(manifest().join("tests/data/findings/targets.txt")).unwrap();
    targets.lines().filter(|t| !t.is_empty()).map(|t| fs::read_to_string(manifest().join(format!("tests/data/findings/{}.txt", t.replace('/', "__")))).unwrap()).collect()
}

fn rule_folders() -> Vec<String> {
    cases(&own()).into_iter().map(|(name, _)| name).collect()
}

#[test]
fn every_rule_has_a_case() {
    let names: Vec<&str> = RULES.iter().map(|(name, _)| *name).collect();
    assert_eq!(uncovered(&names, &rule_folders(), &old_findings()), Vec::<&str>::new());
    for folder in rule_folders() {
        assert!(names.contains(&folder.as_str()), "{folder} is no rule");
    }
}

#[test]
fn the_cases_are_complete() {
    for rule in THE_24 {
        let folder = own().join(rule);
        let expected = parse_expected(&fs::read_to_string(folder.join("expected.txt")).unwrap_or_else(|_| panic!("no case for {rule}")));
        assert!(expected.lines.iter().any(|l| l.rules.iter().any(|r| r == rule)), "the case of {rule} does not ask for it");
        assert!(folder.join("twin/project.yaml").is_file(), "no twin for {rule}");
    }
    let table = cases(&own().join("s72"));
    for row in ROWS {
        for end in ["-fires", "-quiet"] {
            assert!(table.iter().any(|(name, _)| name.starts_with(&format!("{row}-")) && name.ends_with(end)), "row {row} has no case {end}");
        }
    }
    assert!(own().join("work-limit/case.txt").is_file());
}

/// The rule: no input inside the size limits takes more than 10 s of work (design 7.1; the three known ones are meant to
/// take less than 2 s, in a release build). It counts the time of the processor, so other programs on the PC do not matter.
const MOST_WORK: Duration = Duration::from_secs(10);
/// No rule: after so long by the clock on the wall, a check that hangs ends the test.
const HANGS: Duration = Duration::from_secs(120);

/// The time that a processor has worked for this thread, as Linux counts it.
fn processor_time() -> Option<Duration> {
    let text = fs::read_to_string("/proc/thread-self/schedstat").ok()?;
    text.split_whitespace().next()?.parse().ok().map(Duration::from_nanos)
}

/// What `check` gives, if a processor worked for it no longer than `most`. Where nobody counts that, the clock on the wall decides.
fn within<T: Send + 'static>(most: Duration, check: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let (start, before) = (Instant::now(), processor_time());
        let got = check();
        let worked = processor_time().zip(before).map(|(after, before)| after - before);
        send.send((got, worked, start.elapsed()))
    });
    let (got, worked, waited) = receive.recv_timeout(HANGS).map_err(|_| format!("no answer after {HANGS:?}, or it stopped with a panic"))?;
    println!("worked {worked:?}, took {waited:?}");
    let worked = worked.unwrap_or(waited);
    if worked > most { Err(format!("the check worked for {worked:?}, and {most:?} is the most")) } else { Ok(got) }
}

/// The findings of a generated project, or a failure if the check works too long.
fn in_time(folder: PathBuf) -> Vec<Finding> {
    within(MOST_WORK, move || findings(&folder, "project.yaml")).unwrap_or_else(|why| panic!("{why}"))
}

#[cfg(target_os = "linux")]
#[test]
fn control_only_work_counts() {
    let most = Duration::from_millis(300);
    // A slow checker fails: the same check again and again, until a processor worked twice as long as allowed.
    let folder = many_ports("control-slow", 20, 1);
    let slow = move || {
        let start = processor_time().expect("Linux counts it");
        while processor_time().unwrap() - start < 2 * most {
            findings(&folder, "project.yaml");
        }
    };
    assert!(within(most, slow).unwrap_err().contains("is the most"));
    // Waiting is no work. So does a check wait when other programs have the processor.
    assert_eq!(within(most, move || std::thread::sleep(3 * most)), Ok(()));
}

fn heavy_project(folder: &Path, libraries: &str, rest: &str) {
    let text = format!("format: 1\nkind: project\nname: p\nlibraries: {libraries}\nworld: {{ start: \"2026-06-01T10:00:00Z\", seed: 1 }}\n{rest}\n");
    fs::write(folder.join("project.yaml"), text).unwrap();
}

/// A counted part with ten ports, and links that each join all of them.
fn many_ports(name: &str, parts: usize, links: usize) -> PathBuf {
    let folder = scratch(name);
    let ports = (1..=10).map(|n| format!("dev.p{n}")).collect::<Vec<_>>().join(", ");
    let mut rest = format!("components: {{ dev: {{ type: unknown, count: {parts}, has_ports: {{ p: {{ type: can, count: 10 }} }} }} }}\nlinks:\n");
    for n in 0..links {
        rest.push_str(&format!("  w{n}: {{ bus: core/can-bus, ports: [{ports}] }}\n"));
    }
    heavy_project(&folder, "{ core: core }", &rest);
    folder
}

/// Run a heavy test, which can be in the list too.
fn heavy(name: &str, test: fn()) {
    match verdict(is_listed(&format!("heavy/{name}")), std::panic::catch_unwind(test).is_ok()) {
        Verdict::Passes => {}
        Verdict::Waits => println!("heavy/{name} is waiting"),
        Verdict::Fails => panic!("heavy/{name} fails, see above"),
        Verdict::IsRepaired => panic!("heavy/{name} passes: take it out of known-red.txt"),
    }
}

#[test]
fn heavy_one_link_with_10000_ports() {
    // How many findings a counted name gives is not asserted: only the time and that there is no crash.
    heavy("one-link", || drop(in_time(many_ports("one-link", 1000, 1))));
}

#[test]
fn heavy_ten_links_with_2000_ports() {
    heavy("ten-links", || drop(in_time(many_ports("ten-links", 200, 10))));
}

#[test]
fn heavy_ten_quotes_of_7_mb() {
    heavy("ten-quotes", ten_quotes);
}

fn ten_quotes() {
    let folder = scratch("quotes");
    fs::create_dir_all(folder.join("lib/components")).unwrap();
    fs::write(folder.join("lib/library.yaml"), "format: 1\nkind: library\nname: test/lib\nversion: 0.1.0\nlicense: Apache-2.0\n").unwrap();
    let quote = "1 V ".repeat(1_750_000);
    for n in 0..10 {
        let text = format!(
            "format: 1\nkind: component\nid: q{n}\nname: A\nsummary: B\nplaceholder_values: false\nports: {{ p: {{ type: rs485 }} }}\n\
             settings: {{ x: {{ type: voltage, default: 1V }} }}\nsources: {{ s: {{ url: \"https://example.com/made-up\", opened: \"2026-12-27\" }} }}\n\
             evidence:\n  - {{ for: settings.x, source: s, line: 1, quote: \"{quote}\" }}\n  - {{ for: ports.p, how: guess, why: x }}\n"
        );
        fs::write(folder.join(format!("lib/components/q{n}.yaml")), text).unwrap();
    }
    heavy_project(&folder, "{ core: core, lib: ./lib }", "components: {}");
    let got = in_time(folder);
    // Design 7.1: a quote longer than 4 KiB is an error. Its rule is not named.
    for n in 0..10 {
        let id = format!("q{n}");
        assert!(got.iter().any(|f| f.level == "error" && (f.rule == "quote" || f.rule == "too-large") && f.place.contains(&id)), "no error for the long quote of {id}");
    }
}

#[test]
fn the_list_of_waiting_cases_is_right() {
    let mut names: Vec<String> = ["one-link", "ten-links", "ten-quotes"].map(|name| format!("heavy/{name}")).to_vec();
    for folder in ["", "decided/", "s72/"] {
        names.extend(cases(&own().join(folder)).into_iter().map(|(name, _)| format!("{folder}{name}")));
    }
    let list = known_red();
    for (n, (name, why)) in list.iter().enumerate() {
        assert!(names.contains(name), "known-red.txt names '{name}', and there is no such case");
        assert!(!list[..n].iter().any(|(before, _)| before == name), "known-red.txt names '{name}' twice");
        assert!(!why.is_empty(), "'{name}' does not say what it waits for");
    }
}

#[test]
fn control_the_list_works_in_both_directions() {
    assert_eq!(verdict(false, true), Verdict::Passes);
    assert_eq!(verdict(true, false), Verdict::Waits);
    assert_eq!(verdict(false, false), Verdict::Fails);
    assert_eq!(verdict(true, true), Verdict::IsRepaired);
}

// The runner must be able to fail. These use the case `unknown-body`.

fn unknown_body() -> (String, Vec<Finding>) {
    let folder = own().join("unknown-body");
    (fs::read_to_string(folder.join("expected.txt")).unwrap(), run_case(&folder))
}

#[test]
fn control_a_wrong_level_place_or_rule_fails() {
    let (expected, got) = unknown_body();
    assert_eq!(judge(&expected, &got), Ok(()));
    for (right, wrong) in [("error |", "warning |"), ("project.yaml a |", "project.yaml b |"), ("| unknown-body |", "| unknown-type |")] {
        let changed = expected.replace(right, wrong);
        assert_ne!(changed, expected);
        assert!(judge(&changed, &got).is_err(), "{wrong} was accepted");
    }
}

#[test]
fn control_a_case_taken_away_is_noticed() {
    let mut folders = rule_folders();
    folders.retain(|f| f != "unknown-body");
    assert_eq!(uncovered(&["unknown-body"], &folders, &old_findings()), ["unknown-body"]);
}

#[test]
fn control_a_twin_replaced_by_its_case_fails() {
    let (expected, got) = unknown_body();
    assert!(twin_problems(&expected, &got, &got).is_err());
}
