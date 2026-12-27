//! A whole project: its libraries, its world, all variants, and the files beside it.

use crate::checker::Checker;
use crate::folders::{NoPath, contained};
use crate::library::{Library, is_readable_library, not_readable};
use crate::model::{Libraries, Model};
use crate::place::At;
use crate::ports::AllPortLists;
use crate::protocols::Protocols;
use crate::report::{Finding, Level, Report};
use crate::values::{holds_name, unescaped};
use crate::view::Drawing;
use crate::wording::names;
use crate::work::Budget;
use mm_types::{Map, Value};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

/// Findings about whether things fit. A user may accept these, with a reason. The others mean that
/// the file cannot be understood, so there is nothing to run. Sorted, because a message lists them.
const ACCEPTABLE: [&str; 27] = [
    "answer-delay",
    "bandwidth",
    "body-mass",
    "built-in-physics",
    "channel-overlap",
    "clock-too-fast",
    "ip-address-twice",
    "ip-networks-differ",
    "max-chunk",
    "must-differ",
    "must-match",
    "no-route",
    "not-set",
    "open-input",
    "port-not-reachable",
    "port-types-differ",
    "power-current",
    "power-voltage",
    "queue",
    "radio-range",
    "signal-level",
    "silent",
    "stop-input",
    "termination",
    "tight-chain",
    "unknown-speed",
    "world-value",
];

