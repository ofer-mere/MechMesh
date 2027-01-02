//! Where may a link from one port end, and why not elsewhere? The form `fits-1` of `proto/`.
//!
//! There is no rule here. The link that the question is about is built and checked by the functions that check a whole
//! project, and this file only sorts what they say.

use crate::checker::Checker;
use crate::fit::Used;
use crate::model::Model;
use crate::offer::{Refused, answer, types_of};
use crate::report::{Finding, Level, Report};
use crate::values_out::Thing;
use crate::view::Drawing;
use crate::wiring::split_port;
use mm_types::Value;
use serde::Serialize;
use serde_json::Value as Json;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Errors with which two ports are not joined at all. With any other one they are joined, and something must be repaired.
const NOT_JOINED: [&str; 5] = [WRONG_KIND, "service-side", "unknown-port", "port-types-differ", TAKEN];
/// The first two of them only look at the types of the ports.
const WRONG_KIND: &str = "wrong-port-kind";
const TAKEN: &str = "port-used-twice";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Verdict {
    Fits,
    Mistake,
    No,
}

#[derive(Serialize)]
struct LinkType<'m> {
    r#type: &'m str,
    name: &'m str,
    shape: &'m str,
}

#[derive(Serialize)]
struct PossibleEnd {
    on: Thing,
    pub(crate) verdict: Verdict,
    types: Vec<String>,
    text: Option<String>,
}

#[derive(Serialize)]
struct Fits<'m> {
    form: &'static str,
    from: Thing,
    files: &'m Json,
    link_types: Vec<LinkType<'m>>,
    ends: Vec<PossibleEnd>,
}

/// What the checker says about a link of one type.
pub(crate) struct Judged {
    pub(crate) verdict: Verdict,
    /// The finding behind the verdict.
    pub(crate) why: Option<Finding>,
}

/// A port as a link of the project names it, and the port of a part that this means.
pub(crate) struct End {
    pub(crate) reference: String,
    pub(crate) inside: String,
}

pub(crate) struct Question<'m> {
    model: &'m Model<'m>,
    project: &'m Value,
    pub(crate) uses: Used<'m>,
    /// Each link type of the libraries, as the project writes it.
    pub(crate) types: Vec<(String, &'m Value)>,
    /// The name of the port that an assembly hands on, by the port inside.
    outer: HashMap<String, &'m str>,
    /// Which types of link do not join a type of port with the first port. It depends on nothing else.
    apart: RefCell<HashSet<(usize, String)>>,
    /// A name that no link has.
    pub(crate) name: String,
}

/// The findings that count: errors, and probable mistakes.
pub(crate) fn faults(report: &Report) -> impl Iterator<Item = &Finding> {
    report.items().iter().filter(|finding| matches!(finding.level, Level::Error | Level::Warning))
}

pub(crate) fn judge<'r>(faults: impl Iterator<Item = &'r Finding>) -> Judged {
    let mut why: Option<(u8, &Finding)> = None;
    for finding in faults {
        let weight = match finding.level {
            Level::Error if finding.rule == WRONG_KIND => 4,
            Level::Error if NOT_JOINED.contains(&finding.rule.as_str()) => 3,
            Level::Error => 2,
            _ => 1,
        };
        if why.is_none_or(|(most, _)| weight > most) {
            why = Some((weight, finding));
        }
    }
    let verdict = match why {
        None => Verdict::Fits,
        Some((1 | 2, _)) => Verdict::Mistake,
        Some(_) => Verdict::No,
    };
    Judged { verdict, why: why.map(|(_, finding)| finding.clone()) }
}

/// A new link of this type between two ports. A service can take each port on several sides.
pub(crate) fn new_links(type_: &str, d: &Value, a: &str, b: &str) -> Vec<Value> {
    let shape = d.text("shape");
    let link = |ports: Value| Value::Map([(shape.to_string(), Value::from(type_)), ("ports".to_string(), ports)].into_iter().collect());
    let list = |ports: &[&str]| Value::List(ports.iter().map(|port| Value::from(*port)).collect());
    let sides = |one: &str, other: &str| link(Value::Map([(one.to_string(), list(&[a])), (other.to_string(), list(&[b]))].into_iter().collect()));
    match d.map("sides").keys().collect::<Vec<_>>()[..] {
        [] => vec![link(list(&[a, b]))],
        [only] => vec![link(Value::Map([(only.clone(), list(&[a, b]))].into_iter().collect()))],
        // With more than two sides one stays empty, and the checker says so.
        [one, other, ..] => vec![sides(one, other), sides(other, one)],
    }
}

