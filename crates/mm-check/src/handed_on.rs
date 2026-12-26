//! The ports that an assembly hands on to the outside: does each one lead to a port that is there?
//!
//! This looks only at the definitions. It does not write out the parts, because a library can have many
//! assemblies, and each one can stand for a hundred thousand parts.

use crate::checker::Checker;
use crate::library::Library;
use crate::model::MAX_ASSEMBLIES;
use crate::ports::expand_ports;
use crate::report::Report;
use crate::wiring::split_port;
use crate::wording::{names, names_or_none};
use mm_types::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// An assembly with the library that its parts come from.
#[derive(Clone, Copy)]
struct Place<'l> {
    assembly: &'l Value,
    library: &'l Library,
}

/// What a name inside an assembly stands for.
enum Inside<'l> {
    Assembly(&'l Value, &'l Library),
    Part(Ports<'l>),
    /// Something is wrong with it. The report says so in another place.
    Unclear,
}

/// The ports of a component before their counts are written out: of its definition, and made for it from free pins.
#[derive(Clone, Copy)]
struct Ports<'l> {
    own: &'l Map,
    /// What the chosen version changes and adds.
    version: Option<&'l Map>,
    made: Option<&'l Map>,
}

/// Where a way to a port ends, if no port is there.
#[derive(Clone)]
enum End<'l> {
    NoPart,
    NotHandedOn { port: Rc<str>, by: &'l Value },
    NoPort { port: Rc<str>, of: Ports<'l> },
}

/// The names on the way to a port. Shared, because many ports can lead through one long path.
enum Way {
    Names(String),
    Then(String, Rc<Way>),
}

type Lost<'l> = Option<(Rc<Way>, End<'l>)>;

struct HandedOn<'l> {
    /// Where the ports of the assemblies further inside lead, so that each one is followed once.
    known: HashMap<(*const Value, String), Lost<'l>>,
}

impl Checker {
    /// Every port that an assembly hands on must lead to a part and a port that exist, also if no link uses it.
    pub(crate) fn check_handed_on(&self, d: &Value, library: &Library, report: &mut Report) {
        let mut search = HandedOn { known: HashMap::new() };
        let here = Place { assembly: d, library };
        // Many wrong names can lead to one part with ten thousand ports.
        let mut last: Option<(_, String)> = None;
        let mut too_many = HashSet::new();
        for (outside, inside) in d.map("ports") {
            // The message can name ten thousand ports, so it is not made in vain.
            if report.is_full() {
                return;
            }
            let Some((way, end)) = search.follow(here, inside.as_str().unwrap_or_default(), 0) else { continue };
            let part = way.show();
            let (rule, message) = match end {
                End::NoPart => ("unknown-component", format!("there is no component '{part}'")),
                End::NotHandedOn { port, by } => ("unknown-port", format!("{part} is an assembly, and it has no port '{port}'. It has: {}", names_or_none(by.map("ports").keys()))),
                // Too many ports. That was reported at the part.
                End::NoPort { of, .. } if too_many.contains(&of.address()) => continue,
                End::NoPort { port, of } => {
                    if last.as_ref().is_none_or(|(ports, _)| *ports != of.address()) {
                        match of.names() {
                            Ok(names) => last = Some((of.address(), names)),
                            Err(_) => {
                                too_many.insert(of.address());
                                continue;
                            }
                        }
                    }
                    let has = last.as_ref().map_or("", |(_, names)| names);
                    ("unknown-port", format!("{part} has no port '{port}'. It has: {has}"))
                }
            };
            report.error(rule, format!("{} ports.{outside}", d.text("id")), message);
        }
    }
}

impl<'l> HandedOn<'l> {
    /// Follow `part.port` from inside an assembly to the port of a component. If there is none, the answer says where the way ends.
    fn follow(&mut self, mut here: Place<'l>, reference: &str, depth: usize) -> Lost<'l> {
        let (path, port) = split_port(reference);
        // For a name with a count its first copy stands, because all copies have the same ports.
        let mut way = String::new();
        let mut steps = path.split('/').peekable();
        while let Some(name) = steps.next() {
            let is_last = steps.peek().is_none();
            let Some((copy, component)) = component_with_name(here.assembly.map("components"), name, is_last) else {
                return Some((Rc::new(Way::Names(path.to_string())), End::NoPart));
            };
            way.push_str(if way.is_empty() { "" } else { "/" });
            way.push_str(&copy);
            match inside(here, component) {
                Inside::Unclear => return None,
                Inside::Part(..) if !is_last => return Some((Rc::new(Way::Names(path.to_string())), End::NoPart)),
                Inside::Part(of) if of.has(port) => return None,
                Inside::Part(of) => return Some((Rc::new(Way::Names(way)), End::NoPort { port: port.into(), of })),
                Inside::Assembly(d, library) => here = Place { assembly: d, library },
            }
        }
        let Some(next) = here.assembly.map("ports").get(port) else {
            return Some((Rc::new(Way::Names(way)), End::NotHandedOn { port: port.into(), by: here.assembly }));
        };
        let me = (std::ptr::from_ref(here.assembly), port.to_string());
        let lost = match self.known.get(&me) {
            Some(lost) => lost.clone(),
            // An assembly that contains itself, or too many inside each other. That is reported where they are placed.
            None if depth >= MAX_ASSEMBLIES => None,
            None => {
                let lost = self.follow(here, next.as_str().unwrap_or_default(), depth + 1);
                self.known.insert(me, lost.clone());
                lost
            }
        };
        lost.map(|(rest, end)| (Rc::new(Way::Then(way, rest)), end))
    }
}

/// What does this component of an assembly stand for?
fn inside<'l>(here: Place<'l>, component: &'l Value) -> Inside<'l> {
    let type_ = component.text("type");
    if type_ == "unknown" {
        return Inside::Part(Ports { own: component.map("has_ports"), version: None, made: None });
    }
    let (alias, id) = type_.split_once('/').unwrap_or((type_, ""));
    let library = if alias == "this" { Some(here.library) } else { here.library.others.get(alias).map(Arc::as_ref) };
    let Some((library, d)) = library.and_then(|library| Some((library, library.defs.get(id)?.as_ref()))) else {
        return Inside::Unclear;
    };
    match d.text("kind") {
        _ if d.flag("base_only") => Inside::Unclear,
        "assembly" => Inside::Assembly(d, library),
        "component" => {
            let versions = d.map("versions");
            let version = match component.str("version") {
                None if versions.is_empty() => None,
                Some(version) if versions.contains_key(version) => Some(versions[version].map("ports")),
                // The version is missing or wrong.
                _ => return Inside::Unclear,
            };
            Inside::Part(Ports { own: d.map("ports"), version, made: d.has("pin_pool").then(|| component.map("has_ports")) })
        }
        _ => Inside::Unclear,
    }
}

impl<'l> Ports<'l> {
    /// The count of the port with exactly this name. The outer answer is nothing if there is no such port.
    fn count(&self, name: &str) -> Option<Option<&'l Value>> {
        // A version changes a port of the definition. A port from free pins takes its place.
        if let Some(port) = self.made.and_then(|ports| ports.get(name)) {
            return Some(port.get("count"));
        }
        let mut found = [self.version, Some(self.own)].into_iter().flatten().filter_map(|ports| ports.get(name)).peekable();
        found.peek()?;
        Some(found.find_map(|port| port.get("count")))
    }

