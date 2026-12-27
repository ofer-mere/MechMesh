//! No code of a project starts before the user has said yes, also not through `mechmesh engine`, and `mechmesh trust` asks for that yes.
#![cfg(target_os = "linux")]

mod engine_support;
mod run_support;

use engine_support::*;
use run_support::*;
use serde_json::json;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

const LINE: &str = "python3 behaviours/p.py";

/// A part that writes the file `marker` as the first thing that it does.
fn witness(place: &Place, name: &str) -> (PathBuf, PathBuf) {
    let marker = place.0.join(format!("{name}-marker"));
    let project = place.untrusted_part(name, "    pass", "scenarios: { s: { duration: 1s } }");
    let file = project.join("parts/behaviours/p.py");
    let code = fs::read_to_string(&file).unwrap();
    fs::write(&file, format!("open({:?}, 'w').close()\n{code}", marker.to_str().unwrap())).unwrap();
    (project, marker)
}

/// `mechmesh trust` with these words on its input.
fn trust(place: &Place, project: &Path, more: &[&str], says: &str) -> Output {
    let mut command = place.command("trust");
    command.arg(project).arg("--core").arg(repository().join("library")).args(more);
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    // Without a question nobody reads it
    let _ = child.stdin.take().unwrap().write_all(says.as_bytes());
    child.wait_with_output().unwrap()
}

#[test]
fn the_engine_starts_nothing_without_a_yes() {
    let place = Place::new("trust-engine");
    let (project, marker) = witness(&place, "p1");
    let mut client = Client::new(&place, &project);
    let hello = json!({ "hello": { "version": 0 } });
    let asked = client.ok(hello.clone())["trust"].clone();
    assert_eq!((&asked["state"], &asked["folder"]), (&json!("needed"), &json!(project)));
    let [start_line] = &asked["starts"].as_array().unwrap()[..] else { panic!("{asked}") };
    assert_eq!((&start_line["folder"], &start_line["launch"]), (&json!(project.join("parts")), &json!(LINE)));
    assert!(Path::new(start_line["interpreter"].as_str().unwrap()).is_absolute(), "{asked}");
    client.ok(state());
    let run = start("s", json!("max"), false, Some(&place.0.join("out")));
    assert_eq!(client.error(run.clone()), "not-trusted");

    // The user reads the list, and meanwhile the project gets another launch line
    fs::copy(project.join("parts/behaviours/p.py"), project.join("parts/behaviours/q.py")).unwrap();
    let manifest = project.join("parts/library.yaml");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, text.replace("p.py", "q.py")).unwrap();
    assert_eq!(client.error(json!({ "trust": { "ask": asked["ask"] } })), "trust-changed");
    assert_eq!(client.error(json!({ "trust": { "ask": "yes" } })), "trust-changed");
    assert_eq!(client.error(run.clone()), "not-trusted");
    assert!(!marker.exists() && !place.0.join("out").exists());

    let now = client.ok(hello.clone())["trust"].clone();
    assert_eq!(now["starts"][0]["launch"], "python3 behaviours/q.py");
    client.ok(json!({ "trust": { "ask": now["ask"] } }));
    let given = client.ok(hello)["trust"].clone();
    assert!(given["state"] == "given" && given.get("ask").is_none(), "{given}");
    assert!(!marker.exists(), "a yes alone starts nothing");
    client.ok(run);
    assert_eq!(client.ended()["verdict"], "passed");
    assert!(marker.exists(), "the witness writes nothing, so it shows nothing");
}

