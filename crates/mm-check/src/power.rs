//! Electricity: signal voltages, roles on a wire, and power supplies.

use crate::links::Joined;
use crate::model::Model;
use crate::place::Thing;
use crate::report::Report;
use crate::wording::{float, general, joined, names, show_or_none};
use mm_types::{Decimal, Value};
use std::collections::{HashMap, HashSet};

/// So many decimal places are kept of a current that follows from a division. The rest is cut off
/// and not rounded up, so that six loads of one sixth of an ampere never need more than one ampere.
const PLACES_OF_A_QUOTIENT: u32 = 18;

/// What a load says about its supply.
struct Load {
    /// The lowest voltage that it accepts.
    from: Decimal,
    /// The highest current that is written for it.
    written: Option<Decimal>,
    /// The power that it needs.
    power: Option<Decimal>,
}

impl Load {
    /// The highest current that it can draw or ask for, in ampere. The lowest voltage gives the highest current.
    fn draw(&self, lowest_of_source: Decimal) -> Decimal {
        // Never divide by zero: a supply can start at 0 V.
        let volts = lowest_of_source.max(self.from).max(Decimal::new(1, 3));
        let from_power = self.power.and_then(|watts| watts.checked_div(volts)).map(|amps| amps.trunc_with_scale(PLACES_OF_A_QUOTIENT));
        self.written.into_iter().chain(from_power).max().unwrap_or(Decimal::ZERO)
    }
}

