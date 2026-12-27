//! Links of the flat system: which ports they join, and the faults written on them.

use crate::library::Library;
use crate::model::{End, Libraries, Link, Model};
use crate::place::{On, Thing};
use crate::report::Report;
use crate::values::map_weight;
use crate::wording::{names, names_or_none};
use mm_types::{Map, Value, with_article};
use std::sync::Arc;

/// One link can join so many ports.
pub(crate) const MAX_ENDS: usize = 10_000;

/// The four shapes of a link.
pub(crate) const SHAPES: [&str; 4] = ["cable", "bus", "air", "service"];

/// `part.port`: the part, which can be a path, and the port.
pub(crate) fn split_port(reference: &str) -> (&str, &str) {
    reference.rsplit_once('.').unwrap_or((reference, ""))
}

impl Model<'_> {
    /// Add one link. All parts must be there already.
    pub(crate) fn add_link(&mut self, prefix: &str, name: &str, link: &Value, libraries: &Libraries, report: &mut Report) {
        let path = format!("{prefix}{name}");
        if let Some(shape) = SHAPES.into_iter().find(|s| link.has(s)) {
            self.draw_link(prefix, name, shape, link, libraries);
        }
        let Some(added) = self.build_link(prefix, name, link, libraries, report) else {
            self.lose_link(&path);
            self.open_links.push(self.parts_named(prefix, link));
            return;
        };
        if self.has_lost_parts() {
            let named = self.parts_named(prefix, link);
            if named.iter().any(|part| self.is_lost_part(part)) {
                self.cut_links.insert(path.clone());
                if added.def.get("simulated").is_none_or(Value::truthy) {
                    self.open_links.push(named);
                }
            }
        }
        let names: usize = added.ends.iter().map(|end| end.part.len() + end.port.len()).sum();
        self.charge(report, Thing::Link(&path), map_weight(&added.settings) + 2 * names + 256 * added.ends.len());
        self.links.insert(path, added);
    }

    /// One link as the checks need it, with its ports found. It is not part of the system yet.
    /// Nothing if it cannot be a link. The report says why.
    pub(crate) fn build_link(&self, prefix: &str, name: &str, link: &Value, libraries: &Libraries, report: &mut Report) -> Option<Link> {
        let path = format!("{prefix}{name}");
        let shape = SHAPES.into_iter().find(|s| link.has(s))?;
        let found: Option<(&Arc<Value>, &Arc<Library>)> = {
            // An assembly has the type once, so all its copies have one finding.
            let (counted, on) = (self.as_written(prefix, name), On::Link(path.clone()));
            self.find(link.text(shape), libraries, Thing::Place(&counted, Some(&on)), report)
        };
        let (d, library) = found?;
        if d.text("kind") != "link" || d.text("shape") != shape {
            self.error(report, "wrong-kind", Thing::Link(&path), format!("{} is not {}", link.text(shape), with_article(shape)));
            return None;
        }
        if self.count_ends(prefix, link) > MAX_ENDS {
            self.stop(report, Thing::Link(&path), format!("a link can join at most {MAX_ENDS} ports, with all counts written out"));
            return None;
        }
        let conditions = self.conditions(&path, link, d, report);
        let senders = self.senders(prefix, link, d, shape);
        for (end, values) in link.map("from") {
            if !senders.contains(end) {
                let message = if shape == "bus" {
                    "on a bus everybody hears the same, so 'from' has no meaning".to_string()
                } else {
                    format!("from: '{end}' is not one of {}", senders.join(", "))
                };
                self.error(report, "bad-direction", Thing::Link(&path), message);
            }
            self.conditions(&path, values, d, report);
        }
        let mut ends = Vec::new();
        if shape == "service" {
            let (used, sides) = (link.map("ports"), d.map("sides"));
            // First the sides that do not exist, then the sides that are missing. Both in the order of their file.
            for side in used.keys().filter(|s| !sides.contains_key(*s)).chain(sides.keys().filter(|s| !used.contains_key(*s))) {
                let message = format!("the sides of {} are {}; problem with '{side}'", d.text("name"), names(sides.keys()));
                self.error(report, "service-side", Thing::Link(&path), message);
            }
            for (side, ports) in used {
                if let Some(facts) = sides.get(side) {
                    self.join(&path, prefix, shape, d.text("name"), &facts.strings("joins"), ports, Some(side), &mut ends, report);
                }
            }
        } else if let Some(ports) = link.get("ports") {
            self.join(&path, prefix, shape, d.text("name"), &d.strings("joins"), ports, None, &mut ends, report);
        }
        let settings = self.settings(Thing::Link(&path), link.map("settings"), d, report);
        Some(Link {
            def: Arc::clone(d),
            shape,
            ends,
            conditions,
            settings,
            way: link.get("way").or_else(|| d.get("default_way")).map(Value::show),
            from: link.map("from").clone(),
            senders,
            intended: link.map("intended").clone(),
            in_order: link.flag("ports_in_order"),
            library: Some(Arc::clone(library)),
        })
    }

    /// The parts whose ports a link names, also those that could not be written out.
    fn parts_named(&self, prefix: &str, link: &Value) -> Vec<String> {
        let sides = link.map("ports").values().flat_map(|side| side.as_list().unwrap_or_default());
        let mut named = Vec::new();
        for reference in link.list("ports").iter().chain(sides).filter_map(Value::as_str) {
            self.name_parts(&format!("{prefix}{reference}"), &mut named);
        }
        named
    }

    fn name_parts(&self, reference: &str, named: &mut Vec<String>) {
        let (part, port) = split_port(reference);
        match (self.groups.get(part), self.exposed.get(reference)) {
            (Some(copies), _) => copies.iter().for_each(|copy| self.name_parts(&format!("{copy}.{port}"), named)),
            (None, Some(inside)) => self.name_parts(inside, named),
            (None, None) => named.push(part.to_string()),
        }
    }

    /// How many ports a link joins, with all counts written out. It stops counting at the first one above the limit.
    pub(crate) fn count_ends(&self, prefix: &str, link: &Value) -> usize {
        let sides = link.map("ports").values().flat_map(|side| side.as_list().unwrap_or_default());
        let references = link.list("ports").iter().chain(sides).filter_map(Value::as_str);
        let mut count = 0;
        for reference in references {
            self.count_behind(&format!("{prefix}{reference}"), &mut count);
        }
        count
    }

    /// Count the ports that a port path means, in the way in which [`Model::ports_behind`] finds them.
    fn count_behind(&self, reference: &str, count: &mut usize) {
        let (part, port) = split_port(reference);
        if let Some(copies) = self.groups.get(part) {
            for copy in copies {
                if *count > MAX_ENDS {
                    return;
                }
                self.count_behind(&format!("{copy}.{port}"), count);
            }
        } else if let Some(inside) = self.exposed.get(reference) {
            self.count_behind(inside, count);
        } else {
            *count += 1;
        }
    }

    /// Find the ports of a link, or of one side of a service, and put those that this link type can join into `ends`.
    #[allow(clippy::too_many_arguments)] // only `build_link` calls it, twice
    fn join(&self, path: &str, prefix: &str, shape: &str, link_name: &str, media: &[&str], ports: &Value, side: Option<&String>, ends: &mut Vec<End>, report: &mut Report) {
        for reference in ports.as_list().into_iter().flatten().filter_map(Value::as_str) {
            for (part, port) in self.ports_behind(&format!("{prefix}{reference}"), shape, path, report) {
                let type_name = self.parts[&part].ports[&port].text("type");
                // A port type that does not exist was reported where it is written.
                let Some(type_) = self.checker.port_type(type_name) else { continue };
                if media.contains(&type_.text("medium")) {
                    ends.push(End { part, port, side: side.cloned() });
                } else {
                    self.error(report, "wrong-port-kind", Thing::Link(path), format!("{part}.{port} is {type_name}. {link_name} joins {}", media.join(", ")));
                }
            }
        }
    }

    /// Common faults written on a link: does this type have them, and do the values fit?
    fn conditions(&self, path: &str, given: &Value, d: &Value, report: &mut Report) -> Map {
        let mut out = Map::new();
        let known = d.map("conditions");
        for (name, spec) in self.checker.vocab.map("conditions") {
            let Some(value) = given.get(name) else { continue };
            out.insert(name.clone(), value.clone());
            if name != "cut" && !known.contains_key(name) {
                let has = names(known.keys().map(String::as_str).chain(["cut"]));
                self.error(report, "unknown-condition", Thing::Link(path), format!("{} has no '{name}'. It has: {has}", d.text("name")));
            }
            self.check_quantity(report, Thing::Link(path), name, value, spec.text("type"), Some(spec));
        }
        out
    }

    /// The senders that `from` may name: the sides of a service, or the ports as they are written.
    /// A name with a count means every copy. On a bus there are none, because everybody hears the same.
    fn senders(&self, prefix: &str, link: &Value, d: &Value, shape: &str) -> Vec<String> {
        match shape {
            "service" => d.map("sides").keys().cloned().collect(),
            "bus" => Vec::new(),
            _ => {
                let mut out = Vec::new();
                for reference in link.strings("ports") {
                    let (part, port) = split_port(reference);
                    match self.groups.get(&format!("{prefix}{part}")) {
                        Some(copies) => out.extend(copies.iter().map(|copy| format!("{}.{port}", &copy[prefix.len()..]))),
                        None => out.push(reference.to_string()),
                    }
                }
                out
            }
        }
    }

    /// Does this path of an assembly lead to a port that is there? For a name with a count its first copy stands.
    fn has_port_behind(&self, reference: &str) -> bool {
        let (part, port) = split_port(reference);
        if let Some(first) = self.groups.get(part).and_then(|copies| copies.first()) {
            return self.has_port_behind(&format!("{first}.{port}"));
        }
        match self.exposed.get(reference) {
            Some(inside) => self.has_port_behind(inside),
            None => self.parts.get(part).is_some_and(|part| part.ports.contains_key(port)),
        }
    }

    /// The ports that a port path means. A name with a count means every copy.
    pub(crate) fn ports_behind(&self, reference: &str, shape: &str, link: &str, report: &mut Report) -> Vec<(String, String)> {
        let (part, port) = split_port(reference);
        if let Some(copies) = self.groups.get(part) {
            if shape == "cable" {
                let first = copies.first().map_or("", String::as_str);
                self.error(report, "unknown-port", Thing::Link(link), format!("{part} has several copies. A cable needs one, for example {first}.{port}"));
                return Vec::new();
            }
            return copies.iter().flat_map(|copy| self.ports_behind(&format!("{copy}.{port}"), shape, link, report)).collect();
        }
        // A port of an assembly is a name for a port inside it, and that can be a port of an assembly again.
        // Each step leads one assembly further inside, so this ends.
        if let Some(inside) = self.exposed.get(reference) {
            // The assembly was already told that this name leads nowhere, or that the name behind it does.
            let is_told = !self.is_alone && !self.has_port_behind(inside);
            return if is_told { Vec::new() } else { self.ports_behind(inside, shape, link, report) };
        }
        match self.parts.get(part) {
            None if self.assemblies.contains_key(part) => {
                let has = names_or_none(&self.assemblies[part]);
                self.error(report, "unknown-port", Thing::Link(link), format!("{part} is an assembly, and it has no port '{port}'. It has: {has}"));
            }
            None if self.is_lost_part(part) => {}
            None => self.error(report, "unknown-component", Thing::Link(link), format!("there is no component '{part}'")),
            Some(found) if !found.ports.contains_key(port) => {
                self.error(report, "unknown-port", Thing::Link(link), format!("{part} has no port '{port}'. It has: {}", names(found.ports.keys())));
            }
            Some(_) => return vec![(part.to_string(), port.to_string())],
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::project;

    const TWO_SWITCHES: &str = "components: { a: { type: lib/switch }, b: { type: lib/switch, count: 2 }, u: { type: unknown, has_ports: { x: { type: can } } } }\n";

    #[test]
    fn ports_that_do_not_exist_or_do_not_fit() {
        assert_eq!(
            project(&format!(
                "{TWO_SWITCHES}links: {{ l: {{ cable: lib/patch, ports: [c.p1, a.p9] }}, m: {{ cable: lib/patch, ports: [a.p1, b.p1] }}, k: {{ cable: lib/patch, ports: [a.p1, u.x] }}, o: {{ bus: lib/patch, ports: [a.p1] }} }}"
            )),
            [
                "error[unknown-component] p l: there is no component 'c'",
                "error[unknown-port] p l: a has no port 'p9'. It has: p1, p2, p3",
                "error[unknown-port] p m: b has several copies. A cable needs one, for example b1.p1",
                "error[wrong-port-kind] p k: u.x is can. Patch cable joins ethernet",
                "error[wrong-kind] p o: lib/patch is not a bus",
                "error[port-used-twice] p a.p1: is on both m and k",
            ]
        );
    }

    #[test]
    fn sides_and_directions() {
        // The order of wrong sides is fixed: those of the project first, then those that are missing.
        assert_eq!(
            project(&format!(
                "{TWO_SWITCHES}links: {{ s: {{ service: lib/service, ports: {{ up: [a.p1], left: [a.p2], down: [a.p3] }}, from: {{ up: {{ cut: true }}, left: {{ loss: 1% }} }} }} }}"
            )),
            [
                "error[bad-direction] p s: from: 'up' is not one of left, right",
                "error[unknown-condition] p s: Service has no 'loss'. It has: cut",
                "error[service-side] p s: the sides of Service are left, right; problem with 'up'",
                "error[service-side] p s: the sides of Service are left, right; problem with 'down'",
                "error[service-side] p s: the sides of Service are left, right; problem with 'right'",
            ]
        );
    }
}
