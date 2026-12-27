//! Libraries: folders with definitions, how they are read, and definitions that start from another one.

use crate::checker::{Checker, resolve};
use crate::evidence::{guesses, needs_evidence, paths_of};
use crate::folders::{NoPath, contained, inside, outside_library, yaml_files};
use crate::place::At;
use crate::protocols::Protocols;
use crate::quotes::numbers_in;
use crate::report::{Finding, Level, Report};
use crate::values::{overlay, weight};
use indexmap::IndexMap;
use mm_types::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The folders of a library that hold definitions, in the order in which they are read.
/// Only these three, so that a project can be kept inside a library.
pub(crate) const PARTS: [&str; 3] = ["assemblies", "components", "links"];
/// So many libraries may use each other in a row.
const MAX_CHAIN: usize = 16;

/// How a person says where the core library is. A run looks in fewer places, because a downloaded folder must not bring its own.
pub(crate) const WHERE_IS_THE_CORE: &str = "The core library is the folder 'library' of the MechMesh repository. Name it with --core or with MECHMESH_CORE, or start mechmesh in the folder of the MechMesh repository. A run takes it only from --core, or from a folder 'library' beside the program";

/// All definitions that one check reads can take so many bytes in memory, with every `based_on` written out.
const MAX_DEFINITIONS: usize = 1024 * 1024 * 1024;

/// The finding when they take more.
fn too_many_definitions(at: At, report: &mut Report) {
    let message = format!("up to here all definitions together need more than {} MiB of memory. The rest was not read", MAX_DEFINITIONS / 1024 / 1024);
    report.error("too-large", at, message);
}

/// One library: a folder with a `library.yaml` and definitions.
#[derive(Debug)]
pub struct Library {
    pub folder: PathBuf,
    /// The definitions by their id, ready to use: `based_on` is written out.
    /// A definition whose `based_on` is wrong is not here.
    pub defs: IndexMap<String, Arc<Value>>,
    /// The content of `library.yaml`. An empty map if the file is not there or wrong.
    pub manifest: Value,
    /// The definitions by their id, as their files say.
    pub raw: IndexMap<String, Value>,
    /// The libraries that this one uses, by the name that it gives them.
    pub others: IndexMap<String, Arc<Library>>,
    /// The protocol names that this library can use.
    pub protocols: Protocols,
    /// What is not known about it, because something could not be read. That was reported where it is wrong.
    pub(crate) gaps: Gaps,
}

/// What nobody can say about a library, because a file or a folder of it could not be read.
/// A name that is only missing because of that is no second mistake.
#[derive(Clone, Debug, Default)]
pub(crate) struct Gaps {
    /// Any definition can be missing: the folder is not there, or not all of it was read.
    pub definitions: bool,
    /// Its `library.yaml` was not read, so its libraries, code and protocols are not known.
    pub manifest: bool,
    /// The definitions with a mistake of their own, by the names of their files.
    pub broken: HashSet<String>,
}

/// What the checker knows about a library folder.
pub(crate) enum Loading {
    /// It is being read now. A library that needs it uses itself in a circle.
    Started,
    /// It was read, with these findings.
    Done(Arc<Library>, Report),
}

impl Library {
    /// A library without any content, for a folder that cannot be used.
    pub fn empty(folder: &Path) -> Library {
        Library {
            folder: folder.to_path_buf(),
            defs: IndexMap::new(),
            manifest: Value::new_map(),
            raw: IndexMap::new(),
            others: IndexMap::new(),
            protocols: Protocols::default(),
            gaps: Gaps::default(),
        }
    }

    /// A library that could not be read. The report says so, and nothing is said about what should be in it.
    pub(crate) fn unread(folder: &Path) -> Library {
        let gaps = Gaps { definitions: true, manifest: true, broken: HashSet::new() };
        Library { protocols: Protocols::unread(), gaps, ..Library::empty(folder) }
    }

    /// Is the definition `id` only missing because it could not be read?
    pub(crate) fn has_lost(&self, id: &str) -> bool {
        self.gaps.definitions || self.gaps.broken.contains(id)
    }

    /// The behaviour, adapter or importer (`table`) called `name` that a definition in this library may use.
    /// An entry of this library replaces those of the libraries that it uses. Among those, the last one counts.
    pub fn code(&self, table: &str, name: &str) -> Option<&Value> {
        self.search_code(table, name).ok().flatten()
    }

