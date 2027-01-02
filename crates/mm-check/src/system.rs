//! A checked project for a program that runs it: the flat system, and what the project itself wrote.
//!
//! Nothing here decides or reports anything new. The answer owns its data, so the checker is free again afterwards.
//!
//! How one part, one port and one link of it look in a run stands in `in_run.rs`, and the scenario in `prepared.rs`.

use crate::checker::Checker;
use crate::files::is_in_part_folder;
use crate::library::Library;
use crate::model::{Libraries, Link, Model, Part};
use crate::place::At;
use crate::protocols::Protocols;
use crate::report::Report;
use crate::values::merge;
use crate::work::Budget;
use mm_types::{Map, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A project that was read and checked.
pub struct Checked {
    /// The project file as findings name it.
    pub file: String,
    /// The folder of the project file.
    pub folder: PathBuf,
    pub report: Report,
    /// Nothing if the report holds an error.
    pub system: Option<Flat>,
}

/// A project without errors, with every assembly and every count written out. Without a variant.
pub struct Flat {
    /// The project file as it is written.
    pub project: Value,
    /// In the order of the file.
    pub parts: Vec<Placed<Part>>,
    /// In the order of the file.
    pub links: Vec<Placed<Link>>,
    protocols: Protocols,
    libraries: Libraries,
}

/// A part or a link, with what the model does not keep of it.
pub struct Placed<T> {
    /// The full name, `robot3/gps`.
    pub name: String,
    /// The name of its library and of its definition, `core/line-sensor`. It does not depend on the short name that a file gives the
    /// library. For a part with only ports: `unknown`.
    pub type_: String,
    /// What the file says about it, also for one copy of several. `$(...)` is not filled in here: the final values are in `is`.
    pub written: Value,
    /// The library that holds its definition. Nothing for a part with only ports.
    pub library: Option<Arc<Library>>,
    pub is: T,
}

impl Flat {
    /// The facts about a protocol, from the vocabulary or from a library of the project.
    pub fn protocol(&self, name: &str) -> Option<&Value> {
        self.protocols.get(name)
    }

    /// The model once more, for questions about paths, events and bodies. It was without an error when `self` was made from it, so nothing is
    /// reported here. `file`: as findings name it.
    pub(crate) fn model<'c>(&self, checker: &'c Checker, file: &str) -> Model<'c> {
        checker.work.restart(Budget::Project);
        checker.work.begin(|| "the system for the run".to_string());
        let mut model = Model::new(checker, At::file(file), self.libraries.clone(), self.protocols.clone());
        model.time = self.project.map("time").clone();
        model.world = self.project.get("world").cloned().unwrap_or_else(Value::new_map);
        model.add(&self.project, "", &self.libraries, &Map::new(), &mut Report::new());
        model
    }
}

/// The entry `name` in `table`, as [`Library::code`] finds it, with the library that wrote it. A launch line counts from the folder of that one.
pub fn declared<'l>(library: &'l Arc<Library>, table: &str, name: &str) -> Option<(&'l Arc<Library>, &'l Value)> {
    let mut seen: HashSet<*const Library> = HashSet::new();
    let mut todo = vec![library];
    while let Some(library) = todo.pop() {
        if !seen.insert(Arc::as_ptr(library)) {
            continue;
        }
        if let Some(found) = library.manifest.map(table).get(name) {
            return Some((library, found));
        }
        todo.extend(library.others.values());
    }
    None
}

impl Checker {
    /// Check the project in `path`, a project file or a folder with a `project.yaml`, and hand over its flat system.
    ///
    /// The error is a plain sentence: there is no such file, or it holds something else than a project. What is wrong inside the
    /// project stands in the report.
    pub fn system(&mut self, path: &Path) -> Result<Checked, String> {
        let is_folder = path.is_dir();
        let path = if is_folder { path.join("project.yaml") } else { path.to_path_buf() };
        let file = self.show(&path);
        if !path.is_file() {
            return Err(if is_folder { format!("this folder has no project.yaml: {}", file.trim_end_matches("project.yaml")) } else { format!("there is no such file: {file}") });
        }
        let mut report = Report::new();
        let mut system = None;
        let data = self.read(&path, &mut report).map(|(data, _)| data);
        if let Some(project) = data.filter(|data| is_in_part_folder(&path) || self.has_kind_of_its_name(&path, data, &mut report)) {
            if project.text("kind") != "project" {
                return Err(format!("{file} is a file of kind {}, not a project", project.text("kind")));
            }
            if let Some((model, _)) = self.check_project(&path, &project, false, &mut report) {
                if !report.has_errors() {
                    system = Some(flat(&model, project));
                }
            }
        }
        let folder = path.parent().unwrap_or(&path).to_path_buf();
        Ok(Checked { file, folder, report, system })
    }

    /// The name of a library that is the same in every project: `core`, or the name that it gives itself.
    pub fn library_name(&self, library: &Library) -> String {
        if library.folder == self.places.core { "core".to_string() } else { library.manifest.text("name").to_string() }
    }
}

fn flat(model: &Model, project: Value) -> Flat {
    let mut out = Flat { project: Value::new_map(), parts: Vec::new(), links: Vec::new(), protocols: model.protocols.clone(), libraries: model.libraries.clone() };
    collect(model, &project, "", &model.libraries, &mut out);
    out.project = project;
    out
}

