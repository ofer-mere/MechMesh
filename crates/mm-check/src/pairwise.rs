//! The comparison of all pairs of ports, one by one: the yardstick for the grouped code in `pairs.rs`,
//! `links.rs`, `air.rs` and `power.rs`.
//!
//! These are the functions as they were before the ports were grouped. They are only here for the test at the
//! end, and they are never made faster. One of them changed since then: `all_supply` got the decision that a voltage
//! is compared also when only a current is unknown, at the same time as `check_supply`. So the agreement of the
//! two proves nothing for that; the case `d03-current-unknown` does.

use crate::air::Talk;
use crate::links::{Joined, protocols_of};
use crate::model::{Link, Model};
use crate::place::Thing;
use crate::report::{Level, Report};
use crate::wording::{float, general, joined, names, show_or_none};
use indexmap::IndexMap;
use mm_types::{Decimal, Value};
use std::collections::BTreeSet;

impl Model<'_> {
    /// Each pair of ports: do their types fit, and their signal voltages?
    fn all_types(&self, path: &str, link: &Link, ends: &[Joined], report: &mut Report) {
        let table = self.checker.vocab.list("compatible");
        for (i, a) in ends.iter().enumerate() {
            for b in &ends[i + 1..] {
                let (type_a, type_b) = (a.port.text("type"), b.port.text("type"));
                if link.shape == "service" && a.side == b.side && type_a == type_b {
                    continue;
                }
                let is_pair = |x: &&Value| matches!((x.text("a"), x.text("b")), (p, q) if (p, q) == (type_a, type_b) || (q, p) == (type_a, type_b));
                let entry = table.iter().rev().find(is_pair);
                let is_set = |key: &str| a.port.has(key) || b.port.has(key);
                let level = if type_a == type_b {
                    // "self: false": two hosts on one USB cable do not work.
                    (self.type_of(a.port).get("self").and_then(Value::as_bool) == Some(false)).then_some(Level::Error)
                } else {
                    match entry {
                        None => Some(Level::Error),
                        Some(x) if x.str("error_if_set").is_some_and(is_set) => Some(Level::Error),
                        // "ok" is no level, so this is nothing for a pair that fits.
                        Some(x) => Level::from_name(x.text("result")),
                    }
                };
                match level {
                    None => self.all_levels(path, a, b, report),
                    Some(level) => {
                        let why = entry.and_then(|x| x.str("note")).unwrap_or("They do not fit together.");
                        self.add_finding(report, level, "port-types-differ", Thing::Link(path), format!("{} is {type_a}, {} is {type_b}. {why}", a.name, b.name));
                    }
                }
            }
        }
    }

    /// Two ports on one wire: do the signal voltages fit?
    fn all_levels(&self, path: &str, a: &Joined, b: &Joined, report: &mut Report) {
        const RULE: &str = "signal-level";
        if ![a, b].iter().all(|e| self.has_setting(e.port, "level")) {
            return;
        }
        let volts = |value: Option<&Value>| self.number(value, "voltage");
        // A voltage that cannot be read was reported at its port.
        let (volts_a, volts_b) = (volts(a.port.get("level")), volts(b.port.get("level")));
        // An input puts no voltage on the wire. Its level says only for which signals it is made.
        let is_input = |e: &Joined| e.port.str("role") == Some("input");
        if is_input(a) && is_input(b) {
            return;
        }
        for (end, other, gets) in [(a, b, volts_b), (b, a, volts_a)] {
            if is_input(other) {
                continue;
            }
            // The maker says what this input stands. That counts whatever the port itself uses, also if nobody knows that.
            let (Some(accepts), Some(gets)) = (end.port.get("accepts_level"), gets) else { continue };
            if self.range(Some(accepts), "voltage").is_some_and(|(low, high)| gets < low || gets > high) {
                let range = joined(accepts.as_list().unwrap_or(&[]), " to ");
                self.error(report, RULE, Thing::Link(path), format!("{} uses {}V, but {} accepts {range}", other.name, general(float(gets)), end.name));
            }
        }
        let silent: Vec<&str> = [a, b].iter().filter(|e| !e.port.has("level")).map(|e| e.name).collect();
        if !silent.is_empty() {
            self.note(report, RULE, Thing::Link(path), format!("nobody knows the signal voltage of {}", silent.join(" and ")));
            return;
        }
        let (Some(volts_a), Some(volts_b)) = (volts_a, volts_b) else { return };
        // The rules for pairs of voltages ask whether the input with the lower voltage stands the higher one.
        // If the maker says what that input stands, the check above has answered it.
        let (lower, higher) = if volts_a < volts_b { (a, b) } else { (b, a) };
        if volts_a == volts_b || lower.port.has("accepts_level") || is_input(higher) {
            return;
        }
        let is_for = |rule: &&Value| match (volts(rule.get("a")), volts(rule.get("b"))) {
            (Some(p), Some(q)) => (p, q) == (volts_a, volts_b) || (q, p) == (volts_a, volts_b),
            _ => false,
        };
        let text = format!("{} uses {}, {} uses {}.", a.name, show_or_none(a.port.get("level")), b.name, show_or_none(b.port.get("level")));
        match self.checker.vocab.list("level_rules").iter().find(is_for) {
            None => self.note(report, RULE, Thing::Link(path), format!("{text} There is no rule for these two voltages")),
            Some(rule) => {
                // "ok" is no level.
                if let Some(level) = Level::from_name(rule.text("result")) {
                    self.add_finding(report, level, RULE, Thing::Link(path), format!("{text} {}", rule.text("note")));
                }
            }
        }
    }

    /// The clock of a controller against what the other parts can follow.
    fn all_clocks(&self, path: &str, ends: &[Joined], report: &mut Report) {
        for controller in ends {
            let Some(clock) = self.number(controller.port.get("clock"), "frequency") else { continue };
            for target in ends.iter().filter(|t| t.name != controller.name) {
                if self.number(target.port.get("max_clock"), "frequency").is_some_and(|most| clock > most) {
                    let shown = |port: &Value, key: &str| port.get(key).map_or_else(String::new, Value::show);
                    let message = format!("{} uses {}, but {} can only follow {}", controller.name, shown(controller.port, "clock"), target.name, shown(target.port, "max_clock"));
                    self.error(report, "clock-too-fast", Thing::Link(path), message);
                }
            }
        }
    }

    /// Is there a protocol that everybody on the link can speak? On the air each radio only needs a partner.
    fn all_common_protocol(&self, path: &str, link: &Link, ends: &[Joined], report: &mut Report) {
        let speak: Vec<(&str, Vec<&str>)> = ends.iter().filter_map(|e| Some((e.name, protocols_of(e.port)?))).collect();
        let Some((_, first)) = speak.first().filter(|_| speak.len() > 1 && link.shape != "air") else {
            return;
        };
        if !first.iter().any(|p| speak.iter().all(|(_, s)| s.contains(p))) {
            let message = format!("no common protocol: {}", names(speak.iter().map(|(name, s)| format!("{name} speaks {}", s.join("/")))));
            self.error(report, "must-match", Thing::Link(path), message);
        }
    }

    fn all_differ(&self, path: &str, key: &str, have: &[(&str, &Value)], report: &mut Report) {
        for (n, (name, value)) in have.iter().enumerate() {
            if let Some((first, _)) = have[..n].iter().find(|(_, v)| v == value) {
                self.error(report, "must-differ", Thing::Link(path), format!("{first} and {name} both use {key} {}", value.show()));
            }
        }
    }

    /// Every source against all loads on the same wire: the voltage of each, and the current of all together.
    fn all_supply(&self, path: &str, ends: &[Joined], report: &mut Report) {
        let is_sink = |e: &Joined| e.port.str("role") == Some("sink");
        let is_blank = |e: &&Joined| {
            let has = |key: &str| e.port.has(key);
            !has("voltage") || !(has("current") || has("power_draw") || has("supply_needed")) || !has("current") && !is_sink(e)
        };
        let blank: Vec<&str> = ends.iter().filter(is_blank).map(|e| e.name).collect();
        if !blank.is_empty() {
            let message = format!("voltage or current of {} is unknown, so this wiring was only partly checked", blank.join(", "));
            self.note(report, "power", Thing::Link(path), message);
        }
        // A voltage is compared as soon as both are known. A load with an unknown current adds nothing to the sum.
        let known: Vec<&Joined> = ends.iter().collect();
        for source in known.iter().filter(|e| e.port.str("role") == Some("source")) {
            let Some((low, high)) = self.range(source.port.get("voltage"), "voltage") else { continue };
            let mut total = Decimal::ZERO;
            for sink in known.iter().filter(|e| is_sink(e)) {
                let Some((from, to)) = self.range(sink.port.get("voltage"), "voltage") else { continue };
                total = total.saturating_add(self.one_draw(sink.port, low.max(from)));
                if low < from || high > to {
                    let volts = |of: &Joined| joined(of.port.list("voltage"), "..");
                    self.error(report, "power-voltage", Thing::Link(path), format!("{} gives {}, {} accepts {}", source.name, volts(source), sink.name, volts(sink)));
                }
            }
            let current = source.port.get("current");
            if self.number(current, "current").is_some_and(|most| total > most) {
                let message = format!("the loads can draw or ask for {}A, {} gives {}", general(float(total)), source.name, show_or_none(current));
                self.error(report, "power-current", Thing::Link(path), message);
            }
        }
    }

    /// The highest current that a load can draw or ask for, in ampere. The lowest voltage gives the highest current.
    fn one_draw(&self, load: &Value, lowest_voltage: Decimal) -> Decimal {
        let written = ["current", "supply_needed"].into_iter().filter_map(|key| self.number(load.get(key), "current"));
        // Never divide by zero: a supply can start at 0 V.
        let volts = lowest_voltage.max(Decimal::new(1, 3));
        let from_power = self.number(load.get("power_draw"), "power").and_then(|watts| watts.checked_div(volts)).map(|amps| amps.trunc_with_scale(18));
        written.chain(from_power).max().unwrap_or(Decimal::ZERO)
    }

    /// Several groups of radios may share the air. So a radio that talks needs one partner that
    /// matches it, and not all of them. A part that speaks no protocol (a jammer) is nobody's partner.
    fn all_air(&self, path: &str, link: &Link, ends: &[Joined], report: &mut Report) {
        let mut talk: IndexMap<&str, Talk> = IndexMap::new();
        for end in ends {
            let port = end.port;
            if let Some(one) = self.talk(end) {
                talk.insert(end.name, one);
            }
            if link.settings.contains_key("path_loss_exponent") && !port.has("protocol") && port.has("protocols") && !port.has("sensitivity") {
                self.note(report, "radio-range", Thing::Link(path), format!("{} has no sensitivity, so nobody knows how far it hears. It will hear everything", end.name));
            }
        }
        for (name, mine) in &talk {
            let others: Vec<(Vec<String>, &str)> = talk.iter().filter(|(n, _)| *n != name).map(|(n, other)| (mine.differences(other), *n)).collect();
            if others.iter().any(|(differences, _)| differences.is_empty()) {
                continue;
            }
            if let Some((differences, nearest)) = others.iter().min_by_key(|(d, _)| d.len()) {
                let message = format!("{name} has no partner here. The nearest is {nearest}, and they differ: {}", differences.join(", "));
                self.error(report, "must-match", Thing::Link(path), message);
            }
        }
        let tuned: Vec<&Joined> = ends.iter().filter(|e| e.port.has("frequency")).collect();
        let frequencies: BTreeSet<_> = tuned.iter().filter_map(|e| self.number(e.port.get("frequency"), "frequency")).collect();
        let wide: Vec<&str> = tuned.iter().filter(|e| !e.port.has("bandwidth")).map(|e| e.name).collect();
        if frequencies.len() > 1 && !wide.is_empty() {
            let message = format!("parts on this link use different frequencies, but {} has no bandwidth, so nobody knows whether they disturb each other", wide.join(", "));
            self.note(report, "channel-overlap", Thing::Link(path), message);
        }
    }
}

