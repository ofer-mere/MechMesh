//! Protocol names: which ones a file can use, and who defined them.
//!
//! A library adds names in its `library.yaml`. They count in this library, and in every library or
//! project that names it, also through another library. They never count anywhere else, so the
//! findings for a file do not depend on what was read before it.

use crate::library::Library;
use crate::place::At;
use crate::report::Report;
use crate::values::map_weight;
use crate::wording::joined;
use indexmap::IndexMap;
use mm_types::{Map, Value};
use std::cmp::{max, min};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// The place of the names that everybody knows, for a message.
const VOCABULARY: &str = "vocabulary/protocols.yaml";

/// One name, with its facts and who defined it.
#[derive(Clone, Debug)]
struct Known {
    facts: Value,
    from: String,
}

impl Known {
    /// Do both mean the same? The help is for people, and the order of the other names says nothing.
    fn is_same(&self, other: &Known) -> bool {
        let facts =
            |of: &Known| of.facts.as_map().into_iter().flatten().filter(|(key, _)| *key != "help" && *key != "also_called").map(|(k, v)| (k.clone(), v.clone())).collect::<Map>();
        let names = |of: &Known| {
            let mut names: Vec<String> = of.facts.strings("also_called").into_iter().map(String::from).collect();
            names.sort_unstable();
            (of.facts.has("also_called"), names)
        };
        self.facts == other.facts || facts(self) == facts(other) && names(self) == names(other)
    }
}

/// The protocol names that one library or project can use.
#[derive(Clone, Debug, Default)]
pub struct Protocols {
    /// Shared, because many libraries can know the names of one large library.
    names: Arc<IndexMap<String, Arc<Known>>>,
    /// Names that mean more than one thing, with what to write in their place.
    unclear: Arc<Map>,
    /// Other names (`also_called`), with the place of the right name in `names`. Made when it is first needed.
    others: Arc<OnceLock<HashMap<String, usize>>>,
    /// About how many bytes the names and their other names take.
    weight: usize,
}

impl Protocols {
    /// The names of the vocabulary, from the data of `protocols.yaml`.
    pub(crate) fn from_vocabulary(file: &Value) -> Protocols {
        let known = |facts: &Value| Arc::new(Known { facts: facts.clone(), from: VOCABULARY.to_string() });
        let names = file.map("protocols").iter().map(|(name, facts)| (name.clone(), known(facts))).collect();
        Protocols::new(Arc::new(names), Arc::new(file.map("unclear").clone()))
    }

    fn new(names: Arc<IndexMap<String, Arc<Known>>>, unclear: Arc<Map>) -> Protocols {
        /// A name, its place in a list, and what the allocator adds.
        const ONE: usize = 128;
        let weight = names.values().map(|known| ONE * (1 + known.facts.list("also_called").len())).sum();
        Protocols { names, unclear, others: Arc::default(), weight }
    }