/// Goes through a project or an assembly as [`Model::add`] does. The model has no errors, so each name leads to one thing.
fn collect(model: &Model, definition: &Value, prefix: &str, libraries: &Libraries, out: &mut Flat) {
    let find = |reference: &str| {
        let (alias, id) = reference.split_once('/')?;
        let library = libraries.get(alias)?;
        Some((library, format!("{}/{id}", model.checker.library_name(library)), library.defs.get(id)?))
    };
    for (name, c) in definition.map("components") {
        let copies = c.get("count").and_then(Value::as_int).map_or_else(|| vec![name.clone()], |n| (1..=n).map(|i| format!("{name}{i}")).collect());
        let found = find(c.text("type"));
        for copy in copies {
            let path = format!("{prefix}{copy}");
            if let Some(part) = model.parts.get(&path) {
                let own = c.map("copies").get(&copy).and_then(Value::as_map);
                let written = own.map_or_else(|| c.clone(), |own| c.as_map().map_or_else(Value::new_map, |c| Value::Map(merge(c, own))));
                let (library, type_) = found.as_ref().map_or_else(|| (None, "unknown".to_string()), |(library, type_, _)| (Some(Arc::clone(library)), type_.clone()));
                out.parts.push(Placed { name: path, type_, written, library, is: part.clone() });
            } else if let Some((library, _, inside)) = found.as_ref().filter(|_| model.assemblies.contains_key(&path)) {
                let mut own = library.others.clone();
                own.insert("this".to_string(), Arc::clone(library));
                collect(model, inside, &format!("{path}/"), &own, out);
            }
        }
    }
    for (name, written) in definition.map("links") {
        let path = format!("{prefix}{name}");
        if let Some(link) = model.links.get(&path) {
            let (library, type_) = find(written.text(link.shape)).map_or_else(|| (None, String::new()), |(library, type_, _)| (Some(Arc::clone(library)), type_));
            out.links.push(Placed { name: path, type_, written: written.clone(), library, is: link.clone() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checker::Places;

    fn checker() -> Checker {
        let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        Checker::new(Places { core: root.join("library"), root, sources: None })
    }

    #[test]
    fn a_project_is_handed_over() {
        let mut checker = checker();
        let project = checker.places.root.join("examples/first-run-python");
        let checked = checker.system(&project).unwrap();
        assert_eq!(checked.folder, project);
        let flat = checked.system.unwrap();
        let parts: Vec<_> = flat.parts.iter().map(|p| (p.name.as_str(), p.type_.as_str())).collect();
        assert_eq!(parts, [("sensor", "core/line-sensor"), ("reader", "example/python-parts/python-reader")]);
        assert_eq!((flat.links[0].name.as_str(), flat.links[0].type_.as_str(), flat.links[0].is.ends.len()), ("cable", "core/serial-cable", 2));

        let (reader, sensor) = (flat.parts[1].library.as_ref().unwrap(), flat.parts[0].library.as_ref().unwrap());
        let (home, how) = declared(reader, "behaviours", "read-lines").unwrap();
        assert!(home.folder.ends_with("my-parts") && how.text("launch").starts_with("python3 "), "{how:?}");
        assert!(declared(sensor, "behaviours", "serial-stream").unwrap().1.flag("builtin"));
        assert!(declared(sensor, "behaviours", "nothing").is_none());
    }

    /// Every example that has no error, among them one with assemblies and copies: nothing is lost on the way.
    #[test]
    fn every_part_and_link_of_the_examples_is_handed_over() {
        let mut checker = checker();
        let mut inside = 0;
        for entry in std::fs::read_dir(checker.places.root.join("examples")).unwrap() {
            let folder = entry.unwrap().path();
            if !folder.join("project.yaml").is_file() {
                continue;
            }
            let project = checker.read(&folder.join("project.yaml"), &mut Report::new()).unwrap().0;
            let mut report = Report::new();
            let (parts, links) = {
                let (model, _) = checker.check_project(&folder.join("project.yaml"), &project, false, &mut report).unwrap();
                (model.parts.keys().cloned().collect::<Vec<_>>(), model.links.keys().cloned().collect::<Vec<_>>())
            };
            let checked = checker.system(&folder).unwrap();
            assert_eq!(checked.system.is_none(), report.has_errors(), "{}", folder.display());
            let Some(flat) = checked.system else { continue };
            let names = (flat.parts.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), flat.links.iter().map(|l| l.name.clone()).collect::<Vec<_>>());
            assert_eq!(names, (parts, links), "{}", folder.display());
            inside += flat.parts.iter().filter(|p| p.name.contains('/')).count();
        }
        assert!(inside > 0, "no example has an assembly");
    }

    #[test]
    fn what_is_no_project_is_refused_in_words() {
        let mut checker = checker();
        let root = checker.places.root.clone();
        let mut why = |path: &str| checker.system(&root.join(path)).err().unwrap();
        assert!(why("examples").contains("no project.yaml"));
        assert!(why("examples/nothing.yaml").contains("no such file"));
        assert!(why("library/library.yaml").contains("not a project"));
    }
}
