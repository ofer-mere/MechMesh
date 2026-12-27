//! What a program needs to draw a project: the system written out, and the findings, as JSON.
//!
//! The two forms are described in `proto/`. Everything here is taken from the [`Model`] that the rules look at.
//! The model holds only the result, for example the final value of a setting. Who said it, and names that lead
//! to nothing, are kept in a [`Drawing`] while the model is built.

use crate::checker::Checker;
use crate::evidence::invented;
use crate::files::is_in_part_folder;
use crate::model::{Body, End, Libraries, Link, Model, Motion, Part};
use crate::paths::Put;
use crate::place::{At, On};
use crate::report::{Finding, Level, Report};
use crate::values_out::no_values;
use crate::wiring::{MAX_ENDS, split_port};
use mm_types::value::show_decimal;
use mm_types::{Map, Value};
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

/// The levels of realism from low to high, and the aspects, in the order of the vocabulary.
static REALISM: LazyLock<Value> = LazyLock::new(|| {
    let text = include_str!("../../../format/vocabulary/realism.yaml");
    mm_format::load(text).unwrap_or_else(|e| panic!("the built-in vocabulary file realism.yaml cannot be read: {e}")).0
});

/// The view of a system can have about so many bytes. One text of a definition stands at every part of its type,
/// so a small file can ask for a view that fills the memory.
const MAX_VIEW: usize = 48 * 1024 * 1024;

/// The facts of a port that have a field of their own in the view, or that say nothing about the port itself.
const NOT_A_VALUE: [&str; 7] = ["type", "base", "role", "roles", "label", "count", "unknown"];

const LEVELS: [Level; 6] = [Level::Error, Level::Warning, Level::NotChecked, Level::Placeholder, Level::Notice, Level::Accepted];

/// Who says a value. `as_str` has the words of both forms, `system-view-1` and `values-1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Who {
    /// The project file, at this thing.
    Project,
    /// The project file, at the counted name that stands for this copy too.
    AllCopies,
    Assembly,
    Type,
    /// It follows from another setting.
    Setting,
    /// There is no value.
    Nobody,
}

impl Who {
    /// The author of what stands directly in the project (`None`), or inside this assembly.
    pub(crate) fn writes_in(assembly: Option<&str>) -> Who {
        if assembly.is_some() { Who::Assembly } else { Who::Project }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Who::Project => "project",
            Who::AllCopies => "all-copies",
            Who::Assembly => "assembly",
            Who::Type => "type",
            Who::Setting => "setting",
            Who::Nobody => "nobody",
        }
    }

    /// The word of the system view, which does not tell one copy from all copies.
    fn in_view(self) -> &'static str {
        if self == Who::AllCopies { Who::Project.as_str() } else { self.as_str() }
    }
}

/// Values that `set` of an assembly has changed: the port or the direction (empty for the thing itself), the name, and who did it.
type Changed = HashMap<(String, String), Who>;

/// The group in [`Changed`] for a value of the thing itself that is no setting: who moves it, and how it runs. No port has this name.
const ITSELF: &str = ".";

/// The value behind a key with several words.
pub(crate) fn nested<'v>(of: &'v Value, key: &[&str]) -> Option<&'v Value> {
    key.iter().try_fold(of, |at, word| at.get(word))
}

/// A part or an assembly as it is written.
pub(crate) struct DrawnPart {
    pub written: Value,
    /// Only for a copy: what the project wrote for this one alone.
    own: Value,
    /// The assembly that holds it.
    pub inside: Option<String>,
    /// The counted name, and which copy this is.
    pub copy_of: Option<(String, i128)>,
    /// The definition that its type names, whatever kind it has.
    pub def: Option<Arc<Value>>,
    /// Only for an assembly: its settings, with the defaults.
    pub settings: Map,
    changed: Changed,
}

impl DrawnPart {
    /// Who wrote the value with this key. Nothing if nobody did, so that the usual one counts.
    pub(crate) fn who(&self, key: &[&str]) -> Option<Who> {
        let changed = match key {
            ["settings", name] => who_changed(&self.changed, "", name),
            ["ports", port, name] => who_changed(&self.changed, port, name),
            [name] => who_changed(&self.changed, ITSELF, name),
            _ => None,
        };
        changed.or_else(|| nested(&self.written, key).map(|_| self.writer(key)))
    }

