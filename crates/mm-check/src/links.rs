//! One link: do the ports at its ends understand each other?

use crate::events::{never_right, not_built_condition};
use crate::fit::way_name;
use crate::model::{Link, Model, Part};
use crate::place::Thing;
use crate::report::Report;
use crate::same::Same;
use crate::wording::{float, general_with, names, names_or_none};
use indexmap::{IndexMap, IndexSet};
use mm_types::{Decimal, Value};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

/// The kinds of signal that are more than a level. They can be drawn and compared, but no wire carries them yet.
pub(crate) const NOT_BUILT_SIGNALS: [&str; 4] = ["pwm", "analog", "rc-signal", "encoder"];

/// One end of a link, with everything that the rules ask about it.
#[derive(Clone, Copy)]
pub(crate) struct Joined<'m> {
    /// The full name of the part.
    pub part_name: &'m str,
    /// The part itself.
    pub part: &'m Part,
    /// Its port.
    pub port: &'m Value,
    /// Only for a service: the side that it joins.
    pub side: Option<&'m str>,
    /// `part.port`, for messages.
    pub name: &'m str,
}

/// Names with the value that each one has, for messages.
fn who_has<'v>(have: impl IntoIterator<Item = (&'v str, &'v Value)>) -> String {
    names(have.into_iter().map(|(name, value)| format!("{name} has {}", value.show())))
}

/// The protocols of a port: the chosen one, or all that it can speak. Nothing if it does not say.
pub(crate) fn protocols_of(port: &Value) -> Option<Vec<&str>> {
    port.str("protocol").map(|p| vec![p]).or_else(|| port.has("protocols").then(|| port.strings("protocols")))
}

/// Why a link of the file is in no run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LeftOut {
    /// It carries power. The checker adds it up, and no run simulates its flow.
    Power,
    /// Its type says `simulated: false`.
    OnlyChecked,
    /// Its signal is not built yet, and no part on it runs. With one that runs, the project has an error.
    NobodyRuns,
}

