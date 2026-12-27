//! Radios that share the air.

use crate::links::{Joined, protocols_of};
use crate::model::{Link, Model};
use crate::place::Thing;
use crate::report::Report;
use crate::same::Same;
use indexmap::{IndexMap, IndexSet};
use mm_types::{Map, Value};
use std::cmp::Ordering;
use std::collections::BTreeSet;

/// What a radio needs from a partner.
pub(crate) struct Talk<'m> {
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
    pub(crate) fn differences(&self, other: &Talk) -> Vec<String> {
        let differs = |key: &&String| other.must.get(*key).is_some_and(|v| *v != self.must[*key]);
        let mut out: Vec<String> = self.must.keys().filter(differs).map(|key| format!("{key} {} and {}", self.show(key), other.show(key))).collect();
        if !self.protocols.is_empty() && !other.protocols.is_empty() && self.protocols.is_disjoint(&other.protocols) {
            let shown = |of: &Talk| of.protocols.iter().copied().collect::<Vec<_>>().join("/");
            out.push(format!("no common protocol ({} and {})", shown(self), shown(other)));
        }
        out
    }
}

/// What a radio needs, as numbers that are fast to compare.
#[derive(PartialEq, Eq, Hash)]
struct Needs {
    /// For each setting that must be equal: the number of its name and that of its value, in the order of the names.
    must: Vec<(usize, usize)>,
    /// The numbers of its protocols, in their order.
    protocols: Vec<usize>,
}

impl Needs {
    /// In how many things these two differ. The same number as that of [`Talk::differences`].
    fn differences(&self, other: &Needs) -> usize {
        let both = in_both(&self.must, &other.must, |(name, _)| *name);
        let differ = both.filter(|((_, a), (_, b))| a != b).count();
        let is_foreign = !self.protocols.is_empty() && !other.protocols.is_empty() && in_both(&self.protocols, &other.protocols, |p| *p).next().is_none();
        differ + usize::from(is_foreign)
    }
}

/// The items of two sorted lists that have the same key.
fn in_both<'t, T>(a: &'t [T], b: &'t [T], key: impl Fn(&T) -> usize) -> impl Iterator<Item = (&'t T, &'t T)> {
    let (mut a, mut b) = (a.iter().peekable(), b.iter().peekable());
    std::iter::from_fn(move || {
        loop {
            match key(a.peek()?).cmp(&key(b.peek()?)) {
                Ordering::Less => a.next(),
                Ordering::Greater => b.next(),
                Ordering::Equal => return a.next().zip(b.next()),
            };
        }
    })
}

/// A number for each name, value and protocol on one link.
#[derive(Default)]
struct Numbers<'m> {
    names: IndexSet<String>,
    values: IndexSet<Same>,
    protocols: IndexSet<&'m str>,
}

impl<'m> Numbers<'m> {
    fn needs(&mut self, talk: &Talk<'m>) -> Needs {
        let mut must: Vec<_> = talk.must.iter().map(|(name, value)| (self.names.insert_full(name.clone()).0, self.values.insert_full(Same::of(value)).0)).collect();
        let mut protocols: Vec<_> = talk.protocols.iter().map(|protocol| self.protocols.insert_full(protocol).0).collect();
        must.sort_unstable();
        protocols.sort_unstable();
        Needs { must, protocols }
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
        self.check_partners(path, &talk, report);
        let tuned: Vec<&Joined> = ends.iter().filter(|e| e.port.has("frequency")).collect();
        let frequencies: BTreeSet<_> = tuned.iter().filter_map(|e| self.number(e.port.get("frequency"), "frequency")).collect();
        let wide: Vec<&str> = tuned.iter().filter(|e| !e.port.has("bandwidth")).map(|e| e.name).collect();
        if frequencies.len() > 1 && !wide.is_empty() {
            let message = format!("parts on this link use different frequencies, but {} has no bandwidth, so nobody knows whether they disturb each other", wide.join(", "));
            self.note(report, "channel-overlap", Thing::Link(path), message);
        }
    }

    /// Each radio needs one other radio that matches it in everything.
    ///
    /// Radios with equal needs are one group. Two of them are partners, so only a radio that is alone in its
    /// group is compared with others, and with one radio of each group.
    fn check_partners(&self, path: &str, talk: &IndexMap<&str, Talk>, report: &mut Report) {
        let mut numbers = Numbers::default();
        let mut groups: IndexMap<Needs, Vec<usize>> = IndexMap::new();
        for (n, one) in talk.values().enumerate() {
            groups.entry(numbers.needs(one)).or_default().push(n);
        }
        let mut alone: Vec<(usize, &Needs)> = groups.iter().filter(|(_, members)| members.len() == 1).map(|(needs, members)| (members[0], needs)).collect();
        alone.sort_unstable_by_key(|(n, _)| *n);
        for (n, needs) in alone {
            // The groups stand in the order of their first members, so the first of the nearest ones wins.
            let mut nearest: Option<(usize, usize)> = None;
            // Looking at two radios costs one step, and one more for each thing that they are compared in.
            if !self.checker.work.spend(groups.len().saturating_mul(1 + needs.must.len() + needs.protocols.len())) {
                return;
            }
            for (other, members) in groups.iter().filter(|(_, members)| members[0] != n) {
                let differences = needs.differences(other);
                if nearest.is_none_or(|(least, _)| differences < least) {
                    nearest = Some((differences, members[0]));
                }
                if differences == 0 {
                    break;
                }
            }
            let Some((1.., other)) = nearest else { continue };
            let ((name, mine), (nearest, other)) = (talk.get_index(n).expect("a radio"), talk.get_index(other).expect("a radio"));
            let differences = mine.differences(other).join(", ");
            if self.cut_links.contains(path) {
                // The part that could not be read may be the partner.
                let message = format!("{name} has no partner among the parts that could be read. The nearest is {nearest}, and they differ: {differences}");
                self.note(report, "must-match", Thing::Link(path), message);
            } else {
                self.error(report, "must-match", Thing::Link(path), format!("{name} has no partner here. The nearest is {nearest}, and they differ: {differences}"));
            }
        }
    }

    /// What this radio needs from a partner. Nothing if it needs none.
    pub(crate) fn talk<'m>(&self, end: &Joined<'m>) -> Option<Talk<'m>> {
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
