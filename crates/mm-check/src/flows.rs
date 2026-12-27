//! Flows: can the data get to where it must go, and can the links carry that much?

use crate::model::{End, Link, Model};
use crate::place::Thing;
use crate::report::Report;
use crate::wording::{float, general};
use crate::work::Work;
use indexmap::IndexMap;
use mm_types::{Decimal, Value};
use std::collections::{HashMap, HashSet};

/// The data of one flow on a link: where it starts, and how much it is in bit/s.
type Load<'m> = (&'m str, Decimal);

fn sum(rates: impl Iterator<Item = Decimal>) -> Decimal {
    rates.fold(Decimal::ZERO, |sum, rate| sum.saturating_add(rate))
}

/// The links at each part, with their names. Links that are not simulated carry no data.
struct Roads<'m> {
    at: HashMap<&'m str, Vec<(&'m str, &'m Link)>>,
    work: &'m Work,
    /// The links that could not be read to their end, and for each part the ones that name it.
    open: &'m [Vec<String>],
    open_at: HashMap<&'m str, Vec<usize>>,
}

impl<'m> Roads<'m> {
    fn new(model: &'m Model) -> Roads<'m> {
        let mut on: HashMap<&str, Vec<(&str, &Link)>> = HashMap::new();
        for (path, link) in &model.links {
            if link.def.get("simulated").is_none_or(Value::truthy) {
                for end in &link.ends {
                    on.entry(&end.part).or_default().push((path, link));
                }
            }
        }
        let mut open_at: HashMap<&str, Vec<usize>> = HashMap::new();
        for (n, named) in model.open_links.iter().enumerate() {
            for part in named {
                open_at.entry(part).or_default().push(n);
            }
        }
        Roads { at: on, work: &model.checker.work, open: &model.open_links, open_at }
    }

    /// Every part that data can get to from `start`, if all parts on the way pass it on. `without` is a link that is left out.
    /// If the work is too much, some are missing.
    fn reach(&self, start: &'m str, without: Option<&'m str>) -> HashSet<&'m str> {
        let mut seen: HashSet<&str> = [start].into_iter().collect();
        // Each link is walked once. On a bus with many parts it would else be walked once for each of them.
        let mut walked: HashSet<&str> = without.into_iter().collect();
        let mut todo = vec![start];
        while let Some(part) = todo.pop() {
            for (path, link) in self.at.get(part).into_iter().flatten() {
                if walked.insert(path) {
                    if !self.work.spend(20 + 5 * link.ends.len()) {
                        return seen;
                    }
                    todo.extend(link.ends.iter().map(|end| end.part.as_str()).filter(|part| seen.insert(part)));
                }
            }
        }
        seen
    }

    /// Could data get from `start` to `end` if everything that could not be read passed it on?
    fn may_reach(&self, start: &'m str, end: &str) -> bool {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut walked: HashSet<usize> = HashSet::new();
        let mut starts = vec![start];
        while let Some(start) = starts.pop() {
            if seen.contains(start) {
                continue;
            }
            for part in self.reach(start, None) {
                seen.insert(part);
                for n in self.open_at.get(part).into_iter().flatten().copied().filter(|n| walked.insert(*n)) {
                    self.work.spend(20 + 5 * self.open[n].len());
                    starts.extend(self.open[n].iter().map(String::as_str));
                }
            }
            if seen.contains(end) || self.work.is_over() {
                return true;
            }
        }
        false
    }
}

