//! From a thing to its place in the project file, and names that are free.

use super::{Kind, Refusal, Thing};
use crate::model::{Model, RESERVED_TOP};
use crate::wiring::split_port;
use mm_format::Step;
use mm_types::Value;

/// Where a part, a link or a body stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Spot {
    /// An entry of the project file. For a counted part: all copies.
    Entry(Vec<Step>),
    /// One copy of a counted part. `own` is the place of what counts for it alone.
    Copy { counted: String, own: Vec<Step> },
    /// Inside an assembly. `outer` is the outermost one, and `rest` is the path from there.
    Inside { outer: Box<Spot>, name: String, rest: String },
}

pub(super) fn steps(words: &[&str]) -> Vec<Step> {
    words.iter().map(|word| Step::from(*word)).collect()
}

/// `3` for `wheel3`, if `wheel` has at least three copies.
pub(super) fn copy_of<'n>(project: &Value, name: &'n str) -> Option<(&'n str, i128)> {
    project.map("components").iter().find_map(|(counted, part)| {
        let count = part.get("count")?.as_int()?;
        let number = name.strip_prefix(counted.as_str())?;
        let index: i128 = number.parse().ok().filter(|n: &i128| n.to_string() == number)?;
        (1..=count).contains(&index).then(|| (&name[..counted.len()], index))
    })
}

/// The format allows no more. An operation before may have put a larger number there, and it is refused at the end.
pub(super) const MOST_COPIES: i128 = 1000;

/// The names of the copies of a counted part. Nothing for any other one.
pub(super) fn copies(project: &Value, name: &str) -> Vec<String> {
    let count = project.map("components").get(name).and_then(|part| part.get("count")?.as_int()).unwrap_or(0).min(MOST_COPIES);
    (1..=count).map(|n| format!("{name}{n}")).collect()
}

/// All parts of the project that a drawing has a box for: each copy, and not the counted name.
pub(super) fn boxes(project: &Value) -> Vec<String> {
    let of = |(name, part): (&String, &Value)| if part.has("count") { copies(project, name) } else { vec![name.clone()] };
    project.map("components").iter().flat_map(of).collect()
}

pub(super) fn no_such(kind: &str, name: &str) -> Refusal {
    Refusal::new("no-such-thing", format!("there is no {kind} '{name}'"))
}

/// What the libraries of the project say about this type: `lib/gps-receiver`.
pub(super) fn definition<'m>(model: &'m Model, type_: &str) -> Option<&'m Value> {
    let (alias, id) = type_.split_once('/')?;
    model.libraries.get(alias)?.defs.get(id).map(|d| &**d)
}

/// `what` is `part type` or `type of link`.
pub(super) fn no_such_type(model: &Model, project: &Value, what: &str, type_: &str) -> Refusal {
    let alias = type_.split_once('/').map_or("", |(alias, _)| alias);
    let more = match model.libraries.get(alias) {
        None => format!("The project has the libraries {}", project.map("libraries").keys().cloned().collect::<Vec<_>>().join(", ")),
        Some(library) => {
            let folder = model.checker.show_folder(&library.folder);
            let is = if library.defs.is_empty() { format!("No library was found in {folder}") } else { format!("The library was read from {folder}") };
            if project.map("libraries").get(alias).and_then(Value::as_str) == Some("core") {
                format!(
                    "{is}. To use the core library from elsewhere, start mechmesh in the folder of the MechMesh repository, set MECHMESH_CORE to its folder 'library', or give that folder with --core"
                )
            } else {
                is
            }
        }
    };
    Refusal::new("no-such-thing", format!("there is no {what} '{type_}'. {more}"))
}

/// Where this thing stands. A port has the place of its part.
pub(super) fn spot(project: &Value, thing: &Thing) -> Result<Spot, Refusal> {
    let name = if thing.kind == Kind::Port { split_port(&thing.path).0 } else { &thing.path };
    if let Some((outer, rest)) = name.split_once('/') {
        let place = part_spot(project, outer).ok_or_else(|| no_such("part", outer))?;
        return Ok(Spot::Inside { outer: Box::new(place), name: outer.to_string(), rest: rest.to_string() });
    }
    let entry = |group: &str| project.map(group).contains_key(name).then(|| Spot::Entry(steps(&[group, name])));
    match thing.kind {
        Kind::Project => Some(Spot::Entry(Vec::new())),
        Kind::Part | Kind::Port => part_spot(project, name),
        Kind::Link => entry("links"),
        Kind::Body => entry("bodies"),
    }
    .ok_or_else(|| no_such(if thing.kind == Kind::Port { "part" } else { thing.kind.as_str() }, name))
}

fn part_spot(project: &Value, name: &str) -> Option<Spot> {
    if project.map("components").contains_key(name) {
        return Some(Spot::Entry(steps(&["components", name])));
    }
    let (counted, _) = copy_of(project, name)?;
    Some(Spot::Copy { counted: counted.to_string(), own: steps(&["components", counted, "copies", name]) })
}

