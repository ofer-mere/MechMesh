//! What `edit` and `new` refuse: every code once, the exit codes, and folders that come from a stranger.
//! After each refusal the files are as before, and no file of ours is left.

mod edit_help;

use edit_help::{edit, program, repository, request, run, said, walk_file, work};
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Every file of a folder with its bytes. A symbolic link counts with its target.
fn all(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = match fs::read_link(&path) {
            Ok(target) => format!("link to {}", target.display()).into_bytes(),
            Err(_) if path.is_dir() => b"folder".to_vec(),
            Err(_) => fs::read(&path).unwrap(),
        };
        out.insert(name, bytes);
    }
    out
}

fn folder_with(name: &str, step: &str) -> PathBuf {
    let folder = work(name);
    fs::write(folder.join("project.yaml"), walk_file(step)).unwrap();
    folder
}

/// The request is refused with this code and these words, and nothing changes.
fn refused(folder: &Path, request_text: &str, code: &str, words: &str) {
    let before = all(folder);
    let (exit, answer) = request(folder, ".", request_text);
    assert_eq!(exit, Some(1), "{request_text}: {answer}");
    assert_eq!(answer["error"]["code"], code, "{answer}");
    assert!(answer["error"]["text"].as_str().unwrap().contains(words), "{answer}");
    assert_eq!(all(folder), before, "{request_text}");
}

fn ops(ops: serde_json::Value) -> String {
    json!({ "form": "edit-1", "ops": ops }).to_string()
}

fn port(path: &str) -> serde_json::Value {
    json!({ "kind": "port", "path": path })
}

fn part(path: &str) -> serde_json::Value {
    json!({ "kind": "part", "path": path })
}

#[test]
fn each_code_once() {
    let folder = folder_with("codes", "05-connected.yaml");
    let refuse = |op: serde_json::Value, code: &str, words: &str| refused(&folder, &ops(json!([op])), code, words);
    let link = json!({ "kind": "link", "path": "gps_computer" });
    let body = json!({ "kind": "body", "path": "robot" });
    refuse(json!({ "remove": { "things": [part("gps")] } }), "has-uses", "gps is used in 1 place");
    refuse(json!({ "remove": { "things": [body] } }), "has-uses", "robot is used in 3 places");
    refuse(json!({ "rename": { "on": part("gps"), "name": "computer" } }), "name-taken", "the name 'computer' is in use");
    refuse(json!({ "rename": { "on": part("gps"), "name": "power" } }), "name-taken", "the name 'power' is in use");
    refuse(json!({ "add-part": { "type": "lib/gps-receiver", "name": "My GPS" } }), "bad-name", "'My GPS' is no name. Use lowercase letters");
    refuse(json!({ "add-part": { "type": "lib/gps-receiver", "name": "world" } }), "bad-name", "world");
    refuse(json!({ "add-part": { "type": "lib/nothing" } }), "no-such-thing", "there is no part type 'lib/nothing'");
    refuse(json!({ "add-part": { "type": "lib/serial-cable" } }), "no-such-thing", "is a type of link");
    refuse(json!({ "add-part": { "type": "lib/gps-receiver", "body": "ship" } }), "no-such-thing", "there is no body 'ship'");
    refuse(json!({ "set": { "on": part("gsp"), "key": ["label"], "typed": "x" } }), "no-such-thing", "there is no part 'gsp'");
    refuse(json!({ "connect": { "ports": [port("gps.uart"), port("computer.nothing")] } }), "no-such-thing", "computer has no port 'nothing'");
    refuse(json!({ "connect": { "ports": [port("gps.uart"), port("computer.eth0")] } }), "no-link-fits", "gps.uart");
    refuse(json!({ "connect": { "ports": [port("computer.uart1"), port("gps.uart")] } }), "no-link-fits", "gps.uart is already on gps_computer");
    refuse(json!({ "connect": { "port": port("computer.uart1"), "link": link } }), "no-link-fits", "a cable joins two ports");
    refuse(json!({ "disconnect": { "port": port("gps.uart"), "link": link } }), "cable-needs-two", "a cable needs two ports. Plug this end elsewhere, or remove the cable");
    refuse(json!({ "replug": { "link": link, "from": port("gps.uart"), "to": port("computer.eth0") } }), "no-link-fits", "");
    refuse(json!({ "replug": { "link": link, "from": port("computer.uart1"), "to": port("computer.uart2") } }), "no-such-thing", "computer.uart1 is not on gps_computer");
    refuse(json!({ "set": { "on": port("gps.uart"), "key": ["bitrate"], "typed": "5" } }), "cannot-set", "a port of type uart");
    refuse(json!({ "set": { "on": part("gps"), "key": ["settings", "nothing"], "typed": "5" } }), "cannot-set", "gps has no 'settings.nothing'");
    refuse(json!({ "unset": { "on": part("gps"), "key": ["type"] } }), "cannot-set", "must be there");
    refuse(json!({ "unset": { "on": part("gps"), "key": ["label"] } }), "cannot-set", "nothing to take out");
    let earth = |key: &str| json!({ "unset": { "on": { "kind": "project", "path": "" }, "key": ["world", "origin", key] } });
    refuse(earth("latitude"), "cannot-set", "must be there");
    let bare = folder_with("codes-bare", "03-on-a-body.yaml");
    let half = json!([{ "set": { "on": { "kind": "project", "path": "" }, "key": ["world", "origin", "latitude"], "typed": "52deg" } }]);
    refused(&bare, &ops(half), "would-be-unreadable", "with this change the project could not be read");
}

