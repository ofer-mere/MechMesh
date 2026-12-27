//! `mechmesh view`: the answer for a program that draws a project.

use serde_json::Value as Json;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// `mechmesh view <target>` in the folder of the repository, as a person runs it.
fn view(target: &str) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_mechmesh"));
    command.current_dir(repository()).env_remove("MECHMESH_CORE").env_remove("MECHMESH_SOURCES");
    command.args(["view", target]).output().unwrap()
}

/// Numbers with the same size are the same data: the fixtures went through a program that writes 120.0 as 120.
fn plain(value: &mut Json) {
    match value {
        Json::Number(n) => *value = Json::from(n.as_f64().unwrap().to_string()),
        Json::Array(list) => list.iter_mut().for_each(plain),
        Json::Object(map) => map.values_mut().for_each(plain),
        _ => {}
    }
}

/// Every place where the two differ, as text.
fn differences(path: &str, is: &Json, wanted: &Json, out: &mut Vec<String>) {
    match (is, wanted) {
        (Json::Object(a), Json::Object(b)) => {
            for key in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
                match (a.get(key), b.get(key)) {
                    (Some(x), Some(y)) => differences(&format!("{path}.{key}"), x, y, out),
                    (x, _) => out.push(format!("{path}.{key}: {}", if x.is_some() { "is too much" } else { "is missing" })),
                }
            }
        }
        (Json::Array(a), Json::Array(b)) => {
            if a.len() != b.len() {
                out.push(format!("{path}: {} entries, not {}", a.len(), b.len()));
            }
            for (n, (x, y)) in a.iter().zip(b).enumerate() {
                differences(&format!("{path}[{n}]"), x, y, out);
            }
        }
        _ if is == wanted => {}
        _ => out.push(format!("{path}: {is}, not {wanted}")),
    }
}

/// The fixtures of the app were made from the reference. Both programs must see the same system.
#[test]
fn every_fixture_of_the_app() {
    let fixtures = repository().join("app/fixtures");
    let mut names: Vec<String> = std::fs::read_dir(&fixtures).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    assert!(names.len() >= 16, "{names:?}");
    let mut wrong = Vec::new();
    for name in names {
        let read = |file: &str| -> Json { serde_json::from_slice(&std::fs::read(fixtures.join(&name).join(file)).unwrap()).unwrap() };
        let mut wanted = serde_json::json!({ "view": read("view.json"), "findings": read("findings.json") });
        let target = wanted["view"]["project"]["file"].as_str().unwrap().to_string();
        let output = view(&target);
        assert_eq!(output.status.code(), Some(0), "{name}: {}", String::from_utf8_lossy(&output.stderr));
        assert!(output.stderr.is_empty());
        assert_eq!(output.stdout.iter().filter(|b| **b == b'\n').count(), 1, "{name}: one line, with one line break at its end");
        let mut is: Json = serde_json::from_slice(&output.stdout).unwrap();
        // Two more answers stand beside them, and tests/library.rs looks at the values.
        let [values, files] = ["values", "files"].map(|name| is.as_object_mut().unwrap().remove(name).unwrap());
        assert_eq!((&values["form"], &files["form"]), (&Json::from("values-1"), &Json::from("files-1")), "{name}");
        plain(&mut is);
        plain(&mut wanted);
        differences(&name, &is, &wanted, &mut wrong);
    }
    assert!(wrong.is_empty(), "{} differences:\n{}", wrong.len(), wrong.join("\n"));
}

/// A folder for one test. It is removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("mechmesh-view-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Folder(path)
    }

    fn file(&self, name: &str, text: &str) -> String {
        let path = self.0.join(name);
        std::fs::write(&path, text).unwrap();
        path.to_str().unwrap().to_string()
    }

    fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const PROJECT: &str = "format: 1\nkind: project\nname: p\nlibraries: { lib: core }\nworld: { start: \"2026-06-01T10:00:00Z\", seed: 1 }\n";

/// The answer for a project that has a view.
fn answer(target: &str) -> Json {
    let output = view(target);
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
    serde_json::from_slice(&output.stdout).unwrap()
}

/// The first finding with this rule.
fn finding<'a>(answer: &'a Json, rule: &str) -> &'a Json {
    let findings = answer["findings"]["findings"].as_array().unwrap();
    findings.iter().find(|f| f["rule"] == rule).unwrap_or_else(|| panic!("no {rule} in {findings:?}"))
}