    /// How to say that no library has this code: an error, or `not-checked` if a library that this one uses could not be read.
    /// Nothing if there is such code, or if the `library.yaml` of this library itself could not be read.
    pub(crate) fn lacks_code(&self, table: &str, name: &str) -> Option<Level> {
        match self.search_code(table, name) {
            Ok(Some(_)) => None,
            Ok(None) => Some(Level::Error),
            Err(()) => (!self.gaps.manifest).then_some(Level::NotChecked),
        }
    }

    /// The error means that it was not found, and that not all libraries could be read.
    fn search_code(&self, table: &str, name: &str) -> Result<Option<&Value>, ()> {
        let mut is_sure = true;
        // Two libraries can use the same third one. Without a list of those that were seen, a chain of
        // such pairs would double the work at each step.
        let mut seen: HashSet<*const Library> = HashSet::new();
        let mut todo = vec![self];
        while let Some(library) = todo.pop() {
            if !seen.insert(library) {
                continue;
            }
            if let Some(found) = library.manifest.map(table).get(name) {
                return Ok(Some(found));
            }
            is_sure &= !library.gaps.manifest;
            todo.extend(library.others.values().map(Arc::as_ref));
        }
        if is_sure { Ok(None) } else { Err(()) }
    }
}

/// Can this checker read the library `source` under the name `alias`?
/// It reads folders and the core library. `this` always means the library itself.
pub fn is_readable_library(alias: &str, source: &str) -> bool {
    alias != "this" && (source == "core" || source.starts_with('.'))
}

/// The message for a library that is not readable.
pub(crate) fn not_readable(alias: &str, source: &str) -> String {
    if alias == "this" {
        return "the name 'this' is reserved. It always means the library itself. Take another short name".to_string();
    }
    format!("'{alias}': MechMesh cannot fetch libraries yet, so {source} cannot be used. Write a folder that starts with ./ or ../, or the word core")
}

/// The `id` of a definition is the name of its file.
pub(crate) fn check_id(d: &Value, path: &Path, shown: &At, report: &mut Report) {
    if Some(d.text("id")) != path.file_stem().and_then(|stem| stem.to_str()) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        report.error("id-is-file-name", shown, format!("id is '{}' but the file is called {name}", d.text("id")));
    }
}

/// The files that this definition itself names: product code, lists of messages, default files.
pub(crate) fn check_files(d: &Value, folder: &Path, report: &mut Report) {
    let mut named: Vec<(String, &str)> = Vec::new();
    named.extend(d.map("ways").iter().filter_map(|(n, w)| Some((format!("ways.{n}.code"), w.str("code")?))));
    named.extend(d.map("messages").iter().filter_map(|(n, m)| Some((format!("messages.{n}.file"), m.str("file")?))));
    named.extend(d.map("settings").iter().filter(|(_, s)| s.str("type") == Some("file")).filter_map(|(n, s)| Some((format!("settings.{n}"), s.str("default")?))));
    for (path, name) in named {
        if let Err(e) = inside(folder, name) {
            report.error("library-file", d.text("id"), format!("{path}: {e}"));
        }
    }
}

impl Checker {
    /// The library in `folder`. It is read once. Its errors and warnings go into every report that asks for it;
    /// the rest is about sources and not about the system, and stays in [`Checker::library_report`].
    ///
    /// `folder` must come from [`Checker::library_folder`] or [`resolve`], so that one folder has one name.
    pub fn library(&mut self, folder: &Path, report: &mut Report) -> Arc<Library> {
        if !self.libraries.contains_key(folder) {
            let open = self.libraries.values().filter(|l| matches!(l, Loading::Started)).count();
            if open >= MAX_CHAIN {
                report.error("too-large", self.show(folder), format!("more than {MAX_CHAIN} libraries that use each other in a row"));
                return Arc::new(Library::unread(folder));
            }
            self.libraries.insert(folder.to_path_buf(), Loading::Started);
            let mut own = Report::new();
            let library = Arc::new(self.read_library(folder, &mut own));
            self.libraries.insert(folder.to_path_buf(), Loading::Done(library, own));
        }
        match &self.libraries[folder] {
            Loading::Started => {
                report.error("library", self.show(folder), "two libraries use each other in a circle");
                Arc::new(Library::unread(folder))
            }
            Loading::Done(library, own) => {
                // A unit that nobody can read is a gap of this program, so whoever uses the value must hear of it.
                let concerns_all = |i: &&Finding| matches!(i.level, Level::Error | Level::Warning) || i.level == Level::NotChecked && i.rule == "quote";
                for item in own.items().iter().filter(concerns_all) {
                    report.push(item.clone());
                }
                Arc::clone(library)
            }
        }
    }