#[test]
fn all_or_nothing() {
    let folder = folder_with("all-or-nothing", "05-connected.yaml");
    let two = json!([{ "add-body": { "name": "mast" } }, { "add-body": { "name": "mast" } }]);
    refused(&folder, &ops(two), "name-taken", "mast");
}

#[test]
fn copies_and_assemblies() {
    let folder = work("codes-team");
    edit_help::copy(&repository().join("examples/team"), &folder.join("examples/team"));
    edit_help::copy(&repository().join("library"), &folder.join("library"));
    let folder = folder.join("examples/team");
    let refuse = |op: serde_json::Value, code: &str, words: &str| refused(&folder, &ops(json!([op])), code, words);
    refuse(json!({ "remove": { "things": [part("robot1/gps")] } }), "inside-an-assembly", "'robot1/gps' is inside robot1. Only the file of that assembly can remove it");
    refuse(json!({ "rename": { "on": part("robot1"), "name": "x" } }), "one-copy", "'robot1' is one copy of 'robot'. Take 'robot' to change all copies");
    let air = json!({ "kind": "link", "path": "shared_air" });
    refuse(json!({ "disconnect": { "port": port("robot1.radio"), "link": air } }), "one-copy", "robot.radio");
    refuse(json!({ "connect": { "ports": [port("robot1/computer.uart0"), port("station.uart0")] } }), "inside-an-assembly", "robot1");
    // All copies together leave the air.
    edit(&folder, "disconnect robot.radio shared_air");
    assert!(fs::read_to_string(folder.join("project.yaml")).unwrap().contains("ports: [station_radio.antenna, jammer.antenna]"));
    edit(&folder, "connect robot.radio --link shared_air");
    assert!(fs::read_to_string(folder.join("project.yaml")).unwrap().contains("ports: [station_radio.antenna, jammer.antenna, robot.radio]"));
    // One value inside one robot.
    edit(&folder, "set robot2/gps settings accuracy 3m");
    let text = fs::read_to_string(folder.join("project.yaml")).unwrap();
    assert!(text.contains("robot2: { settings: { start: [20m, 0m, 0m] }, set: { gps.accuracy: 3m } }"), "{text}");
}

