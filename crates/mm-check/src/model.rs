//! The whole system, with every assembly and every count written out.
//!
//! A project names assemblies, and `count` stands for several parts. The rules about what fits
//! together need the flat picture: each part, link and body once, with its final values.
//! This file builds that picture. `placing.rs` prepares one part,
//! `wiring.rs` adds the links, `paths.rs` changes single values,
//! and the other files check the result. Building needs `&mut self`; the checks only read.

use crate::checker::Checker;
use crate::library::Library;
use crate::place::{At, On, Thing};
use crate::placing::part_of_unknown_type;
use crate::ports::AllPortLists;
use crate::protocols::Protocols;
use crate::report::{Level, Report};
use crate::values::{Piece, map_weight, merge, pieces, weight};
use crate::view::Drawing;
use crate::wording::names_or_none;
use indexmap::{IndexMap, IndexSet};
use mm_types::{Decimal, Map, Value};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

/// The libraries that a file can use, by the names that it gives them.
pub type Libraries = IndexMap<String, Arc<Library>>;

/// So many parts and links can be in a system after every assembly and every count is written out. Assemblies count too.
const MAX_SYSTEM: usize = 100_000;
/// The values of the written out system can take about so many bytes.
const MAX_MEMORY: usize = 512 * 1024 * 1024;
/// So many assemblies can be inside each other.
pub(crate) const MAX_ASSEMBLIES: usize = 16;

/// Names with a meaning of their own at the top of a project.
pub(crate) const RESERVED_TOP: [&str; 3] = ["world", "bodies", "time"];

static NOTHING: LazyLock<Value> = LazyLock::new(Value::new_map);

/// Who moves a body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Motion {
    /// Nobody. It stands still, or rides on the body that it is attached to.
    Fixed,
    /// Only inside an assembly: the project says who.
    Free,
    /// The part with this name.
    By(String),
}

impl Motion {
    /// `fixed`, `free` or `{ by: name }`.
    pub(crate) fn read(value: &Value) -> Option<Motion> {
        match (value.as_str(), value.str("by")) {
            (Some("fixed"), _) => Some(Motion::Fixed),
            (Some("free"), _) => Some(Motion::Free),
            (_, Some(name)) => Some(Motion::By(name.to_string())),
            _ => None,
        }
    }
}

/// One component of the flat system.
#[derive(Clone, Debug)]
pub struct Part {
    /// Its definition, with the chosen version and the ports of the pin pool.
    pub def: Arc<Value>,
    /// Its settings, with the defaults of the definition.
    pub settings: Map,
    /// All ports by name, with the values of the project laid over those of the definition.
    /// `base` is the name under which the definition has the port.
    pub ports: Map,
    /// The name of the way to run it. `none` switches it off.
    pub way: Option<String>,
    /// What the user loads into it.
    pub run: Value,
    /// The full name of the body that carries it.
    pub body: Option<String>,
    /// The joint of that body that it drives or measures.
    pub joint: Option<String>,
    /// The named place on that body where it sits.
    pub frame: Option<String>,
    /// What it sends, if its way plays a list.
    pub stand_in: Value,
    /// The library of its definition. Nothing for a part of type `unknown`.
    pub library: Option<Arc<Library>>,
}

impl Part {
    /// The facts about the way in which this part runs. An empty map if there is no such way.
    pub fn way_facts(&self) -> &Value {
        self.way.as_ref().and_then(|way| self.def.map("ways").get(way)).unwrap_or(&NOTHING)
    }

    /// Whether this part computes motion: `nothing`, `one-body` or `many-bodies`.
    pub fn moves(&self) -> &str {
        self.way_facts().str("moves").unwrap_or("nothing")
    }

    /// Does it do anything in a run? Also without power: somebody can switch it on.
    pub(crate) fn runs(&self) -> bool {
        self.way.is_some() && !self.is_off()
    }

    /// Is it switched off in this project?
    pub fn is_off(&self) -> bool {
        self.way.as_deref() == Some("none")
    }
}

/// One port at the end of a link.
#[derive(Clone, Debug)]
pub struct End {
    /// The full name of the part.
    pub part: String,
    /// The name of its port.
    pub port: String,
    /// Only for a service: the side that this port joins.
    pub side: Option<String>,
}

/// One link of the flat system.
#[derive(Clone, Debug)]
pub struct Link {
    /// Its definition.
    pub def: Arc<Value>,
    /// `cable`, `bus`, `air` or `service`.
    pub shape: &'static str,
    /// The ports that it joins, in the order of the file.
    pub ends: Vec<End>,
    /// Common faults that hold for both directions, such as `loss`.
    pub conditions: Map,
    /// Its settings, with the defaults of the definition.
    pub settings: Map,
    /// The name of the way to run it.
    pub way: Option<String>,
    /// Common faults for single directions, by the sender.
    pub from: Map,
    /// The names that `from` may use.
    pub senders: Vec<String>,
    /// What the user meant the bus to use. Only for the checker.
    pub intended: Map,
    /// Do the ends stand in the order along the wire?
    pub in_order: bool,
    /// The library of its definition.
    pub library: Option<Arc<Library>>,
}

