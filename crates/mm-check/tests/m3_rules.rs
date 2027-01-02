//! What the checker must find for milestone 3: the rules C1 to C15 below, the limits of a stand-in's list, and the narrowed rule `assembly-motion`.
//!
//! Written from the design, without a look at the checker's code. `tests/data/m3/<case>/` holds a project with one mistake, `twin/` the same project
//! without it, and `expected.txt` the reason and what must be found. All parts and links come from `tests/data/m3/core`, a library with invented names,
//! so a rule that knows a part by its name finds nothing here.
//!
//! `expected.txt`: a line with `#`, then one of
//!
//! - `level | rule | place | "words" "words"`: exactly one finding more than the twin has, and nothing less. `level+`: one or more, all of this
//!   kind. `rule` `*`: the design gives no name; `!name`: any other than this one. `place` `*`: any, `~text`: holds the text. The words may stand in the message or the place.
//! - `none`: the project has no error and no warning that the twin does not have. For these, project and twin may be equal: then neither has one.
//!
//! Findings about invented values, about code that is not written yet, and notices that nobody asks for are not looked at.

use mm_check::{Checker, Places, Report, resolve};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
struct Finding {
    level: String,
    rule: String,
    place: String,
    message: String,
}

fn parse(line: &str) -> Finding {
    let (level, rest) = line.split_once('[').unwrap_or_else(|| panic!("not a finding: {line}"));
    let (rule, rest) = rest.split_once("] ").unwrap();
    let (place, message) = rest.split_once(": ").unwrap_or((rest, ""));
    Finding { level: level.into(), rule: rule.into(), place: place.into(), message: message.into() }
}

