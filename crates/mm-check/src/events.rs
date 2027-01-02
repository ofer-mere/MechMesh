//! What one event means: which things it changes, and to what. For a scenario, a script and a person alike.
//!
//! This is the one place that judges the names and values of an event. Whether two events clash is said by [`mm_contract::overlap`].

use crate::checker::Checker;
use crate::links::LeftOut;
use crate::model::Model;
use crate::paths::{Put, Target, What};
use crate::place::Thing;
use crate::report::{Level, Report};
use crate::system::Checked;
use crate::wiring::split_port;
use crate::wording::names;
use mm_contract::{Asked, By, PortName, Sender, Target as Changed, Verb, WrittenEvent};
use mm_types::{Decimal, ExactDecimal, Time, Value};
use std::path::Path;

/// What an event can do.
const VERBS: [&str; 11] = ["set", "cut", "restore", "power_off", "power_on", "stop", "start", "restart", "unplug", "plug_in", "note"];

/// So many things can the events of one scenario change, with every counted name written out. A limit of ours.
pub(crate) const MAX_CHANGES: usize = 100_000;

/// A CAN controller whose error counter goes up by 8 for a damaged frame and down by 1 for a good one leaves the bus above about this
/// share, in percent: 1 of 9 is 11.1 %. MechMesh does not model that.
const LARGEST_DISTURBED: Decimal = Decimal::from_parts(11, 0, 0, false, 0);

/// Why nothing passes with a rate limit of 0.
const NO_RATE: &str = "nothing could ever leave; to stop a link, cut it";

/// What an event means, written out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Meant {
    /// One for each thing that changes, in the order of the full names: a counted name means all its copies, and an assembly all parts inside.
    pub asked: Vec<Asked>,
    /// What is right in the format, but cannot be done in a run yet. One sentence for each.
    pub not_built: Vec<String>,
    /// What the user should know. Nothing is wrong.
    pub notices: Vec<String>,
}

/// Reads events for one checked project: for what a script or a person asks while a run goes on.
pub struct Events<'c>(Model<'c>);

impl Checker {
    /// `checked`: from [`Checker::system`]. Nothing if the project has an error. It writes the whole system out again, so make it once for a run.
    pub fn events(&mut self, checked: &Checked) -> Option<Events<'_>> {
        let flat = checked.system.as_ref()?;
        let file = checked.folder.join(Path::new(&checked.file).file_name()?);
        self.check_project(&file, &flat.project, false, &mut Report::new()).map(|(model, _)| Events(model))
    }
}

impl Events<'_> {
    /// What this event means, in the words of the project file: `{"set": "can.delay", "to": "5ms"}`. `at` may be given or not.
    ///
    /// The error is a list of plain sentences that name the thing. A thing that is not built yet is an error here too, because nobody else
    /// would say it to the one who asks.
    pub fn read(&self, event: &WrittenEvent, by: By) -> Result<Meant, Vec<String>> {
        if let Some(other) = event.keys().find(|key| !VERBS.contains(&key.as_str()) && !["at", "to", "over", "for", "as"].contains(&key.as_str())) {
            return Err(vec![format!("an event has no '{other}'")]);
        }
        let verb = one_verb(|verb| event.contains_key(verb)).map_err(|why| vec![why])?.ok_or_else(|| vec![format!("an event needs one of {}", names(VERBS))])?;
        for (key, belongs, to) in [("to", "set", verb == "set"), ("over", "set", verb == "set"), ("as", "restart", verb == "restart")] {
            if event.contains_key(key) && !to {
                return Err(vec![format!("'{key}' belongs to '{belongs}', not to '{verb}'")]);
            }
        }
        // As the project schema says it: only these can be undone
        if event.contains_key("for") && !["set", "cut", "power_off", "unplug"].contains(&verb) {
            return Err(vec![format!("'for' has no meaning with '{verb}'")]);
        }
        let event = Value::Map(event.iter().map(|(key, value)| (key.clone(), Value::from(value.as_str()))).collect());
        let mut report = Report::new();
        self.0.checker.work.restart(crate::work::Budget::Project);
        self.0.checker.work.begin(|| "the event".to_string());
        let meant = self.0.meant("", &event, None, by, true, &mut report);
        let mut wrong: Vec<String> = report.errors().map(|finding| finding.message.clone()).collect();
        wrong.extend(self.0.checker.work.too_much("this event"));
        wrong.extend(meant.not_built.iter().cloned());
        if wrong.is_empty() { Ok(meant) } else { Err(wrong) }
    }
}

