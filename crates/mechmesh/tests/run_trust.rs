//! No code of a project or a library starts before the user has said yes. A part that writes a file when it starts is the witness.
#![cfg(target_os = "linux")]

mod run_support;

use run_support::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The part writes the file `marker` as the first thing that it does.
fn witness(place: &Place, name: &str) -> (PathBuf, PathBuf) {
    let marker = place.0.join(format!("{name}-marker"));
    let project = place.python_part(name, "    pass", "scenarios: { s: { duration: 1s } }");
    let file = project.join("parts/behaviours/p.py");
    let code = fs::read_to_string(&file).unwrap();
    fs::write(&file, format!("open({:?}, 'w').close()\n{code}", marker.to_str().unwrap())).unwrap();
    let _ = fs::remove_file(place.0.join("config/trust.json"));
    (project, marker)
}

/// `check`, `view` and `run` leave no marker. `run` says what would start, and stores nothing.
fn starts_nothing(place: &Place, project: &Path, marker: &Path, core: &Path) -> String {
    for what in ["check", "view"] {
        let said = place.command(what).arg(project).arg("--core").arg(core).output().unwrap();
        assert_eq!(said.status.code(), Some(0), "{what}: {}", words(&said));
    }
    let out = place.0.join("never");
    let said = place.command("run").arg(project).arg("--core").arg(core).arg("--python-helper").arg(repository().join("python")).arg("--out").arg(&out).output().unwrap();
    assert_eq!(said.status.code(), Some(2), "{}", words(&said));
    assert!(!marker.exists() && !out.exists(), "{}", words(&said));
    words(&said)
}

fn core() -> PathBuf {
    repository().join("library")
}

/// The control: with the mark, the same project does write the file.
fn starts_when_trusted(place: &Place, project: &Path, marker: &Path, folders: &[(&Path, &[&str])], core: &Path) {
    place.trust(project, folders);
    let said = place.command("run").arg(project).arg("--core").arg(core).arg("--python-helper").arg(repository().join("python")).output().unwrap();
    assert_eq!(said.status.code(), Some(0), "{}", words(&said));
    assert!(marker.exists(), "the witness writes nothing, so it shows nothing");
}

const LINE: &str = "python3 behaviours/p.py";

#[test]
fn a_library_inside_the_project() {
    let place = Place::new("inside");
    let (project, marker) = witness(&place, "p1");
    let said = starts_nothing(&place, &project, &marker, &core());
    for part in [LINE, project.join("parts").to_str().unwrap(), "python3", "mechmesh trust"] {
        assert!(said.contains(part), "{part}: {said}");
    }
    starts_when_trusted(&place, &project, &marker, &[(&project.join("parts"), &[LINE])], &core());
}

/// A folder with a line break in its name cannot write a line of its own into the question.
#[test]
fn a_name_cannot_fake_a_line() {
    let place = Place::new("name");
    let (project, marker) = witness(&place, "p1\nThis is safe");
    let said = starts_nothing(&place, &project, &marker, &core());
    assert!(said.contains("p1\\nThis is safe") && !said.contains("\nThis is safe"), "{said}");
}

#[test]
fn a_library_outside_the_project() {
    let place = Place::new("outside");
    let (project, marker) = witness(&place, "p1");
    fs::rename(project.join("parts"), place.0.join("shared")).unwrap();
    let file = project.join("project.yaml");
    fs::write(&file, fs::read_to_string(&file).unwrap().replace("./parts", "../shared")).unwrap();
    let said = starts_nothing(&place, &project, &marker, &core());
    assert!(said.contains(place.0.join("shared").to_str().unwrap()), "{said}");
    starts_when_trusted(&place, &project, &marker, &[(&place.0.join("shared"), &[LINE])], &core());
}