fn data() -> PathBuf {
    resolve(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/m3"))
}

fn findings(folder: &Path) -> Vec<Finding> {
    let mut checker = Checker::new(Places { root: folder.to_path_buf(), core: data().join("core"), sources: None });
    let mut report = Report::new();
    checker.check_file(&folder.join("project.yaml"), &mut report);
    report.items().iter().map(|item| parse(&item.to_string())).collect()
}

/// What is wrong with the findings of a project and of its twin, or nothing.
fn judge(expected: &str, case: &[Finding], twin: &[Finding]) -> Result<(), String> {
    let line = expected.lines().find(|l| !l.starts_with('#') && !l.is_empty()).ok_or("expected.txt asks for nothing")?;
    let parts: Vec<&str> = line.split('|').map(str::trim).collect();
    let level = parts[0].trim_end_matches('+');
    let counts = |f: &&Finding| matches!(f.level.as_str(), "error" | "warning") || f.level == level && !(f.rule == "cannot-run-yet" && level == "notice");
    let same = |a: &Finding, b: &Finding| (&a.level, &a.rule, &a.place) == (&b.level, &b.rule, &b.place);
    // Takes away, one by one, what both have
    let without = |all: &[Finding], other: &[Finding]| {
        let mut other: Vec<&Finding> = other.iter().filter(counts).collect();
        let mut rest = vec![];
        for f in all.iter().filter(counts) {
            match other.iter().position(|o| same(o, f)) {
                Some(i) => drop(other.remove(i)),
                None => rest.push(f.clone()),
            }
        }
        rest
    };
    let errors: Vec<&Finding> = twin.iter().filter(|f| f.level == "error").collect();
    if !errors.is_empty() {
        return Err(format!("the twin has errors: {errors:#?}"));
    }
    let (more, less) = (without(case, twin), without(twin, case));
    if !less.is_empty() {
        return Err(format!("the twin has more: {less:#?}"));
    }
    if level == "none" {
        return if more.is_empty() { Ok(()) } else { Err(format!("nothing is wrong here, but: {more:#?}")) };
    }
    let [_, rule, place, words] = parts[..] else { return Err(format!("cannot read {line}")) };
    let words: Vec<&str> = words.split('"').skip(1).step_by(2).collect();
    let fits = |f: &Finding| {
        f.level == level
            && (rule == "*" || rule.strip_prefix('!').map_or(rule == f.rule, |not| not != f.rule))
            && (place == "*" || f.place.contains(place.trim_start_matches('~')))
            && words.iter().all(|w| f.message.contains(w) || f.place.contains(w))
    };
    let several = parts[0].ends_with('+');
    if more.is_empty() || (more.len() > 1 && !several) || !more.iter().all(fits) {
        return Err(format!("wanted: {line}\nmore than the twin: {more:#?}"));
    }
    Ok(())
}

fn cases() -> Vec<String> {
    let folders = fs::read_dir(data()).unwrap().map(|e| e.unwrap().path()).filter(|p| p.join("expected.txt").is_file());
    let mut all: Vec<String> = folders.map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
    all.sort();
    all
}

fn problem(name: &str) -> Result<(), String> {
    let folder = data().join(name);
    let expected = fs::read_to_string(folder.join("expected.txt")).unwrap();
    judge(&expected, &findings(&folder), &findings(&folder.join("twin"))).map_err(|e| format!("--- {name}: {e}"))
}

/// All cases whose names begin so. `count`: how many there are, so that none gets lost.
fn check(begin: &str, count: usize) {
    let names: Vec<String> = cases().into_iter().filter(|n| n.starts_with(begin)).collect();
    assert_eq!(names.len(), count, "the cases of {begin}");
    let wrong: Vec<String> = names.iter().filter_map(|n| problem(n).err()).collect();
    assert!(wrong.is_empty(), "{} of {count}:\n{}", wrong.len(), wrong.join("\n"));
}

// ---- the rules -------------------------------------------------------------------------------------------------------------------------

#[test]
fn c1_a_stop_input_that_is_not_connected() {
    check("c01", 3);
}

#[test]
fn c2_an_input_without_a_pull() {
    check("c02", 1);
}

#[test]
fn c3_two_drivers_on_one_wire() {
    check("c03", 1);
}

#[test]
fn c4_a_circle_of_switches() {
    check("c04", 4);
}

#[test]
fn c5_needs_change_and_the_list_of_a_stand_in() {
    check("c05-", 24);
}

#[test]
fn c6_a_source_of_power_goes_off() {
    check("c06", 1);
}

#[test]
fn c7_a_cut_wire_does_not_stop() {
    check("c07", 2);
}

#[test]
fn c8_one_identifier_twice() {
    check("c08", 2);
}

#[test]
#[ignore = "waits for W6: the reader of path files in mm-world"]
fn c9_the_path_file() {
    check("c09", 2);
}

#[test]
fn c10_not_built_yet() {
    check("c10", 21);
}

/// The three cases of a signal that is not built on a wire with and without a part that runs can fail: what is right for one of them is wrong for the
/// others. So a checker that always refuses, never refuses, asks for two parts that run, or does not count one without power, is found.
#[test]
fn c10_who_runs_on_the_wire_makes_the_difference() {
    let [nobody, one, no_power] = ["c10-nobody-on-the-wire-runs", "c10-one-of-two-runs", "c10-the-one-that-runs-has-no-power"];
    let fits = |expected: &str, found: &str| {
        let folder = data().join(found);
        judge(&fs::read_to_string(data().join(expected).join("expected.txt")).unwrap(), &findings(&folder), &findings(&folder.join("twin"))).is_ok()
    };
    for refused in [one, no_power] {
        assert!(!fits(nobody, refused) && !fits(refused, nobody), "{refused}");
    }
}

#[test]
fn c11_a_joint_that_nobody_moves() {
    check("c11", 1);
}

#[test]
fn c12_disturbed_too_much() {
    check("c12", 1);
}

#[test]
fn c13_a_list_that_is_not_used() {
    check("c13", 1);
}

#[test]
fn c14_events() {
    check("c14", 9);
}

#[test]
#[ignore = "waits for the checker: `for` of nothing is refused"]
fn c15_for_of_nothing() {
    check("c15", 2);
}

#[test]
fn assembly_motion() {
    check("motion-", 4);
}

/// C5: at most 1,000 entries for a part. Written here and not as a file, because it is long.
#[test]
fn c5_a_thousand_entries() {
    let place = |entries: usize| {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("m3_entries_{entries}"));
        fs::create_dir_all(&folder).unwrap();
        let mut text = fs::read_to_string(data().join("c13-another-way/twin/project.yaml")).unwrap();
        let from = text.find("  b: ").unwrap();
        text.truncate(from);
        text += "  b:\n    type: lib/board\n    stand_in:\n";
        (0..entries).for_each(|k| text += &format!("      e{k}: {{ port: s0, at: [{}ms], text: x }}\n", 10 * (k + 1)));
        fs::write(folder.join("project.yaml"), text).unwrap();
        findings(&resolve(&folder))
    };
    judge("error | * | ~b | \"1000\"", &with_plain_numbers(place(1001)), &with_plain_numbers(place(1000))).unwrap();
}

