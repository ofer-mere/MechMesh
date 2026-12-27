//! Evidence: every value of a real part names the document that it comes from.
//!
//! These rules prove that a quoted text exists and holds the number, or that the number
//! follows by a stated rule. They do not prove that the text means this value. Only a
//! person can see that.

use crate::checker::Checker;
use crate::folders::{MAX_STORED, NoPath, NotRead, contained, read_file};
use crate::protocols::Protocols;
use crate::quotes::{AllHeld, Amount, Doubt, MAX_QUOTE, Quote, is_name, plain_text};
use crate::report::{Level, Report};
use crate::wording::{general, names, show_or_none};
use indexmap::{IndexMap, IndexSet};
use mm_types::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Port facts that say what a port is. One evidence entry for the whole port covers them.
/// Every other fact is a value and needs an entry of its own.
const PORT_IDENTITY: [&str; 12] = ["type", "role", "roles", "label", "connector", "count", "names", "sockets", "antennas", "device", "radio", "unknown"];

/// The paths that an evidence entry is for.
pub(crate) fn paths_of(entry: &Value) -> Vec<&str> {
    match entry.get("for") {
        Some(Value::Text(path)) => vec![path],
        _ => entry.strings("for"),
    }
}

/// The path of every value that is written in this definition and needs evidence.
pub(crate) fn needs_evidence(d: &Value) -> Vec<String> {
    let mut out = Vec::new();
    add_needed(d, "", &mut out);
    out
}

fn add_needed(d: &Value, prefix: &str, out: &mut Vec<String>) {
    for (name, port) in d.map("ports") {
        // The ports of an assembly are only names for ports inside it. They hold no values.
        let Some(port) = port.as_map() else { continue };
        let path = format!("{prefix}ports.{name}");
        if port.keys().any(|k| k != "unknown" && PORT_IDENTITY.contains(&k.as_str())) {
            out.push(path.clone());
        }
        out.extend(port.keys().filter(|k| !PORT_IDENTITY.contains(&k.as_str()) && !k.starts_with("x-")).map(|k| format!("{path}.{k}")));
    }
    let has_value = |s: &Value| ["default", "min", "max", "choices"].iter().any(|k| s.has(k));
    out.extend(d.map("settings").iter().filter(|(_, s)| has_value(s)).map(|(n, _)| format!("{prefix}settings.{n}")));
    if let Some(registers) = d.get("registers") {
        out.extend(registers.map("map").keys().map(|n| format!("{prefix}registers.{n}")));
        if registers.as_map().is_some_and(|r| r.keys().any(|k| k != "map")) {
            out.push(format!("{prefix}registers"));
        }
    }
    out.extend(d.map("messages").keys().map(|n| format!("{prefix}messages.{n}")));
    if d.has("pin_pool") {
        out.push(format!("{prefix}pin_pool"));
    }
    for (version, changes) in d.map("versions") {
        add_needed(changes, &format!("{prefix}versions.{version}."), out);
    }
}

/// An evidence path that leads to nothing.
#[derive(Debug, PartialEq, Eq)]
struct NoSuchValue;

/// The value that an evidence path means. A setting without a default is there, but has no value.
fn value_at(d: &Value, path: &str) -> Result<Option<Value>, NoSuchValue> {
    let parts: Vec<&str> = path.split('.').collect();
    if let ["registers", name, ..] = parts[..] {
        let register = d.get("registers").and_then(|r| r.map("map").get(name)).ok_or(NoSuchValue)?;
        return Ok(Some(Value::List(["address", "reset"].iter().filter_map(|k| register.get(k).cloned()).collect())));
    }
    let here = parts.iter().try_fold(d, |here, key| here.get(key)).ok_or(NoSuchValue)?;
    if here.is_map() && parts[..parts.len() - 1].contains(&"settings") {
        return Ok(here.get("default").cloned());
    }
    Ok(Some(here.clone()))
}

