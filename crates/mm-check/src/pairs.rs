//! Every pair of ports on one link: do their types and their signal voltages fit?
//!
//! A link can join ten thousand ports, and that is fifty million pairs. But the answer for a pair follows from
//! a few facts of its two ports, and most ports of a long link have the same facts. So ports with equal facts
//! are one group, and the question is asked once for each pair of groups. Only a pair with something to say is
//! then looked at port by port. The findings and their order are those of a comparison of all pairs:
//! `pairwise.rs` holds that comparison, and a test compares both.

use crate::links::Joined;
use crate::model::Model;
use crate::place::Thing;
use crate::report::{Level, Report};
use crate::wording::{float, general, joined, show_or_none};
use indexmap::{IndexMap, IndexSet};
use mm_types::{Decimal, Value};
use std::collections::HashSet;

/// Everything that decides whether a port fits to another one. The question is answered from these facts alone.
#[derive(PartialEq, Eq, Hash)]
struct Facts<'m> {
    /// The type of the port, with what else counts for it. A number from [`Kinds`].
    kind: usize,
    /// Only for a service: the side that the port joins.
    side: Option<&'m str>,
    /// Nothing if a port of this type has no signal voltage.
    volts: Option<Volts>,
}

/// What a port says about signal voltages.
#[derive(PartialEq, Eq, Hash)]
struct Volts {
    /// Does it say which voltage it uses?
    says: bool,
    /// That voltage. A voltage that cannot be read was reported at its port.
    uses: Option<Decimal>,
    /// Does it say what it stands? And is that a range that can be read?
    accepts: Option<Option<(Decimal, Decimal)>>,
    /// An input puts no voltage on the wire. Its level says only for which signals it is made.
    is_input: bool,
}

impl Volts {
    /// The maker says what this port stands. That counts whatever the port itself uses, also if nobody knows that.
    fn refuses(&self, other: &Volts) -> bool {
        match (self.accepts, other.uses) {
            (Some(Some((low, high))), Some(gets)) => !other.is_input && (gets < low || gets > high),
            _ => false,
        }
    }
}

/// What there is to say about two port types: how bad it is, and why.
type OfTypes<'v> = Option<(Level, &'v str)>;

/// The port types on one link, and the answer for each pair of them.
struct Kinds<'m, 'v> {
    /// The name of a type, and those of the settings that count for the comparison which the port has.
    names: IndexSet<(&'m str, Vec<&'v str>)>,
    answers: Vec<OfTypes<'v>>,
}

/// Two voltages, and what the vocabulary says about them. "ok" is no level.
struct LevelRule<'v> {
    volts: (Decimal, Decimal),
    level: Option<Level>,
    note: &'v str,
}

/// What two signal voltages mean for each other.
#[derive(PartialEq)]
enum Levels {
    Fine,
    /// At least one of the ports does not say its voltage.
    Silent,
    /// There is no rule for these two voltages.
    NoRule,
    /// The rule with this number has something to say.
    Rule(usize),
}

/// The answer for two ports.
struct Answer<'v> {
    types: OfTypes<'v>,
    /// Does the first port refuse the voltage of the second one, and the second that of the first?
    refuses: [bool; 2],
    levels: Levels,
}

impl Answer<'_> {
    const FINE: Answer<'static> = Answer { types: None, refuses: [false; 2], levels: Levels::Fine };

    fn is_fine(&self) -> bool {
        self.types.is_none() && self.refuses == [false; 2] && self.levels == Levels::Fine
    }
}

impl<'v> Kinds<'_, 'v> {
    fn answer(&self, a: &Facts, b: &Facts, rules: &[LevelRule]) -> Answer<'v> {
        // Two customers of one service do not talk to each other.
        if a.side.is_some() && a.side == b.side && self.names[a.kind].0 == self.names[b.kind].0 {
            return Answer::FINE;
        }
        if let Some(types) = self.answers[a.kind * self.names.len() + b.kind] {
            return Answer { types: Some(types), ..Answer::FINE };
        }
        match (&a.volts, &b.volts) {
            (Some(x), Some(y)) if !(x.is_input && y.is_input) => Answer { types: None, refuses: [x.refuses(y), y.refuses(x)], levels: levels(x, y, rules) },
            _ => Answer::FINE,
        }
    }
}