impl Checker {
    /// Check a project that was read from `path`, in all its variants.
    ///
    /// Returns the project without a variant, and its layout file if there is one. Nothing if it could not be written out.
    /// `draw` says that a program wants to draw it: the model then also remembers what the project wrote.
    pub(crate) fn check_project<'c>(&'c mut self, path: &Path, project: &Value, draw: bool, report: &mut Report) -> Option<(Model<'c>, Option<Value>)> {
        let shown = self.show(path);
        let at = At::file(&shown);
        let beside = path.parent().unwrap_or(path);
        let mut libraries = Libraries::new();
        self.work.restart(Budget::Libraries);
        for (alias, source) in project.map("libraries") {
            let source = source.as_str().unwrap_or("");
            if !is_readable_library(alias, source) {
                report.error("library", &at, not_readable(alias, source));
                if alias == "this" {
                    return None;
                }
                // The rest of the project can be checked without it.
                libraries.insert(alias.clone(), Arc::new(Library::unread(Path::new(source))));
                continue;
            }
            let folder = self.library_folder(source, beside);
            libraries.insert(alias.clone(), self.library(&folder, report));
        }
        self.work.restart(Budget::Project);
        let (protocols, clashes) = self.protocols.with(None, libraries.values());
        for clash in clashes {
            report.error("name-clash", at.clone().place("libraries"), clash);
        }
        self.check_world_values(&at, project, report);
        check_no_names(&at, project, report);
        let checker: &'c Checker = self;
        let base = checker.check_variants(&shown, project, &libraries, &protocols, draw, report)?;
        base.tell(report);
        base.check_path_files(beside, report);
        checker.work.begin(|| "the list 'accepted'".to_string());
        // Each entry is compared with every finding.
        if checker.work.spend(project.list("accepted").len().saturating_mul(report.items().len()).saturating_mul(4)) {
            accept(project.list("accepted"), &shown, report);
        }
        if let Some(message) = checker.work.too_much("this project") {
            report.error("too-large", &at, message);
            return None;
        }
        let layout = checker.check_helper_files(path, project, &base, report);
        Some((base, layout))
    }

    /// Write out and check the project and all its variants. Returns the project without a variant.
    pub(crate) fn check_variants(&self, at: &str, project: &Value, libraries: &Libraries, protocols: &Protocols, draw: bool, report: &mut Report) -> Option<Model<'_>> {
        let nothing = Map::new();
        let variants = project.map("variants").iter().map(|(name, changes)| (Some(name), changes.as_map().unwrap_or(&nothing)));
        let mut base = None;
        let port_lists = AllPortLists::default();
        for (variant, changes) in std::iter::once((None, &nothing)).chain(variants) {
            let file = At::file(at);
            let place = match variant {
                Some(name) => file.variant(name),
                None => file,
            };
            let mut model = Model::new(self, place, libraries.clone(), protocols.clone());
            model.port_lists = Rc::clone(&port_lists);
            model.drawing = (draw && variant.is_none()).then(Drawing::default);
            model.time = project.map("time").clone();
            model.world = project.get("world").cloned().unwrap_or_else(Value::new_map);
            model.flows = project.map("flows").clone();
            model.set_later = changes.keys().cloned().collect();
            self.work.begin(|| variant.map_or_else(String::new, |name| format!("the variant {name}")));
            model.add(project, "", libraries, &Map::new(), report);
            if model.is_too_large() {
                // The report says so. Nothing true can be said about half of a system.
                return None;
            }
            if variant.is_some() {
                // The system has a largest size of its own. But each variant writes it out again.
                self.work.look(10 * model.size());
            }
            let changes = changes.iter().map(|(path, value)| (path.clone(), unescaped(value))).collect();
            model.override_values(&changes, "", report);
            model.check(report);
            if !self.work.is_over() {
                model.check_scenarios(project, report);
            }
            if let Some(message) = self.work.too_much("this project") {
                // As above: half of the findings say nothing about the whole.
                report.error("too-large", At::file(at), message);
                return None;
            }
            base.get_or_insert(model);
            if report.is_full() {
                // Nothing more can be said, so the other variants are not looked at.
                break;
            }
        }
        base
    }

    /// The values of `world` and `time`: units and limits.
    fn check_world_values(&self, at: &At, project: &Value, report: &mut Report) {
        let nothing = Value::new_map();
        let world = project.get("world").unwrap_or(&nothing);
        let mut values: Vec<(String, &Value, &str)> = Vec::new();
        let origin = world.map("origin");
        values.extend(origin.iter().map(|(k, v)| (format!("origin.{k}"), v, if matches!(k.as_str(), "latitude" | "longitude") { "angle" } else { "length" })));
        values.extend(world.list("wind").iter().map(|v| ("wind".to_string(), v, "speed")));
        values.extend(["temperature", "pressure"].into_iter().filter_map(|k| Some((k.to_string(), world.get(k)?, k))));
        values.extend(world.list("magnetic_field").iter().map(|v| ("magnetic_field".to_string(), v, "magnetic-field")));
        for (name, obstacle) in world.map("obstacles") {
            let facts = [("at", "position"), ("size", "position"), ("radio_loss", "gain")];
            values.extend(facts.into_iter().filter_map(|(k, type_)| Some((format!("obstacles.{name}.{k}"), obstacle.get(k)?, type_))));
            values.extend(obstacle.map("facing").iter().map(|(k, v)| (format!("obstacles.{name}.facing.{k}"), v, "angle")));
        }
        for (name, value, type_) in values {
            let is_size = name.starts_with("obstacles.") && name.ends_with(".size");
            if let Err(e) = if is_size { self.check_size(value) } else { self.check_value(value, type_, None).map(|_| ()) } {
                report.error("bad-value", at.clone().place(format!("world.{name}")), e);
            }
        }
        for (key, lowest) in [("max_lag", "1ns"), ("freeze_limit", "1ns"), ("script_reaction", "1ns"), ("start_offset", "0s")] {
            let limit = Value::Map([("min".to_string(), Value::from(lowest))].into_iter().collect());
            if let Some(Err(e)) = project.map("time").get(key).map(|v| self.check_value(v, "time", Some(&limit))) {
                report.error("bad-value", at.clone().place(format!("time.{key}")), e);
            }
        }
    }

    /// The files beside a project: `project.layout.yaml`, `project.lock.yaml` and `project.local.yaml`. Returns the layout.
    fn check_helper_files(&self, path: &Path, project: &Value, base: &Model, report: &mut Report) -> Option<Value> {
        let file_name = path.file_name().unwrap_or_default().to_string_lossy();
        let name = file_name.strip_suffix(".yaml")?;
        let mut layout = None;
        for kind in ["layout", "lock", "local"] {
            let helper = path.with_file_name(format!("{name}.{kind}.yaml"));
            let Some(is_link) = self.look(&helper) else { continue };
            let shown = At::file(&self.show(&helper));
            if is_link {
                let folder = path.parent().unwrap_or(path);
                let why = match contained(folder, helper.file_name().unwrap_or_default()) {
                    Ok(_) => None,
                    Err(NoPath::Missing) => Some("it is a symbolic link that leads to no file".to_string()),
                    Err(NoPath::Outside) => Some("it is a symbolic link that leads out of the folder of the project, so it was not read".to_string()),
                    Err(NoPath::Unreadable(why)) => Some(format!("it is a symbolic link that cannot be followed: {why}")),
                };
                if let Some(why) = why {
                    report.error("no-file", shown, why);
                    continue;
                }
            }
            let Some((data, _)) = self.read(&helper, report) else { continue };
            if data.text("kind") != kind {
                report.error("schema", shown.line(1), format!("'kind' must be {kind} in a file with this name"));
                continue;
            }
            match kind {
                "layout" => {
                    let is_part = |n: &String| base.parts.contains_key(n) || base.assemblies.contains_key(n) || base.groups.contains_key(n) || base.is_lost_part(n);
                    let parts = data.map("components").keys().filter(|n| !is_part(n));
                    for name in parts.chain(data.map("links").keys().filter(|n| !base.links.contains_key(*n) && !base.is_lost_link(n))) {
                        report.warning("stale-layout", &shown, format!("'{name}' is not in the project"));
                    }
                    layout = Some(data);
                }
                "lock" => {
                    let (locked, used) = (data.map("libraries"), project.map("libraries"));
                    if locked.len() != used.len() || !locked.keys().all(|n| used.contains_key(n)) {
                        report.error("lock", &shown, "does not list the same libraries as the project");
                    }
                    for (name, facts) in locked {
                        let in_use = base.libraries.get(name).and_then(|library| library.manifest.get("version"));
                        if let (Some(old), Some(new)) = (facts.get("version"), in_use) {
                            if old.show() != new.show() {
                                report.error("lock", &shown, format!("has version {} of '{name}', but the library in use is version {}", old.show(), new.show()));
                            }
                        }
                    }
                    if locked.values().chain(data.map("images").values()).any(|entry| entry.as_str().is_some() || entry.has("hash")) {
                        report.add(Level::NotChecked, "lock", &shown, "the hashes in the lock are not compared yet");
                    }
                }
                _ => {
                    for reference in data.map("real_ports").keys() {
                        let (part, port) = crate::wiring::split_port(reference);
                        let can_be_real = base.parts.get(part).is_some_and(|p| p.def.map("ways").values().any(|w| w.map("host_ports").contains_key(port)));
                        if !can_be_real && !base.is_lost_part(part) {
                            report.error("unknown-port", &shown, format!("{reference} cannot be joined to real hardware"));
                        }
                    }
                }
            }
        }
        layout
    }

    /// Check the inside of an assembly file on its own. Settings without a default get an example value.
    pub(crate) fn check_assembly_inside(&self, at: At, d: &Value, library: &Arc<Library>, report: &mut Report) {
        let mut libraries = library.others.clone();
        libraries.insert("this".to_string(), Arc::clone(library));
        let values = d.map("settings").iter().map(|(name, s)| (name.clone(), s.get("default").cloned().unwrap_or_else(|| self.example_value(s)))).collect();
        let mut model = Model::new(self, at, libraries, library.protocols.clone());
        model.is_alone = true;
        model.add_assembly_file(d, library.folder.clone(), &values, report);
        if !model.is_too_large() {
            model.check(report);
        }
    }

    /// A value of the right type for an assembly setting without a default, only for checking.
    fn example_value(&self, setting: &Value) -> Value {
        let type_ = setting.text("type");
        let (setting, _) = self.check_limits(setting, type_);
        let lowest = |or: Value| setting.get("min").cloned().unwrap_or(or);
        if self.units.is_quantity(type_) {
            return lowest(Value::Text(format!("1{}", self.units.first_unit(type_))));
        }
        match type_ {
            "whole" => lowest(Value::Int(1)),
            "number" => lowest(Value::Dec(mm_types::Decimal::ONE)),
            "switch" => Value::Bool(true),
            "file" => Value::from("./x"),
            "position" => Value::List(vec![Value::from("0m"); 3]),
            "choice" => setting.list("choices").first().cloned().unwrap_or_else(|| Value::from("x")),
            _ => Value::from("x"),
        }
    }
}