/// One body of the flat system.
#[derive(Clone, Debug)]
pub struct Body {
    /// Its facts as the file gives them.
    pub facts: Value,
    /// Who moves it, as the file says. A free body gets its answer from `moved_by`.
    pub motion: Motion,
    /// The assembly that it is in, with `/` at the end. Empty for the project itself.
    pub prefix: String,
}

/// The flat system.
pub struct Model<'a> {
    /// Units, vocabulary and libraries.
    pub(crate) checker: &'a Checker,
    /// The place for findings: the file, and the variant.
    pub(crate) at: At,
    /// The libraries of the project, by the name that it gives them.
    pub(crate) libraries: Libraries,
    /// The protocol names that the project can use.
    pub(crate) protocols: Protocols,
    /// This is an assembly file on its own. It has no world and no time.
    pub(crate) is_alone: bool,
    /// All parts by full name.
    pub parts: IndexMap<String, Part>,
    /// All links by full name.
    pub links: IndexMap<String, Link>,
    /// All bodies by full name.
    pub bodies: IndexMap<String, Body>,
    /// The names behind a name with a `count`.
    pub groups: IndexMap<String, Vec<String>>,
    /// The full names of the assemblies, and the ports that each one has.
    pub assemblies: IndexMap<String, Vec<String>>,
    /// The port of an assembly to the port inside it.
    pub(crate) exposed: IndexMap<String, String>,
    /// The parts and assemblies that are in the file, but could not be written out. The report says why.
    /// Nothing that only points at one of them is a second mistake.
    lost_parts: HashSet<String>,
    /// The links that could not be written out.
    lost_links: HashSet<String>,
    /// The links that name a port of something in `lost_parts`.
    pub(crate) cut_links: HashSet<String>,
    /// For each lost or cut link: the parts that it names. Data could pass there.
    pub(crate) open_links: Vec<Vec<String>>,
    /// The parts that a lost assembly names as what moves it.
    pub(crate) lost_movers: HashSet<String>,
    /// The prefix of each copy of a counted assembly, with the prefix as the file writes it: `robot1/` and `robot/`.
    written: HashMap<String, String>,
    /// The paths of values that `set` or a variant gives after the parts are written out.
    pub(crate) set_later: HashSet<String>,
    /// The settings of the clock.
    pub time: Map,
    /// The surroundings: place on Earth, sky, wind.
    pub world: Value,
    /// The data that the user expects to pass.
    pub flows: Map,
    /// Parts whose values are all invented.
    pub(crate) placeholders: Vec<String>,
    /// Who moves the free bodies of an assembly, by its prefix. Nothing if the file does not say it.
    pub(crate) moved_by: IndexMap<String, Option<Motion>>,
    /// Those of them where another assembly names the mover, and not the project.
    pub(crate) moved_from_inside: HashSet<String>,
    /// The assemblies that are being written out now, from the outside in.
    open: Vec<(PathBuf, String)>,
    /// The definitions with a version chosen, by the definition and the name of the version.
    pub(crate) versions: HashMap<(*const Value, String), Arc<Value>>,
    /// How many parts, assemblies and links there are, also those that are not written out yet.
    size: usize,
    /// About how many bytes the values take.
    memory: Cell<usize>,
    /// The system is too large. The report says so, and nothing more is written out.
    is_too_large: Cell<bool>,
    /// What is read from the lists of a port when one of its values changes, by the names of the part and the port.
    /// All variants of a project share this, because no variant can change such a list.
    pub(crate) port_lists: AllPortLists,
    /// What the project wrote, for a program that draws it. Nothing if nobody asked for it.
    pub(crate) drawing: Option<Drawing>,
}

/// What an inner call needs to know about the place that it writes out.
#[derive(Clone, Copy)]
struct Scope<'s> {
    prefix: &'s str,
    libraries: &'s Libraries,
    is_assembly: bool,
}

/// The names that `$(name)` can use in one definition.
#[derive(Clone, Copy)]
struct Known<'k> {
    values: &'k Map,
    /// The settings of the assembly. One without a value is known, but it has nothing to put in.
    settings: &'k Map,
}