#[test]
fn files_that_changed_or_cannot_be_read() {
    let folder = folder_with("changed", "05-connected.yaml");
    let made = "sha256:0000000000000000000000000000000000000000000000000000000000000000";
    let old = json!({ "form": "edit-1", "made_for": { "project.yaml": made }, "ops": [{ "add-body": {} }] }).to_string();
    refused(&folder, &old, "changed-since", "project.yaml was changed since you last read it. Nothing was written");

    // Undo after a change from outside.
    let (_, answer) = request(&folder, ".", &ops(json!([{ "add-body": { "name": "mast" } }])));
    let undo = json!({ "form": "edit-1", "take_back": answer["ok"]["patch"] });
    let after = fs::read_to_string(folder.join("project.yaml")).unwrap();
    fs::write(folder.join("project.yaml"), after.clone() + "# mine\n").unwrap();
    refused(&folder, &undo.to_string(), "changed-since", "project.yaml was changed");
    fs::write(folder.join("project.yaml"), &after).unwrap();

    // A patch that somebody made.
    for name in ["other.yaml", "../x", "/etc/passwd", "sub/project.yaml", "project.local.yaml", ""] {
        let mut bad = undo.clone();
        bad["take_back"]["files"][0]["file"] = json!(name);
        refused(&folder, &bad.to_string(), "bad-patch", &format!("the patch names '{name}'. Only the project file and its layout can be changed"));
    }
    let mut bad = undo.clone();
    bad["take_back"]["files"][0]["before"] = json!(made);
    refused(&folder, &bad.to_string(), "bad-patch", "");
    bad = undo.clone();
    bad["take_back"]["files"][0]["splices"][0]["at"] = json!(u64::MAX);
    refused(&folder, &bad.to_string(), "bad-patch", "");
    bad = undo.clone();
    bad["take_back"]["files"][0]["before"] = json!(null);
    refused(&folder, &bad.to_string(), "bad-patch", "");
    let (code, _) = request(&folder, ".", &undo.to_string());
    assert_eq!(code, Some(0));
    assert_eq!(fs::read_to_string(folder.join("project.yaml")).unwrap(), walk_file("05-connected.yaml"));

    fs::write(folder.join("project.yaml"), "format: 1\nkind: project\ncomponents: { a: [1, 2 }\n").unwrap();
    refused(&folder, &ops(json!([{ "add-body": {} }])), "unreadable", "project.yaml cannot be read: line 3");
    fs::write(folder.join("project.yaml"), "format: 1\nkind: project\nname: x\n").unwrap();
    refused(&folder, &ops(json!([{ "add-body": {} }])), "unreadable", "is a required property");

    // A layout that cannot be read stops only what would change it.
    fs::write(folder.join("project.yaml"), walk_file("05-connected.yaml")).unwrap();
    fs::write(folder.join("project.layout.yaml"), "kind: [\n").unwrap();
    refused(&folder, &ops(json!([{ "place": { "places": [{ "on": part("gps"), "at": [5, 5] }] } }])), "unreadable", "project.layout.yaml cannot be read");
    edit(&folder, "add-body --name mast");
}

#[test]
fn what_a_hand_must_do() {
    let folder = folder_with("by-hand", "05-connected.yaml");
    let text = walk_file("05-connected.yaml").replace("  robot: { motion: fixed }", "  ? robot\n  : { motion: fixed }");
    fs::write(folder.join("project.yaml"), text).unwrap();
    refused(&folder, &ops(json!([{ "rename": { "on": { "kind": "body", "path": "robot" }, "name": "rover" } }])), "cannot-edit-here", "In a text editor, ");
}

