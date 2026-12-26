//! One part, before it stands in the flat system: its version, ports, settings, and the values that nobody measured.

use crate::evidence::invented;
use crate::model::{Model, Part};
use crate::place::Thing;
use crate::ports::{expand_ports, roles_to_choose};
use crate::report::{Level, Report};
use crate::values::{merge, overlay, weight};
use crate::wording::{names, names_or_none, show_or_none};
use indexmap::IndexMap;
use mm_types::{Map, Value};
use std::sync::Arc;

impl Model<'_> {
    /// The ports of a part: those of the definition, with the values of the project laid over them. Nothing if there are far too many.
    pub(crate) fn ports(&self, path: &str, c: &Value, d: &Value, report: &mut Report) -> Option<Map> {
        let mut ports = match expand_ports(d.map("ports")) {
            Ok(ports) => ports,
            Err(why) => {
                self.stop(report, Thing::Part(path), format!("ports.{why}"));
                return None;
            }
        };
        for (name, values) in c.map("ports") {
            let place = Thing::Port(path, name);
            let (Some(port), Some(values)) = (ports.get_mut(name), values.as_map()) else {
                self.error(report, "unknown-port", place, format!("{} has no port '{name}'", d.text("id")));
                continue;
            };
            if let Some(Err(why)) = values.get("role").map(|_| roles_to_choose(port, self.type_of(port), false)) {
                self.error(report, "port-role", place, why);
            }
            if let Some(channels) = port.get("channels").filter(|_| values.contains_key("frequency")) {
                self.error(report, "channels", place, format!("the frequency follows from the setting '{}'. Set that", channels.text("setting")));
            }
            let unknown: Vec<Value> = port.strings("unknown").into_iter().filter(|k| !values.contains_key(*k)).map(Value::from).collect();
            let mut merged = merge(port.as_map().expect("a port is a map"), values);
            merged.shift_remove("unknown");
            if !unknown.is_empty() {
                merged.insert("unknown".to_string(), Value::List(unknown));
            }
            *port = Value::Map(merged);
            self.checker.check_port(&self.at.thing(place), port, &self.protocols, report);
        }
        Some(ports)
    }

    /// Values that follow from a setting: the frequency of a radio with channel numbers.
    /// They are worked out again whenever a setting changes.
    pub(crate) fn follow(&self, part: &mut Part) {
        for port in part.ports.values_mut() {
            let Some(channels) = port.get("channels") else { continue };
            let frequency = || {
                let channel = part.settings.get(channels.text("setting"))?.as_int()?;
                let first_channel = channels.get("first_channel").and_then(Value::as_int).unwrap_or(0);
                let steps = Value::Int(channel.checked_sub(first_channel)?).as_decimal()?;
                let (first, step) = (self.number(channels.get("first"), "frequency")?, self.number(channels.get("step"), "frequency")?);
                first.checked_add(steps.checked_mul(step)?)
            };
            if let (Some(frequency), Some(port)) = (frequency(), port.as_map_mut()) {
                port.insert("frequency".to_string(), Value::Text(format!("{}Hz", frequency.round())));
            }
        }
    }

    /// Products that exist in several versions: the project must say which one.
    pub(crate) fn version(&mut self, path: &str, c: &Value, d: Arc<Value>, report: &mut Report) -> Option<Arc<Value>> {
        let known = d.map("versions");
        let chosen = c.str("version");
        if known.is_empty() && chosen.is_none() {
            return Some(d);
        }
        let Some(changes) = chosen.and_then(|v| known.get(v)) else {
            let why = if known.is_empty() {
                "has no versions".to_string()
            } else {
                format!("needs 'version': {}", names(known.iter().map(|(n, v)| format!("{n} ({})", v.text("help")))))
            };
            self.error(report, "version", Thing::Part(path), format!("{} {why}", d.text("id")));
            return None;
        };
        // All parts of one version share its definition.
        let me = (Arc::as_ptr(&d), chosen.unwrap_or_default().to_string());
        if let Some(whole) = self.versions.get(&me) {
            return Some(Arc::clone(whole));
        }
        self.charge(report, Thing::Part(path), weight(&d) + weight(changes));
        let without = |of: &Value, key: &str| {
            let mut out = of.as_map().cloned().unwrap_or_default();
            out.shift_remove(key);
            out
        };
        let whole = Arc::new(Value::Map(overlay(&without(&d, "versions"), &without(changes, "help"))));
        self.versions.insert(me, Arc::clone(&whole));
        Some(whole)
    }

    /// Ports that the project makes from pins that can do anything.
    pub(crate) fn pool(&self, path: &str, wanted: &Map, mut d: Value, report: &mut Report) -> Value {
        let id = d.text("id").to_string();
        let Some(pool) = d.get("pin_pool") else {
            self.error(report, "pin-pool", Thing::Part(path), format!("{id} has fixed ports, so 'has_ports' has no meaning here"));
            return d;
        };
        let types = pool.map("types");
        let mut ports = d.map("ports").clone();
        let (mut pins, mut number) = (0i128, IndexMap::<&str, i128>::new());
        let mut made = Map::new();
        for (name, port) in wanted {
            // What the type says comes first, as for a port with a fixed place.
            let mut whole: Map = pool.get("level").map(|level| ("level".to_string(), level.clone())).into_iter().collect();
            whole.extend(port.as_map().cloned().unwrap_or_default());
            let port = Value::Map(whole);
            if ports.contains_key(name) {
                self.error(report, "name-clash", Thing::Part(path), format!("has_ports: '{name}' is already a port of {id}"));
            }
            let place = Thing::Port(path, name);
            match types.get_key_value(port.text("type")) {
                None => {
                    let message = format!("these pins cannot be {}. They can be: {}", port.text("type"), names(types.keys()));
                    self.error(report, "pin-pool", place, message);
                }
                Some((type_, _)) => {
                    self.checker.check_port(&self.at.thing(place), &port, &self.protocols, report);
                    let count = port.get("count").and_then(Value::as_int).unwrap_or(1);
                    let sum = number.entry(type_).or_default();
                    *sum = sum.saturating_add(count);
                    let pins_of_one = self.type_of(&port).get("pins").and_then(Value::as_int).unwrap_or(0);
                    pins = pins.saturating_add(pins_of_one.saturating_mul(count));
                }
            }
            made.insert(name.clone(), port);
        }
        for (type_, number) in number {
            let most = types[type_].as_int().unwrap_or(0);
            if number > most {
                self.error(report, "pin-pool", Thing::Part(path), format!("{number} ports of type {type_}, but {id} can only have {most}"));
            }
        }
        let free = pool.get("pins").and_then(Value::as_int).unwrap_or(0);
        if pins > free {
            self.error(report, "pin-pool", Thing::Part(path), format!("these ports need {pins} pins, but only {free} are free"));
        }
        ports.extend(made);
        if let Some(map) = d.as_map_mut() {
            map.insert("ports".to_string(), Value::Map(ports));
        }
        d
    }

    /// Values that nobody measured. They are used in the run, so they must be visible.
    pub(crate) fn tell_invented(&mut self, path: &str, c: &Value, d: &Value, report: &mut Report) {
        if d.flag("placeholder_values") {
            self.placeholders.push(path.to_string());
            return;
        }
        let id = d.text("id");
        let weak = d.strings("x-weak");
        if !weak.is_empty() {
            let message = format!("{id}: the quotes do not show these values. A person must judge them: {}", weak.join(", "));
            self.note(report, "weak-evidence", Thing::Part(path), message);
        }
        let invented = invented(d, c.map("settings"));
        if !invented.is_empty() {
            let message = format!("{id} is a real part, but these values are invented: {}", invented.join(", "));
            self.add_finding(report, Level::Placeholder, "invented-values", Thing::Part(path), message);
        }
    }

    /// The settings of a part or link: what the project gives, and the defaults for the rest.
    pub(crate) fn settings(&self, of: Thing, given: &Map, d: &Value, report: &mut Report) -> Map {
        let specs = d.map("settings");
        let id = d.text("id");
        for name in given.keys().filter(|n| !specs.contains_key(*n)) {
            self.error(report, "unknown-setting", of, format!("{id} has no setting '{name}'. It has: {}", names_or_none(specs.keys())));
        }
        let mut out = Map::new();
        // Only the settings of a part or link can be set by a path.
        let is_set_later = |name: &str| d.text("kind") != "assembly" && !self.set_later.is_empty() && self.set_later.contains(&format!("{of}.{name}"));
        for (name, spec) in specs {
            let Some(value) = given.get(name).or_else(|| spec.get("default")) else {
                if is_set_later(name) {
                    continue;
                }
                if spec.flag("unknown") {
                    self.note(report, "unknown-value", of, format!("nobody found a value for {name}, so it is not modelled"));
                } else if !spec.flag("optional") {
                    self.error(report, "missing-setting", of, format!("{id} needs a value for '{name}'"));
                }
                continue;
            };
            out.insert(name.clone(), value.clone());
            if let Err(e) = self.checker.check_value(value, &show_or_none(spec.get("type")), Some(spec)) {
                self.error(report, "bad-value", of, format!("{name}: {e}"));
            }
        }
        out
    }
}