/// The rule for a problem in a scenario: the path leads nowhere, or the value is wrong.
/// The reference decides this by the words of the message, so the same words decide here.
pub(crate) fn rule_for(message: &str) -> &'static str {
    if ["exist", "there is no", "copies"].iter().any(|words| message.contains(words)) { "bad-path" } else { "bad-value" }
}

pub(crate) fn verb_of(event: &Value) -> Option<&'static str> {
    VERBS.into_iter().find(|verb| event.has(verb))
}

/// What the event does. Nothing if it has no word for it. The error: it has two, and one of them would be lost.
fn one_verb(has: impl Fn(&str) -> bool) -> Result<Option<&'static str>, String> {
    let mut verbs = VERBS.into_iter().filter(|verb| has(verb));
    match (verbs.next(), verbs.next()) {
        (Some(one), Some(other)) => Err(format!("an event does one thing, not '{one}' and '{other}'")),
        (verb, _) => Ok(verb),
    }
}

/// Why this value of a condition can never be right, although it is within its limits.
pub(crate) fn never_right(checker: &Checker, condition: &str, value: &Value) -> Option<&'static str> {
    (condition == "rate_limit" && checker.units.parse(value, "data-rate").is_ok_and(|rate| rate.is_zero())).then_some(NO_RATE)
}

/// What a value of a condition asks for that no link does yet.
pub(crate) fn not_built_condition(condition: &str) -> Option<&'static str> {
    (condition == "corrupt").then_some("'corrupt' is not built yet: no link of this version changes bytes on their way")
}

/// The value as a person writes it, without the quotes of a file.
fn words(value: &Value) -> String {
    match value {
        Value::Bool(yes) => yes.to_string(),
        other => other.show(),
    }
}

/// The value that a text stands for, if its type is no text: `true` is a switch, and `5` a number.
fn from_words(value: &Value, type_: &str) -> Value {
    let Some(text) = value.as_str() else { return value.clone() };
    let number = || match text.parse::<i128>() {
        Ok(whole) => Some(Value::Int(whole)),
        Err(_) => ExactDecimal::parse(text).ok().map(|number| Value::Dec(number.get())),
    };
    match (type_, text) {
        ("switch", "true") => Value::Bool(true),
        ("switch", "false") => Value::Bool(false),
        ("whole" | "number" | "address" | "choice" | "data-rate", _) => number().unwrap_or_else(|| value.clone()),
        _ => value.clone(),
    }
}

impl Checker {
    /// A checked value as a run carries it: a time in whole nanoseconds, a share from 0 to 1, a quantity in its base unit.
    pub(crate) fn value_in_run(&self, value: &Value, type_: &str) -> Result<mm_contract::Value, String> {
        use mm_contract::Value as InRun;
        let whole = |n: i128| i64::try_from(n).ok().and_then(|n| InRun::try_from(n).ok()).ok_or_else(|| format!("{} is too large", value.show()));
        match type_ {
            "time" => whole(self.units.nanoseconds(value)?),
            "ratio" => {
                let percent = self.units.parse(value, type_)?;
                let share = Decimal::try_from_i128_with_scale(percent.mantissa(), percent.scale() + 2).map_err(|_| format!("{} has too many digits", value.show()))?;
                Ok(InRun::Decimal(share.normalize().into()))
            }
            _ if self.units.is_quantity(type_) => Ok(InRun::Decimal(self.units.parse(value, type_)?.into())),
            "whole" => whole(value.as_int().ok_or("this is not a whole number")?),
            "number" => Ok(InRun::Decimal(value.as_decimal().ok_or("this is not a number")?.into())),
            "switch" => value.as_bool().map(InRun::Switch).ok_or_else(|| "this is not a switch".to_string()),
            "text" | "file" | "choice" | "address" => Ok(InRun::Text(value.as_str().map_or_else(|| value.show(), str::to_string))),
            other => Err(format!("{} cannot change during a run yet", a_value_of(other))),
        }
    }
}

