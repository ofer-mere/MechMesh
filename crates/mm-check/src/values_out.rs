//! The value of every field of every thing, who says it, and whether it can be changed: the form `values-1` of `proto/`.

use crate::checker::Checker;
use crate::model::{Model, Motion};
use crate::offer::{General, typed};
use crate::paths::{Put, What};
use crate::ports::roles_to_choose;
use crate::view::{DrawnPart, Drawing, Who, nested};
use crate::wiring::split_port;
use mm_types::Value;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;

/// All values of a project can have about so many bytes. Above that a panel gets none.
const MAX_VALUES: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub(crate) struct Thing {
    pub kind: &'static str,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct InVariant {
    variant: String,
    text: String,
}

#[derive(Serialize)]
struct Line {
    key: Vec<String>,
    text: Option<String>,
    from: &'static str,
    can_set: bool,
    why_not: Option<String>,
    variants: Vec<InVariant>,
}

#[derive(Serialize)]
struct ThingValues {
    on: Thing,
    r#type: Option<String>,
    values: Vec<Line>,
}

#[derive(Serialize)]
struct Values {
    form: &'static str,
    complete: bool,
    things: Vec<ThingValues>,
}

fn answer(things: Option<Vec<ThingValues>>) -> String {
    let values = Values { form: "values-1", complete: things.is_some(), things: things.unwrap_or_default() };
    serde_json::to_string(&values).expect("plain data can always be written as JSON")
}

/// The values of a project that could not be read.
pub(crate) fn no_values() -> String {
    answer(None)
}

/// Who moves a body, as a person types it: `fixed`, `free`, or the name of the part.
fn mover(value: &Value) -> String {
    match Motion::read(value) {
        Some(Motion::By(name)) => name,
        _ => typed(value),
    }
}

/// A value as a person types it. Who moves something has a form of its own in the file.
fn shown(key: &[String], value: &Value) -> String {
    if key == ["motion"] { mover(value) } else { typed(value) }
}

/// The thing and the key that a change goes to.
fn place_of(put: &Put) -> Option<(Thing, Vec<String>)> {
    let key = |words: &[&str]| words.iter().map(ToString::to_string).collect::<Vec<_>>();
    let (kind, path, key) = match put {
        Put::Nowhere => return None,
        Put::TimeMode => ("project", String::new(), key(&["time", "mode"])),
        Put::BodyFault { body, fault } => ("body", body.clone(), key(&[fault])),
        Put::BodyMotion { body } => ("body", body.clone(), key(&["motion"])),
        Put::AssemblyMotion { assembly, .. } => ("part", assembly.clone(), key(&["motion"])),
        Put::PartWay { part } => ("part", part.clone(), key(&["way"])),
        Put::PartSetting { part, setting } => ("part", part.clone(), key(&["settings", setting])),
        Put::PortSetting { part, port, key: name } => ("port", format!("{part}.{port}"), key(&[name])),
        Put::LinkWay { link } => ("link", link.clone(), key(&["way"])),
        Put::LinkSetting { link, setting } => ("link", link.clone(), key(&["settings", setting])),
        Put::LinkCondition { link, condition } => ("link", link.clone(), key(&[condition])),
        Put::LinkDirection { link, sender, condition } => ("link", link.clone(), key(&["from", sender, condition])),
    };
    Some((Thing { kind, path }, key))
}

/// The path by which `set` of an assembly could name this value.
fn path_of(on: &Thing, key: &[String]) -> String {
    let words = if key[0] == "settings" { &key[1..] } else { key };
    let thing = match (on.kind, on.path.rsplit_once('/')) {
        ("body", Some((assembly, name))) => format!("{assembly}/bodies.{name}"),
        ("body", None) => format!("bodies.{}", on.path),
        _ => on.path.clone(),
    };
    format!("{thing}.{}", words.join("."))
}

/// Where a thing stands, which decides whether the project can write a value of it.
enum Stands<'a> {
    InProject,
    /// One copy of the counted name.
    Copy(&'a str),
    /// Inside an assembly.
    Inside,
    /// The project can say nothing here, for this reason.
    Closed(String),
}

struct Teller<'m> {
    model: &'m Model<'m>,
    drawing: &'m Drawing,
    project: &'m Value,
    general: General,
    /// The type of each definition as the project writes it, by the address of the definition.
    types: HashMap<*const Value, String>,
    in_variants: HashMap<(Thing, Vec<String>), Vec<InVariant>>,
    /// The first word of every key that a copy can have.
    of_copy: Vec<String>,
}

