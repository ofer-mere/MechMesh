//! Paths such as `robot1/gps.uart.baud`: what one means, and how its value is changed.
//!
//! `set` on an assembly, `variants`, scenarios and tests all name things in this way.

use crate::model::{Model, Motion};
use crate::place::{On, Thing};
use crate::ports::roles_to_choose;
use crate::report::Report;
use crate::values::map_weight;
use crate::wording::names;
use mm_types::{Map, Value};
use std::rc::Rc;

/// What a path leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    World,
    Time,
    Fault,
    Motion,
    Output,
    Assembly,
    Component,
    Program,
    Port,
    Way,
    Setting,
    PortSetting,
    Link,
    Condition,
}

impl What {
    /// The word for a message.
    pub fn as_str(self) -> &'static str {
        match self {
            What::World => "world",
            What::Time => "time",
            What::Fault => "fault",
            What::Motion => "motion",
            What::Output => "output",
            What::Assembly => "assembly",
            What::Component => "component",
            What::Program => "program",
            What::Port => "port",
            What::Way => "way",
            What::Setting => "setting",
            What::PortSetting => "port-setting",
            What::Link => "link",
            What::Condition => "condition",
        }
    }
}

/// Where a new value goes in the flat system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Put {
    /// It can change in a run, but the flat system does not hold it.
    Nowhere,
    TimeMode,
    BodyFault {
        body: String,
        fault: String,
    },
    BodyMotion {
        body: String,
    },
    /// `prefix` is the place of the assembly. The name of the mover counts from there.
    AssemblyMotion {
        assembly: String,
        prefix: String,
    },
    PartWay {
        part: String,
    },
    PartSetting {
        part: String,
        setting: String,
    },
    PortSetting {
        part: String,
        port: String,
        key: String,
    },
    LinkWay {
        link: String,
    },
    LinkSetting {
        link: String,
        setting: String,
    },
    LinkCondition {
        link: String,
        condition: String,
    },
    LinkDirection {
        link: String,
        sender: String,
        condition: String,
    },
}

/// The answer of [`Model::resolve`].
#[derive(Clone, Debug)]
pub(crate) struct Target {
    /// What kind of thing the path names.
    pub what: What,
    /// The type of the value. Nothing if this is no value, or a value that only its own rule can check.
    pub type_: Option<String>,
    /// Limits and choices of the value. For a value that can only be read, what it can be.
    pub spec: Option<Value>,
    /// Nothing if this cannot be set.
    pub put: Option<Put>,
}

impl Target {
    fn thing(what: What) -> Target {
        Target { what, type_: None, spec: None, put: None }
    }

    fn unchecked(what: What, put: Put) -> Target {
        Target { what, type_: None, spec: None, put: Some(put) }
    }

    /// A value that can only be read. `facts` may name its type; without one it is a switch.
    fn output(facts: &Value) -> Target {
        Target { what: What::Output, type_: Some(type_or_switch(facts)), spec: Some(facts.clone()), put: None }
    }

    fn fault(facts: &Value, put: Put) -> Target {
        Target { what: What::Fault, type_: Some(type_or_switch(facts)), spec: None, put: Some(put) }
    }

    fn setting(what: What, spec: &Value, put: Put) -> Target {
        Target { what, type_: Some(spec.text("type").to_string()), spec: Some(spec.clone()), put: Some(put) }
    }
}

fn type_or_switch(facts: &Value) -> String {
    facts.str("type").unwrap_or("switch").to_string()
}

/// What a test can ask about a program.
fn program_output(name: &str) -> Option<&'static str> {
    match name {
        "running" => Some("switch"),
        "exit_code" | "restarts" => Some("whole"),
        _ => None,
    }
}