/// What the event does to each of its things.
struct Common {
    at: Option<Time>,
    lasts: Option<Time>,
    over: Option<Time>,
    by: By,
}

impl Model<'_> {
    /// What an event means, and what is wrong with it. With an error `asked` is empty.
    ///
    /// `end`: the end of the scenario, if there is one. `in_words`: every value is a text, as in a call of a script.
    pub(crate) fn meant(&self, place: &str, event: &Value, end: Option<Decimal>, by: By, in_words: bool, report: &mut Report) -> Meant {
        let mut meant = Meant::default();
        // A report of its own: whether it has an error is a question about this event alone.
        let mut found = Report::new();
        if let Err(e) = self.event_problem(place, event, end, by, in_words, &mut meant, &mut found) {
            self.error(&mut found, rule_for(&e), Thing::Place(place, None), e);
        }
        if found.has_errors() {
            meant.asked.clear();
        }
        for finding in found.items() {
            report.push(finding.clone());
        }
        meant
    }

    /// The error is a problem with a path or a value; other findings go to the report.
    #[allow(clippy::too_many_arguments)] // one call from one place
    fn event_problem(&self, place: &str, event: &Value, end: Option<Decimal>, by: By, in_words: bool, meant: &mut Meant, report: &mut Report) -> Result<(), String> {
        let units = &self.checker.units;
        let here = Thing::Place(place, None);
        let times: Vec<(&str, &Value)> = ["at", "for", "over"].into_iter().filter_map(|key| Some((key, event.get(key)?))).collect();
        for (_, time) in &times {
            units.nanoseconds(time)?;
            self.time(time)?;
        }
        let at = event.get("at").map_or(Ok(Decimal::ZERO), |at| self.time(at))?;
        for (key, time) in times {
            let from = if key == "at" { Decimal::ZERO } else { at };
            if end.is_some_and(|end| self.time(time).is_ok_and(|time| time.saturating_add(from) > end)) {
                self.error(report, "after-the-end", here, format!("'{key}: {}' is after the end of the scenario", time.show()));
                // An event that starts after the end also ends there. That says nothing new.
                break;
            }
        }
        let moment = |key: &str| {
            let Some(written) = event.get(key) else { return Ok(None) };
            let ns = u64::try_from(units.nanoseconds(written)?).ok().and_then(|ns| Time::new(ns).ok());
            ns.map(Some).ok_or_else(|| format!("'{key}: {}' is later than any run can end", written.show()))
        };
        let common = Common { at: moment("at")?, lasts: moment("for")?, over: moment("over")?, by };
        if let (Some(lasts), Some(over)) = (common.lasts, common.over) {
            if lasts <= over {
                let shown = |key: &str| event.get(key).map(Value::show).unwrap_or_default();
                return Err(format!("'for: {}' must be longer than 'over: {}', because the change is undone after 'for'", shown("for"), shown("over")));
            }
        }
        if common.over.is_some_and(|over| over == Time::ZERO) {
            return Err("'over' must be more than 0. Without 'over' the value changes at once".to_string());
        }
        if common.lasts.is_some_and(|lasts| lasts == Time::ZERO) {
            return Err("'for' must be more than 0. Without 'for' the change stays".to_string());
        }
        let Some(verb) = one_verb(|verb| event.has(verb))? else { return Ok(()) };
        if verb == "set" && !event.has("to") {
            return Err("'set' needs 'to': the new value".to_string());
        }
        let mut written: WrittenEvent = event.as_map().into_iter().flatten().filter(|(key, _)| *key != "at").map(|(key, value)| (key.clone(), words(value))).collect();
        let mut add = |name: &str, does: Verb| {
            written.insert(verb.to_string(), name.to_string());
            let mut asked = Asked::new(common.at, common.by, does, written.clone());
            (asked.lasts, asked.over) = (common.lasts, common.over);
            asked
        };
        let path = event.text(verb);
        if verb == "note" {
            meant.asked.push(add(path, Verb::Note { text: path.to_string() }));
            return Ok(());
        }
        if self.leads_to_lost(path) {
            // What it is stands in the file all the same.
            let is_link = self.is_lost_link(path);
            let is_part = self.is_lost_part(path);
            return match verb {
                "cut" | "restore" if is_part && !is_link => Err(format!("'{path}' (component) cannot be used with '{verb}'")),
                "power_off" | "power_on" | "restart" if is_link && !is_part => Err(format!("'{path}' (link) cannot be used with '{verb}'")),
                _ => Ok(()),
            };
        }
        let mut parts: Vec<String> = Vec::new();
        for name in self.all_copies(path) {
            if self.leads_to_lost(&name) {
                continue;
            }
            let target = self.resolve(&name)?;
            let what = target.what;
            let fits = match verb {
                "set" => target.put.is_some() && !matches!(what, What::Way | What::Motion | What::Time),
                "cut" | "restore" => what == What::Link,
                "power_off" | "power_on" | "restart" => matches!(what, What::Component | What::Assembly),
                "stop" | "start" => what == What::Program,
                _ => what == What::Port,
            };
            if !fits {
                return Err(format!("'{name}' ({}) cannot be used with '{verb}'", what.as_str()));
            }
            if let Some(why) = self.changes_nothing(&name, what, verb) {
                self.error(report, "cannot-run-yet", here, why);
                return Ok(());
            }
            match verb {
                "power_off" | "power_on" | "restart" => {
                    if !self.parts_of_event(place, verb, &name, what, &mut parts, meant, report) {
                        return Ok(());
                    }
                }
                "cut" => meant.asked.push(add(&name, Verb::Cut { link: name.clone() })),
                "restore" => meant.asked.push(add(&name, Verb::Restore { link: name.clone() })),
                "unplug" | "plug_in" => {
                    let (part, port) = split_port(&name);
                    let port = PortName::new(part, port).map_err(|e| e.to_string())?;
                    meant.asked.push(add(&name, if verb == "unplug" { Verb::Unplug { port } } else { Verb::PlugIn { port } }));
                }
                "set" => {
                    let type_ = target.type_.as_deref().unwrap_or("");
                    let value = event.get("to").map(|to| if in_words { from_words(to, type_) } else { to.clone() });
                    match self.new_value(place, &name, &target, value.as_ref(), event.has("over"), meant, report)? {
                        Some(does) => meant.asked.push(add(&name, does)),
                        None if report.has_errors() => return Ok(()),
                        None => {}
                    }
                }
                _ => meant.not_built.push(format!("'{verb}' of the program {name} is not built yet")),
            }
        }
        parts.sort_unstable();
        parts.dedup();
        if verb == "restart" && !self.can_start_so(place, event, &parts, report)? {
            return Ok(());
        }
        if verb == "power_off" {
            self.tell_sources(place, &parts, meant, report);
        }
        for part in parts {
            let name = part.clone();
            let does = match verb {
                "power_off" => Verb::PowerOff { part },
                "power_on" => Verb::PowerOn { part },
                _ => Verb::Restart { part },
            };
            meant.asked.push(add(&name, does));
        }
        Ok(())
    }

    /// Why this event would do nothing in a run, because the link that it names, or the one behind the plug, is in no run.
    ///
    /// The engine knows only the links of the run. Without this, it would stop at such an event, or the event would be lost without a word.
    fn changes_nothing(&self, name: &str, what: What, verb: &str) -> Option<String> {
        let start = name.rfind('/').map_or(0, |slash| slash + 1);
        let end = name[start..].find('.').map_or(name.len(), |dot| start + dot);
        let (link, out) = if what == What::Port {
            let (part, port) = split_port(name);
            if !self.checker.work.spend(self.links.values().map(|link| link.ends.len()).sum()) {
                return None;
            }
            let mut on = self.links.iter().filter(|(_, link)| link.ends.iter().any(|end| end.part == part && end.port == port)).peekable();
            let Some((first, _)) = on.peek() else {
                // A link that could not be read may be the one: that has its own finding
                let is_open = self.open_links.iter().any(|parts| parts.iter().any(|open| open == part));
                return (!is_open).then(|| format!("no link joins {name}, so '{verb}' would change nothing"));
            };
            let first = first.as_str();
            // With one link of the run on it, the plug does something
            let out: Option<Vec<LeftOut>> = on.map(|(name, link)| self.left_out(name, link)).collect();
            (first, out?.into_iter().next()?)
        } else {
            let link = &name[..end];
            (link, self.left_out(link, self.links.get(link)?)?)
        };
        let why = match out {
            LeftOut::Power => {
                return Some(format!(
                    "{link} carries power, and no power flows in a run, so '{verb}' would change nothing. Switch the parts off and on by name, with 'power_off' and 'power_on'"
                ));
            }
            LeftOut::OnlyChecked => "is only for the checker, and no data travels on it in a run",
            LeftOut::NobodyRuns => "has no part that runs, so nothing travels on it",
        };
        Some(format!("{link} {why}: '{verb}' would change nothing"))
    }

    fn tell_event(&self, place: &str, rule: &str, notice: String, meant: &mut Meant, report: &mut Report) {
        self.add_finding(report, Level::Notice, rule, Thing::Place(place, None), notice.clone());
        meant.notices.push(notice);
    }

    /// The parts that lose or get their power. Nothing that moves a body and is no device: the world would stand still.
    /// Returns whether the event can go on.
    #[allow(clippy::too_many_arguments)] // one call from one place
    fn parts_of_event(&self, place: &str, verb: &str, name: &str, what: What, parts: &mut Vec<String>, meant: &mut Meant, report: &mut Report) -> bool {
        let is_mover = |name: &str| self.parts.get(name).is_some_and(|part| part.moves() != "nothing" && part.def.map("ports").is_empty());
        if what == What::Component {
            if is_mover(name) && verb != "power_on" {
                let message = format!("'{name}' moves a body and is no device, so it cannot be switched off. The world would stand still");
                self.error(report, "motion-source", Thing::Place(place, None), message);
                return false;
            }
            parts.push(name.to_string());
            return true;
        }
        if !self.checker.work.spend(self.parts.len()) {
            return false;
        }
        let inside = format!("{name}/");
        let (movers, others): (Vec<&String>, Vec<&String>) = self.parts.keys().filter(|part| part.starts_with(&inside)).partition(|part| is_mover(part));
        if !movers.is_empty() {
            let one = movers.len() == 1;
            let message = format!(
                "{} {} and {} no device, so {} left out of '{verb}: {name}' and {} on",
                names(movers),
                if one { "moves a body" } else { "move bodies" },
                if one { "is" } else { "are" },
                if one { "it is" } else { "they are" },
                if one { "goes" } else { "go" },
            );
            self.tell_event(place, "motion-goes-on", message, meant, report);
        }
        parts.extend(others.into_iter().cloned());
        true
    }

    /// Can each of these parts start again in the way that the event says? Only a cold start is built.
    fn can_start_so(&self, place: &str, event: &Value, parts: &[String], report: &mut Report) -> Result<bool, String> {
        let Some(kind) = event.str("as") else { return Ok(true) };
        for part in parts.iter().filter_map(|name| self.parts.get(name)) {
            let mut kinds = if part.def.has("starts") { part.def.strings("starts") } else { vec!["cold"] };
            if part.def.has("setup") {
                kinds.push("factory");
            }
            if !kinds.contains(&kind) {
                return Err(format!("{} can restart as {}, not as {kind}", part.def.text("id"), kinds.join(", ")));
            }
        }
        if kind != "cold" {
            self.error(
                report,
                "cannot-run-yet",
                Thing::Place(place, None),
                format!("a restart as '{kind}' is not built yet. Every restart is cold: nothing that the part held in memory is left"),
            );
            return Ok(false);
        }
        Ok(true)
    }

    /// Power is not simulated: what a source feeds goes on.
    fn tell_sources(&self, place: &str, parts: &[String], meant: &mut Meant, report: &mut Report) {
        let is_off = |part: &str| parts.binary_search_by(|off| off.as_str().cmp(part)).is_ok();
        let gives = |part: &str| {
            let ports = self.parts.get(part).into_iter().flat_map(|part| part.ports.values());
            ports.into_iter().any(|port| self.type_of(port).str("class") == Some("power") && port.str("role") == Some("source"))
        };
        if !parts.iter().any(|part| gives(part)) || !self.checker.work.spend(self.links.values().map(|link| link.ends.len()).sum()) {
            return;
        }
        for link in self.links.values() {
            let feeds = |end: &&crate::model::End| self.type_of(&self.parts[&end.part].ports[&end.port]).str("class") == Some("power");
            let ends: Vec<&crate::model::End> = link.ends.iter().filter(feeds).collect();
            let role = |end: &crate::model::End| self.parts[&end.part].ports[&end.port].str("role") == Some("source");
            let sources: Vec<&str> = ends.iter().filter(|end| role(end) && is_off(&end.part)).map(|end| end.part.as_str()).collect();
            let fed: Vec<&str> = ends.iter().filter(|end| !role(end) && !is_off(&end.part)).map(|end| end.part.as_str()).collect();
            if !sources.is_empty() && !fed.is_empty() {
                let message = format!(
                    "{} gives power to {}, and nothing of that is switched off with it, because the flow of power is not simulated. Name them in events of their own",
                    names(sources),
                    names(fed)
                );
                self.tell_event(place, "power-source-off", message, meant, report);
            }
        }
    }

    /// What `set` does. Nothing if it cannot be done; the report or `not_built` says why.
    #[allow(clippy::too_many_arguments)] // one call from one place
    fn new_value(&self, place: &str, path: &str, target: &Target, value: Option<&Value>, is_slope: bool, meant: &mut Meant, report: &mut Report) -> Result<Option<Verb>, String> {
        let here = Thing::Place(place, None);
        if target.spec.as_ref().is_some_and(|s| s.flag("fixed_in_run")) {
            self.error(report, "fixed-in-run", here, format!("'{path}' cannot change during a run. Use a variant"));
            return Ok(None);
        }
        let type_ = target.type_.as_deref().unwrap_or("");
        let Some(value) = value else { return Ok(None) };
        self.checker.check_value(value, type_, target.spec.as_ref())?;
        if let Some(put) = &target.put {
            let before = report.errors().count();
            self.check_changed_port(put, value, here, report);
            if report.errors().count() > before {
                return Ok(None);
            }
        }
        if is_slope && !self.is_a_number(type_) {
            return Err(format!("{} cannot change gradually", a_value_of(type_)));
        }
        let (name, key) = path.rsplit_once('.').unwrap_or((path, ""));
        if let Some(Put::LinkCondition { condition, .. } | Put::LinkDirection { condition, .. }) = &target.put {
            if let Some(why) = never_right(self.checker, condition, value) {
                return Err(format!("{condition}: {why}"));
            }
            if let Some(why) = not_built_condition(condition) {
                self.error(report, "cannot-run-yet", here, why);
                return Ok(None);
            }
        }
        let on = match (target.what, target.put.clone()) {
            (_, Some(Put::PartSetting { part, setting })) => Changed::Setting { part, key: setting },
            (_, Some(Put::PortSetting { part, port, key })) => Changed::Port { port: PortName::new(&part, &port).map_err(|e| e.to_string())?, key },
            (_, Some(Put::LinkSetting { link, setting: key } | Put::LinkCondition { link, condition: key })) => Changed::Link { link, key, from: None },
            (_, Some(Put::LinkDirection { link, sender, condition })) => {
                let from = if self.links[&link].shape == "service" { Sender::Side(sender) } else { self.sender(&link, &sender)? };
                Changed::Link { link, key: condition, from: Some(from) }
            }
            (What::Fault, Some(Put::Nowhere)) if self.parts.contains_key(name) => Changed::Fault { part: name.to_string(), key: key.to_string() },
            (What::Fault, Some(Put::Nowhere)) => {
                let is_disturbed = key == "disturbed" && self.links[name].def.str("who_sends") == Some("lowest-identifier");
                if is_disturbed && self.checker.units.parse(value, type_).is_ok_and(|share| share > LARGEST_DISTURBED) {
                    let message = format!(
                        "{path}: with more than 11% of damaged frames a real CAN controller would sooner or later leave the bus. That is not modelled: here it goes on and sends again"
                    );
                    self.tell_event(place, "bus-disturbed", message, meant, report);
                }
                Changed::Link { link: name.to_string(), key: key.to_string(), from: None }
            }
            _ => {
                meant.not_built.push(format!("'{path}' cannot change during a run yet"));
                return Ok(None);
            }
        };
        // A link has one state for this, whatever words the file uses.
        if let (Changed::Link { link, key, from: None }, Some(is_cut)) = (&on, value.as_bool()) {
            if key == "cut" {
                let link = link.clone();
                return Ok(Some(if is_cut { Verb::Cut { link } } else { Verb::Restore { link } }));
            }
        }
        match self.checker.value_in_run(value, type_) {
            Ok(to) => Ok(Some(Verb::Set { on, to })),
            Err(why) => {
                meant.not_built.push(format!("{path}: {why}"));
                Ok(None)
            }
        }
    }

    /// The port that `from` of a link names: a port of an assembly stands for one inside.
    fn sender(&self, link: &str, sender: &str) -> Result<Sender, String> {
        let prefix = link.rfind('/').map_or("", |slash| &link[..=slash]);
        let mut port = format!("{prefix}{sender}");
        // Each step leads one assembly further inside, so this ends.
        while let Some(inside) = self.exposed.get(&port) {
            port.clone_from(inside);
        }
        let (part, name) = split_port(&port);
        PortName::new(part, name).map(Sender::Port).map_err(|e| e.to_string())
    }

    /// What a path of an event means: a name with a count stands for all its copies, wherever it is in the path. In the order of the names.
    /// Nothing if that would be more than a check may cost.
    pub(crate) fn all_copies(&self, path: &str) -> Vec<String> {
        let mut done = vec![String::new()];
        let mut segments = path.split('/').peekable();
        while let Some(segment) = segments.next() {
            let is_last = segments.peek().is_none();
            let (head, rest) = segment.split_at(if is_last { segment.find('.').unwrap_or(segment.len()) } else { segment.len() });
            // `cable.from.gps.uart.loss`: the sender can have a count too.
            let sender = rest.strip_prefix(".from.").and_then(|rest| rest.split_once('.'));
            let mut next = Vec::new();
            for before in &done {
                let full = format!("{before}{head}");
                let one = std::slice::from_ref(&full);
                let copies = self.groups.get(&full).map_or(one, Vec::as_slice);
                let senders = sender.and_then(|(part, key)| Some((self.groups.get(&format!("{before}{part}"))?, key)));
                if !self.checker.work.spend(copies.len() + senders.map_or(0, |(senders, _)| senders.len())) {
                    return Vec::new();
                }
                match senders {
                    Some((senders, key)) => next.extend(senders.iter().map(|sender| format!("{full}.from.{}.{key}", &sender[before.len()..]))),
                    None => next.extend(copies.iter().map(|copy| format!("{copy}{rest}{}", if is_last { "" } else { "/" }))),
                }
            }
            done = next;
        }
        done.sort_unstable();
        done
    }

    /// Has a value of this type a size, so that it can be more or less than another one?
    pub(crate) fn is_a_number(&self, type_: &str) -> bool {
        self.checker.is_value_type(Some(type_), &["whole", "number"])
    }
}