/// This link with one port more. A service can take it on several sides.
pub(crate) fn with_one_more(link: &Value, port: &str) -> Vec<Value> {
    let add = |sides: &[&str]| {
        let mut link = link.clone();
        let ports = sides.iter().try_fold(link.get_mut("ports")?, |at, side| at.get_mut(side))?;
        let Value::List(ports) = ports else { return None };
        ports.push(Value::from(port));
        Some(link)
    };
    match link.get("ports").and_then(Value::as_map) {
        Some(sides) => sides.keys().filter_map(|side| add(&[side])).collect(),
        None => add(&[]).into_iter().collect(),
    }
}

impl<'m> Question<'m> {
    pub(crate) fn new(model: &'m Model<'m>, project: &'m Value) -> Question<'m> {
        let mut outer = HashMap::new();
        for name in model.exposed.keys().filter(|name| !name.contains('/')) {
            outer.entry(behind(model, name).to_string()).or_insert(name.as_str());
        }
        let mut name = "new_link".to_string();
        while project.map("links").contains_key(&name) || model.links.contains_key(&name) {
            name.push('_');
        }
        Question {
            uses: model.port_uses(),
            types: types_of(&model.libraries, |d| d.text("kind") == "link").map(|(type_, (d, _))| (type_, d.as_ref())).collect(),
            apart: RefCell::default(),
            model,
            project,
            outer,
            name,
        }
    }

    /// How a link of the project names this port. The error says why it cannot.
    pub(crate) fn end(&self, port: &str) -> Result<End, String> {
        let inside = behind(self.model, port).to_string();
        let reference = if !port.contains('/') { Some(port) } else { self.outer.get(&inside).copied() };
        match reference {
            Some(reference) => Ok(End { reference: reference.to_string(), inside }),
            None => Err(format!("{port} is inside {}, which does not hand it on", port.split('/').next().unwrap_or(port))),
        }
    }

    /// All that the checker says about this link, if it is the last one of the project.
    pub(crate) fn check(&self, path: &str, link: &Value, uses: &Used) -> Report {
        let mut report = Report::new();
        if let Some(built) = self.model.build_link("", path, link, &self.model.libraries, &mut report) {
            self.model.check_one_link(path, &built, uses, &mut report);
        }
        report
    }

    fn type_of_port(&self, port: &str) -> &str {
        let (part, port) = split_port(port);
        self.model.parts.get(part).and_then(|part| part.ports.get(port)).map_or("", |port| port.text("type"))
    }

    fn medium(&self, port: &str) -> &str {
        self.model.checker.port_type(self.type_of_port(port)).map_or("", |type_| type_.text("medium"))
    }

    pub(crate) fn uses_without(&self, path: &str) -> Used<'_> {
        self.uses.iter().filter(|(_, link)| **link != path).map(|(port, link)| (*port, *link)).collect()
    }

    /// The sentence for a person. The name of the link that does not exist must not be in it.
    pub(crate) fn sentence(&self, why: &Finding, ends: &[&End]) -> String {
        let taken = |end: &&&End| self.uses.get(&split_port(end.inside.as_str())).map(|link| format!("{} is already on {link}", end.reference));
        match ends.iter().find_map(|end| taken(&end)) {
            Some(sentence) if why.rule == TAKEN => sentence,
            _ => why.message.clone(),
        }
    }