#[test]
fn the_command_asks() {
    let place = Place::new("trust-command");
    let (project, marker) = witness(&place, "p1");
    let runs = || place.run(&project).output().unwrap().status.code() == Some(0);
    for says in ["", "\n", "no\n", "y\n", "yes please\n"] {
        let said = trust(&place, &project, &[], says);
        assert_eq!(said.status.code(), Some(1), "{says:?}: {}", words(&said));
        let list = words(&said);
        let means = list.find(mm_host::TRUSTING_MEANS).expect("what a yes means");
        for part in [LINE, project.join("parts").to_str().unwrap(), "With the program: /"] {
            assert!(list.find(part).is_some_and(|at| at < means), "{part}: {list}");
        }
    }
    assert!(!runs() && !marker.exists());
    assert_eq!(trust(&place, &project, &[], "yes\n").status.code(), Some(0));
    assert!(!marker.exists(), "a yes alone starts nothing");
    assert!(runs() && marker.exists());
    assert!(words(&trust(&place, &project, &[], "")).contains("already"));

    // Taken back, by the project file too, and also when the folder is gone
    let file = project.join("project.yaml");
    assert_eq!(trust(&place, &file, &["--remove"], "").status.code(), Some(0));
    assert!(!runs());
    assert!(words(&trust(&place, &file, &["--remove"], "")).contains("was not trusted"));
    assert_eq!(trust(&place, &project, &["--yes"], "").status.code(), Some(0));
    assert!(runs());
    fs::rename(&project, place.0.join("elsewhere")).unwrap();
    assert!(words(&trust(&place, &project, &["--remove"], "")).contains("not trusted any more"));
    fs::rename(place.0.join("elsewhere"), &project).unwrap();
    assert!(!runs());

    let nothing = trust(&place, &repository().join("examples/first-run"), &[], "");
    assert!(nothing.status.code() == Some(0) && words(&nothing).contains("nothing to trust"));
    assert_eq!(trust(&place, &place.0.join("nowhere"), &["--yes"], "").status.code(), Some(2));
}

/// The files can change between the list and the yes.
#[test]
fn a_yes_to_an_older_list_counts_nothing() {
    use std::io::{BufRead, BufReader};
    let place = Place::new("trust-older");
    let (project, _) = witness(&place, "p1");
    let mut command = place.command("trust");
    command.arg(&project).arg("--core").arg(repository().join("library"));
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut said = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    while !line.contains(mm_host::TRUSTING_MEANS.lines().last().unwrap()) {
        line.clear();
        assert!(said.read_line(&mut line).unwrap() > 0);
    }
    fs::copy(project.join("parts/behaviours/p.py"), project.join("parts/behaviours/q.py")).unwrap();
    let manifest = project.join("parts/library.yaml");
    fs::write(&manifest, fs::read_to_string(&manifest).unwrap().replace("p.py", "q.py")).unwrap();
    child.stdin.take().unwrap().write_all(b"yes\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", words(&out));
    assert!(words(&out).contains("changed"), "{}", words(&out));
    assert_eq!(place.run(&project).output().unwrap().status.code(), Some(2));
}

/// A variable of the environment cannot name the core library: its code would run.
#[test]
fn the_core_library_does_not_come_from_the_environment() {
    let place = Place::new("trust-core");
    let project = repository().join("examples/first-run");
    for what in ["engine", "trust"] {
        let mut command = place.command(what);
        let said = command.arg(&project).env("MECHMESH_CORE", repository().join("library")).current_dir(repository()).stdin(Stdio::null()).output().unwrap();
        assert_eq!(said.status.code(), Some(2), "{what}: {}", words(&said));
        assert!(words(&said).contains("--core") && said.stdout.is_empty(), "{what}: {}", words(&said));
    }
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let (from, to) = (entry.as_ref().unwrap().path(), to.join(entry.unwrap().file_name()));
        if from.is_dir() { copy(&from, &to) } else { assert!(fs::copy(&from, &to).is_ok()) }
    }
}

/// A core library with code in it, which the user even trusts, stands in the environment. The one that the client names is used.
#[test]
fn a_core_library_in_the_environment_starts_nothing() {
    let place = Place::new("trust-variable");
    let (project, marker, core) = (repository().join("examples/first-run"), place.0.join("marker"), place.0.join("core"));
    copy(&repository().join("library"), &core);
    let manifest = core.join("library.yaml");
    let text = fs::read_to_string(&manifest).unwrap();
    let line = "serial-stream: { builtin: true }";
    assert!(text.contains(line));
    fs::write(&manifest, text.replace(line, &format!("serial-stream: {{ launch: {LINE} }}"))).unwrap();
    fs::create_dir_all(core.join("behaviours")).unwrap();
    fs::write(core.join("behaviours/p.py"), format!("open({:?}, 'w').close()\nimport mechmesh\nmechmesh.run(lambda part: None)\n", marker.to_str().unwrap())).unwrap();
    place.trust(&project, &[(&core, &[LINE])]);
    let run = |named: &Path| {
        let mut command = place.command("engine");
        command.arg(&project).arg("--core").arg(named).env("MECHMESH_CORE", &core);
        let mut client = Client::of(command);
        client.ok(start("ten_seconds", json!("max"), false, None));
        assert_eq!(client.ended()["verdict"], "passed");
    };
    run(&repository().join("library"));
    assert!(!marker.exists());
    // The control: named by the user, it does start its code
    run(&core);
    assert!(marker.exists(), "the witness writes nothing, so it shows nothing");
}
