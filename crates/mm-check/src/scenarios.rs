//! Scenarios and tests: do they name things that exist, and ask for what is possible?

use crate::model::Model;
use crate::paths::What;
use crate::place::Thing;
use crate::report::Report;
use crate::values::compare;
use indexmap::IndexMap;
use mm_types::{Decimal, Value, with_article};
use std::cmp::Ordering;

/// What an event can do.
const VERBS: [&str; 11] = ["set", "cut", "restore", "power_off", "power_on", "stop", "start", "restart", "unplug", "plug_in", "note"];

/// The comparisons of a test.
const COMPARISONS: [&str; 7] = ["equals", "not", "above", "below", "at_least", "at_most", "between"];

/// The rule for a problem in a scenario: the path leads nowhere, or the value is wrong.
/// The reference decides this by the words of the message, so the same words decide here.
fn rule_for(message: &str) -> &'static str {
    if ["exist", "there is no", "copies"].iter().any(|words| message.contains(words)) { "bad-path" } else { "bad-value" }
}

/// The type of a value in words: "a time", "a list of voltages".
fn a_value_of(type_: &str) -> String {
    if type_ == "voltages" { "a list of voltages".to_string() } else { with_article(type_) }
}

fn verb_of(event: &Value) -> Option<&'static str> {
    VERBS.into_iter().find(|verb| event.has(verb))
}

/// One time span in which an event changes something: from, to, and the number of the event.
type Span = (i128, i128, usize);

