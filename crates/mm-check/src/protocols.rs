//! Protocol names: which ones a file can use, and who defined them.
//!
//! A library adds names in its `library.yaml`. They count in this library, and in every library or
//! project that names it, also through another library. They never count anywhere else, so the
//! findings for a file do not depend on what was read before it.

use crate::library::Library;
use crate::place::At;
use crate::report::{Level, Report};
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
    /// The name of the library, or the file of the vocabulary.
    from: String,
    /// The folder of the library, for a message. Two libraries can have one name.
    folder: String,
}

impl Known {
    /// Do both mean the same? The help is for people. The order of the other names says nothing,
    /// a name that is there twice counts once, and an empty list is the same as none.
    fn is_same(&self, other: &Known) -> bool {
        let facts =
            |of: &Known| of.facts.as_map().into_iter().flatten().filter(|(key, _)| *key != "help" && *key != "also_called").map(|(k, v)| (k.clone(), v.clone())).collect::<Map>();
        let names = |of: &Known| {
            let mut names: Vec<String> = of.facts.strings("also_called").into_iter().map(String::from).collect();
            names.sort_unstable();
            names.dedup();
            names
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
    /// A library that could add names was not read. So a name that is not here can be right.
    has_gaps: bool,
    /// These are the names of such a library itself. The report says already that it could not be read.
    is_unread: bool,
}

impl Protocols {
    /// The names of the vocabulary, from the data of `protocols.yaml`.
    pub(crate) fn from_vocabulary(file: &Value) -> Protocols {
        let known = |facts: &Value| Arc::new(Known { facts: facts.clone(), from: VOCABULARY.to_string(), folder: String::new() });
        let names = file.map("protocols").iter().map(|(name, facts)| (name.clone(), known(facts))).collect();
        Protocols::new(Arc::new(names), Arc::new(file.map("unclear").clone()))
    }

    fn new(names: Arc<IndexMap<String, Arc<Known>>>, unclear: Arc<Map>) -> Protocols {
        /// A name, its place in a list, and what the allocator adds.
        const ONE: usize = 128;
        let weight = names.values().map(|known| ONE * (1 + known.facts.list("also_called").len())).sum();
        Protocols { names, unclear, others: Arc::default(), weight, has_gaps: false, is_unread: false }
    }

    /// The names of a library that could not be read: nobody knows them.
    pub(crate) fn unread() -> Protocols {
        Protocols::default().with_gaps()
    }

    /// The same names, but others may be missing.
    pub(crate) fn with_gaps(self) -> Protocols {
        Protocols { has_gaps: true, is_unread: true, ..self }
    }

    /// These names, those that `own` defines, and those of `others`. `own` is the content of a `library.yaml` and its folder for a message.
    /// If two of them define a name in different ways, the first one counts, and the second answer says so.
    ///
    /// The others are taken in the order of their names, so the order in which a file lists them changes nothing.
    pub(crate) fn with<'l>(&self, own: Option<(&Value, &str)>, others: impl Iterator<Item = &'l Arc<Library>>) -> (Protocols, Vec<String>) {
        let others = in_order(others);
        let has_gaps = self.has_gaps || others.iter().any(|library| library.protocols.has_gaps);
        let mut names = Arc::clone(&self.names);
        let mut clashes = Vec::new();
        let mut add = |name: &str, new: Arc<Known>, clashes: &mut Vec<String>| match names.get(name) {
            // One definition often comes on two ways, through two libraries.
            Some(first) if Arc::ptr_eq(first, &new) || first.is_same(&new) => {}
            Some(first) => {
                let (a, b) = (min((&first.from, &first.folder), (&new.from, &new.folder)), max((&first.from, &first.folder), (&new.from, &new.folder)));
                let shown = |(name, folder): (&String, &String)| if a.0 == b.0 { format!("{name} ({folder})") } else { name.clone() };
                let (a, b) = (shown(a), shown(b));
                clashes.push(format!("the protocol '{name}' is defined in {a} and in {b}, and not in the same way. Give one of them another name"));
            }
            None => {
                Arc::make_mut(&mut names).insert(name.to_string(), new);
            }
        };
        if let Some((own, folder)) = own {
            for (name, facts) in own.map("protocols") {
                if let Some(meaning) = self.other_meaning(name) {
                    clashes.push(format!("the protocol '{name}' cannot be defined in {}, because it {meaning}. Give it another name", own.text("name")));
                    continue;
                }
                add(name, Arc::new(Known { facts: facts.clone(), from: own.text("name").to_string(), folder: folder.to_string() }), &mut clashes);
            }
        }
        for (name, known) in others.iter().flat_map(|library| library.protocols.names.iter()) {
            add(name, Arc::clone(known), &mut clashes);
        }
        clashes.extend(clashes_of_other_names(&names, &others));
        (Protocols { has_gaps, ..Protocols::new(names, Arc::clone(&self.unclear)) }, clashes)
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
        if self.has_gaps && self.right_name(name).is_none() {
            if !self.is_unread {
                report.add(Level::NotChecked, "unknown-protocol", at, format!("nobody knows the protocol name '{name}'. A library that could not be read may define it"));
            }
            return;
        }
        let advice = self.right_name(name).map_or_else(
            || "See vocabulary/protocols.yaml. A library can add its own in library.yaml, and a name that starts with x- is free".to_string(),
            |right| format!("Write '{right}'"),
        );
        report.error("unknown-protocol", at, format!("'{name}' is not a known protocol name. {advice}"));
    }
}

/// Names that stand for two different protocols: the name of one that is another name (`also_called`) of a second one,
/// or another name of both. If one of the `others` has both already, it was told there.
fn clashes_of_other_names(names: &IndexMap<String, Arc<Known>>, others: &[&Arc<Library>]) -> Vec<String> {
    let mut clashes = Vec::new();
    let mut meant: HashMap<&str, (&str, &Known)> = HashMap::new();
    for (name, known) in names {
        for other in known.facts.strings("also_called") {
            let (right, second, is_name) = match (names.get_key_value(other), meant.get(other)) {
                (Some((right, second)), _) => (right.as_str(), second.as_ref(), true),
                (None, Some((right, second))) => (*right, *second, false),
                (None, None) => {
                    meant.insert(other, (name, known));
                    continue;
                }
            };
            let is_told = others.iter().any(|library| [name.as_str(), right].iter().all(|one| library.protocols.names.contains_key(*one)));
            if right == name || is_told || known.from == VOCABULARY && second.from == VOCABULARY {
                continue;
            }
            let place = |of: &Known| if known.from == second.from && known.folder != second.folder { format!("{} ({})", of.from, of.folder) } else { of.from.clone() };
            let (a, b) = (place(known), place(second));
            let what = if is_name { format!("a protocol in {b}") } else { format!("another name of '{right}' in {b}") };
            clashes.push(format!("'{other}' is {what}, and another name of '{name}' in {a}. Give one of them another name"));
        }
    }
    clashes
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
        let (protocols, clashes) = checker().protocols.with(Some((&manifest, ".")), others.iter().copied());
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
