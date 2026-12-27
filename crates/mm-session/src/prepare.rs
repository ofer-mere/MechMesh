//! From a checked project to a [`System`] that the engine can run.
//!
//! **Nothing that a project says is ignored without a word.** What this version cannot run is refused here, before anything starts,
//! and all of it at once. What does not change the exchange of data, but is not simulated either, becomes a note in the report.

use crate::{CannotStart, Lists, Speed, Wishes, trusted};
use mm_check::system::{Checked, Flat, Placed, declared};
use mm_check::{Checker, Report};
use mm_contract::{BehaviourRef, Code, LARGEST_START_OFFSET_NS, Line, Link, LinkSpec, MessageSpec, Parity, PartId, PartSpec, PortName, PortSpec, SerialLine, System, Value};
use mm_host::{Launch, Limits, Outputs, Starts};
use mm_types::{Count, Decimal, ExactDecimal, LONGEST_RUN, Map, Seed, Time, Value as Written};
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// The longest piece on a wire, if no protocol asks for less (exact rule 5.5): 1 ms.
const LONGEST_PIECE_NS: u64 = 1_000_000;
/// The settings of a port that change nothing in a run yet. A part that uses one is named in the report.
const NOT_SIMULATED: [&str; 4] = ["flow_control", "send_queue", "receive_buffer", "latency_timer"];
/// The same, for ports that carry bytes: the part would have to keep these, and no part gets to know them.
const NOT_SIMULATED_WITH_BYTES: [&str; 3] = ["timeout", "answer_delay", "answer_spread"];
/// The checker uses these, and nearly every definition gives some. So only a value that the project itself writes is named.
const NOT_SIMULATED_IF_THE_PROJECT_SAYS_IT: [&str; 6] = ["accepts_level", "address", "device", "level", "sends", "terminator"];

/// A project that can be run once.
pub struct Prepared {
    pub system: System,
    /// The project file as findings name it.
    pub file: String,
    /// What the checker found. There is no error in it.
    pub findings: Report,
    /// What the user should know about this run: sentences for the report.
    pub notes: Vec<String>,
    /// Everything that this run would start by a launch line.
    pub starts: Starts,
    pub(crate) links: Vec<Box<dyn Link>>,
    pub(crate) launches: BTreeMap<PartId, Launch>,
    /// What each part that runs can put out, as its definition lists it.
    pub(crate) outputs: Outputs,
    pub(crate) limits: Limits,
    /// The speed that the project asks for.
    pub(crate) pace: Option<Speed>,
    /// How true to life each part and link is, for the report.
    pub(crate) realism: Json,
}

/// Collects everything that stands in the way of a run.
struct Refusals(Vec<String>);

impl Refusals {
    fn add(&mut self, what: &str, why: impl AsRef<str>) {
        self.0.push(format!("{what}: {}. MechMesh cannot run this yet", why.as_ref()));
    }

    /// A sentence of a link or a library that already says everything.
    fn say(&mut self, sentence: String) {
        self.0.push(sentence);
    }
}

/// Reads and checks the project at `path`, a project file or its folder, and gets it ready for one run. It starts nothing.
pub fn prepare(path: &Path, checker: &mut Checker, wishes: &Wishes, lists: &Lists) -> Result<Prepared, CannotStart> {
    let Checked { file, folder, report, system } = checker.system(path).map_err(CannotStart::NoProject)?;
    let Some(flat) = system else { return Err(CannotStart::Findings(Box::new(report))) };
    let mut work =
        Work { checker, flat: &flat, no: Refusals(vec![]), notes: vec![], launches: BTreeMap::new(), outputs: Outputs::new(), fingerprints: BTreeMap::new(), pace: None };
    let system = work.system(wishes);
    let links = work.links(&system, lists);
    for part in &system.parts {
        if let Some(BehaviourRef { code: Code::BuiltIn, name, .. }) = &part.behaviour {
            if let Err(why) = (lists.part)(name) {
                work.no.add(&part.name, why);
            }
        }
    }
    let limits = work.limits();
    let (realism, folder) = (work.realism(), real(&folder));
    let Work { no: Refusals(mut no), notes, launches, outputs, pace, .. } = work;
    // Only when nothing else is wrong: it looks for an interpreter on this PC
    let starts = if no.is_empty() { Starts::new(&folder, launches.values().cloned()).map_err(|why| no.push(why)).ok() } else { None };
    match starts {
        Some(starts) => Ok(Prepared { system, file, findings: report, notes, starts, links, launches, outputs, limits, realism, pace }),
        None => Err(CannotStart::NotYet(no)),
    }
}

