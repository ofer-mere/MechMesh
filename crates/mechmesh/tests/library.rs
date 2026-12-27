//! `mechmesh library`: everything that can be added to a project, and the values that `mechmesh view` gives beside it.

use serde_json::Value as Json;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn run(command: &str, target: &str) -> Output {
    let mut program = Command::new(env!("CARGO_BIN_EXE_mechmesh"));
    program.current_dir(repository()).env_remove("MECHMESH_CORE").env_remove("MECHMESH_SOURCES");
    program.args([command, target]).output().unwrap()
}

fn answer(command: &str, target: &str) -> Json {
    let output = run(command, target);
    assert_eq!(output.status.code(), Some(0), "{command} {target}: {}", String::from_utf8_lossy(&output.stderr));
    serde_json::from_slice(&output.stdout).unwrap()
}

fn list(value: &Json) -> &Vec<Json> {
    value.as_array().unwrap_or_else(|| panic!("no list: {value}"))
}

/// The project files of the prepared examples of the app, and the example with a library of its own.
fn projects() -> Vec<String> {
    let mut out = vec!["examples/outside-library".to_string()];
    for entry in std::fs::read_dir(repository().join("app/fixtures")).unwrap() {
        let view: Json = serde_json::from_slice(&std::fs::read(entry.unwrap().path().join("view.json")).unwrap()).unwrap();
        out.push(view["project"]["file"].as_str().unwrap().to_string());
    }
    out.sort();
    assert!(out.len() >= 17, "{out:?}");
    out
}

/// Every value that a panel shows has a field that says what can be typed, and every type has its entry.
#[test]
fn every_value_has_a_field() {
    let mut count = 0;
    let mut wrong = BTreeSet::new();
    for project in projects() {
        let view = answer("view", &project);
        if view["values"]["complete"] == false {
            assert_eq!(view["view"]["parts"], serde_json::json!([]), "{project} has a drawing and no values");
            continue;
        }
        let library = answer("library", &project);
        let library = &library["ok"];
        let entries: HashMap<&str, &Json> = list(&library["parts"]).iter().chain(list(&library["links"])).map(|e| (e["type"].as_str().unwrap(), e)).collect();
        for thing in list(&view["values"]["things"]) {
            let kind = thing["on"]["kind"].as_str().unwrap();
            let mut fields: Vec<&Json> = list(&library["fields"][kind]).iter().collect();
            if let Some(type_) = thing["type"].as_str() {
                let entry = entries.get(type_).unwrap_or_else(|| panic!("{project}: no entry for {type_}"));
                if kind != "port" {
                    fields.extend(list(&entry["fields"]));
                }
            }
            let mut keys = BTreeSet::new();
            for value in list(&thing["values"]) {
                count += 1;
                let key = list(&value["key"]);
                assert!(keys.insert(value["key"].to_string()), "{project}: {} has {key:?} twice", thing["on"]);
                let is_it = |field: &&&Json| list(&field["key"]).len() == key.len() && list(&field["key"]).iter().zip(key).all(|(f, k)| f == "*" || f == k);
                if fields.iter().find(is_it).is_none() {
                    wrong.insert(format!("{project}: {} {}", thing["on"], value["key"]));
                }
            }
        }
        // The things of the view and of the values are the same.
        for (kind, name) in [("part", "parts"), ("link", "links"), ("body", "bodies")] {
            for thing in list(&view["view"][name]) {
                let is_it = |t: &&Json| t["on"]["kind"] == kind && t["on"]["path"] == thing["path"];
                assert!(list(&view["values"]["things"]).iter().find(is_it).is_some(), "{project}: no values for {kind} {}", thing["path"]);
            }
        }
    }
    assert!(wrong.is_empty(), "{} values without a field:\n{}", wrong.len(), wrong.iter().take(20).cloned().collect::<Vec<_>>().join("\n"));
    assert!(count > 5000, "only {count} values");
}