/// `$(name)` belongs to the parts, links and bodies of a file. In the rest of a project nothing is put in its place,
/// so it would be used as it is written.
fn check_no_names(at: &At, project: &Value, report: &mut Report) {
    const WHY: &str = "nothing is put in the place of $( here. Write the value itself, or $$( for a plain $(";
    let mut tell = |at: At, value: &Value| {
        if holds_name(value) {
            report.error("unknown-substitution", at, WHY);
        }
    };
    let mut open: Vec<(String, &Value)> = project.get("world").map(|world| ("world".to_string(), world)).into_iter().collect();
    while let Some((path, value)) = open.pop() {
        match value.as_map() {
            Some(inside) => open.extend(inside.iter().rev().map(|(key, value)| (format!("{path}.{key}"), value))),
            None => tell(at.clone().place(path), value),
        }
    }
    for (name, flow) in project.map("flows") {
        tell(at.clone().place(format!("flows.{name}")), flow);
    }
    for (variant, changes) in project.map("variants") {
        for (path, value) in changes.as_map().into_iter().flatten() {
            tell(at.clone().variant(variant).place(path), value);
        }
    }
    for (name, test) in project.map("tests") {
        tell(at.clone().place(format!("tests.{name}")), test);
    }
    for (name, scenario) in project.map("scenarios") {
        let place = format!("scenarios.{name}");
        for (key, value) in scenario.as_map().into_iter().flatten() {
            match key.as_str() {
                "events" => {
                    for (i, event) in value.as_list().unwrap_or_default().iter().enumerate() {
                        tell(at.clone().place(format!("{place}.events[{}]", i + 1)), event);
                    }
                }
                "tests" => {
                    for (test, facts) in value.as_map().into_iter().flatten() {
                        tell(at.clone().place(format!("{place}.tests.{test}")), facts);
                    }
                }
                _ => tell(at.clone().place(place.clone()), value),
            }
        }
    }
}