fn real(folder: &Path) -> PathBuf {
    if folder.as_os_str().is_empty() { PathBuf::from(".") } else { folder.to_path_buf() }
}

struct Work<'w> {
    checker: &'w Checker,
    flat: &'w Flat,
    no: Refusals,
    notes: Vec<String>,
    pace: Option<Speed>,
    launches: BTreeMap<PartId, Launch>,
    outputs: Outputs,
    /// By the file that is started: many parts can share one behaviour.
    fingerprints: BTreeMap<PathBuf, Result<String, String>>,
}

impl<'w> Work<'w> {
    fn system(&mut self, wishes: &Wishes) -> System {
        let flat: &'w Flat = self.flat;
        let project = &flat.project;
        let seed = project.get("world").and_then(|w| w.get("seed")).map(Written::show).unwrap_or_default();
        let seed = Seed::try_from(seed).unwrap_or_else(|e| {
            self.no.add("world.seed", e.to_string());
            Seed::from(0u64)
        });
        self.time();
        if project.has("tests") {
            self.no.add("tests", "the project has tests that must hold");
        }
        let variants = project.map("variants");
        if !variants.is_empty() {
            let names = variants.keys().map(String::as_str).collect::<Vec<_>>().join(", ");
            self.notes.push(format!("the project has variants ({names}). This run was the project without them: MechMesh cannot run a variant yet"));
        }
        let (scenario, end) = self.scenario(wishes);
        let mut system = System::new(project.text("name"), seed, end);
        system.scenario = scenario.map(str::to_string);

        let mut parts: Vec<_> = flat.parts.iter().collect();
        parts.sort_by(|a, b| a.name.cmp(&b.name));
        let (travels, silent): (Vec<_>, Vec<_>) = flat.links.iter().partition(|l| l.is.def.get("simulated").and_then(Written::as_bool) != Some(false));
        for link in silent {
            self.notes.push(format!("{}: {} is only for the checker. No data travels on it", link.name, link.type_));
        }
        let connected: BTreeSet<(&str, &str)> = travels.iter().flat_map(|l| &l.is.ends).map(|e| (e.part.as_str(), e.port.as_str())).collect();
        for (n, part) in parts.into_iter().enumerate() {
            let spec = self.part(PartId(u32::try_from(n).unwrap_or(u32::MAX)), part, &connected, &system.seed);
            system.parts.push(spec);
        }
        let mut links = travels;
        links.sort_by(|a, b| a.name.cmp(&b.name));
        for link in links {
            let spec = self.link(link);
            system.links.push(spec);
        }

        let scenario = scenario.and_then(|name| project.map("scenarios").get(name));
        for name in scenario.map(|s| s.strings("expect_crash")).unwrap_or_default() {
            if system.parts.iter().any(|p| p.name == name) {
                system.expect_crash.insert(name.to_string());
            } else {
                self.no.add("expect_crash", format!("{name} is a program inside a part, and this version runs no programs"));
            }
        }
        system
    }

    /// `time` of the project, without `start_offset` and `freeze_limit`.
    fn time(&mut self) {
        let time = self.flat.project.map("time");
        let mode = time.get("mode").and_then(Written::as_str);
        let pace = time.get("pace");
        match (mode, pace) {
            (Some("real"), _) => self.no.add("time.mode", "the project asks for real time"),
            (Some("fast"), Some(_)) => {
                self.notes.push("the project gives a pace (time.pace) and asks for a run as fast as possible (time.mode: fast), so the pace was not used".into())
            }
            (_, Some(pace)) => match pace.as_decimal().and_then(|n| n.to_string().parse().ok()) {
                Some(speed) => self.pace = Some(speed),
                None => self.no.say(format!("time.pace: {} cannot be used: {}", pace.show(), crate::BadSpeed)),
            },
            (Some("paced"), None) => self.pace = Some(Speed::REAL_TIME),
            _ => {}
        }
    }