mod tests {
    use super::*;
    use crate::model::{Libraries, Part};
    use crate::place::At;
    use crate::testing::{checker, data, lines};
    use mm_types::Map;
    use std::collections::BTreeMap;
    use std::sync::Arc;

    /// The seed of the random links.
    const SEED: u64 = 20_261_227;
    const LINKS: usize = 10_000;
    const MOST_PORTS: usize = 50;

    /// Random numbers that are the same in each run (SplitMix64).
    struct Dice(u64);

    impl Dice {
        fn below(&mut self, end: usize) -> usize {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut x = self.0;
            x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((x ^ (x >> 31)) % end as u64) as usize
        }

        fn one_in(&mut self, n: usize) -> bool {
            self.below(n) == 0
        }

        fn pick<'t, T>(&mut self, of: &'t [T]) -> &'t T {
            &of[self.below(of.len())]
        }
    }

    /// Kinds of links: which port types, and which settings with which values. Some values are equal but written
    /// in another way, and some cannot be read.
    const FAMILIES: &str = "
signal:
  types: [gpio, gpio, pwm, dry-contact, uart, i2c, spi, analog]
  settings:
    level: [3.3V, 3300mV, 5V, 5.0V, 1.8V, 24V, 2.8V, 7A]
    accepts_level: [[0V, 3.6V], [0V, 5500mV], [1V, 2V], [0A, 3V], [0V, 30V]]
    role: [input, input, output, both]
    clock: [100kHz, 100000Hz, 400kHz, 1MHz, 5V]
    max_clock: [100kHz, 400kHz, 0.4MHz, 1MHz]
    address: [1, 1.0, 0x1, 2, '1', 3]