    fn writer(&self, key: &[&str]) -> Who {
        let is_shared = self.inside.is_none() && self.copy_of.is_some() && nested(&self.own, key).is_none();
        if is_shared { Who::AllCopies } else { Who::writes_in(self.inside.as_deref()) }
    }

    /// Does this value of a port follow from a setting of the part?
    pub(crate) fn follows(&self, port: &Value, key: &[&str]) -> bool {
        key == ["frequency"] && port.has("channels")
    }

    /// [`DrawnPart::who`] for the key of a port.
    pub(crate) fn who_of_port(&self, part: &Part, port_name: &str, key: &[&str]) -> Option<Who> {
        let port = &part.ports[port_name];
        if self.follows(port, key) {
            return Some(Who::Setting);
        }
        // Ports that the project makes itself: all of a part of unknown type, and those from a pin pool.
        let is_made = self.def.is_none() || part.def.has("pin_pool");
        let at = |group: &'static str, name: &str| self.who(&[&[group, name], key].concat());
        at("ports", port_name).or_else(|| if is_made { at("has_ports", port.text("base")) } else { None })
    }
}

/// A link as it is written.
pub(crate) struct DrawnLink {
    pub written: Value,
    pub inside: Option<String>,
    pub shape: &'static str,
    pub def: Option<Arc<Value>>,
    /// Every port that it names, also those that its type cannot join.
    ends: Vec<End>,
    /// The names that lead to no port.
    lost: Vec<String>,
    changed: Changed,
}

impl DrawnLink {
    /// Who wrote the value with this key. Nothing if nobody did.
    pub(crate) fn who(&self, key: &[&str]) -> Option<Who> {
        let (changed, is_written) = match key {
            ["type"] => (None, true),
            ["way"] => (who_changed(&self.changed, ITSELF, "way"), self.written.has("way")),
            ["settings", name] | [name] => (who_changed(&self.changed, "", name), nested(&self.written, key).is_some()),
            ["from", sender, name] => (who_changed(&self.changed, sender, name), nested(&self.written, key).is_some()),
            _ => (None, nested(&self.written, key).is_some()),
        };
        changed.or(is_written.then(|| Who::writes_in(self.inside.as_deref())))
    }
}

/// What the project wrote. In the order of the file, and an assembly stands before the parts inside it.
#[derive(Default)]
pub(crate) struct Drawing {
    pub parts: indexmap::IndexMap<String, DrawnPart>,
    pub links: indexmap::IndexMap<String, DrawnLink>,
    /// The values of bodies that `set` of an assembly has changed, by the path of the body and the key.
    bodies: Changed,
    /// About how many bytes the ends of the links need.
    size: usize,
}

impl Drawing {
    pub(crate) fn assembly_settings(&mut self, path: &str, settings: &Map) {
        if let Some(part) = self.parts.get_mut(path) {
            part.settings = settings.clone();
        }
    }

    /// Remember what the project wrote for one copy alone.
    pub(crate) fn know_copies(&mut self, project: &Value) {
        for (path, part) in &mut self.parts {
            if let (None, Some((counted, _))) = (&part.inside, &part.copy_of) {
                part.own = nested(project, &["components", counted, "copies", path]).cloned().unwrap_or_else(Value::new_map);
            }
        }
    }

    pub(crate) fn who_changed_body(&self, body: &str, key: &str) -> Option<Who> {
        who_changed(&self.bodies, body, key)
    }

    /// `set` of the assembly `prefix` has changed a value.
    pub(crate) fn set(&mut self, put: &Put, prefix: &str) {
        // The assembly stands in the project itself, or inside another one that then wrote this `set`.
        let who = Who::writes_in(prefix.strip_suffix('/').and_then(|assembly| assembly.rsplit_once('/')).map(|(outer, _)| outer));
        let (way, motion) = ("way".to_string(), "motion".to_string());
        let (changed, group, key) = match put {
            Put::PartWay { part } => (self.parts.get_mut(part).map(|p| &mut p.changed), ITSELF, &way),
            Put::AssemblyMotion { assembly, .. } => (self.parts.get_mut(assembly).map(|p| &mut p.changed), ITSELF, &motion),
            Put::LinkWay { link } => (self.links.get_mut(link).map(|l| &mut l.changed), ITSELF, &way),
            Put::BodyMotion { body } => (Some(&mut self.bodies), body.as_str(), &motion),
            Put::BodyFault { body, fault } => (Some(&mut self.bodies), body.as_str(), fault),
            Put::PartSetting { part, setting } => (self.parts.get_mut(part).map(|p| &mut p.changed), "", setting),
            Put::PortSetting { part, port, key } => (self.parts.get_mut(part).map(|p| &mut p.changed), port.as_str(), key),
            Put::LinkSetting { link, setting } => (self.links.get_mut(link).map(|l| &mut l.changed), "", setting),
            Put::LinkCondition { link, condition } => (self.links.get_mut(link).map(|l| &mut l.changed), "", condition),
            Put::LinkDirection { link, sender, condition } => (self.links.get_mut(link).map(|l| &mut l.changed), sender.as_str(), condition),
            Put::Nowhere | Put::TimeMode => return,
        };
        if let Some(changed) = changed {
            changed.insert((group.to_string(), key.clone()), who);
        }
    }
}