/// Findings that the user accepted, with a reason. They stay visible.
fn accept(entries: &[Value], at: &str, report: &mut Report) {
    for entry in entries {
        let (rule, place) = (entry.text("rule"), entry.text("at"));
        let name = At::file(at).place(format!("accepted ({rule}, {place})"));
        if !ACCEPTABLE.contains(&rule) {
            report.error("not-acceptable", name, format!("only these can be accepted: {}", names(ACCEPTABLE)));
            continue;
        }
        let end = format!(" {place}");
        let is_meant = |i: &Finding| {
            let text = if i.rule == rule { i.at.to_string() } else { return false };
            text.starts_with(at) && text.ends_with(&end)
        };
        if !report.accept(is_meant, entry.text("reason")) {
            report.warning("accepted-unused", name, "this finding does not exist any more. Remove the entry");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::accept;
    use crate::library::Library;
    use crate::place::At;
    use crate::report::Report;
    use crate::testing::{checker, data, folder, lines};
    use std::sync::Arc;

    #[test]
    fn accepted_findings_stay_visible() {
        let mut report = Report::new();
        report.error("must-match", At::file("p").place("l"), "they differ");
        report.error("must-match", "p other", "they differ");
        let entries = data("[{ rule: must-match, at: l, reason: We know }, { rule: must-match, at: gone, reason: x }, { rule: bad-value, at: l, reason: x }]");
        accept(entries.as_list().unwrap(), "p", &mut report);
        let lines = lines(&report);
        assert_eq!(lines[0], "accepted[must-match] p l: they differ (accepted: We know)");
        assert_eq!(lines[1], "error[must-match] p other: they differ");
        assert_eq!(lines[2], "warning[accepted-unused] p accepted (must-match, gone): this finding does not exist any more. Remove the entry");
        assert!(lines[3].starts_with("error[not-acceptable] p accepted (bad-value, l): only these can be accepted: answer-delay, bandwidth, "));
    }

    #[test]
    fn world_values_have_units() {
        let mut report = Report::new();
        let project = data("world: { origin: { latitude: 5m, altitude: 5m }, wind: [1m/s, 1m, 0m/s] }\ntime: { max_lag: 0ns }");
        checker().check_world_values(&At::file("p"), &project, &mut report);
        assert_eq!(
            lines(&report),
            [
                "error[bad-value] p world.origin.latitude: '5m' is a length, but an angle is needed",
                "error[bad-value] p world.wind: '1m' is a length, but a speed is needed",
                "error[bad-value] p time.max_lag: 0ns is below the lowest allowed value 1ns",
            ]
        );
    }

    #[test]
    fn files_beside_a_project() {
        let folder = folder("helper-files");
        let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        write("project.yaml", "format: 1\nkind: project\nname: x\nlibraries: { lib: ./lib }\nworld: { start: \"2026-06-01T10:00:00Z\", seed: 1 }\ncomponents: {}\n");
        write("project.layout.yaml", "format: 1\nkind: layout\ncomponents: { gone: { at: [1, 2] } }\n");
        write("project.lock.yaml", "format: 1\nkind: layout\n");
        write("project.local.yaml", "format: 1\nkind: local\nreal_ports: { a.b: /dev/x }\n");
        std::fs::create_dir(folder.join("lib")).unwrap();
        write("lib/library.yaml", "format: 1\nkind: library\nname: a/b\nversion: 1.0.0\nlicense: MIT\n");
        let mut checker = checker();
        checker.places.root = folder.clone();
        let mut report = Report::new();
        checker.check_file(&folder, &mut report);
        assert_eq!(
            lines(&report),
            [
                "warning[stale-layout] project.layout.yaml: 'gone' is not in the project",
                "error[schema] project.lock.yaml:1: 'kind' must be lock in a file with this name",
                "error[unknown-port] project.local.yaml: a.b cannot be joined to real hardware",
            ]
        );
    }

    #[test]
    fn the_inside_of_an_assembly_file() {
        let d =
            data("{ kind: assembly, id: x, settings: { t: { type: time }, w: { type: whole, min: 3 } }, components: { a: { type: this/part, settings: { t: $(t), w: $(w) } } } }");
        let mut library = Library::empty(std::path::Path::new("/nowhere"));
        library.defs.insert("part".to_string(), Arc::new(data("{ kind: component, id: part, settings: { t: { type: time, max: 0s }, w: { type: whole, max: 2 } } }")));
        let mut report = Report::new();
        checker().check_assembly_inside(At::file("x"), &d, &Arc::new(library), &mut report);
        assert_eq!(
            lines(&report)[..2],
            ["error[bad-value] x a: t: 1ns is above the highest allowed value 0s", "error[bad-value] x a: w: 3 is above the highest allowed value 2"].map(String::from)
        );
    }
}