impl<'a> Model<'a> {
    /// An empty system. `at` is the place for findings, and `libraries` are those of the project.
    pub fn new(checker: &'a Checker, at: At, libraries: Libraries, protocols: Protocols) -> Model<'a> {
        Model {
            checker,
            at,
            protocols,
            libraries,
            is_alone: false,
            parts: IndexMap::new(),
            links: IndexMap::new(),
            bodies: IndexMap::new(),
            groups: IndexMap::new(),
            assemblies: IndexMap::new(),
            exposed: IndexMap::new(),
            lost_parts: HashSet::new(),
            lost_links: HashSet::new(),
            cut_links: HashSet::new(),
            open_links: Vec::new(),
            lost_movers: HashSet::new(),
            written: HashMap::new(),
            set_later: HashSet::new(),
            time: Map::new(),
            world: Value::new_map(),
            flows: Map::new(),
            placeholders: Vec::new(),
            moved_by: IndexMap::new(),
            moved_from_inside: HashSet::new(),
            open: Vec::new(),
            versions: HashMap::new(),
            size: 0,
            memory: Cell::new(0),
            is_too_large: Cell::new(false),
            port_lists: Rc::default(),
            drawing: None,
        }
    }

    // ---- findings

    /// Report something about the thing called `name`.
    pub(crate) fn add_finding(&self, report: &mut Report, level: Level, rule: &str, at: Thing, message: impl Into<String>) {
        report.add(level, rule, self.at.thing(at), message);
    }

    /// The system is wrong here.
    pub(crate) fn error(&self, report: &mut Report, rule: &str, at: Thing, message: impl Into<String>) {
        self.add_finding(report, Level::Error, rule, at, message);
    }

    /// Probably a mistake, but it could be meant so.
    pub(crate) fn warning(&self, report: &mut Report, rule: &str, at: Thing, message: impl Into<String>) {
        self.add_finding(report, Level::Warning, rule, at, message);
    }

    /// Something could not be checked, because a fact is missing. Never counted as passed.
    pub(crate) fn note(&self, report: &mut Report, rule: &str, at: Thing, message: impl Into<String>) {
        self.add_finding(report, Level::NotChecked, rule, at, message);
    }

    // ---- what could not be written out

    /// Remember that this part or assembly is missing because of a mistake that was reported.
    fn lose_part(&mut self, prefix: &str, path: &str, written: &Value) {
        self.lost_parts.insert(path.to_string());
        let by = match written.get("motion").and_then(Motion::read) {
            Some(Motion::By(by)) => Some(format!("{prefix}{by}")),
            Some(Motion::Free) => match self.moved_by.get(prefix) {
                Some(Some(Motion::By(by))) => Some(by.clone()),
                _ => None,
            },
            _ => None,
        };
        self.lost_movers.extend(by);
    }

    /// Remember that this link is missing because of a mistake that was reported.
    pub(crate) fn lose_link(&mut self, path: &str) {
        self.lost_links.insert(path.to_string());
    }

    /// Is this the name of a part or assembly that is missing because of a mistake that was reported, or of something inside it?
    pub(crate) fn is_lost_part(&self, name: &str) -> bool {
        !self.lost_parts.is_empty() && (self.lost_parts.contains(name) || self.is_in_lost(name))
    }

    /// The same for a link.
    pub(crate) fn is_lost_link(&self, name: &str) -> bool {
        self.lost_links.contains(name) || !self.lost_parts.is_empty() && self.is_in_lost(name)
    }

    fn is_in_lost(&self, name: &str) -> bool {
        name.match_indices('/').any(|(end, _)| self.lost_parts.contains(&name[..end]))
    }

    /// Is a part or an assembly missing because of a mistake that was reported?
    pub(crate) fn has_lost_parts(&self) -> bool {
        !self.lost_parts.is_empty()
    }

    /// The name as the file writes it, for what stands there once: `robot/gps` for `robot1/gps`.
    pub(crate) fn as_written(&self, prefix: &str, name: &str) -> String {
        format!("{}{name}", self.written.get(prefix).map_or(prefix, String::as_str))
    }

    /// Does a path such as `robot/gps.uart.baud` lead to something that is missing because of a mistake that was reported?
    pub(crate) fn leads_to_lost(&self, path: &str) -> bool {
        let start = path.rfind('/').map_or(0, |slash| slash + 1);
        let name = path[start..].split_once('.').map_or(path, |(head, _)| &path[..start + head.len()]);
        self.is_lost_part(name) || self.is_lost_link(name)
    }

    // ---- limits

    /// Is the system so large that it was not written out to its end? Then no rule can look at it.
    pub(crate) fn is_too_large(&self) -> bool {
        self.is_too_large.get()
    }

    /// How many parts, assemblies and links the system has.
    pub(crate) fn size(&self) -> usize {
        self.size
    }

    /// Say once that the system is too large, and write out nothing more.
    pub(crate) fn stop(&self, report: &mut Report, at: Thing, message: impl Into<String>) {
        if !self.is_too_large.replace(true) {
            self.error(report, "too-large", at, message);
        }
    }

    /// Count the memory for something that will be written out. If there is too much, the system stops growing.
    pub(crate) fn charge(&self, report: &mut Report, at: Thing, bytes: usize) {
        self.memory.set(self.memory.get().saturating_add(bytes));
        if self.memory.get() > MAX_MEMORY {
            let message = format!("up to here the system needs more than {} MiB of memory when every assembly and every count is written out", MAX_MEMORY / 1024 / 1024);
            self.stop(report, at, message);
        }
    }

    // ---- values

    /// A quantity in base units, for a comparison.
    ///
    /// Nothing if it cannot be read. Such a value was reported where it is written, so the
    /// comparison leaves it out and the check goes on.
    pub(crate) fn number(&self, value: Option<&Value>, quantity: &str) -> Option<Decimal> {
        self.checker.units.parse(value?, quantity).ok()
    }

    /// Two quantities, the lowest and the highest.
    pub(crate) fn range(&self, value: Option<&Value>, quantity: &str) -> Option<(Decimal, Decimal)> {
        match value?.as_list()? {
            [low, high] => Some((self.number(Some(low), quantity)?, self.number(Some(high), quantity)?)),
            _ => None,
        }
    }

    /// The vocabulary entry for the type of a port.
    pub(crate) fn type_of(&self, port: &Value) -> &'a Value {
        self.checker.port_type(port.text("type")).unwrap_or(&NOTHING)
    }