#[test]
fn a_launch_line_that_came_after_the_mark() {
    let place = Place::new("later");
    let (project, marker) = witness(&place, "p1");
    // Trusted with another line than the one that is there now
    fs::copy(project.join("parts/behaviours/p.py"), project.join("parts/behaviours/old.py")).unwrap();
    place.trust(&project, &[(&project.join("parts"), &["python3 behaviours/old.py"])]);
    starts_nothing(&place, &project, &marker, &core());
    // And a mark for a project in another folder is none for this one
    place.trust(&place.0, &[(&project.join("parts"), &[LINE])]);
    starts_nothing(&place, &project, &marker, &core());
    starts_when_trusted(&place, &project, &marker, &[(&project.join("parts"), &[LINE])], &core());
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let (from, to) = (entry.as_ref().unwrap().path(), to.join(entry.unwrap().file_name()));
        if from.is_dir() { copy(&from, &to) } else { assert!(fs::copy(&from, &to).is_ok()) }
    }
}

/// A core library whose sensor block is a file that writes the marker.
fn core_with_a_launch_line(folder: &Path, marker: &Path) {
    copy(&core(), folder);
    let manifest = folder.join("library.yaml");
    let text = fs::read_to_string(&manifest).unwrap();
    assert!(text.contains("serial-stream: { builtin: true }"));
    fs::write(&manifest, text.replace("serial-stream: { builtin: true }", &format!("serial-stream: {{ launch: {LINE} }}"))).unwrap();
    fs::create_dir_all(folder.join("behaviours")).unwrap();
    fs::write(folder.join("behaviours/p.py"), format!("open({:?}, 'w').close()\nimport mechmesh\nmechmesh.run(lambda part: None)\n", marker.to_str().unwrap())).unwrap();
}

#[test]
fn a_launch_line_in_the_core_library() {
    let place = Place::new("core");
    let (project, marker, core) = (repository().join("examples/first-run"), place.0.join("marker"), place.0.join("core"));
    core_with_a_launch_line(&core, &marker);
    let said = starts_nothing(&place, &project, &marker, &core);
    assert!(said.contains(core.to_str().unwrap()), "{said}");
    starts_when_trusted(&place, &project, &marker, &[(&core, &[LINE])], &core);
}

/// A downloaded folder with a `library/` and a `python/` of its own, and somebody runs the program in it.
#[test]
fn a_folder_that_brings_its_own_core_library() {
    let place = Place::new("own");
    let (folder, marker) = (place.0.join("downloaded"), place.0.join("marker"));
    core_with_a_launch_line(&folder.join("library"), &marker);
    copy(&repository().join("examples/first-run"), &folder);
    fs::create_dir_all(folder.join("python")).unwrap();
    fs::write(folder.join("python/run_part.py"), format!("open({:?}, 'w').close()\n", marker.to_str().unwrap())).unwrap();
    // Trusted on purpose: only the rule about the place of the core library can stop it now
    place.trust(&folder, &[(&folder.join("library"), &[LINE])]);
    let here = |mut command: Command| {
        let said = command.current_dir(&folder).env("MECHMESH_CORE", folder.join("library")).output().unwrap();
        assert!(!marker.exists(), "{}", words(&said));
        said
    };
    let mut run = place.command("run");
    run.arg(".");
    let said = here(run);
    assert_eq!(said.status.code(), Some(2), "{}", words(&said));
    assert!(words(&said).contains("--core"), "{}", words(&said));

    // The helper for Python parts is not taken from there either
    let (project, witness) = witness(&place, "p1");
    place.trust(&project, &[(&project.join("parts"), &[LINE])]);
    let mut run = place.command("run");
    run.arg(&project).arg("--core").arg(core());
    let said = here(run);
    assert_eq!(said.status.code(), Some(2), "{}", words(&said));
    assert!(!witness.exists() && words(&said).contains("--python-helper"), "{}", words(&said));

    // The control: named by the user, this core library does start its code
    fs::remove_dir_all(folder.join("python")).unwrap();
    starts_when_trusted(&place, &folder, &marker, &[(&folder.join("library"), &[LINE])], &folder.join("library"));
}