    /// Is there a port with this name when the counts are written out? The answer comes without writing them out.
    fn has(&self, name: &str) -> bool {
        let is_copy = |(base, number): (&str, i128)| self.count(base).flatten().and_then(Value::as_int).is_some_and(|count| number <= count);
        self.count(name) == Some(None) || copies_of(name).any(is_copy)
    }

    /// Two with one address have the same ports.
    fn address(&self) -> [Option<*const Map>; 3] {
        [Some(self.own), self.version, self.made].map(|ports| ports.map(std::ptr::from_ref))
    }

    /// The names of all ports with the counts written out, or why there are too many.
    fn names(&self) -> Result<String, String> {
        let layers = [Some(self.own), self.version, self.made];
        // The names and counts are enough. The rest can be long.
        let one = |name: &String| {
            let count = self.count(name).flatten().map(|count| ("count".to_string(), count.clone()));
            (name.clone(), Value::Map(count.into_iter().collect()))
        };
        expand_ports(&layers.into_iter().flatten().flat_map(Map::keys).map(one).collect()).map(|ports| names(ports.keys()))
    }
}

/// How many copies there are, or 0 without a count.
fn count(of: &Value) -> i128 {
    of.get("count").and_then(Value::as_int).unwrap_or(0)
}

/// What a name with a number at its end can be a copy of: `m12` is number 12 of `m` or number 2 of `m1`.
fn copies_of(name: &str) -> impl Iterator<Item = (&str, i128)> {
    /// No count is longer.
    const MAX_DIGITS: usize = 6;
    let digits = name.bytes().rev().take(MAX_DIGITS).take_while(u8::is_ascii_digit).count();
    (1..=digits).map(|n| name.split_at(name.len() - n)).filter(|(_, number)| !number.starts_with('0')).filter_map(|(base, number)| Some((base, number.parse().ok()?)))
}

/// The component with this name, or of which this is the name of a copy. The first copy stands for all, if `all_copies` may be meant.
fn component_with_name<'l>(components: &'l Map, name: &str, all_copies: bool) -> Option<(String, &'l Value)> {
    let itself = components.get_full(name);
    if let Some((_, _, component)) = itself.filter(|(_, _, c)| all_copies && c.has("count")) {
        return Some((format!("{name}1"), component));
    }
    let copies = copies_of(name).filter_map(|(base, number)| {
        let (place, _, component) = components.get_full(base)?;
        (number <= count(component)).then_some((place, component))
    });
    // If two have one name, the first one has it.
    let itself = itself.filter(|(_, _, c)| !c.has("count")).map(|(place, _, component)| (place, component));
    let (_, component) = itself.into_iter().chain(copies).min_by_key(|(place, _)| *place)?;
    Some((name.to_string(), component))
}

impl Way {
    fn show(&self) -> String {
        let mut out = String::new();
        let mut here = self;
        while let Way::Then(names, rest) = here {
            out.push_str(names);
            out.push('/');
            here = rest;
        }
        if let Way::Names(names) = here {
            out.push_str(names);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_copies() {
        let found: Vec<(&str, i128)> = copies_of("m120").collect();
        assert_eq!(found, [("m1", 20), ("m", 120)]);
        assert_eq!(copies_of("m01").collect::<Vec<_>>(), [("m0", 1)]);
        assert_eq!(copies_of("m").count(), 0);
        let components = crate::testing::data("{ a: { type: x, count: 12 }, a1: { type: k, count: 3 }, b: { type: z } }");
        let find = |name: &str, all: bool| component_with_name(components.as_map().unwrap(), name, all).map(|(copy, c)| (copy, c.text("type").to_string()));
        let is = |copy: &str, type_: &str| Some((copy.to_string(), type_.to_string()));
        assert_eq!(find("a", true), is("a1", "x"));
        assert_eq!(find("a", false), None);
        assert_eq!(find("a12", true), is("a12", "x"));
        assert_eq!(find("a13", true), is("a13", "k"));
        assert_eq!(find("a14", true), None);
        assert_eq!(find("b", false), is("b", "z"));
    }
}
