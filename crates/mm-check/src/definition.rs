//! The rules for a definition: one component, link type or assembly on its own.
//!
//! The order of the checks is the order of the findings, so it must stay as it is.

use crate::checker::Checker;
use crate::events::never_right;
use crate::evidence::paths_of;
use crate::library::Library;
use crate::place::At;
use crate::ports::expand_ports;
use crate::report::{Level, Report};
use crate::values::{compare, overlay, weight};
use crate::wording::{names, show_or_none};
use indexmap::IndexMap;
use mm_types::{Map, Value, with_article};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashSet};

/// Names that have a meaning of their own in a path, so that no definition can use them for a port, a setting and so on.
pub const RESERVED: [&str; 6] = ["world", "bodies", "time", "run", "way", "powered"];

/// All versions of one definition can take so many bytes when they are written out.
const MAX_VERSIONS_WEIGHT: usize = 512 * 1024 * 1024;

/// The names in one group of a definition.
fn keys(group: &Map) -> Vec<&str> {
    group.keys().map(String::as_str).collect()
}

/// A path such as `gps.rate` must mean one thing, so a name can stand only once in all groups of a definition.
fn check_names<const N: usize>(at: &str, groups: [(&'static str, Vec<&str>); N], report: &mut Report) {
    let mut seen: IndexMap<&str, &str> = IndexMap::new();
    for (group, names) in groups {
        for name in names {
            if seen.contains_key(name) || RESERVED.contains(&name) {
                let first = seen.get(name).unwrap_or(&"the built-in names");
                report.error("name-clash", at, format!("'{name}' in {group} is already used in {first}"));
            }
            seen.insert(name, group);
        }
    }
}

impl Checker {
    /// Check a definition that was read, and written out if it is based on another one.
    pub(crate) fn check_definition(&self, d: &Value, report: &mut Report, library: &Library) {
        let at = d.text("id");
        let versions = d.map("versions");
        // Each version is checked as a whole definition, so the work is their product.
        if versions.len().saturating_mul(weight(d)) > MAX_VERSIONS_WEIGHT {
            let message =
                format!("versions: {} versions of a definition of this size need more than {} MiB when all are written out", versions.len(), MAX_VERSIONS_WEIGHT / 1024 / 1024);
            report.error("too-large", at, message);
            return;
        }
        for (version, changes) in versions {
            let without = |of: &Value, key: &str| -> Map { of.as_map().into_iter().flatten().filter(|(k, _)| *k != key).map(|(k, v)| (k.clone(), v.clone())).collect() };
            let name = format!("{at} version {version}");
            let mut one = Value::Map(overlay(&without(d, "versions"), &without(changes, "help")));
            if self.check_schema(&one, "component", report, &At::from(&name), None) {
                if let Some(map) = one.as_map_mut() {
                    map.insert("id".to_string(), Value::from(name));
                }
                self.check_definition(&one, report, library);
            }
        }
        self.work.begin(|| format!("the definition {at}"));
        // The size of the data stands for the comparisons, because most rules look at each value once.
        if !self.work.spend(weight(d) / 8) {
            return;
        }
        match d.text("kind") {
            "assembly" => {
                check_names(at, [("ports", keys(d.map("ports"))), ("settings", keys(d.map("settings")))], report);
                self.check_settings(d, report);
                self.check_handed_on(d, library, report);
                return;
            }
            "component" => self.check_component(d, report, library),
            _ => self.check_link_type(d, report),
        }
        self.check_ways(d, report, library);
        self.check_settings(d, report);
        for group in ["faults", "outputs"] {
            for (name, member) in d.map(group) {
                let type_ = member.str("type").unwrap_or("switch");
                if !self.is_value_type(Some(type_), &["whole", "number", "switch", "text"]) {
                    report.error("unknown-value-type", at, format!("{group}.{name}: '{type_}'"));
                }
            }
        }
    }

    /// The rules that only a component has.
    fn check_component(&self, d: &Value, report: &mut Report, library: &Library) {
        let at = d.text("id");
        let ports = match expand_ports(d.map("ports")) {
            Ok(ports) => ports,
            Err(why) => {
                report.error("too-large", at, format!("ports.{why}"));
                return;
            }
        };
        check_names(at, [("ports", keys(&ports)), ("settings", keys(d.map("settings"))), ("faults", keys(d.map("faults"))), ("outputs", keys(d.map("outputs")))], report);
        for (name, port) in d.map("ports") {
            let place = At::from(format!("{at}.{name}"));
            self.check_port(&place, port, &library.protocols, report);
            if port.has("count") && (port.has("address") || port.has("mac")) {
                let message = "a port with a count means several ports, and they cannot share one address. Leave it out, or write the ports one by one";
                report.error("bad-value", &place, message);
            }
            self.check_channels(&place, port, d, report);
        }
        self.check_registers(d, &ports, report);
        self.check_messages(d, &ports, report, library);
        self.check_pin_pool(d, report);
        check_sharing(d, &ports, report);
        for key in ["one_network", "passes_on"] {
            for name in d.strings(key) {
                if !d.map("ports").contains_key(name) {
                    report.error("unknown-port", at, format!("{key} names '{name}', which is not a port"));
                }
            }
        }
        self.check_setup(d, &ports, report, library);
        let ways = d.map("ways");
        for (slot, file) in d.get("payload").map(|p| p.map("files")).into_iter().flatten() {
            if let Some((importer, level)) = file.str("importer").and_then(|i| Some((i, library.lacks_code("importers", i)?))) {
                report.add(level, "unknown-behaviour", at, format!("file '{slot}': importer '{importer}' is not listed in library.yaml under importers{}", or_unread(level)));
            }
            for way in file.strings("needed_by") {
                if !ways.contains_key(way) {
                    report.error("unknown-way", at, format!("file '{slot}' is needed by '{way}', which is not in ways"));
                }
            }
        }
        self.check_world_items(d, report);
        for place in std::iter::once(d).chain(ways.values()) {
            for port in place.map("host_ports").keys() {
                if !d.map("ports").contains_key(port) {
                    report.error("unknown-port", at, format!("host_ports names '{port}', which is not a port"));
                }
            }
        }
    }

    /// What a definition and its ways read from the world and write to it.
    fn check_world_items(&self, d: &Value, report: &mut Report) {
        for place in std::iter::once(d).chain(d.map("ways").values()) {
            for word in ["reads", "writes"] {
                let known = self.vocab.get("world").map(|w| w.map(word));
                for item in place.strings(word) {
                    if !known.is_some_and(|k| k.contains_key(item)) {
                        report.error("unknown-world-item", d.text("id"), format!("{word}: '{item}' is not known"));
                    }
                }
            }
        }
    }

    /// A radio port whose frequency follows from a channel number.
    fn check_channels(&self, place: &At, port: &Value, d: &Value, report: &mut Report) {
        let Some(channels) = port.get("channels") else {
            return;
        };
        let setting = channels.text("setting");
        if d.map("settings").get(setting).and_then(|s| s.str("type")) != Some("whole") {
            report.error("channels", place, format!("channels needs a setting '{setting}' of type whole"));
        }
        if port.has("frequency") {
            report.error("channels", place, "the frequency follows from the channel, so it must not be written too");
        }
        for key in ["first", "step"] {
            if let Some(Err(e)) = channels.get(key).map(|v| self.check_value(v, "frequency", None)) {
                report.error("bad-value", place, format!("channels.{key}: {e}"));
            }
        }
    }

    /// The rules that only a link type has.
    /// Can a test break a link of this type in the way that the definition says?
    fn break_test(&self, d: &Value, test: &Value) -> Result<(), String> {
        let shows = test.text("shows");
        let output = d.map("outputs").get(shows).or_else(|| self.vocab.map("link_outputs").get(shows));
        match output.map(|output| output.text("type")) {
            None => return Err(format!("shows: this type has no output '{shows}'")),
            Some("whole") => {}
            Some(type_) => return Err(format!("shows: '{shows}' is {}, but a number that only rises is needed", with_article(type_))),
        }
        let Some(slow) = test.get("slow") else { return Ok(()) };
        let (name, spec) = match (slow.str("set"), slow.str("each_port")) {
            (Some(name), _) => {
                let fault = d.map("faults").get(name);
                (
                    name,
                    fault
                        .or_else(|| self.vocab.map("conditions").get(name).filter(|_| d.map("conditions").contains_key(name)))
                        .ok_or_else(|| format!("slow.set: this type has no condition and no fault '{name}'"))?,
                )
            }
            (None, name) => {
                let name = name.unwrap_or("");
                (name, self.vocab.map("port_settings").get(name).ok_or_else(|| format!("slow.each_port: no port has a value '{name}'"))?)
            }
        };
        let to = slow.get("to").ok_or("slow: 'to' is missing")?;
        self.check_value(to, spec.text("type"), Some(spec)).map_err(|e| format!("slow.to: {name}: {e}"))?;
        never_right(self, name, to).map_or(Ok(()), |why| Err(format!("slow.to: {name}: {why}")))
    }

    fn check_link_type(&self, d: &Value, report: &mut Report) {
        let at = d.text("id");
        let groups = ["conditions", "settings", "faults", "outputs"].map(|group| (group, keys(d.map(group))));
        check_names(at, groups, report);
        self.check_world_items(d, report);
        let direct = d.strings("joins");
        let joined: Vec<&str> = d.map("sides").values().flat_map(|s| s.strings("joins")).collect();
        for medium in direct.iter().chain(&joined) {
            if !self.is_medium(medium) {
                report.error("unknown-medium", at, format!("joins '{medium}', which is not a medium in vocabulary/port-types.yaml"));
            }
        }
        let twice: BTreeSet<&str> = joined.iter().copied().filter(|m| joined.iter().filter(|x| *x == m).count() > 1).collect();
        for medium in twice {
            report.error("service-sides", at, format!("two sides join '{medium}', so nobody can tell from a port on which side it belongs"));
        }
        for medium in d.strings("usual_for") {
            if !direct.contains(&medium) && !joined.contains(&medium) {
                report.error("usual-link", at, format!("usual_for names '{medium}', which this link does not join"));
            }
        }
        for (name, condition) in d.map("conditions") {
            if name == "queue" && d.text("shape") != "service" {
                let message = "only a service has a waiting line of its own. For other links it is in the sending port (send_queue)";
                report.error("unknown-condition", at, message);
            }
            let spec = self.vocab.map("conditions").get(name);
            let type_ = spec.map_or("", |c| c.text("type"));
            if let Some(Err(e)) = condition.get("default").map(|v| self.check_value(v, type_, spec)) {
                report.error("bad-value", at, format!("conditions.{name}: default {e}"));
            }
        }
        if d.map("conditions").contains_key("jitter") && !d.has("keeps_order") {
            report.error("keeps-order", at, "it has jitter, so 'keeps_order' must say whether a late packet can be overtaken");
        }
        if joined.contains(&"satcom") && !joined.contains(&"service-feed") {
            report.error("ground-side", at, "a satellite service needs a side for the ground, that joins service-feed. Otherwise the data ends nowhere");
        }
        if let Some(test) = d.get("break_test") {
            if let Err(why) = self.break_test(d, test) {
                report.error("break-test", at, format!("break_test.{why}"));
            }
        }
        match d.get("smallest_delay").map(|v| self.units.nanoseconds(v)) {
            Some(Ok(delay)) if delay <= 0 => {
                report.error("zero-delay", at, "smallest_delay must be more than zero. Otherwise time could stand still for ever");
            }
            Some(Err(e)) => report.error("bad-value", at, format!("smallest_delay: {e}")),
            _ => {}
        }
    }

    /// The pins of a board that can become ports of several types.
    fn check_pin_pool(&self, d: &Value, report: &mut Report) {
        let at = d.text("id");
        let Some(pool) = d.get("pin_pool") else {
            return;
        };
        for type_ in pool.map("types").keys() {
            if !self.port_type(type_).is_some_and(|t| t.has("pins")) {
                report.error("pin-pool", at, format!("a pin pool cannot make a port of type '{type_}'"));
            }
        }
        if let Some(Err(e)) = pool.get("level").map(|v| self.check_value(v, "voltage", None)) {
            report.error("bad-value", at, format!("pin_pool.level: {e}"));
        }
    }

    /// The conversation by which a program changes stored settings, and built-in radios.
    fn check_setup(&self, d: &Value, ports: &Map, report: &mut Report, library: &Library) {
        let at = d.text("id");
        if let Some(setup) = d.get("setup") {
            let language = setup.text("language");
            library.protocols.check(language, &At::from(format!("{at} setup.language")), report);
            for name in setup.strings("over") {
                match ports.get(name) {
                    None => report.error("setup", at, format!("setup.over names '{name}', which is not a port")),
                    Some(port) if port.has("protocols") && !port.strings("protocols").contains(&language) => {
                        report.error("setup", at, format!("port '{name}' does not speak {language}"));
                    }
                    Some(_) => {}
                }
            }
            for path in setup.strings("can_change") {
                // "port.key" is a value of a port, and a single name is a setting of the part.
                let exists = match path.split_once('.') {
                    Some((port, key)) => ports.get(port).and_then(|p| self.port_type(p.text("type"))).is_some_and(|t| t.strings("settings").contains(&key)),
                    None => d.map("settings").contains_key(path),
                };
                if !exists {
                    report.error("setup", at, format!("setup.can_change names '{path}', which is not a setting or a port value"));
                }
            }
        }
        let ways = d.map("ways");
        if ways.is_empty() || ways.values().any(|w| matches!(w.text("kind"), "model" | "replay")) {
            return;
        }
        for (name, port) in ports {
            let medium = self.port_type(port.text("type")).map_or("", |t| t.text("medium"));
            if matches!(medium, "rf" | "satcom") && !port.has("radio") {
                let message = format!("'{name}' is an antenna, but nothing here is a radio. Name the radio's behaviour with 'radio', or use a separate radio part");
                report.error("radio-behaviour", at, message);
            }
        }
    }

    /// Rules for the ways to run a component or a link type.
    fn check_ways(&self, d: &Value, report: &mut Report, library: &Library) {
        let at = d.text("id");
        let ways = d.map("ways");
        let default_way = d.get("default_way");
        let is_there = default_way.and_then(Value::as_str).is_some_and(|w| ways.contains_key(w));
        if !is_there && (!ways.is_empty() || default_way.is_some()) {
            report.error("unknown-way", at, format!("default_way '{}' is not in ways", show_or_none(default_way)));
        }
        // A definition that starts from another one can take the word and its evidence from there.
        let with_evidence: HashSet<&str> = d.list("evidence").iter().flat_map(paths_of).chain(d.strings("x-supported")).collect();
        for (name, way) in ways {
            if name == "none" {
                report.error("name-clash", at, "'none' is a built-in way (the part is left out of the run)");
            }
            let checked = way.str("checked").unwrap_or("not-checked");
            if checked != "not-checked" && !with_evidence.contains(format!("ways.{name}.checked").as_str()) {
                report.error("evidence", at, format!("way '{name}' says checked: {checked}, but no evidence entry is for ways.{name}.checked"));
            }
            for medium in way.strings("can_use") {
                if !self.is_medium(medium) {
                    let message = format!("way '{name}': can_use names '{medium}', which is not a medium in vocabulary/port-types.yaml");
                    report.error("unknown-medium", at, message);
                }
            }
            for (key, table) in [("behaviour", "behaviours"), ("adapter", "adapters")] {
                if let Some((code, level)) = way.str(key).and_then(|c| Some((c, library.lacks_code(table, c)?))) {
                    report.add(level, "unknown-behaviour", at, format!("way '{name}': {key} '{code}' is not listed in library.yaml under {table}{}", or_unread(level)));
                }
            }
            if way.text("kind") == "stepped" && d.text("kind") == "component" {
                for setting in ["step_rate", "steps_per_exchange"] {
                    if !d.map("settings").contains_key(setting) {
                        report.error("stepped-settings", at, format!("way '{name}' is an outside simulator, so the part needs the setting '{setting}'"));
                    }
                }
            }
        }
        let (said, silent): (Vec<_>, Vec<_>) = ways.iter().partition(|(_, w)| w.has("moves"));
        if let (Some((first, _)), false) = (said.first(), silent.is_empty()) {
            let silent = names(silent.iter().map(|(n, _)| n));
            report.error("motion-not-stated", at, format!("way '{first}' says what it moves, but {silent} does not. Every way must say it"));
        }
    }

    fn check_settings(&self, d: &Value, report: &mut Report) {
        for (name, setting) in d.map("settings") {
            self.check_setting(name, setting, d, report);
        }
    }

    /// One setting: its type, its choices, the ports that it names, and its default value.
    fn check_setting(&self, name: &str, setting: &Value, d: &Value, report: &mut Report) {
        let at = d.text("id");
        let type_ = setting.str("type");
        if !self.is_value_type(type_, &["whole", "number", "text", "switch", "choice", "file", "position"]) {
            report.error("unknown-value-type", at, format!("settings.{name}: '{}'", show_or_none(setting.get("type"))));
            return;
        }
        let type_ = type_.unwrap_or("");
        if type_ == "choice" && !setting.has("choices") {
            report.error("bad-value", at, format!("settings.{name}: a choice needs 'choices'"));
            return;
        }
        for key in ["must_differ_on", "must_match_on"] {
            for port in setting.strings(key).into_iter().filter(|p| !d.map("ports").contains_key(*p)) {
                match port.strip_prefix("any-") {
                    Some(medium) if self.is_medium(medium) => {}
                    Some(medium) => report.error("unknown-medium", at, format!("settings.{name}: {key} names '{port}', but there is no medium '{medium}'")),
                    None => report.error("unknown-port", at, format!("settings.{name}: {key} names '{port}', which is not a port")),
                }
            }
        }
        let (spec, problems) = self.check_limits(setting, type_);
        for problem in problems {
            report.error("bad-value", at, format!("settings.{name}: {problem}"));
        }
        if let Some(Err(e)) = setting.get("default").map(|v| self.check_value(v, type_, Some(&spec))) {
            report.error("bad-value", at, format!("settings.{name}: default {e}"));
        }
    }

    /// Are the lowest and the highest value of a setting values of its type, and in order? Returns the setting
    /// without the limits that are wrong, so that its default is not compared with them, and what is wrong.
    pub(crate) fn check_limits(&self, setting: &Value, type_: &str) -> (Value, Vec<String>) {
        let has_order = self.is_value_type(Some(type_), &["whole", "number"]);
        let mut spec = setting.clone();
        let mut drop_limit = |key: &str| spec.as_map_mut().and_then(|map| map.shift_remove(key));
        let mut problems = Vec::new();
        let mut good = Vec::new();
        for key in ["min", "max"] {
            let Some(limit) = setting.get(key) else { continue };
            let checked = if has_order { self.check_value(limit, type_, None) } else { Err(format!("{} has no lowest or highest value", with_article(type_))) };
            match checked {
                Ok(value) => good.push((limit, value)),
                Err(e) => {
                    problems.push(format!("{key}{} {e}", if has_order { "" } else { ":" }));
                    drop_limit(key);
                }
            }
        }
        if let [(min, low), (max, high)] = &good[..] {
            if compare(low, high) == Some(Ordering::Greater) {
                problems.push(format!("min {} is above max {}", min.show(), max.show()));
                drop_limit("min");
                drop_limit("max");
            }
        }
        (spec, problems)
    }
}

/// Plugs with several ports, ports on the same pins, and device names of a way: do all these ports exist?
fn check_sharing(d: &Value, ports: &Map, report: &mut Report) {
    let mut groups: Vec<(String, Vec<&str>)> = Vec::new();
    groups.extend(d.map("plugs").iter().map(|(n, plug)| (format!("plugs.{n}"), plug.strings("ports"))));
    groups.extend(d.list("only_one_of").iter().map(|x| ("only_one_of".to_string(), x.strings("ports"))));
    groups.extend(d.map("ways").iter().map(|(n, way)| (format!("ways.{n}.devices"), way.map("devices").keys().map(String::as_str).collect())));
    for (place, names) in groups {
        for name in names {
            if !ports.contains_key(name) && !d.map("ports").contains_key(name) {
                report.error("unknown-port", d.text("id"), format!("{place} names '{name}', which is not a port"));
            }
        }
    }
}

/// What a message adds if the answer is not sure.
fn or_unread(level: Level) -> &'static str {
    if level == Level::NotChecked { ". A library that could not be read may list it" } else { "" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{checker, data, lines};

    fn check(text: &str) -> Vec<String> {
        let library = Library { manifest: data("behaviours: { b: { planned: true } }"), protocols: checker().protocols, ..Library::empty(std::path::Path::new("")) };
        let mut report = Report::new();
        checker().check_definition(&data(text), &mut report, &library);
        lines(&report)
    }

    #[test]
    fn names_are_used_once() {
        let found = check("kind: component\nid: x\nports: { a: { type: can, count: 2 } }\nsettings: { a1: { type: whole }, run: { type: whole }, a: { type: whole } }");
        assert_eq!(found, ["error[name-clash] x: 'a1' in settings is already used in ports", "error[name-clash] x: 'run' in settings is already used in the built-in names"]);
    }

    #[test]
    fn missing_words_are_written_as_none() {
        let found = check("kind: component\nid: x\nsettings: { s: { help: x } }\nways: { m: { kind: model, behaviour: b } }");
        assert_eq!(found, ["error[unknown-way] x: default_way 'None' is not in ways", "error[unknown-value-type] x: settings.s: 'None'"]);
    }

    #[test]
    fn every_way_says_what_it_moves() {
        let found =
            check("kind: component\nid: x\ndefault_way: a\nways: { a: { kind: model, behaviour: b }, c: { kind: model, behaviour: d, moves: nothing }, e: { kind: real } }");
        assert_eq!(
            found,
            [
                "error[unknown-behaviour] x: way 'c': behaviour 'd' is not listed in library.yaml under behaviours",
                "error[motion-not-stated] x: way 'c' says what it moves, but a, e does not. Every way must say it",
            ]
        );
    }

    #[test]
    fn a_link_needs_a_delay_and_known_media() {
        let found = check(
            "kind: link\nid: x\nshape: service\nsides: { a: { joins: [satcom, warp] }, b: { joins: [warp, satcom] } }\nsmallest_delay: 0ms\nconditions: { loss: { default: 5ms } }",
        );
        assert_eq!(
            found,
            [
                "error[unknown-medium] x: joins 'warp', which is not a medium in vocabulary/port-types.yaml",
                "error[service-sides] x: two sides join 'satcom', so nobody can tell from a port on which side it belongs",
                "error[service-sides] x: two sides join 'warp', so nobody can tell from a port on which side it belongs",
                "error[bad-value] x: conditions.loss: default '5ms' is a time, but a ratio is needed",
                "error[ground-side] x: a satellite service needs a side for the ground, that joins service-feed. Otherwise the data ends nowhere",
                "error[zero-delay] x: smallest_delay must be more than zero. Otherwise time could stand still for ever",
            ]
        );
    }

    #[test]
    fn what_a_setup_conversation_can_change() {
        let found = check(
            "kind: component\nid: x\nports: { a: { type: rs232, protocols: [ubx] } }\nsettings: { s: { type: whole } }\n\
             setup: { over: [a, q], language: nmea, can_change: [s, a.baud, a.level, t] }",
        );
        assert_eq!(
            found,
            [
                "error[setup] x: port 'a' does not speak nmea",
                "error[setup] x: setup.over names 'q', which is not a port",
                "error[setup] x: setup.can_change names 'a.level', which is not a setting or a port value",
                "error[setup] x: setup.can_change names 't', which is not a setting or a port value",
            ]
        );
    }
}