/// The entry of the project file that this thing is, for an operation on the whole thing. `verb`: what cannot be done to
/// something that has no entry, for example `remove`.
pub(super) fn entry(project: &Value, thing: &Thing, verb: &str) -> Result<Vec<Step>, Refusal> {
    match spot(project, thing)? {
        Spot::Entry(at) => Ok(at),
        Spot::Copy { counted, .. } => Err(one_copy(&thing.path, &counted)),
        Spot::Inside { name, .. } => Err(Refusal::new("inside-an-assembly", format!("'{}' is inside {name}. Only the file of that assembly can {verb} it", thing.path))),
    }
}

pub(super) fn one_copy(name: &str, counted: &str) -> Refusal {
    Refusal::new("one-copy", format!("'{name}' is one copy of '{counted}'. Take '{counted}' to change all copies"))
}

/// Is there such a thing in the system that is written out? For what the project file does not show, inside an assembly.
pub(super) fn exists(model: &Model, thing: &Thing) -> Result<(), Refusal> {
    let is_part = |name: &str| model.parts.contains_key(name) || model.assemblies.contains_key(name) || model.groups.contains_key(name);
    let path = thing.path.as_str();
    match thing.kind {
        Kind::Project => Ok(()),
        Kind::Part if is_part(path) => Ok(()),
        Kind::Link if model.links.contains_key(path) => Ok(()),
        Kind::Body if model.bodies.contains_key(path) => Ok(()),
        Kind::Port => {
            let (part, port) = split_port(path);
            // For a counted name its first copy stands: all copies have the same ports.
            let first = model.groups.get(part).and_then(|copies| copies.first()).map_or(part, String::as_str);
            let has = match (model.parts.get(first), model.assemblies.get(first)) {
                (Some(found), _) => found.ports.contains_key(port),
                (None, Some(ports)) => ports.iter().any(|name| name == port),
                (None, None) => return Err(no_such("part", part)),
            };
            if has { Ok(()) } else { Err(Refusal::new("no-such-thing", format!("{part} has no port '{port}'"))) }
        }
        kind => Err(no_such(kind.as_str(), path)),
    }
}

/// Does somebody have this name already? Parts, their copies and links share one list of names, and bodies have their own.
pub(super) fn is_taken(project: &Value, kind: Kind, name: &str) -> bool {
    if kind == Kind::Body {
        return project.map("bodies").contains_key(name);
    }
    let counted = project.map("components").contains_key(name) || copy_of(project, name).is_some();
    counted || project.map("links").contains_key(name) || RESERVED_TOP.contains(&name)
}

/// Can a copy of a part get this name? `old` are the names that the part and its copies have now.
pub(super) fn copy_name_is_free(project: &Value, kind: Kind, name: &str, old: &[String]) -> Result<(), Refusal> {
    if is_taken(project, kind, name) && !old.iter().any(|other| other == name) {
        return Err(Refusal::new("name-taken", format!("the name '{name}' is in use, and one copy would get it")));
    }
    Ok(())
}

const MOST_LETTERS: usize = 200;

/// Can a thing have this name?
pub(super) fn check_name(project: &Value, kind: Kind, name: &str) -> Result<(), Refusal> {
    // Nobody types such a name, and it makes every message unreadable.
    if name.chars().count() > MOST_LETTERS {
        return Err(Refusal::new("bad-name", format!("a name has at most {MOST_LETTERS} letters, and this one has {}", name.chars().count())));
    }
    let mut letters = name.chars();
    let is_name = letters.next().is_some_and(|c| c.is_ascii_lowercase()) && letters.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !is_name {
        return Err(Refusal::new("bad-name", format!("'{name}' is no name. Use lowercase letters, digits and underscores, and start with a letter")));
    }
    if name == Kind::Project.as_str() {
        return Err(Refusal::new("bad-name", "'project' stands for the project itself. Take another name"));
    }
    if kind != Kind::Body && RESERVED_TOP.contains(&name) {
        return Err(Refusal::new("bad-name", format!("'{name}' has a meaning of its own in a project file. Take another name")));
    }
    if is_taken(project, kind, name) { Err(Refusal::new("name-taken", format!("the name '{name}' is in use"))) } else { Ok(()) }
}

/// The name that was asked for, or a free one that is made from `wish`.
pub(super) fn new_name(project: &Value, kind: Kind, asked: Option<&str>, wish: &str) -> Result<String, Refusal> {
    if let Some(name) = asked {
        check_name(project, kind, name)?;
        return Ok(name.to_string());
    }
    let plain: String = wish.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    let plain = if plain.starts_with(|c: char| c.is_ascii_lowercase()) { plain } else { format!("{}_{plain}", kind.as_str()) };
    let more = (2..).map(|n| if plain.ends_with(|c: char| c.is_ascii_digit()) { format!("{plain}_{n}") } else { format!("{plain}{n}") });
    let is_free = |name: &String| check_name(project, kind, name).is_ok();
    Ok(std::iter::once(plain.clone()).chain(more).find(is_free).unwrap_or(plain))
}
