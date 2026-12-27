//! "Does it all fit together?": the order of all checks, and the rules for one part at a time.
//!
//! The order of the checks is the order of the findings, so it must stay as it is.

use crate::library::Library;
use crate::model::{End, Link, Model, Part};
use crate::place::Thing;
use crate::ports::POWER_KEYS;
use crate::registers::not_built;
use crate::report::{Level, Report};
use crate::wording::{names, names_or_none, show_or_none};
use crate::work::Budget;
use indexmap::IndexMap;
use mm_types::{Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Which link a port is on, by the names of its part and itself.
pub(crate) type Used<'m> = HashMap<(&'m str, &'m str), &'m str>;

impl Model<'_> {
    /// All checks of the flat system.
    pub(crate) fn check(&self, report: &mut Report) {
        self.tell_guesses(report);
        let mut used = Used::new();
        let work = &self.checker.work;
        for (path, link) in &self.links {
            work.begin(|| format!("the link {path}"));
            if !work.look(1 + link.ends.len()) {
                return;
            }
            self.check_ends(path, link, &Used::new(), &mut used, report);
            self.check_link(path, link, report);
            if work.is_over() || report.is_full() {
                return;
            }
        }
        // The links at each part, in their order.
        let mut links_at: HashMap<&str, Vec<(&str, &End)>> = HashMap::new();
        for (path, link) in &self.links {
            for end in &link.ends {
                links_at.entry(&end.part).or_default().push((path, end));
            }
        }
        for (path, part) in &self.parts {
            work.begin(|| format!("the part {path}"));
            if !work.look(1 + 2 * part.settings.len() + part.ports.len()) {
                return;
            }
            self.check_shared_pins(path, part, &used, report);
            self.check_part(path, part, links_at.get(path.as_str()).map_or(&[], Vec::as_slice), report);
            if work.is_over() || report.is_full() {
                return;
            }
        }
        self.check_open_stops(&used, report);
        self.check_bodies(report);
        if work.is_over() {
            return;
        }
        self.check_chains(report);
        if self.is_alone {
            // Whether these find anything is all that can be said about an assembly without a project.
            let mut found = Report::new();
            self.check_time(&mut found);
            self.check_world(&mut found);
            if !found.items().is_empty() {
                let message = "an assembly alone has no world and no time. What depends on them is checked in a project that uses this assembly";
                report.add(Level::NotChecked, "needs-project", &self.at, message);
            }
        } else {
            self.check_time(report);
            self.check_world(report);
        }
        self.check_flows(report);
        if !work.is_over() {
            self.check_networks(report);
        }
        work.begin(|| "circles of links".to_string());
        self.check_circles(report);
    }

    /// Which ports are on a link, and on which one. For [`Model::check_one_link`].
    pub(crate) fn port_uses(&self) -> Used<'_> {
        self.links.iter().flat_map(|(path, link)| link.ends.iter().map(move |end| ((end.part.as_str(), end.port.as_str()), path.as_str()))).collect()
    }

    /// All rules about one link more, from [`Model::build_link`], as if it were the last link of the system.
    /// The system stays as it is, so there is nothing to take out again.
    pub(crate) fn check_one_link(&self, path: &str, link: &Link, uses: &Used, report: &mut Report) {
        let work = &self.checker.work;
        work.restart(Budget::Project);
        work.begin(|| format!("the link {path}"));
        if work.look(1 + link.ends.len()) {
            self.check_ends(path, link, uses, &mut Used::new(), report);
            self.check_link(path, link, report);
            self.check_chain(path, link, report);
            self.check_one_circle(path, link, report);
        }
        if let Some(message) = work.too_much("this question") {
            self.error(report, "too-large", Thing::Link(path), message);
        }
    }

    /// The ports of one link: is one of them used twice, and what is not known about them?
    /// `before` holds the uses by other links. The uses by this one go into `used`.
    fn check_ends<'l>(&self, path: &'l str, link: &'l Link, before: &Used, used: &mut Used<'l>, report: &mut Report) {
        for end in &link.ends {
            let (place, name) = (Thing::Port(&end.part, &end.port), (end.part.as_str(), end.port.as_str()));
            let port = &self.parts[&end.part].ports[&end.port];
            let first = used.insert(name, path).or_else(|| before.get(&name).copied());
            if let Some(first) = first.filter(|_| self.type_of(port).str("class") != Some("air")) {
                self.error(report, "port-used-twice", place, format!("is on both {first} and {path}"));
            }
            for key in port.strings("unknown") {
                // The signal voltage and power have remarks of their own.
                if !port.has(key) && !matches!(key, "connector" | "label" | "level") && !POWER_KEYS.contains(&key) {
                    self.note(report, "unknown-value", place, format!("nobody found its {key}, so it was not compared"));
                }
            }
        }
    }

    /// Parts and links whose values are invented as a whole. One finding for all of them.
    fn tell_guesses(&self, report: &mut Report) {
        if !self.placeholders.is_empty() {
            let message = format!("{} parts are generic. All their values are invented: {}", self.placeholders.len(), self.placeholders.join(", "));
            report.add(Level::Placeholder, "generic-parts", &self.at, message);
        }
        let has_default = |facts: &Map| facts.values().any(|x| x.has("default"));
        let guessed: Vec<String> = self
            .links
            .iter()
            .filter(|(_, l)| l.def.flag("placeholder_values") && (has_default(l.def.map("settings")) || has_default(l.def.map("conditions"))))
            .map(|(path, l)| format!("{path} ({})", l.def.text("id")))
            .collect();
        if !guessed.is_empty() {
            report.notice("generic-links", &self.at, format!("{} links have a type with invented default values: {}", guessed.len(), guessed.join(", ")));
        }
    }

    /// What the user should know before a run. Once for each project.
    pub(crate) fn tell(&self, report: &mut Report) {
        let nothing = Value::new_map();
        // The code of a way that does not exist yet.
        let planned_code = |way: &'_ Value, library: &Option<Arc<Library>>| -> Vec<String> {
            let named = [("behaviour", "behaviours"), ("adapter", "adapters")].into_iter().filter_map(|(key, table)| Some((table, way.str(key)?)));
            let is_planned = |(table, name): &(&str, &str)| library.as_ref().and_then(|library| library.code(table, name)).is_some_and(|how| how.flag("planned"));
            named.filter(is_planned).map(|(_, name)| name.to_string()).collect()
        };
        let mut planned: BTreeSet<String> = BTreeSet::new();
        let (mut parts, mut links) = (0, 0);
        for link in self.links.values() {
            let way = link.way.as_ref().and_then(|way| link.def.map("ways").get(way)).unwrap_or(&nothing);
            let code = planned_code(way, &link.library);
            links += code.len();
            planned.extend(code);
        }
        for (path, part) in &self.parts {
            let code = planned_code(part.way_facts(), &part.library);
            parts += code.len();
            planned.extend(code.iter().cloned());
            // The missing code is told below, and that is reason enough.
            let missing = part.def.get("registers").filter(|_| code.is_empty() && !part.is_off()).map(not_built).unwrap_or_default();
            if !missing.is_empty() {
                let message = format!("can be checked, but not run: its registers need what is not built yet ({})", names(&missing));
                self.add_finding(report, Level::Notice, "cannot-run-yet", Thing::Part(path), message);
            }
            let asks = part.def.strings("permissions");
            if !asks.is_empty() {
                let message = format!("{} asks for: {}. Nobody has granted it. You grant it on your PC, not in this file", part.def.text("id"), asks.join(", "));
                self.add_finding(report, Level::Notice, "asks-permission", Thing::Part(path), message);
            }
        }
        if !planned.is_empty() {
            let sum = match (parts, links) {
                (parts, 0) => format!("{parts} parts"),
                (0, links) => format!("{links} links"),
                (parts, links) => format!("{parts} parts and {links} links"),
            };
            let message = format!("can be checked, but not run: the code of {sum} does not exist yet ({})", names(&planned));
            report.notice("cannot-run-yet", &self.at, message);
        }
        let silent: Vec<&str> = self.parts.iter().filter(|(_, part)| self.sends_untold_messages(part)).map(|(path, _)| path.as_str()).collect();
        if !silent.is_empty() {
            report.notice("message-content", &self.at, format!("nobody says which messages these models send: {}", silent.join(", ")));
        }
    }

    /// Is this a model with a protocol that has a list of messages, and nobody says which of them it sends?
    fn sends_untold_messages(&self, part: &Part) -> bool {
        let told: HashSet<&str> = part.def.map("messages").values().map(|m| m.text("protocol")).collect();
        let has_messages = |protocol: &str| self.protocols.get(protocol).is_some_and(|p| p.has("messages"));
        part.way_facts().str("kind") == Some("model") && part.ports.values().flat_map(|p| p.strings("protocols")).any(|p| has_messages(p) && !told.contains(p))
    }

    /// Ports that share pins inside the part: only one of them can be used.
    fn check_shared_pins(&self, path: &str, part: &Part, used: &Used, report: &mut Report) {
        for group in part.def.list("only_one_of") {
            let members = group.strings("ports");
            if !self.checker.work.spend(members.len().saturating_mul(part.ports.len())) {
                return;
            }
            let is_member = |name: &str, port: &Value| members.contains(&name) || members.contains(&port.text("base"));
            let both: Vec<&str> =
                part.ports.iter().filter(|(name, port)| is_member(name, port) && used.contains_key(&(path, name.as_str()))).map(|(name, _)| name.as_str()).collect();
            if both.len() > 1 {
                self.error(report, "shared-pins", Thing::Part(path), format!("{} cannot be used together: {}", both.join(" and "), group.text("why")));
            }
        }
    }

    /// The way to run a part, and what the user loads into it.
    fn check_part(&self, path: &str, part: &Part, links: &[(&str, &End)], report: &mut Report) {
        let (d, id) = (&part.def, part.def.text("id"));
        let ways = d.map("ways");
        self.check_stand_in(path, part, report);
        if ways.is_empty() {
            self.warning(report, "silent", Thing::Part(path), "has no way to run yet. It will be silent in a run");
        } else if part.is_off() {
            return;
        } else if !part.way.as_ref().is_some_and(|w| ways.contains_key(w)) {
            self.error(report, "unknown-way", Thing::Part(path), format!("{id} has no way '{}'. It has: {}", way_name(&part.way), names(ways.keys())));
            return;
        }
        self.check_payload(path, part, report);
        let usable = part.way_facts().strings("can_use");
        if usable.is_empty() {
            return;
        }
        for (link_path, end) in links {
            let type_ = self.type_of(&part.ports[&end.port]);
            if type_.str("class") != Some("power") && !usable.contains(&type_.text("medium")) {
                let message =
                    format!("{} is on {link_path}, but with way '{}' a program cannot use a port of this kind. It can use: {}", end.port, way_name(&part.way), usable.join(", "));
                self.error(report, "port-not-reachable", Thing::Part(path), message);
            }
        }
    }

    /// Files, programs and images: is there a place for each, and is everything there that is needed?
    fn check_payload(&self, path: &str, part: &Part, report: &mut Report) {
        let nothing = Value::new_map();
        let (d, id, run) = (&part.def, part.def.text("id"), &part.run);
        let (ways, way) = (d.map("ways"), way_name(&part.way));
        let payload = d.get("payload").unwrap_or(&nothing);
        let kind = part.way_facts().str("kind");
        let (slots, given) = (payload.map("files"), run.map("files"));
        for file in given.keys() {
            let has_place = if file.starts_with('/') { payload.flag("files_anywhere") } else { slots.contains_key(file) };
            if !has_place {
                self.error(report, "payload", Thing::Part(path), format!("{id} has no place for the file '{file}'. It takes: {}", names_or_none(slots.keys())));
            }
        }
        for (file, slot) in slots {
            if part.way.as_deref().is_some_and(|w| slot.strings("needed_by").contains(&w)) && !given.contains_key(file) {
                self.error(report, "payload", Thing::Part(path), format!("way '{way}' needs run.files.{file}: {}", slot.text("help")));
            }
        }
        if run.flag("gpu") && kind == Some("program") && !part.way_facts().flag("gpu") {
            let with_one = names_or_none(ways.iter().filter(|(_, w)| w.flag("gpu")).map(|(n, _)| n));
            self.error(report, "payload", Thing::Part(path), format!("run.gpu: way '{way}' has no graphics card. Ways with one: {with_one}"));
        }
        let mut importers: IndexMap<&str, String> =
            slots.iter().filter(|(file, _)| given.contains_key(*file)).filter_map(|(file, slot)| Some((file.as_str(), slot.str("importer")?.to_string()))).collect();
        importers.extend(run.map("settings_files").iter().map(|(file, importer)| (file.as_str(), importer.show())));
        for (file, importer) in importers {
            let is_known = self.libraries.values().any(|library| library.code("importers", &importer).is_some());
            if !is_known && !self.libraries.values().all(|library| library.lacks_code("importers", &importer) == Some(Level::Error)) {
                let message = format!("run.settings_files: nobody knows the importer '{importer}'. A library that could not be read may list it");
                self.note(report, "unknown-behaviour", Thing::Part(path), message);
            } else if is_known {
                self.note(report, "settings-file", Thing::Part(path), format!("'{file}' was not read, because no importer can be run yet"));
            } else {
                let message = format!("run.settings_files: importer '{importer}' is not listed in library.yaml under importers");
                self.error(report, "unknown-behaviour", Thing::Part(path), message);
            }
        }
        if run.has("programs") && !payload.flag("programs") || run.has("image") && !payload.has("image") {
            self.error(report, "payload", Thing::Part(path), format!("{id} does not run Linux programs"));
        }
        if payload.str("image") == Some("required") && kind == Some("program") {
            if !run.truthy() {
                self.warning(report, "silent", Thing::Part(path), "has no 'run', so it runs nothing");
            } else if !run.has("image") {
                self.error(report, "payload", Thing::Part(path), "run.image is needed");
            }
        }
    }

    /// Parts that read the world: does the project say enough about it?
    fn check_world(&self, report: &mut Report) {
        let world = &self.world;
        let sky = world.map("sky");
        for (path, part) in &self.parts {
            let way = part.way_facts();
            if matches!(way.str("kind"), Some("replay" | "real")) || part.is_off() {
                continue;
            }
            let reads: HashSet<&str> = part.def.strings("reads").into_iter().chain(way.strings("reads")).collect();
            let has_origin = world.has("origin");
            // One missing origin is one mistake, whatever the part needs it for.
            let mut needs: Vec<String> = Vec::new();
            if !has_origin {
                needs.extend(reads.contains("satellites").then(|| "receives positioning satellites".to_string()));
                needs.extend(["place", "altitude"].iter().filter(|word| reads.contains(*word)).map(|word| format!("reads its {word} on Earth")));
            }
            if !needs.is_empty() {
                self.error(report, "needs-origin", Thing::Part(path), format!("{}, so world.origin must say where on Earth the world is", needs.join(" and ")));
            }
            if reads.contains("satellites") && !sky.contains_key("positioning") {
                self.note(report, "sky", Thing::Part(path), "world.sky.positioning is not given, so nobody knows which satellites it will see");
            }
            if reads.contains("magnetic_field") && !has_origin && needs.is_empty() && !world.has("magnetic_field") {
                self.note(report, "world-value", Thing::Part(path), "measures the magnetic field, but neither world.origin nor world.magnetic_field is given");
            }
            for word in ["pressure", "temperature"] {
                if reads.contains(word) && !world.has(word) {
                    self.note(report, "world-value", Thing::Part(path), format!("measures {word} of the air, but world.{word} is not given"));
                }
            }
            if reads.contains("sky_view") && !reads.contains("satellites") && !sky.contains_key("communication") {
                self.note(report, "sky", Thing::Part(path), "world.sky.communication is not given, so nobody knows which satellites it will see");
            }
        }
        if world.has("radio_region") {
            self.note(report, "radio-region", Thing::Place("world", None), "there are no radio rules in the library yet, so frequencies and powers were not compared with them");
        }
    }

    /// Parts that cannot wait need real time, and the project must say so openly.
    fn check_time(&self, report: &mut Report) {
        if self.time.get("mode").and_then(Value::as_str) == Some("real") {
            return;
        }
        for (path, part) in &self.parts {
            let way = part.way_facts();
            let why = if way.str("kind") == Some("real") {
                "is a real device"
            } else if way.str("runs_on") == Some("pc-kernel") {
                "runs on this PC's own Linux"
            } else {
                continue;
            };
            let message = format!("{why} (way '{}'), so it cannot wait for simulated time. Set time.mode to real. The run will then not repeat exactly", way_name(&part.way));
            self.error(report, "real-time", Thing::Part(path), message);
        }
    }

    /// Frames that pass through parts: only on tight chains, and only through models.
    fn check_chains(&self, report: &mut Report) {
        for (path, link) in &self.links {
            self.check_chain(path, link, report);
        }
    }

    fn check_chain(&self, path: &str, link: &Link, report: &mut Report) {
        let is_tight = link.def.flag("tight_chain");
        let passes = |part: &Part, port: &str| part.def.strings("passes_on").contains(&part.ports[port].text("base"));
        let passing: Vec<&str> = link.ends.iter().filter(|e| passes(&self.parts[&e.part], &e.port)).map(|e| e.part.as_str()).collect();
        if is_tight && passing.is_empty() {
            self.error(report, "tight-chain", Thing::Link(path), format!("{} is for parts that pass frames on, and neither end does", link.def.text("name")));
        }
        if !is_tight && passing.len() == 2 {
            let message = format!("{} pass frames on within a very short time. Join them with a link type that is a tight chain", passing.join(" and "));
            self.error(report, "tight-chain", Thing::Link(path), message);
        }
        for part in passing.into_iter().filter(|_| is_tight) {
            if let Some(kind) = self.parts[part].way_facts().str("kind").filter(|k| *k != "model") {
                let message = format!("runs as '{kind}', but the parts of a tight chain run together, so each must be a model");
                self.error(report, "tight-chain", Thing::Part(part), message);
            }
        }
    }
}