/// The values that somebody guessed, as the evidence says.
pub(crate) fn guesses(d: &Value) -> Vec<String> {
    d.list("evidence").iter().filter(|e| e.str("how") == Some("guess")).flat_map(paths_of).map(str::to_string).collect()
}

/// Values of a real part that nobody measured. `given` holds the settings that the project writes itself;
/// they are left out. A part that is a placeholder as a whole has no such list.
pub fn invented(d: &Value, given: &Map) -> Vec<String> {
    if d.flag("placeholder_values") {
        return Vec::new();
    }
    let all: IndexSet<String> = d.strings("x-invented").into_iter().map(str::to_string).chain(guesses(d)).collect();
    all.into_iter().filter(|p| !p.strip_prefix("settings.").is_some_and(|name| given.contains_key(name))).collect()
}

/// The text of a file. Bytes that are not UTF-8 become a replacement character, and every kind of
/// line end becomes `\n`, so that line numbers are the same on every system.
pub(crate) fn text_of(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n").replace('\r', "\n")
}

/// What the check of one definition has learned from its evidence entries.
#[derive(Default)]
struct Support<'c> {
    /// The quotes of each entry, read once.
    quotes: Vec<Quote<'c>>,
    /// The places in `quotes` of all quotes for a path. Nothing if a person read or decided the value, and the entry says so itself.
    held: IndexMap<String, Option<Vec<usize>>>,
    /// The values whose quote has a unit that cannot be read, and why.
    unread: IndexMap<String, String>,
    /// What is weak about the evidence for a path.
    weak: IndexMap<String, String>,
    /// Sources that do not say which variant of the product they speak of.
    unsaid: BTreeSet<String>,
}

/// The stored copies for one definition can have so many bytes together.
const MAX_COPIES: usize = 128 * 1024 * 1024;

/// The lines of a stored copy. One text, because a list of texts would need much more memory for a file of short lines.
#[derive(Default)]
struct Copied {
    text: String,
    /// Where each line ends.
    ends: Vec<u32>,
}

impl Copied {
    fn new(text: &str) -> Copied {
        let mut out = Copied::default();
        for line in text.split('\n') {
            out.text.push_str(&plain_text(line));
            out.ends.push(u32::try_from(out.text.len()).unwrap_or(u32::MAX));
        }
        out
    }

    fn len(&self) -> usize {
        self.ends.len()
    }

    fn line(&self, n: usize) -> &str {
        let from = n.checked_sub(1).map_or(0, |before| self.ends[before] as usize);
        &self.text[from..self.ends[n] as usize]
    }

    fn lines(&self) -> impl Iterator<Item = &str> {
        (0..self.len()).map(|n| self.line(n))
    }
}

impl Checker {
    /// The stored copy of a source: beside the library, or in the folder for sources. It must stay in that folder.
    fn find_source(&self, file: &str, folder: &Path) -> Result<PathBuf, NoPath> {
        let beside = folder.join("sources");
        if contained(folder, "sources") == Err(NoPath::Outside) {
            return Err(NoPath::Outside);
        }
        let mut answer = Err(NoPath::Missing);
        for root in std::iter::once(&beside).chain(&self.places.sources) {
            match contained(root, file) {
                Ok(path) if path.is_file() => return Ok(path),
                Ok(_) | Err(NoPath::Missing) => {}
                Err(NoPath::Outside) => return Err(NoPath::Outside),
                Err(unreadable) => answer = Err(unreadable),
            }
        }
        answer
    }

