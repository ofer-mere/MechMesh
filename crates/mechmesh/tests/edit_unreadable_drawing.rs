//! `place --forget` when `project.layout.yaml` cannot be read: the one way out that needs no text editor.

mod edit_help;

use edit_help::{edit, ops, request, run, said, walk_file, work};
use serde_json::{Value as Json, json};
use std::fs;
use std::path::{Path, PathBuf};

/// The drawing of the reviewer of the app.
const WRONG: &str = "format: 1\nkind: layout\ncomponents:\n  gps:\n    at: [\"a\", {}]\n";

/// What stands there afterwards: a drawing without places, as after `--forget` in a good one.
const EMPTY: &str = "# Where the boxes sit in the app. Nothing else depends on this file.\nformat: 1\nkind: layout\n";

const LAYOUT: &str = "project.layout.yaml";
const WAY_OUT: &str = "use place --forget. Only the places of the boxes are lost";

fn folder(name: &str, layout: impl AsRef<[u8]>) -> PathBuf {
    let folder = work(&format!("unreadable-{name}"));
    fs::write(folder.join("project.yaml"), walk_file("05-connected.yaml")).unwrap();
    fs::write(folder.join(LAYOUT), layout).unwrap();
    folder
}

fn layout(folder: &Path) -> Vec<u8> {
    fs::read(folder.join(LAYOUT)).unwrap()
}

/// The project is as it was, and nothing but the two files is in the folder.
fn only_the_drawing(folder: &Path) {
    assert_eq!(fs::read_to_string(folder.join("project.yaml")).unwrap(), walk_file("05-connected.yaml"));
    let mut names: Vec<String> = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names, [LAYOUT, "project.yaml"]);
}

fn forget() -> String {
    ops(json!([{ "place": { "forget": true } }])).to_string()
}

fn undo(answer: &Json) -> String {
    json!({ "form": "edit-1", "take_back": answer["ok"]["patch"] }).to_string()
}

/// The request must be refused with this code, and the drawing stays. Returns the sentence.
fn refused(folder: &Path, asked: &str, code: &str) -> String {
    let before = layout(folder);
    let (exit, answer) = request(folder, ".", asked);
    assert_eq!((exit, answer["error"]["code"].as_str()), (Some(1), Some(code)), "{answer}");
    assert_eq!(layout(folder), before);
    only_the_drawing(folder);
    answer["error"]["text"].as_str().unwrap().to_string()
}

#[test]
fn it_is_thrown_away_and_comes_back() {
    let with = |place: &str| format!("format: 1\nkind: layout\ncomponents:\n  gps: {{ at: {place} }}\n");
    let drawings = [
        ("words", WRONG.to_string()),
        ("huge", with("[1e300, 1]")),
        ("no-number", with("[.nan, 1]")),
        ("three", with("[1, 2, 3]")),
        ("no-yaml", "kind: [\n".to_string()),
        ("other-kind", "format: 1\nkind: project\n".to_string()),
        ("empty", String::new()),
        ("not-one-line-end", "\u{feff}format: 1\r\nkind: [\rx \u{e9}\u{1f916}\0".to_string()),
    ];
    for (name, old) in drawings {
        let folder = folder(name, &old);
        let (code, done) = request(&folder, ".", &forget());
        assert_eq!(code, Some(0), "{name}: {done}");
        assert_eq!(layout(&folder), EMPTY.as_bytes(), "{name}");
        only_the_drawing(&folder);
        let note = done["ok"]["notes"][0].as_str().unwrap_or_default();
        assert!(note.starts_with("The old project.layout.yaml could not be read: "), "{name}: {done}");
        assert_eq!(done["ok"]["result"]["layout"], json!({ "parts": [], "links": [] }));

        let (code, undone) = request(&folder, ".", &undo(&done));
        assert_eq!(code, Some(0), "{name}: {undone}");
        assert_eq!(layout(&folder), old.as_bytes(), "{name}");
        only_the_drawing(&folder);
        let note = undone["ok"]["notes"][0].as_str().unwrap_or_default();
        assert!(note.starts_with("project.layout.yaml is as it was before, and it cannot be read: "), "{name}: {undone}");
        // The app shows the project again.
        assert_eq!(undone["ok"]["result"]["view"]["readable"], true, "{name}");

        // And once more: the answer of the undo is the redo.
        let (code, again) = request(&folder, ".", &undo(&undone));
        assert_eq!(code, Some(0), "{name}: {again}");
        assert_eq!(layout(&folder), EMPTY.as_bytes(), "{name}");
        assert_eq!(again["ok"]["notes"], json!([]), "{name}");
        edit(&folder, "place gps 1 2");
    }
}