/// The name of a way for a message.
pub(crate) fn way_name(way: &Option<String>) -> String {
    way.clone().unwrap_or_else(|| show_or_none(None))
}

#[cfg(test)]
mod tests {
    use crate::model::Libraries;
    use crate::report::Report;
    use crate::testing::{checker, data, lines, parts_and_links, project};

    #[test]
    fn what_a_program_needs() {
        let board = |more: &str| project(&format!("components: {{ a: {{ type: lib/board, version: a, {more} }} }}"));
        assert!(board("run: { image: x, files: { params: ./x } }").is_empty());
        assert_eq!(
            board("run: { gpu: true, files: { other: ./x, /app: ./y } }"),
            [
                "error[payload] p a: board has no place for the file 'other'. It takes: params",
                "error[payload] p a: board has no place for the file '/app'. It takes: params",
                "error[payload] p a: way 'linux' needs run.files.params: The settings",
                "error[payload] p a: run.gpu: way 'linux' has no graphics card. Ways with one: none",
                "error[payload] p a: run.image is needed",
            ]
        );
        assert_eq!(board("way: x"), ["error[unknown-way] p a: board has no way 'x'. It has: linux, bench"]);
        assert_eq!(
            board("way: bench"),
            ["error[real-time] p a: is a real device (way 'bench'), so it cannot wait for simulated time. Set time.mode to real. The run will then not repeat exactly"]
        );
    }

