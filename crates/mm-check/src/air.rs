//! Radios that share the air.

use crate::links::{Joined, protocols_of};
use crate::model::{Link, Model};
use crate::place::Thing;
use crate::report::Report;
use indexmap::IndexMap;
use mm_types::{Map, Value};
use std::collections::BTreeSet;

/// What a radio needs from a partner.
struct Talk<'m> {
    /// Settings that must be equal, in a form that can be compared.
    must: Map,
    protocols: BTreeSet<&'m str>,
    port: &'m Value,
}

impl Talk<'_> {
    /// The value for a message: as the port has it, or the setting of the part.
    fn show(&self, key: &str) -> String {
        self.port.get(key).unwrap_or(&self.must[key]).show()
    }

    /// Why these two do not understand each other. Empty if they do.
    fn differences(&self, other: &Talk) -> Vec<String> {
        let differs = |key: &&String| other.must.get(*key).is_some_and(|v| *v != self.must[*key]);
        let mut out: Vec<String> = self.must.keys().filter(differs).map(|key| format!("{key} {} and {}", self.show(key), other.show(key))).collect();
        if !self.protocols.is_empty() && !other.protocols.is_empty() && self.protocols.is_disjoint(&other.protocols) {
            let shown = |of: &Talk| of.protocols.iter().copied().collect::<Vec<_>>().join("/");
            out.push(format!("no common protocol ({} and {})", shown(self), shown(other)));
        }
        out
    }
}

impl Model<'_> {
    /// Several groups of radios may share the air. So a radio that talks needs one partner that
    /// matches it, and not all of them. A part that speaks no protocol (a jammer) is nobody's partner.
    pub(crate) fn check_air(&self, path: &str, link: &Link, ends: &[Joined], report: &mut Report) {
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

    /// What this radio needs from a partner. Nothing if it needs none.
    fn talk<'m>(&self, end: &Joined<'m>) -> Option<Talk<'m>> {
        let port = end.port;
        let of_part: Map = end
            .part
            .def
            .map("settings")
            .iter()
            .filter(|(_, spec)| self.counts_on(port, spec, "must_match_on"))
            .filter_map(|(name, _)| Some((name.clone(), end.part.settings.get(name)?.clone())))
            .collect();
        let protocols = protocols_of(port);
        if protocols.is_none() && of_part.is_empty() {
            return None;
        }
        let rules = self.checker.vocab.map("port_settings").iter().filter(|(key, spec)| spec.str("rule") == Some("match") && *key != "protocol");
        // A value that cannot be read was reported at its port. It takes no part in the comparison.
        let mut must: Map = rules.filter_map(|(key, spec)| Some((key.clone(), self.checker.check_value(port.get(key)?, spec.text("type"), Some(spec)).ok()?))).collect();
        must.extend(of_part);
        Some(Talk { must, protocols: protocols.into_iter().flatten().collect(), port })
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::project;

    #[test]
    fn each_radio_needs_one_partner() {
        let radio = |frequency: &str, more: &str| format!("{{ type: unknown, has_ports: {{ rf: {{ type: rf-antenna, protocol: x-a, frequency: {frequency}{more} }} }} }}");
        let (one, same, other) = (radio("433MHz", ", bandwidth: 1MHz"), radio("0.433GHz", ", bandwidth: 1MHz"), radio("434MHz", ""));
        let on_air = |last: &str| project(&format!("components: {{ a: {one}, b: {same}, c: {other}{last} }}\nlinks: {{ l: {{ air: lib/air, ports: [a.rf, b.rf, c.rf] }} }}"));
        assert_eq!(
            on_air(""),
            [
                "error[must-match] p l: c.rf has no partner here. The nearest is a.rf, and they differ: frequency 434MHz and 433MHz",
                "not-checked[channel-overlap] p l: parts on this link use different frequencies, but c.rf has no bandwidth, so nobody knows whether they disturb each other",
            ]
        );
    }
}