impl Model<'_> {
    /// Find what a path means. The error is a plain message.
    pub(crate) fn resolve(&self, path: &str) -> Result<Target, String> {
        let (prefix, last) = path.rfind('/').map_or(("", path), |slash| path.split_at(slash + 1));
        let mut words = last.split('.');
        let head = words.next().unwrap_or("");
        let rest: Vec<&str> = words.collect();
        let full = format!("{prefix}{head}");
        let is_top = prefix.is_empty();
        let found = if head == "world" && is_top {
            (rest == ["temperature"]).then(|| Target { what: What::World, type_: Some("temperature".to_string()), spec: None, put: Some(Put::Nowhere) })
        } else if head == "time" && is_top {
            (rest == ["mode"]).then(|| Target {
                what: What::Time,
                type_: Some("choice".to_string()),
                spec: Some(Value::Map([("choices".to_string(), Value::List(["fast", "paced", "real"].map(Value::from).to_vec()))].into_iter().collect())),
                put: Some(Put::TimeMode),
            })
        } else if head == "bodies" {
            self.resolve_body(prefix, &rest)
        } else if self.assemblies.contains_key(&full) && rest.is_empty() {
            Some(Target::thing(What::Assembly))
        } else if self.assemblies.contains_key(&full) && rest == ["motion"] {
            Some(Target::unchecked(What::Motion, Put::AssemblyMotion { assembly: full, prefix: prefix.to_string() }))
        } else if let Some(copies) = self.groups.get(&full) {
            let first = copies.first().map_or("", |c| c.rsplit('/').next().unwrap_or(c));
            return Err(format!("'{full}' has several copies. Name one, for example {prefix}{first}{}", &last[head.len()..]));
        } else if self.parts.contains_key(&full) {
            self.resolve_part(&full, &rest)?
        } else if self.links.contains_key(&full) {
            self.resolve_link(&full, &rest)
        } else {
            return Err(format!("there is no '{full}'"));
        };
        found.ok_or_else(|| format!("'{path}' does not exist"))
    }

    /// The thing that a path leads to, or that holds the place, also if the rest of the path is wrong.
    /// A name with a count stands for its first copy.
    fn thing_at(&self, path: &str) -> Option<On> {
        let (prefix, last) = path.rfind('/').map_or(("", path), |slash| path.split_at(slash + 1));
        let mut words = last.split('.');
        let full = format!("{prefix}{}", words.next()?);
        let next = words.next().map(str::to_string);
        if last.starts_with("bodies.") {
            return Some(format!("{prefix}{}", next?)).filter(|body| self.bodies.contains_key(body)).map(On::Body);
        }
        if let Some(copies) = self.groups.get(&full) {
            return copies.first().cloned().map(On::Part);
        }
        if self.links.contains_key(&full) {
            return Some(On::Link(full));
        }
        let has_port = |port: &String| match self.parts.get(&full) {
            Some(part) => part.ports.contains_key(port),
            None => self.assemblies.get(&full).is_some_and(|ports| ports.contains(port)),
        };
        // Also for a name that is not in the model: its type may be missing, and it is on the map all the same.
        Some(match next.filter(has_port) {
            Some(port) => On::Port(full, port),
            None => On::Part(full),
        })
    }

    fn resolve_body(&self, prefix: &str, rest: &[&str]) -> Option<Target> {
        let [name, member] = rest else { return None };
        let body = format!("{prefix}{name}");
        self.bodies.get(&body)?;
        let vocab = &self.checker.vocab;
        if let Some(fault) = vocab.map("body_faults").get(*member) {
            return Some(Target::fault(fault, Put::BodyFault { body, fault: member.to_string() }));
        }
        if *member == "motion" {
            return Some(Target::unchecked(What::Motion, Put::BodyMotion { body }));
        }
        vocab.map("body_outputs").get(*member).map(Target::output)
    }

    fn resolve_part(&self, name: &str, rest: &[&str]) -> Result<Option<Target>, String> {
        let part = &self.parts[name];
        let d = &part.def;
        let owned = |text: &str| text.to_string();
        Ok(match rest {
            [] => Some(Target::thing(What::Component)),
            ["run", program, more @ ..] if part.run.map("programs").contains_key(*program) => match more {
                [] => Some(Target::thing(What::Program)),
                [output] => program_output(output).map(|type_| Target { what: What::Output, type_: Some(owned(type_)), spec: None, put: None }),
                _ => None,
            },
            [member] => {
                if part.ports.contains_key(*member) {
                    Some(Target::thing(What::Port))
                } else if *member == "way" {
                    Some(Target::unchecked(What::Way, Put::PartWay { part: owned(name) }))
                } else if *member == "powered" {
                    Some(Target::output(&Value::new_map()))
                } else if let Some(spec) = d.map("settings").get(*member) {
                    Some(Target::setting(What::Setting, spec, Put::PartSetting { part: owned(name), setting: owned(member) }))
                } else if let Some(fault) = d.map("faults").get(*member) {
                    Some(Target::fault(fault, Put::Nowhere))
                } else {
                    d.map("outputs").get(*member).map(Target::output)
                }
            }
            [port_name, key] => {
                let Some(port) = part.ports.get(*port_name) else { return Ok(None) };
                if let Some(output) = self.checker.vocab.map("port_outputs").get(*key) {
                    return Ok(Some(Target::output(output)));
                }
                if let Some(channels) = port.get("channels").filter(|_| *key == "frequency") {
                    return Err(format!("the frequency follows from the setting '{}'. Set that", channels.text("setting")));
                }
                let roles = self.type_of(port).strings("roles");
                if *key == "role" && !roles.is_empty() {
                    let spec = [("choices".to_string(), Value::List(roles.into_iter().map(Value::from).collect())), ("fixed_in_run".to_string(), Value::Bool(true))];
                    let put = Put::PortSetting { part: owned(name), port: owned(port_name), key: owned(key) };
                    return Ok(Some(Target { what: What::PortSetting, type_: Some(owned("choice")), spec: Some(Value::Map(spec.into_iter().collect())), put: Some(put) }));
                }
                let spec = self.checker.vocab.map("port_settings").get(*key).filter(|_| self.has_setting(port, key));
                spec.map(|spec| Target::setting(What::PortSetting, spec, Put::PortSetting { part: owned(name), port: owned(port_name), key: owned(key) }))
            }
            _ => None,
        })
    }

    fn resolve_link(&self, name: &str, rest: &[&str]) -> Option<Target> {
        let link = &self.links[name];
        let d = &link.def;
        let owned = |text: &str| text.to_string();
        let condition = |key: &str| self.checker.vocab.map("conditions").get(key).filter(|_| key == "cut" || d.map("conditions").contains_key(key));
        let is = |spec: &Value, put: Put| Target::setting(What::Condition, spec, put);
        match rest {
            [] => Some(Target::thing(What::Link)),
            // The name of a sender can hold points itself: "from.gps.uart.loss".
            ["from", sender @ .., key] if !sender.is_empty() => {
                let sender = sender.join(".");
                let spec = condition(key).filter(|_| link.senders.contains(&sender))?;
                Some(is(spec, Put::LinkDirection { link: owned(name), sender, condition: owned(key) }))
            }
            ["way"] => Some(Target::unchecked(What::Way, Put::LinkWay { link: owned(name) })),
            [member] => {
                if let Some(spec) = condition(member) {
                    Some(is(spec, Put::LinkCondition { link: owned(name), condition: owned(member) }))
                } else if let Some(spec) = d.map("settings").get(*member) {
                    Some(Target::setting(What::Setting, spec, Put::LinkSetting { link: owned(name), setting: owned(member) }))
                } else if let Some(fault) = d.map("faults").get(*member) {
                    Some(Target::fault(fault, Put::Nowhere))
                } else {
                    // An output of the link type replaces the usual one with the same name.
                    d.map("outputs").get(*member).or_else(|| self.checker.vocab.map("link_outputs").get(*member)).map(Target::output)
                }
            }
            _ => None,
        }
    }

    /// Change values, as `set` on an assembly and `variants` ask for. The paths count from `prefix`.
    pub(crate) fn override_values(&mut self, changes: &Map, prefix: &str, report: &mut Report) {
        for (path, value) in changes {
            if !self.checker.work.look(1) {
                return;
            }
            let path = format!("{prefix}{path}");
            if self.leads_to_lost(&path) {
                continue;
            }
            if let Err(e) = self.override_value(&path, value, prefix, report) {
                self.error(report, "bad-path", Thing::Place(&path, self.thing_at(&path).as_ref()), e);
            }
        }
    }

    fn override_value(&mut self, path: &str, value: &Value, prefix: &str, report: &mut Report) -> Result<(), String> {
        let target = self.resolve(path)?;
        let Some(put) = target.put.filter(|_| target.what != What::World) else {
            return Err("this cannot be set".to_string());
        };
        if let Put::PortSetting { part, port, key } = &put {
            if key == "role" {
                if let Err(why) = self.check_changed_role(part, port, value) {
                    self.error(report, "port-role", Thing::Place(path, Some(&On::Port(part.clone(), port.clone()))), why);
                    return Ok(());
                }
            }
        }
        if let Some(type_) = &target.type_ {
            self.checker.check_value(value, type_, target.spec.as_ref())?;
        }
        if let Put::PortSetting { part, port, .. } = &put {
            self.check_changed_port(&put, value, Thing::Place(path, Some(&On::Port(part.clone(), port.clone()))), report);
        }
        let changed = put.clone();
        self.put(put, value)?;
        if let Some(drawing) = &mut self.drawing {
            drawing.set(&changed, prefix);
        }
        Ok(())
    }

    /// Can the project give this role to the port?
    fn check_changed_role(&self, part: &str, port: &str, value: &Value) -> Result<(), String> {
        let part = &self.parts[part];
        let facts = &part.ports[port];
        // A port that the definition does not have was written by the project: a part of an unknown type, or free pins.
        let base = facts.text("base");
        let is_of_definition = part
            .library
            .as_ref()
            .and_then(|library| library.defs.get(part.def.text("id")))
            .is_some_and(|d| d.map("ports").contains_key(base) || d.map("versions").values().any(|version| version.map("ports").contains_key(base)));
        let roles = roles_to_choose(facts, self.type_of(facts), !is_of_definition)?;
        let role = value.show();
        if !roles.contains(&role.as_str()) {
            return Err(format!("this port can be {}, not {role}", roles.join(" or ")));
        }
        if role == "target" && facts.has("clock") {
            return Err("this port has a clock, and only a controller makes one. For a target, write max_clock".to_string());
        }
        Ok(())
    }

    /// A new value of a port must follow the same rules as the value in the file, for example `speeds`.
    /// `place` is where the change is written. Only what this change makes wrong is told there.
    pub(crate) fn check_changed_port(&self, put: &Put, value: &Value, place: Thing, report: &mut Report) {
        let Put::PortSetting { part, port, key } = put else { return };
        let Some(facts) = self.parts.get(part).and_then(|p| p.ports.get(port)) else { return };
        let lists = Rc::clone(self.port_lists.borrow_mut().entry((part.clone(), port.clone())).or_default());
        let mut found = Report::new();
        self.checker.check_new_value(facts, key, value, &self.protocols, &lists, &mut found);
        for finding in found.items() {
            self.add_finding(report, finding.level, &finding.rule, place, finding.message.clone());
        }
    }

    /// Write a value that fits to its place.
    fn put(&mut self, put: Put, value: &Value) -> Result<(), String> {
        // `resolve` has found these names, so they are there. A name that is not there would change nothing.
        let new = value.clone();
        match put {
            Put::Nowhere => {}
            Put::TimeMode => {
                self.time.insert("mode".to_string(), new);
            }
            Put::BodyFault { body, fault } => {
                if let Some(facts) = self.bodies.get_mut(&body).and_then(|b| b.facts.as_map_mut()) {
                    facts.insert(fault, new);
                }
            }
            Put::BodyMotion { body } => {
                let motion = Motion::read(value).ok_or_else(|| not_a_motion(value, &["fixed", "free"]))?;
                if let Some(body) = self.bodies.get_mut(&body) {
                    body.motion = motion;
                }
            }
            Put::AssemblyMotion { assembly, prefix } => {
                let motion = match Motion::read(value) {
                    Some(Motion::Fixed) => Motion::Fixed,
                    Some(Motion::By(name)) => Motion::By(format!("{prefix}{name}")),
                    _ => return Err(not_a_motion(value, &["fixed"])),
                };
                self.moved_by.insert(format!("{assembly}/"), Some(motion));
            }
            Put::PartWay { part } => {
                if let Some(part) = self.parts.get_mut(&part) {
                    part.way = Some(value.show());
                }
            }
            Put::PartSetting { part, setting } => {
                // Taken out for a moment, because `follow` needs the vocabulary of the model. The position stays.
                if let Some(mut changed) = self.parts.get(&part).cloned() {
                    self.checker.work.spend((map_weight(&changed.settings) + map_weight(&changed.ports)) / 8);
                    changed.settings.insert(setting, new);
                    self.follow(&mut changed);
                    self.parts.insert(part, changed);
                }
            }
            Put::PortSetting { part, port, key } => {
                if let Some(port) = self.parts.get_mut(&part).and_then(|p| p.ports.get_mut(&port)).and_then(Value::as_map_mut) {
                    port.insert(key, new);
                }
            }
            Put::LinkWay { link } => {
                if let Some(link) = self.links.get_mut(&link) {
                    link.way = Some(value.show());
                }
            }
            Put::LinkSetting { link, setting } => {
                if let Some(link) = self.links.get_mut(&link) {
                    link.settings.insert(setting, new);
                }
            }
            Put::LinkCondition { link, condition } => {
                if let Some(link) = self.links.get_mut(&link) {
                    link.conditions.insert(condition, new);
                }
            }
            Put::LinkDirection { link, sender, condition } => {
                if let Some(link) = self.links.get_mut(&link) {
                    if let Value::Map(direction) = link.from.entry(sender).or_insert_with(Value::new_map) {
                        direction.insert(condition, new);
                    }
                }
            }
        }
        Ok(())
    }
}