    #[test]
    fn what_a_part_reads_from_the_world() {
        let gps = |world: &str| project(&format!("world: {world}\nbodies: {{ b: {{ motion: fixed }} }}\ncomponents: {{ g: {{ type: lib/gps, body: b }} }}"));
        assert_eq!(
            gps("{ seed: 1 }"),
            [
                "error[needs-origin] p g: receives positioning satellites, so world.origin must say where on Earth the world is",
                "not-checked[sky] p g: world.sky.positioning is not given, so nobody knows which satellites it will see",
            ]
        );
        assert!(gps("{ origin: { latitude: 1deg }, sky: { positioning: ./x } }").is_empty());
        // One missing origin, one finding for each part. Who needs it only for the magnetic field can do without.
        assert_eq!(
            project("world: { seed: 1 }\nbodies: { b: { motion: fixed } }\ncomponents: { s: { type: lib/survey, body: b }, c: { type: lib/compass, body: b } }"),
            [
                "error[needs-origin] p s: reads its place on Earth and reads its altitude on Earth, so world.origin must say where on Earth the world is",
                "not-checked[world-value] p c: measures the magnetic field, but neither world.origin nor world.magnetic_field is given",
            ]
        );
    }

    /// One link more is checked as if it stood at the end of the file, and the system stays as it was.
    #[test]
    fn one_link_more_gets_the_findings_of_a_real_check() {
        const PARTS: &str = "components:
  a: { type: unknown, has_ports: { p: { type: gpio, count: 3, level: 5V, role: output }, u: { type: uart, unknown: [baud], level: 5V }, e: { type: 100base-tx } } }
  b: { type: unknown, has_ports: { p: { type: gpio, count: 3, level: 3.3V, role: input, pull: up }, e: { type: 1000base-t } } }
links:
  first: { cable: lib/wire, ports: [a.p1, b.p1] }\n";
        let checker = checker();
        let libraries: Libraries = [("lib".to_string(), parts_and_links())].into_iter().collect();
        let system = |text: &str| {
            let mut report = Report::new();
            let model = checker.check_variants("p", &data(text), &libraries, &checker.protocols, false, &mut report).unwrap();
            (model, lines(&report))
        };
        let (model, before) = system(PARTS);
        let uses = model.port_uses();
        let asked = [
            ("{ cable: lib/wire, ports: [a.p2, b.p2] }", 1),
            ("{ cable: lib/wire, ports: [a.p1, b.p2] }", 2),
            ("{ cable: lib/wire, ports: [a.p2, a.p2] }", 2),
            ("{ cable: lib/wire, ports: [a.u, b.p3] }", 2),
            ("{ cable: lib/wire, ports: [a.e, b.p3] }", 2),
            ("{ cable: lib/patch, ports: [a.e, b.e] }", 0),
            ("{ cable: lib/wrong, ports: [a.e, b.e] }", 1),
        ];
        for (link, many) in asked {
            let mut report = Report::new();
            let built = model.build_link("", "new", &data(link), &libraries, &mut report);
            if let Some(built) = built {
                model.check_one_link("new", &built, &uses, &mut report);
            }
            let found = lines(&report);
            let (_, all) = system(&format!("{PARTS}  new: {link}\n"));
            let wanted: Vec<String> = all.into_iter().filter(|line| !before.contains(line)).collect();
            assert_eq!(found, wanted, "{link}");
            assert_eq!(found.len(), many, "{link}: {found:?}");
        }
        let mut again = Report::new();
        model.check(&mut again);
        assert_eq!((model.links.len(), model.size()), (1, 3));
        assert!(!model.is_too_large());
        let of_check = |all: &[String]| all.iter().filter(|line| line.contains(" p ")).cloned().collect::<Vec<_>>();
        assert_eq!(of_check(&lines(&again)), of_check(&before));
    }
}
