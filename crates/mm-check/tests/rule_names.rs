//! The list of rule names, and the text `docs/checker/rules.md` about some of them.
//!
//! That a name in the code is in the list is checked by `Report::add` in every debug build, so all other tests check it too.

use mm_check::rules::{RULES, is_rule};
use std::path::{Path, PathBuf};

/// The rules that no fixed test triggered when the text was written.
const DESCRIBED: [&str; 24] = [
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
/// Other rules, of which the text tells only what the repair of the open points changed.
const ALSO_DESCRIBED: [&str; 9] = ["bad-value", "cannot-run-yet", "no-file", "port-role", "quote", "too-large", "unknown-frame", "unknown-joint", "unknown-port"];
/// The rules that came with milestone 3.
const OF_MILESTONE_3: [&str; 13] = [
    "assembly-motion",
    "break-test",
    "bus-disturbed",
    "identifier-twice",
    "link-circle",
    "motion-goes-on",
    "moves-nothing",
    "open-input",
    "path-file",
    "power-source-off",
    "stand-in",
    "stop-input",
    "test-needs",
];
const FIRST_PART: &str = "What holds for all of them";
/// The mark of a sentence that states a rule which the lead of the project decided.
const DECIDED: &str = "decided 27 December 2026";
/// The mark of a sentence where the decision left something open, and the author of the repair chose it.
const CHOSEN: &str = "chosen for the repair of 27 December 2026";
/// Each rule is told in so many sentences at most. One sentence is one line.
const MOST_SENTENCES: usize = 12;

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The headings of the text, each with the lines below it. The lines before the first heading are not in it.
fn parts(text: &str) -> Vec<(String, Vec<&str>)> {
    let mut parts: Vec<(String, Vec<&str>)> = Vec::new();
    for line in text.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            parts.push((heading.trim_matches('`').to_string(), Vec::new()));
        } else if let Some((_, lines)) = parts.last_mut().filter(|_| !line.trim().is_empty()) {
            lines.push(line);
        }
    }
    parts
}

/// What the mark at the end of a sentence says, or nothing if there is no right mark.
fn mark(line: &str) -> Option<&str> {
    let (sentence, mark) = line.strip_suffix("]**")?.rsplit_once(" **[")?;
    let is_right = matches!(mark, "code only" | "design notes" | DECIDED | CHOSEN) || mark.strip_prefix("document: ").is_some_and(|file| repository().join(file).is_file());
    (is_right && sentence.starts_with("- ") && sentence.ends_with('.')).then_some(mark)
}

#[test]
fn each_name_is_in_the_list_once() {
    for pair in RULES.windows(2) {
        assert!(pair[0].0 < pair[1].0, "'{}' and '{}' are the same or in the wrong order", pair[0].0, pair[1].0);
    }
    for (name, about) in RULES {
        assert!(is_rule(name), "{name}");
        assert!(name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'), "{name}");
        assert!(!about.is_empty() && !about.contains('\n'), "{name} needs one line of text");
    }
    assert!(!is_rule("no-such-rule"));
}

#[test]
fn the_text_tells_of_each_of_the_24_rules() {
    let text = std::fs::read_to_string(repository().join("docs/checker/rules.md")).unwrap();
    let parts = parts(&text);
    let headings: Vec<&str> = parts.iter().map(|(heading, _)| heading.as_str()).collect();
    let mut wanted = vec![FIRST_PART];
    wanted.extend(DESCRIBED);
    wanted.extend(ALSO_DESCRIBED);
    wanted.extend(OF_MILESTONE_3);
    assert_eq!(headings, wanted);
    for name in DESCRIBED.into_iter().chain(ALSO_DESCRIBED).chain(OF_MILESTONE_3) {
        assert!(is_rule(name), "{name} is not in the list of rules");
    }
}

#[test]
fn each_sentence_says_where_it_comes_from() {
    let text = std::fs::read_to_string(repository().join("docs/checker/rules.md")).unwrap();
    let mut wrong = Vec::new();
    let mut total = 0;
    for (heading, lines) in parts(&text) {
        total += lines.len();
        wrong.extend(lines.iter().filter(|line| mark(line).is_none()).map(|line| format!("{heading}: no right mark: {line}")));
        if lines.is_empty() || (heading != FIRST_PART && lines.len() > MOST_SENTENCES) {
            wrong.push(format!("{heading}: {} sentences", lines.len()));
        }
    }
    assert!(wrong.is_empty(), "{} mistakes in rules.md:\n{}", wrong.len(), wrong.join("\n"));
    assert!(total > 24, "only {total} sentences were found");
}

#[test]
fn a_mark_is_told_from_no_mark() {
    assert_eq!(mark("- One. **[code only]**"), Some("code only"));
    assert_eq!(mark("- One. **[design notes]**"), Some("design notes"));
    assert_eq!(mark(&format!("- One. **[{DECIDED}]**")), Some(DECIDED));
    assert_eq!(mark("- One. **[document: README.md]**"), Some("document: README.md"));
    for bad in ["- One.", "- One. **[decided]**", "- One. **[document: no-such-file.md]**", "- One. **[guess]**", "One. **[code only]**", "- One **[code only]**"] {
        assert_eq!(mark(bad), None, "{bad}");
    }
}