    /// Can a new link join these two ports, and which type of link?
    pub(crate) fn new_link(&self, a: &End, b: &End) -> (Verdict, Vec<String>, Option<String>) {
        let mut found: Vec<((Verdict, bool, bool), usize, Judged)> = Vec::new();
        for (n, (type_, d)) in self.types.iter().enumerate() {
            let key = (n, self.type_of_port(&b.inside).to_string());
            if self.apart.borrow().contains(&key) {
                continue;
            }
            let all = new_links(type_, d, &a.reference, &b.reference);
            let best = all.iter().map(|link| judge(faults(&self.check(&self.name, link, &self.uses)))).min_by_key(|judged| judged.verdict);
            let Some(judged) = best else { continue };
            if judged.why.as_ref().is_some_and(|why| why.rule == WRONG_KIND) {
                self.apart.borrow_mut().insert(key);
                continue;
            }
            let is_usual = d.strings("usual_for").iter().any(|medium| [&a.inside, &b.inside].iter().any(|port| self.medium(port) == *medium));
            found.push(((judged.verdict, !is_usual, d.flag("tight_chain")), n, judged));
        }
        found.sort_by_key(|(order, n, _)| (*order, *n));
        let Some((_, _, best)) = found.first() else {
            let text = format!("{} is {}, {} is {}. No link joins both", a.reference, self.type_of_port(&a.inside), b.reference, self.type_of_port(&b.inside));
            return (Verdict::No, Vec::new(), Some(text));
        };
        let types = found.iter().filter(|(_, _, judged)| judged.verdict != Verdict::No).map(|(_, n, _)| self.types[*n].0.clone()).collect();
        (best.verdict, types, best.why.as_ref().map(|why| self.sentence(why, &[a, b])))
    }

    /// Can this port join a link that is there? Only what is new counts: the link may have mistakes already.
    pub(crate) fn on_link(&self, a: &End, path: &str) -> (Verdict, Vec<String>, Option<String>) {
        let no = |text: String| (Verdict::No, Vec::new(), Some(text));
        if let Some((assembly, _)) = path.split_once('/') {
            return no(format!("{path} is inside {assembly}. A project cannot add a port to it"));
        }
        let (Some(link), Some(written)) = (self.model.links.get(path), self.project.map("links").get(path)) else {
            return no(format!("{path} has a mistake of its own. Repair it first"));
        };
        if link.ends.iter().any(|end| (end.part.as_str(), end.port.as_str()) == split_port(&a.inside)) {
            return no(format!("{} is already on {path}", a.reference));
        }
        let uses = self.uses_without(path);
        let before = self.check(path, written, &uses);
        let mut known: HashMap<String, usize> = HashMap::new();
        for finding in faults(&before) {
            *known.entry(finding.to_string()).or_default() += 1;
        }
        let judged = with_one_more(written, &a.reference).into_iter().map(|link| {
            let (after, mut known) = (self.check(path, &link, &uses), known.clone());
            let is_new = |finding: &&Finding| match known.get_mut(&finding.to_string()) {
                Some(count) if *count > 0 => {
                    *count -= 1;
                    false
                }
                _ => true,
            };
            judge(faults(&after).filter(is_new))
        });
        let Some(best) = judged.min_by_key(|judged| judged.verdict) else {
            return no(format!("{path} has a mistake of its own. Repair it first"));
        };
        let types = if best.verdict == Verdict::No { Vec::new() } else { vec![written.text(link.shape).to_string()] };
        (best.verdict, types, best.why.as_ref().map(|why| self.sentence(why, &[a])))
    }

    fn ends(&self, drawing: &Drawing, from: &str, a: &End) -> Vec<PossibleEnd> {
        let mut out = Vec::new();
        let mut add = |kind: &'static str, path: String, (verdict, types, text): (Verdict, Vec<String>, Option<String>)| {
            out.push(PossibleEnd { on: Thing { kind, path }, verdict, types, text });
        };
        for path in drawing.parts.keys() {
            let of_part = self.model.parts.get(path).into_iter().flat_map(|part| part.ports.keys());
            for port in of_part.chain(self.model.assemblies.get(path).into_iter().flatten()) {
                let name = format!("{path}.{port}");
                if name == from {
                    continue;
                }
                let is = match self.end(&name) {
                    Err(why) => (Verdict::No, Vec::new(), Some(why)),
                    Ok(b) if b.inside == a.inside => (Verdict::No, Vec::new(), Some(format!("{name} and {from} are the same port"))),
                    Ok(b) => self.new_link(a, &b),
                };
                add("port", name, is);
            }
        }
        for (path, _) in drawing.links.iter().filter(|(_, link)| link.shape != "cable") {
            add("link", path.clone(), self.on_link(a, path));
        }
        out
    }
}