/// As the app and as a person ask for it.
#[test]
fn the_command_of_the_review() {
    let folder = folder("command", WRONG);
    let output = run(&folder, &["edit", ".", "place", "--forget", "--dry-run"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert_eq!(layout(&folder), WRONG.as_bytes());
    let output = run(&folder, &["edit", ".", "place", "--forget", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert_eq!(layout(&folder), EMPTY.as_bytes());
    let answer = folder.with_file_name("unreadable-command.json");
    fs::write(&answer, &output.stdout).unwrap();
    let output = run(&folder, &["edit", ".", "take-back", answer.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert_eq!(layout(&folder), WRONG.as_bytes());
    let output = run(&folder, &["edit", ".", "place", "--forget"]);
    assert!(said(&output).contains("Note: The old project.layout.yaml could not be read: components.gps.at.0: 'a' is not of type 'number'"), "{}", said(&output));
    // With the fingerprint that the app has seen, and with another one.
    fs::write(folder.join(LAYOUT), WRONG).unwrap();
    let ask = |print: &Json| json!({ "form": "edit-1", "made_for": { LAYOUT: print }, "ops": [{ "place": { "forget": true } }] }).to_string();
    let other = json!("sha256:0000000000000000000000000000000000000000000000000000000000000000");
    refused(&folder, &ask(&other), "changed-since");
    let (_, answer) = request(&folder, ".", &ops(json!([{ "set": { "on": { "kind": "project", "path": "" }, "key": ["world", "seed"], "typed": "9" } }])).to_string());
    let seen = &answer["ok"]["result"]["files"]["files"][LAYOUT];
    assert!(seen.is_string(), "{answer}");
    let (code, answer) = request(&folder, ".", &ask(seen));
    assert_eq!(code, Some(0), "{answer}");
}

/// Forget, and put a box down, in one step.
#[test]
fn together_with_a_place() {
    let folder = folder("together", WRONG);
    let place = json!({ "place": { "places": [{ "on": { "kind": "part", "path": "gps" }, "at": [3, 4] }] } });
    let (code, done) = request(&folder, ".", &ops(json!([{ "place": { "forget": true } }, place])).to_string());
    assert_eq!(code, Some(0), "{done}");
    assert_eq!(done["ok"]["result"]["layout"]["parts"], json!([{ "path": "gps", "x": 3, "y": 4 }]));
    only_the_drawing(&folder);
    let (code, undone) = request(&folder, ".", &undo(&done));
    assert_eq!(code, Some(0), "{undone}");
    assert_eq!(layout(&folder), WRONG.as_bytes());
    // The other way round, the place comes first and is refused.
    refused(&folder, &ops(json!([place, { "place": { "forget": true } }])).to_string(), "unreadable");
}

#[test]
fn one_place_is_refused_and_names_the_way_out() {
    let folder = folder("one", WRONG);
    let one = ops(json!([{ "place": { "places": [{ "on": { "kind": "part", "path": "gps" }, "at": [3, 4] }] } }])).to_string();
    let said_ = refused(&folder, &one, "unreadable");
    assert!(said_.contains("components.gps.at.0: 'a' is not of type 'number'") && said_.contains(WAY_OUT), "{said_}");
    let rename = ops(json!([{ "rename": { "on": { "kind": "part", "path": "gps" }, "name": "g2" } }])).to_string();
    assert!(refused(&folder, &rename, "unreadable").contains(WAY_OUT));
    // To forget one thing is no command.
    let output = run(&folder, &["edit", ".", "place", "gps", "--forget"]);
    assert_eq!(output.status.code(), Some(2), "{}", said(&output));
    assert_eq!(layout(&folder), WRONG.as_bytes());
}

/// An answer is text, so it could not bring these bytes back.
#[test]
fn what_is_no_text_is_taken_away_by_hand() {
    let folder = folder("bytes", b"format: 1\nkind: layout\n# \xff\xfe\n");
    for asked in [forget(), ops(json!([{ "place": { "places": [{ "on": { "kind": "part", "path": "gps" }, "at": [3, 4] }] } }])).to_string()] {
        let said = refused(&folder, &asked, "unreadable");
        assert!(said.contains("it is not UTF-8 text") && said.contains("Take the file away by hand"), "{said}");
        assert!(!said.contains(WAY_OUT), "{said}");
    }
}

/// The lock, and a patch that does not fit: as with a good drawing.
#[test]
fn what_protects_the_file_stays() {
    let folder = folder("lock", WRONG);
    fs::write(folder.join("project.yaml.mechmesh-new"), "").unwrap();
    let (code, answer) = request(&folder, ".", &forget());
    assert_eq!((code, answer["error"]["code"].as_str()), (Some(1), Some("busy")), "{answer}");
    assert_eq!(layout(&folder), WRONG.as_bytes());
    fs::remove_file(folder.join("project.yaml.mechmesh-new")).unwrap();

    let (code, done) = request(&folder, ".", &forget());
    assert_eq!(code, Some(0), "{done}");
    let mut other = done.clone();
    other["ok"]["patch"]["files"][0]["splices"][0]["old"] = json!("kind: [ # another\n");
    refused(&folder, &undo(&other), "bad-patch");
    let mine = format!("{EMPTY}# mine\n");
    fs::write(folder.join(LAYOUT), &mine).unwrap();
    refused(&folder, &undo(&done), "changed-since");
    // Such a patch never does this to the project.
    let (_, body) = request(&folder, ".", &ops(json!([{ "add-body": {} }])).to_string());
    let mut broken = body.clone();
    let text = fs::read_to_string(folder.join("project.yaml")).unwrap();
    let file = &mut broken["ok"]["patch"]["files"][0];
    file["splices"] = json!([{ "at": 0, "old": "kind: [\n", "new": text }]);
    file["before"] = request(&self::folder("lock-other", "kind: [\n"), ".", &forget()).1["ok"]["patch"]["files"][0]["before"].clone();
    let (code, answer) = request(&folder, ".", &undo(&broken));
    assert_eq!((code, answer["error"]["code"].as_str()), (Some(1), Some("bad-patch")), "{answer}");
    assert_eq!(fs::read_to_string(folder.join("project.yaml")).unwrap(), text);
}

#[cfg(unix)]
mod on_unix {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn a_link_and_a_read_only_file() {
        let folder = folder("link", WRONG);
        let outside = work("unreadable-outside").join("drawing");
        fs::rename(folder.join(LAYOUT), &outside).unwrap();
        symlink(&outside, folder.join(LAYOUT)).unwrap();
        let said = refused(&folder, &forget(), "not-a-normal-file");
        assert!(said.contains("Put a normal file in its place, or take it away, by hand"), "{said}");
        assert!(folder.join(LAYOUT).is_symlink());

        fs::remove_file(folder.join(LAYOUT)).unwrap();
        fs::write(folder.join(LAYOUT), WRONG).unwrap();
        fs::set_permissions(folder.join(LAYOUT), fs::Permissions::from_mode(0o444)).unwrap();
        assert_eq!(refused(&folder, &forget(), "read-only"), "project.layout.yaml is read-only; MechMesh does not change it");
        // The new file keeps the rights of the old one.
        fs::set_permissions(folder.join(LAYOUT), fs::Permissions::from_mode(0o640)).unwrap();
        assert_eq!(request(&folder, ".", &forget()).0, Some(0));
        assert_eq!(fs::metadata(folder.join(LAYOUT)).unwrap().permissions().mode() & 0o777, 0o640);
    }
}