one-voltage:
  types: [gpio]
  settings: { level: [3.3V, 5V], accepts_level: [[0V, 5.5V], [0V, 3.6V]], role: [input, output] }
clocks:
  types: [i2c]
  settings: { clock: [100kHz, 400kHz, 1MHz], max_clock: [100kHz, 400kHz, 0.4MHz, 1MHz], address: [1, 2, 3, 4, 5, 6, 7, 8] }
can:
  types: [can, can-fd]
  settings: { data_bitrate: [2Mbit/s, 5Mbit/s], bitrate: [500kbit/s, 1Mbit/s], protocols: [[a, b], [b, c], [c, a], [b]], protocol: [b, a] }
usb:
  types: [usb-host, usb-otg, usb-serial, usb-device]
  settings: { device: [one, two] }
ethernet:
  types: [10base-t, 100base-tx, 10gbase-t, ethernet, internet]
  settings: { address: [10.0.0.1/24, 10.0.0.2/24, 10.0.0.3/24], protocols: [[a, b], [b, c]] }
radio:
  types: [rf-antenna]
  settings:
    frequency: [433MHz, 0.433GHz, 434MHz, 868MHz, 5V]
    bandwidth: [1MHz, 2MHz]
    sensitivity: [-100dBm]
    protocols: [[a, b], [b, a], [b, c], [c], []]
    protocol: [a, c]
    baud: [9600, 9.6kbit/s, 19200]
