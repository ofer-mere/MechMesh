use crate::number::{at, compare, seconds};
use crate::{TestOutcome, Values};
use mm_contract::{Asked, BreakTest, By, LinkSpec, Looked, Rises, Slow, System, Target, TestRecord, TestResult, Value, Verb};
use mm_types::{Count, LONGEST_RUN, Time};

const SECOND: u64 = 1_000_000_000;
/// Nothing is broken before this moment.
const QUIET: u64 = 2 * SECOND;
/// The shortest stretch.
const SHORTEST: u64 = SECOND;
/// A stretch is as long as this many of the longest gaps.
const GAPS: u64 = 3;
/// So much longer a link has after its repair, because some protocols wait longer after each failed try.
const MORE_AFTER_A_REPAIR: u64 = 2 * SECOND;
/// What was on its way when a stretch began does not count for it.
const ON_ITS_WAY: u64 = 50_000_000;

/// The first pass: the project runs without its events, and for each link the longest gap between two rises of what it shows
/// ([`BreakTest::shows`](mm_contract::BreakTest::shows)) is measured, from 0 to the end. A link that never rises has no gap:
/// its windows get the shortest length, 1 s each, and 3 s for [`StretchKind::Repaired`].
pub struct Quiet {
    /// By name.
    links: Vec<Rhythm>,
}

/// What the first pass saw of one link.
struct Rhythm {
    link: LinkSpec,
    /// The value at the last rise. At the beginning nothing was counted.
    last: Value,
    /// The moment of it. None: it never rose.
    rose: Option<u64>,
    longest: u64,
}

impl Rhythm {
    /// The longest gap, if the pass ends here.
    fn gap(&self) -> u64 {
        self.rose.map_or(0, |rose| self.longest.max(Quiet::LENGTH_NS.saturating_sub(rose)))
    }
}

fn value(now: &dyn Values, link: &str, value: &str) -> Option<Value> {
    now.value(&Looked::Link { link: link.into(), value: value.into() })
}

fn rises(from: &Value, to: &Value) -> bool {
    compare(to, from).is_some_and(|order| order.is_gt())
}

impl Quiet {
    /// How long this pass is: 10 s. A choice of MechMesh.
    pub const LENGTH_NS: u64 = 10_000_000_000;

    /// `system`: with its events. The caller runs the same system without them, for [`Quiet::LENGTH_NS`].
    pub fn new(system: &System) -> Quiet {
        let mut links: Vec<Rhythm> = system.links.iter().map(|link| Rhythm { link: link.clone(), last: 0u32.into(), rose: None, longest: 0 }).collect();
        links.sort_by(|a, b| a.link.name.cmp(&b.link.name));
        Quiet { links }
    }

    /// The instant `t` is over. For the same instants as [`Judge::look`](crate::Judge::look).
    pub fn look(&mut self, t: Time, now: &dyn Values) {
        for seen in &mut self.links {
            let Some(shows) = seen.link.break_test.as_ref().map(|test| &test.shows) else { continue };
            let Some(value) = value(now, &seen.link.name, shows).filter(|value| rises(&seen.last, value)) else { continue };
            seen.longest = seen.longest.max(t.ns() - seen.rose.unwrap_or(0));
            (seen.last, seen.rose) = (value, Some(t.ns()));
        }
    }
}

/// The scenario that breaks every link, one after the other in the order of their names.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Generated {
    /// [`By::Generated`](mm_contract::By::Generated), each with its moment. What slows a link comes from its
    /// [`Slow`](mm_contract::Slow): one event for the link with `Set`, one for each port in `ports` with `EachPort`. The words of the event
    /// ([`Asked::written`]) take `to` from `written` there, because this crate knows no units. A link whose `ports` are empty gets no slow
    /// stretch, as one without `slow`.
    pub events: Vec<Asked>,
    pub end: Time,
    pub stretches: Vec<Stretch>,
    /// Links that this test cannot break.
    pub not_broken: Vec<NotBroken>,
}

