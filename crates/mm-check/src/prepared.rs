//! One scenario of a checked project, written out for a run: the system, the events, the tests, and what everything is at the beginning.

use crate::Checker;
use crate::in_run::{InRun, default_conditions};
use crate::model::Link;
use crate::paths::{Target as Path, What};
use crate::system::Checked;
use crate::wording::names;
use mm_contract::{
    Asked, BodySpec, By, Compare, How, Line, LinkSpec, Looked, Moves, Must, PartSpec, PathPoint, PortName, Pose, Present, Sender, System, Target, TestSpec, Unit, Value, Verb,
    Whole,
};
use mm_types::units::split_number;
use mm_types::{Decimal, LONGEST_RUN, Map, Seed, Time, Value as Written};
use std::collections::{BTreeMap, BTreeSet};

/// A project that fits together, with one scenario chosen: all that the session needs to run it and to judge the run. Plain data.
///
/// The checker makes it, and nobody after the checker reads the project file again.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Prepared {
    /// What the engine runs, and what stands in the `run` record. [`System::events`] holds the events of the scenario.
    pub system: System,
    /// The tests of the scenario that stand in the file, in the order of the file. They are not in the recording.
    pub tests: Vec<TestSpec>,
    /// The program of the scenario that asks for events while the run goes on (`script:` of a scenario): its file as the project writes it, seen
    /// from the folder of the project. A program that judges the recording is no such thing: it stands in `tests`, as
    /// [`How::Script`](mm_contract::How::Script).
    pub script: Option<String>,
    /// For the schedule: what everything that can be changed is at the beginning.
    pub present: Present,
    /// What the user should know about this run, and what is no finding of the checker: what is silent, and what is not simulated. One plain
    /// sentence for each, for the report.
    pub notes: Vec<String>,
    /// For each part with a behaviour, by its full name, what it may put out: the outputs of its definition, and for each of its ports what
    /// every port can report (`can0.sent`), with the `level` of a pin. A part that puts out anything else breaks the contract.
    pub outputs: BTreeMap<String, BTreeSet<String>>,
}

impl Prepared {
    /// Without tests, without a script, without notes and without outputs.
    pub fn new(system: System, present: Present) -> Prepared {
        Prepared { system, tests: vec![], script: None, present, notes: vec![], outputs: BTreeMap::new() }
    }
}

impl Checker {
    /// Turns a project that was read and checked into what a run needs, with one scenario chosen.
    ///
    /// `checked`: from [`Checker::system`], without an error in its report. `scenario`: a name. None: the only one of the project, or none if the
    /// project has none; with several it is refused. `end`: the last moment of the run in place of the duration of the scenario; needed if there is
    /// no scenario.
    ///
    /// The error is a list of plain sentences for the user, each with the name of the thing: everything that stands in the way, not only the first.
    /// It says only what the files say. Whether this program has a behaviour or a kind of link is asked later, by the session.
    ///
    /// **Two things are left to whoever starts the run.** The fingerprint in [`Code::Files`](mm_contract::Code::Files) is empty, because the
    /// checker never looks at code. And the speed of the run (`time.mode`, `time.pace`, `time.freeze_limit`) is no part of the system: it changes no
    /// recording.
    pub fn prepared(&self, checked: &Checked, scenario: Option<&str>, end: Option<Time>) -> Result<Prepared, Vec<String>> {
        let Some(flat) = &checked.system else {
            return Err(vec![format!("{} has errors, so it cannot run", checked.file)]);
        };
        let model = flat.model(self, &checked.file);
        let mut run = InRun { checker: self, flat, model: &model, no: vec![], notes: vec![] };
        let project = &flat.project;
        let variants = project.map("variants");
        if !variants.is_empty() {
            run.notes.push(format!("the project has variants ({}). This run is the project without them: MechMesh cannot run a variant yet", names(variants.keys())));
        }
        let (scenario, end) = run.scenario(scenario, end);
        let seed = project.get("world").and_then(|world| world.get("seed")).map(Written::show).unwrap_or_default();
        let seed = Seed::try_from(seed).unwrap_or_else(|e| {
            run.refuse("world.seed", e.to_string());
            Seed::from(0u64)
        });
        let mut system = System::new(project.text("name"), seed, end);
        (system.parts, system.links) = run.parts_and_links(&system.seed.clone());
        system.bodies = run.bodies(&checked.folder);
        if let Some(written) = project.map("time").get("script_reaction") {
            match run.time(written) {
                Ok(time) => system.script_reaction = time,
                Err(why) => run.no.push(format!("time.script_reaction: {why}")),
            }
        }
        let (mut tests, mut script) = (project.map("tests").clone(), None);
        if let Some((name, scenario)) = scenario {
            system.scenario = Some(name.to_string());
            system.events = run.events(name, scenario);
            for path in scenario.strings("expect_crash") {
                if model.parts.contains_key(path) {
                    system.expect_crash.insert(path.to_string());
                } else {
                    run.refuse("expect_crash", format!("{path} is a program inside a part, and this version runs no programs"));
                }
            }
            // One with the same name replaces that of the project
            tests.extend(scenario.map("tests").clone());
            script = scenario.str("script").map(str::to_string);
        }
        let tests = run.tests(&tests, end);
        let present = run.present(&system.parts, &system.links);
        if let Some(message) = self.work.too_much("this project") {
            run.no.push(message);
        }
        let outputs = run.outputs(&system.parts);
        if run.no.is_empty() { Ok(Prepared { system, tests, script, present, notes: run.notes, outputs }) } else { Err(run.no) }
    }
}