/// The port of a part that this name means. An assembly hands on a port of a part inside it.
pub(crate) fn behind<'n>(model: &'n Model, mut port: &'n str) -> &'n str {
    // Each step leads one assembly further inside, so this ends.
    while let Some(inside) = model.exposed.get(port) {
        port = inside;
    }
    port
}

/// Is there such a port, on a part or handed on by an assembly?
pub(crate) fn port_exists(model: &Model, name: &str) -> Result<(), Refused> {
    let (part, port) = split_port(name);
    let no = |text: String| Err(Refused::new("no-such-thing", text));
    if let Some(copies) = model.groups.get(part) {
        return no(format!("{part} has several copies. Ask for one of them, for example {}.{port}", copies.first().map_or("", String::as_str)));
    }
    let has = match (model.parts.get(part), model.assemblies.get(part)) {
        (Some(found), _) => found.ports.contains_key(port),
        (None, Some(ports)) => ports.iter().any(|name| name == port),
        (None, None) => return no(format!("there is no part '{part}'")),
    };
    if has { Ok(()) } else { no(format!("{part} has no port '{port}'")) }
}

impl Checker {
    /// Where may a link from the port `from` end, in the project in `path`? As `fits-1`.
    ///
    /// `without` is a link that counts as taken away, for the question where its other end can go.
    /// Returns the answer and whether it is one. The outer error is a plain sentence: there is no project.
    pub fn fits_answer(&mut self, path: &Path, from: &str, without: Option<&str>) -> Result<(String, bool), String> {
        let path = self.project_file(path)?;
        let held = self.hold(&path);
        let result = self.fits_of(&path, &held.files, from, without);
        self.release(&held);
        result.map(|result| match result {
            Ok(text) => (text, true),
            Err(refused) => (answer(Err::<(), _>(refused)), false),
        })
    }

