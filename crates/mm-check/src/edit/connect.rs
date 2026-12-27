//! `connect`: a new link, or one more port on a link that is there. What fits is decided by the same functions as for
//! `mechmesh fits`.

use super::names::{Spot, check_name, entry, exists, new_name, no_such, no_such_type, spot, steps};
use super::scene::Scene;
use super::{Kind, Plan, Refusal, Stop, Thing};
use crate::fit::Used;
use crate::fits::{End, Judged, Question, Verdict, faults, judge, with_one_more};
use crate::model::Model;
use crate::report::Finding;
use crate::wiring::split_port;
use mm_format::Step;
use mm_format::edit::Change;
use mm_types::{Map, Value};
use serde::Deserialize;
use std::collections::HashSet;

/// So many ways to give the ports to the sides of a service are looked at.
const MOST_WAYS: usize = 256;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Connect {
    ports: Option<Vec<Thing>>,
    r#type: Option<String>,
    name: Option<String>,
    sides: Option<Vec<String>>,
    port: Option<Thing>,
    link: Option<Thing>,
    side: Option<String>,
}

fn does_not_fit(why: impl Into<String>) -> Refusal {
    Refusal::new("no-link-fits", why)
}

/// A port as a request names it, ready for the questions about links.
pub(super) struct Asked {
    /// As the link will name it. This can be all copies of a part.
    pub written: String,
    /// The same port, or the one of the first copy.
    pub end: End,
}

/// Can a link of the project name this port? The part must be there and hand it on.
pub(super) fn asked(model: &Model, question: &Question, on: &Thing) -> Result<Asked, Refusal> {
    if on.kind != Kind::Port {
        return Err(does_not_fit(format!("{} is no port. A link joins ports", on.path)));
    }
    exists(model, on)?;
    let (part, port) = split_port(&on.path);
    match model.groups.get(part).and_then(|copies| copies.first()) {
        Some(first) => {
            let end = question.end(&format!("{first}.{port}")).map_err(|why| Refusal::new("inside-an-assembly", why))?;
            Ok(Asked { written: on.path.clone(), end })
        }
        None => {
            let end = question.end(&on.path).map_err(|why| Refusal::new("inside-an-assembly", why))?;
            Ok(Asked { written: end.reference.clone(), end })
        }
    }
}

/// The findings about `link` that it did not have before. `path` is its name.
pub(super) fn judge_new(question: &Question, path: &str, before: Option<&Value>, link: &Value, uses: &Used) -> Judged {
    let known: HashSet<String> = before.map(|before| faults(&question.check(path, before, uses)).map(Finding::to_string).collect()).unwrap_or_default();
    judge(faults(&question.check(path, link, uses)).filter(|finding| !known.contains(&finding.to_string())))
}

/// The note about a link that is made although something about it must be repaired.
pub(super) fn note(verdict: Verdict, why: Option<String>) -> Option<String> {
    why.filter(|_| verdict == Verdict::Mistake).map(|why| format!("{why}. `mechmesh check` reports it"))
}

/// All links of this type between these ports, still without a judgement. A service can take each port on several sides.
fn candidates(type_: &str, d: &Value, ports: &[&str], sides: Option<&[String]>) -> Vec<Value> {
    let link = |ports: Value| Value::Map(Map::from_iter([(d.text("shape").to_string(), Value::from(type_)), ("ports".to_string(), ports)]));
    let list = |ports: &[&str]| Value::List(ports.iter().map(|port| Value::from(*port)).collect());
    if d.text("shape") != "service" {
        return vec![link(list(ports))];
    }
    let empty = link(Value::Map(d.map("sides").keys().map(|side| (side.clone(), list(&[]))).collect()));
    let mut all = vec![empty];
    for (n, port) in ports.iter().enumerate() {
        all = all.iter().flat_map(|link| with_one_more(link, port)).collect();
        if let Some(side) = sides.and_then(|sides| sides.get(n)) {
            all.retain(|link| link.map("ports").get(side).is_some_and(|ports| ports.as_list().is_some_and(|ports| ports.iter().any(|one| one.as_str() == Some(port)))));
        }
        all.truncate(MOST_WAYS);
    }
    for link in &mut all {
        if let Some(Value::Map(sides)) = link.get_mut("ports") {
            sides.retain(|_, ports| ports.as_list().is_some_and(|ports| !ports.is_empty()));
        }
    }
    all
}

/// The best link of this type between these ports, and what is wrong with it.
fn best(question: &Question, type_: &str, ports: &[Asked], sides: Option<&[String]>) -> Option<(Value, Judged)> {
    let d = question.types.iter().find(|(name, _)| name == type_)?.1;
    let names: Vec<&str> = ports.iter().map(|port| port.written.as_str()).collect();
    let judged = candidates(type_, d, &names, sides).into_iter().map(|link| {
        let is = judge_new(question, &question.name, None, &link, &question.uses);
        (link, is)
    });
    judged.min_by_key(|(_, is)| is.verdict)
}