fn who_changed(changed: &Changed, group: &str, key: &str) -> Option<Who> {
    if changed.is_empty() { None } else { changed.get(&(group.to_string(), key.to_string())).copied() }
}

/// The definition of a type, if there is one.
fn definition(type_: &str, libraries: &Libraries) -> Option<Arc<Value>> {
    let (alias, id) = type_.split_once('/')?;
    libraries.get(alias)?.defs.get(id).cloned()
}

impl Model<'_> {
    /// Remember a part as it is written, before anything can be wrong with it.
    pub(crate) fn draw_part(&mut self, prefix: &str, name: &str, copy: Option<(&str, i128)>, written: &Value, libraries: &Libraries) {
        let Some(drawing) = &mut self.drawing else { return };
        let part = DrawnPart {
            written: written.clone(),
            own: Value::new_map(),
            inside: prefix.strip_suffix('/').map(str::to_string),
            copy_of: copy.map(|(counted, number)| (format!("{prefix}{counted}"), number)),
            def: definition(written.text("type"), libraries),
            settings: Map::new(),
            changed: Changed::new(),
        };
        drawing.parts.insert(format!("{prefix}{name}"), part);
    }

    /// Remember a link as it is written, with the ports that it names.
    pub(crate) fn draw_link(&mut self, prefix: &str, name: &str, shape: &'static str, written: &Value, libraries: &Libraries) {
        if self.drawing.as_ref().is_none_or(|drawing| drawing.size > MAX_VIEW) {
            return;
        }
        let sides: Vec<(Option<&String>, &Value)> = match written.get("ports") {
            Some(Value::Map(sides)) => sides.iter().map(|(side, ports)| (Some(side), ports)).collect(),
            Some(ports) => vec![(None, ports)],
            None => Vec::new(),
        };
        // With far too many ends the system is too large, or the type does not exist and nobody counts them.
        let is_too_long = self.count_ends(prefix, written) > MAX_ENDS;
        let (mut ends, mut lost) = (Vec::new(), Vec::new());
        for (side, ports) in sides {
            for reference in ports.as_list().into_iter().flatten().filter_map(Value::as_str) {
                // Every copy, as for a bus. What is wrong is told when the link is added.
                let found = if is_too_long { Vec::new() } else { self.ports_behind(&format!("{prefix}{reference}"), "bus", name, &mut Report::new()) };
                // A cable to "all copies" is an error. It leads to no single port.
                if found.is_empty() || shape == "cable" && found.len() > 1 {
                    lost.push(reference.to_string());
                } else {
                    ends.extend(found.into_iter().map(|(part, port)| End { part, port, side: side.cloned() }));
                }
            }
        }
        let link = DrawnLink {
            written: written.clone(),
            inside: prefix.strip_suffix('/').map(str::to_string),
            shape,
            def: definition(written.text(shape), libraries),
            ends,
            lost,
            changed: Changed::new(),
        };
        if let Some(drawing) = &mut self.drawing {
            drawing.size += link.ends.iter().map(|end| 64 + end.part.len() + end.port.len()).sum::<usize>();
            drawing.links.insert(format!("{prefix}{name}"), link);
        }
    }
}

/// A value as it would stand in the file.
fn as_text(value: &Value) -> String {
    match value {
        Value::Bool(b) => b.to_string(),
        Value::Int(n) => n.to_string(),
        Value::Dec(d) => show_decimal(d),
        Value::Text(text) => text.clone(),
        Value::List(list) => format!("[{}]", list.iter().map(as_text).collect::<Vec<_>>().join(", ")),
        Value::Map(map) if map.is_empty() => "{}".to_string(),
        Value::Map(map) => format!("{{ {} }}", map.iter().map(|(key, value)| format!("{key}: {}", as_text(value))).collect::<Vec<_>>().join(", ")),
    }
}