    /// The name of the scenario and the end of the run.
    fn scenario(&mut self, wishes: &Wishes) -> (Option<&'w str>, Time) {
        let flat: &'w Flat = self.flat;
        let all = flat.project.map("scenarios");
        let names = || all.keys().map(String::as_str).collect::<Vec<_>>().join(", ");
        let chosen = match (&wishes.scenario, all.len()) {
            (Some(name), 0) => Err(format!("there is no scenario {name:?}: the project has none")),
            (Some(name), _) => all.get_key_value(name).map(Some).ok_or_else(|| format!("there is no scenario {name:?}. The project has: {}", names())),
            (None, 0 | 1) => Ok(all.first()),
            (None, _) => Err(format!("the project has several scenarios. Choose one with --scenario: {}", names())),
        };
        let chosen = chosen.unwrap_or_else(|why| {
            self.no.say(why);
            None
        });
        for (key, what) in [("events", "events"), ("tests", "tests"), ("script", "a script")] {
            if let Some((name, _)) = chosen.filter(|(_, s)| s.has(key)) {
                self.no.add(&format!("scenarios.{name}"), format!("the scenario has {what}"));
            }
        }
        let written = chosen.and_then(|(_, s)| s.get("duration"));
        let end = match (wishes.end, written) {
            (Some(end), _) => end,
            (None, Some(written)) => match self.checker.units.nanoseconds(written) {
                Ok(ns) => u64::try_from(ns).ok().and_then(|ns| Time::new(ns).ok()).unwrap_or(Time::MAX),
                Err(why) => {
                    self.no.say(format!("the duration of the scenario cannot be used: {why}"));
                    Time::ZERO
                }
            },
            (None, None) => {
                if wishes.scenario.is_none() && all.is_empty() {
                    self.no.say("the project has no scenario, so nobody says how long the run lasts. Say it with --for, for example --for 10s".into());
                }
                Time::ZERO
            }
        };
        if end > LONGEST_RUN {
            self.no.add("duration", "a run can last at most 104 days");
        }
        (chosen.map(|(name, _)| name.as_str()), end)
    }

    fn limits(&mut self) -> Limits {
        let mut limits = Limits::default();
        if let Some(written) = self.flat.project.map("time").get("freeze_limit") {
            match self.checker.units.nanoseconds(written).map(u64::try_from) {
                Ok(Ok(ns)) => limits.turn = Duration::from_nanos(ns),
                _ => self.no.add("time.freeze_limit", format!("{} is not a time that can be used", written.show())),
            }
        }
        limits
    }