    /// The content of a stored copy. If there is none to compare with, the report says why.
    fn stored_copy(&self, at: &str, name: &str, source: &Value, folder: &Path, report: &mut Report) -> Option<Vec<u8>> {
        let Some(file) = source.str("file") else {
            report.add(Level::NotChecked, "source-copy", at, format!("source '{name}': no copy was stored, so its quotes were not compared"));
            return None;
        };
        let unreadable = |why: String| (Level::NotChecked, "source-copy", format!("{file} cannot be read: {why}, so its quotes were not compared"));
        let read = match self.find_source(file, folder) {
            Ok(path) => read_file(&path, MAX_STORED).map_err(|e| match e {
                NotRead::TooLarge(why) => (Level::Error, "too-large", format!("{file}: {why}")),
                NotRead::Unreadable(why) => unreadable(why),
            }),
            Err(NoPath::Missing) => Err((Level::NotChecked, "source-copy", format!("no copy of {file} on this PC, so its quotes were not compared"))),
            Err(NoPath::Outside) => Err((Level::Error, "source-copy", format!("'{file}' leads out of the folder with the stored copies"))),
            Err(NoPath::Unreadable(why)) => Err(unreadable(why)),
        };
        read.map_err(|(level, rule, why)| report.add(level, rule, at, format!("source '{name}': {why}"))).ok()
    }

    /// Every value has an entry, and every quote is really in the stored copy.
    ///
    /// `folder` is the folder of the library, and `base` the definition that this one starts from. The paths with weak evidence are written into `x-weak` of the definition.
    pub(crate) fn check_evidence(&self, d: &mut Value, base: &HashMap<String, String>, report: &mut Report, folder: &Path, known: &Protocols) {
        if let Some(map) = d.as_map_mut() {
            // Only [`Checker::extend`] may write this word. In a file it would switch off the check for evidence.
            map.shift_remove("x-supported");
        }
        let at = d.text("id").to_string();
        if self.work.is_over() {
            return;
        }
        self.work.begin(|| format!("the quotes of {at}"));
        let entries = d.list("evidence");
        if !d.flag("placeholder_values") {
            let have: HashSet<&str> = entries.iter().filter(|e| !e.has("disagrees")).flat_map(paths_of).collect();
            for path in needs_evidence(d).iter().filter(|p| !have.contains(p.as_str())) {
                report.error("evidence", &at, format!("{path} has no evidence entry, but placeholder_values is false"));
            }
        }
        let copies = self.read_sources(d, report, folder);
        let mut support = Support::default();
        for entry in entries {
            self.check_entry(d, base, entry, &copies, known, &mut support, report);
        }
        self.weigh_together(d, base, known, &mut support);
        if self.work.is_over() {
            return; // What was read so far says nothing about the evidence as a whole.
        }
        for (path, why) in &support.unread {
            report.add(Level::NotChecked, "quote", &at, format!("{path}: {why}"));
        }
        for name in &support.unsaid {
            let message = format!("this product has several variants, and source '{name}' does not say which one it speaks of ('about')");
            report.add(Level::NotChecked, "source-variant", &at, message);
        }
        if support.weak.is_empty() && support.unread.is_empty() {
            return;
        }
        for (path, why) in &support.weak {
            report.add(Level::NotChecked, "weak-evidence", &at, format!("{path}: {why}"));
        }
        if let Some(map) = d.as_map_mut() {
            map.insert("x-weak".to_string(), Value::List(support.weak.into_keys().chain(support.unread.into_keys()).map(Value::from).collect()));
        }
    }

    /// The lines of all stored copies that are the files that the author read, by the name of the source.
    fn read_sources(&self, d: &Value, report: &mut Report, folder: &Path) -> HashMap<String, Copied> {
        let at = d.text("id");
        let mut copies = HashMap::new();
        let mut read = 0;
        for (name, source) in d.map("sources") {
            if !d.list("evidence").iter().any(|e| e.str("source") == Some(name)) {
                report.warning("evidence", at, format!("no evidence entry uses the source '{name}'"));
            }
            let Some(bytes) = self.stored_copy(at, name, source, folder, report) else { continue };
            read += bytes.len();
            if read > MAX_COPIES {
                let message =
                    format!("source '{name}': up to here the stored copies for this definition have more than {} MiB, so the rest was not compared", MAX_COPIES / 1024 / 1024);
                report.error("too-large", at, message);
                break;
            }
            let sha256 = Sha256::digest(&bytes).iter().fold(String::new(), |mut hex, byte| {
                let _ = write!(hex, "{byte:02x}");
                hex
            });
            if sha256 != source.text("sha256") {
                report.error("source-copy", at, format!("source '{name}': {} is not the file that was read. Its sha256 is another one", source.text("file")));
            } else {
                copies.insert(name.clone(), Copied::new(&text_of(&bytes)));
            }
        }
        copies
    }