power:
  types: [power-dc]
  settings:
    role: [source, source, sink, sink, sink]
    voltage: [[5V, 5V], [4.5V, 5.5V], [0V, 5V], [10V, 14V], [5V, 12V], [5A, 12V]]
    current: [1A, 500mA, 0.1A, 3A, 7V]
    power_draw: [1W, 7W, 0.3W]
    supply_needed: [2A, 100mA]
all:
  types: [gpio, uart, rs485, can, can-fd, usb-host, usb-serial, 100base-tx, rf-antenna, power-dc, internet, service-feed]
  settings: { level: [3.3V, 5V], data_bitrate: [2Mbit/s], address: [1, 2] }
";

    fn list<'v>(value: &'v Value, key: &str) -> &'v [Value] {
        let list = value.list(key);
        assert!(!list.is_empty(), "nothing in {key}");
        list
    }

    /// One random link in a system of its own.
    fn add_random_link(dice: &mut Dice, families: &Map, def: &Arc<Value>, model: &mut Model) {
        let (_, family) = families.get_index(dice.below(families.len())).unwrap();
        let most = if dice.one_in(8) { MOST_PORTS } else { 9 };
        let ports = 1 + dice.below(most);
        // With few different values many ports are equal. With many, few are.
        let variety = 1 + dice.below(8);
        let rarity = 1 + dice.below(3);
        for n in 0..ports {
            let mut port = Map::new();
            let types = list(family, "types");
            port.insert("type".to_string(), types[dice.below(types.len().min(variety))].clone());
            for (key, values) in family.map("settings") {
                if dice.one_in(rarity) {
                    let values = values.as_list().unwrap();
                    port.insert(key.clone(), values[dice.below(values.len().min(variety))].clone());
                }
            }
            let mut settings = Map::new();
            for key in ["channel", "group"] {
                if dice.one_in(2) {
                    settings.insert(key.to_string(), dice.pick(&[Value::Int(1), Value::Dec(Decimal::ONE), Value::Int(2)]).clone());
                }
            }
            let ports = [("p".to_string(), Value::Map(port))].into_iter().collect();
            let part =
                Part { def: Arc::clone(def), settings, ports, way: None, run: Value::new_map(), body: None, joint: None, frame: None, stand_in: Value::new_map(), library: None };
            model.parts.insert(format!("a{n}"), part);
        }
        let shape = *dice.pick(&["cable", "bus", "air", "service"]);
        let repeats = dice.one_in(4);
        let mut ends = Vec::new();
        for n in 0..ports {
            let part = if repeats { dice.below(ports) } else { n };
            let side = (shape == "service").then(|| dice.pick(&["left", "right", "up"]).to_string());
            ends.push(crate::model::End { part: format!("a{part}"), port: "p".to_string(), side });
        }
        let link = Link {
            def: Arc::clone(def),
            shape,
            ends,
            conditions: Map::new(),
            settings: [("path_loss_exponent".to_string(), Value::Int(2))].into_iter().collect(),
            way: None,
            from: Map::new(),
            senders: Vec::new(),
            intended: Map::new(),
            in_order: false,
            library: None,
        };
        model.links.insert("l".to_string(), link);
    }

    /// The findings of the grouped code and of the yardstick are the same, and in the same order.
    #[test]
    fn groups_say_the_same_as_all_pairs() {
        let checker = checker();
        let families = data(FAMILIES);
        let families = families.as_map().unwrap();
        let def = Arc::new(data("settings: { channel: { must_match_on: [any-rf] }, group: { must_match_on: [any-rf], must_differ_on: [any-can] } }"));
        let mut dice = Dice(SEED);
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        let mut largest = 0;
        for n in 0..LINKS {
            let mut model = Model::new(&checker, At::file("p"), Libraries::new(), checker.protocols.clone());
            add_random_link(&mut dice, families, &def, &mut model);
            let link = &model.links["l"];
            let shown: Vec<String> = link.ends.iter().map(|e| format!("{}.{}", e.part, e.port)).collect();
            let ends = link.ends.iter().zip(&shown).map(|(e, name)| {
                let part = &model.parts[&e.part];
                Joined { part_name: &e.part, part, port: &part.ports[&e.port], side: e.side.as_deref(), name }
            });
            let ends: Vec<Joined> = ends.collect();
            let have: Vec<(&str, &Value)> = ends.iter().filter_map(|e| Some((e.name, e.port.get("address")?))).collect();
            largest = largest.max(ends.len());
            let mut compare = |what: &str, old: &dyn Fn(&mut Report), new: &dyn Fn(&mut Report)| {
                let (mut by_pairs, mut by_groups) = (Report::new(), Report::new());
                old(&mut by_pairs);
                new(&mut by_groups);
                assert_eq!(lines(&by_groups), lines(&by_pairs), "{what} of link {n}: {:?}", ends.iter().map(|e| (e.name, e.side, e.port.show())).collect::<Vec<_>>());
                for item in by_pairs.items() {
                    *seen.entry(format!("{what}: {}[{}]", item.level, item.rule)).or_default() += 1;
                }
            };
            compare("types", &|r| model.all_types("l", link, &ends, r), &|r| model.check_pairs("l", &ends, r));
            compare("clocks", &|r| model.all_clocks("l", &ends, r), &|r| model.check_clocks("l", &ends, r));
            compare("protocol", &|r| model.all_common_protocol("l", link, &ends, r), &|r| model.check_common_protocol("l", link, &ends, r));
            compare("differ", &|r| model.all_differ("l", "address", &have, r), &|r| model.differ("l", "address", &have, r));
            compare("supply", &|r| model.all_supply("l", &ends, r), &|r| model.check_supply("l", &ends, r));
            compare("air", &|r| model.all_air("l", link, &ends, r), &|r| model.check_air("l", link, &ends, r));
        }
        println!("{seen:#?}, the largest link has {largest} ports");
        assert_eq!(largest, MOST_PORTS);
        for wanted in [
            "types: error[port-types-differ]",
            "types: warning[port-types-differ]",
            "types: error[signal-level]",
            "types: warning[signal-level]",
            "types: not-checked[signal-level]",
            "clocks: error[clock-too-fast]",
            "protocol: error[must-match]",
            "differ: error[must-differ]",
            "supply: error[power-voltage]",
            "supply: error[power-current]",
            "air: error[must-match]",
        ] {
            assert!(seen.get(wanted).is_some_and(|times| *times >= 100), "{wanted} came too seldom");
        }
    }
}
