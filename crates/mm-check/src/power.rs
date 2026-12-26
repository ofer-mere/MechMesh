//! Electricity: signal voltages, roles on a wire, and power supplies.

use crate::links::Joined;
use crate::model::Model;
use crate::place::Thing;
use crate::report::{Level, Report};
use crate::wording::{float, general, joined, names, show_or_none};
use mm_types::{Decimal, Value};

/// So many decimal places are kept of a current that follows from a division. The rest is cut off
/// and not rounded up, so that six loads of one sixth of an ampere never need more than one ampere.
const PLACES_OF_A_QUOTIENT: u32 = 18;

impl Model<'_> {
    /// Two ports on one wire: do the signal voltages fit?
    pub(crate) fn check_levels(&self, path: &str, a: &Joined, b: &Joined, report: &mut Report) {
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
        if leads > 1 || leads + both < 1 {
            let roles = names(ends.iter().map(|e| format!("{} is {}", e.name, show_or_none(e.port.get("role")))));
            self.error(report, "port-role", Thing::Link(path), format!("needs exactly one {single}, found {leads}: {roles}"));
        }
        if family == "power" {
            self.check_supply(path, ends, report);
        }
    }

    /// Every source against all loads on the same wire: the voltage of each, and the current of all together.
    fn check_supply(&self, path: &str, ends: &[Joined], report: &mut Report) {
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
        let known: Vec<&Joined> = ends.iter().filter(|e| !blank.contains(&e.name)).collect();
        for source in known.iter().filter(|e| e.port.str("role") == Some("source")) {
            let Some((low, high)) = self.range(source.port.get("voltage"), "voltage") else { continue };
            let mut total = Decimal::ZERO;
            for sink in known.iter().filter(|e| is_sink(e)) {
                let Some((from, to)) = self.range(sink.port.get("voltage"), "voltage") else { continue };
                total = total.saturating_add(self.draw(sink.port, low.max(from)));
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
    fn draw(&self, load: &Value, lowest_voltage: Decimal) -> Decimal {
        let written = ["current", "supply_needed"].into_iter().filter_map(|key| self.number(load.get(key), "current"));
        // Never divide by zero: a supply can start at 0 V.
        let volts = lowest_voltage.max(Decimal::new(1, 3));
        let from_power = self.number(load.get("power_draw"), "power").and_then(|watts| watts.checked_div(volts)).map(|amps| amps.trunc_with_scale(PLACES_OF_A_QUOTIENT));
        written.chain(from_power).max().unwrap_or(Decimal::ZERO)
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
        assert!(wire("role: output, level: 5V", "role: input, level: 5000mV").is_empty());
        assert_eq!(wire("role: output, level: 5V", "role: input, level: 3.3V, accepts_level: [0V, 3.6V]"), ["error[signal-level] p w: a.p uses 5V, but b.p accepts 0V to 3.6V"]);
        assert_eq!(
            wire("role: output, level: 5V", "role: input, level: 2.8V"),
            ["not-checked[signal-level] p w: a.p uses 5V, b.p uses 2.8V. There is no rule for these two voltages"]
        );
        assert_eq!(wire("role: output, level: 5V", "role: output, level: 5V"), ["error[port-role] p w: needs exactly one output, found 2: a.p is output, b.p is output"]);
    }
}
