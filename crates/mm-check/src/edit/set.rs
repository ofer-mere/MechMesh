//! `set` and `unset`: one value of one thing.

use super::names::{Spot, exists, spot, steps};
use super::scene::{Scene, value_at};
use super::typed::{read, readings};
use super::{Kind, Line, Plan, Refusal, Stop, Thing};
use crate::model::Model;
use crate::offer::Field;
use crate::values_out::{self, path_of};
use crate::view::Drawing;
use crate::wiring::split_port;
use mm_format::Step;
use mm_format::edit::Change;
use mm_types::Value;
use serde::Deserialize;
use serde_json::Value as Json;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Set {
    on: Thing,
    key: Vec<String>,
    typed: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Unset {
    on: Thing,
    key: Vec<String>,
}

fn cannot(why: impl Into<String>) -> Refusal {
    Refusal::new("cannot-set", why)
}

/// The thing as a person names it at the beginning of a sentence.
fn called(on: &Thing) -> String {
    if on.kind == Kind::Project { "the project".to_string() } else { on.path.clone() }
}

fn title(verb: &str, on: &Thing, key: &[String]) -> String {
    let last = key.last().map_or("", String::as_str);
    if on.kind == Kind::Project { format!("{verb} {last}") } else { format!("{verb} {last} of {}", on.path) }
}

/// A value of a port can also be named at its part: `["ports", "uart", "baud"]`.
fn at_the_port(on: &Thing, key: &[String]) -> Result<(Thing, Vec<String>), Refusal> {
    if key.is_empty() || key.iter().any(String::is_empty) {
        return Err(cannot("a key has at least one name, and no name is empty"));
    }
    Ok(match key {
        [ports, port, rest @ ..] if on.kind == Kind::Part && ports == "ports" && !rest.is_empty() => {
            (Thing { kind: Kind::Port, path: format!("{}.{port}", on.path) }, rest.to_vec())
        }
        _ => (on.clone(), key.to_vec()),
    })
}

/// The places where the project file can hold this value. The first one is for a new value.
fn places(project: &Value, on: &Thing, key: &[String]) -> Result<Vec<Vec<Step>>, Refusal> {
    let key_steps = || key.iter().map(|word| Step::from(word.as_str())).collect::<Vec<_>>();
    let port = split_port(&on.path).1;
    let of_part = |at: Vec<Step>| match on.kind {
        Kind::Port => {
            // A port that the project makes itself has its values where it is made.
            let made = [at.clone(), steps(&["has_ports", port])].concat();
            let own = [at, steps(&["ports", port]), key_steps()].concat();
            if value_at(project, &made).is_none() {
                vec![own]
            } else if value_at(project, &own).is_some() {
                vec![own, [made, key_steps()].concat()]
            } else {
                vec![[made, key_steps()].concat(), own]
            }
        }
        _ => vec![[at, key_steps()].concat()],
    };
    Ok(match spot(project, on)? {
        Spot::Entry(at) | Spot::Copy { own: at, .. } => of_part(at),
        Spot::Inside { outer, .. } => {
            let at = match *outer {
                Spot::Entry(at) | Spot::Copy { own: at, .. } => at,
                Spot::Inside { .. } => Vec::new(),
            };
            let rest = on.path.split_once('/').map_or("", |(_, rest)| rest);
            let inner = values_out::Thing { kind: on.kind.as_str(), path: rest.to_string() };
            vec![[at, steps(&["set", &path_of(&inner, key)])].concat()]
        }
    })
}

/// What the system says about a value, before it is written.
enum Known {
    /// Its field, and what the variants say about it.
    Field(Box<Field>, Vec<String>),
    /// The app has no field for this key. The schema decides.
    NoField,
}

fn know(model: &Model, drawing: &Drawing, project: &Value, on: &Thing, key: &[String]) -> Result<Known, Refusal> {
    if on.kind == Kind::Port || on.path.contains('/') {
        exists(model, on)?;
    }
    // The same answer that a panel gets, so that `set` keeps its promise `can_set`.
    let values: Json = serde_json::from_str(&model.checker.values_of(model, drawing, project)).unwrap_or_default();
    if values["complete"] != true {
        return Err(cannot("this system is too large to look for the value. Change it in a text editor"));
    }
    let list = |of: &'_ Json| of.as_array().cloned().unwrap_or_default();
    let thing = list(&values["things"]).into_iter().find(|thing| thing["on"]["kind"] == on.kind.as_str() && thing["on"]["path"] == on.path.as_str()).unwrap_or_default();
    let line =
        list(&thing["values"]).into_iter().find(|line| line["key"].as_array().is_some_and(|words| words.iter().map(Json::as_str).eq(key.iter().map(|word| Some(word.as_str())))));
    if let Some(why) = line.as_ref().and_then(|line| line["why_not"].as_str()) {
        return Err(cannot(format!("{} of {} cannot be set. {why}", key.join("."), called(on))));
    }

    let checker = model.checker;
    let general = checker.general_fields(&model.libraries);
    let type_ = thing["type"].as_str().and_then(|type_| type_.split_once('/'));
    let d = type_.and_then(|(alias, id)| model.libraries.get(alias)?.defs.get(id));
    let own = match (on.kind, d) {
        (Kind::Part, Some(d)) => checker.part_fields(d),
        (Kind::Link, Some(d)) => checker.link_fields(d),
        _ => Vec::new(),
    };
    let of_kind = match on.kind {
        Kind::Project => general.project,
        Kind::Body => general.body,
        Kind::Part => general.part,
        Kind::Port => general.port,
        Kind::Link => general.link,
    };
    let is_it = |field: &Field| field.key.len() == key.len() && field.key.iter().zip(key).all(|(f, k)| f == "*" || f == k);
    let field = own.into_iter().chain(of_kind).find(is_it);
    match (line, field) {
        (Some(line), Some(field)) => {
            let text = |of: &Json| of.as_str().unwrap_or("").to_string();
            let variants = list(&line["variants"]).iter().map(|v| format!("The variant {} still sets it to {}.", text(&v["variant"]), text(&v["text"]))).collect();
            Ok(Known::Field(Box::new(field), variants))
        }
        (Some(_), None) => Ok(Known::NoField),
        (None, field) => {
            let is_setting = key[0] == "settings" && d.is_some();
            let is_condition = on.kind == Kind::Link && (key[0] == "from" || checker.vocab.map("conditions").contains_key(&key[0]));
            let is_of_other_ports = on.kind == Kind::Port && checker.vocab.map("port_settings").contains_key(&key[0]);
            if field.is_some() || is_setting || is_condition || is_of_other_ports || on.path.contains('/') {
                return Err(cannot(format!("{} has no '{}'", with_type(model, on), key.join("."))));
            }
            Ok(Known::NoField)
        }
    }
}

/// `a port of type uart`, or the name.
fn with_type(model: &Model, on: &Thing) -> String {
    let (part, port) = split_port(&on.path);
    let first = model.groups.get(part).and_then(|copies| copies.first()).map_or(part, String::as_str);
    match model.parts.get(first).and_then(|part| part.ports.get(port)).filter(|_| on.kind == Kind::Port) {
        Some(port) => format!("a port of type {}", port.text("type")),
        None => called(on),
    }
}

impl Set {
    pub(super) fn plan(&self, scene: &mut Scene) -> Result<Plan, Stop> {
        let (on, key) = at_the_port(&self.on, &self.key)?;
        let at = places(&scene.project.data, &on, &key)?.swap_remove(0);
        let known = scene.system(|model, drawing, project| know(model, drawing, project, &on, &key))??;
        if on.kind == Kind::Link && key == ["type"] {
            return self.change_type(&on, scene);
        }
        let (value, mut notes) = match known {
            Known::Field(field, variants) => (read(&self.typed, &field), variants),
            Known::NoField => {
                let value = readings(&self.typed).into_iter().find(|value| scene.is_allowed(&at, value));
                let why = || cannot(format!("'{}' of {} cannot be '{}': the project file has no such value there", key.join("."), called(&on), self.typed));
                (value.ok_or_else(why)?, Vec::new())
            }
        };
        notes.extend(keep_their_own(&scene.project.data, &on, &key));
        Ok(Plan { title: title("Change", &on, &key), notes, project: vec![Change::Put { at, value }], ..Plan::default() })
    }

    /// The type of a link stands behind the word for its shape.
    fn change_type(&self, on: &Thing, scene: &mut Scene) -> Result<Plan, Stop> {
        let at = super::names::entry(&scene.project.data, on, "change")?;
        let type_ = self.typed.trim();
        let (alias, id) = type_.split_once('/').unwrap_or(("", type_));
        let shape = scene.system(|model, _, _| {
            let d = model.libraries.get(alias).and_then(|library| library.defs.get(id)).filter(|d| d.text("kind") == "link");
            d.map(|d| d.text("shape").to_string())
        })?;
        let shape = shape.ok_or_else(|| cannot(format!("there is no type of link '{type_}'")))?;
        let link = value_at(&scene.project.data, &at).unwrap_or(&Value::Bool(false));
        let Some(old) = crate::wiring::SHAPES.into_iter().find(|shape| link.has(shape)) else { return Err(cannot(format!("{} has no type", on.path)).into()) };
        if (old == "service") != (shape == "service") {
            let why = format!("{} is a {old}, and {type_} is a {shape}. A service lists its ports by side, so remove the link and connect the ports again", on.path);
            return Err(cannot(why).into());
        }
        if shape == "cable" && link.list("ports").len() != 2 {
            return Err(cannot(format!("a cable joins two ports, and {} has {}", on.path, link.list("ports").len())).into());
        }
        let place = [at, steps(&[old])].concat();
        let mut project = vec![Change::Put { at: place.clone(), value: Value::from(type_) }];
        if old != shape {
            project.push(Change::RenameKey { at: place, name: shape });
        }
        Ok(Plan { title: format!("Change type of {}", on.path), project, ..Plan::default() })
    }
}

/// The copies that have a value of their own, when the value of all copies changes.
fn keep_their_own(project: &Value, on: &Thing, key: &[String]) -> Option<String> {
    let (part, port) = if on.kind == Kind::Port { split_port(&on.path) } else { (on.path.as_str(), "") };
    let copies = project.map("components").get(part).filter(|_| matches!(on.kind, Kind::Part | Kind::Port))?.map("copies");
    let mut words: Vec<&str> = if on.kind == Kind::Port { vec!["ports", port] } else { Vec::new() };
    words.extend(key.iter().map(String::as_str));
    let own: Vec<&str> = copies.iter().filter(|(_, copy)| value_at(copy, &steps(&words)).is_some()).map(|(name, _)| name.as_str()).collect();
    let verb = if own.len() == 1 { "has a value of its own and keeps it" } else { "have values of their own and keep them" };
    (!own.is_empty()).then(|| format!("{} {verb}.", own.join(", ")))
}

impl Unset {
    pub(super) fn plan(&self, scene: &mut Scene) -> Result<Plan, Stop> {
        let (on, key) = at_the_port(&self.on, &self.key)?;
        let project = &scene.project.data;
        let there = places(project, &on, &key)?.into_iter().find(|at| value_at(project, at).is_some());
        let Some(at) = there else {
            let why = if on.kind == Kind::Link && key == ["type"] { "It must have one" } else { "So there is nothing to take out" };
            return Err(cannot(format!("the project file has no '{}' for {}. {why}", key.join("."), called(&on))).into());
        };
        let all = scene.with_empty_parents(project, "project", vec![at.clone()]);
        if all[..] == [at.clone()] && !scene.can_do_without(project, "project", &at) {
            return Err(cannot(format!("'{}' of {} must be there", key.join("."), called(&on))).into());
        }
        let gone = all.iter().filter(|other| **other != at).map(|at| emptied(&scene.project, at)).collect();
        let project = all.into_iter().map(|at| Change::Remove { at }).collect();
        Ok(Plan { title: title("Set back", &on, &key), project, gone, ..Plan::default() })
    }
}

/// The line about something that went because nothing is left in it.
pub(super) fn emptied(open: &super::scene::Open, at: &[Step]) -> Line {
    Line { file: open.name.clone(), line: open.line(at), text: format!("nothing is left in {}", super::scene::shown(at)) }
}