/// C5: at most 200,000 points of paths in a project, counted after the copies are written out: two robots with one file of 100,000 points, and one cart
/// with one point more. The error names the number and the largest file. Ruled on 27 December 2026: all points stand in one line of
/// the recording, which has a limit of 64 MiB.
#[test]
fn c5_points_of_all_paths() {
    let place = |points: usize| {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("m3_points_{points}"));
        fs::create_dir_all(&folder).unwrap();
        let path = |points: usize| (0..points).map(|k| format!("{k},0,0,0,0,0,0\n")).collect::<String>();
        let text = "format: 1\nkind: project\nname: p\nlibraries: { lib: core }\nworld: { start: \"2026-06-01T10:00:00Z\", seed: 1 }\n\
                    bodies: { f: { motion: { by: legs } } }\ncomponents:\n  legs: { type: lib/cart, run: { files: { path: ./short.csv } } }\n  \
                    walk: { type: lib/own-path, count: 2, settings: { route: ./long.csv } }\n";
        fs::write(folder.join("project.yaml"), text).unwrap();
        fs::write(folder.join("long.csv"), path(points)).unwrap();
        fs::write(folder.join("short.csv"), path(1)).unwrap();
        findings(&resolve(&folder))
    };
    judge("error | !cannot-run-yet | * | \"200001\" \"long.csv\"", &with_plain_numbers(place(100_000)), &with_plain_numbers(place(99_999))).unwrap();
}

/// 1,000 and 1000 are the same number for a reader.
fn with_plain_numbers(mut all: Vec<Finding>) -> Vec<Finding> {
    all.iter_mut().for_each(|f| f.message = f.message.replace("1,000", "1000").replace("200,001", "200001"));
    all
}

// ---- what runs today ------------------------------------------------------------------------------------------------------------------------

/// The text without the keys that come with milestone 3, so that the checker of today can read it.
fn without_new_keys(text: &str) -> String {
    let mut text = text
        .replace("who_sends: one-driver", "who_sends: first-to-start")
        .replace(", stops_at: low", "")
        .replace(", stops_at: high", "")
        .replace("change: true, ", "")
        .replace("time: { script_reaction: 1ns }\n", "");
    for key in [", needs: [", ", stand_in: {"] {
        while let Some(from) = text.find(key) {
            let mut depth = 0;
            let long = text[from + 2..].char_indices().find_map(|(i, c)| {
                depth += match c {
                    '{' | '[' => 1,
                    '}' | ']' => -1,
                    _ => return None,
                };
                (depth == 0).then_some(i + 1)
            });
            text.replace_range(from..from + 2 + long.unwrap(), "");
        }
    }
    text
}

fn copy_without_new_keys(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let (path, target) = (entry.as_ref().unwrap().path(), to.join(entry.unwrap().file_name()));
        if path.is_dir() {
            copy_without_new_keys(&path, &target);
        } else {
            fs::write(target, without_new_keys(&fs::read_to_string(&path).unwrap())).unwrap();
        }
    }
}