    /// These names, those that `own`, the content of a `library.yaml`, defines, and those of `others`.
    /// If two of them define a name in different ways, the first one counts, and the second answer says so.
    ///
    /// The others are taken in the order of their names, so the order in which a file lists them changes nothing.
    pub(crate) fn with<'l>(&self, own: Option<&Value>, others: impl Iterator<Item = &'l Arc<Library>>) -> (Protocols, Vec<String>) {
        let mut names = Arc::clone(&self.names);
        let mut clashes = Vec::new();
        let mut add = |name: &str, new: Arc<Known>, clashes: &mut Vec<String>| match names.get(name) {
            // One definition often comes on two ways, through two libraries.
            Some(first) if Arc::ptr_eq(first, &new) || first.is_same(&new) => {}
            Some(first) => {
                let (a, b) = (min(&first.from, &new.from), max(&first.from, &new.from));
                clashes.push(format!("the protocol '{name}' is defined in {a} and in {b}, and not in the same way. Give one of them another name"));
            }
            None => {
                Arc::make_mut(&mut names).insert(name.to_string(), new);
            }
        };
        if let Some(own) = own {
            for (name, facts) in own.map("protocols") {
                if let Some(meaning) = self.other_meaning(name) {
                    clashes.push(format!("the protocol '{name}' cannot be defined in {}, because it {meaning}. Give it another name", own.text("name")));
                    continue;
                }
                add(name, Arc::new(Known { facts: facts.clone(), from: own.text("name").to_string() }), &mut clashes);
            }
        }
        for (name, known) in in_order(others).iter().flat_map(|library| library.protocols.names.iter()) {
            add(name, Arc::clone(known), &mut clashes);
        }
        (Protocols::new(names, Arc::clone(&self.unclear)), clashes)
    }

    /// What this name means already, if a file must not use it as the name of a protocol.
    fn other_meaning(&self, name: &str) -> Option<String> {
        if let Some(meanings) = self.unclear.get(name) {
            return Some(format!("can mean {}", joined(meanings.as_list().unwrap_or(&[]), " or ")));
        }
        self.right_name(name).map(|right| format!("is another name of '{right}'"))
    }

    /// The name of the protocol that this is another name of.
    fn right_name(&self, name: &str) -> Option<&str> {
        let others = self.others.get_or_init(|| {
            let mut places = HashMap::new();
            for (place, known) in self.names.values().enumerate() {
                for other in known.facts.strings("also_called") {
                    places.entry(other.to_string()).or_insert(place);
                }
            }
            places
        });
        let (right, _) = self.names.get_index(*others.get(name)?)?;
        Some(right)
    }

    /// About how many bytes the list takes that [`Protocols::with`] makes from these.
    pub(crate) fn weight_with<'l>(own: &Value, others: impl Iterator<Item = &'l Arc<Library>>) -> usize {
        let known = in_order(others).iter().map(|library| library.protocols.weight).sum::<usize>();
        known + map_weight(own.map("protocols"))
    }

    /// The facts about a protocol.
    pub(crate) fn get(&self, name: &str) -> Option<&Value> {
        self.names.get(name).map(|known| &known.facts)
    }

    /// Is this a known protocol name? If not, the report says what to write.
    pub(crate) fn check(&self, name: &str, at: &At, report: &mut Report) {
        if self.names.contains_key(name) || name.starts_with("x-") {
            return;
        }
        if let Some(meanings) = self.unclear.get(name) {
            let meanings = joined(meanings.as_list().unwrap_or(&[]), " or ");
            report.error("unknown-protocol", at, format!("'{name}' can mean {meanings}, which do not understand each other. Look in the source which one it is"));
            return;
        }
        let advice = self.right_name(name).map_or_else(
            || "See vocabulary/protocols.yaml. A library can add its own in library.yaml, and a name that starts with x- is free".to_string(),
            |right| format!("Write '{right}'"),
        );
        report.error("unknown-protocol", at, format!("'{name}' is not a known protocol name. {advice}"));
    }
}

/// Each library once, by name. Two with one name are told apart by their folder.
fn in_order<'l>(libraries: impl Iterator<Item = &'l Arc<Library>>) -> Vec<&'l Arc<Library>> {
    let mut libraries: Vec<&Arc<Library>> = libraries.collect();
    libraries.sort_by_key(|library| (library.manifest.text("name"), &library.folder));
    libraries.dedup_by(|a, b| Arc::ptr_eq(a, b));
    libraries
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{checker, data, lines};
    use std::path::Path;

    fn library(name: &str, protocols: &str, others: &[&Arc<Library>]) -> (Arc<Library>, Vec<String>) {
        let manifest = data(&format!("name: {name}\nprotocols: {{ {protocols} }}"));
        let (protocols, clashes) = checker().protocols.with(Some(&manifest), others.iter().copied());
        (Arc::new(Library { manifest, protocols, ..Library::empty(Path::new("")) }), clashes)
    }

    #[test]
    fn protocol_names() {
        let mut report = Report::new();
        for name in ["ubx", "x-mine", "modbus", "nmea-0183", "nonsense"] {
            checker().protocols.check(name, &"p".into(), &mut report);
        }
        assert_eq!(
            lines(&report),
            [
                "error[unknown-protocol] p: 'modbus' can mean modbus-rtu or modbus-tcp, which do not understand each other. Look in the source which one it is",
                "error[unknown-protocol] p: 'nmea-0183' is not a known protocol name. Write 'nmea'",
                "error[unknown-protocol] p: 'nonsense' is not a known protocol name. See vocabulary/protocols.yaml. A library can add its own in library.yaml, and a name that starts with x- is free",
            ]
        );
    }

    #[test]
    fn names_come_through_libraries() {
        let (a, _) = library("t/a", "zap: { help: One }", &[]);
        let (b, _) = library("t/b", "", &[&a]);
        let (c, clashes) = library("t/c", "zap: { help: One }", &[&b, &a]);
        assert!(clashes.is_empty());
        assert!(c.protocols.get("zap").is_some());
        assert!(checker().protocols.get("zap").is_none());
        let (_, clashes) = library("t/d", "zap: { help: Two, pause_ends_message: true }, mavlink: { help: Mine }", &[&b]);
        assert_eq!(
            clashes,
            [
                "the protocol 'mavlink' is defined in t/d and in vocabulary/protocols.yaml, and not in the same way. Give one of them another name",
                "the protocol 'zap' is defined in t/a and in t/d, and not in the same way. Give one of them another name",
            ]
        );
    }
}