    /// One evidence entry: its source, the variant that it speaks of, its quotes and what follows from them.
    #[allow(clippy::too_many_arguments)] // one call from one place; a struct would only move the list
    fn check_entry<'c>(
        &'c self,
        d: &Value,
        base: &HashMap<String, String>,
        entry: &Value,
        copies: &HashMap<String, Copied>,
        known: &Protocols,
        support: &mut Support<'c>,
        report: &mut Report,
    ) {
        let at = d.text("id");
        let paths = paths_of(entry);
        let first_path = paths.first().copied().unwrap_or("");
        let how = entry.str("how").unwrap_or("quote");
        let source_name = entry.text("source");
        let source = d.map("sources").get(source_name);
        if entry.has("source") && source.is_none() {
            report.error("evidence", at, format!("{first_path}: '{source_name}' is not in 'sources'"));
            return;
        }
        let mut values = Vec::new();
        for path in &paths {
            match value_at(d, path) {
                Ok(value) => values.push((*path, value)),
                Err(NoSuchValue) => report.error("evidence", at, format!("there is an entry for {path}, but this file has no such value")),
            }
        }
        if !matches!(how, "quote" | "derived") {
            support.held.extend(paths.iter().map(|p| (p.to_string(), None)));
            return;
        }
        let disagrees = entry.has("disagrees");
        let versions = d.map("versions");
        match (entry.str("about").or_else(|| source.and_then(|s| s.str("about"))), d.str("describes")) {
            (None, describes) => {
                if describes.is_some() || d.has("versions") {
                    support.unsaid.insert(source_name.to_string());
                }
            }
            (Some(about), describes) => {
                if let Some(describes) = describes.filter(|x| *x != about && !versions.contains_key(about) && how == "quote" && !disagrees) {
                    report.error(
                        "other-variant",
                        at,
                        format!("{first_path}: the source speaks of {about}, but this file is about {describes}. If the value is the same there, write 'how: derived' and say why"),
                    );
                }
                for path in paths.iter().filter(|_| versions.contains_key(about)) {
                    if path.strip_prefix("versions.").is_some_and(|rest| rest.split('.').next() != Some(about)) {
                        report.error("other-variant", at, format!("{path}: the source speaks of version {about}"));
                    }
                }
            }
        }
        let written: Vec<(i128, &str)> = std::iter::once(entry).chain(entry.list("also")).map(|q| (q.get("line").and_then(Value::as_int).unwrap_or(0), q.text("quote"))).collect();
        let too_long = written.iter().filter(|(_, quote)| quote.len() > MAX_QUOTE);
        let messages: Vec<String> = too_long
            .map(|(line, quote)| format!("{first_path}: the quote of line {line} has {} bytes, and at most {MAX_QUOTE} are allowed. It was not read", quote.len()))
            .collect();
        if !messages.is_empty() {
            messages.into_iter().for_each(|message| report.error("too-large", at, message));
            support.held.extend(paths.iter().map(|p| (p.to_string(), None)));
            return;
        }
        let quotes: Vec<(i128, String)> = written.into_iter().map(|(line, quote)| (line, plain_text(quote))).collect();
        if !disagrees {
            let together = self.quote(quotes.iter().map(|(_, q)| q.as_str()).collect::<Vec<_>>().join(" \n "));
            let place = support.quotes.len();
            for (path, value) in values {
                if self.work.is_over() {
                    return;
                }
                if path.strip_prefix("ports.").is_some_and(|name| d.map("ports").contains_key(name)) {
                    continue; // It says what the port is, and its type is a word of ours.
                }
                if let Some(held) = support.held.entry(path.to_string()).or_insert_with(|| Some(Vec::new())) {
                    held.push(place);
                }
                match self.judge(path, value.as_ref(), self.bare_quantity(d, base, path), known, entry, &together) {
                    Some(Doubt::Wrong(why)) => report.error("quote", at, format!("{path} is {}, but {why}", show_or_none(value.as_ref()))),
                    Some(Doubt::Weak(why)) => {
                        support.weak.insert(path.to_string(), why);
                    }
                    Some(Doubt::Unread(why)) => {
                        support.unread.insert(path.to_string(), why);
                    }
                    None => {}
                }
            }
            support.quotes.push(together);
        }
        let Some(lines) = copies.get(source_name) else {
            return;
        };
        for (number, quote) in &quotes {
            if !quote_starts_at(lines, *number, quote) {
                // The whole document is searched. That is fast, but there can be many such quotes.
                if !self.work.spend(lines.len() / 32) {
                    return;
                }
                let other = lines.lines().position(|line| line.contains(quote.as_str())).map(|n| format!(". Line {} does", n + 1)).unwrap_or_default();
                report.error("quote", at, format!("{first_path}: line {number} of '{source_name}' does not hold this text{other}"));
            }
        }
    }

    /// Look at all quotes for one value together: a second entry can hold what the first one does not.
    /// And the limits and choices of a setting must be in its quotes too.
    fn weigh_together(&self, d: &Value, base: &HashMap<String, String>, known: &Protocols, support: &mut Support) {
        let Support { quotes, held, weak, unread, .. } = support;
        for (path, places) in held {
            if self.work.is_over() {
                return;
            }
            let Some(places) = places else {
                weak.shift_remove(path);
                unread.shift_remove(path);
                continue;
            };
            let quotes: Vec<&Quote> = places.iter().map(|place| &quotes[*place]).collect();
            let Ok(value) = value_at(d, path) else {
                continue;
            };
            let bare = self.bare_quantity(d, base, path);
            if weak.contains_key(path) || unread.contains_key(path) {
                let amounts = self.amounts(value.as_ref(), bare);
                let named = is_name(path) && self.has_words(path, value.as_ref(), &quotes, known);
                if named || !amounts.is_empty() && matches!(self.all_held(&amounts, &quotes), AllHeld::Yes) {
                    weak.shift_remove(path);
                    unread.shift_remove(path);
                }
            }
            let parts: Vec<&str> = path.split('.').collect();
            let [.., "settings", _] = parts[..] else {
                continue;
            };
            let Some(setting) = parts.iter().try_fold(d, |here, key| here.get(key)) else {
                continue;
            };
            let limits = ["min", "max", "choices"].iter().flat_map(|k| self.amounts(setting.get(k), bare));
            // A limit of 0 is no fact about the part.
            let limits: Vec<Amount> = limits.filter(|a| !a.number.is_zero()).collect();
            let (first, fault, why) = match self.all_held(&limits, &quotes) {
                AllHeld::Yes => continue,
                AllHeld::Unread(why) => {
                    unread.entry(path.clone()).or_insert(why);
                    continue;
                }
                AllHeld::Unclear(first, why) => (first, "not clear", Some(why)),
                AllHeld::Missing(first, why) => (first, "not", why),
            };
            let why = why.map(|why| format!(": {why}")).unwrap_or_default();
            let why = format!("the limit or choice {} is {fault} in its quotes{why}", general(first.number.value()));
            weak.entry(path.clone()).or_insert(why);
        }
    }

    /// What a person should know about a definition that has no error.
    pub(crate) fn marks<'d>(&self, d: &'d Value, report: &mut Report, known: &Protocols) {
        if d.text("kind") != "component" {
            return;
        }
        let at = d.text("id");
        let invented = invented(d, &Map::new());
        if !invented.is_empty() {
            report.add(Level::Placeholder, "invented-values", at, format!("a real part, but these values are invented: {}", names(invented)));
        }
        if !d.map("ways").values().any(|w| w.str("kind") == Some("model")) {
            return;
        }
        let spoken = |port: &'d Value| port.strings("protocols").into_iter().chain(port.str("protocol"));
        let fact = |protocol: &str, key: &str| known.get(protocol).is_some_and(|p| p.has(key));
        for (name, port) in d.map("ports") {
            if port.has("address") && !port.has("answer_delay") && spoken(port).any(|p| fact(p, "pause_ends_message")) {
                let message = format!("nobody says how long {name} needs to answer (answer_delay). It will answer at once, and no real one does");
                report.add(Level::NotChecked, "answer-delay", at, message);
            }
        }
        let mut silent: BTreeSet<&str> = d.map("ports").values().flat_map(spoken).filter(|p| fact(p, "messages")).collect();
        for message in d.map("messages").values() {
            silent.remove(message.text("protocol"));
        }
        if !silent.is_empty() {
            let message = format!("its model speaks {}, but 'messages' does not say which messages, so nobody can tell what a program will receive", names(silent));
            report.add(Level::NotChecked, "message-content", at, message);
        }
    }
}

