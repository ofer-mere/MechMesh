//! Scenarios and tests: do they name things that exist, and ask for what is possible?

use crate::events::{MAX_CHANGES, a_value_of, rule_for, verb_of};
use crate::model::Model;
use crate::paths::What;
use crate::place::Thing;
use crate::report::Report;
use crate::values::compare;
use crate::wording::{names, names_or_none};
use mm_contract::{Asked, By, Verb, overlap};
use mm_types::{Decimal, Map, Time, Value, with_article};
use std::cmp::Ordering;
use std::collections::HashMap;

/// The comparisons of a test.
const COMPARISONS: [&str; 7] = ["equals", "not", "above", "below", "at_least", "at_most", "between"];

impl Model<'_> {
    /// All scenarios and tests of the project.
    pub(crate) fn check_scenarios(&self, project: &Value, report: &mut Report) {
        let work = &self.checker.work;
        let common = project.map("tests");
        if project.map("scenarios").is_empty() {
            // Then the project runs once, with these tests. Nobody knows here how long.
            work.begin(|| "the tests".to_string());
            if !work.look(1 + common.len()) {
                return;
            }
            for (name, test) in common {
                self.check_test(&format!("tests.{name}"), test, None, report);
            }
            self.check_needs("", common, common, report);
        }
        for (name, scenario) in project.map("scenarios") {
            // The tests of the project count again in each scenario.
            let tests = common.len() + scenario.map("tests").len();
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
            let changes = self.check_events(&place, events, end, report);
            for path in scenario.strings("expect_crash") {
                let problem = match self.resolve(path) {
                    Ok(target) if matches!(target.what, What::Program | What::Component) => continue,
                    Ok(_) => format!("'{path}' is not a program or a component"),
                    Err(e) => e,
                };
                self.error(report, "bad-path", Thing::Place(&place, None), format!("expect_crash: {problem}"));
            }
            if let Some(changes) = changes {
                self.check_clashes(&place, changes, report);
            }
            // A test of the scenario replaces the one with the same name for the whole project.
            let mut tests = common.clone();
            tests.extend(scenario.map("tests").clone());
            for (test_name, test) in &tests {
                self.check_test(&format!("{place}.tests.{test_name}"), test, Some(end), report);
            }
            self.check_needs(&format!("{place}."), &tests, common, report);
        }
    }

    /// A time in a scenario, in seconds. A scenario starts at 0, so no time in it is below that.
    pub(crate) fn time(&self, value: &Value) -> Result<Decimal, String> {
        self.checker.measure(value, "scenario-time")
    }

    /// Checks each event and writes out what it changes. Each change stands with the number of its event and a name for a message.
    /// Nothing if there are too many.
    fn check_events(&self, place: &str, events: &[Value], end: Decimal, report: &mut Report) -> Option<Vec<(Asked, usize, String)>> {
        let mut changes: Vec<(Asked, usize, String)> = Vec::new();
        for (i, event) in events.iter().enumerate() {
            let meant = self.meant(&format!("{place}.events[{}]", i + 1), event, Some(end), By::Scenario, false, report);
            let verb = verb_of(event).unwrap_or_default();
            if meant.asked.is_empty() && matches!(verb, "stop" | "start") {
                // No run can do this yet, so there is no word for it. Two of them for one program clash like two for the power of one part.
                let moment = |key: &str| event.get(key).and_then(|t| self.checker.units.nanoseconds(t).ok()).and_then(|ns| Time::new(u64::try_from(ns).ok()?).ok());
                let program = event.text(verb).to_string();
                let mut asked = Asked::new(moment("at"), By::Scenario, Verb::PowerOff { part: program.clone() }, Default::default());
                asked.lasts = moment("for");
                changes.push((asked, i + 1, program));
            }
            // What the event changes about the thing that it names.
            let member = match verb {
                "note" => continue,
                "cut" | "restore" => ".cut",
                "power_off" | "power_on" | "restart" => ".powered",
                _ => "",
            };
            for asked in meant.asked {
                let name = format!("{}{member}", asked.written.get(verb).map_or("", String::as_str));
                changes.push((asked, i + 1, name));
            }
            if changes.len() > MAX_CHANGES {
                let message = format!("the events change more than {MAX_CHANGES} things when every counted name is written out");
                self.error(report, "too-large", Thing::Place(place, None), message);
                return None;
            }
        }
        Some(changes)
    }

    /// Two events must not fight over one thing. The result would depend on their order.
    fn check_clashes(&self, place: &str, changes: Vec<(Asked, usize, String)>, report: &mut Report) {
        let mut names: Vec<(usize, String)> = Vec::with_capacity(changes.len());
        let mut asked: Vec<Asked> = Vec::with_capacity(changes.len());
        for (one, number, name) in changes {
            asked.push(one);
            names.push((number, name));
        }
        while let Some((first, second)) = overlap(&asked) {
            let (other, name) = &names[second];
            self.error(report, "events-clash", Thing::Place(place, None), format!("events {} and {other} both change {name} at the same time", names[first].0));
            // The later event is out, and the others are compared without it: each has one finding.
            let other = *other;
            let mut keep = names.iter().map(|(number, _)| *number != other).collect::<Vec<_>>().into_iter();
            asked.retain(|_| keep.next().unwrap_or(true));
            names.retain(|(number, _)| *number != other);
            if report.is_full() || !self.checker.work.spend(asked.len().saturating_mul(8)) {
                return;
            }
        }
    }

    /// Do the tests that a test needs exist, and does none need itself? `common` are the tests of the project: they count in every scenario,
    /// so they can only need each other.
    fn check_needs(&self, place: &str, tests: &Map, common: &Map, report: &mut Report) {
        let wrong = |report: &mut Report, name: &str, message: String| self.error(report, "test-needs", Thing::Place(&format!("{place}tests.{name}"), None), message);
        // One of the project stays one, unless the scenario has its own with this name.
        let is_common = |name: &str| common.get(name).is_some_and(|test| tests.get(name).is_some_and(|own| own == test));
        // 1: on the way that is being followed. 2: done.
        let mut state: HashMap<&str, u8> = HashMap::new();
        for (name, test) in tests {
            for need in test.strings("needs") {
                if need == name {
                    wrong(report, name, "needs itself, so it could never be judged".to_string());
                } else if !tests.contains_key(need) {
                    wrong(report, name, format!("needs the test '{need}', which does not exist. There are: {}", names_or_none(tests.keys())));
                } else if is_common(name) && !is_common(need) && !common.contains_key(need) {
                    wrong(
                        report,
                        name,
                        format!("needs '{need}', which is only a test of this scenario. A test of the project counts in every scenario, so it can only need tests of the project"),
                    );
                }
            }
            if state.contains_key(name.as_str()) {
                continue;
            }
            // The way from this test over what it needs, without a call inside a call: the way can be long.
            let mut way: Vec<(&str, Vec<&str>)> = vec![(name, test.strings("needs"))];
            state.insert(name, 1);
            while let Some((at, open)) = way.last_mut() {
                let Some(need) = open.pop() else {
                    state.insert(at, 2);
                    way.pop();
                    continue;
                };
                if need == *at {
                    continue;
                }
                match (state.get(need), tests.get_key_value(need)) {
                    (Some(1), _) => {
                        let from = way.iter().position(|(on, _)| *on == need).unwrap_or(0);
                        let circle: Vec<&str> = way[from..].iter().map(|(on, _)| *on).collect();
                        wrong(report, circle[0], format!("needs itself over others, so none of them could ever be judged: {}", names(circle.iter().chain([&circle[0]]))));
                    }
                    (None, Some((need, test))) => {
                        state.insert(need, 1);
                        way.push((need, test.strings("needs")));
                    }
                    _ => {}
                }
            }
        }
    }

    fn check_test(&self, place: &str, test: &Value, end: Option<Decimal>, report: &mut Report) {
        if test.has("script") {
            return;
        }
        if let Err(e) = self.test_problem(place, test, end, report) {
            self.error(report, rule_for(&e), Thing::Place(place, None), e);
        }
    }

    /// Check one test. The error is a problem with a path or a value; other findings go to the report.
    fn test_problem(&self, place: &str, test: &Value, end: Option<Decimal>, report: &mut Report) -> Result<(), String> {
        if let [from, to] = test.list("during") {
            let (from, to) = (self.time(from).map_err(|e| format!("during: {e}"))?, self.time(to).map_err(|e| format!("during: {e}"))?);
            if from > to {
                return Err("during: the first time is later than the second".to_string());
            }
            if end.is_some_and(|end| to > end) {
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
        let is_change = test.flag("change");
        if is_change && !self.is_a_number(type_) {
            return Err(format!("'change' needs a number, but {path} is {}", a_value_of(type_)));
        }
        if is_change && !test.has("during") {
            return Err("'change' compares with the value at the start of 'during', so it needs 'during'".to_string());
        }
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
        if let Some(why) = self.never_true(comparison, both, &read, type_, target.spec.as_ref(), is_change) {
            let wanted = both.iter().map(Value::show).collect::<Vec<_>>().join(" and ");
            self.warning(report, "bad-value", Thing::Place(place, None), format!("'{comparison}: {wanted}' can never be true, because {why}"));
        }
        Ok(())
    }

    /// Why a test can never be true, if that is so: it asks for a value that this thing cannot have.
    /// `read` has the values that it asks for in base units.
    /// With `is_change` they are compared with a difference, and that can also be below the lowest value.
    fn never_true(&self, comparison: &str, wanted: &[Value], read: &[Value], type_: &str, spec: Option<&Value>, is_change: bool) -> Option<String> {
        if !self.is_a_number(type_) {
            return None;
        }
        // The narrower limit counts. A limit that cannot be read was reported with the definition.
        let limit = |key: &str| {
            if is_change {
                return None;
            }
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