    /// All findings about a library that was read with [`Checker::library`].
    pub fn library_report(&self, folder: &Path) -> Option<&Report> {
        match self.libraries.get(folder) {
            Some(Loading::Done(_, own)) => Some(own),
            _ => None,
        }
    }

    /// The folder that a `libraries` entry means. `beside` is the folder of the file that holds the entry.
    pub fn library_folder(&self, source: &str, beside: &Path) -> PathBuf {
        if source == "core" { self.places.core.clone() } else { resolve(&beside.join(source)) }
    }

    /// The message for a folder without a `library.yaml`: where the library was looked for.
    fn not_found(&self, folder: &Path) -> String {
        let why = if folder.is_dir() { "has no library.yaml" } else { "does not exist" };
        let message = format!("the folder {} {why}", self.show_folder(folder));
        if folder != self.places.core {
            return message;
        }
        format!("{message}. {WHERE_IS_THE_CORE}")
    }

    /// Read a library folder: `library.yaml`, the libraries that it uses, and all definitions.
    fn read_library(&mut self, folder: &Path, report: &mut Report) -> Library {
        let mut library = Library::empty(folder);
        let file = folder.join("library.yaml");
        let shown = At::file(&self.show(&file));
        match contained(folder, "library.yaml") {
            Ok(_) => {
                if let Some((manifest, _)) = self.read(&file, report).filter(|(data, _)| self.has_kind_of_its_name(&file, data, report)) {
                    library.manifest = manifest;
                } else {
                    library.gaps.manifest = true;
                }
            }
            Err(NoPath::Missing) => {
                // This is no library, so nobody can say what should be in it.
                report.error("library", self.show(folder), self.not_found(folder));
                library.gaps = Library::unread(folder).gaps;
            }
            Err(why) => {
                match why {
                    NoPath::Unreadable(why) => report.error("library", &shown, format!("the file cannot be read: {why}")),
                    _ => report.error("library-file", &shown, outside_library("library.yaml")),
                }
                library.gaps.manifest = true;
            }
        }
        if folder != self.places.core {
            for table in ["behaviours", "adapters", "importers"] {
                for (name, how) in library.manifest.map(table) {
                    if how.has("builtin") {
                        report.error("library", &shown, format!("{table}.{name}: only the core library can name code that the engine contains"));
                    }
                }
            }
        }
        for (alias, source) in library.manifest.map("libraries") {
            let source = source.as_str().unwrap_or("");
            if is_readable_library(alias, source) {
                let other = self.library_folder(source, folder);
                library.others.insert(alias.clone(), self.library(&other, report));
            } else {
                report.error("library", &shown, not_readable(alias, source));
                if alias != "this" {
                    library.others.insert(alias.clone(), Arc::new(Library::unread(Path::new(source))));
                }
            }
        }
        // Many libraries can each add one name to the names of a large one, so this counts like the definitions.
        let mut memory = self.memory + Protocols::weight_with(&library.manifest, library.others.values());
        if memory > MAX_DEFINITIONS {
            too_many_definitions(shown, report);
            self.memory = memory;
            library.protocols = Protocols::unread();
            library.gaps.definitions = true;
            return library;
        }
        let (protocols, clashes) = self.protocols.with(Some((&library.manifest, &self.show_folder(folder))), library.others.values());
        library.protocols = if library.gaps.manifest { protocols.with_gaps() } else { protocols };
        for clash in clashes {
            report.error("name-clash", &shown, clash);
        }
        self.read_definitions(&mut library, &mut memory, report);
        self.check_definitions(&mut library, &mut memory, report);
        // Every library that was not looked at to its end says so, because another project can use it alone.
        if let Some(message) = self.work.too_much("this library, with the libraries that were read before it,") {
            report.error("too-large", &shown, message);
        }
        self.memory = memory;
        library
    }