/// A number as JSON has it: without zeros at the end.
fn as_number(value: &Value) -> Option<Json> {
    serde_json::from_str(&value.as_decimal()?.normalize().to_string()).ok()
}

/// Writes the system view, and stops when it gets too large.
struct Pen<'m> {
    model: &'m Model<'m>,
    drawing: &'m Drawing,
    /// The values of each definition that nobody measured, by the address of the definition.
    guessed: HashMap<*const Value, HashSet<String>>,
    room: Cell<Option<usize>>,
}

impl<'m> Pen<'m> {
    fn new(model: &'m Model<'m>, drawing: &'m Drawing) -> Pen<'m> {
        let guessed = model.parts.values().map(|part| (Arc::as_ptr(&part.def), invented(&part.def, &Map::new()).into_iter().collect())).collect();
        Pen { model, drawing, guessed, room: Cell::new(MAX_VIEW.checked_sub(drawing.size)) }
    }

    /// Count bytes of the answer.
    fn spend(&self, bytes: usize) {
        self.room.set(self.room.get().and_then(|room| room.checked_sub(bytes)));
    }

    fn is_full(&self) -> bool {
        self.room.get().is_none()
    }

    fn text(&self, text: &str) -> Json {
        self.spend(text.bytes().map(|b| if b < b' ' { 6 } else { 1 + usize::from(matches!(b, b'"' | b'\\')) }).sum());
        if self.is_full() { Json::Null } else { Json::from(text) }
    }

    fn maybe(&self, text: Option<&str>) -> Json {
        text.map_or(Json::Null, |text| self.text(text))
    }

    /// A list of things. `each` is about how many bytes the names of the fields of one thing take.
    fn list<T>(&self, each: usize, items: impl IntoIterator<Item = T>, draw: impl Fn(T) -> Json) -> Json {
        let mut out = Vec::new();
        for item in items {
            self.spend(each);
            if self.is_full() {
                break;
            }
            out.push(draw(item));
        }
        Json::Array(out)
    }

    fn value(&self, name: &str, value: &Value, who: Who, invented: bool) -> Json {
        json!({ "name": self.text(name), "text": self.text(&as_text(value)), "from": who.in_view(), "invented": invented && who == Who::Type })
    }

    fn way(&self, name: Option<&str>, d: &Value) -> Json {
        let ways = d.map("ways");
        match name {
            Some("none") => json!({ "name": "none", "kind": "left-out" }),
            Some(name) if !ways.is_empty() => json!({ "name": self.text(name), "kind": ways.get(name).map_or("not-found", |way| way.text("kind")) }),
            _ => Json::Null,
        }
    }

    fn realism(&self, way: Option<&str>, d: &Value) -> Json {
        let facts = way.and_then(|name| d.map("ways").get(name));
        let words = facts.map_or(&[][..], |way| way.list("not_modelled")).iter().map(|what| 5 + as_text(what).len());
        self.spend(40 * facts.map_or(0, |way| way.map("modelled").len()) + words.sum::<usize>());
        if self.is_full() { Json::Null } else { realism(way, d) }
    }

    fn port(&self, name: &str, path: &str, part: &Part, port_name: &str, stands_for: bool) -> Json {
        let (port, d) = (&part.ports[port_name], &part.def);
        let (base, drawn) = (port.text("base"), &self.drawing.parts[path]);
        let who = |key: &str| drawn.who_of_port(part, port_name, &[key]).unwrap_or(Who::Type);
        let is_invented = |key: &str| d.flag("placeholder_values") || self.guessed[&Arc::as_ptr(d)].contains(&format!("ports.{base}.{key}"));
        let type_ = self.model.type_of(port);
        let facts = port.as_map().into_iter().flatten().filter(|(key, _)| !NOT_A_VALUE.contains(&key.as_str()) && !key.starts_with("x-"));
        json!({
            "name": self.text(name),
            "label": self.maybe(port.str("label")),
            "type": self.text(port.text("type")),
            "class": type_.str("class"),
            "medium": type_.str("medium"),
            "role": self.maybe(port.str("role")),
            "values": self.list(60, facts, |(key, value)| self.value(key, value, who(key), is_invented(key))),
            "not_known": self.list(3, port.strings("unknown"), |key| self.text(key)),
            "stands_for": if stands_for { json!({ "part": self.text(path), "port": self.text(port_name) }) } else { Json::Null },
        })
    }

    /// A port that an assembly hands on, with the facts of the port inside.
    fn handed_on(&self, path: &str, name: &str) -> Json {
        let mut reference = format!("{path}.{name}");
        while let Some(inside) = self.model.exposed.get(&reference) {
            reference.clone_from(inside);
        }
        let (part_name, port) = split_port(&reference);
        match self.model.parts.get(part_name).filter(|part| part.ports.contains_key(port)) {
            Some(part) => self.port(name, part_name, part, port, true),
            None => json!({
                "name": self.text(name), "label": null, "type": "other", "class": null, "medium": null, "role": null, "values": [], "not_known": [], "stands_for": null,
            }),
        }
    }

    fn part(&self, path: &str, drawn: &DrawnPart) -> Json {
        let nothing = Value::new_map();
        let written = &drawn.written;
        let part = self.model.parts.get(path);
        // With the chosen version, if the part could be used.
        let d = part.map(|part| &part.def).filter(|_| drawn.def.is_some()).or(drawn.def.as_ref()).map_or(&nothing, Arc::as_ref);
        let who = |key: &str| drawn.who(&["settings", key]).unwrap_or(Who::Type);
        let guessed = part.map(|part| &self.guessed[&Arc::as_ptr(&part.def)]);
        let is_invented = |key: &str| d.flag("placeholder_values") || guessed.is_some_and(|guessed| guessed.contains(&format!("settings.{key}")));
        let is_assembly = self.model.assemblies.contains_key(path);
        let settings = part.map_or(&drawn.settings, |part| &part.settings);
        let way = part.and_then(|part| part.way.as_deref());
        let ports = match part {
            Some(part) => self.list(150, part.ports.keys(), |name| self.port(name, path, part, name, false)),
            None if is_assembly => self.list(150, d.map("ports").keys(), |name| self.handed_on(path, name)),
            None => json!([]),
        };
        json!({
            "path": self.text(path),
            "label": self.maybe(written.str("label")),
            "kind": match part {
                Some(_) if written.str("type") == Some("unknown") => "unknown",
                Some(_) => "component",
                None if is_assembly => "assembly",
                None => "not-found",
            },
            "type": self.text(written.text("type")),
            "type_name": self.maybe(d.str("name")),
            "summary": self.maybe(d.str("summary")),
            "inside": self.maybe(drawn.inside.as_deref()),
            "body": self.maybe(written.str("body").map(|body| in_scope(drawn.inside.as_deref(), body)).as_deref()),
            "copy_of": drawn.copy_of.as_ref().map(|(counted, number)| json!({ "path": self.text(counted), "number": as_number(&Value::Int(*number)) })),
            "way": self.way(way, d),
            "realism": self.realism(way, d),
            "invented": d.flag("placeholder_values"),
            "settings": self.list(60, settings, |(key, value)| self.value(key, value, who(key), is_invented(key))),
            "ports": ports,
        })
    }

    fn link(&self, path: &str, drawn: &DrawnLink) -> Json {
        let nothing = Value::new_map();
        let (written, shape) = (&drawn.written, drawn.shape);
        let d = drawn.def.as_ref().map_or(&nothing, Arc::as_ref);
        let link = self.model.links.get(path);
        let writer = Who::writes_in(drawn.inside.as_deref());
        let media: Vec<&str> = if shape == "service" { d.map("sides").values().flat_map(|side| side.strings("joins")).collect() } else { d.strings("joins") };
        let joined: HashSet<(&str, &str)> = link.into_iter().flat_map(|link| &link.ends).map(|end| (end.part.as_str(), end.port.as_str())).collect();
        let way = link.and_then(|link| link.way.as_deref());
        json!({
            "path": self.text(path),
            "label": self.maybe(written.str("label")),
            "shape": shape,
            "class": self.class_of(&media),
            "type": self.text(written.text(shape)),
            "type_name": self.maybe(d.str("name")),
            "summary": self.maybe(d.str("summary")),
            "inside": self.maybe(drawn.inside.as_deref()),
            "way": self.way(way, d),
            "realism": self.realism(way, d),
            "invented": d.flag("placeholder_values"),
            "settings": self.list(60, link.map(|link| values_of(link, drawn, writer, self.model)).unwrap_or_default(), |(name, value, who)| {
                self.value(&name, value, who, d.flag("placeholder_values"))
            }),
            "ends": self.list(50, &drawn.ends, |end| json!({
                "part": self.text(&end.part),
                "port": self.text(&end.port),
                "side": self.maybe(end.side.as_deref()),
                "fits": joined.contains(&(end.part.as_str(), end.port.as_str())),
            })),
            "lost_ends": self.list(3, &drawn.lost, |name| self.text(name)),
        })
    }

    /// The one class of all port types with these media. Nothing if there are several.
    fn class_of(&self, media: &[&str]) -> Option<&str> {
        let types = self.model.checker.vocab.map("types").values().filter(|t| media.contains(&t.text("medium")));
        let classes: HashSet<&str> = types.flat_map(|t| t.str("class").into_iter().chain(t.strings("class"))).collect();
        if classes.len() == 1 { classes.into_iter().next() } else { None }
    }

    fn body(&self, path: &str, body: &Body) -> Json {
        let by = self.model.motion(body);
        let is_said = body.motion != Motion::Free || matches!(self.model.moved_by.get(&body.prefix), Some(Some(Motion::Fixed | Motion::By(_))));
        let inside = body.prefix.strip_suffix('/');
        json!({
            "path": self.text(path),
            "inside": self.maybe(inside),
            "motion": if !is_said { "not-said" } else if by.is_some() { "moved" } else { "fixed" },
            "moved_by": self.maybe(by.as_deref()),
            "attached_to": self.maybe(body.facts.str("attached_to").map(|body| in_scope(inside, body)).as_deref()),
        })
    }

    /// The places that a person chose for the things in `group` of the layout file. `is_drawn` leaves out the others.
    fn places(&self, layout: Option<&Value>, group: &str, is_drawn: impl Fn(&str) -> bool) -> Json {
        let chosen = layout.into_iter().flat_map(|layout| layout.map(group)).filter(|(name, _)| is_drawn(name));
        let known = chosen.filter_map(|(name, facts)| match facts.list("at") {
            [x, y] => Some((name, as_number(x)?, as_number(y)?)),
            _ => None,
        });
        self.list(60, known, |(name, x, y)| json!({ "path": self.text(name), "x": x, "y": y }))
    }

    /// The whole system view. Nothing if it is too large.
    fn system(&self, file: &str, project: &Value, layout: Option<&Value>) -> Option<Json> {
        let drawing = self.drawing;
        let names = |group: &str| self.list(3, project.map(group).keys(), |name| self.text(name));
        let view = json!({
            "form": "system-view-1",
            "readable": true,
            "project": { "name": self.text(project.text("name")), "description": self.maybe(project.str("description")), "file": self.text(file) },
            "parts": self.list(210, &drawing.parts, |(path, part)| self.part(path, part)),
            "links": self.list(210, &drawing.links, |(path, link)| self.link(path, link)),
            "bodies": self.list(80, &self.model.bodies, |(path, body)| self.body(path, body)),
            "variants": names("variants"),
            "scenarios": names("scenarios"),
            "layout": {
                "parts": self.places(layout, "components", |name| drawing.parts.contains_key(name)),
                "links": self.places(layout, "links", |name| drawing.links.contains_key(name)),
            },
        });
        (!self.is_full()).then_some(view)
    }
}

/// The realism labels of one way to run, as the system view has them. Null if there are none.
pub(crate) fn realism(way: Option<&str>, d: &Value) -> Json {
    let Some(way) = way.and_then(|name| d.map("ways").get(name)) else { return Json::Null };
    let Some(modelled) = way.get("modelled") else { return Json::Null };
    let used: Vec<&str> = modelled.as_map().map_or_else(|| vec![way.text("modelled")], |aspects| aspects.values().filter_map(Value::as_str).collect());
    let from_low: Vec<&String> = REALISM.map("levels").keys().filter(|level| used.contains(&level.as_str())).collect();
    let (Some(lowest), Some(highest)) = (from_low.first(), from_low.last()) else { return Json::Null };
    let aspects = REALISM.map("aspects").keys().filter_map(|name| Some(json!({ "name": name, "level": modelled.str(name)? })));
    json!({
        "lowest": lowest,
        "highest": highest,
        "aspects": aspects.collect::<Vec<_>>(),
        "checked": way.str("checked").unwrap_or("not-checked"),
        "not_modelled": way.list("not_modelled").iter().map(as_text).collect::<Vec<_>>(),
    })
}

/// A name in an assembly, with the path of the assembly in front.
fn in_scope(assembly: Option<&str>, name: &str) -> String {
    assembly.map_or_else(|| name.to_string(), |assembly| format!("{assembly}/{name}"))
}

/// All values of a link: its settings, its common faults, those of single directions, and what the user meant.
fn values_of<'l>(link: &'l Link, drawn: &'l DrawnLink, writer: Who, model: &'l Model) -> Vec<(String, &'l Value, Who)> {
    let changed = |group: &str, key: &str| who_changed(&drawn.changed, group, key);
    let mut out = Vec::new();
    for (key, value) in &link.settings {
        let written = if drawn.written.map("settings").contains_key(key) { writer } else { Who::Type };
        out.push((key.clone(), value, changed("", key).unwrap_or(written)));
    }
    for key in model.checker.vocab.map("conditions").keys() {
        if let Some(value) = link.conditions.get(key) {
            out.push((key.clone(), value, changed("", key).unwrap_or(writer)));
        } else if let Some(value) = link.def.map("conditions").get(key).and_then(|facts| facts.get("default")) {
            out.push((key.clone(), value, Who::Type));
        }
    }
    for (sender, values) in &link.from {
        out.extend(values.as_map().into_iter().flatten().map(|(key, value)| (format!("from.{sender}.{key}"), value, changed(sender, key).unwrap_or(writer))));
    }
    out.extend(link.intended.iter().map(|(key, value)| (format!("intended.{key}"), value, writer)));
    out
}