#[test]
fn the_exit_codes() {
    let folder = folder_with("exit", "05-connected.yaml");
    let code = |arguments: &[&str]| {
        let output = run(&folder, arguments);
        (output.status.code().unwrap(), said(&output))
    };
    let is = |arguments: &[&str], wanted: i32| {
        let (is, said) = code(arguments);
        assert_eq!(is, wanted, "{arguments:?}: {said}");
        said
    };
    is(&["edit", ".", "add-body", "--name", "mast", "--dry-run"], 0);
    assert_eq!(fs::read_to_string(folder.join("project.yaml")).unwrap(), walk_file("05-connected.yaml"));
    let words = is(&["edit", ".", "remove", "gps"], 1);
    assert!(words.contains("project.yaml:23: the cable gps_computer ends at gps.uart") && words.contains("--with-uses"), "{words}");
    for wrong in [
        &["edit", "."][..],
        &["edit", ".", "add-body", "--request", "-"],
        &["edit", "nowhere", "add-body"],
        &["edit", ".", "paint", "gps"],
        &["edit", ".", "connect", "gps.uart"],
        &["edit", ".", "place", "gps", "here", "5"],
        &["edit", ".", "take-back", "project.yaml"],
        &["edit", ".", "take-back", "nothing.json"],
        &["edit", ".", "remove", "ship:gps"],
        &["edit", ".", "--request", "project.yaml"],
        &["new"],
        &["edit", ".", "set", "gps", "label", "--jsn"],
        &["edit", ".", "set", "gps", "label", "--json"],
    ] {
        is(wrong, 2);
    }
    for wrong in [
        r#"{"form":"edit-2","ops":[{"add-body":{}}]}"#,
        r#"{"form":"edit-1"}"#,
        r#"{"form":"edit-1","ops":[]}"#,
        r#"{"form":"edit-1","ops":[{"paint":{}}]}"#,
        r#"{"form":"edit-1","ops":[{"add-body":{"colour":"red"}}]}"#,
        "{",
    ] {
        let (code, said) = request(&folder, ".", wrong);
        assert_eq!(code, Some(2), "{wrong}: {said}");
    }
    assert_eq!(all(&folder).len(), 1);

    // Words, JSON and undo from a file. A value may begin with a minus.
    is(&["edit", ".", "set", "gps", "at", "-0.1m, 0m, 0.5m"], 0);
    assert!(fs::read_to_string(folder.join("project.yaml")).unwrap().contains("at: [-0.1m, 0m, 0.5m]"));
    is(&["edit", ".", "unset", "gps", "at"], 0);
    let output = run(&folder, &["edit", ".", "set", "gps.uart", "baud", "9600", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    fs::write(folder.join("answer.json"), &output.stdout).unwrap();
    assert!(fs::read_to_string(folder.join("project.yaml")).unwrap().contains("ports: { uart: { baud: 9600 } }"));
    is(&["edit", ".", "take-back", "answer.json"], 0);
    assert_eq!(fs::read_to_string(folder.join("project.yaml")).unwrap(), walk_file("05-connected.yaml"));
    is(&["edit", ".", "place", "gps", "-10", "20.5"], 0);
    assert!(fs::read_to_string(folder.join("project.layout.yaml")).unwrap().contains("  gps: { at: [-10, 20.5] }\n"));
}

#[test]
fn two_things_with_one_name() {
    let folder = folder_with("one-name", "03-on-a-body.yaml");
    edit(&folder, "add-part lib/battery --name robot");
    let output = run(&folder, &["edit", ".", "rename", "robot", "rover"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(said(&output).contains("Write part:robot or body:robot"), "{}", said(&output));
    let output = run(&folder, &["edit", ".", "rename", "robot", "rover", "--json"]);
    let answer: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!((output.status.code(), &answer["error"]["code"]), (Some(1), &json!("two-things")));
    edit(&folder, "rename body:robot rover");
    let text = fs::read_to_string(folder.join("project.yaml")).unwrap();
    assert!(text.contains("  rover: { motion: fixed }") && text.contains("  robot: { type: lib/battery }") && text.contains("body: rover }"), "{text}");
}

#[test]
fn a_new_project_never_covers_anything() {
    let above = work("new");
    fs::create_dir(above.join("full")).unwrap();
    fs::write(above.join("full/notes.txt"), "mine").unwrap();
    fs::write(above.join("file"), "mine").unwrap();
    for name in ["full", "file"] {
        let output = run(&above, &["new", name, "--json"]);
        assert_eq!(output.status.code(), Some(1), "{}", said(&output));
        assert!(said(&output).contains("\"not-empty\""), "{}", said(&output));
    }
    assert_eq!(all(&above.join("full")).len(), 1);
    fs::create_dir(above.join("empty")).unwrap();
    assert_eq!(run(&above, &["new", "empty"]).status.code(), Some(0));
    assert_eq!(run(&above, &["new", "a", "--name", "Not Good"]).status.code(), Some(1));
    assert!(!above.join("a").exists());
    let output = run(&above, &["new", "My Robot", "--json"]);
    assert!(said(&output).contains("\"name\":\"my-robot\""), "{}", said(&output));
    assert!(fs::read_to_string(above.join("My Robot/project.yaml")).unwrap() == walk_file("01-new.yaml"));
    assert_eq!(run(&above, &["check", "My Robot"]).status.code(), Some(0));
}

#[test]
fn a_lock_that_was_left() {
    let folder = folder_with("lock", "05-connected.yaml");
    let lock = folder.join("project.yaml.mechmesh-new");
    fs::write(&lock, "").unwrap();
    refused(&folder, &ops(json!([{ "add-body": {} }])), "busy", "If none is running, the lock can be removed");
    // Looking is no edit, so it needs no lock.
    assert_eq!(run(&folder, &["edit", ".", "add-body", "--dry-run"]).status.code(), Some(0));
    let output = run(&folder, &["edit", ".", "--break-lock"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(!lock.exists());
    edit(&folder, "add-body");
    // Somebody took the name of the new layout.
    fs::write(folder.join("project.layout.yaml.mechmesh-next"), "mine").unwrap();
    refused(&folder, &ops(json!([{ "place": { "places": [{ "on": part("gps"), "at": [1, 2] }] } }])), "busy", "");
}

/// Somebody removes the lock again and again while a program renames a part. A rename changes both files, and at any
/// moment `--break-lock` finds something to finish or to clean up. The two files always say the same.
#[test]
fn the_lock_is_broken_while_a_program_edits() {
    let folder = folder_with("broken-at-work", "05-connected.yaml");
    fs::write(folder.join("project.layout.yaml"), "format: 1\nkind: layout\ncomponents:\n  gps0: { at: [1, 2] }\n").unwrap();
    edit(&folder, "rename gps gps0");
    let is_over = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let breaker = std::thread::spawn({
        let (folder, is_over) = (folder.clone(), is_over.clone());
        move || {
            let mut finished = 0;
            for n in 0.. {
                if is_over.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                // A pause of another length each time, so that it happens at every moment of an edit.
                std::thread::sleep(std::time::Duration::from_millis(n * 37 % 1009));
                let output = run(&folder, &["edit", ".", "--break-lock"]);
                assert_eq!(output.status.code(), Some(0), "{}", said(&output));
                finished += usize::from(said(&output).contains("as after the edit"));
            }
            finished
        }
    });
    let name_in = |file: &str| {
        let text = fs::read_to_string(folder.join(file)).unwrap();
        text.lines().find_map(|line| line.strip_prefix("  gps")?.split_once(':')?.0.parse::<usize>().ok()).unwrap()
    };
    let mut done = 0;
    for _ in 0..80 {
        let now = name_in("project.yaml");
        assert_eq!(now, name_in("project.layout.yaml"));
        let output = run(&folder, &["edit", ".", "rename", &format!("gps{now}"), &format!("gps{}", now + 1)]);
        match output.status.code() {
            Some(0) => done += 1,
            // The lock went away under the edit, and nothing was written.
            Some(1) => assert!(said(&output).contains("Another MechMesh") || said(&output).contains("was changed"), "{}", said(&output)),
            // It went after the last look at it, and so the first step was taken back.
            Some(2) => assert!(said(&output).contains("cannot be replaced"), "{}", said(&output)),
            _ => panic!("{}", said(&output)),
        }
        assert_eq!(name_in("project.yaml") > now, output.status.code() == Some(0), "{}", said(&output));
    }
    is_over.store(true, std::sync::atomic::Ordering::Relaxed);
    println!("{done} of 80 edits were done, {} of them were finished by --break-lock", breaker.join().unwrap());
    assert!(done > 0);
    assert_eq!(all(&folder).len(), 2);
}

/// Two programs that edit one project at the same time: every edit is in the file or was refused.
#[test]
fn two_programs_at_once() {
    const EACH: usize = 200;
    let folder = folder_with("two", "01-new.yaml");
    let work = |who: &'static str| {
        let folder = folder.clone();
        std::thread::spawn(move || {
            (0..EACH)
                .filter(|n| {
                    let output = run(&folder, &["edit", ".", "add-body", "--name", &format!("{who}{n}"), "--json"]);
                    match output.status.code() {
                        Some(0) => true,
                        Some(1) if said(&output).contains("\"busy\"") => false,
                        _ => panic!("{}", said(&output)),
                    }
                })
                .count()
        })
    };
    let (a, b) = (work("a"), work("b"));
    let done = a.join().unwrap() + b.join().unwrap();
    let text = fs::read_to_string(folder.join("project.yaml")).unwrap();
    assert_eq!(text.lines().filter(|line| line.contains("motion: fixed")).count(), done);
    assert_eq!(all(&folder).len(), 1);
    println!("{done} of {} edits were done, the others found the project busy", 2 * EACH);
    assert!(done > 0);
}

#[cfg(unix)]
mod on_unix {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    /// A symbolic link in the place of each file that is written. The file behind it stays.
    #[test]
    fn nothing_is_written_through_a_link() {
        let outside = work("links-outside");
        for name in ["project.yaml", "project.layout.yaml", "project.yaml.mechmesh-new", "project.yaml.mechmesh-next", "project.layout.yaml.mechmesh-next"] {
            let folder = folder_with("links", "05-connected.yaml");
            let marker = outside.join("marker");
            let text = if name == "project.layout.yaml" { "format: 1\nkind: layout\ncomponents:\n  gps: { at: [1, 2] }\n".to_string() } else { walk_file("05-connected.yaml") };
            fs::write(&marker, &text).unwrap();
            let _ = fs::remove_file(folder.join(name));
            symlink(&marker, folder.join(name)).unwrap();
            let both = ops(json!([{ "add-body": { "name": "x" } }, { "place": { "places": [{ "on": part("gps"), "at": [5, 5] }] } }]));
            let code = if name.contains(".mechmesh-") { "busy" } else { "not-a-normal-file" };
            refused(
                &folder,
                &both,
                code,
                if name.contains(".mechmesh-") {
                    "is a symbolic link, and MechMesh makes a file with this name while it edits. No MechMesh made this one. Remove it by hand"
                } else {
                    "is a symbolic link. Only a normal file is changed. Put a normal file in its place, or take it away, by hand"
                },
            );
            // A link that leads nowhere is no free name either.
            fs::remove_file(&marker).unwrap();
            refused(&folder, &both, code, "");
            assert!(!marker.exists());
            if name.contains(".mechmesh-") {
                // Nor is it removed as a lock.
                fs::write(&marker, &text).unwrap();
                let output = run(&folder, &["edit", ".", "--break-lock"]);
                assert_eq!(output.status.code(), Some(1), "{}", said(&output));
                assert!(said(&output).contains("Remove it by hand"), "{}", said(&output));
                // The two answers do not send the person in a circle.
                assert!(!said(&run(&folder, &["edit", ".", "add-body"])).contains("--break-lock"));
                assert_eq!(fs::read_to_string(&marker).unwrap(), text);
            }
        }
    }

    #[test]
    fn a_folder_with_the_name_of_the_lock() {
        let folder = folder_with("lock-folder", "05-connected.yaml");
        fs::create_dir(folder.join("project.yaml.mechmesh-new")).unwrap();
        refused(&folder, &ops(json!([{ "add-body": {} }])), "busy", "project.yaml.mechmesh-new is a folder, and");
        for words in [&["edit", ".", "add-body"][..], &["edit", ".", "--break-lock"]] {
            let output = run(&folder, words);
            assert_eq!(output.status.code(), Some(1));
            assert!(said(&output).trim_end().ends_with("Remove it by hand"), "{}", said(&output));
        }
        assert!(folder.join("project.yaml.mechmesh-new").is_dir());
    }

    /// The folder may be behind a link: the person named it. The files in it may not.
    #[test]
    fn a_project_folder_behind_a_link() {
        let top = work("folder-link");
        let real = top.join("real");
        fs::create_dir(&real).unwrap();
        symlink("real", top.join("link")).unwrap();
        let outside = top.join("outside");
        fs::write(real.join("project.yaml"), walk_file("05-connected.yaml")).unwrap();
        for (target, name) in [("link", "one"), ("link/project.yaml", "two")] {
            let output = run(&top, &["edit", target, "add-body", "--name", name]);
            assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        }
        let text = fs::read_to_string(real.join("project.yaml")).unwrap();
        assert!(text.contains("  one: { motion: fixed }") && text.contains("  two: { motion: fixed }"), "{text}");
        assert!(top.join("link").symlink_metadata().unwrap().is_symlink());
        let both = ops(json!([{ "add-body": { "name": "x" } }, { "place": { "places": [{ "on": part("gps"), "at": [5, 5] }] } }]));
        for name in ["project.yaml", "project.layout.yaml", "project.yaml.mechmesh-new", "project.yaml.mechmesh-next", "project.layout.yaml.mechmesh-next"] {
            let kept = fs::read(real.join(name)).ok();
            let _ = fs::remove_file(real.join(name));
            fs::write(&outside, &text).unwrap();
            symlink(&outside, real.join(name)).unwrap();
            refused(&top.join("link"), &both, if name.contains(".mechmesh-") { "busy" } else { "not-a-normal-file" }, "");
            assert_eq!(fs::read_to_string(&outside).unwrap(), text);
            fs::remove_file(real.join(name)).unwrap();
            kept.into_iter().for_each(|bytes| fs::write(real.join(name), bytes).unwrap());
        }
    }

    #[test]
    fn the_rights_of_the_file_stay() {
        let folder = folder_with("rights", "05-connected.yaml");
        let file = folder.join("project.yaml");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
        edit(&folder, "add-body");
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o640);
    }

    #[test]
    fn a_read_only_file() {
        let folder = folder_with("read-only", "05-connected.yaml");
        edit(&folder, "place gps 1 2");
        let rights = |name: &str, mode: u32| fs::set_permissions(folder.join(name), fs::Permissions::from_mode(mode)).unwrap();
        let body = ops(json!([{ "add-body": {} }]));
        let place = ops(json!([{ "place": { "places": [{ "on": part("gps"), "at": [5, 5] }] } }]));
        rights("project.yaml", 0o444);
        refused(&folder, &body, "read-only", "project.yaml is read-only; MechMesh does not change it");
        assert_eq!(run(&folder, &["edit", ".", "add-body", "--dry-run"]).status.code(), Some(1));
        // Only the file that would change counts.
        assert_eq!(request(&folder, ".", &place).0, Some(0));
        rights("project.layout.yaml", 0o444);
        let place = ops(json!([{ "place": { "places": [{ "on": part("gps"), "at": [6, 6] }] } }]));
        refused(&folder, &place, "read-only", "project.layout.yaml is read-only");
        rights("project.yaml", 0o644);
        assert_eq!(request(&folder, ".", &body).0, Some(0));
        // Taking the layout away would change it too.
        refused(&folder, &ops(json!([{ "place": { "forget": true } }])), "read-only", "");
    }

    /// The administrator may write everywhere, so this says nothing for him.
    #[test]
    fn a_folder_without_write_rights() {
        let folder = folder_with("no-rights", "05-connected.yaml");
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        let is_administrator = fs::write(folder.join("probe"), "").is_ok();
        let _ = fs::remove_file(folder.join("probe"));
        let before = all(&folder);
        let output = run(&folder, &["edit", ".", "add-body"]);
        if is_administrator {
            println!("skipped: this user may write everywhere");
        } else {
            assert_eq!(output.status.code(), Some(2), "{}", said(&output));
            assert_eq!(all(&folder), before);
        }
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// A disk without room, if the caller gives a folder on one: scripts/ has no right to make one.
    #[test]
    fn a_full_disk() {
        let Some(disk) = std::env::var_os("MECHMESH_SMALL_DISK") else {
            println!("skipped: MECHMESH_SMALL_DISK names no folder on a small disk");
            return;
        };
        let folder = PathBuf::from(disk).join("full");
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("project.yaml"), walk_file("05-connected.yaml")).unwrap();
        let mut size = 1 << 20;
        let mut n = 0;
        while size > 0 {
            n += 1;
            if fs::write(folder.join(format!("filler{n}")), vec![b'x'; size]).is_err() {
                fs::remove_file(folder.join(format!("filler{n}"))).unwrap();
                size /= 2;
            }
        }
        let before = all(&folder);
        let output = program(&folder, &["edit", ".", "add-body"]).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{}", said(&output));
        assert_eq!(all(&folder), before);
        fs::remove_dir_all(&folder).unwrap();
    }
}

/// The lines in an answer are those of the file that the person has, also after other operations of the same request.
#[test]
fn lines_of_the_first_file() {
    let folder = folder_with("first-lines", "05-connected.yaml");
    let two = json!([
        { "set": { "on": { "kind": "project", "path": "" }, "key": ["description"], "typed": "x" } },
        { "add-body": { "name": "mast" } },
        { "remove": { "things": [part("battery")], "with_uses": true } },
        { "remove": { "things": [part("gps")], "with_uses": true } }
    ]);
    let (code, answer) = request(&folder, ".", &ops(two));
    assert_eq!(code, Some(0), "{answer}");
    let text = walk_file("05-connected.yaml");
    let line = |start: &str| text.lines().position(|line| line.starts_with(start)).unwrap() + 1;
    let gone: Vec<(usize, &str)> = answer["ok"]["gone"].as_array().unwrap().iter().map(|one| (one["line"].as_u64().unwrap() as usize, one["text"].as_str().unwrap())).collect();
    assert_eq!(gone, [(line("  power:"), "the bus power ends at battery.regulated"), (line("  gps_computer:"), "the cable gps_computer ends at gps.uart")]);
}