impl Model<'_> {
    /// Everything about one link: do the ports at its ends fit together?
    pub(crate) fn check_link(&self, path: &str, link: &Link, report: &mut Report) {
        let ways = link.def.map("ways");
        // A link type without ways, such as power wiring, has none to choose.
        if !(ways.is_empty() && link.way.is_none()) && !link.way.as_ref().is_some_and(|w| ways.contains_key(w)) {
            let message = format!("{} has no way '{}'. It has: {}", link.def.text("id"), way_name(&link.way), names_or_none(ways.keys()));
            self.error(report, "unknown-way", Thing::Link(path), message);
        }
        let shown: Vec<String> = link.ends.iter().map(|e| format!("{}.{}", e.part, e.port)).collect();
        let ends: Vec<Joined> = link
            .ends
            .iter()
            .zip(&shown)
            .map(|(e, name)| {
                let part = &self.parts[&e.part];
                Joined { part_name: &e.part, part, port: &part.ports[&e.port], side: e.side.as_deref(), name }
            })
            .collect();
        self.check_pairs(path, &ends, report);
        self.check_port_settings(path, link, &ends, report);
        for end in &ends {
            if self.type_of(end.port).str("rate") == Some("unknown") && !end.port.has("speed") {
                self.note(report, "unknown-speed", Thing::Link(path), format!("nobody knows how fast the Ethernet of {} is", end.name));
            }
        }
        self.check_clocks(path, &ends, report);
        self.check_pauses(path, &ends, report);
        if let Some(protocol) = link.intended.get("protocol") {
            self.protocols.check(&protocol.show(), &self.at.thing(Thing::Link(path)).below("intended"), report);
        }
        self.check_common_protocol(path, link, &ends, report);
        self.check_part_settings(path, link, &ends, report);
        if link.shape == "air" {
            self.check_air(path, link, &ends, report);
        }
        self.check_roles(path, &ends, report);
        self.check_terminators(path, link, &ends, report);
        let is_limited = link.conditions.contains_key("rate_limit") || link.from.values().any(|direction| direction.has("rate_limit"));
        if is_limited && matches!(link.shape, "cable" | "bus") {
            for end in ends.iter().filter(|e| !e.port.has("send_queue")) {
                self.note(report, "queue", Thing::Link(path), format!("{} has no send_queue, so nobody knows how much can wait for the limited link", end.name));
            }
        }
        if link.def.get("simulated").and_then(Value::as_bool) != Some(false) {
            self.check_open_inputs(&ends, report);
            self.check_not_built(path, link, &ends, report);
        }
        self.check_identifiers(path, &ends, report);
    }

    /// Is this link in the file and in no run? The one answer for the events, for the start and for the system of a run.
    ///
    /// Nothing for a link that lost a part by another mistake: nobody knows then who would be on it.
    pub(crate) fn left_out(&self, path: &str, link: &Link) -> Option<LeftOut> {
        let ports = || link.ends.iter().filter_map(|end| self.parts.get(&end.part).and_then(|part| Some((part, part.ports.get(&end.port)?))));
        if link.def.get("simulated").and_then(Value::as_bool) == Some(false) {
            let is_power = ports().any(|(_, port)| self.type_of(port).str("class") == Some("power"));
            return Some(if is_power { LeftOut::Power } else { LeftOut::OnlyChecked });
        }
        let is_quiet = ports().any(|(_, port)| NOT_BUILT_SIGNALS.contains(&port.text("type"))) && !ports().any(|(part, _)| part.runs());
        (is_quiet && !self.cut_links.contains(path)).then_some(LeftOut::NobodyRuns)
    }

    /// What the format can say about a link, and no run can do yet. And a limit that nothing can pass.
    fn check_not_built(&self, path: &str, link: &Link, ends: &[Joined], report: &mut Report) {
        let kinds: IndexSet<&str> = ends.iter().map(|end| end.port.text("type")).filter(|type_| NOT_BUILT_SIGNALS.contains(type_)).collect();
        // Where no part runs, nothing is sent.
        if !kinds.is_empty() && ends.iter().any(|end| end.part.runs()) {
            let message = format!("{} on a wire is not built yet. A wire of this version carries only high and low", names(kinds));
            self.error(report, "cannot-run-yet", Thing::Link(path), message);
        }
        for end in ends {
            // What the definition of the part gives is a fact about it. Only what the project asks for is refused.
            let is_own = |given: &Value| {
                end.part.library.is_some()
                    && end.part.def.map("ports").get(end.port.str("base").unwrap_or("")).and_then(|port| port.get("data_bitrate")).is_some_and(|own| own.show() == given.show())
            };
            if end.port.get("data_bitrate").is_some_and(|given| !is_own(given)) {
                let message = format!("{} asks for a data_bitrate, which is CAN FD. That is not built yet. Leave it out, and the port runs as classic CAN", end.name);
                self.error(report, "cannot-run-yet", Thing::Link(path), message);
            }
        }
        let directions = link.from.iter().map(|(sender, facts)| (format!("from.{sender}."), facts.as_map()));
        for (place, conditions) in std::iter::once((String::new(), Some(&link.conditions))).chain(directions) {
            for (condition, value) in conditions.into_iter().flatten() {
                if let Some(why) = never_right(self.checker, condition, value) {
                    self.error(report, "bad-value", Thing::Link(path), format!("{place}{condition}: {why}"));
                }
                if let Some(why) = not_built_condition(condition) {
                    self.error(report, "cannot-run-yet", Thing::Link(path), format!("{place}{why}"));
                }
            }
        }
    }

    /// Settings of the ports: which must be equal, and which must differ. The rules are data in `port-types.yaml`.
    fn check_port_settings(&self, path: &str, link: &Link, ends: &[Joined], report: &mut Report) {
        for (key, spec) in self.checker.vocab.map("port_settings") {
            // A value that cannot be read was reported at its port. It takes no part in the comparison.
            let read = |value: &Value| self.checker.check_value(value, spec.text("type"), Some(spec));
            let have: Vec<(&str, &Value)> = ends.iter().filter_map(|e| Some((e.name, e.port.get(key)?))).collect();
            if let Some(intended) = link.intended.get(key) {
                match read(intended) {
                    Ok(wanted) => self.check_intended(path, key, intended, &wanted, ends, spec, report),
                    Err(e) => self.error(report, "bad-value", Thing::Link(path), format!("intended.{key}: {e}")),
                }
                continue;
            }
            let good: Vec<(&str, &Value, Value)> = have.iter().filter_map(|(name, value)| Some((*name, *value, read(value).ok()?))).collect();
            let all_equal = good.iter().all(|(_, _, v)| *v == good[0].2);
            let lacks = |e: &&Joined| !e.port.has(key) && self.has_setting(e.port, key);
            if let (Some(usual), Some((first, written, value)), true) = (spec.get("if_missing"), good.first(), all_equal) {
                let silent: Vec<&str> = ends.iter().filter(lacks).filter(|e| !e.port.strings("unknown").contains(&key.as_str())).map(|e| e.name).collect();
                if !silent.is_empty() && read(usual).is_ok_and(|usual| usual != *value) {
                    let message = format!(
                        "{first} has {key} {}, but {} has no {key}. The usual value is {}, and they would not understand each other",
                        written.show(),
                        silent.join(", "),
                        usual.show()
                    );
                    self.warning(report, "not-set", Thing::Link(path), message);
                }
            }
            match spec.str("rule") {
                _ if key == "protocol" => {}
                Some("match") if link.shape != "air" => {
                    if !all_equal {
                        let message = format!("{key} must be the same everywhere: {}", who_has(good.iter().map(|(name, value, _)| (*name, *value))));
                        self.error(report, "must-match", Thing::Link(path), message);
                    }
                    if let (Some((_, value)), "baud" | "bitrate") = (have.first(), key.as_str()) {
                        for end in ends.iter().filter(lacks) {
                            self.warning(report, "not-set", Thing::Link(path), format!("{} has no {key}. The others use {}", end.name, value.show()));
                        }
                    }
                }
                // Addresses that are text belong to networks. `check_networks` compares them.
                Some("differ") if key != "address" || have.iter().any(|(_, v)| v.as_int().is_some()) => self.differ(path, key, &have, report),
                _ => {}
            }
        }
    }

    /// The ports of a bus against the value that the user meant it to have.
    #[allow(clippy::too_many_arguments)] // only `check_port_settings` calls it
    fn check_intended(&self, path: &str, key: &str, intended: &Value, wanted: &Value, ends: &[Joined], spec: &Value, report: &mut Report) {
        for end in ends {
            match end.port.get(key) {
                Some(value) => {
                    if self.checker.check_value(value, spec.text("type"), Some(spec)).is_ok_and(|v| v != *wanted) {
                        let message = format!("{} has {key} {}, but this bus is meant to use {}", end.name, value.show(), intended.show());
                        self.error(report, "must-match", Thing::Link(path), message);
                    }
                }
                None if self.has_setting(end.port, key) => {
                    self.warning(report, "not-set", Thing::Link(path), format!("{} has no {key}. This bus is meant to use {}", end.name, intended.show()));
                }
                None => {}
            }
        }
    }

    /// The clock of a controller against what the other parts can follow.
    pub(crate) fn check_clocks(&self, path: &str, ends: &[Joined], report: &mut Report) {
        // The same port again says nothing new.
        let mut seen = HashSet::new();
        let limits = ends.iter().filter_map(|target| Some((target, self.number(target.port.get("max_clock"), "frequency")?)));
        let limits: Vec<(&Joined, Decimal)> = limits.filter(|(target, _)| seen.insert(target.name)).collect();
        let Some(lowest) = limits.iter().map(|(_, most)| *most).min() else { return };
        seen.clear();
        for controller in ends {
            let Some(clock) = self.number(controller.port.get("clock"), "frequency").filter(|clock| *clock > lowest) else { continue };
            if !seen.insert(controller.name) {
                continue;
            }
            if report.is_full() {
                return;
            }
            if !self.checker.work.spend(limits.len()) {
                return;
            }
            for (target, most) in limits.iter().filter(|(target, _)| target.name != controller.name) {
                if clock > *most {
                    let shown = |port: &Value, key: &str| port.get(key).map_or_else(String::new, Value::show);
                    let message = format!("{} uses {}, but {} can only follow {}", controller.name, shown(controller.port, "clock"), target.name, shown(target.port, "max_clock"));
                    self.error(report, "clock-too-fast", Thing::Link(path), message);
                }
            }
        }
    }

    /// Is there a protocol that everybody on the link can speak? On the air each radio only needs a partner.
    pub(crate) fn check_common_protocol(&self, path: &str, link: &Link, ends: &[Joined], report: &mut Report) {
        let speak: Vec<(&str, Vec<&str>)> = ends.iter().filter_map(|e| Some((e.name, protocols_of(e.port)?))).collect();
        let Some(((_, first), others)) = speak.split_first().filter(|(_, others)| !others.is_empty() && link.shape != "air") else {
            return;
        };
        if !self.checker.work.spend(speak.iter().map(|(_, spoken)| spoken.len() + first.len()).sum()) {
            return;
        }
        let mut common = first.clone();
        for (_, spoken) in others {
            let spoken: HashSet<&str> = spoken.iter().copied().collect();
            common.retain(|protocol| spoken.contains(protocol));
        }
        if common.is_empty() {
            let message = format!("no common protocol: {}", names(speak.iter().map(|(name, s)| format!("{name} speaks {}", s.join("/")))));
            self.error(report, "must-match", Thing::Link(path), message);
        }
    }

    /// Settings of whole parts that must be equal or different on one link, such as the node number on a CAN bus.
    fn check_part_settings(&self, path: &str, link: &Link, ends: &[Joined], report: &mut Report) {
        let mut found: IndexMap<(&str, &str), IndexMap<&str, &Value>> = IndexMap::new();
        for end in ends {
            if !self.checker.work.look(3 * end.part.def.map("settings").len()) {
                return;
            }
            for (setting, spec) in end.part.def.map("settings") {
                for word in ["must_differ_on", "must_match_on"] {
                    if let Some(value) = end.part.settings.get(setting).filter(|_| self.counts_on(end.port, spec, word)) {
                        // A part can have several ports on this link. It is still one part with one value.
                        found.entry((word, setting)).or_default().entry(end.part_name).or_insert(value);
                    }
                }
            }
        }
        for ((word, setting), have) in found {
            if report.is_full() {
                return;
            }
            let have: Vec<(&str, &Value)> = have.into_iter().collect();
            if word == "must_differ_on" {
                self.differ(path, setting, &have, report);
            } else if link.shape != "air" && have.iter().any(|(_, v)| v.show() != have[0].1.show()) {
                self.error(report, "must-match", Thing::Link(path), format!("{setting} must be the same everywhere: {}", who_has(have)));
            }
        }
    }

    /// Does the rule `word` of a setting count on this port? It names ports, or a medium: `any-can`.
    pub(crate) fn counts_on(&self, port: &Value, spec: &Value, word: &str) -> bool {
        let names = spec.strings(word);
        if names.is_empty() {
            return false;
        }
        let any = format!("any-{}", self.type_of(port).text("medium"));
        names.into_iter().any(|name| name == port.text("base") || name == any)
    }

    /// Who has the same value as somebody before? The first one with that value is named.
    pub(crate) fn differ(&self, path: &str, key: &str, have: &[(&str, &Value)], report: &mut Report) {
        let mut first: HashMap<Same, &str> = HashMap::new();
        for (name, value) in have {
            if report.is_full() {
                return;
            }
            match first.entry(Same::of(value)) {
                Entry::Occupied(before) => {
                    self.error(report, "must-differ", Thing::Link(path), format!("{} and {name} both use {key} {}", before.get(), value.show()));
                }
                Entry::Vacant(free) => {
                    free.insert(*name);
                }
            }
        }
    }

    /// Some protocols end a message with a pause. If bytes arrive in big pieces, the pause is lost.
    ///
    /// The pause follows from a division, so it is not exact by nature. This rule uses binary fractions
    /// and leaves a small room for them, as the reference does.
    fn check_pauses(&self, path: &str, ends: &[Joined], report: &mut Report) {
        let mut spoken: Vec<&str> = ends
            .iter()
            .filter_map(|e| match (e.port.str("protocol").filter(|p| !p.is_empty()), &e.port.strings("protocols")[..]) {
                (Some(chosen), _) => Some(chosen),
                (None, [only]) => Some(*only),
                _ => None,
            })
            .collect();
        spoken.sort_unstable();
        let ends_with = spoken.into_iter().find_map(|name| Some((name, self.protocols.get(name)?.get("pause_ends_message")?)));
        let serial: Vec<&Joined> = ends.iter().filter(|e| self.has_setting(e.port, "max_chunk")).collect();
        let numbers = |key: &str, quantity: &str| -> Vec<f64> { serial.iter().filter_map(|e| self.number(e.port.get(key), quantity)).map(float).collect() };
        let (mut rates, own) = (numbers("baud", "data-rate"), numbers("message_pause", "time"));
        // At speed 0 nothing ever arrives, and no pause has a length. The rest of the check leaves this speed out.
        for end in serial.iter().filter(|e| self.number(e.port.get("baud"), "data-rate") == Some(Decimal::ZERO)) {
            self.error(report, "bad-value", Thing::Link(path), format!("{}: baud is 0, so no data can ever pass", end.name));
        }
        rates.retain(|rate| *rate != 0.0);
        let least = |of: &[f64]| of.iter().copied().fold(f64::INFINITY, f64::min);
        let pause = if own.is_empty() { ends_with.map(|(name, rule)| (name, self.pause(rule, rates.first().copied()))) } else { Some(("", Some(least(&own)))) };
        if let (Some((protocol, None)), false) = (pause, serial.is_empty()) {
            let missing = if rates.is_empty() { "the speed" } else { "how many characters that takes" };
            self.note(report, "max-chunk", Thing::Link(path), format!("{protocol} ends a message with a pause, but nobody says {missing}, so nobody knows how long it is"));
            if rates.is_empty() {
                return;
            }
        }
        let (mut limit, mut why) = (0.001, "1 ms".to_string());
        if let Some((_, Some(pause))) = pause {
            if pause / 2.0 < limit {
                limit = pause / 2.0;
                why = format!("half of the pause that ends a message ({} ms)", general_with(pause * 1000.0, 3));
            }
        }
        if !rates.is_empty() {
            // Never less than one byte.
            limit = f64::max(limit, 12.0 / least(&rates));
        }
        for end in &serial {
            let Some(chunk) = self.number(end.port.get("max_chunk"), "time") else { continue };
            if float(chunk) > limit * (1.0 + 1e-9) {
                let written = end.port.get("max_chunk").map_or_else(String::new, Value::show);
                let message =
                    format!("{}: max_chunk {written} is longer than {why}. A receiver could join two messages. Leave it out, and the engine takes a fitting one", end.name);
                self.error(report, "max-chunk", Thing::Link(path), message);
            }
        }
        for end in ends.iter().filter(|_| ends_with.is_some()) {
            if end.part.way_facts().str("kind") == Some("model") && end.port.has("address") && !end.port.has("answer_delay") {
                let message = format!("nobody says how long {} needs to answer (answer_delay). It will answer at once", end.name);
                self.note(report, "answer-delay", Thing::Link(path), message);
            }
        }
    }

    /// How long the pause of a protocol is, in seconds, at this speed. Nothing if nobody says it.
    fn pause(&self, rule: &Value, rate: Option<f64>) -> Option<f64> {
        let rate = rate?;
        if rate <= 19200.0 {
            // One character is 10 bits on the wire.
            rule.get("characters").and_then(Value::as_decimal).map(|characters| float(characters) * 10.0 / rate)
        } else {
            self.number(rule.get("above_19200"), "time").map(float)
        }
    }

    /// A bus needs a terminator at each end. The severity follows rule CAN-02 of the checker notes.
    fn check_terminators(&self, path: &str, link: &Link, ends: &[Joined], report: &mut Report) {
        let ends: Vec<&Joined> = ends.iter().filter(|e| self.has_setting(e.port, "terminator")).collect();
        let ([first, .., last], "bus") = (&ends[..], link.shape) else {
            return;
        };
        let outer: IndexSet<&str> = [first.name, last.name].into_iter().collect();
        let unknown: Vec<&str> = ends.iter().filter(|e| !e.port.has("terminator")).map(|e| e.name).collect();
        let on: Vec<&str> = ends.iter().filter(|e| e.port.flag("terminator")).map(|e| e.name).collect();
        let rule = "termination";
        // Something on this bus could not be read, and it can have a terminator.
        if self.cut_links.contains(path) && on.len() <= 2 {
            return;
        }
        if on.len() > 2 || on.is_empty() && unknown.is_empty() {
            let where_on = if on.is_empty() { "none".to_string() } else { on.join(", ") };
            self.error(report, rule, Thing::Link(path), format!("{} terminators ({where_on}). A bus needs two, one at each end", on.len()));
        } else if !unknown.is_empty() {
            self.note(report, rule, Thing::Link(path), format!("nobody says whether {} has a terminator", unknown.join(", ")));
        } else if on.len() < 2 || link.in_order && on.iter().copied().collect::<IndexSet<&str>>() != outer {
            let which = if link.in_order { format!(" ({} and {})", first.name, last.name) } else { String::new() };
            self.warning(report, rule, Thing::Link(path), format!("terminators at {}. A bus needs two, one at each end{which}", on.join(", ")));
        } else if !link.in_order {
            self.note(report, rule, Thing::Link(path), "two terminators, but without 'ports_in_order' nobody knows whether they are at the ends");
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::project;

    fn bus(a: &str, b: &str, link: &str) -> Vec<String> {
        project(&format!(
            "components: {{ a: {{ type: unknown, has_ports: {{ p: {{ type: rs485, {a} }} }} }}, b: {{ type: unknown, has_ports: {{ p: {{ type: rs485, {b} }} }} }} }}
links: {{ l: {{ bus: lib/rs485, ports: [a.p, b.p], ports_in_order: true{link} }} }}"
        ))
    }

    const ENDS: &str = "terminator: true";

    #[test]
    fn values_that_must_be_equal() {
        assert_eq!(bus("terminator: true, baud: 9600, stop_bits: 1", "terminator: true, baud: 9.6kbit/s, stop_bits: 1.0", ""), [""; 0]);
        assert_eq!(bus("terminator: true, baud: 9600", ENDS, ""), ["warning[not-set] p l: b.p has no baud. The others use 9600"]);
        assert_eq!(
            bus("terminator: true, parity: even", ENDS, ""),
            ["warning[not-set] p l: a.p has parity even, but b.p has no parity. The usual value is none, and they would not understand each other"]
        );
        assert_eq!(bus("terminator: true, address: 5", "terminator: true, address: 5", ""), ["error[must-differ] p l: a.p and b.p both use address 5"]);
        assert_eq!(
            bus("terminator: true, protocols: [ubx, nmea]", "terminator: true, protocol: mavlink", ""),
            ["error[must-match] p l: no common protocol: a.p speaks ubx/nmea, b.p speaks mavlink"]
        );
    }

    #[test]
    fn values_that_the_user_meant() {
        assert_eq!(
            bus("terminator: true, baud: 9600, parity: odd", ENDS, ", intended: { baud: 19200, parity: odd }"),
            [
                "error[must-match] p l: a.p has baud 9600, but this bus is meant to use 19200",
                "warning[not-set] p l: b.p has no baud. This bus is meant to use 19200",
                "warning[not-set] p l: b.p has no parity. This bus is meant to use odd",
            ]
        );
        assert_eq!(bus(ENDS, ENDS, ", intended: { baud: 5V }"), ["error[bad-value] p l: intended.baud: '5V' is a voltage, but a data-rate is needed"]);
    }

    #[test]
    fn terminators() {
        assert_eq!(bus("terminator: false", "terminator: false", ""), ["error[termination] p l: 0 terminators (none). A bus needs two, one at each end"]);
        assert_eq!(bus(ENDS, "terminator: false", ""), ["warning[termination] p l: terminators at a.p. A bus needs two, one at each end (a.p and b.p)"]);
        assert_eq!(bus(ENDS, "unknown: [terminator]", "")[1], "not-checked[termination] p l: nobody says whether b.p has a terminator");
    }

    #[test]
    fn a_speed_of_zero() {
        assert_eq!(
            bus("terminator: true, baud: 0, max_chunk: 1ms", "terminator: true, baud: 0", ""),
            ["error[bad-value] p l: a.p: baud is 0, so no data can ever pass", "error[bad-value] p l: b.p: baud is 0, so no data can ever pass"]
        );
    }

    /// At 9600 bit/s the pause of Modbus is 3.5 characters of 10 bits. Above 19200 bit/s it is 1.75 ms.
    #[test]
    fn a_piece_must_be_shorter_than_half_of_the_pause() {
        let with = |baud: u32, chunk: &str| {
            let port = format!("terminator: true, protocol: modbus-rtu, baud: {baud}");
            bus(&format!("{port}, max_chunk: {chunk}"), &port, "")
        };
        assert!(with(9600, "1ms").is_empty());
        assert_eq!(
            with(9600, "2ms"),
            ["error[max-chunk] p l: a.p: max_chunk 2ms is longer than 1 ms. A receiver could join two messages. Leave it out, and the engine takes a fitting one"]
        );
        assert!(with(115_200, "0.875ms").is_empty());
        assert_eq!(
            with(115_200, "0.9ms"),
            [
                "error[max-chunk] p l: a.p: max_chunk 0.9ms is longer than half of the pause that ends a message (1.75 ms). A receiver could join two messages. Leave it out, and the engine takes a fitting one"
            ]
        );
    }
}