/// Does the quote start in line `number`? It may go on over the next lines: a PDF breaks sentences anywhere.
fn quote_starts_at(lines: &Copied, number: i128, quote: &str) -> bool {
    let Some(from) = usize::try_from(number).ok().and_then(|n| n.checked_sub(1)).filter(|n| *n < lines.len()) else {
        return false;
    };
    let window: Vec<&str> = (from..lines.len()).take(13).map(|n| lines.line(n)).filter(|line| !line.is_empty()).collect();
    window.join(" ").find(quote).is_some_and(|at| at < lines.line(from).len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{checker, data, folder, lines};

    #[test]
    fn what_needs_evidence() {
        let d = data(
            "ports: { a: { type: uart, level: 3.3V, x-note: 1, unknown: [baud] }, b: { unknown: [level] }, c: { device: x } }\n\
             settings: { s: { type: whole, min: 1 }, t: { type: text, help: x } }\n\
             registers: { style: chip, map: { r: { address: 1 } } }\n\
             messages: { m: {} }\npin_pool: { pins: 1 }\nversions: { v: { ports: { a: { level: 5V } } } }",
        );
        let expected = ["ports.a", "ports.a.level", "ports.c", "settings.s", "registers.r", "registers", "messages.m", "pin_pool", "versions.v.ports.a.level"];
        assert_eq!(needs_evidence(&d), expected);
        assert!(needs_evidence(&data("ports: { a: board.type }")).is_empty(), "an assembly has no values in its ports");
    }

    #[test]
    fn where_a_path_leads() {
        let d =
            data("settings: { s: { default: 5, min: 1 }, t: { min: 1 } }\nregisters: { style: chip, map: { r: { address: 7, reset: 9, size: 1 } } }\nports: { a: { level: 5V } }");
        let shown = |path: &str| value_at(&d, path).map(|v| show_or_none(v.as_ref()));
        assert_eq!(shown("settings.s"), Ok("5".to_string()));
        assert_eq!(shown("settings.s.min"), Ok("1".to_string()));
        assert_eq!(shown("settings.t"), Ok("None".to_string()));
        assert_eq!(shown("registers.r"), Ok("[7, 9]".to_string()));
        assert_eq!(shown("ports.a.level"), Ok("5V".to_string()));
        assert_eq!(shown("ports.a.level.x"), Err(NoSuchValue));
        assert_eq!(shown("registers.q"), Err(NoSuchValue));
    }

    #[test]
    fn invented_values_that_the_project_writes_are_left_out() {
        let d = data("placeholder_values: false\nx-invented: [settings.a, ports.b.level]\nevidence: [{ for: [settings.c, settings.a], how: guess, why: x }]");
        assert_eq!(invented(&d, &Map::new()), ["settings.a", "ports.b.level", "settings.c"]);
        assert_eq!(invented(&d, data("a: 1").as_map().unwrap()), ["ports.b.level", "settings.c"]);
        assert!(invented(&data("placeholder_values: true\nx-invented: [settings.a]"), &Map::new()).is_empty());
    }

    #[test]
    fn a_quote_can_go_on_in_the_next_lines() {
        let lines = Copied::new("the supply\n\nis 5 V\nend");
        assert!(quote_starts_at(&lines, 1, "supply is 5 V"));
        assert!(!quote_starts_at(&lines, 1, "is 5 V"));
        assert!(!quote_starts_at(&lines, 2, "is 5 V"));
        assert!(quote_starts_at(&lines, 3, "is 5 V end"));
        assert!(!quote_starts_at(&lines, 0, "the"));
        assert!(!quote_starts_at(&lines, 99, "the"));
    }

    /// One entry for ten settings. The findings for a quote with so many bytes.
    fn long_quote(bytes: usize) -> Vec<String> {
        let settings: String = (0..10).map(|n| format!("s{n}: {{ type: whole, default: 1 }}, ")).collect();
        let paths: String = (0..10).map(|n| format!("settings.s{n}, ")).collect();
        let quote = format!("1{}", "x".repeat(bytes - 1));
        let mut d = data(&format!(
            "id: part\nplaceholder_values: false\nsources: {{ a: {{ url: x }} }}\nsettings: {{ {settings} }}\nevidence: [{{ for: [{paths}], source: a, line: 1, quote: \"{quote}\" }}]"
        ));
        let mut report = Report::new();
        {
            let c = checker();
            c.check_evidence(&mut d, &HashMap::new(), &mut report, Path::new("/nowhere"), &c.protocols);
        }
        lines(&report)[1..].to_vec()
    }

    #[test]
    fn a_quote_has_a_largest_size() {
        assert!(long_quote(MAX_QUOTE).is_empty());
        assert_eq!(long_quote(MAX_QUOTE + 1), ["error[too-large] part: settings.s0: the quote of line 1 has 4097 bytes, and at most 4096 are allowed. It was not read"]);
    }

    #[test]
    fn all_kinds_of_line_end() {
        assert_eq!(text_of(b"a\r\nb\rc\nd\xff"), "a\nb\nc\nd\u{fffd}");
    }

    #[test]
    fn evidence_against_a_stored_copy() {
        let top = folder("evidence");
        std::fs::create_dir_all(top.join("sources")).unwrap();
        std::fs::write(top.join("sources/a.txt"), "Title\r\nSupply 5 V\r\nMemory 256 bytes\r\n").unwrap();
        let copy = std::fs::read(top.join("sources/a.txt")).unwrap();
        let sha256: String = Sha256::digest(&copy).iter().map(|b| format!("{b:02x}")).collect();
        let mut d = data(&format!(
            "id: part\nplaceholder_values: false\nsources: {{ a: {{ url: ./a, file: a.txt, sha256: \"{sha256}\" }}, b: {{ url: ./b }} }}\n\
             ports: {{ p: {{ type: power-dc, voltage: [5V, 6V] }} }}\nsettings: {{ size: {{ type: whole, default: 256, max: 512 }} }}\nevidence:\n\
             - {{ for: ports.p.voltage, source: a, line: 1, quote: Supply 5 V }}\n\
             - {{ for: settings.size, source: a, line: 3, quote: Memory 256 }}\n"
        ));
        let mut report = Report::new();
        {
            let c = checker();
            c.check_evidence(&mut d, &HashMap::new(), &mut report, &top, &c.protocols);
        }
        assert_eq!(
            lines(&report),
            [
                "error[evidence] part: ports.p has no evidence entry, but placeholder_values is false",
                "warning[evidence] part: no evidence entry uses the source 'b'",
                "not-checked[source-copy] part: source 'b': no copy was stored, so its quotes were not compared",
                "error[quote] part: ports.p.voltage is ['5V', '6V'], but the quote does not hold 6. If it follows from the quote, write 'how: derived', 'by' and 'why'",
                "error[quote] part: ports.p.voltage: line 1 of 'a' does not hold this text. Line 2 does",
                "not-checked[weak-evidence] part: settings.size: the limit or choice 512 is not in its quotes",
            ]
        );
        assert_eq!(d.strings("x-weak"), ["settings.size"]);
        std::fs::remove_dir_all(top).unwrap();
    }
}