/// One link in one state for some time.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Stretch {
    pub link: String,
    pub kind: StretchKind,
    /// With [`Rises::WhileWorking`] it is compared with the first look from 50 ms later on; with [`Rises::AtCutAndRepair`], if nothing is sent on the
    /// wire while it is cut or after its repair, with the value at the end of the instant `from`. What rises in the instant `from` belongs to the
    /// stretch before. What is sent in it belongs to this one, because in an instant the change comes first and the parts speak after it.
    pub from: Time,
    pub to: Time,
    pub shows: String,
    pub rises: Rises,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum StretchKind {
    Slow,
    Normal,
    Cut,
    Repaired,
}

/// A link that cannot be broken by this test, with a sentence that says why.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct NotBroken {
    pub link: String,
    pub why: String,
}

/// Makes the scenario from what the first pass saw. The same input always gives the same scenario, so it can be written down and run again
/// without the first pass.
pub fn generate(quiet: Quiet) -> Generated {
    let mut made = Generated { events: vec![], end: Time::ZERO, stretches: vec![], not_broken: vec![] };
    let mut begin = QUIET;
    for seen in quiet.links {
        let name = seen.link.name.clone();
        let Some(test) = &seen.link.break_test else {
            let why = format!("the definition of its type {} does not say how to break it", seen.link.kind);
            made.not_broken.push(NotBroken { link: name, why });
            continue;
        };
        match stretches(&name, test, begin, seen.gap()) {
            Some(mine) => {
                for stretch in &mine {
                    made.events.extend(events(stretch, test));
                }
                begin = mine.last().map_or(begin, |stretch| stretch.to.ns());
                made.stretches.extend(mine);
            }
            None => {
                let why = format!("the links before it take so long that the run would be longer than {} days, the longest that is possible", LONGEST_RUN.ns() / SECOND / 86_400);
                made.not_broken.push(NotBroken { link: name, why });
            }
        }
    }
    made.events.sort_by_cached_key(|event| (event.at, event.verb.order()));
    made.end = Time::new(begin).unwrap_or(LONGEST_RUN);
    made
}

/// The stretches of one link from `begin` on. None: they do not fit into a run.
fn stretches(link: &str, test: &BreakTest, begin: u64, gap: u64) -> Option<Vec<Stretch>> {
    let window = (GAPS * gap).max(SHORTEST);
    let slow = (!slowed(link, test).is_empty()).then_some((StretchKind::Slow, window));
    let others = [(StretchKind::Normal, window), (StretchKind::Cut, window), (StretchKind::Repaired, window + MORE_AFTER_A_REPAIR)];
    let mut from = begin;
    let mut all = vec![];
    for (kind, long) in slow.into_iter().chain(others) {
        let to = from + long;
        let time = |ns: u64| Time::new(ns).ok().filter(|t| *t <= LONGEST_RUN);
        all.push(Stretch { link: link.into(), kind, from: time(from)?, to: time(to)?, shows: test.shows.clone(), rises: test.rises });
        from = to;
    }
    Some(all)
}

/// Everything that slows this link: what is set, its full name, the value, and the value in the words of the definition.
fn slowed(link: &str, test: &BreakTest) -> Vec<(Target, String, Value, String)> {
    match &test.slow {
        Some(Slow::Set { key, to, written }) => vec![(Target::Link { link: link.into(), key: key.clone(), from: None }, format!("{link}.{key}"), to.clone(), written.clone())],
        Some(Slow::EachPort { key, to, written, ports }) => {
            ports.iter().map(|port| (Target::Port { port: port.clone(), key: key.clone() }, format!("{port}.{key}"), to.clone(), written.clone())).collect()
        }
        _ => vec![],
    }
}

/// What makes this stretch what it is. Each event ends with it.
fn events(stretch: &Stretch, test: &BreakTest) -> Vec<Asked> {
    let long = stretch.to.ns() - stretch.from.ns();
    let event = |verb: Verb, words: [(&str, String); 2]| {
        let words = words.into_iter().filter(|(_, text)| !text.is_empty()).chain([("for", in_one_unit(long))]);
        let mut asked = Asked::new(Some(stretch.from), By::Generated, verb, words.map(|(key, text)| (key.to_string(), text)).collect());
        asked.lasts = Time::new(long).ok();
        asked
    };
    match stretch.kind {
        StretchKind::Slow => slowed(&stretch.link, test).into_iter().map(|(on, name, to, written)| event(Verb::Set { on, to }, [("set", name), ("to", written)])).collect(),
        StretchKind::Cut => vec![event(Verb::Cut { link: stretch.link.clone() }, [("cut", stretch.link.clone()), ("to", String::new())])],
        StretchKind::Normal | StretchKind::Repaired => vec![],
    }
}