    /// Fill `library.raw` with the definitions as their files say. `memory` counts the bytes that all definitions take.
    fn read_definitions(&self, library: &mut Library, memory: &mut usize, report: &mut Report) {
        let mut names = Vec::new();
        for part in PARTS {
            match yaml_files(&library.folder, part) {
                Ok(files) => names.extend(files),
                Err(why) => {
                    report.error("library-file", self.show(&library.folder.join(part)), why);
                    library.gaps.definitions = true;
                }
            }
        }
        for name in names {
            let path = library.folder.join(&name);
            let shown = At::file(&self.show(&path));
            let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            if contained(&library.folder, &name) == Err(NoPath::Outside) {
                report.error("library-file", shown, outside_library(&name.to_string_lossy()));
                library.gaps.broken.insert(stem);
                continue;
            }
            let Some((d, _)) = self.read(&path, report) else {
                library.gaps.broken.insert(stem);
                continue;
            };
            if !matches!(d.text("kind"), "component" | "link" | "assembly") {
                report.error("schema", shown.line(1), "'kind' must be component, link or assembly in this folder of a library");
                library.gaps.broken.insert(stem);
                continue;
            }
            *memory += weight(&d);
            if *memory > MAX_DEFINITIONS {
                too_many_definitions(shown, report);
                library.gaps.definitions = true;
                return;
            }
            let id = d.text("id").to_string();
            check_id(&d, &path, &shown, report);
            if library.raw.contains_key(&id) {
                // The first one counts. A second one in its place would make the parts that use it mean something else.
                report.error("duplicate-id", &shown, format!("'{id}' is defined twice"));
                continue;
            }
            if id != stem {
                // Who writes the name of the file means this definition.
                library.gaps.broken.insert(stem);
            }
            library.raw.insert(id, d);
        }
    }

    /// Check all definitions of a library, and fill `library.defs`.
    fn check_definitions(&self, library: &mut Library, memory: &mut usize, report: &mut Report) {
        let bases: Vec<HashMap<String, String>> = library.raw.values().map(|d| self.base_types(d, library)).collect();
        let Library { folder, raw, protocols, .. } = library;
        for (d, base) in raw.values_mut().zip(&bases) {
            // This also writes down which values have weak evidence. A definition that is based on this one needs to know it.
            self.check_evidence(d, base, report, folder, protocols);
            check_files(d, folder, report);
        }
        let mut defs = IndexMap::new();
        for (id, d) in &library.raw {
            // Many small definitions can start from one large one, so the sum is not the size on the disk.
            *memory += weight(d) + self.base_of(d, library).map_or(0, weight);
            if *memory > MAX_DEFINITIONS {
                too_many_definitions(self.show(&library.folder).into(), report);
                library.gaps.definitions = true;
                break;
            }
            let whole = if d.has("based_on") { self.extend(d, library, report) } else { Some(d.clone()) };
            if let Some(whole) = whole {
                defs.insert(id.clone(), Arc::new(whole));
            }
        }
        library.gaps.broken.extend(library.raw.keys().filter(|id| !defs.contains_key(*id)).cloned());
        library.defs = defs;
        for d in library.defs.values() {
            if self.work.is_over() {
                return;
            }
            self.check_definition(d, report, library);
            self.marks(d, report, &library.protocols);
        }
        let mut usual: IndexMap<&str, &str> = IndexMap::new();
        for d in library.defs.values() {
            let id = d.text("id");
            for medium in d.strings("usual_for") {
                if let Some(first) = usual.insert(medium, id) {
                    report.error("usual-link", id, format!("'{first}' already says that it is the usual link for {medium}. Only one can be"));
                }
            }
        }
    }

    /// The types of the settings that `d` changes without saying their type, because its base says it.
    pub(crate) fn base_types(&self, d: &Value, library: &Library) -> HashMap<String, String> {
        let Some(base) = self.base_of(d, library) else { return HashMap::new() };
        let names = d.map("settings").keys().chain(d.map("versions").values().flat_map(|changes| changes.map("settings").keys()));
        names.filter_map(|name| Some((name.clone(), base.map("settings").get(name)?.str("type")?.to_string()))).collect()
    }