/// The definition of a part of type `unknown`: only the ports that the project gives it.
pub(crate) fn part_of_unknown_type(c: &Value) -> Value {
    let mut d = Map::new();
    d.insert("id".to_string(), Value::from("unknown"));
    d.insert("kind".to_string(), Value::from("component"));
    d.insert("ports".to_string(), Value::Map(c.map("has_ports").clone()));
    d.insert("placeholder_values".to_string(), Value::Bool(false));
    Value::Map(d)
}

#[cfg(test)]
mod tests {
    use crate::testing::project;

    #[test]
    fn versions() {
        assert_eq!(
            project("components: { a: { type: lib/board }, b: { type: lib/drive, version: x, settings: { node_id: 1 } } }"),
            ["error[version] p a: board needs 'version': a (The old one), b (The new one)", "error[version] p b: drive has no versions"]
        );
    }

    #[test]
    fn ports_from_pins() {
        let run = "version: a, run: { image: x, files: { params: ./x } }";
        assert_eq!(
            project(&format!("components: {{ a: {{ type: lib/board, {run}, has_ports: {{ u: {{ type: uart, count: 3 }}, c: {{ type: can }} }} }} }}")),
            [
                "error[pin-pool] p a.c: these pins cannot be can. They can be: uart, gpio",
                "error[pin-pool] p a: 3 ports of type uart, but board can only have 2",
                "error[pin-pool] p a: these ports need 6 pins, but only 3 are free",
            ]
        );
        // The pins have a level, so the port needs none.
        assert!(project(&format!("components: {{ a: {{ type: lib/board, {run}, has_ports: {{ u: {{ type: uart }} }} }} }}")).is_empty());
    }

    #[test]
    fn settings() {
        assert_eq!(
            project("components: { a: { type: lib/drive, settings: { x: 1 } }, b: { type: lib/drive, settings: { node_id: 10 } } }"),
            [
                "error[unknown-setting] p a: drive has no setting 'x'. It has: node_id, speed",
                "error[missing-setting] p a: drive needs a value for 'node_id'",
                "error[bad-value] p b: node_id: 10 is outside 1 to 9",
            ]
        );
    }

    #[test]
    fn a_channel_gives_a_frequency() {
        let radios = |channel: i32| {
            project(&format!(
                "components: {{ a: {{ type: lib/radio, settings: {{ channel: 3 }} }}, b: {{ type: lib/radio, settings: {{ channel: {channel} }} }} }}\nlinks: {{ l: {{ air: lib/air, ports: [a.rf, b.rf] }} }}"
            ))
        };
        assert!(!radios(3).iter().any(|l| l.contains("must-match")));
        assert!(radios(4).contains(&"error[must-match] p l: a.rf has no partner here. The nearest is b.rf, and they differ: frequency 412000000Hz and 413000000Hz".to_string()));
    }
}