impl<'w> InRun<'w> {
    /// The scenario with its name, and the last moment of the run.
    fn scenario(&mut self, wanted: Option<&str>, end: Option<Time>) -> (Option<(&'w str, &'w Written)>, Time) {
        let all = self.flat.project.map("scenarios");
        let chosen = match (wanted, all.len()) {
            (Some(name), 0) => Err(format!("there is no scenario {name:?}: the project has none")),
            (Some(name), _) => all.get_key_value(name).map(Some).ok_or_else(|| format!("there is no scenario {name:?}. The project has: {}", names(all.keys()))),
            (None, 0 | 1) => Ok(all.first()),
            (None, _) => Err(format!("the project has several scenarios. Choose one of them: {}", names(all.keys()))),
        };
        let is_wrong = chosen.is_err();
        let chosen = chosen.unwrap_or_else(|why| {
            self.no.push(why);
            None
        });
        let end = match (end, chosen.and_then(|(_, scenario)| scenario.get("duration"))) {
            (Some(end), _) => Ok(end),
            (None, Some(written)) => self.time(written).map_err(|why| format!("the duration of the scenario cannot be used: {why}")),
            (None, None) if is_wrong => Ok(Time::ZERO),
            (None, None) => Err("the project has no scenario, so nobody says how long the run lasts".to_string()),
        };
        let end = end.unwrap_or_else(|why| {
            self.no.push(why);
            Time::ZERO
        });
        if end > LONGEST_RUN {
            self.refuse("duration", "a run can last at most 104 days");
        }
        (chosen.map(|(name, scenario)| (name.as_str(), scenario)), end)
    }

    // ---- events

    /// The events of the scenario, one for each thing that changes, in the order of [`System::events`]. One after the end stays in the list:
    /// the schedule tells the user about it.
    fn events(&mut self, name: &str, scenario: &Written) -> Vec<Asked> {
        let mut out = Vec::new();
        for (i, event) in scenario.list("events").iter().enumerate() {
            let place = format!("scenarios.{name}.events[{}]", i + 1);
            let mut found = crate::Report::new();
            let meant = self.model.meant(&place, event, None, By::Scenario, false, &mut found);
            self.no.extend(found.errors().map(|finding| finding.to_string()));
            for why in meant.not_built {
                self.refuse(&place, why);
            }
            out.extend(meant.asked);
        }
        out.sort_by_cached_key(|asked| (asked.at, order_of(&asked.verb)));
        out
    }

    // ---- bodies