#[test]
fn without_a_project_there_is_no_answer() {
    let folder = Folder::new("nothing");
    let other = folder.file("part.yaml", &std::fs::read_to_string(repository().join("library/library.yaml")).unwrap());
    let missing = folder.0.join("missing.yaml").to_str().unwrap().to_string();
    for (target, why) in [(folder.path(), "has no project.yaml"), (&missing, "there is no such file"), (&other, "not a project")] {
        let output = view(target);
        let text = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(2), "{target}: {text}");
        assert!(output.stdout.is_empty());
        assert!(text.starts_with("mechmesh: ") && text.contains(why) && text.lines().count() == 1, "{text}");
    }
}

#[test]
fn a_project_that_cannot_be_read_has_an_answer() {
    let folder = Folder::new("unreadable");
    let file = folder.file("project.yaml", "format: 1\nkind: project\nname: [\n");
    // The folder and the file are the same target.
    let is = answer(folder.path());
    assert_eq!(is, answer(&file));
    assert_eq!(is["view"]["readable"], false);
    assert_eq!(is["view"]["project"]["file"], file.as_str());
    let why = finding(&is, "yaml");
    assert_eq!((&why["file"], &why["on"]["kind"], &is["findings"]["counts"]["error"]), (&Json::from(file), &Json::from("project"), &Json::from(1)));
    assert!(why["line"].is_u64());
}

#[test]
fn a_system_that_is_too_large_has_an_answer() {
    let folder = Folder::new("large");
    let parts =
        |groups: usize, label: &str| -> String { (0..groups).map(|n| format!("  a{n}x: {{ type: unknown, has_ports: {{}}, label: \"{label}\", count: 1000 }}\n")).collect() };
    folder.file("project.yaml", &format!("{PROJECT}components:\n{}", parts(101, "x")));
    let is = answer(folder.path());
    assert_eq!(is["view"]["readable"], false);
    assert_eq!(finding(&is, "too-large")["level"], "error");
    // The checker takes this one, but one long text at every part makes the drawing too large.
    let text = "long ".repeat(400);
    folder.file("project.yaml", &format!("{PROJECT}components:\n{}", parts(40, &text)));
    let is = answer(folder.path());
    assert_eq!(is["view"]["readable"], false);
    assert!(finding(&is, "too-large")["text"].as_str().unwrap().contains("the drawing of this system"));
}

/// Things of different kinds may have one name. Only the place where the finding is made knows which one is meant.
#[test]
fn a_finding_names_the_right_thing() {
    let folder = Folder::new("names");
    let text = "components:\n  lost: { type: lib/none }\n  same: { type: unknown, has_ports: { a: { type: uart }, b: { type: uart } } }\n  cam: { type: unknown, has_ports: { a: { type: uart } }, count: 2, copies: { cam7: { ports: { a: { baud: 9600 } } } } }\n\
        bodies: { same: { motion: { by: nobody } } }\nlinks: { l: { cable: lib/none, ports: [same.a, same.nothing] }, k: { cable: lib/serial-cable, ports: [same.a, same.b] } }\n\
        scenarios: { same: { duration: 3V, events: [] } }\nvariants: { v: { same.a.baud: fast, lost.x: 1, nobody.x: 1, k.x: 1 } }\n";
    folder.file("project.yaml", &format!("{PROJECT}{text}"));
    let is = answer(folder.path());
    let cases = [
        ("motion-source", "same", "body", "same"),
        ("unknown-copy", "cam", "part", "cam1"),
        ("unknown-type", "l", "link", "l"),
        ("bad-value", "scenarios.same", "project", ""),
        ("bad-path", "same.a.baud", "port", "same.a"),
        ("bad-path", "k.x", "link", "k"),
        ("bad-path", "nobody.x", "project", ""),
    ];
    for (rule, place, kind, path) in cases {
        let found = is["findings"]["findings"].as_array().unwrap().iter().find(|f| f["rule"] == rule && f["place"] == place);
        assert_eq!(found.map(|f| &f["on"]), Some(&serde_json::json!({ "kind": kind, "path": path })), "{rule} {place}: {}", is["findings"]);
    }
    // The type of this part was not found. What only points at the part is no second mistake.
    assert!(!is["findings"].to_string().contains("lost.x"));
}