    /// The definition that `d` starts from, if it is there.
    fn base_of<'l>(&self, d: &Value, library: &'l Library) -> Option<&'l Value> {
        let (alias, id) = d.text("based_on").split_once('/')?;
        let source = if alias == "this" { library } else { library.others.get(alias)? };
        source.raw.get(id)
    }

    /// Write out a definition that starts from another one. Nothing if that does not work; the report then says why.
    ///
    /// The result says in `x-invented` and `x-weak` which values come from guesses or weak evidence of the base,
    /// and in `x-supported` which words about its ways have their evidence there.
    pub fn extend(&self, d: &Value, library: &Library, report: &mut Report) -> Option<Value> {
        let (id, based_on) = (d.text("id"), d.text("based_on"));
        let (alias, base_id) = based_on.split_once('/').unwrap_or((based_on, ""));
        let source = if alias == "this" { Some(library) } else { library.others.get(alias).map(Arc::as_ref) };
        let base = source.and_then(|s| s.raw.get(base_id));
        let usable = match (source, base) {
            (None, _) => Err(format!("library.yaml does not name a library '{alias}'")),
            (_, None) => Err(format!("there is no '{base_id}' in it")),
            (_, Some(base)) if base.has("based_on") => Err("that part uses based_on itself, and one step is the limit".to_string()),
            (_, Some(base)) => Ok(base),
        };
        let is_lost = match source {
            Some(source) => base.is_none() && source.has_lost(base_id),
            None => library.gaps.manifest,
        };
        let base = match usable {
            Ok(base) => base,
            // The mistake is there, and not in this file.
            Err(_) if is_lost => return None,
            Err(why) => {
                report.error("based-on", id, format!("{based_on}: {why}"));
                return None;
            }
        };
        let without =
            |of: &Value, keys: &[&str]| -> Map { of.as_map().into_iter().flatten().filter(|(k, _)| !keys.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect() };
        let mut out = Value::Map(overlay(&without(base, &["base_only", "evidence", "sources"]), &without(d, &["based_on"])));
        if !self.check_schema(&out, d.text("kind"), report, &At::from(format!("{id} with {based_on}")), None) {
            return None;
        }
        let (invented, weak) = if base.flag("placeholder_values") {
            let ports = inherited_port_facts(base, d, &out);
            if !d.flag("placeholder_values") && !ports.is_empty() {
                report.error(
                    "inherited-placeholder",
                    id,
                    format!(
                        "{}: invented in {based_on}, but this file says that it has no invented values. Write a value with a source, or put the word in 'unknown' of that port",
                        ports.join(", ")
                    ),
                );
            }
            (self.inherited_inventions(base, d, &out), None)
        } else {
            // A base of a real part can hold guesses too.
            let written = needs_evidence(d);
            let inherited = |paths: Vec<String>| paths.into_iter().filter(|p| !written.contains(p)).collect::<Vec<_>>();
            let of_base = base.strings("x-weak").into_iter().map(str::to_string).collect();
            let mut weak: Vec<String> = d.strings("x-weak").into_iter().map(str::to_string).collect();
            weak.extend(inherited(of_base));
            (inherited(guesses(base)), Some(weak))
        };
        // How well a way was checked comes with the evidence for it, unless this file writes the word itself.
        let entries: HashSet<&str> = base.list("evidence").iter().flat_map(paths_of).collect();
        let is_taken = |way: &String| !d.map("ways").get(way).is_some_and(|w| w.has("checked"));
        let checked = base.map("ways").keys().filter(|way| is_taken(way)).map(|way| format!("ways.{way}.checked"));
        let supported: Vec<String> = checked.filter(|path| entries.contains(path.as_str())).collect();
        let as_list = |paths: Vec<String>| Value::List(paths.into_iter().map(Value::from).collect());
        if let Some(map) = out.as_map_mut() {
            map.insert("x-invented".to_string(), as_list(invented));
            map.insert("x-supported".to_string(), as_list(supported));
            if let Some(weak) = weak {
                map.insert("x-weak".to_string(), as_list(weak));
            }
        }
        Some(out)
    }

    /// The messages and settings that `d` takes from a base with invented values.
    fn inherited_inventions(&self, base: &Value, d: &Value, out: &Value) -> Vec<String> {
        let mut paths: Vec<String> = base.map("messages").keys().filter(|n| !d.map("messages").contains_key(*n)).map(|n| format!("messages.{n}")).collect();
        for (name, setting) in base.map("settings") {
            for key in ["default", "min", "max"] {
                let has = |of: &Value| of.map("settings").get(name).is_some_and(|s| s.has(key));
                let Some(value) = setting.get(key) else { continue };
                // A lowest value of 0 is no fact about the part.
                let is_fact = key == "default" || numbers_in(&self.units, value).iter().any(|n| !n.is_zero());
                if has(out) && !has(d) && is_fact {
                    paths.push(if key == "default" { format!("settings.{name}") } else { format!("settings.{name}.{key}") });
                }
            }
        }
        paths
    }
}