fn levels(a: &Volts, b: &Volts, rules: &[LevelRule]) -> Levels {
    if !a.says || !b.says {
        return Levels::Silent;
    }
    let (Some(volts_a), Some(volts_b)) = (a.uses, b.uses) else { return Levels::Fine };
    // The rules for pairs of voltages ask whether the input with the lower voltage stands the higher one.
    // If the maker says what that input stands, `refuses` has answered it.
    let (lower, higher) = if volts_a < volts_b { (a, b) } else { (b, a) };
    if volts_a == volts_b || lower.accepts.is_some() || higher.is_input {
        return Levels::Fine;
    }
    match rules.iter().position(|rule| rule.volts == (volts_a, volts_b) || rule.volts == (volts_b, volts_a)) {
        None => Levels::NoRule,
        Some(n) if rules[n].level.is_some() => Levels::Rule(n),
        Some(_) => Levels::Fine,
    }
}

impl<'v> Model<'v> {
    /// Each pair of ports: do their types fit, and their signal voltages?
    pub(crate) fn check_pairs(&self, path: &str, ends: &[Joined], report: &mut Report) {
        let kinds_of = self.kinds(ends);
        let (kinds, of_end) = &kinds_of;
        let mut groups: IndexMap<Facts, Vec<usize>> = IndexMap::new();
        let mut group_of = Vec::with_capacity(ends.len());
        for (n, end) in ends.iter().enumerate() {
            let entry = groups.entry(Facts { kind: of_end[n], side: end.side, volts: self.volts(end.port) });
            group_of.push(entry.index());
            entry.or_default().push(n);
        }
        let rules = if groups.keys().any(|facts| facts.volts.is_some()) { self.level_rules() } else { Vec::new() };
        let facts_of = |group: usize| groups.get_index(group).expect("a number of a group").0;

        let names: HashSet<&str> = ends.iter().map(|end| end.name).collect();
        let has_repeats = names.len() < ends.len();
        let mut seen: HashSet<(&str, Option<&str>)> = HashSet::new();
        let mut told: HashSet<(&str, &str)> = HashSet::new();
        // For each group: the groups with which it has something to say.
        let mut partners: Vec<Option<Vec<usize>>> = vec![None; groups.len()];
        for (i, a) in ends.iter().enumerate() {
            if report.is_full() {
                return;
            }
            // The same port again says nothing new: its first place on the link was compared with all that follow.
            if has_repeats && !seen.insert((a.name, a.side)) {
                continue;
            }
            let group = group_of[i];
            if partners[group].is_none() && !self.checker.work.spend(groups.len()) {
                return;
            }
            let of_group = partners[group].take().unwrap_or_else(|| (0..groups.len()).filter(|other| !kinds.answer(facts_of(group), facts_of(*other), &rules).is_fine()).collect());
            let after = |members: &Vec<usize>| members.partition_point(|n| *n <= i);
            let mut others: Vec<usize> = of_group.iter().flat_map(|other| &groups[*other][after(&groups[*other])..]).copied().collect();
            others.sort_unstable();
            for j in others {
                let b = &ends[j];
                if !has_repeats || told.insert((a.name, b.name)) {
                    let answer = kinds.answer(facts_of(group), facts_of(group_of[j]), &rules);
                    self.tell_pair(path, a, b, &answer, &rules, report);
                }
            }
            if after(&groups[group]) < groups[group].len() {
                partners[group] = Some(of_group);
            }
        }
    }