/// The entries for people: a name, a group, and every part of the core library but the bases.
#[test]
fn the_core_library_is_offered_whole() {
    let library = answer("library", "examples/ground-robot");
    let parts = list(&library["ok"]["parts"]);
    let is_part = |name: &str| !std::fs::read_to_string(repository().join("library/components").join(name)).unwrap().contains("base_only: true");
    let files = std::fs::read_dir(repository().join("library/components")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
    let mut wanted: BTreeSet<String> = files.filter(|name| is_part(name)).map(|name| format!("lib/{}", name.trim_end_matches(".yaml"))).collect();
    let assemblies = std::fs::read_dir(repository().join("library/assemblies")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
    wanted.extend(assemblies.map(|name| format!("lib/{}", name.trim_end_matches(".yaml"))));
    assert_eq!(parts.iter().map(|p| p["type"].as_str().unwrap().to_string()).collect::<BTreeSet<_>>(), wanted);
    assert!(parts.iter().all(|part| part["name"].as_str().is_some_and(|name| !name.is_empty())));
    // MechMesh simulates no motion: a part that says where a body is follows a path, and is no physics.
    let group_of = |id: &str| parts.iter().find(|p| p["type"].as_str().unwrap().ends_with(id)).map(|p| p["group"].as_str().unwrap().to_string());
    assert_eq!(group_of("/scripted-motion").as_deref(), Some("motion"));
    assert!(parts.iter().all(|part| part["group"] != "physics"));
}

/// The app draws its prepared examples without the program. The stored answer must be the one that the program gives.
#[test]
fn the_prepared_library_of_the_app() {
    let file = repository().join("app/prepared/library.json");
    let is = run("library", "examples/ground-robot").stdout;
    if std::env::var_os("MECHMESH_WRITE_SAMPLES").is_some() {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, &is).unwrap();
    }
    assert!(std::fs::read(&file).unwrap() == is, "app/prepared/library.json is old. Run this test with MECHMESH_WRITE_SAMPLES=1 to write it again");
    // One file for all prepared examples: each type that they use has its entry in it.
    let library: Json = serde_json::from_slice(&is).unwrap();
    let types: BTreeSet<&str> = ["parts", "links"].iter().flat_map(|name| list(&library["ok"][name])).map(|e| e["type"].as_str().unwrap()).collect();
    for project in projects().iter().filter(|project| !project.contains("outside-library")) {
        let view = answer("view", project);
        for thing in list(&view["values"]["things"]) {
            assert!(thing["type"].as_str().is_none_or(|type_| types.contains(type_)), "{project}: {}", thing["type"]);
        }
    }
}

#[test]
fn what_is_no_project_has_no_library() {
    let output = run("library", "examples/no-such-folder");
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("no such file"));
    let output = run("library", "library/components/battery.yaml");
    assert_eq!(output.status.code(), Some(2), "{}", String::from_utf8_lossy(&output.stdout));

    let folder = std::env::temp_dir().join(format!("mechmesh-library-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("project.yaml"), "name: a\nname: b\n").unwrap();
    let output = run("library", folder.to_str().unwrap());
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(output.status.code(), Some(1));
    let is: Json = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(is["error"]["code"], "unreadable", "{is}");
}

/// No program code knows a part, a link type, a port type or a setting by its name.
#[test]
fn no_name_of_the_library_in_the_code() {
    let mut names = BTreeSet::new();
    for folder in ["components", "links", "assemblies"] {
        for file in std::fs::read_dir(repository().join("library").join(folder)).unwrap() {
            let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
            names.extend(text.lines().find_map(|line| line.strip_prefix("id: ")).map(|id| id.split_whitespace().next().unwrap().to_string()));
        }
    }
    let library = answer("library", "examples/ground-robot");
    for port in list(&library["ok"]["parts"]).iter().flat_map(|part| list(&part["ports"])) {
        names.extend(port["type"].as_str().map(str::to_string));
        names.extend(port["class"].as_str().map(str::to_string));
    }
    for entry in ["parts", "links"].iter().flat_map(|name| list(&library["ok"][name])) {
        names.extend(list(&entry["fields"]).iter().filter(|f| f["key"][0] == "settings").map(|f| f["key"][1].as_str().unwrap().to_string()));
    }
    // Words of the format itself may be there, also when a setting has the same name.
    let of_format: String = ["schema/common", "schema/definition", "schema/project"]
        .iter()
        .map(|name| std::fs::read_to_string(repository().join("format").join(format!("{name}.schema.json"))).unwrap())
        .collect();
    let quantities = std::fs::read_to_string(repository().join("format/vocabulary/units.yaml")).unwrap();
    names.retain(|name| !of_format.contains(&format!("\"{name}\"")) && !quantities.contains(&format!("\n  {name}:")));
    assert!(names.len() > 100, "{} {names:?}", names.len());
    let mut found = Vec::new();
    for file in ["mm-check/src/offer.rs", "mm-check/src/values_out.rs", "mm-check/src/fits.rs", "mechmesh/src/library.rs", "mechmesh/src/fits.rs"] {
        let Ok(text) = std::fs::read_to_string(repository().join("crates").join(file)) else { continue };
        let code = text.split("#[cfg(test)]").next().unwrap();
        found.extend(names.iter().filter(|name| code.contains(&format!("\"{name}\""))).map(|name| format!("{file}: {name}")));
    }
    assert!(found.is_empty(), "{found:?}");
}