/// A length of time as the project file writes it, in the largest unit in which it is a whole number.
fn in_one_unit(ns: u64) -> String {
    let (size, unit) = [(SECOND, "s"), (1_000_000, "ms"), (1_000, "us")].into_iter().find(|(size, _)| ns % size == 0).unwrap_or((1, "ns"));
    format!("{}{unit}", ns / size)
}

/// Looks at the second pass and says for each link whether it broke and healed as it should. A link on which nothing was offered is never called
/// broken: it is invalid.
pub struct Breaking {
    generated: Generated,
    /// One for each stretch.
    seen: Vec<Seen>,
    /// The last moment that was looked at.
    until: Option<Time>,
}

/// What was seen in one stretch.
#[derive(Default)]
struct Seen {
    looks: u64,
    /// What the link shows, at the end of the instant in which the stretch begins. Only for a wire.
    begin: Option<Value>,
    /// At the first look from 50 ms after the beginning on, and at the last one of the stretch.
    late: Option<Shown>,
    end: Option<Shown>,
    sent: Sent,
}

#[derive(Clone)]
struct Shown {
    /// What the definition of the link names.
    shows: Option<Value>,
    delivered: Option<Value>,
}

/// How much was offered to the link: before the instant in which the stretch begins, before the moment 50 ms later, and before the instant of its end.
#[derive(Default)]
struct Sent {
    begin: Option<Value>,
    late: Option<Value>,
    end: Option<Value>,
}

fn rose(from: Option<&Value>, to: Option<&Value>) -> bool {
    matches!((from, to), (Some(from), Some(to)) if rises(from, to))
}

/// By what a link is judged.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Judged {
    /// What its definition names rises while it works.
    Shows,
    /// A wire in use: what it delivers rises while it works.
    Delivered,
    /// A wire on which nobody says anything while it is cut and after its repair: its readers see the cut and the repair.
    CutAndRepair,
}

impl Seen {
    fn rose(&self, by: Judged) -> bool {
        let (begin, end) = self.compared(by);
        rose(begin, end)
    }

    /// The two values that are compared.
    fn compared(&self, by: Judged) -> (Option<&Value>, Option<&Value>) {
        let (late, end) = (self.late.as_ref(), self.end.as_ref());
        match by {
            Judged::Shows => (late.and_then(|at| at.shows.as_ref()), end.and_then(|at| at.shows.as_ref())),
            Judged::Delivered => (late.and_then(|at| at.delivered.as_ref()), end.and_then(|at| at.delivered.as_ref())),
            Judged::CutAndRepair => (self.begin.as_ref(), end.and_then(|at| at.shows.as_ref())),
        }
    }

    /// Late enough that what the link shows can say something about it.
    fn was_offered(&self) -> bool {
        rose(self.sent.late.as_ref(), self.sent.end.as_ref())
    }

    /// At any moment of the stretch.
    fn was_used(&self) -> bool {
        rose(self.sent.begin.as_ref(), self.sent.end.as_ref())
    }
}

impl StretchKind {
    /// Goes on after "while it was".
    fn in_words(self) -> &'static str {
        match self {
            StretchKind::Slow => "slowed down",
            StretchKind::Normal => "whole",
            StretchKind::Cut => "cut",
            StretchKind::Repaired => "repaired",
        }
    }
}

impl Breaking {
    pub fn new(generated: Generated) -> Breaking {
        let seen = generated.stretches.iter().map(|_| Seen::default()).collect();
        Breaking { generated, seen, until: None }
    }