/// The system view of a project that could not be read or written out.
fn unreadable(file: &str) -> Json {
    json!({
        "form": "system-view-1", "readable": false, "project": { "name": null, "description": null, "file": file },
        "parts": [], "links": [], "bodies": [], "variants": [], "scenarios": [], "layout": { "parts": [], "links": [] },
    })
}

/// A project as a program draws it: the system, and what the checker found.
pub struct View {
    file: String,
    system: Json,
    report: Report,
    /// `values-1` and `files-1`, written out.
    values: String,
    files: Json,
}

/// The names of the things in a system view, to find out whether something is there.
struct Drawn<'v> {
    /// The parts, each with its ports.
    parts: HashMap<&'v str, HashSet<&'v str>>,
    links: HashSet<&'v str>,
    bodies: HashSet<&'v str>,
}

impl View {
    /// What the checker found, in the order in which it was found.
    pub fn report(&self) -> &Report {
        &self.report
    }

    /// Write `{"view": ..., "findings": ..., "values": ..., "files": ...}` and one line break.
    pub fn write(&self, out: &mut impl Write) -> io::Result<()> {
        write!(out, "{{\"view\":{},\"findings\":{{\"form\":\"findings-1\",\"file\":{},\"counts\":{{", self.system, Json::from(self.file.as_str()))?;
        for (n, level) in LEVELS.into_iter().enumerate() {
            write!(out, "{}\"{level}\":{}", if n > 0 { "," } else { "" }, self.report.count(level))?;
        }
        out.write_all(b"},\"findings\":[")?;
        let drawn = self.drawn();
        // One at a time, because there can be a million.
        for (n, finding) in self.report.items().iter().enumerate() {
            write!(out, "{}{}", if n > 0 { "," } else { "" }, drawn.finding(finding))?;
        }
        writeln!(out, "]}},\"values\":{},\"files\":{}}}", self.values, self.files)
    }