impl Teller<'_> {
    fn why_not(&self, on: &Thing, key: &[String], stands: &Stands) -> Option<String> {
        match stands {
            Stands::InProject => None,
            // The values of a port stand under `ports` of the copy.
            Stands::Copy(counted) => {
                let first = if on.kind == "port" { "ports" } else { key[0].as_str() };
                (!self.of_copy.iter().any(|name| name == first)).then(|| format!("All copies share this value. Change it at {counted}"))
            }
            Stands::Inside => {
                let target = self.model.resolve(&path_of(on, key)).ok().filter(|target| target.what != What::World);
                let is_this = target.and_then(|target| place_of(&target.put?)).is_some_and(|(thing, name)| thing == *on && name == key);
                (!is_this).then(|| "The file of the assembly around it decides this. A project cannot change it".to_string())
            }
            Stands::Closed(why) => Some(why.clone()),
        }
    }

    fn line(&self, on: &Thing, key: Vec<String>, value: Option<String>, who: Option<Who>, stands: &Stands) -> Line {
        let from = who.unwrap_or(if value.is_some() { Who::Type } else { Who::Nobody });
        let why_not = self.why_not(on, &key, stands);
        // The search needs both as one. Most projects have no variants.
        let variants = if self.in_variants.is_empty() { Vec::new() } else { self.in_variants.get(&(on.clone(), key.clone())).cloned().unwrap_or_default() };
        Line { key, text: value, from: from.as_str(), can_set: why_not.is_none(), why_not, variants }
    }

    fn type_name(&self, d: Option<&Arc<Value>>) -> Option<String> {
        self.types.get(&Arc::as_ptr(d?)).cloned()
    }

    /// The keys that this part can have. `is_counted`: the name that stands for all copies.
    fn keys_of_part(&self, d: Option<&Value>, chosen: Option<&Value>, is_counted: bool) -> Vec<Vec<String>> {
        let own = d.map(|d| self.model.checker.part_fields(d)).unwrap_or_default();
        let is_assembly = d.is_some_and(|d| d.text("kind") == "assembly");
        let has = |key: &[String]| match key[0].as_str() {
            "count" => is_counted,
            "label" => true,
            // The rest says where a part sits and how it runs. The parts inside an assembly say that themselves.
            _ => !is_assembly,
        };
        let general = self.general.part.iter().map(|field| &field.key).filter(|key| has(key));
        // A setting that belongs to another version is not there.
        let is_there = |key: &[String]| key[0] != "settings" || chosen.is_none_or(|chosen| chosen.map("settings").contains_key(&key[1]));
        general.chain(own.iter().map(|field| &field.key).filter(|key| is_there(key))).cloned().collect()
    }

    fn part(&self, path: &str, drawn: &DrawnPart) -> ThingValues {
        let on = Thing { kind: "part", path: path.to_string() };
        let part = self.model.parts.get(path);
        let settings = part.map_or(&drawn.settings, |part| &part.settings);
        let stands = stands(drawn);
        let keys = self.keys_of_part(drawn.def.as_deref(), part.map(|part| part.def.as_ref()), false);
        let values = keys.into_iter().map(|key| {
            let words: Vec<&str> = key.iter().map(String::as_str).collect();
            let who = drawn.who(&words);
            let value = match words[..] {
                ["settings", name] => settings.get(name).map(typed),
                ["way"] => part.and_then(|part| part.way.clone()),
                ["motion"] => self.motion_of(path, drawn),
                _ => nested(&drawn.written, &words).map(typed),
            };
            self.line(&on, key, value, who, &stands)
        });
        ThingValues { values: values.collect(), r#type: self.type_name(drawn.def.as_ref()), on }
    }

    /// Who moves the free bodies of an assembly. `set` of an assembly around it may have changed what is written.
    fn motion_of(&self, path: &str, drawn: &DrawnPart) -> Option<String> {
        let around = drawn.inside.as_deref().map(|inside| format!("{inside}/")).unwrap_or_default();
        match self.model.moved_by.get(&format!("{path}/")).cloned().flatten()? {
            Motion::By(name) => Some(name.strip_prefix(&around).unwrap_or(&name).to_string()),
            Motion::Fixed => Some("fixed".to_string()),
            Motion::Free => Some("free".to_string()),
        }
    }

    /// The keys that a port with these facts can have.
    fn keys_of_port(&self, port: &Value) -> impl Iterator<Item = &Vec<String>> {
        let type_ = self.model.type_of(port);
        let settings = type_.strings("settings");
        self.general.port.iter().map(|field| &field.key).filter(move |key| match key[0].as_str() {
            "role" => type_.has("roles"),
            name => settings.contains(&name) || !self.model.checker.vocab.map("port_settings").contains_key(name),
        })
    }

    /// The values of the port `port_name` of the part `path`, told at `on`.
    fn port(&self, on: Thing, path: &str, port_name: &str, is_handed_on: bool) -> ThingValues {
        let (part, drawn) = (&self.model.parts[path], &self.drawing.parts[path]);
        let port = &part.ports[port_name];
        let fixed = |why: String| Stands::Closed(why);
        let usual = if is_handed_on { fixed(format!("This is the port {port_name} of {path}. Its values are set there")) } else { stands(drawn) };
        let inner = Thing { kind: "port", path: format!("{path}.{port_name}") };
        let values = self.keys_of_port(port).map(|key| {
            let words: Vec<&str> = key.iter().map(String::as_str).collect();
            let value = nested(port, &words).map(typed);
            let who = drawn.who_of_port(part, port_name, &words);
            let follows = fixed(format!("It follows from the setting {}. Change that", port.map("channels").get("setting").map(Value::show).unwrap_or_default()));
            let stands = if who == Some(Who::Setting) && !is_handed_on { &follows } else { &usual };
            let mut line = self.line(&inner, key.clone(), value, who, stands);
            let is_own = drawn.written.map("has_ports").contains_key(port.text("base"));
            if let (["role"], true, Err(why)) = (&words[..], line.can_set, roles_to_choose(port, self.model.type_of(port), is_own)) {
                (line.can_set, line.why_not) = (false, Some(why));
            }
            line
        });
        ThingValues { values: values.collect(), r#type: self.type_name(drawn.def.as_ref()), on }
    }

    /// A port that an assembly hands on. Nothing if the port inside does not exist.
    fn handed_on(&self, path: &str, name: &str) -> Option<ThingValues> {
        let on = Thing { kind: "port", path: format!("{path}.{name}") };
        let mut reference = &on.path;
        while let Some(inside) = self.model.exposed.get(reference) {
            reference = inside;
        }
        let (part, port) = split_port(reference);
        let is_there = self.model.parts.get(part).is_some_and(|part| part.ports.contains_key(port));
        is_there.then(|| self.port(on.clone(), part, port, true))
    }

    /// The name that stands for all copies, and its ports. The texts are as they are written, with `$(index)`.
    fn counted(&self, path: &str, first: &str, drawn: &DrawnPart, out: &mut Vec<ThingValues>) {
        let name = path.rsplit('/').next().unwrap_or(path);
        let home = match &drawn.inside {
            None => Some(self.project),
            Some(assembly) => self.drawing.parts.get(assembly).and_then(|around| around.def.as_deref()),
        };
        let Some(written) = home.and_then(|home| home.map("components").get(name)) else { return };
        let stands = match drawn.inside {
            None => Stands::InProject,
            Some(_) => Stands::Closed("The file of the assembly around it decides this. A project can change each copy".to_string()),
        };
        let writer = Who::writes_in(drawn.inside.as_deref());
        let part = self.model.parts.get(first);
        // With the chosen version, so that the usual values are the right ones.
        let d = part.map(|part| &part.def).or(drawn.def.as_ref());
        let type_ = self.type_name(drawn.def.as_ref());
        let told = |on: &Thing, key: Vec<String>, own: Option<&Value>, usual: Option<&Value>| {
            let text = own.or(usual).map(|value| shown(&key, value));
            self.line(on, key, text, own.map(|_| writer), &stands)
        };
        let on = Thing { kind: "part", path: path.to_string() };
        let keys = self.keys_of_part(drawn.def.as_deref(), part.map(|part| part.def.as_ref()), true);
        let values = keys.into_iter().map(|key| {
            let words: Vec<&str> = key.iter().map(String::as_str).collect();
            let usual = d.and_then(|d| match words[..] {
                ["settings", name] => d.map("settings").get(name)?.get("default"),
                ["way"] => d.get("default_way"),
                _ => None,
            });
            told(&on, key.clone(), nested(written, &words), usual)
        });
        out.push(ThingValues { values: values.collect(), r#type: type_.clone(), on });
        for (port_name, port) in part.into_iter().flat_map(|part| &part.ports) {
            let on = Thing { kind: "port", path: format!("{path}.{port_name}") };
            let base = d.and_then(|d| d.map("ports").get(port.text("base")));
            let values = self.keys_of_port(port).map(|key| {
                let words: Vec<&str> = key.iter().map(String::as_str).collect();
                if drawn.follows(port, &words) {
                    let why = "It follows from another setting, at each copy".to_string();
                    return self.line(&on, key.clone(), None, Some(Who::Setting), &Stands::Closed(why));
                }
                let own = written.map("ports").get(port_name).and_then(|port| nested(port, &words));
                told(&on, key.clone(), own, base.and_then(|port| nested(port, &words)))
            });
            out.push(ThingValues { values: values.collect(), r#type: type_.clone(), on });
        }
    }

    fn link(&self, path: &str) -> ThingValues {
        let on = Thing { kind: "link", path: path.to_string() };
        let drawn = &self.drawing.links[path];
        let link = self.model.links.get(path);
        let d = drawn.def.as_deref();
        let stands = if drawn.inside.is_some() { Stands::Inside } else { Stands::InProject };
        let is_bus = drawn.shape == "bus";
        let of_type = d.map(|d| self.model.checker.link_fields(d)).unwrap_or_default();
        let general = self.general.link.iter().filter(|field| match field.key[0].as_str() {
            // Only a bus has these two.
            "intended" | "ports_in_order" => is_bus,
            _ => true,
        });
        let mut keys: Vec<Vec<String>> = Vec::new();
        for field in general.chain(&of_type) {
            match &field.key[..] {
                // One key for each end that can send.
                [from, _, condition] if from == "from" => {
                    keys.extend(link.into_iter().flat_map(|link| &link.senders).map(|sender| vec![from.clone(), sender.clone(), condition.clone()]));
                }
                _ => keys.push(field.key.clone()),
            }
        }
        let values = keys.into_iter().map(|key| {
            let words: Vec<&str> = key.iter().map(String::as_str).collect();
            let value = match (words[..].first(), link) {
                (Some(&"type"), _) => drawn.written.get(drawn.shape),
                (Some(&"settings"), Some(link)) => link.settings.get(words[1]),
                (Some(&"from"), Some(link)) => link.from.get(words[1]).and_then(|direction| direction.get(words[2])),
                (Some(name), Some(link)) if words.len() == 1 && self.model.checker.vocab.map("conditions").contains_key(*name) => {
                    link.conditions.get(*name).or_else(|| link.def.map("conditions").get(*name)?.get("default"))
                }
                _ => nested(&drawn.written, &words),
            };
            let own = match words[..] {
                ["way"] => link.and_then(|link| link.way.clone()),
                // As the project would write it, also for a link that an assembly has written.
                ["type"] => self.type_name(drawn.def.as_ref()),
                _ => None,
            };
            let who = drawn.who(&words);
            self.line(&on, key, own.or_else(|| value.map(typed)), who, &stands)
        });
        ThingValues { values: values.collect(), r#type: self.type_name(drawn.def.as_ref()), on }
    }

    fn body(&self, path: &str) -> ThingValues {
        let on = Thing { kind: "body", path: path.to_string() };
        let body = &self.model.bodies[path];
        let inside = body.prefix.strip_suffix('/');
        let stands = if inside.is_some() { Stands::Inside } else { Stands::InProject };
        let values = self.general.body.iter().map(|field| {
            let words: Vec<&str> = field.key.iter().map(String::as_str).collect();
            let value = match (&words[..], &body.motion) {
                (["motion"], Motion::Fixed) => Some("fixed".to_string()),
                (["motion"], Motion::Free) => Some("free".to_string()),
                (["motion"], Motion::By(name)) => Some(name.clone()),
                _ => nested(&body.facts, &words).map(typed),
            };
            let who = value.is_some().then(|| self.drawing.who_changed_body(path, words[0]).unwrap_or(Who::writes_in(inside)));
            self.line(&on, field.key.clone(), value, who, &stands)
        });
        ThingValues { values: values.collect(), r#type: None, on }
    }

    fn whole_project(&self) -> ThingValues {
        let on = Thing { kind: "project", path: String::new() };
        let values = self.general.project.iter().map(|field| {
            let words: Vec<&str> = field.key.iter().map(String::as_str).collect();
            let value = nested(self.project, &words).map(typed);
            let who = value.is_some().then_some(Who::Project);
            self.line(&on, field.key.clone(), value, who, &Stands::InProject)
        });
        ThingValues { values: values.collect(), r#type: None, on }
    }

    /// Everything. Nothing if it is too much.
    fn things(&self) -> Option<Vec<ThingValues>> {
        let mut out = vec![self.whole_project()];
        let (mut size, mut counted) = (0, 0);
        let mut is_too_much = |out: &[ThingValues]| {
            for thing in &out[counted..] {
                let text = |text: &Option<String>| text.as_ref().map_or(4, String::len);
                size += 80 + thing.on.path.len();
                size += thing.values.iter().map(|line| 100 + text(&line.text) + text(&line.why_not) + line.key.iter().map(String::len).sum::<usize>()).sum::<usize>();
            }
            counted = out.len();
            size > MAX_VALUES
        };
        for (path, drawn) in &self.drawing.parts {
            if let Some((name, 1)) = &drawn.copy_of {
                self.counted(name, path, drawn, &mut out);
            }
            out.push(self.part(path, drawn));
            if let Some(part) = self.model.parts.get(path) {
                out.extend(part.ports.keys().map(|port| self.port(Thing { kind: "port", path: format!("{path}.{port}") }, path, port, false)));
            } else if let Some(ports) = self.model.assemblies.get(path) {
                out.extend(ports.iter().filter_map(|port| self.handed_on(path, port)));
            }
            if is_too_much(&out) {
                return None;
            }
        }
        out.extend(self.drawing.links.keys().map(|path| self.link(path)));
        out.extend(self.model.bodies.keys().map(|path| self.body(path)));
        (!is_too_much(&out)).then_some(out)
    }
}

fn stands(drawn: &DrawnPart) -> Stands<'_> {
    match (&drawn.inside, &drawn.copy_of) {
        (Some(_), _) => Stands::Inside,
        (None, Some((counted, _))) => Stands::Copy(counted),
        (None, None) => Stands::InProject,
    }
}

impl Checker {
    /// `values-1` for a system that was written out.
    pub(crate) fn values_of(&self, model: &Model, drawing: &Drawing, project: &Value) -> String {
        let defs = model.libraries.iter().rev().flat_map(|(alias, library)| library.defs.iter().map(move |(id, d)| (Arc::as_ptr(d), format!("{alias}/{id}"))));
        let mut in_variants: HashMap<(Thing, Vec<String>), Vec<InVariant>> = HashMap::new();
        for (variant, changes) in project.map("variants") {
            for (path, value) in changes.as_map().into_iter().flatten() {
                if let Some(place) = model.resolve(path).ok().and_then(|target| place_of(&target.put?)) {
                    let text = shown(&place.1, value);
                    in_variants.entry(place).or_default().push(InVariant { variant: variant.clone(), text });
                }
            }
        }
        let teller = Teller {
            model,
            drawing,
            project,
            general: self.general_fields(&model.libraries),
            types: defs.collect(),
            in_variants,
            of_copy: crate::offer::keys_of_a_copy(),
        };
        answer(teller.things())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checker::Places;
    use crate::model::Libraries;
    use crate::offer::Field;
    use crate::report::Report;
    use crate::testing::{checker, data, parts_and_links};
    use mm_types::Map;
    use serde_json::Value as Json;
    use std::path::{Path, PathBuf};

    const EXAMPLES: [&str; 5] = ["arm", "draft4", "ground-robot", "outside-library", "team"];

    fn repository() -> PathBuf {
        crate::checker::resolve(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
    }

    fn real_checker() -> Checker {
        Checker::new(Places { root: repository(), core: repository().join("library"), sources: None })
    }

    /// The values of a project that uses the small definitions of the tests.
    fn values(text: &str) -> Json {
        let libraries: Libraries = [("lib".to_string(), parts_and_links())].into_iter().collect();
        let checker = checker();
        let project = data(text);
        let mut model = checker.check_variants("p", &project, &libraries, &checker.protocols, true, &mut Report::new()).expect("a model");
        let mut drawing = model.drawing.take().expect("a drawing");
        drawing.know_copies(&project);
        serde_json::from_str(&checker.values_of(&model, &drawing, &project)).expect("JSON")
    }

    fn things(values: &Json) -> &Vec<Json> {
        assert_eq!(values["complete"], true);
        values["things"].as_array().expect("things")
    }

    /// `text from` of one value, with a `!` if it cannot be set.
    fn value(values: &Json, kind: &str, path: &str, key: &[&str]) -> String {
        let thing = things(values).iter().find(|t| t["on"]["kind"] == kind && t["on"]["path"] == path).unwrap_or_else(|| panic!("no {kind} {path}"));
        let line = thing["values"].as_array().unwrap().iter().find(|v| v["key"] == serde_json::json!(key)).unwrap_or_else(|| panic!("no {key:?} at {path}"));
        assert_eq!(line["can_set"] == false, line["why_not"].is_string(), "{line}");
        format!("{} {}{}", line["text"].as_str().unwrap_or("~"), line["from"].as_str().unwrap(), if line["can_set"] == true { "" } else { "!" })
    }

    #[test]
    fn who_says_a_value() {
        let is = values(
            "
bodies: { base: { motion: fixed } }
components:
  drive: { type: lib/drive, count: 3, body: base, settings: { node_id: $(index), speed: 2.0 }, copies: { drive2: { settings: { speed: 3.0 } } } }
  one: { type: lib/drive, settings: { node_id: 7 } }
  radio: { type: lib/radio, settings: { channel: 5 } }
  robot: { type: lib/robot, motion: fixed, set: { wheel1.speed: 4.0, wheel2.way: none } }
  board: { type: lib/board, version: b, run: { files: { params: ./p } }, has_ports: { serial: { type: uart, baud: 9600 } } }
links:
  bus: { bus: lib/can, ports: [drive.can] }
variants:
  slow: { one.speed: 0.5, drive2.speed: 0.25, robot/wheel1.way: none }
",
        );
        let at = |kind: &str, path: &str, key: &[&str]| value(&is, kind, path, key);
        let speed = ["settings", "speed"];
        assert_eq!(at("part", "drive", &speed), "2.0 project");
        assert_eq!(at("part", "drive", &["settings", "node_id"]), "$(index) project");
        assert_eq!(at("part", "drive", &["count"]), "3 project");
        assert_eq!(at("part", "drive1", &speed), "2.0 all-copies");
        assert_eq!(at("part", "drive3", &["settings", "node_id"]), "3 all-copies");
        assert_eq!(at("part", "drive1", &["body"]), "base all-copies");
        assert_eq!(at("part", "drive2", &speed), "3.0 project");
        assert_eq!(at("part", "drive2", &["label"]), "~ nobody!");
        assert_eq!(at("part", "one", &speed), "1.0 type");
        assert_eq!(at("part", "one", &["way"]), "model type");
        assert_eq!(at("part", "robot/wheel1", &speed), "4.0 project");
        assert_eq!(at("part", "robot/wheel2", &speed), "1.0 type");
        assert_eq!(at("part", "robot/wheel2", &["settings", "node_id"]), "2 assembly");
        assert_eq!(at("part", "robot/wheel2", &["way"]), "none project");
        assert_eq!(at("part", "robot/wheel1", &["body"]), "~ nobody!");
        assert_eq!(at("part", "robot", &["motion"]), "fixed project");
        assert_eq!(at("body", "robot/base", &["mass"]), "1kg assembly!");
        assert_eq!(at("port", "robot.net", &["address"]), "10.0.0.1/24 assembly!");
        // The channel says the frequency, so nobody can set it.
        assert_eq!(at("port", "radio.rf", &["frequency"]), "414000000Hz setting!");
        assert_eq!(at("port", "board.serial", &["baud"]), "9600 project");
        assert_eq!(at("part", "board", &["run", "files", "params"]), "./p project");
        assert_eq!(at("part", "board", &["settings", "memory"]), "8 type");
        assert_eq!(at("link", "bus", &["type"]), "lib/can project");

        let variants = |path: &str, key: Json| {
            let thing = things(&is).iter().find(|t| t["on"]["kind"] == "part" && t["on"]["path"] == path).unwrap();
            thing["values"].as_array().unwrap().iter().find(|v| v["key"] == key).unwrap()["variants"].to_string()
        };
        assert_eq!(variants("one", serde_json::json!(speed)), r#"[{"variant":"slow","text":"0.5"}]"#);
        assert_eq!(variants("drive2", serde_json::json!(speed)), r#"[{"variant":"slow","text":"0.25"}]"#);
        assert_eq!(variants("robot/wheel1", serde_json::json!(["way"])), r#"[{"variant":"slow","text":"none"}]"#);
        assert_eq!(variants("drive1", serde_json::json!(speed)), "[]");
    }

    /// A text of the answer, read again as the reader of a project file would read it.
    fn read_again(text: &str, like: &Value) -> Value {
        match like {
            Value::Text(_) => Value::from(text),
            Value::List(list) => Value::List(text.split(", ").zip(list).map(|(text, like)| read_again(text, like)).collect()),
            _ => data(&format!("v: {text}")).get("v").cloned().expect("a value"),
        }
    }

    fn with_example<T>(name: &str, work: impl FnOnce(&Model, &Value, &Json) -> T) -> T {
        let path = repository().join("examples").join(name).join("project.yaml");
        let mut checker = real_checker();
        let project = checker.read(&path, &mut Report::new()).expect("the example can be read").0;
        with_project(&mut checker, &path, &project, work)
    }

    fn with_project<T>(checker: &mut Checker, path: &Path, project: &Value, work: impl FnOnce(&Model, &Value, &Json) -> T) -> T {
        let (mut model, _) = checker.check_project(path, project, true, &mut Report::new()).expect("a model");
        let mut drawing = model.drawing.take().expect("a drawing");
        drawing.know_copies(project);
        let values = serde_json::from_str(&model.checker.values_of(&model, &drawing, project)).expect("JSON");
        work(&model, project, &values)
    }

    #[test]
    fn the_text_read_again_is_the_value_of_the_model() {
        let mut count = 0;
        for name in EXAMPLES {
            with_example(name, |model, _, values| {
                for thing in things(values) {
                    let path = thing["on"]["path"].as_str().unwrap();
                    for line in thing["values"].as_array().unwrap() {
                        let key: Vec<&str> = line["key"].as_array().unwrap().iter().map(|k| k.as_str().unwrap()).collect();
                        let is = match (thing["on"]["kind"].as_str().unwrap(), &key[..]) {
                            ("part", ["settings", name]) => model.parts.get(path).map(|part| part.settings.get(*name)),
                            ("port", key) => model.parts.get(split_port(path).0).map(|part| nested(&part.ports[split_port(path).1], key)),
                            ("link", ["settings", name]) => Some(model.links[path].settings.get(*name)),
                            ("body", key) if key != ["motion"] => Some(nested(&model.bodies[path].facts, key)),
                            _ => None,
                        };
                        let Some(is) = is else { continue };
                        count += 1;
                        assert_eq!(line["text"].as_str().map(|text| read_again(text, is.expect("a value"))), is.cloned(), "{name}: {path} {key:?}");
                    }
                }
            });
        }
        assert!(count > 3000, "only {count} values were compared");
    }

    fn put(at: &mut Value, key: &[String], value: Value) {
        let map = at.as_map_mut().expect("a map");
        match key {
            [last] => drop(map.insert(last.clone(), value)),
            [first, rest @ ..] => put(map.entry(first.clone()).or_insert_with(Value::new_map), rest, value),
            [] => unreachable!(),
        }
    }

    /// Something that the schema takes for this field.
    fn example(field: &Field) -> Value {
        let unit = field.unit.as_deref().unwrap_or("m");
        let text = match field.kind.as_str() {
            _ if !field.choices.is_empty() => field.choices[0].clone(),
            "quantity" => format!("1{unit}"),
            "position" => return Value::List(vec![Value::from(format!("0{unit}").as_str()); 3]),
            "voltages" => return Value::List(vec![Value::from("0V"), Value::from("5V")]),
            "switch" => "true".to_string(),
            "whole" | "number" => field.least.clone().unwrap_or("1".to_string()),
            _ => return Value::from("x"),
        };
        data(&format!("v: {text}")).get("v").cloned().expect("a value")
    }

    /// Where the project file holds this value. An inside thing is reached by `set` of the outermost assembly.
    fn place(project: &Value, on: &Thing, key: &[String]) -> Vec<String> {
        let words = |words: &[&str]| words.iter().map(ToString::to_string).collect::<Vec<_>>();
        let of_component = |name: &str| match project.map("components").keys().find(|counted| **counted == name) {
            Some(_) => words(&["components", name]),
            None => words(&["components", name.trim_end_matches(|c: char| c.is_ascii_digit()), "copies", name]),
        };
        let start = match (on.kind, on.path.split_once('/')) {
            ("project", _) => Vec::new(),
            (kind, Some((assembly, rest))) => {
                let inner = Thing { kind: on.kind, path: rest.to_string() };
                assert!(["part", "port", "link", "body"].contains(&kind));
                return [of_component(assembly), vec!["set".to_string(), path_of(&inner, key)]].concat();
            }
            ("port", None) => {
                let (part, port) = split_port(&on.path);
                [of_component(part), words(&["ports", port])].concat()
            }
            ("part", None) => of_component(&on.path),
            ("body", None) => words(&["bodies", &on.path]),
            (_, None) => words(&["links", &on.path]),
        };
        [start, key.to_vec()].concat()
    }

    /// `can_set` is a promise: the format has a place for the value, and once it stands there, the project says it.
    #[test]
    fn what_can_be_set_has_a_place_in_the_project() {
        let mut count = 0;
        for name in EXAMPLES {
            let (mut project, wanted) = with_example(name, |model, project, values| {
                let mut changed = project.clone();
                let mut wanted = Vec::new();
                let general = model.checker.general_fields(&model.libraries);
                for thing in things(values) {
                    let kind = ["project", "part", "port", "link", "body"].into_iter().find(|kind| thing["on"]["kind"] == *kind).unwrap();
                    let on = Thing { kind, path: thing["on"]["path"].as_str().unwrap().to_string() };
                    let d = thing["type"].as_str().and_then(|type_| type_.split_once('/')).map(|(alias, id)| &model.libraries[alias].defs[id]);
                    let (fields, own) = match kind {
                        "project" => (&general.project, Vec::new()),
                        "part" => (&general.part, d.map(|d| model.checker.part_fields(d)).unwrap_or_default()),
                        "port" => (&general.port, Vec::new()),
                        "link" => (&general.link, d.map(|d| model.checker.link_fields(d)).unwrap_or_default()),
                        _ => (&general.body, Vec::new()),
                    };
                    for line in thing["values"].as_array().unwrap().iter().filter(|line| line["can_set"] == true) {
                        let key: Vec<String> = line["key"].as_array().unwrap().iter().map(|k| k.as_str().unwrap().to_string()).collect();
                        // The type of a link is the word behind its shape, and that stays.
                        if key == ["type"] {
                            continue;
                        }
                        let is_it = |field: &&Field| field.key.len() == key.len() && field.key.iter().zip(&key).all(|(f, k)| f == "*" || f == k);
                        let field = own.iter().chain(fields).find(is_it).unwrap_or_else(|| panic!("no field for {key:?} of {on:?}"));
                        let is = match (line["text"].as_str(), field.kind.as_str()) {
                            (Some("fixed"), "mover") | (None, "mover") => Value::from("fixed"),
                            (Some(text), "mover") => Value::Map(Map::from_iter([("by".to_string(), Value::from(text))])),
                            (Some(text), "position" | "voltages") => Value::List(text.split(", ").map(Value::from).collect()),
                            (Some(text), "text" | "file" | "body") => Value::from(text),
                            (Some(text), _) if text.contains("$(") => Value::from(text),
                            (Some(text), _) => data(&format!("v: {text}")).get("v").cloned().unwrap(),
                            (None, _) => example(field),
                        };
                        put(&mut changed, &place(project, &on, &key), is);
                        wanted.push((on.clone(), key));
                    }
                }
                (changed, wanted)
            });
            let path = repository().join("examples").join(name).join("project.yaml");
            let mut checker = real_checker();
            let wrong = checker.schemas.findings("project", &project);
            assert!(wrong.is_empty(), "{name}: {wrong:?}");
            // The scenarios and variants have nothing to do with it.
            project.as_map_mut().unwrap().retain(|key, _| key != "scenarios" && key != "variants");
            with_project(&mut checker, &path, &project, |_, _, values| {
                let mut from: HashMap<(String, Json), &Json> = HashMap::new();
                for thing in things(values) {
                    let on = format!("{} {}", thing["on"]["kind"], thing["on"]["path"]);
                    from.extend(thing["values"].as_array().unwrap().iter().map(|line| ((on.clone(), line["key"].clone()), &line["from"])));
                }
                for (on, key) in &wanted {
                    let place = (format!("{} {}", Json::from(on.kind), Json::from(on.path.as_str())), serde_json::json!(key));
                    assert_eq!(from.get(&place).copied(), Some(&Json::from("project")), "{name}: {place:?}");
                }
            });
            count += wanted.len();
        }
        assert!(count > 3000, "only {count} places were tried");
    }
}