    fn part(&mut self, id: PartId, part: &Placed<mm_check::model::Part>, connected: &BTreeSet<(&str, &str)>, seed: &Seed) -> PartSpec {
        let (name, is, d) = (&part.name, &part.is, &part.is.def);
        let behaviour = self.behaviour(id, part);
        let mut spec = PartSpec::new(name.as_str(), part.type_.as_str(), behaviour);
        let runs = spec.behaviour.is_some();
        for (setting, value) in &is.settings {
            let facts = d.map("settings").get(setting);
            match self.value(value, facts.map_or("", |f| f.text("type"))) {
                Ok(value) => drop(spec.settings.insert(setting.clone(), value)),
                Err(why) if runs => self.no.add(&format!("{name}.{setting}"), why),
                Err(_) => {}
            }
        }
        for (port, facts) in &is.ports {
            let joined = connected.contains(&(name.as_str(), port.as_str()));
            let line = self.line(facts).unwrap_or_else(|why| {
                // The speed of a port that is on no link changes nothing
                if joined {
                    self.no.add(&format!("{name}.{port}"), why);
                }
                None
            });
            let mut port_spec = PortSpec::new(facts.text("type"), joined, line);
            port_spec.protocol = self.protocol(facts).map(str::to_string);
            let bytes = self.checker.vocab.map("types").get(facts.text("type")).is_some_and(|t| t.text("class") == "bytes");
            let own = part.written.map("ports").get(port);
            let also = NOT_SIMULATED_WITH_BYTES.into_iter().map(|key| (key, Some(facts)));
            let also = also.chain(NOT_SIMULATED_IF_THE_PROJECT_SAYS_IT.into_iter().map(|key| (key, own))).filter(|_| bytes);
            for (key, said) in NOT_SIMULATED.into_iter().map(|key| (key, Some(facts))).chain(also).filter(|_| joined && runs) {
                if let Some(value) = said.and_then(|said| said.get(key)).filter(|v| v.as_str() != Some("none")) {
                    self.notes.push(format!("{name}.{port}: {key} ({}) is not simulated yet", value.show()));
                }
            }
            spec.ports.insert(port.clone(), port_spec);
        }
        if runs {
            self.outputs.insert(id, d.map("outputs").keys().cloned().collect());
            for (group, message) in d.map("messages") {
                if let Some(message) = self.message(name, group, message, &is.settings, d) {
                    spec.messages.insert(group.clone(), message);
                }
            }
        }
        spec.start_offset = self.start_offset(part, seed);
        spec
    }

    /// Which code the part runs. None: it is silent, or it was refused.
    fn behaviour(&mut self, id: PartId, part: &Placed<mm_check::model::Part>) -> Option<BehaviourRef> {
        let (name, is) = (&part.name, &part.is);
        if part.library.is_none() {
            self.notes.push(format!("{name} has only ports and no behaviour, so it is silent"));
            return None;
        }
        if is.is_off() {
            self.notes.push(format!("{name} is left out of this run (way: none), so it is silent"));
            return None;
        }
        if part.written.has("powered") {
            self.no.add(name, "it is off at the beginning (powered: false), and only a scenario with events could switch it on");
        }
        if let Some(start) = part.written.str("start").filter(|start| *start != "cold") {
            self.no.add(name, format!("it makes a {start} start"));
        }
        if is.run.truthy() {
            self.no.add(name, "it runs programs of the user");
            return None;
        }
        let Some(way) = &is.way else {
            self.no.add(name, format!("nobody says how {} is run: its definition has no default way", part.type_));
            return None;
        };
        let facts = is.way_facts();
        if facts.text("kind") != "model" {
            self.no.add(name, format!("the way {way:?} is of the kind {:?}, and only models can run", facts.text("kind")));
            return None;
        }
        if facts.has("code") {
            self.no.add(name, format!("its model needs the extra file {:?}", facts.text("code")));
            return None;
        }
        self.code(id, name, part.library.as_ref(), facts.text("behaviour"))
    }

    fn code(&mut self, id: PartId, name: &str, library: Option<&Arc<mm_check::Library>>, behaviour: &str) -> Option<BehaviourRef> {
        let Some((home, how)) = library.and_then(|library| declared(library, "behaviours", behaviour)) else {
            self.no.add(name, format!("no library has the behaviour {behaviour:?}"));
            return None;
        };
        let code = if how.flag("builtin") {
            Code::BuiltIn
        } else if let Some(line) = how.str("launch") {
            let launch = Launch::new(&home.folder, line).map_err(|why| self.no.say(format!("{name}: {why}"))).ok()?;
            let print = self.fingerprints.entry(launch.file().to_path_buf()).or_insert_with(|| trusted::fingerprint(&launch)).clone();
            let sha256 = print.map_err(|why| self.no.say(format!("{name}: {why}"))).ok()?;
            self.launches.insert(id, launch);
            Code::Files { sha256 }
        } else {
            self.no.add(name, format!("the code of the behaviour {behaviour:?} does not exist yet"));
            return None;
        };
        Some(BehaviourRef::new(self.checker.library_name(home), behaviour, code))
    }