    fn drawn(&self) -> Drawn<'_> {
        let things = |of: &str| self.system[of].as_array().map_or(&[][..], Vec::as_slice);
        Drawn {
            parts: things("parts")
                .iter()
                .map(|part| (part["path"].as_str().unwrap_or(""), part["ports"].as_array().into_iter().flatten().filter_map(|p| p["name"].as_str()).collect()))
                .collect(),
            links: things("links").iter().filter_map(|link| link["path"].as_str()).collect(),
            bodies: things("bodies").iter().filter_map(|body| body["path"].as_str()).collect(),
        }
    }
}

impl Drawn<'_> {
    fn finding(&self, finding: &Finding) -> Json {
        let At { file, line, variant, place, on } = &finding.at;
        json!({
            "level": finding.level.as_str(),
            "rule": finding.rule,
            "text": finding.message,
            "file": file.as_deref(),
            "line": line,
            "variant": variant.as_deref(),
            "place": place,
            "on": self.on(on.as_deref()),
        })
    }

    /// The thing on the map. It must be there: for a port that does not exist, its part is named.
    fn on(&self, on: Option<&On>) -> Json {
        let (kind, path) = match on {
            Some(On::Port(part, port)) if self.parts.get(part.as_str()).is_some_and(|ports| ports.contains(port.as_str())) => ("port", format!("{part}.{port}")),
            Some(On::Port(part, _) | On::Part(part)) if self.parts.contains_key(part.as_str()) => ("part", part.clone()),
            // Parts and links share their names, and a path does not say which one it means.
            Some(On::Link(link) | On::Part(link) | On::Port(link, _)) if self.links.contains(link.as_str()) => ("link", link.clone()),
            Some(On::Body(body)) if self.bodies.contains(body.as_str()) => ("body", body.clone()),
            _ => ("project", String::new()),
        };
        json!({ "kind": kind, "path": path })
    }
}