    /// Can a port of this type have the setting `key`?
    pub(crate) fn has_setting(&self, port: &Value, key: &str) -> bool {
        self.type_of(port).strings("settings").contains(&key)
    }

    /// Check one value against its type and limits. `what` names it in the message.
    pub(crate) fn check_quantity(&self, report: &mut Report, at: Thing, what: &str, value: &Value, type_: &str, spec: Option<&Value>) {
        if let Err(e) = self.checker.check_value(value, type_, spec) {
            self.error(report, "bad-value", at, format!("{what}: {e}"));
        }
    }

    // ---- building

    /// The definition that `library/part` means.
    pub(crate) fn find<'l>(&self, reference: &str, libraries: &'l Libraries, at: Thing, report: &mut Report) -> Option<(&'l Arc<Value>, &'l Arc<Library>)> {
        let (alias, id) = reference.split_once('/').unwrap_or((reference, ""));
        let Some(library) = libraries.get(alias) else {
            // Without its `library.yaml`, nobody knows which libraries an assembly can use.
            if !libraries.get("this").is_some_and(|library| library.gaps.manifest) {
                self.error(report, "unknown-library", at, format!("'{alias}' is not in libraries"));
            }
            return None;
        };
        let Some(d) = library.defs.get(id) else {
            if !library.has_lost(id) {
                self.error(report, "unknown-type", at, format!("library '{alias}' has no '{id}'"));
            } else if self.is_alone {
                // Nobody sees the findings about the other file here.
                self.error(report, "unknown-type", at, format!("'{id}' of library '{alias}' could not be read. Check the library to see why"));
            }
            return None;
        };
        Some((d, library))
    }

    /// Put values in the place of `$(name)`. A text that is only `$(name)` becomes the value itself, also if that is no text.
    ///
    /// A short text can ask for a long value many times. So the memory is counted before each value is copied,
    /// and the result is empty once there is too much.
    fn substitute(&self, value: &Value, known: Known, at: Thing, report: &mut Report) -> Value {
        self.charge(report, at, weight(&Value::Bool(true)) + value.as_str().map_or(0, str::len));
        if self.is_too_large() {
            return Value::from("");
        }
        match value {
            Value::Map(m) => Value::Map(m.iter().map(|(k, v)| (k.clone(), self.substitute(v, known, at, report))).collect()),
            Value::List(l) => Value::List(l.iter().map(|v| self.substitute(v, known, at, report)).collect()),
            Value::Text(text) if text.contains("$(") => {
                let mut get = |wanted: &str| {
                    if let Some(value) = known.values.get(wanted) {
                        self.charge(report, at, weight(value));
                    }
                    if self.is_too_large() {
                        return Value::from("");
                    }
                    known.values.get(wanted).cloned().unwrap_or_else(|| {
                        let plain = "To write a plain $(, write $$(";
                        let message = match known.settings.get(wanted) {
                            Some(spec) if spec.flag("optional") || spec.flag("unknown") => Some(format!("$({wanted}): the setting has no value. {plain}")),
                            // The assembly was already told that it needs a value.
                            Some(_) => None,
                            None => Some(format!("$({wanted}) is not known here. Known: {}. {plain}", names_or_none(known.values.keys()))),
                        };
                        if let Some(message) = message {
                            self.error(report, "unknown-substitution", at, message);
                        }
                        Value::from("")
                    })
                };
                match &pieces(text)[..] {
                    [Piece::Name(name)] => get(name),
                    pieces => {
                        let mut out = String::new();
                        for piece in pieces {
                            match piece {
                                Piece::Plain(text) => out.push_str(text),
                                Piece::Escaped => out.push_str("$("),
                                Piece::Name(name) => out.push_str(&get(name).show()),
                            }
                        }
                        Value::Text(out)
                    }
                }
            }
            _ => value.clone(),
        }
    }

    /// Write out an assembly file on its own.
    pub(crate) fn add_assembly_file(&mut self, d: &Value, folder: PathBuf, values: &Map, report: &mut Report) {
        let libraries = self.libraries.clone();
        self.open.push((folder, d.text("id").to_string()));
        self.add(d, "", &libraries, values, report);
        self.open.pop();
    }

    /// Write out a project or an assembly definition. `prefix` is the path to it, with `/` at the end.
    pub(crate) fn add(&mut self, definition: &Value, prefix: &str, libraries: &Libraries, values: &Map, report: &mut Report) {
        let scope = Scope { prefix, libraries, is_assembly: definition.text("kind") == "assembly" };
        if !self.make_room(definition, prefix, report) {
            return;
        }
        let owners = self.claim_names(definition, prefix, report);
        self.add_bodies(definition, scope, values, report);
        let settings = definition.map("settings");
        for (name, c) in definition.map("components") {
            let count = c.get("count").and_then(Value::as_int);
            let copies: Vec<(String, Option<i128>)> = count.map_or_else(|| vec![(name.clone(), None)], |n| (1..=n).map(|i| (format!("{name}{i}"), Some(i))).collect());
            let changes = c.map("copies");
            let made: HashSet<&str> = if changes.is_empty() { HashSet::new() } else { copies.iter().map(|(copy, _)| copy.as_str()).collect() };
            for unknown in changes.keys().filter(|k| !made.contains(k.as_str())) {
                let (first, last) = (&copies[0].0, &copies[copies.len() - 1].0);
                self.error(
                    report,
                    "unknown-copy",
                    Thing::Place(&format!("{prefix}{name}"), Some(&On::Part(format!("{prefix}{first}")))),
                    format!("copies names '{unknown}', but the copies are {first} to {last}"),
                );
            }
            let mut common = c.as_map().cloned().unwrap_or_default();
            common.shift_remove("count");
            common.shift_remove("copies");
            let mut known = values.clone();
            for (copy, index) in &copies {
                if self.is_too_large() {
                    return;
                }
                // The first one with a name has it. A second one would replace the first, and a link could then lead to a port that is gone.
                if owners.get(copy) != Some(&name) {
                    continue;
                }
                let one = changes.get(copy).and_then(Value::as_map).map_or_else(|| common.clone(), |own| merge(&common, own));
                known.insert("name".to_string(), Value::from(copy.as_str()));
                if let Some(index) = index {
                    known.insert("index".to_string(), Value::Int(*index));
                }
                let one = self.substitute(&Value::Map(one), Known { values: &known, settings }, Thing::Part(&format!("{prefix}{copy}")), report);
                self.draw_part(prefix, copy, index.map(|index| (name.as_str(), index)), &one, libraries);
                self.add_component(scope, copy, name, &one, report);
                let path = format!("{prefix}{copy}");
                if !self.parts.contains_key(&path) && !self.assemblies.contains_key(&path) {
                    self.lose_part(prefix, &path, &one);
                }
            }
        }
        for (name, link) in definition.map("links") {
            if self.is_too_large() {
                return;
            }
            let link = self.substitute(link, Known { values, settings }, Thing::Link(&format!("{prefix}{name}")), report);
            self.add_link(prefix, name, &link, libraries, report);
        }
    }

    /// Count what this definition adds, before any of it is written out. Returns whether there is room for it.
    fn make_room(&mut self, definition: &Value, prefix: &str, report: &mut Report) -> bool {
        let mut names = 0usize;
        let links = definition.map("links").keys().map(|name| (name, 1));
        let count = |c: &Value| c.get("count").and_then(Value::as_int).map_or(1, |n| usize::try_from(n).unwrap_or(usize::MAX));
        for (name, count) in definition.map("components").iter().map(|(name, c)| (name, count(c))).chain(links) {
            self.size = self.size.saturating_add(count);
            // A name is kept in about four places, for example in the list of parts and in the list of copies.
            names = names.saturating_add(count.saturating_mul(4 * (prefix.len() + name.len() + 32)));
        }
        let place = prefix.strip_suffix('/').map_or(Thing::Place("components", None), Thing::Part);
        if self.size > MAX_SYSTEM {
            self.stop(report, place, format!("the system has more than {MAX_SYSTEM} parts and links when every assembly and every count is written out"));
        } else {
            self.charge(report, place, names);
        }
        !self.is_too_large()
    }

    /// Each name is used once, also the names of copies.
    /// Returns for each name the component that has it: the first one in the file.
    fn claim_names<'d>(&mut self, definition: &'d Value, prefix: &str, report: &mut Report) -> HashMap<String, &'d String> {
        let mut owners: HashMap<String, &String> = HashMap::new();
        let mut taken: IndexSet<String> = IndexSet::new();
        for group in ["components", "links"] {
            for (name, entry) in definition.map(group) {
                let full = format!("{prefix}{name}");
                let mut made = vec![name.clone()];
                if let Some(count) = entry.get("count").and_then(Value::as_int).filter(|_| group == "components") {
                    if name.ends_with(|c: char| c.is_ascii_digit()) {
                        self.error(report, "name-clash", Thing::Place(&full, Some(&On::Part(format!("{full}1")))), "a name with a count must not end in a digit");
                    }
                    let copies: Vec<String> = (1..=count).map(|i| format!("{name}{i}")).collect();
                    self.groups.insert(full, copies.iter().map(|copy| format!("{prefix}{copy}")).collect());
                    made.extend(copies);
                }
                for one in made {
                    let place = format!("{prefix}{one}");
                    let on = match group {
                        "links" => On::Link(place.clone()),
                        // The name behind the copies. The first copy stands for all.
                        _ if entry.has("count") && one == *name => On::Part(format!("{place}1")),
                        _ => On::Part(place.clone()),
                    };
                    let place = Thing::Place(&place, Some(&on));
                    if let Some(first) = owners.get(&one).filter(|_| group == "components") {
                        let who = |owner: &String| if *owner == one { format!("the component '{owner}'") } else { format!("a copy of '{owner}'") };
                        let message = format!("two components have this name: {} and {}. Only the first one is checked", who(first), who(name));
                        self.error(report, "name-clash", place, message);
                    } else if taken.contains(&one) || RESERVED_TOP.contains(&one.as_str()) {
                        self.error(report, "name-clash", place, "this name is used twice, or is reserved");
                    }
                    if group == "components" {
                        owners.entry(one.clone()).or_insert(name);
                    }
                    taken.insert(one);
                }
            }
        }
        owners
    }

    fn add_bodies(&mut self, definition: &Value, scope: Scope, values: &Map, report: &mut Report) {
        for (name, body) in definition.map("bodies") {
            let path = format!("{}{name}", scope.prefix);
            // The shape check allows nothing else, so a body without a readable motion cannot come here.
            let motion = body.get("motion").and_then(Motion::read).unwrap_or(Motion::Fixed);
            if motion == Motion::Free && !scope.is_assembly {
                self.error(report, "motion-source", Thing::Body(&path), "'free' is only for an assembly. Here write fixed, or by: the part that moves it");
            }
            let facts = self.substitute(body, Known { values, settings: definition.map("settings") }, Thing::Body(&path), report);
            self.bodies.insert(path, Body { facts, motion, prefix: scope.prefix.to_string() });
        }
    }

    /// `written` is the name in the file. For a part with a count it is not `name`.
    fn add_component(&mut self, scope: Scope, name: &str, written: &str, c: &Value, report: &mut Report) {
        let path = format!("{}{name}", scope.prefix);
        let type_ = c.text("type");
        let is_unknown = type_ == "unknown";
        let (mut d, home) = if is_unknown {
            for (port_name, port) in c.map("has_ports") {
                self.checker.check_port(&self.at.thing(Thing::Port(&path, port_name)), port, &self.protocols, report);
            }
            (Arc::new(part_of_unknown_type(c)), None)
        } else {
            // The file has the type once, so all copies have one finding: the report never holds the same one twice.
            let (counted, on) = (self.as_written(scope.prefix, written), On::Part(path.clone()));
            let Some((d, home)) = self.find(type_, scope.libraries, Thing::Place(&counted, Some(&on)), report) else {
                return;
            };
            (Arc::clone(d), Some(home.clone()))
        };
        let kind = d.text("kind").to_string();
        let motion = c.get("motion").and_then(Motion::read);
        if motion.is_some() && kind != "assembly" {
            self.error(report, "wrong-kind", Thing::Part(&path), "'motion' belongs to a body. Only an assembly has it, for its free bodies");
        } else if motion == Some(Motion::Free) && scope.prefix.is_empty() {
            self.error(report, "motion-source", Thing::Part(&path), "'free' is only for an assembly inside an assembly");
        }
        if kind == "component" {
            match self.version(&path, c, d, report) {
                Some(chosen) => d = chosen,
                None => return,
            }
        }
        if kind == "link" {
            self.error(report, "wrong-kind", Thing::Part(&path), format!("{type_} is a link type, not a component"));
            return;
        }
        if d.flag("base_only") {
            self.error(report, "base-only", Thing::Part(&path), format!("{type_} is only a base for other definitions. It cannot be placed"));
            return;
        }
        if let Some(start) = c.str("start") {
            let starts = if d.has("starts") { d.strings("starts") } else { vec!["cold"] };
            if !starts.contains(&start) {
                self.error(report, "bad-value", Thing::Part(&path), format!("start: {} can start {}, not {start}", d.text("id"), starts.join(", ")));
            }
        }
        let settings = self.settings(Thing::Part(&path), c.map("settings"), &d, report);
        self.charge(report, Thing::Part(&path), map_weight(&settings));
        if c.has("has_ports") && !is_unknown {
            self.charge(report, Thing::Part(&path), weight(&d));
            d = Arc::new(self.pool(&path, c.map("has_ports"), Value::clone(&d), report));
        }
        if self.is_too_large() {
            return;
        }
        if let (true, Some(home)) = (kind == "assembly", &home) {
            let counted = self.as_written(scope.prefix, written);
            if counted != path {
                self.written.insert(format!("{path}/"), format!("{counted}/"));
            }
            self.add_assembly(scope, &path, c, &d, home, &settings, motion, report);
            return;
        }
        if c.has("set") {
            self.error(report, "wrong-kind", Thing::Part(&path), "'set' is only for assemblies. Use settings and ports");
        }
        let Some(ports) = self.ports(&path, c, &d, report) else {
            return;
        };
        self.charge(report, Thing::Part(&path), map_weight(&ports));
        self.tell_invented(&path, c, &d, report);
        if let Some(offset) = c.get("start_offset") {
            let not_before_zero = Value::Map([("min".to_string(), Value::from("0s"))].into_iter().collect());
            self.check_quantity(report, Thing::Part(&path), "start_offset", offset, "time", Some(&not_before_zero));
        }
        for problem in self.checker.place_problems(c) {
            self.error(report, "bad-value", Thing::Part(&path), problem);
        }
        let shown = |key: &str| c.get(key).filter(|v| v.truthy()).map(Value::show);
        let mut part = Part {
            way: c.get("way").or_else(|| d.get("default_way")).map(Value::show),
            def: d,
            settings,
            ports,
            run: c.get("run").cloned().unwrap_or_else(Value::new_map),
            body: shown("body").map(|body| format!("{}{body}", scope.prefix)),
            joint: shown("joint"),
            frame: shown("frame"),
            stand_in: c.get("stand_in").cloned().unwrap_or_else(Value::new_map),
            library: home,
        };
        self.follow(&mut part);
        self.parts.insert(path, part);
    }

    /// Write out the parts of an assembly that is placed in the system.
    #[allow(clippy::too_many_arguments)] // one call from one place; a struct would only move the list
    fn add_assembly(&mut self, scope: Scope, path: &str, c: &Value, d: &Value, home: &Arc<Library>, settings: &Map, motion: Option<Motion>, report: &mut Report) {
        let me = (home.folder.clone(), d.text("id").to_string());
        if self.open.contains(&me) {
            self.error(report, "assembly-circle", Thing::Part(path), format!("the assembly {} contains itself, so it would never end", me.1));
            return;
        }
        if self.open.len() >= MAX_ASSEMBLIES {
            self.stop(report, Thing::Part(path), format!("more than {MAX_ASSEMBLIES} assemblies inside each other"));
            return;
        }
        let motions = || d.map("bodies").values().chain(d.map("components").values()).filter_map(|thing| thing.get("motion").and_then(Motion::read));
        if motion.is_some() && motions().any(|m| matches!(m, Motion::By(_))) && !motions().any(|m| m == Motion::Free) {
            let message = format!("{} brings the part that moves it, so 'motion' here would give one body two movers. Leave it out", d.text("id"));
            self.error(report, "motion-source", Thing::Part(path), message);
        }
        let inside = format!("{path}/");
        if matches!(motion, Some(Motion::By(_))) && scope.is_assembly || motion == Some(Motion::Free) && self.moved_from_inside.contains(scope.prefix) {
            self.moved_from_inside.insert(inside.clone());
        }
        let mover = match motion {
            Some(Motion::Free) => self.moved_by.get(scope.prefix).cloned().unwrap_or(Some(Motion::Free)),
            Some(Motion::By(name)) => Some(Motion::By(format!("{}{name}", scope.prefix))),
            fixed_or_nothing => fixed_or_nothing,
        };
        self.moved_by.insert(inside.clone(), mover);
        if let Some(drawing) = &mut self.drawing {
            drawing.assembly_settings(path, settings);
        }
        for key in ["body", "at", "facing", "way", "run", "ports", "powered", "version", "start_offset", "stand_in"] {
            if c.has(key) {
                self.error(report, "wrong-kind", Thing::Part(path), format!("'{key}' has no meaning on an assembly. Use its settings, or 'set'"));
            }
        }
        self.assemblies.insert(path.to_string(), d.map("ports").keys().cloned().collect());
        let mut libraries = home.others.clone();
        libraries.insert("this".to_string(), home.clone());
        self.set_later.extend(c.map("set").keys().map(|key| format!("{inside}{key}")));
        self.open.push(me);
        self.add(d, &inside, &libraries, settings, report);
        self.open.pop();
        for (outside, port) in d.map("ports") {
            self.exposed.insert(format!("{path}.{outside}"), format!("{path}/{}", port.show()));
        }
        self.override_values(c.map("set"), &inside, report);
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::project;

    #[test]
    fn counts_and_copies_are_written_out() {
        let lines = project(
            "components: { m: { type: lib/drive, count: 3, settings: { node_id: $(index) }, copies: { m2: { settings: { node_id: 1 } }, m7: { way: none } } } }
links: { bus: { bus: lib/can, ports: [m.can] } }",
        );
        assert_eq!(
            lines,
            [
                "error[unknown-copy] p m: copies names 'm7', but the copies are m1 to m3",
                "error[must-differ] p bus: m1 and m2 both use node_id 1",
                "not-checked[termination] p bus: nobody says whether m1.can, m2.can, m3.can has a terminator",
            ]
        );
    }

    #[test]
    fn names_are_used_once() {
        assert_eq!(
            project(
                "components: { world: { type: lib/switch }, a: { type: lib/switch }, m1: { type: lib/switch, count: 1 } }\nlinks: { a: { cable: lib/patch, ports: [world.p1, world.p2] } }"
            ),
            [
                "error[name-clash] p world: this name is used twice, or is reserved",
                "error[name-clash] p m1: a name with a count must not end in a digit",
                "error[name-clash] p a: this name is used twice, or is reserved",
                "error[link-circle] p a: joins world with itself. Both ends pass on what arrives, so a frame to everybody would go round for ever. Take one link of the circle away",
            ]
        );
    }

    #[test]
    fn an_assembly_gives_its_settings_to_its_parts() {
        let lines = project(
            "components: { one: { type: lib/robot, motion: fixed, settings: { number: 7 } }, two: { type: lib/robot, settings: { number: 300 } } }
links: { l: { cable: lib/patch, ports: [one.net, two.net] } }",
        );
        assert_eq!(
            lines,
            [
                "error[bad-value] p two/computer.eth: address: '10.0.0.300/24' does not appear to be an IPv4 or IPv6 interface",
                "not-checked[termination] p one/bus: nobody says whether one/wheel1.can, one/wheel2.can has a terminator",
                "not-checked[termination] p two/bus: nobody says whether two/wheel1.can, two/wheel2.can has a terminator",
                "error[motion-source] p two: nobody says who moves its body 'two/base'. Write motion: { by: <the part that moves it> } on this assembly, or motion: fixed",
            ]
        );
    }

    #[test]
    fn substitution_that_is_not_known() {
        assert_eq!(
            project("components: { s: { type: lib/switch, ports: { p1: { address: 10.0.$(x).1 } } } }"),
            [
                "error[unknown-substitution] p s: $(x) is not known here. Known: name. To write a plain $(, write $$(",
                "error[bad-value] p s.p1: address: '10.0..1' does not appear to be an IPv4 or IPv6 interface",
            ]
        );
    }

    #[test]
    fn an_assembly_that_contains_itself() {
        assert_eq!(project("components: { e: { type: lib/endless } }"), ["error[assembly-circle] p e/inside: the assembly endless contains itself, so it would never end"]);
    }

    #[test]
    fn wrong_types() {
        assert_eq!(
            project("components: { a: { type: x/switch }, b: { type: lib/x }, c: { type: lib/can }, d: { type: lib/switch, start: hot, set: { x: 1 } } }"),
            [
                "error[unknown-library] p a: 'x' is not in libraries",
                "error[unknown-type] p b: library 'lib' has no 'x'",
                "error[wrong-kind] p c: lib/can is a link type, not a component",
                "error[bad-value] p d: start: switch can start cold, not hot",
                "error[wrong-kind] p d: 'set' is only for assemblies. Use settings and ports",
            ]
        );
    }
}