    fn fits_of(&mut self, path: &Path, files: &Json, from: &str, without: Option<&str>) -> Result<Result<String, Refused>, String> {
        let mut project = match self.project_in(path)? {
            Ok(project) => project,
            Err(refused) => return Ok(Err(refused)),
        };
        // They change nothing about the project as it is written.
        if let Some(all) = project.as_map_mut() {
            all.retain(|key, _| !matches!(key.as_str(), "variants" | "scenarios"));
        }
        if let Some(link) = without {
            let is_there = project.get_mut("links").and_then(Value::as_map_mut).and_then(|links| links.shift_remove(link)).is_some();
            if !is_there {
                return Ok(Err(match link.split_once('/') {
                    Some((assembly, _)) => Refused::new("inside-an-assembly", format!("{link} is inside {assembly}, so a project cannot take it away")),
                    None => Refused::new("no-such-thing", format!("there is no link '{link}'")),
                }));
            }
        }
        let mut report = Report::new();
        let Some((mut model, _)) = self.check_project(path, &project, true, &mut report) else {
            let why = report.errors().next().map_or("it cannot be written out", |finding| finding.message.as_str());
            return Ok(Err(Refused::new("unreadable", format!("the system cannot be worked out: {why}"))));
        };
        let drawing = model.drawing.take().unwrap_or_default();
        if let Err(refused) = port_exists(&model, from) {
            return Ok(Err(refused));
        }
        let question = Question::new(&model, &project);
        let a = match question.end(from) {
            Ok(end) => end,
            Err(why) => return Ok(Err(Refused::new("inside-an-assembly", why))),
        };
        let ends = question.ends(&drawing, from, &a);
        let named: HashSet<&str> = ends.iter().flat_map(|end| &end.types).map(String::as_str).collect();
        let link_types = question.types.iter().filter(|(type_, _)| named.contains(type_.as_str()));
        let link_types = link_types.map(|(type_, d)| LinkType { r#type: type_, name: d.text("name"), shape: d.text("shape") }).collect();
        let fits = Fits { form: "fits-1", from: Thing { kind: "port", path: from.to_string() }, files, link_types, ends };
        Ok(Ok(answer(Ok(fits))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checker::Places;
    use crate::place::At;
    use crate::place::Thing as Place;
    use crate::work::Budget;
    use std::path::PathBuf;

    fn repository() -> PathBuf {
        crate::checker::resolve(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
    }

    /// The projects of the prepared examples of the app, and the one with a library of its own.
    fn projects() -> Vec<PathBuf> {
        let mut out = vec![repository().join("examples/outside-library/project.yaml")];
        for entry in std::fs::read_dir(repository().join("app/fixtures")).unwrap() {
            let view: Json = serde_json::from_slice(&std::fs::read(entry.unwrap().path().join("view.json")).unwrap()).unwrap();
            let path = repository().join(view["project"]["file"].as_str().unwrap());
            out.push(if path.is_dir() { path.join("project.yaml") } else { path });
        }
        out.sort();
        assert!(out.len() >= 17);
        out
    }

    /// Rules that a whole check has and `check_one_link` does not ask. None today.
    const NOT_ASKED: [&str; 0] = [];

    /// One link of the question, and what the checker says about it at the link and at the ports that are new on it.
    struct Tried {
        /// The name of a link that is there. Nothing for a new one.
        there: Option<String>,
        link: Value,
        ports: Vec<String>,
        findings: Vec<String>,
    }

    fn sorted(mut lines: Vec<String>) -> Vec<String> {
        lines.sort();
        lines
    }

    fn places(model: &Model, name: &str, ports: &[String]) -> Vec<At> {
        let of_port = |port: &String| {
            let (part, port) = split_port(behind(model, port));
            model.at.thing(Place::Port(part, port))
        };
        std::iter::once(model.at.thing(Place::Link(name))).chain(ports.iter().map(of_port)).collect()
    }

    /// All questions about one project, in rounds. In one round no port and no link comes twice, so that all of it can stand
    /// in one copy of the project.
    fn rounds(question: &Question, drawing: &Drawing, pairs: &mut usize) -> Vec<Vec<Tried>> {
        let model = question.model;
        let is_free = |port: &str| {
            let (part, name) = split_port(port);
            let port = model.parts.get(part).and_then(|part| part.ports.get(name));
            port.is_some_and(|port| model.type_of(port).text("class") == "air" || !question.uses.contains_key(&(part, name)))
        };
        let mut free = Vec::new();
        for part in drawing.parts.keys() {
            let ports = model.parts.get(part).into_iter().flat_map(|part| part.ports.keys());
            for port in ports.chain(model.assemblies.get(part).into_iter().flatten()) {
                // A port that is handed on has two names, and only the outer one counts here.
                let name = format!("{part}.{port}");
                free.extend(question.end(&name).ok().filter(|end| end.reference == name && is_free(&end.inside)));
            }
        }
        let mut out: HashMap<(usize, usize, usize), Vec<Tried>> = HashMap::new();
        let mut add = |round, name: &str, there: Option<&str>, link: Value, ends: &[&End], uses: &Used| {
            let ports: Vec<String> = ends.iter().map(|end| end.reference.clone()).collect();
            let (report, places) = (question.check(name, &link, uses), places(model, name, &ports));
            let findings = sorted(faults(&report).filter(|f| places.contains(&f.at)).map(ToString::to_string).collect());
            out.entry(round).or_default().push(Tried { there: there.map(str::to_string), link, ports, findings });
        };
        let size = free.len() + free.len() % 2;
        for (i, a) in free.iter().enumerate() {
            for (j, b) in free.iter().enumerate().skip(i + 1) {
                *pairs += 1;
                // As the rounds of a tournament.
                let round = if j == size - 1 { (2 * i) % (size - 1) } else { (i + j) % (size - 1) };
                let all = question.types.iter().flat_map(|(type_, d)| new_links(type_, d, &a.reference, &b.reference));
                // Two links between parts that pass frames on would close a circle, so each of them is written alone.
                let passes = |end: &End| model.parts.get(split_port(&end.inside).0).is_some_and(|part| !part.def.strings("one_network").is_empty());
                let alone = passes(a) && passes(b);
                for (n, link) in all.enumerate() {
                    let place = if alone { (2 + i, j, n) } else { (0, round, n) };
                    add(place, &question.name, None, link, &[a, b], &question.uses);
                }
                // The answer itself follows from the same reports.
                let (verdict, types, text) = question.new_link(a, b);
                assert_eq!(verdict == Verdict::No, types.is_empty());
                assert_eq!(verdict == Verdict::Fits, text.is_none());
                assert!(!text.unwrap_or_default().contains(&question.name));
            }
        }
        let shared: Vec<&String> = model.links.iter().filter(|(path, link)| link.shape != "cable" && !path.contains('/')).map(|(path, _)| path).collect();
        for (i, port) in free.iter().enumerate() {
            for (j, path) in shared.iter().enumerate() {
                let is_on_it = model.links[*path].ends.iter().any(|end| format!("{}.{}", end.part, end.port) == port.inside);
                let uses = question.uses_without(path);
                let round = (i + j) % free.len().max(shared.len());
                for (n, link) in with_one_more(&question.project.map("links")[*path], &port.reference).into_iter().enumerate().filter(|_| !is_on_it) {
                    add((1, round, n), path, Some(path), link, &[port], &uses);
                }
            }
        }
        out.into_values().collect()
    }

    /// Each pair of free ports of each example with each type of link, and each free port on each link that is there:
    /// the answer against the check of a project in which the link is written.
    #[test]
    fn the_same_findings_as_with_the_link_in_the_file() {
        let (mut pairs, mut links, mut there) = (0, 0, 0);
        let mut different = Vec::new();
        for path in projects() {
            let mut checker = Checker::new(Places { root: repository(), core: repository().join("library"), sources: None });
            let Some(mut project) = checker.read(&path, &mut Report::new()).map(|(data, _)| data) else { continue };
            project.as_map_mut().unwrap().retain(|key, _| key != "variants" && key != "scenarios");
            let rounds = {
                let mut first = Report::new();
                let Some((mut model, _)) = checker.check_project(&path, &project, true, &mut first) else { continue };
                let drawing = model.drawing.take().unwrap();
                let all = |model: &Model| {
                    let mut report = Report::new();
                    model.checker.work.restart(Budget::Project);
                    model.check(&mut report);
                    report.items().iter().map(ToString::to_string).collect::<Vec<_>>()
                };
                let before = all(&model);
                let rounds = rounds(&Question::new(&model, &project), &drawing, &mut pairs);
                // The questions leave the system as it was.
                assert_eq!(all(&model), before);
                rounds
            };
            for round in rounds {
                let mut changed = project.clone();
                let written = changed.as_map_mut().unwrap().entry("links".to_string()).or_insert_with(Value::new_map).as_map_mut().unwrap();
                let name = |n: usize, tried: &Tried| tried.there.clone().unwrap_or(format!("tried{n}x"));
                written.extend(round.iter().enumerate().map(|(n, tried)| (name(n, tried), tried.link.clone())));
                let mut report = Report::new();
                let (model, _) = checker.check_project(&path, &changed, false, &mut report).expect("a model");
                let mut by_place: HashMap<&At, Vec<&Finding>> = HashMap::new();
                for finding in faults(&report).filter(|f| !NOT_ASKED.contains(&f.rule.as_str())) {
                    by_place.entry(&finding.at).or_default().push(finding);
                }
                for (n, tried) in round.iter().enumerate() {
                    if tried.there.is_some() {
                        there += 1
                    } else {
                        links += 1
                    }
                    let name = name(n, tried);
                    let places = places(&model, &name, &tried.ports);
                    let found = places.iter().flat_map(|at| by_place.get(at).into_iter().flatten());
                    let is = sorted(found.map(|f| if tried.there.is_some() { f.to_string() } else { f.to_string().replace(&name, "new_link") }).collect());
                    if is != tried.findings {
                        different.push(format!("{}: {} {:?}\n  in the file: {is:?}\n  fits: {:?}", path.display(), name, tried.ports, tried.findings));
                    }
                }
            }
        }
        println!("{pairs} pairs of free ports; {links} new links and {there} links with one port more written into a file; {} different", different.len());
        assert!(different.is_empty(), "{} differ:\n{}", different.len(), different.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
        assert!(pairs > 5000 && there > 500, "only {pairs} pairs and {there}");
    }
}