/// The port facts that `d` takes from its base without writing them itself.
fn inherited_port_facts(base: &Value, d: &Value, out: &Value) -> Vec<String> {
    let mut paths = Vec::new();
    for (name, port) in base.map("ports") {
        let has = |of: &Value, key: &str| of.map("ports").get(name).is_some_and(|p| p.has(key));
        for key in port.as_map().into_iter().flat_map(Map::keys) {
            if key != "unknown" && has(out, key) && !has(d, key) {
                paths.push(format!("ports.{name}.{key}"));
            }
        }
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{checker, data, folder, lines};
    use std::fs;

    fn write(folder: &Path, name: &str, text: &str) {
        let path = folder.join(name);
        fs::create_dir_all(path.parent().expect("a folder")).expect("the folder can be made");
        fs::write(path, text).expect("the file can be written");
    }

    fn manifest(libraries: &str) -> String {
        format!("format: 1\nkind: library\nname: test/one\nversion: 0.1.0\nlicense: Apache-2.0\n{libraries}")
    }

    fn part(id: &str, rest: &str) -> String {
        format!("format: 1\nkind: component\nid: {id}\nname: A part\nsummary: For a test\n{rest}")
    }

    #[test]
    fn libraries_in_a_circle_are_found_once() {
        let top = folder("circle");
        write(&top, "a/library.yaml", &manifest("libraries: { b: ../b }\n"));
        write(&top, "b/library.yaml", &manifest("libraries: { a: ../a }\n"));
        let mut c = checker();
        let mut report = Report::new();
        c.library(&top.join("a"), &mut report);
        let circles = lines(&report).iter().filter(|l| l.contains("two libraries use each other in a circle")).count();
        assert_eq!(circles, 1, "{:?}", lines(&report));
        fs::remove_dir_all(top).expect("the folder can be removed");
    }

    #[test]
    fn a_part_starts_from_another_one() {
        let top = folder("based-on");
        write(&top, "library.yaml", &manifest(""));
        write(
            &top,
            "components/base.yaml",
            &part("base", "placeholder_values: true\nports:\n  a: { type: uart, level: 3.3V }\nsettings:\n  s: { type: whole, default: 1, min: 0, max: 9 }\n"),
        );
        write(&top, "components/child.yaml", &part("child", "placeholder_values: true\nbased_on: this/base\nports:\n  a: { unknown: [level] }\n"));
        write(&top, "components/lost.yaml", &part("lost", "placeholder_values: true\nbased_on: this/nothing\n"));
        let mut c = checker();
        let mut report = Report::new();
        let library = c.library(&top, &mut report);
        assert_eq!(lines(&report), ["error[based-on] lost: this/nothing: there is no 'nothing' in it"]);
        assert_eq!(library.defs.keys().collect::<Vec<_>>(), ["base", "child"]);
        assert_eq!(library.raw.len(), 3);
        let child = &library.defs["child"];
        assert_eq!(child.map("ports")["a"].show(), "{'type': 'uart', 'unknown': ['level']}");
        assert_eq!(child.strings("x-invented"), ["settings.s", "settings.s.max"]);
        fs::remove_dir_all(top).expect("the folder can be removed");
    }

    #[test]
    fn a_project_among_the_definitions_is_an_error() {
        let top = folder("wrong-kind");
        write(&top, "library.yaml", &manifest(""));
        write(&top, "components/other.yaml", &manifest(""));
        let mut report = Report::new();
        checker().library(&top, &mut report);
        assert_eq!(report.items().len(), 1);
        assert!(report.items()[0].message.starts_with("'kind' must be component, link or assembly"));
        fs::remove_dir_all(top).expect("the folder can be removed");
    }

    #[test]
    fn own_code_replaces_the_code_of_others() {
        let other = Library { manifest: data("behaviours: { a: { planned: true }, b: { planned: true } }"), ..Library::empty(Path::new("")) };
        let own =
            Library { manifest: data("behaviours: { b: { launch: x } }"), others: [("o".to_string(), Arc::new(other))].into_iter().collect(), ..Library::empty(Path::new("")) };
        let found = |name: &str| own.code("behaviours", name).map(Value::show);
        assert_eq!(found("a").as_deref(), Some("{'planned': True}"));
        assert_eq!(found("b").as_deref(), Some("{'launch': 'x'}"));
        assert_eq!(found("c"), None);
    }
}
