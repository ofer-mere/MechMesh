//! Several operations in one command, joined with `--and`: all of them, or none. And the first example of the guide.

mod edit_help;

use edit_help::{edit, repository, run, said, walk_file, work};
use serde_json::Value as Json;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

fn folder(name: &str, step: &str) -> PathBuf {
    let folder = work(name);
    fs::write(folder.join("project.yaml"), walk_file(step)).unwrap();
    folder
}

fn text(folder: &Path) -> String {
    fs::read_to_string(folder.join("project.yaml")).unwrap()
}

const ORIGIN: &str = "set project world origin latitude 48deg --and set project world origin longitude 11deg";

fn words(line: &str) -> Vec<&str> {
    ["edit", "."].into_iter().chain(line.split_whitespace()).collect()
}

#[test]
fn an_origin_in_one_command() {
    let folder = folder("and-origin", "02-parts.yaml");
    let before = text(&folder);
    // One half alone is refused.
    assert_eq!(run(&folder, &words("set project world origin latitude 48deg")).status.code(), Some(1));
    let output = run(&folder, &words(&format!("{ORIGIN} --json")));
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(text(&folder).contains("latitude: 48deg") && text(&folder).contains("longitude: 11deg"), "{}", text(&folder));
    // One answer takes both back.
    fs::write(folder.join("answer.json"), output.stdout).unwrap();
    edit(&folder, "take-back answer.json");
    assert_eq!(text(&folder), before);
    // The options count wherever they stand.
    for line in [format!("--dry-run {ORIGIN}"), ORIGIN.replace(" --and", " --dry-run --and"), format!("{ORIGIN} --dry-run")] {
        let output = run(&folder, &words(&line));
        assert!(said(&output).contains("Change latitude, and 1 more operation (nothing was written)"), "{line}: {}", said(&output));
        assert_eq!(text(&folder), before);
    }
}

#[test]
fn all_or_nothing() {
    let folder = folder("and-refused", "05-connected.yaml");
    let before = text(&folder);
    let output = run(&folder, &words("add-body --name mast --and set gps.nothing baud 9600 --and rename gps g2"));
    assert_eq!(output.status.code(), Some(1), "{}", said(&output));
    assert!(said(&output).contains("gps has no port 'nothing'"), "{}", said(&output));
    assert_eq!(text(&folder), before);
    edit(&folder, "add-body --name mast --and set gps.uart baud 9600 --and rename gps g2");
    let after = text(&folder);
    assert!(after.contains("  mast: { motion: fixed }") && after.contains("baud: 9600") && after.contains("  g2: "), "{after}");
}

/// A later operation can name what an earlier one makes, also a body and a link.
#[test]
fn a_thing_that_is_only_just_made() {
    let folder = folder("and-made", "05-connected.yaml");
    edit(&folder, "add-body --name mast --and set mast motion fixed --and rename mast pole --and set gps body pole --and remove pole --with-uses --and add-body --name pole");
    assert!(text(&folder).contains("  pole: { motion: fixed }"), "{}", text(&folder));
    edit(&folder, "remove gps_computer --with-uses --and connect gps.uart computer.uart0 --name cable --and set cable delay 2ms");
    assert!(text(&folder).contains("delay: 2ms"), "{}", text(&folder));
}

#[test]
fn and_stands_between_two_operations() {
    let folder = folder("and-wrong", "05-connected.yaml");
    let before = text(&folder);
    for line in [
        "--and add-body",
        "add-body --and",
        "add-body --and --and add-body",
        "--and",
        "set computer label x --and",
        "--break-lock --and add-body",
        "--request r.json --and add-body",
    ] {
        let output = run(&folder, &words(line));
        assert_eq!(output.status.code(), Some(2), "{line}: {}", said(&output));
        assert!(said(&output).contains("--and stands between two operations"), "{line}: {}", said(&output));
        assert_eq!(text(&folder), before, "{line}");
    }
    for (line, why) in [("take-back a.json --and add-body", "take-back stands alone"), ("add-body --and nothing", "nothing"), ("add-body --and set gps label", "values required")] {
        let output = run(&folder, &words(line));
        assert_eq!(output.status.code(), Some(2), "{line}: {}", said(&output));
        assert!(said(&output).contains(why), "{line}: {}", said(&output));
        assert_eq!(text(&folder), before, "{line}");
    }
    // The help stays.
    assert!(said(&run(&folder, &words("--help"))).contains("--and"));
    for line in ["--help", "set --help"] {
        assert_eq!(run(&folder, &words(line)).status.code(), Some(0), "{line}");
    }
}

/// Every command of "Try it" in docs/edit/README.md, as written. The page promises that the last one prints no error.
#[test]
fn the_first_example_of_the_guide() {
    let page = fs::read_to_string(repository().join("docs/edit/README.md")).unwrap().replace("\r\n", "\n");
    let part = page.split("\n## ").find(|part| part.starts_with("Try it")).unwrap();
    let commands: Vec<&str> = part.split("```").skip(1).step_by(2).flat_map(str::lines).filter(|line| !line.trim().is_empty()).collect();
    assert!(commands.len() > 8, "{commands:?}");
    let folder = work("guide");
    let mut checks = Vec::new();
    for line in &commands {
        let (first, rest) = line.split_once(' ').unwrap();
        assert_eq!(first, "mechmesh", "{line}");
        let output = run(&folder, &rest.split_whitespace().collect::<Vec<_>>());
        if rest.starts_with("check") {
            // `error[needs-body] ...`: the name of the rule, not the words behind it.
            let words = said(&output);
            let rules: BTreeSet<String> = words.lines().filter_map(|line| Some(line.split_once("error[")?.1.split_once(']')?.0.to_string())).collect();
            checks.push((output.status.code(), rules, words.trim_end().lines().last().unwrap_or("").to_string()));
        } else {
            assert_eq!(output.status.code(), Some(0), "{line}: {}", said(&output));
        }
    }
    println!("{checks:?}");
    assert!(commands.last().unwrap().starts_with("mechmesh check"));
    let [(Some(1), first, _), (Some(0), none, last)] = &checks[..] else { panic!("{checks:?}") };
    // What the page explains: the body, and the place on Earth.
    assert_eq!(first.iter().collect::<Vec<_>>(), ["needs-body", "needs-origin"]);
    assert!(none.is_empty(), "{none:?}");
    assert!(last.starts_with("0 errors"), "{last}");
}

/// Outside the repository and without a word about the library: the refusal says where it looked and what to do.
#[test]
fn a_library_that_is_not_found() {
    let folder = folder("and-library", "01-new.yaml");
    let nowhere = folder.join("nowhere");
    let output = run(&folder, &["edit", ".", "--core", nowhere.to_str().unwrap(), "add-part", "lib/gps-receiver", "--json"]);
    assert_eq!(output.status.code(), Some(1), "{}", said(&output));
    let answer: Json = serde_json::from_slice(&output.stdout).unwrap();
    let why = answer["error"]["text"].as_str().unwrap();
    for word in ["there is no part type 'lib/gps-receiver'", "nowhere", "MECHMESH_CORE", "--core", "folder of the MechMesh repository"] {
        assert!(why.contains(word), "{word}: {why}");
    }
    // `check` gives the same advice, word for word.
    let advice = &why[why.find("The core library is").unwrap_or_else(|| panic!("{why}"))..];
    let output = run(&folder, &["check", "--core", nowhere.to_str().unwrap(), "."]);
    assert!(said(&output).contains(advice), "{advice}\n{}", said(&output));
}