fn not_a_motion(value: &Value, words: &[&str]) -> String {
    format!("'{}' is not a motion. Write {}, or by: the part that moves it", value.show(), names(words).replace(", ", " or "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Libraries;
    use crate::testing::{checker, data, parts_and_links, project};

    const SYSTEM: &str = "
components:
  r: { type: lib/robot, motion: fixed }
  m: { type: lib/drive, count: 2, settings: { node_id: $(index) } }
  x: { type: lib/radio }
  a: { type: unknown, has_ports: { u: { type: uart, level: 5V, baud: 9600 } } }
  b: { type: unknown, has_ports: { u: { type: uart, level: 5V, baud: 9600 } } }
bodies: { desk: { motion: fixed } }
links: { w: { cable: lib/wire, ports: [a.u, b.u] } }
";

    #[test]
    fn what_a_path_means() {
        let checker = checker();
        let libraries: Libraries = [("lib".to_string(), parts_and_links())].into_iter().collect();
        let system = data(SYSTEM);
        let model = checker.check_variants("p", &system, &libraries, &checker.protocols, false, &mut Report::new()).unwrap();
        let what = |path: &str| model.resolve(path).map(|t| (t.what, t.type_.unwrap_or_default(), t.put.is_some()));
        for (path, thing, type_, can_be_set) in [
            ("r", What::Assembly, "", false),
            ("r.motion", What::Motion, "", true),
            ("r/wheel1", What::Component, "", false),
            ("r/wheel1.node_id", What::Setting, "whole", true),
            ("m1.way", What::Way, "", true),
            ("m1.powered", What::Output, "switch", false),
            ("a.u", What::Port, "", false),
            ("a.u.baud", What::PortSetting, "data-rate", true),
            ("a.u.dropped", What::Output, "whole", false),
            ("w", What::Link, "", false),
            ("w.loss", What::Condition, "ratio", true),
            ("w.from.a.u.loss", What::Condition, "ratio", true),
            ("w.up", What::Output, "switch", false),
            ("bodies.desk.height", What::Output, "length", false),
            ("bodies.r/base.sky_blocked", What::Fault, "", true),
            ("time.mode", What::Time, "choice", true),
            ("world.temperature", What::World, "temperature", true),
        ] {
            if path.starts_with("bodies.r/") {
                // A body inside an assembly is written with the assembly in front.
                assert_eq!(what("r/bodies.base.sky_blocked"), Ok((thing, "switch".to_string(), can_be_set)));
                assert!(what(path).is_err());
                continue;
            }
            assert_eq!(what(path), Ok((thing, type_.to_string(), can_be_set)), "{path}");
        }
        for (path, message) in [
            ("nobody.x", "there is no 'nobody'"),
            ("m.node_id", "'m' has several copies. Name one, for example m1.node_id"),
            ("m1.x", "'m1.x' does not exist"),
            ("w.delay", "'w.delay' does not exist"),
            ("x.rf.frequency", "the frequency follows from the setting 'channel'. Set that"),
        ] {
            assert_eq!(what(path), Err(message.to_string()), "{path}");
        }
    }

    #[test]
    fn a_variant_changes_values() {
        let variant = |changes: &str| {
            project(&format!("{SYSTEM}variants: {{ v: {{ {changes} }} }}")).into_iter().filter(|l| l.contains("[v]") && !l.contains("termination")).collect::<Vec<_>>()
        };
        assert!(variant("a.u.baud: 19200, b.u.baud: 19.2kbit/s").is_empty());
        assert_eq!(variant("a.u.baud: 19200"), ["error[must-match] p [v] w: baud must be the same everywhere: a.u has 19200, b.u has 9600"]);
        assert_eq!(variant("m1.node_id: 10"), ["error[bad-path] p [v] m1.node_id: 10 is outside 1 to 9"]);
        assert_eq!(variant("w.up: true"), ["error[bad-path] p [v] w.up: this cannot be set"]);
        assert_eq!(variant("bodies.desk.motion: hello"), ["error[bad-path] p [v] bodies.desk.motion: 'hello' is not a motion. Write fixed or free, or by: the part that moves it"]);
        assert_eq!(variant("r.motion: { by: nobody }"), ["error[motion-source] p [v] r/base: is moved by 'nobody', which does not exist"]);
    }
}