    /// A value of the project in the form that a part gets: a time in whole nanoseconds, a share from 0 to 1, every other quantity in its
    /// base unit.
    fn value(&self, value: &Written, type_: &str) -> Result<Value, String> {
        let whole = |n: i128| i64::try_from(n).ok().and_then(|n| Value::try_from(n).ok()).ok_or_else(|| format!("{} is too large", value.show()));
        match type_ {
            "time" => whole(self.checker.units.nanoseconds(value)?),
            "ratio" => share(self.checker.units.parse(value, type_)?).ok_or_else(|| format!("{} has too many digits", value.show())).map(Value::Decimal),
            _ if self.checker.units.is_quantity(type_) => Ok(Value::Decimal(self.checker.units.parse(value, type_)?.into())),
            "whole" => whole(value.as_int().ok_or("this is not a whole number")?),
            "number" => Ok(Value::Decimal(value.as_decimal().ok_or("this is not a number")?.into())),
            "switch" => value.as_bool().map(Value::Switch).ok_or_else(|| "this is not a switch".to_string()),
            "text" | "file" | "choice" | "address" => Ok(Value::Text(value.as_str().map_or_else(|| value.show(), str::to_string))),
            other => Err(format!("a part cannot get a setting of the type {other:?}")),
        }
    }