/// The cases themselves are right files but for the one mistake: no twin has an error in the checker of today, if the new keys are taken out. Only the
/// robots that bring what moves them are refused today, with exactly that rule, an event that names all copies at once, and a restart of an assembly, which milestone 3 allows.
#[test]
fn the_twins_are_right_files() {
    let place = Path::new(env!("CARGO_TARGET_TMPDIR")).join("m3_rules");
    let _ = fs::remove_dir_all(&place);
    copy_without_new_keys(&data(), &place);
    let place = resolve(&place);
    let mut wrong = vec![];
    let twins = cases().into_iter().map(|name| format!("{name}/twin"));
    // The project of m3_prepared.rs too
    for name in twins.chain(["prepared".to_string()]) {
        let folder = place.join(&name);
        let mut checker = Checker::new(Places { root: folder.clone(), core: place.join("core"), sources: None });
        let mut report = Report::new();
        checker.check_file(&folder.join("project.yaml"), &mut report);
        let errors = report.items().iter().map(|item| parse(&item.to_string())).filter(|f| f.level == "error");
        wrong.extend(
            errors
                .filter(|f| {
                    !((name.starts_with("motion-") || name == "prepared") && f.rule == "assembly-motion"
                        || name == "prepared" && (f.message.contains("has several copies") || f.message.contains("cannot be used with 'restart'")))
                })
                .map(|f| format!("{name}: {f:?}")),
        );
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Every case is in one of the tests above, says why, and can be read by `judge`.
#[test]
fn no_case_is_lost() {
    let begins = ["c01", "c02", "c03", "c04", "c05-", "c06", "c07", "c08", "c09", "c10", "c11", "c12", "c13", "c14", "c15", "motion-"];
    for name in cases() {
        assert_eq!(begins.iter().filter(|b| name.starts_with(**b)).count(), 1, "{name}");
        let expected = fs::read_to_string(data().join(&name).join("expected.txt")).unwrap();
        assert!(expected.starts_with("# "), "{name} does not say why");
        let said = judge(&expected, &[], &[]);
        assert!(if expected.contains("\nnone") { said.is_ok() } else { said.as_ref().is_err_and(|e| e.starts_with("wanted")) }, "{name}: {said:?}");
    }
}

/// `judge` itself can fail: a checker that says nothing, too much, the wrong thing, or the same about the twin.
#[test]
fn a_wrong_checker_is_caught() {
    let wanted = "# why\nwarning | * | ~m.halt | \"never run\"";
    let good = parse("warning[some-rule] project.yaml m.halt: it will never run");
    let noise = parse("not-checked[termination] project.yaml t: nobody says");
    let other = parse("warning[other] project.yaml m: something else");
    let error = parse("error[other] project.yaml m: something else");
    let judged = |case: &[&Finding], twin: &[&Finding]| {
        let all = |list: &[&Finding]| list.iter().map(|f| (*f).clone()).collect::<Vec<_>>();
        judge(wanted, &all(case), &all(twin)).is_ok()
    };
    assert!(judged(&[&good], &[]));
    assert!(judged(&[&noise, &good, &other], &[&other]), "what both have does not count");
    assert!(!judged(&[], &[]), "says nothing");
    assert!(!judged(&[&good, &good], &[]), "says it twice");
    assert!(!judged(&[&good, &other], &[]), "says too much");
    assert!(!judged(&[&good], &[&good]), "says it about the twin");
    assert!(!judged(&[&good], &[&other]), "loses another finding");
    assert!(!judged(&[&good, &error], &[&error]), "the twin is wrong itself");
    for wrong in
        ["error[some-rule] project.yaml m.halt: it will never run", "warning[some-rule] project.yaml b.out: it will never run", "warning[some-rule] project.yaml m.halt: look here"]
    {
        assert!(!judged(&[&parse(wrong)], &[]), "{wrong}");
    }
    let none = |case: &[Finding]| judge("# why\nnone", case, &[]).is_ok();
    assert!(none(&[]) && none(std::slice::from_ref(&noise)) && !none(std::slice::from_ref(&other)));
    let ruled = |f: &str| judge("# why\nerror+ | cannot-run-yet | * |", &[parse(f), parse(f)], &[]).is_ok();
    let other = |f: &str| judge("# why\nerror | !cannot-run-yet | * |", &[parse(f)], &[]).is_ok();
    assert!(!other("error[cannot-run-yet] a: b") && other("error[bad-value] a: b"));
    assert!(ruled("error[cannot-run-yet] a: b") && !ruled("error[bad-value] a: b") && !ruled("notice[cannot-run-yet] a: b"));
}