impl Model<'_> {
    /// Who leads on this wire? Some kinds of link need exactly one controller, source or output.
    pub(crate) fn check_roles(&self, path: &str, ends: &[Joined], report: &mut Report) {
        let open: Vec<&Joined> = ends.iter().filter(|e| e.port.has("roles") && !e.port.has("role")).collect();
        for end in &open {
            let message = format!("{} can be {}. The project must choose with 'role'", end.name, end.port.strings("roles").join(" or "));
            self.error(report, "port-role", Thing::Link(path), message);
        }
        let Some(first) = ends.first().filter(|_| open.is_empty()) else {
            return;
        };
        let family = self.type_of(first.port).text("medium");
        let single = match family {
            "i2c" | "spi" => "controller",
            "power" => "source",
            "signal" => "output",
            _ => return,
        };
        let count = |role: &str| ends.iter().filter(|e| e.port.str("role") == Some(role)).count();
        let (leads, both) = (count(single), count("both"));
        if leads > 1 || leads + both < 1 && !self.cut_links.contains(path) {
            let roles = names(ends.iter().map(|e| format!("{} is {}", e.name, show_or_none(e.port.get("role")))));
            self.error(report, "port-role", Thing::Link(path), format!("needs exactly one {single}, found {leads}: {roles}"));
        }
        if family == "power" {
            self.check_supply(path, ends, report);
        }
    }

    /// Every source against all loads on the same wire: the voltage of each, and the current of all together.
    pub(crate) fn check_supply(&self, path: &str, ends: &[Joined], report: &mut Report) {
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
        let mut seen = HashSet::new();
        let mut loads = Vec::new();
        for sink in ends.iter().filter(|e| is_sink(e)) {
            if let Some((from, to)) = self.range(sink.port.get("voltage"), "voltage") {
                loads.push((self.load(sink.port, from), to, sink, seen.insert(sink.name)));
            }
        }
        // No source needs to look at each load if its voltage fits all of them.
        let (from_all, to_all) = (loads.iter().map(|l| l.0.from).max(), loads.iter().map(|l| l.1).min());
        // The current of all loads together, by the lowest voltage of a source.
        let mut totals: HashMap<Decimal, Decimal> = HashMap::new();
        seen.clear();
        for source in ends.iter().filter(|e| e.port.str("role") == Some("source")) {
            // The same port again says nothing new.
            let Some((low, high)) = self.range(source.port.get("voltage"), "voltage").filter(|_| seen.insert(source.name)) else { continue };
            let work = &self.checker.work;
            if report.is_full() {
                return;
            }
            if from_all.is_some_and(|from| low < from) || to_all.is_some_and(|to| high > to) {
                if !work.spend(loads.len()) {
                    return;
                }
                for (load, to, sink, is_first) in &loads {
                    if *is_first && (low < load.from || high > *to) {
                        let volts = |of: &Joined| joined(of.port.list("voltage"), "..");
                        self.error(report, "power-voltage", Thing::Link(path), format!("{} gives {}, {} accepts {}", source.name, volts(source), sink.name, volts(sink)));
                    }
                }
            }
            let current = source.port.get("current");
            let Some(most) = self.number(current, "current") else { continue };
            // A sum is a division for each load.
            if !totals.contains_key(&low) && !work.spend(loads.len().saturating_mul(10)) {
                return;
            }
            let total = *totals.entry(low).or_insert_with(|| loads.iter().fold(Decimal::ZERO, |sum, (load, ..)| sum.saturating_add(load.draw(low))));
            if total > most {
                let message = format!("the loads can draw or ask for {}A, {} gives {}", general(float(total)), source.name, show_or_none(current));
                self.error(report, "power-current", Thing::Link(path), message);
            }
        }
    }

    fn load(&self, port: &Value, from: Decimal) -> Load {
        let written = ["current", "supply_needed"].into_iter().filter_map(|key| self.number(port.get(key), "current")).max();
        Load { from, written, power: self.number(port.get("power_draw"), "power") }
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::project;

    fn supply(current: &str, loads: &[&str]) -> Vec<String> {
        let mut parts = format!("s: {{ type: unknown, has_ports: {{ p: {{ type: power-dc, role: source, voltage: [6V, 6V], current: {current} }} }} }}");
        let mut ports = "s.p".to_string();
        for (n, load) in loads.iter().enumerate() {
            parts += &format!(", l{n}: {{ type: unknown, has_ports: {{ p: {{ type: power-dc, role: sink, {load} }} }} }}");
            ports += &format!(", l{n}.p");
        }
        project(&format!("components: {{ {parts} }}\nlinks: {{ w: {{ bus: lib/power, ports: [{ports}] }} }}"))
    }

    #[test]
    fn currents_are_added_exactly() {
        let loads = ["voltage: [5V, 7V], current: 0.1A", "voltage: [5V, 7V], current: 200mA"];
        assert!(supply("0.3A", &loads).is_empty());
        assert_eq!(supply("0.29A", &loads), ["error[power-current] p w: the loads can draw or ask for 0.3A, s.p gives 0.29A"]);
        // One sixth of an ampere, six times.
        assert!(supply("1A", &["voltage: [5V, 7V], power_draw: 1W"; 6]).is_empty());
    }

    #[test]
    fn voltages_must_fit() {
        assert_eq!(supply("1A", &["voltage: [7V, 9V], current: 1A"]), ["error[power-voltage] p w: s.p gives 6V..6V, l0.p accepts 7V..9V"]);
    }

    fn wire(a: &str, b: &str) -> Vec<String> {
        project(&format!(
            "components: {{ a: {{ type: unknown, has_ports: {{ p: {{ type: gpio, {a} }} }} }}, b: {{ type: unknown, has_ports: {{ p: {{ type: gpio, {b} }} }} }} }}
links: {{ w: {{ cable: lib/wire, ports: [a.p, b.p] }} }}"
        ))
    }

    #[test]
    fn signal_voltages() {
        assert!(wire("role: output, level: 5V", "role: input, pull: up, level: 5000mV").is_empty());
        assert_eq!(
            wire("role: output, level: 5V", "role: input, pull: up, level: 3.3V, accepts_level: [0V, 3.6V]"),
            ["error[signal-level] p w: a.p uses 5V, but b.p accepts 0V to 3.6V"]
        );
        assert_eq!(
            wire("role: output, level: 5V", "role: input, pull: up, level: 2.8V"),
            ["not-checked[signal-level] p w: a.p uses 5V, b.p uses 2.8V. There is no rule for these two voltages"]
        );
        assert_eq!(wire("role: output, level: 5V", "role: output, level: 5V"), ["error[port-role] p w: needs exactly one output, found 2: a.p is output, b.p is output"]);
    }
}