/// The same port cannot be twice on one link.
fn check_twice(ports: &[Asked]) -> Result<(), Refusal> {
    for (n, port) in ports.iter().enumerate() {
        if let Some(other) = ports[..n].iter().find(|other| other.end.inside == port.end.inside) {
            return Err(does_not_fit(format!("{} and {} are the same port", other.written, port.written)));
        }
    }
    Ok(())
}

impl Connect {
    pub(super) fn plan(&self, scene: &mut Scene) -> Result<Plan, Stop> {
        match (&self.ports, &self.port, &self.link) {
            (Some(ports), None, None) if ports.len() >= 2 && self.side.is_none() => self.new_link(ports, scene),
            (None, Some(port), Some(link)) if self.r#type.is_none() && self.name.is_none() && self.sides.is_none() => self.one_more(port, link, scene),
            _ => Err(Stop::Failed("'connect' has either 'ports' with two or more ports, or one 'port' and a 'link'".to_string())),
        }
    }

    fn new_link(&self, things: &[Thing], scene: &mut Scene) -> Result<Plan, Stop> {
        if self.sides.as_ref().is_some_and(|sides| sides.len() != things.len()) {
            return Err(Stop::Failed("'sides' has one side for each of the ports".to_string()));
        }
        if let Some(name) = &self.name {
            check_name(&scene.project.data, Kind::Link, name)?;
        }
        let (link, parts, notes) = scene.system(|model, _, project| -> Result<_, Refusal> {
            let question = Question::new(model, project);
            let ports = things.iter().map(|on| asked(model, &question, on)).collect::<Result<Vec<_>, _>>()?;
            check_twice(&ports)?;
            let type_ = self.type_for(model, project, &question, &ports)?;
            let is_service = question.types.iter().any(|(name, d)| *name == type_ && d.text("shape") == "service");
            if self.sides.is_some() && !is_service {
                return Err(does_not_fit(format!("{type_} is no service, so its ports have no sides")));
            }
            let Some((link, is)) = best(&question, &type_, &ports, self.sides.as_deref()) else {
                return Err(does_not_fit(format!("{type_} has no such side")));
            };
            let why = is.why.as_ref().map(|why| question.sentence(why, &ports.iter().map(|port| &port.end).collect::<Vec<_>>()));
            if is.verdict == Verdict::No {
                return Err(does_not_fit(why.unwrap_or_default()));
            }
            let parts: Vec<String> = ports.iter().take(2).map(|port| split_port(&port.written).0.to_string()).collect();
            Ok((link, parts, note(is.verdict, why)))
        })??;
        let name = new_name(&scene.project.data, Kind::Link, self.name.as_deref(), &parts.join("_"))?;
        let ends = things.iter().take(2).map(|on| split_port(&on.path).0).collect::<Vec<_>>().join(" and ");
        let project = vec![Change::Put { at: steps(&["links", &name]), value: link }];
        Ok(Plan { title: format!("Connect {ends}"), names: vec![name], notes: notes.into_iter().collect(), project, ..Plan::default() })
    }

