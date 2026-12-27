//! `mechmesh new`: the first file of a project.

use super::names::steps;
use super::{Answer, Refusal, Stop, answer_of, is_project_name, no_project_name, write};
use mm_format::edit::{Change, edit, fingerprint};
use mm_types::Value;
use serde_json::json;
use std::path::Path;

/// The start time is fixed and the seed is 1, so a project that is made twice is equal.
const FIRST: &str = "# A MechMesh project. Change it in the app or here.\nformat: 1\nkind: project\nname: project\n\nlibraries:\n  lib: core\n\nworld:\n  start: \"2026-06-01T10:00:00Z\"\n  seed: 1\n\ncomponents: {}\n\nlinks: {}\n";

fn text(name: &str) -> Result<String, Stop> {
    // Not put in by hand: a name such as `7` or `null` needs quotes, or YAML reads it as something else.
    let named = Change::Put { at: steps(&["name"]), value: Value::Text(name.to_string()) };
    edit(FIRST, &[], &[named]).map(|made| made.text).map_err(|e| Stop::Failed(format!("the name '{name}' cannot be written: {}", e.why)))
}

/// The name that was asked for, or one that is made from the name of the folder.
/// The second value is a sentence for the user, if the folder has another name.
fn name_of(asked: Option<&str>, folder: &str) -> Result<(String, Option<String>), Refusal> {
    if let Some(name) = asked {
        return if is_project_name(name) { Ok((name.to_string(), None)) } else { Err(Refusal::new("bad-name", no_project_name(name))) };
    }
    let plain: String = folder.to_lowercase().chars().map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() { c } else { '-' }).collect();
    let plain = plain.trim_matches('-');
    let name = if plain.is_empty() { "project" } else { plain }.to_string();
    let note = (name != folder).then(|| format!("The folder is called '{folder}'. A project name has only lowercase letters, digits and '-'"));
    Ok((name, note))
}

fn make(folder: &Path, name: Option<&str>) -> Result<Answer, Stop> {
    // `.` has a name too. A folder behind a symbolic link has the name that was typed.
    let full = std::path::absolute(folder).map_err(|e| Stop::Failed(format!("{}: {e}", folder.display())))?;
    let of_folder = full.file_name().or(crate::resolve(&full).file_name()).map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let (name, note) = name_of(name, &of_folder)?;
    let text = text(&name)?;
    write::new_project(folder, &text)?;
    let files = json!({ "form": "files-1", "files": { "project.yaml": fingerprint(text.as_bytes()), "project.layout.yaml": null } });
    let notes: Vec<String> = note.into_iter().collect();
    Ok((json!({ "ok": { "form": "new-answer-1", "name": name, "notes": notes, "files": files } }).to_string(), true))
}

/// Make a project in this folder: a new one, or an empty one. The answer has the form `new-answer-1`.
pub fn new_project(folder: &Path, name: Option<&str>) -> Result<Answer, String> {
    make(folder, name).or_else(answer_of)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The name that stands in the new file, as the checker reads it.
    fn name_in(name: &str) -> String {
        let text = text(name).unwrap_or_else(|_| panic!("{name}"));
        mm_format::load(&text).unwrap().0.str("name").unwrap_or_else(|| panic!("{text}")).to_string()
    }

    #[test]
    fn only_the_name_differs() {
        assert_eq!(text("my-robot").unwrap_or_default(), FIRST.replace("name: project", "name: my-robot"));
        for name in ["7", "null", "true", "1e3", "010", "2026-06-01"] {
            assert_eq!(name_in(name), name);
        }
    }

    #[test]
    fn a_folder_gives_the_name() {
        for (folder, wanted) in [("my-robot", "my-robot"), ("My Robot", "my-robot"), ("Über", "ber"), ("  ", "project"), ("7", "7"), ("a__b", "a--b"), ("機械", "project")] {
            let (name, note) = name_of(None, folder).unwrap();
            assert_eq!(name, wanted);
            assert!(is_project_name(&name));
            assert_eq!(name_in(&name), name);
            assert_eq!(note.is_some(), folder != wanted);
        }
        assert_eq!(name_of(Some("ok-1"), "x").unwrap(), ("ok-1".to_string(), None));
        for wrong in ["", "-a", "A", "a_b", "a b"] {
            assert_eq!(name_of(Some(wrong), "x").unwrap_err().code, "bad-name", "{wrong:?}");
        }
    }
}