    /// Moments at which somebody must look: 50 ms after the beginning of each stretch, and its end. Sorted, each once.
    pub fn moments(&self) -> Vec<Time> {
        let all = self.generated.stretches.iter().flat_map(|stretch| [stretch.from.after(ON_ITS_WAY).ok(), Some(stretch.to)]);
        let mut all: Vec<Time> = all.flatten().collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// The instant `t` is over. For the same instants as [`Judge::look`](crate::Judge::look).
    pub fn look(&mut self, t: Time, now: &dyn Values) {
        self.until = Some(t);
        // The stretches follow each other, so only two can be concerned: the one that `t` is in, and the one that begins at `t` or comes next
        let first = self.generated.stretches.partition_point(|stretch| stretch.to < t);
        for (stretch, seen) in self.generated.stretches.iter().zip(&mut self.seen).skip(first).take(2) {
            let late = stretch.from.ns() + ON_ITS_WAY;
            let of = |key: &str| value(now, &stretch.link, key);
            if t < stretch.to {
                let sent = of("sent");
                if t < stretch.from {
                    seen.sent.begin.clone_from(&sent);
                }
                if t.ns() < late {
                    seen.sent.late.clone_from(&sent);
                }
                seen.sent.end = sent;
            }
            if t <= stretch.from && stretch.rises == Rises::AtCutAndRepair {
                // The last look that is not later than the beginning
                seen.begin = of(&stretch.shows);
            }
            if t.ns() >= late && t <= stretch.to {
                let shown = Shown { shows: of(&stretch.shows), delivered: of("delivered") };
                seen.looks += 1;
                seen.late.get_or_insert_with(|| shown.clone());
                seen.end = Some(shown);
            }
        }
    }

    /// The instant `t` is over, and nothing happened in it. It looks only if `t` is one of its [`Breaking::moments`].
    pub fn look_at_ends(&mut self, t: Time, now: &dyn Values) {
        let first = self.generated.stretches.partition_point(|stretch| stretch.to < t);
        if self.generated.stretches.get(first).is_some_and(|stretch| stretch.to == t || stretch.from.after(ON_ITS_WAY) == Ok(t)) {
            self.look(t, now);
        }
        self.until = Some(t);
    }

    /// One result for each link that was broken, by name. The name of the test is that of the link.
    ///
    /// **A run that ended before the last stretch of a link was over** makes this link invalid: nothing is certain before, because a stretch in
    /// which nothing was offered makes it invalid too.
    pub fn finish(self) -> Vec<TestOutcome> {
        let all: Vec<(&Stretch, &Seen)> = self.generated.stretches.iter().zip(&self.seen).collect();
        all.chunk_by(|(one, _), (other, _)| one.link == other.link).map(|mine| self.outcome(mine)).collect()
    }

    /// `mine`: the stretches of one link.
    fn outcome(&self, mine: &[(&Stretch, &Seen)]) -> TestOutcome {
        let (first, _) = mine[0];
        let end = mine[mine.len() - 1].0.to;
        let by = judged_by(mine);
        let shows = if by == Judged::Delivered { "delivered" } else { &first.shows };
        let (result, why) = match self.until {
            None => (TestResult::Invalid, "the run never began".into()),
            Some(until) if until < end => (TestResult::Invalid, format!("the run ended at {}, and this link is tested until {}", at(until), at(end))),
            _ => match by {
                _ if mine.iter().any(|(stretch, seen)| counts(stretch, by) && matches!(seen.compared(by), (None, _) | (_, None))) => {
                    (TestResult::Invalid, format!("the link has no value '{shows}' to look at"))
                }
                Judged::CutAndRepair => of_a_wire(mine),
                _ => while_working(mine, by, shows),
            },
        };
        let word = match result {
            TestResult::Passed => "passed",
            TestResult::Failed => "failed",
            _ => "invalid",
        };
        let looks = mine.iter().map(|(_, seen)| seen.looks).sum();
        let mut record = TestRecord::new(&first.link, result, Count::new(looks).unwrap_or(Count::MAX));
        record.value = mine.iter().rev().find_map(|(_, seen)| seen.compared(by).1).cloned();
        TestOutcome::new(record, format!("{} {word}: {why}", first.link))
    }
}

/// A wire in use is judged as every other link. A healthy wire that has the level of its pull when it is cut shows no change at the cut, and one in use
/// whose cut does nothing shows changes all the time, so what its readers see says nothing then.
fn judged_by(mine: &[(&Stretch, &Seen)]) -> Judged {
    let is_used = |(stretch, seen): &(&Stretch, &Seen)| matches!(stretch.kind, StretchKind::Cut | StretchKind::Repaired) && seen.was_used();
    match mine[0].0.rises {
        Rises::AtCutAndRepair if mine.iter().any(is_used) => Judged::Delivered,
        Rises::AtCutAndRepair => Judged::CutAndRepair,
        _ => Judged::Shows,
    }
}

/// Does this stretch say something about the link?
fn counts(stretch: &Stretch, by: Judged) -> bool {
    match by {
        Judged::Shows => true,
        Judged::Delivered => stretch.kind != StretchKind::Slow,
        Judged::CutAndRepair => matches!(stretch.kind, StretchKind::Cut | StretchKind::Repaired),
    }
}

/// `cut, repaired and whole`.
fn list(kinds: &[StretchKind]) -> String {
    let words: Vec<&str> = kinds.iter().map(|kind| kind.in_words()).collect();
    match words.split_last() {
        Some((last, [])) => (*last).into(),
        Some((last, others)) => format!("{} and {last}", others.join(", ")),
        None => String::new(),
    }
}

fn while_working(mine: &[(&Stretch, &Seen)], by: Judged, shows: &str) -> (TestResult, String) {
    let mine: Vec<&(&Stretch, &Seen)> = mine.iter().filter(|(stretch, _)| counts(stretch, by)).collect();
    let those = |which: &dyn Fn(&Stretch, &Seen) -> bool| mine.iter().filter(|(stretch, seen)| which(stretch, seen)).map(|(stretch, _)| stretch.kind).collect::<Vec<_>>();
    let silent = those(&|_, seen| !seen.was_offered());
    if silent.len() == mine.len() {
        return (TestResult::Invalid, "nothing was sent on this link, so breaking it shows nothing".into());
    }
    if !silent.is_empty() {
        return (TestResult::Invalid, format!("nothing was sent on this link while it was {}, so breaking it shows nothing", list(&silent)));
    }
    let still = those(&|stretch, seen| stretch.kind != StretchKind::Cut && !seen.rose(by));
    let through = mine.iter().any(|(stretch, seen)| stretch.kind == StretchKind::Cut && seen.rose(by));
    let mut wrong = vec![];
    if still.contains(&StretchKind::Normal) {
        wrong.push(format!("it does not work even when nobody breaks it: '{shows}' stood still while it was {}, although something was sent", list(&still)));
    } else if !still.is_empty() {
        wrong.push(format!("'{shows}' stood still while it was {}, although something was sent", list(&still)));
    }
    if through {
        wrong.push(format!("'{shows}' rose while it was cut"));
    }
    if wrong.is_empty() {
        let worked = those(&|stretch, _| stretch.kind != StretchKind::Cut);
        (TestResult::Passed, format!("'{shows}' rose while it was {}, and stood still while it was cut", list(&worked)))
    } else {
        (TestResult::Failed, wrong.join("; and "))
    }
}

fn of_a_wire(mine: &[(&Stretch, &Seen)]) -> (TestResult, String) {
    let shows = &mine[0].0.shows;
    let rose = |kind: StretchKind| mine.iter().any(|(stretch, seen)| stretch.kind == kind && seen.rose(Judged::CutAndRepair));
    let long = |kind: StretchKind| mine.iter().find(|(stretch, _)| stretch.kind == kind).map_or(0, |(stretch, _)| stretch.to.ns() - stretch.from.ns());
    match (rose(StretchKind::Cut), rose(StretchKind::Repaired)) {
        (true, true) => (TestResult::Passed, format!("'{shows}' rose after the cut and after the repair")),
        (false, false) => (TestResult::Invalid, format!("'{shows}' rose neither after the cut nor after the repair: the wire carries what the pull gives anyway")),
        (true, false) => (TestResult::Failed, format!("'{shows}' rose after the cut, but not in the {} after the repair", seconds(long(StretchKind::Repaired)))),
        (false, true) => (TestResult::Failed, format!("'{shows}' rose after the repair, but not in the {} after the cut", seconds(long(StretchKind::Cut)))),
    }
}