    /// Every body, sorted by name. Each part that follows a path moves its own body, also if the same file moves others.
    fn bodies(&mut self, folder: &std::path::Path) -> Vec<BodySpec> {
        let mut files: BTreeMap<&str, Result<Vec<PathPoint>, String>> = BTreeMap::new();
        let mut out = Vec::new();
        for (name, body) in &self.model.bodies {
            let place = self.pose(&body.facts).unwrap_or_else(|why| {
                self.no.push(format!("the body {name}: {why}"));
                Pose::new([zero(); 3], [zero(); 3])
            });
            let mut spec = BodySpec::new(name.as_str(), place);
            spec.attached_to = body.facts.str("attached_to").map(|other| format!("{}{other}", body.prefix));
            if let Some(by) = self.model.motion(body) {
                match self.model.parts.get(&by).and_then(|part| self.model.path_file(part)) {
                    Some(file) => match files.entry(file).or_insert_with(|| self.checker.path_points(folder, file)) {
                        Ok(points) => spec.moves = Moves::Path { by, points: points.clone() },
                        Err(why) => self.no.push(format!("{by}: {why}")),
                    },
                    None => self.refuse(name, format!("it is moved by {by}, and in this version a body can only follow a written path")),
                }
            }
            out.push(spec);
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    /// Where the project puts a body. What is not written is 0.
    fn pose(&self, facts: &Written) -> Result<Pose, String> {
        // A length in metres or an angle in degrees, as whole billionths. What is finer is rounded: half goes away from zero
        let billionths = |written: &Written, type_: &str| {
            let value = self.checker.units.parse(written, type_)?;
            let value = value.checked_mul(Decimal::from(1_000_000_000)).map(|value| value.round_dp_with_strategy(0, rust_decimal::RoundingStrategy::MidpointAwayFromZero));
            let whole = value.and_then(|value| i64::try_from(value.normalize().trunc().mantissa()).ok()).and_then(|value| Whole::try_from(value).ok());
            whole.ok_or_else(|| format!("{} is too large", written.show()))
        };
        let (mut place, mut turned) = ([zero(); 3], [zero(); 3]);
        for (to, written) in place.iter_mut().zip(facts.list("at")) {
            *to = billionths(written, "length")?;
        }
        for (to, key) in turned.iter_mut().zip(["yaw", "pitch", "roll"]) {
            if let Some(written) = facts.map("facing").get(key) {
                *to = billionths(written, "angle")?;
            }
        }
        Ok(Pose::new(place, turned))
    }

    // ---- tests

    fn tests(&mut self, tests: &Map, end: Time) -> Vec<TestSpec> {
        let mut out = Vec::new();
        for (name, test) in tests {
            match self.test(test, end) {
                Ok((how, unit)) => {
                    let mut spec = TestSpec::new(name.as_str(), how);
                    spec.needs = test.strings("needs").into_iter().map(str::to_string).collect();
                    spec.unit = unit;
                    out.push(spec);
                }
                Err(why) => self.refuse(&format!("the test {name}"), why),
            }
        }
        out
    }

    fn test(&self, test: &Written, end: Time) -> Result<(How, Option<Unit>), String> {
        if let Some(file) = test.str("script") {
            return Ok((How::Script { file: file.to_string() }, None));
        }
        let path = test.text("check");
        let target = self.model.resolve(path)?;
        let at = self.looked(path, &target)?;
        let type_ = target.type_.as_deref().unwrap_or("switch");
        let value = |written: &Written| self.checker.value_in_run(written, type_);
        let one = |key: &str| test.get(key).map(|written| Ok::<_, String>((written, value(written)?))).transpose();
        type Make = fn(Value) -> Compare;
        let makes: [(&str, Make); 6] = [
            ("equals", Compare::Equals),
            ("not", Compare::Not),
            ("above", Compare::Above),
            ("below", Compare::Below),
            ("at_least", Compare::AtLeast),
            ("at_most", Compare::AtMost),
        ];
        let mut found = None;
        for (key, make) in makes {
            if let Some((written, value)) = one(key)? {
                found = Some((written, make(value)));
            }
        }
        if let [low, high] = test.list("between") {
            found = Some((low, Compare::Between(value(low)?, value(high)?)));
        }
        let (written, is) = found.ok_or("it does not say what the value must be")?;
        let during = match test.list("during") {
            [from, to] => (self.time(from)?, self.time(to)?),
            _ => (Time::ZERO, end),
        };
        let must = match test.str("must") {
            Some("eventually") => Must::Eventually,
            Some("at_end") => Must::AtEnd,
            _ => Must::Always,
        };
        Ok((How::Look { at, is, change: test.flag("change"), during, must }, self.unit(written, type_)))
    }

    /// Where the value of a path is found in a run.
    fn looked(&self, path: &str, target: &Path) -> Result<Looked, String> {
        let (prefix, last) = path.rfind('/').map_or(("", path), |slash| path.split_at(slash + 1));
        let words: Vec<&str> = last.split('.').collect();
        let found = match words[..] {
            _ if target.what != What::Output => None,
            ["bodies", body, value] => Some(Looked::Body { body: format!("{prefix}{body}"), value: value.to_string() }),
            [name, value] if self.model.links.contains_key(&format!("{prefix}{name}")) => Some(Looked::Link { link: format!("{prefix}{name}"), value: value.to_string() }),
            [name, output] => Some(Looked::Part { part: format!("{prefix}{name}"), output: output.to_string() }),
            [name, port, value] => Some(Looked::Port { port: PortName::new(&format!("{prefix}{name}"), port).map_err(|e| e.to_string())?, value: value.to_string() }),
            _ => None,
        };
        found.ok_or_else(|| format!("{path} is a {}, and a test can only look at what a part, a port, a link or a body puts out", target.what.as_str()))
    }

    /// The unit in which the user wrote a value, and how large it is for a [`Value`]. None: a value of this type has none.
    fn unit(&self, written: &Written, type_: &str) -> Option<Unit> {
        let units = &self.checker.units;
        let base = units.quantity(type_)?.base.as_str();
        let word = written.as_str().and_then(split_number).map_or(base, |(_, unit)| unit);
        let (_, size) = units.unit(word)?;
        let size = match type_ {
            "time" => size.checked_mul(Decimal::from(1_000_000_000))?,
            // A share travels as a number from 0 to 1, and the table counts in percent
            "ratio" => size.checked_div(Decimal::ONE_HUNDRED)?,
            _ => size,
        };
        Unit::new(word, size.normalize().into())
    }

    /// The names of all outputs of each part that runs.
    fn outputs(&self, parts: &[PartSpec]) -> BTreeMap<String, BTreeSet<String>> {
        let of_a_port = self.checker.vocab.map("port_outputs");
        let of = |spec: &PartSpec| {
            let mut names: BTreeSet<String> = self.model.parts.get(&spec.name).into_iter().flat_map(|part| part.def.map("outputs").keys().cloned()).collect();
            for (port, facts) in &spec.ports {
                let level = matches!(facts.line, Some(Line::Signal(_))).then_some("level");
                names.extend(of_a_port.keys().map(String::as_str).chain(level).map(|value| format!("{port}.{value}")));
            }
            names
        };
        parts.iter().filter(|spec| spec.behaviour.is_some()).map(|spec| (spec.name.clone(), of(spec))).collect()
    }

    // ---- the beginning

    /// The value of everything that an event may change, and who has no power.
    fn present(&self, parts: &[PartSpec], links: &[LinkSpec]) -> Present {
        let mut out = Present::new(vec![]);
        self.each_change(parts, links, |on, written, type_| {
            let value = match written {
                Some(written) => self.value(written, type_).ok(),
                None => nothing(self.checker, type_),
            };
            out.values.extend(value.map(|value| (on, value)));
        });
        out.off = parts.iter().filter(|part| !part.powered).map(|part| part.name.clone()).collect();
        out
    }

    /// Calls `add` for everything that an event may change and that has a value at the beginning: what it is, the value as a person wrote it, and
    /// its type. Without a written value it begins at 0, or switched off.
    pub(crate) fn each_change(&self, parts: &[PartSpec], links: &[LinkSpec], mut add: impl FnMut(Target, Option<&Written>, &str)) {
        let changes = |spec: &Written| !spec.flag("fixed_in_run");
        for spec in parts {
            let Some(part) = self.model.parts.get(&spec.name) else { continue };
            for (key, facts) in part.def.map("settings").iter().filter(|(_, facts)| changes(facts)) {
                // An optional one without a value has none at the beginning either
                if let Some(value) = part.settings.get(key) {
                    add(Target::Setting { part: spec.name.clone(), key: key.clone() }, Some(value), facts.text("type"));
                }
            }
            for (key, facts) in part.def.map("faults") {
                add(Target::Fault { part: spec.name.clone(), key: key.clone() }, None, facts.str("type").unwrap_or("switch"));
            }
            for (name, port) in &part.ports {
                let Ok(full) = PortName::new(&spec.name, name) else { continue };
                for (key, facts) in self.checker.vocab.map("port_settings").iter().filter(|(key, facts)| changes(facts) && self.can_have(port, key)) {
                    // Nobody wrote it: the usual value of the vocabulary. An answer without a delay comes at once. All others are not known.
                    let written = port.get(key).or_else(|| facts.get("if_missing"));
                    if written.is_some() || key == "answer_delay" {
                        add(Target::Port { port: full.clone(), key: key.clone() }, written, facts.text("type"));
                    }
                }
            }
        }
        for spec in links {
            let Some(link) = self.model.links.get(&spec.name) else { continue };
            let on = |key: &str| Target::Link { link: spec.name.clone(), key: key.to_string(), from: None };
            let defaults: BTreeMap<&String, &Written> = default_conditions(link).collect();
            for key in link.def.map("conditions").keys() {
                let written = link.conditions.get(key).or_else(|| defaults.get(key).copied());
                let none = if key == "rate_limit" && written.is_none() { self.lowest_rate(link, parts) } else { None };
                if key != "rate_limit" || written.is_some() {
                    add(on(key), written, self.condition_type(key));
                } else if let Some(rate) = none {
                    add(on(key), Some(&rate), "data-rate");
                }
            }
            for (key, facts) in link.def.map("settings").iter().filter(|(_, facts)| changes(facts)) {
                if let Some(value) = link.settings.get(key) {
                    add(on(key), Some(value), facts.text("type"));
                }
            }
            for (key, facts) in link.def.map("faults") {
                add(on(key), None, facts.str("type").unwrap_or("switch"));
            }
        }
    }

    /// The speed of the slowest end of a link. A limit of this size limits nothing, and a limit of 0 would stop everything.
    fn lowest_rate(&self, link: &Link, parts: &[PartSpec]) -> Option<Written> {
        let rate = |end: &crate::model::End| {
            let part = &parts[parts.binary_search_by(|part| part.name.as_str().cmp(&end.part)).ok()?];
            Some(match part.ports.get(&end.port)?.line.as_ref()? {
                Line::Serial(line) => u64::from(line.baud().get()),
                Line::Can(line) => line.bitrate.get(),
                Line::Ethernet(line) => line.rate.get(),
                _ => return None,
            })
        };
        link.ends.iter().map(rate).collect::<Option<Vec<u64>>>()?.into_iter().min().map(|rate| Written::Int(rate.into()))
    }
}

fn zero() -> Whole {
    Whole::try_from(0i64).expect("0 is small enough")
}

/// What a value is before anybody sets it: a switch is off, and a number is 0. None: a text has no such value.
fn nothing(checker: &Checker, type_: &str) -> Option<Value> {
    match type_ {
        "switch" => Some(Value::Switch(false)),
        "time" | "whole" => Some(Value::from(0u32)),
        _ if type_ == "number" || checker.units.is_quantity(type_) => Some(Value::Decimal(Decimal::ZERO.into())),
        _ => None,
    }
}

/// The name of what an event changes, the word of its verb, and the sender for which the value counts: one for all comes first.
pub(crate) fn order_of(verb: &Verb) -> (String, &'static str, Option<String>) {
    let (name, word) = match verb {
        Verb::Set { on, .. } => {
            let (name, from) = match on {
                Target::Link { link, key, from } => (format!("{link}.{key}"), from.as_ref()),
                Target::Setting { part, key } | Target::Fault { part, key } => (format!("{part}.{key}"), None),
                Target::Port { port, key } => (format!("{port}.{key}"), None),
                _ => (String::new(), None),
            };
            let from = from.map(|from| match from {
                Sender::Port(port) => port.to_string(),
                Sender::Side(side) => side.clone(),
                _ => String::new(),
            });
            return (name, "set", from);
        }
        Verb::Cut { link } => (link.clone(), "cut"),
        Verb::Restore { link } => (link.clone(), "restore"),
        Verb::PowerOff { part } => (part.clone(), "power_off"),
        Verb::PowerOn { part } => (part.clone(), "power_on"),
        Verb::Restart { part } => (part.clone(), "restart"),
        Verb::Unplug { port } => (port.to_string(), "unplug"),
        Verb::PlugIn { port } => (port.to_string(), "plug_in"),
        Verb::Note { text } => (text.clone(), "note"),
        _ => (String::new(), ""),
    };
    (name, word, None)
}