/// The text of a finding goes to the program as it is. JSON itself keeps it on one line.
#[test]
fn strange_text_stays_as_it_is() {
    let folder = Folder::new("text");
    folder.file("project.yaml", &format!("{PROJECT}description: \"a\\n\\e[8m\\\" b\"\ncomponents: {{ a: {{ type: unknown, has_ports: {{}}, label: \"\\e[8m\" }} }}\n"));
    let output = view(folder.path());
    assert!(!output.stdout.contains(&0x1b));
    let is: Json = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(is["view"]["project"]["description"], "a\n\u{1b}[8m\" b");
    assert_eq!(is["view"]["parts"][0]["label"], "\u{1b}[8m");
}

/// `set` changes a part and a link inside an assembly. A change that is refused leaves the value and its author as they were.
#[test]
fn who_says_a_value() {
    let folder = Folder::new("set");
    let set = "{ gps.accuracy: 4m, computer.uart0.level: 5V, gps_cable.length: 2m, gps_cable.loss: 5%, gps_cable.from.gps.uart.loss: 1%, computer.uart0.baud: fast }";
    let robot = format!("{{ type: lib/field-robot, motion: fixed, settings: {{ number: 1, code: ./agent }}, set: {set} }}");
    folder.file("project.yaml", &format!("{PROJECT}components: {{ r: {robot} }}\n"));
    let is = answer(folder.path());
    let thing = |list: &str, path: &str| is["view"][list].as_array().unwrap().iter().find(|t| t["path"] == path).unwrap().clone();
    let value = |of: &Json, name: &str| {
        let found = of.as_array().unwrap().iter().find(|v| v["name"] == name).unwrap_or_else(|| panic!("no {name} in {of}"));
        format!("{} {}", found["text"].as_str().unwrap(), found["from"].as_str().unwrap())
    };
    assert_eq!(value(&thing("parts", "r/gps")["settings"], "accuracy"), "4m project");
    let computer = thing("parts", "r/computer");
    let uart = computer["ports"].as_array().unwrap().iter().find(|p| p["name"] == "uart0").unwrap();
    assert_eq!(value(&uart["values"], "baud"), "38400 assembly");
    let cable = thing("links", "r/gps_cable");
    assert_eq!(cable["inside"], "r");
    for (name, wanted) in [("length", "2m project"), ("loss", "5% project"), ("from.gps.uart.loss", "1% project")] {
        assert_eq!(value(&cable["settings"], name), wanted);
    }
}

/// A change can be checked before it is written: the texts in memory count, and the files on the disk stay as they are.
#[test]
fn texts_that_are_not_on_the_disk() {
    let folder = Folder::new("in-memory");
    let on_disk = format!("{PROJECT}components: {{ gps: {{ type: lib/gps-receiver }} }}\n");
    let project = folder.file("project.yaml", &on_disk);
    folder.file("project.layout.yaml", "format: 1\nkind: layout\ncomponents: { gone: { at: [1, 2] } }\n");
    let mut checker = mm_check::Checker::new(mm_check::Places { root: repository(), core: repository().join("library"), sources: None });
    let path = mm_check::resolve(Path::new(&project));
    let layout = path.with_file_name("project.layout.yaml");
    let ask = |checker: &mut mm_check::Checker| -> Json {
        let mut out = Vec::new();
        checker.view(&path).unwrap().write(&mut out).unwrap();
        serde_json::from_slice(&out).unwrap()
    };
    let has = |answer: &Json, rule: &str| answer["findings"]["findings"].as_array().unwrap().iter().any(|f| f["rule"] == rule);
    let part = |answer: &Json| answer["view"]["parts"][0]["path"].as_str().unwrap().to_string();

    let first = ask(&mut checker);
    assert_eq!((part(&first), has(&first, "stale-layout")), ("gps".to_string(), true));

    checker.read_instead(&path, Some(on_disk.replace("gps:", "gone:").into_bytes()));
    let changed = ask(&mut checker);
    assert_eq!((part(&changed), has(&changed, "stale-layout")), ("gone".to_string(), false));
    assert_ne!(changed["files"]["files"]["project.yaml"], first["files"]["files"]["project.yaml"]);
    assert_eq!(changed["files"]["files"]["project.layout.yaml"], first["files"]["files"]["project.layout.yaml"]);
    // The text in memory stays until somebody takes it away, also after an answer.
    assert_eq!(ask(&mut checker), changed);

    checker.read_instead(&layout, None);
    assert_eq!(ask(&mut checker)["files"]["files"]["project.layout.yaml"], Json::Null);

    checker.read_from_disk(&path);
    checker.read_from_disk(&layout);
    assert_eq!(ask(&mut checker), first);
    assert_eq!(std::fs::read_to_string(&project).unwrap(), on_disk);
}