impl Model<'_> {
    /// What a link can carry in bit/s of user data. Nothing if nobody says it.
    /// The frames around the data are not counted, so the truth is lower.
    fn capacity(&self, link: &Link) -> Option<Decimal> {
        let limits = std::iter::once(link.conditions.get("rate_limit")).chain(link.from.values().map(|direction| direction.get("rate_limit")));
        let mut rates: Vec<Option<Decimal>> = limits.map(|limit| self.number(limit, "data-rate")).collect();
        for end in &link.ends {
            let port = &self.parts[&end.part].ports[&end.port];
            rates.push(self.serial_rate(port));
            rates.extend(["bitrate", "speed"].map(|key| self.number(port.get(key), "data-rate")));
            // "unknown" is no number, so a type with an unknown rate adds nothing.
            rates.push(self.number(self.type_of(port).get("rate"), "data-rate"));
        }
        rates.into_iter().flatten().min()
    }

    /// The user data of a serial port: its speed without the start, parity and stop bits around each character.
    fn serial_rate(&self, port: &Value) -> Option<Decimal> {
        let baud = self.number(port.get("baud"), "data-rate")?;
        let usual = |key: &str| port.get(key).or_else(|| self.checker.vocab.map("port_settings").get(key)?.get("if_missing"));
        let data_bits = usual("data_bits")?.as_decimal()?;
        let parity = if usual("parity")?.as_str() == Some("none") { Decimal::ZERO } else { Decimal::ONE };
        let frame = [data_bits, parity, usual("stop_bits")?.as_decimal()?].into_iter().fold(Decimal::ONE, Decimal::saturating_add);
        baud.checked_mul(data_bits)?.checked_div(frame)
    }

    /// Does all data that the user expects find a way, and does it fit through each link?
    pub(crate) fn check_flows(&self, report: &mut Report) {
        let mut over: IndexMap<&str, Vec<Load>> = IndexMap::new();
        let roads = Roads::new(self);
        let work = &self.checker.work;
        for (name, flow) in &self.flows {
            work.begin(|| format!("the flow {name}"));
            if !work.look(1) {
                return;
            }
            self.check_flow(name, flow, &roads, &mut over, report);
            if work.is_over() {
                return;
            }
        }
        for (path, link) in &self.links {
            work.begin(|| format!("the link {path}"));
            if work.is_over() {
                return;
            }
            self.check_load(path, link, &roads, over.get(path.as_str()).map_or(&[], Vec::as_slice), report);
        }
    }

    /// One flow: do its ends exist, and is there a way between them? Its data is added to `over` for the links that it uses.
    fn check_flow<'m>(&'m self, name: &str, flow: &'m Value, roads: &Roads<'m>, over: &mut IndexMap<&'m str, Vec<Load<'m>>>, report: &mut Report) {
        let place = format!("flows.{name}");
        if let Some(protocol) = flow.str("protocol") {
            self.protocols.check(protocol, &self.at.thing(Thing::Place(&place, None)), report);
        }
        let (from, to) = (flow.text("from"), flow.text("to"));
        for (key, part) in [("from", from), ("to", to)] {
            if !self.parts.contains_key(part) && !self.is_lost_part(part) {
                self.error(report, "bad-path", Thing::Place(&place, None), format!("{key}: there is no component '{part}'"));
            }
        }
        if !self.parts.contains_key(from) || !self.parts.contains_key(to) {
            return;
        }
        let can_reach = roads.reach(from, None).contains(to);
        if self.checker.work.is_over() {
            return;
        }
        if !can_reach {
            // The way can lead through something that could not be read.
            if !roads.may_reach(from, to) {
                self.error(report, "no-route", Thing::Place(&place, None), format!("no links lead from {from} to {to}"));
            }
            return;
        }
        let rate = match flow.get("rate").map(|rate| self.checker.data_rate(rate)).transpose() {
            Ok(rate) => rate,
            Err(e) => {
                self.error(report, "bad-value", Thing::Place(&place, None), format!("rate: {e}"));
                return;
            }
        };
        for path in flow.strings("over") {
            if self.is_lost_link(path) {
                continue;
            }
            if !self.links.contains_key(path) {
                self.error(report, "bad-path", Thing::Place(&place, None), format!("over: there is no link '{path}'"));
            } else if let Some(rate) = rate {
                over.entry(path).or_default().push((from, rate));
            }
        }
        if rate.is_none() || !flow.has("over") {
            self.note(report, "bandwidth", Thing::Place(&place, None), "needs both 'rate' and 'over' before the amount of data can be compared");
        }
    }

    /// The data on one link against what it can carry.
    fn check_load<'m>(&'m self, path: &'m str, link: &'m Link, roads: &Roads<'m>, flows: &[Load], report: &mut Report) {
        let rate_of = |end: &End| self.number(self.parts[&end.part].ports[&end.port].get("sends"), "data-rate");
        let sends: Vec<(&End, Decimal)> = link.ends.iter().filter_map(|end| Some((end, rate_of(end)?))).collect();
        if sends.is_empty() && flows.is_empty() {
            return;
        }
        let mut load: Vec<(String, Decimal)> = Vec::new();
        if let ("cable", [a, b]) = (link.shape, &link.ends[..]) {
            // Both directions have the full speed. A flow belongs to the side on which it starts.
            for end in [a, b] {
                // Without a flow on this link nobody asks what is behind it.
                let behind = if flows.is_empty() { HashSet::new() } else { roads.reach(&end.part, Some(path)) };
                if !self.checker.work.spend(flows.len()) {
                    return;
                }
                // Both ends can be on one part. Then only the port tells the two directions apart.
                let who = if a.part == b.part { format!("{}.{}", end.part, end.port) } else { end.part.clone() };
                let of_flows = sum(flows.iter().filter(|(start, _)| behind.contains(start)).map(|(_, rate)| *rate));
                load.push((who, of_flows.max(rate_of(end).unwrap_or_default())));
            }
        } else {
            // Everybody shares it.
            load.push(("all together".to_string(), sum(sends.into_iter().map(|(_, rate)| rate)).max(sum(flows.iter().map(|(_, rate)| *rate)))));
        }
        let Some(limit) = self.capacity(link) else {
            self.note(report, "bandwidth", Thing::Link(path), "nobody says how much this link can carry");
            return;
        };
        for (who, need) in load.into_iter().filter(|(_, need)| *need > limit) {
            let message = format!("{who}: {} bit/s of data, but at most {} bit/s fit", general(float(need)), general(float(limit)));
            self.error(report, "bandwidth", Thing::Link(path), message);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::project;

    #[test]
    fn data_against_the_speed_of_a_wire() {
        let system = |rate: &str, more: &str| {
            let part = |name: &str| format!("{name}: {{ type: unknown, has_ports: {{ u: {{ type: uart, level: 5V, baud: 9600{more} }} }} }}");
            project(&format!(
                "components: {{ {}, {}, c: {{ type: lib/switch }} }}\nlinks: {{ w: {{ cable: lib/wire, ports: [a.u, b.u] }} }}
flows: {{ there: {{ from: a, to: b, rate: {rate}, over: [w] }}, back: {{ from: b, to: a, rate: 100, over: [w] }} }}",
                part("a"),
                part("b")
            ))
        };
        // 10 bits on the wire carry 8 bits of data. Both directions have the full speed.
        assert!(system("7.68kbit/s", "").is_empty());
        assert_eq!(system("7681", ""), ["error[bandwidth] p w: a: 7681 bit/s of data, but at most 7680 bit/s fit"]);
        assert_eq!(system("7000", ", parity: even"), ["error[bandwidth] p w: a: 7000 bit/s of data, but at most 6981.82 bit/s fit"]);
    }

    #[test]
    fn flows_without_a_way() {
        assert_eq!(
            project(
                "components: { a: { type: lib/switch }, b: { type: lib/switch } }\nflows: { f: { from: a, to: b, rate: 1 }, g: { from: a, to: x }, h: { from: a, to: a, over: [q], rate: 5V } }"
            ),
            [
                "error[no-route] p flows.f: no links lead from a to b",
                "error[bad-path] p flows.g: to: there is no component 'x'",
                "error[bad-value] p flows.h: rate: '5V' is a voltage, but a data-rate is needed",
            ]
        );
    }
}