    /// The type that was asked for, or the one that `fits` names first.
    fn type_for(&self, model: &Model, project: &Value, question: &Question, ports: &[Asked]) -> Result<String, Refusal> {
        let shape_of = |type_: &str| question.types.iter().find(|(name, _)| name == type_).map(|(_, d)| d.text("shape"));
        if let Some(type_) = &self.r#type {
            return match shape_of(type_) {
                None => Err(no_such_type(model, project, "type of link", type_)),
                Some("cable") if ports.len() > 2 => Err(does_not_fit("a cable joins two ports")),
                Some(_) => Ok(type_.clone()),
            };
        }
        if let [a, b] = ports {
            let (_, types, why) = question.new_link(&a.end, &b.end);
            return types.into_iter().next().ok_or_else(|| does_not_fit(why.unwrap_or_else(|| "no link joins these ports".to_string())));
        }
        // With more ports: the types that join the first one with any other, and then the best for all.
        let mut types: Vec<String> = Vec::new();
        let mut why = None;
        for other in &ports[1..] {
            let (_, more, no) = question.new_link(&ports[0].end, &other.end);
            why = why.or(no);
            types.extend(more.into_iter().filter(|type_| shape_of(type_) != Some("cable")));
        }
        let mut seen = HashSet::new();
        types.retain(|type_| seen.insert(type_.clone()));
        let judged = types.into_iter().filter_map(|type_| Some((best(question, &type_, ports, self.sides.as_deref())?.1.verdict, type_)));
        let found = judged.min_by_key(|(verdict, _)| *verdict).map(|(_, type_)| type_);
        found.ok_or_else(|| does_not_fit(why.unwrap_or_else(|| "no link joins all these ports. A cable joins two".to_string())))
    }

    fn one_more(&self, port: &Thing, on: &Thing, scene: &mut Scene) -> Result<Plan, Stop> {
        let at = link_entry(&scene.project.data, on)?;
        let link = on.path.as_str();
        let port_list = scene.system(|model, _, project| -> Result<_, Refusal> {
            let question = Question::new(model, project);
            let port = asked(model, &question, port)?;
            let written = project.map("links").get(link).ok_or_else(|| no_such("link", link))?;
            if written.has("cable") {
                return Err(does_not_fit(format!("{link} is a cable, and a cable joins two ports. Both are taken")));
            }
            let (verdict, _, why) = question.on_link(&port.end, link);
            let uses = question.uses_without(link);
            if self.side.is_none() && verdict == Verdict::No {
                return Err(does_not_fit(why.unwrap_or_default()));
            }
            let is_on = |link: &Value, side: &str| link.map("ports").get(side) != written.map("ports").get(side);
            let ways = with_one_more(written, &port.written).into_iter().filter(|link| self.side.as_deref().is_none_or(|side| is_on(link, side)));
            let judged = ways.map(|new| {
                let is = judge_new(&question, link, Some(written), &new, &uses);
                (new, is)
            });
            let Some((new, is)) = judged.min_by_key(|(_, is)| is.verdict) else {
                return Err(does_not_fit(format!("{link} has no side '{}'", self.side.as_deref().unwrap_or(""))));
            };
            let why = is.why.as_ref().map(|why| question.sentence(why, &[&port.end]));
            if is.verdict == Verdict::No {
                return Err(does_not_fit(why.unwrap_or_default()));
            }
            let side = new.map("ports").keys().find(|side| is_on(&new, side)).cloned();
            Ok((side, port.written, note(is.verdict, why)))
        })??;
        let (side, port, notes) = port_list;
        let list = [at, steps(&["ports"]), side.iter().map(|side| Step::from(side.as_str())).collect()].concat();
        let project = vec![Change::Append { at: list, value: Value::from(port.as_str()) }];
        Ok(Plan { title: format!("Connect {} to {link}", split_port(&port).0), notes: notes.into_iter().collect(), project, ..Plan::default() })
    }
}

/// The place of a link that an operation is about.
pub(super) fn link_entry(project: &Value, on: &Thing) -> Result<Vec<Step>, Refusal> {
    if on.kind != Kind::Link {
        return Err(no_such("link", &on.path));
    }
    entry(project, on, "change")
}

/// Which entry of the list of ports is this port? Written so, or another name for the same port.
pub(super) fn find_end(scene: &mut Scene, link: &Thing, port: &Thing) -> Result<(Vec<Step>, String), Stop> {
    let at = link_entry(&scene.project.data, link)?;
    let mut ends: Vec<(Vec<Step>, String)> = Vec::new();
    let ports = [&at[..], &steps(&["ports"])].concat();
    let facts = scene.project.data.map("links").get(&link.path).ok_or_else(|| no_such("link", &link.path))?;
    let mut add = |above: &[Step], list: &Value| {
        for (n, port) in list.as_list().unwrap_or(&[]).iter().enumerate() {
            ends.push(([above, &[Step::from(n)]].concat(), port.as_str().unwrap_or("").to_string()));
        }
    };
    match facts.get("ports") {
        Some(Value::Map(sides)) => sides.iter().for_each(|(side, list)| add(&[&ports[..], &[side.as_str().into()]].concat(), list)),
        Some(list) => add(&ports, list),
        None => {}
    }
    if let Some(found) = ends.iter().find(|(_, written)| *written == port.path) {
        return Ok(found.clone());
    }
    let found = scene.system(|model, _, _| {
        let is_same = |written: &str| crate::fits::behind(model, written) == crate::fits::behind(model, &port.path);
        ends.iter().find(|(_, written)| is_same(written)).cloned()
    })?;
    if let Some(found) = found {
        return Ok(found);
    }
    let name = split_port(&port.path).1;
    if let Ok(Spot::Copy { counted, .. }) = spot(&scene.project.data, port) {
        let all = format!("{counted}.{name}");
        if ends.iter().any(|(_, written)| *written == all) {
            let text = format!("{} hangs on the link through '{all}', which means all copies of {counted}. Take '{all}' to change all of them", port.path);
            return Err(Refusal::new("one-copy", text).into());
        }
    }
    Err(Refusal::new("no-such-thing", format!("{} is not on {}", port.path, link.path)).into())
}