    /// The protocol that a port speaks: the chosen one, or the only one that it knows.
    fn protocol<'p>(&self, port: &'p Written) -> Option<&'p str> {
        match (port.str("protocol").filter(|p| !p.is_empty()), &port.strings("protocols")[..]) {
            (Some(chosen), _) => Some(chosen),
            (None, [only]) => Some(*only),
            _ => None,
        }
    }

    /// The serial settings of a port. None: it is no serial port, or nobody gave it a speed.
    fn line(&self, port: &Written) -> Result<Option<Line>, String> {
        let known = self.checker.vocab.map("types").get(port.text("type")).map(|t| t.strings("settings")).unwrap_or_default();
        let Some(baud) = port.get("baud").filter(|_| known.contains(&"baud")) else { return Ok(None) };
        let units = &self.checker.units;
        let baud = units.parse(baud, "data-rate")?.normalize();
        let baud = Some(baud).filter(|b| b.scale() == 0).and_then(|b| u64::try_from(b.mantissa()).ok()).ok_or_else(|| format!("a speed of {baud} bit/s cannot be used"))?;
        let missing = |key: &str| port.get(key).or_else(|| self.checker.vocab.map("port_settings").get(key)?.get("if_missing"));
        let number = |key: &str| missing(key).and_then(Written::as_decimal).ok_or_else(|| format!("nobody says the {key}"));
        let bits = |n: Decimal| u8::try_from(n.normalize().mantissa()).ok().filter(|_| n.normalize().scale() == 0);
        let data_bits = bits(number("data_bits")?).ok_or("the data_bits must be a whole number")?;
        let stop_bits = number("stop_bits")?;
        let half_stop_bits = stop_bits.checked_add(stop_bits).and_then(bits).ok_or_else(|| format!("a serial port has 1, 1.5 or 2 stop bits, not {stop_bits}"))?;
        let parity = match missing("parity").and_then(Written::as_str) {
            Some("none") => Parity::None,
            Some("even") => Parity::Even,
            Some("odd") => Parity::Odd,
            other => return Err(format!("the parity {other:?} is not known")),
        };
        let piece = self.longest_piece(port, baud)?;
        SerialLine::new(baud, data_bits, parity, half_stop_bits, piece).map(|line| Some(Line::Serial(line))).map_err(|e| e.to_string())
    }

    /// The longest time that one piece may cover (exact rule 5.5): what the project says, or the smaller one of 1 ms and half of the
    /// pause that ends a message. The cable takes the smaller one of its two ends, and at least one byte.
    fn longest_piece(&self, port: &Written, baud: u64) -> Result<Count, String> {
        let time = |value: &Written| self.checker.units.nanoseconds(value).and_then(|ns| u64::try_from(ns).map_err(|_| format!("{} is not a time that can be used", value.show())));
        if let Some(written) = port.get("max_chunk") {
            return time(written).map(|ns| Count::new(ns).unwrap_or(Count::MAX));
        }
        let rule = self.protocol(port).and_then(|p| self.flat.protocol(p)).and_then(|p| p.get("pause_ends_message"));
        let pause = match (port.get("message_pause"), rule) {
            (Some(own), _) => Some(time(own)?),
            // One character is 10 bits on the wire, as the checker counts it
            (None, Some(rule)) if baud <= 19_200 => rule.get("characters").and_then(Written::as_decimal).and_then(|characters| {
                let ns = characters.checked_mul(Decimal::from(10_000_000_000u64))?.checked_div(Decimal::from(baud))?;
                ns.trunc().to_string().parse().ok()
            }),
            (None, Some(rule)) => rule.get("above_19200").map(time).transpose()?,
            (None, None) => None,
        };
        Ok(Count::new(pause.map_or(LONGEST_PIECE_NS, |pause| LONGEST_PIECE_NS.min(pause / 2))).unwrap_or(Count::MAX))
    }

    fn message(&mut self, part: &str, group: &str, message: &Written, settings: &Map, d: &Written) -> Option<MessageSpec> {
        let place = format!("{part}, message {group}");
        let [port] = message.strings("over")[..] else {
            self.no.add(&place, "it goes over several ports");
            return None;
        };
        let mut spec = MessageSpec::new(port, message.text("protocol"));
        for (name, rate) in message.map("sends") {
            let setting = rate.as_str().and_then(|r| r.strip_prefix("settings."));
            if let Some("on-request" | "on-change") = rate.as_str() {
                self.no.add(&place, format!("{name} is sent {}", rate.show()));
                continue;
            }
            // An optional setting without a value: this message has no rhythm
            let Some(rate) = setting.map_or(Some(rate), |setting| settings.get(setting)) else {
                self.no.add(&place, format!("nobody says how often {name} is sent"));
                continue;
            };
            let type_ = setting.and_then(|s| d.map("settings").get(s)).map_or("frequency", |s| s.text("type"));
            match self.value(rate, type_) {
                Ok(Value::Decimal(rate)) if type_ == "frequency" => drop(spec.sends.insert(name.clone(), rate)),
                Ok(_) => self.no.add(&place, format!("the rate of {name} is not a frequency")),
                Err(why) => self.no.add(&place, why),
            }
        }
        Some(spec)
    }

    /// What the project says for this part or for all, or else a small time from the seed (exact rule 10.4).
    fn start_offset(&mut self, part: &Placed<mm_check::model::Part>, seed: &Seed) -> Time {
        let own = part.written.get("start_offset");
        if let Some(written) = own.or_else(|| self.flat.project.map("time").get("start_offset")) {
            let ns = self.checker.units.nanoseconds(written).ok().and_then(|ns| u64::try_from(ns).ok()).and_then(|ns| Time::new(ns).ok());
            return ns.unwrap_or_else(|| {
                self.no.add(&format!("{}.start_offset", part.name), format!("{} is not a time that can be used", written.show()));
                Time::ZERO
            });
        }
        let draw = seed.for_part(&part.name, "start_offset", 0).expect("the name of the draw is right");
        Time::new(draw.below(LARGEST_START_OFFSET_NS.into())).expect("10 ms is a time")
    }

    fn link(&mut self, link: &Placed<mm_check::model::Link>) -> LinkSpec {
        let (name, is, d) = (&link.name, &link.is, &link.is.def);
        let ways = d.map("ways");
        let facts = is.way.as_ref().and_then(|way| ways.get(way));
        let behaviour = facts.map_or("", |f| f.text("behaviour"));
        let known = link.library.as_ref().and_then(|library| declared(library, "behaviours", behaviour)).map(|(_, how)| how);
        if is.way.as_deref() == Some("none") {
            self.no.add(name, "a link that is left out (way: none)");
        } else if facts.is_none() {
            self.no.add(name, format!("nobody says how {} is run", link.type_));
        } else if let Some(kind) = facts.map(|f| f.text("kind")).filter(|kind| *kind != "model") {
            self.no.add(name, format!("its way is of the kind {kind:?}, and only models can run"));
        } else if !known.is_some_and(|how| how.flag("builtin")) {
            let why = if known.is_some_and(|how| how.has("launch")) { "is no part of this program, and a link cannot bring its own code" } else { "does not exist yet" };
            self.no.add(name, format!("the code of the behaviour {behaviour:?} {why}"));
        }
        if !is.from.is_empty() {
            self.no.add(name, "it has conditions for one direction (from)");
        }
        let smallest = d.get("smallest_delay").map_or(Ok(Value::from(0u32)), |delay| self.value(delay, "time"));
        let smallest = match smallest {
            Ok(Value::Whole(ns)) => u64::try_from(ns.get()).ok().and_then(|ns| Count::new(ns).ok()).unwrap_or(Count::ZERO),
            _ => Count::ZERO,
        };
        if smallest == Count::ZERO {
            self.no.add(name, format!("{} has no delay (smallest_delay), and every link needs one", link.type_));
        }
        let ends = is.ends.iter().filter_map(|end| PortName::new(&end.part, &end.port).map_err(|e| self.no.add(name, e.to_string())).ok()).collect();
        let mut spec = LinkSpec::new(name.as_str(), link.type_.as_str(), behaviour, smallest, ends);
        let conditions = self.checker.vocab.map("conditions");
        let defaults = d.map("conditions").iter().filter_map(|(key, facts)| Some((key, facts.get("default")?))).filter(|(key, _)| !is.conditions.contains_key(*key));
        for (key, value) in is.conditions.iter().chain(defaults) {
            match self.value(value, conditions.get(key).map_or("", |c| c.text("type"))) {
                Ok(value) => drop(spec.conditions.insert(key.clone(), value)),
                Err(why) => self.no.add(&format!("{name}.{key}"), why),
            }
        }
        for (key, value) in &is.settings {
            match self.value(value, d.map("settings").get(key).map_or("", |s| s.text("type"))) {
                Ok(value) => drop(spec.settings.insert(key.clone(), value)),
                Err(why) => self.no.add(&format!("{name}.{key}"), why),
            }
        }
        spec
    }

    /// The links themselves. Only when everything else can be run: a link that was refused already would be refused a second time.
    fn links(&mut self, system: &System, lists: &Lists) -> Vec<Box<dyn Link>> {
        if !self.no.0.is_empty() {
            return vec![];
        }
        let mut links = vec![];
        for spec in &system.links {
            let ends: Vec<_> = spec.ends.iter().filter_map(|end| Some((end.clone(), system.port(end)?.clone()))).collect();
            match (lists.link)(spec, &ends, &system.seed) {
                Ok(link) => links.push(link),
                Err(why) => self.no.say(why),
            }
        }
        links
    }

    /// What the definitions say about how true to life they are.
    fn realism(&self) -> Json {
        let label = |way: Option<&Written>| {
            let way = way.filter(|w| w.has("modelled"))?;
            let modelled = match way.get("modelled") {
                Some(Written::Map(aspects)) => aspects.iter().map(|(k, v)| (k.clone(), json!(v.show()))).collect(),
                other => json!(other.map(Written::show)),
            };
            let not: Vec<String> = way.list("not_modelled").iter().map(Written::show).collect();
            Some(json!({ "modelled": modelled, "checked": way.text("checked"), "not_modelled": not }))
        };
        let parts: BTreeMap<_, _> = self.flat.parts.iter().filter_map(|p| Some((&p.name, label(Some(p.is.way_facts()))?))).collect();
        let links: BTreeMap<_, _> = self.flat.links.iter().filter_map(|l| Some((&l.name, label(l.is.def.map("ways").get(l.is.way.as_ref()?))?))).collect();
        json!({ "parts": parts, "links": links })
    }
}

/// A share is written in percent, and a part gets it as a fraction. Nothing is rounded.
fn share(percent: Decimal) -> Option<ExactDecimal> {
    let percent = percent.normalize();
    Decimal::try_from_i128_with_scale(percent.mantissa(), percent.scale() + 2).ok().map(ExactDecimal::from)
}