impl Model<'_> {
    /// All scenarios and tests of the project.
    pub(crate) fn check_scenarios(&self, project: &Value, report: &mut Report) {
        let work = &self.checker.work;
        for (name, scenario) in project.map("scenarios") {
            // The tests of the project count again in each scenario.
            let tests = project.map("tests").len() + scenario.map("tests").len();
            work.begin(|| format!("the scenario {name}"));
            if !work.look(1 + tests + scenario.list("events").len() + scenario.list("expect_crash").len()) {
                return;
            }
            let place = format!("scenarios.{name}");
            let end = match self.time(scenario.get("duration").unwrap_or(&Value::from(""))) {
                Ok(end) => end,
                Err(e) => {
                    self.error(report, "bad-value", Thing::Place(&place, None), format!("duration: {e}"));
                    continue;
                }
            };
            let events = scenario.list("events");
            for (i, event) in events.iter().enumerate() {
                self.check_event(&format!("{place}.events[{}]", i + 1), event, end, report);
            }
            for path in scenario.strings("expect_crash") {
                let problem = match self.resolve(path) {
                    Ok(target) if matches!(target.what, What::Program | What::Component) => continue,
                    Ok(_) => format!("'{path}' is not a program or a component"),
                    Err(e) => e,
                };
                self.error(report, "bad-path", Thing::Place(&place, None), format!("expect_crash: {problem}"));
            }
            self.check_clashes(&place, events, report);
            // A test of the scenario replaces the one with the same name for the whole project.
            let mut tests = project.map("tests").clone();
            tests.extend(scenario.map("tests").clone());
            for (test_name, test) in &tests {
                self.check_test(&format!("{place}.tests.{test_name}"), test, end, report);
            }
        }
    }

    /// A time in a scenario, in seconds. A scenario starts at 0, so no time in it is below that.
    fn time(&self, value: &Value) -> Result<Decimal, String> {
        self.checker.measure(value, "scenario-time")
    }

    fn check_event(&self, place: &str, event: &Value, end: Decimal, report: &mut Report) {
        if let Err(e) = self.event_problem(place, event, end, report) {
            self.error(report, rule_for(&e), Thing::Place(place, None), e);
        }
    }

    /// Check one event. The error is a problem with a path or a value; other findings go to the report.
    fn event_problem(&self, place: &str, event: &Value, end: Decimal, report: &mut Report) -> Result<(), String> {
        let units = &self.checker.units;
        let times: Vec<(&str, &Value)> = ["at", "for", "over"].into_iter().filter_map(|key| Some((key, event.get(key)?))).collect();
        for (_, time) in &times {
            units.nanoseconds(time)?;
            self.time(time)?;
        }
        let at = event.get("at").map_or(Ok(Decimal::ZERO), |at| self.time(at))?;
        for (key, time) in times {
            let from = if key == "at" { Decimal::ZERO } else { at };
            if self.time(time)?.saturating_add(from) > end {
                self.error(report, "after-the-end", Thing::Place(place, None), format!("'{key}: {}' is after the end of the scenario", time.show()));
                // An event that starts after the end also ends there. That says nothing new.
                break;
            }
        }
        let Some(verb) = verb_of(event).filter(|v| *v != "note") else {
            return Ok(());
        };
        let path = event.text(verb);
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
        let target = self.resolve(path)?;
        let what = target.what;
        let fits = match verb {
            "set" => target.put.is_some() && !matches!(what, What::Way | What::Motion | What::Time),
            "cut" | "restore" => what == What::Link,
            "power_off" | "power_on" => matches!(what, What::Component | What::Assembly),
            "stop" | "start" => what == What::Program,
            "restart" => what == What::Component,
            _ => what == What::Port,
        };
        if !fits {
            return Err(format!("'{path}' ({}) cannot be used with '{verb}'", what.as_str()));
        }
        if let Some(part) = self.parts.get(path).filter(|_| matches!(verb, "power_off" | "restart")) {
            if part.moves() != "nothing" && part.def.map("ports").is_empty() {
                self.error(
                    report,
                    "motion-source",
                    Thing::Place(place, None),
                    format!("'{path}' moves a body and is no device, so it cannot be switched off. The world would stand still"),
                );
                return Ok(());
            }
            if let Some(kind) = event.str("as").filter(|_| verb == "restart") {
                let mut kinds = if part.def.has("starts") { part.def.strings("starts") } else { vec!["cold"] };
                if part.def.has("setup") {
                    kinds.push("factory");
                }
                if !kinds.contains(&kind) {
                    return Err(format!("{} can restart as {}, not as {kind}", part.def.text("id"), kinds.join(", ")));
                }
            }
        }
        if verb == "set" {
            if target.spec.as_ref().is_some_and(|s| s.flag("fixed_in_run")) {
                self.error(report, "fixed-in-run", Thing::Place(place, None), format!("'{path}' cannot change during a run. Use a variant"));
                return Ok(());
            }
            let type_ = target.type_.as_deref().unwrap_or("");
            if let Some(value) = event.get("to") {
                self.checker.check_value(value, type_, target.spec.as_ref())?;
                if let Some(put) = &target.put {
                    self.check_changed_port(put, value, Thing::Place(place, None), report);
                }
            }
            if event.has("over") && !self.is_a_number(type_) {
                return Err(format!("{} cannot change gradually", a_value_of(type_)));
            }
        }
        Ok(())
    }

    /// Has a value of this type a size, so that it can be more or less than another one?
    fn is_a_number(&self, type_: &str) -> bool {
        self.checker.is_value_type(Some(type_), &["whole", "number"])
    }

    /// Two events must not fight over one thing. The result would depend on their order.
    fn check_clashes(&self, place: &str, events: &[Value], report: &mut Report) {
        let mut seen: IndexMap<String, Vec<Span>> = IndexMap::new();
        for (i, event) in events.iter().enumerate() {
            let Some(verb) = verb_of(event) else { continue };
            // What the event changes about the thing that it names.
            let member = match verb {
                "note" => continue,
                "cut" | "restore" => ".cut",
                "power_off" | "power_on" | "restart" => ".powered",
                _ => "",
            };
            // A time that cannot be read was already reported with the event.
            let time = |key: &str| event.get(key).map_or(Some(0), |t| self.checker.units.nanoseconds(t).ok());
            if let (Some(at), Some(undo), Some(slope)) = (time("at"), time("for"), time("over")) {
                let changes = format!("{}{member}", event.text(verb));
                seen.entry(changes).or_default().push((at, at.saturating_add(undo.max(slope)), i + 1));
            }
        }
        for (changes, mut spans) in seen {
            spans.sort_unstable();
            for pair in spans.windows(2) {
                let ((from, to, first), (next, _, second)) = (pair[0], pair[1]);
                if next == from || next < to {
                    self.error(report, "events-clash", Thing::Place(place, None), format!("events {first} and {second} both change {changes} at the same time"));
                }
            }
        }
    }

    fn check_test(&self, place: &str, test: &Value, end: Decimal, report: &mut Report) {
        if test.has("script") {
            return;
        }
        if let Err(e) = self.test_problem(place, test, end, report) {
            self.error(report, rule_for(&e), Thing::Place(place, None), e);
        }
    }

    /// Check one test. The error is a problem with a path or a value; other findings go to the report.
    fn test_problem(&self, place: &str, test: &Value, end: Decimal, report: &mut Report) -> Result<(), String> {
        if let [from, to] = test.list("during") {
            let (from, to) = (self.time(from).map_err(|e| format!("during: {e}"))?, self.time(to).map_err(|e| format!("during: {e}"))?);
            if from > to {
                return Err("during: the first time is later than the second".to_string());
            }
            if to > end {
                self.error(report, "after-the-end", Thing::Place(place, None), "'during' must be inside the scenario");
            }
        }
        let path = test.text("check");
        if self.leads_to_lost(path) {
            return Ok(());
        }
        let target = self.resolve(path)?;
        let Some(type_) = &target.type_ else {
            return Err(format!("'{path}' is {}, not a value", with_article(target.what.as_str())));
        };
        let Some((comparison, wanted)) = COMPARISONS.into_iter().find_map(|key| Some((key, test.get(key)?))) else {
            return Ok(());
        };
        if !matches!(comparison, "equals" | "not") && !self.is_a_number(type_) {
            return Err(format!("'{comparison}' needs a number, but {path} is {}", a_value_of(type_)));
        }
        // A test may ask for a value outside the limits of a setting, but not for a word that is no choice.
        let choices = target.spec.as_ref().and_then(|s| s.get("choices"));
        let spec = Value::Map(choices.map(|c| ("choices".to_string(), c.clone())).into_iter().collect());
        let both = if comparison == "between" { wanted.as_list().unwrap_or(&[]) } else { std::slice::from_ref(wanted) };
        let read: Vec<Value> = both.iter().map(|value| self.checker.read_value(value, type_, Some(&spec))).collect::<Result<_, _>>()?;
        if let Some(why) = self.never_true(comparison, both, &read, type_, target.spec.as_ref()) {
            let wanted = both.iter().map(Value::show).collect::<Vec<_>>().join(" and ");
            self.warning(report, "bad-value", Thing::Place(place, None), format!("'{comparison}: {wanted}' can never be true, because {why}"));
        }
        Ok(())
    }

    /// Why a test can never be true, if that is so: it asks for a value that this thing cannot have.
    /// `read` has the values that it asks for in base units.
    fn never_true(&self, comparison: &str, wanted: &[Value], read: &[Value], type_: &str, spec: Option<&Value>) -> Option<String> {
        if !self.is_a_number(type_) {
            return None;
        }
        // The narrower limit counts. A limit that cannot be read was reported with the definition.
        let limit = |key: &str| {
            let written = spec.and_then(|spec| spec.get(key)).or_else(|| self.checker.least(type_).filter(|_| key == "min"))?;
            Some((written, self.checker.check_value(written, type_, None).ok()?))
        };
        let (min, max) = (limit("min"), limit("max"));
        let is = |value: &Value, limit: &Option<(&Value, Value)>, order: &[Ordering]| {
            limit.as_ref().is_some_and(|(_, limit)| compare(value, limit).is_some_and(|found| order.contains(&found)))
        };
        let below = |shown: &Value| format!("it is never below {}", shown.show());
        let above = |shown: &Value| format!("it is never above {}", shown.show());
        use Ordering::{Equal, Greater, Less};
        let (first, last) = (read.first()?, read.last()?);
        if comparison == "between" && compare(first, last) == Some(Greater) {
            return Some(format!("{} is more than {}", wanted.first()?.show(), wanted.last()?.show()));
        }
        // What the test asks for reaches from `first` to `last`, or goes on without an end on one side.
        let (is_too_low, is_too_high) = match comparison {
            "equals" | "between" => (is(last, &min, &[Less]), is(first, &max, &[Greater])),
            "at_most" => (is(last, &min, &[Less]), false),
            "below" => (is(last, &min, &[Less, Equal]), false),
            "at_least" => (false, is(first, &max, &[Greater])),
            "above" => (false, is(first, &max, &[Greater, Equal])),
            _ => (false, false),
        };
        match (min, max) {
            (Some((min, _)), _) if is_too_low => Some(below(min)),
            (_, Some((max, _))) if is_too_high => Some(above(max)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::project;

    fn scenario(events: &str, tests: &str) -> Vec<String> {
        let text = format!(
            "components: {{ m: {{ type: lib/drive, settings: {{ node_id: 1 }} }}, p: {{ type: lib/physics }}, a: {{ type: unknown, has_ports: {{ u: {{ type: uart, level: 5V, mac: x }} }} }} }}
bodies: {{ b: {{ motion: {{ by: p }}, mass: 1kg }} }}
links: {{ l: {{ cable: lib/wire, ports: [a.u, a.u] }} }}
scenarios: {{ s: {{ duration: 0.3s, events: [{events}], tests: {{ {tests} }} }} }}"
        );
        project(&text).into_iter().filter_map(|l| l.contains("scenarios.s").then(|| l.replace("p scenarios.s.", ""))).collect()
    }

    #[test]
    fn times_are_exact() {
        assert!(scenario("{ at: 0.1s, cut: l, for: 0.2s }", "").is_empty());
        assert_eq!(scenario("{ at: 0.1s, cut: l, for: 201ms }", ""), ["error[after-the-end] events[1]: 'for: 201ms' is after the end of the scenario"]);
        assert_eq!(scenario("{ at: 0.5ns, cut: l }", ""), ["error[bad-value] events[1]: '0.5ns' is not a whole number of nanoseconds"]);
    }

    #[test]
    fn what_an_event_can_do() {
        assert_eq!(
            scenario(
                "{ at: 0s, cut: m }, { at: 0s, restart: m, as: warm }, { at: 0s, power_off: p }, { at: 0s, set: m.node_id, to: 10 }, { at: 0s, set: m.x, to: 1 }, { at: 0s, note: hello }",
                ""
            ),
            [
                "error[bad-value] events[1]: 'm' (component) cannot be used with 'cut'",
                "error[bad-value] events[2]: drive can restart as cold, hot, not as warm",
                "error[motion-source] events[3]: 'p' moves a body and is no device, so it cannot be switched off. The world would stand still",
                "error[bad-value] events[4]: 10 is outside 1 to 9",
                "error[bad-path] events[5]: 'm.x' does not exist",
            ]
        );
    }

    #[test]
    fn events_that_fight() {
        assert_eq!(
            scenario("{ at: 100ms, cut: l, for: 100ms }, { at: 200ms, cut: l }, { at: 150ms, restore: l }", "").iter().map(String::as_str).collect::<Vec<_>>(),
            ["error[events-clash] p scenarios.s: events 1 and 3 both change l.cut at the same time"]
        );
    }

    #[test]
    fn what_a_test_can_ask() {
        assert_eq!(
            scenario(
                "",
                "a: { check: l.lost, below: 5 }, b: { check: l.up, above: 1 }, c: { check: l, equals: 1 }, d: { check: l.delay_max, between: [1ms, 5V] }, e: { check: l.up, equals: true, during: [0.2s, 0.1s] }"
            ),
            [
                "error[bad-value] tests.b: 'above' needs a number, but l.up is a switch",
                "error[bad-value] tests.c: 'l' is a link, not a value",
                "error[bad-value] tests.d: '5V' is a voltage, but a time is needed",
                "error[bad-value] tests.e: during: the first time is later than the second",
            ]
        );
    }
}