/// The type of a value in words: "a time", "a list of voltages".
pub(crate) fn a_value_of(type_: &str) -> String {
    if type_ == "voltages" { "a list of voltages".to_string() } else { mm_types::with_article(type_) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Places;

    /// The schema refuses these in a file. Whoever asks without it must hear of them too, because one half of such an event would be lost.
    #[test]
    fn half_an_event_is_never_lost() {
        let top = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let project = top.join("examples/ground-robot-v1");
        let mut checker = Checker::new(Places { root: project.clone(), core: top.join("library"), sources: None });
        let checked = checker.system(&project).unwrap();
        let events = checker.events(&checked).unwrap();
        let cases: [(&[(&str, &str)], &str); 4] = [
            (&[("set", "can.disturbed"), ("cut", "can")], "an event does one thing, not 'set' and 'cut'"),
            (&[("set", "can.disturbed"), ("to", "5%"), ("cut", "can")], "an event does one thing, not 'set' and 'cut'"),
            (&[("note", "x"), ("power_off", "battery")], "an event does one thing, not 'power_off' and 'note'"),
            (&[("set", "can.disturbed")], "'set' needs 'to': the new value"),
        ];
        for (event, why) in cases {
            let event = event.iter().chain(&[("at", "1s")]).map(|(key, value)| (key.to_string(), Value::from(*value))).collect();
            let mut report = Report::new();
            let meant = events.0.meant("e", &Value::Map(event), None, By::Scenario, false, &mut report);
            assert!(meant.asked.is_empty());
            assert_eq!(report.errors().map(|finding| finding.message.as_str()).collect::<Vec<_>>(), [why]);
        }
    }
}