    /// The findings for one pair.
    fn tell_pair(&self, path: &str, a: &Joined, b: &Joined, answer: &Answer, rules: &[LevelRule], report: &mut Report) {
        const RULE: &str = "signal-level";
        let at = Thing::Link(path);
        if let Some((level, why)) = answer.types {
            let message = format!("{} is {}, {} is {}. {why}", a.name, a.port.text("type"), b.name, b.port.text("type"));
            self.add_finding(report, level, "port-types-differ", at, message);
            return;
        }
        for (end, other, refuses) in [(a, b, answer.refuses[0]), (b, a, answer.refuses[1])] {
            if let (true, Some(gets)) = (refuses, self.number(other.port.get("level"), "voltage")) {
                let range = joined(end.port.list("accepts_level"), " to ");
                self.error(report, RULE, at, format!("{} uses {}V, but {} accepts {range}", other.name, general(float(gets)), end.name));
            }
        }
        let text = || format!("{} uses {}, {} uses {}.", a.name, show_or_none(a.port.get("level")), b.name, show_or_none(b.port.get("level")));
        match answer.levels {
            Levels::Fine => {}
            Levels::Silent => {
                let silent: Vec<&str> = [a, b].iter().filter(|e| !e.port.has("level")).map(|e| e.name).collect();
                self.note(report, RULE, at, format!("nobody knows the signal voltage of {}", silent.join(" and ")));
            }
            Levels::NoRule => self.note(report, RULE, at, format!("{} There is no rule for these two voltages", text())),
            Levels::Rule(n) => {
                if let Some(level) = rules[n].level {
                    self.add_finding(report, level, RULE, at, format!("{} {}", text(), rules[n].note));
                }
            }
        }
    }

    /// The port types on this link with the answer for each pair of them, and the number of the type of each port.
    fn kinds<'m>(&self, ends: &[Joined<'m>]) -> (Kinds<'m, 'v>, Vec<usize>) {
        let table = self.checker.vocab.list("compatible");
        let words: IndexSet<&str> = table.iter().filter_map(|x| x.str("error_if_set")).collect();
        let mut names = IndexSet::new();
        let of_end = ends.iter().map(|end| names.insert_full((end.port.text("type"), words.iter().copied().filter(|word| end.port.has(word)).collect::<Vec<_>>())).0).collect();
        // Each pair of types is searched in the table once.
        self.checker.work.spend(names.len().saturating_mul(names.len()).saturating_mul(table.len()));
        let answers = names.iter().flat_map(|a| names.iter().map(move |b| self.of_types(table, a, b))).collect();
        (Kinds { names, answers }, of_end)
    }

    fn of_types(&self, table: &'v [Value], a: &(&str, Vec<&str>), b: &(&str, Vec<&str>)) -> OfTypes<'v> {
        let ((type_a, set_a), (type_b, set_b)) = (a, b);
        let is_pair = |x: &&Value| matches!((x.text("a"), x.text("b")), (p, q) if (p, q) == (*type_a, *type_b) || (q, p) == (*type_a, *type_b));
        let entry = table.iter().rev().find(is_pair);
        let level = if type_a == type_b {
            // "self: false": two hosts on one USB cable do not work.
            let type_ = self.checker.port_type(type_a);
            (type_.and_then(|t| t.get("self")).and_then(Value::as_bool) == Some(false)).then_some(Level::Error)
        } else {
            match entry {
                None => Some(Level::Error),
                Some(x) if x.str("error_if_set").is_some_and(|key| set_a.contains(&key) || set_b.contains(&key)) => Some(Level::Error),
                // "ok" is no level, so this is nothing for a pair that fits.
                Some(x) => Level::from_name(x.text("result")),
            }
        };
        level.map(|level| (level, entry.and_then(|x| x.str("note")).unwrap_or("They do not fit together.")))
    }

    fn volts(&self, port: &Value) -> Option<Volts> {
        self.has_setting(port, "level").then(|| Volts {
            says: port.has("level"),
            uses: self.number(port.get("level"), "voltage"),
            accepts: port.get("accepts_level").map(|accepts| self.range(Some(accepts), "voltage")),
            is_input: port.str("role") == Some("input"),
        })
    }

    fn level_rules(&self) -> Vec<LevelRule<'v>> {
        let rules = self.checker.vocab.list("level_rules").iter();
        rules
            .filter_map(|rule| {
                let volts = |key: &str| self.number(rule.get(key), "voltage");
                Some(LevelRule { volts: (volts("a")?, volts("b")?), level: Level::from_name(rule.text("result")), note: rule.text("note") })
            })
            .collect()
    }
}