/// The fingerprint of a file: sha256 over its bytes.
// To be replaced by the function of mm-format that the text editor brings.
fn fingerprint(bytes: &[u8]) -> String {
    let mut out = "sha256:".to_string();
    for byte in Sha256::digest(bytes) {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// The files of a project while a question about it is answered.
pub(crate) struct Held {
    /// `files-1`.
    pub files: Json,
    paths: Vec<PathBuf>,
}

impl Checker {
    /// Read the files of the project once, so that the whole answer is about the same bytes as the fingerprints.
    pub(crate) fn hold(&mut self, path: &Path) -> Held {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let layout = name.strip_suffix(".yaml").map(|name| format!("{name}.layout.yaml"));
        let (mut files, mut paths) = (serde_json::Map::new(), Vec::new());
        for name in std::iter::once(name.clone()).chain(layout) {
            let file = path.with_file_name(&name);
            // A symbolic link may lead out of the folder. Whether it can be used is the question of its rule, so it stays as it is.
            let bytes = if self.look(&file).is_some_and(|is_link| !is_link || file == path) { self.bytes(&file).ok() } else { None };
            files.insert(name, bytes.as_deref().map(fingerprint).into());
            if let Some(bytes) = bytes.filter(|_| !self.is_instead(&file)) {
                self.read_instead(&file, Some(bytes));
                paths.push(file);
            }
        }
        Held { files: json!({ "form": "files-1", "files": files }), paths }
    }

    pub(crate) fn release(&mut self, held: &Held) {
        for path in &held.paths {
            self.read_from_disk(path);
        }
    }

    /// Check the project in `path`, a project file or a folder with a `project.yaml`, and write it out for a program that draws it.
    ///
    /// A project with errors, or one that cannot be read, has a view too. The error is a plain sentence:
    /// there is no such file, or it holds something else than a project.
    pub fn view(&mut self, path: &Path) -> Result<View, String> {
        let path = self.project_file(path)?;
        let held = self.hold(&path);
        let view = self.view_of(&path, &held);
        self.release(&held);
        view
    }

    fn view_of(&mut self, path: &Path, held: &Held) -> Result<View, String> {
        let file = self.show(path);
        let mut report = Report::new();
        let (mut system, mut values) = (None, no_values());
        let data = self.read(path, &mut report).map(|(data, _)| data);
        if let Some(project) = data.filter(|data| is_in_part_folder(path) || self.has_kind_of_its_name(path, data, &mut report)) {
            if project.text("kind") != "project" {
                return Err(format!("{file} is a file of kind {}, not a project", project.text("kind")));
            }
            if let Some((mut model, layout)) = self.check_project(path, &project, true, &mut report) {
                let mut drawing = model.drawing.take().unwrap_or_default();
                drawing.know_copies(&project);
                system = Pen::new(&model, &drawing).system(&file, &project, layout.as_ref());
                if system.is_some() {
                    values = model.checker.values_of(&model, &drawing, &project);
                } else {
                    let message = format!("the drawing of this system needs more than {} MiB when every assembly and every count is written out", MAX_VIEW / 1024 / 1024);
                    report.error("too-large", At::file(&file), message);
                }
            }
        }
        Ok(View { system: system.unwrap_or_else(|| unreadable(&file)), file, report, values, files: held.files.clone() })
    }
}
