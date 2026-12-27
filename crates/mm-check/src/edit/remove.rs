//! `remove`: things, and what cannot live without them.

use super::names::{entry, steps};
use super::scene::{Scene, value_at};
use super::set::emptied;
use super::uses::{Fix, InFile, Use, needs_the_body, words};
use super::{Kind, Plan, Refusal, Stop, Thing};
use crate::wiring::SHAPES;
use mm_format::Step;
use mm_format::edit::Change;
use mm_types::Value;
use serde::Deserialize;
use std::collections::HashSet;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Remove {
    things: Vec<Thing>,
    #[serde(default)]
    with_uses: bool,
}

/// What goes, worked out until nothing new is found.
struct Going {
    /// The things that were named, then the links that go with them.
    things: Vec<(Kind, Vec<String>, Vec<Step>)>,
    /// The places that name one of them, and stand outside of what was named.
    uses: Vec<Use>,
}

impl Going {
    fn new(project: &Value, all: &[Use], things: Vec<(Kind, Vec<String>, Vec<Step>)>) -> Going {
        let named: Vec<Vec<Step>> = things.iter().map(|(_, _, at)| at.clone()).collect();
        let mut going = Going { things, uses: Vec::new() };
        let mut tests: HashSet<Vec<Step>> = HashSet::new();
        loop {
            // A test that needs one that goes could never pass again, so it goes too.
            let needs_one = |one: &Use| one.needs.as_ref().is_some_and(|test| tests.contains(test));
            let is_meant = |one: &&Use| needs_one(one) || going.things.iter().any(|(kind, words, _)| one.names_one_of(*kind, words));
            let is_outside = |one: &&Use| one.file != InFile::Project || !named.iter().any(|at| one.at.starts_with(at));
            going.uses = all.iter().filter(is_meant).filter(is_outside).cloned().collect();
            let gone = going.uses.iter().filter_map(|one| if let Fix::Cut(at) = &one.fix { is_test(at).then(|| at.clone()) } else { None }).collect();
            if tests != gone {
                tests = gone;
                continue;
            }
            let ends: Vec<&String> = going.uses.iter().filter_map(|one| if let Fix::End(link) = &one.fix { Some(link) } else { None }).collect();
            let more = ends.iter().find(|link| !going.has_link(link) && !going.stays(project, link)).map(|link| link.to_string());
            match more {
                Some(link) => going.things.push((Kind::Link, vec![link.clone()], steps(&["links", &link]))),
                None => return going,
            }
        }
    }

    fn has_link(&self, link: &str) -> bool {
        self.things.iter().any(|(kind, words, _)| *kind == Kind::Link && words[0] == link)
    }

    /// Does this link stay when some of its ends go? A cable never does.
    fn stays(&self, project: &Value, link: &str) -> bool {
        let facts = project.map("links").get(link);
        let ends = self.uses.iter().filter(|one| one.fix == Fix::End(link.to_string())).count();
        let all: usize = match facts.and_then(|facts| facts.get("ports")) {
            Some(Value::List(ports)) => ports.len(),
            Some(Value::Map(sides)) => sides.values().map(|ports| ports.as_list().map_or(0, <[Value]>::len)).sum(),
            _ => 0,
        };
        !facts.is_some_and(|facts| facts.has(SHAPES[0])) && ends < all
    }
}

/// Does a test stand at this place?
fn is_test(at: &[Step]) -> bool {
    let is = |step: &Step, word: &str| matches!(step, Step::Key(key) if key == word);
    match at {
        [tests, _] => is(tests, "tests"),
        [scenarios, _, tests, _] => is(scenarios, "scenarios") && is(tests, "tests"),
        _ => false,
    }
}

impl Remove {
    pub(super) fn plan(&self, scene: &mut Scene) -> Result<Plan, Stop> {
        let project = &scene.project.data;
        if self.things.is_empty() {
            return Err(Stop::Failed("'remove' needs at least one thing".to_string()));
        }
        let mut things = Vec::new();
        for on in &self.things {
            let at = entry(project, on, "remove")?;
            let why = match on.kind {
                Kind::Port => format!("{} belongs to its part. Remove the part, or disconnect the port", on.path),
                Kind::Project => "a project cannot remove itself. Delete its folder".to_string(),
                _ => {
                    things.push((on.kind, words(project, on.kind, &on.path), at));
                    continue;
                }
            };
            return Err(Refusal::new("cannot-set", why).into());
        }
        let asked = things.len();
        let all = scene.uses()?;
        let going = Going::new(project, &all, things);
        // The box in the drawing belongs to the thing, so nobody is asked about it.
        let counts: Vec<&Use> = going.uses.iter().filter(|one| one.file != InFile::Layout).collect();
        let what = self.things.iter().map(|on| on.path.as_str()).collect::<Vec<_>>().join(", ");
        if !self.with_uses && !counts.is_empty() {
            let (verb, places) = (if self.things.len() == 1 { "is" } else { "are" }, if counts.len() == 1 { "place" } else { "places" });
            let uses = counts.iter().map(|one| one.use_line(scene)).collect();
            let refusal = Refusal::new("has-uses", format!("{what} {verb} used in {} {places}", counts.len()));
            return Err(Refusal { uses: Some(uses), ..refusal }.into());
        }

        let mut plan = Plan { title: format!("Remove {what}"), ..Plan::default() };
        let mut cuts: Vec<Vec<Step>> = going.things.iter().map(|(_, _, at)| at.clone()).collect();
        let mut layout_cuts = Vec::new();
        let mut kept = Vec::new();
        for one in &going.uses {
            match &one.fix {
                Fix::Keep => {
                    kept.push(one.written.as_str());
                    continue;
                }
                Fix::End(_) => cuts.push(one.at.clone()),
                Fix::Cut(at) if one.file == InFile::Layout => layout_cuts.push(at.clone()),
                Fix::Cut(at) => {
                    cuts.push(at.clone());
                    if one.names_one_of(Kind::Body, std::slice::from_ref(&one.written)) && matches!(at.last(), Some(Step::Key(key)) if key == "body" || key == "attached_to") {
                        plan.notes.extend(on_the_world(project, at));
                        for more in needs_the_body(project, at) {
                            let text = format!("{} of {} belongs to this body", more[more.len() - 1], more[more.len() - 2]);
                            plan.gone.push(super::Line { text, line: scene.project.line(&more), file: scene.project.name.clone() });
                            cuts.push(more);
                        }
                    }
                }
                Fix::Fixed(at) => plan.project.push(Change::Put { at: at.clone(), value: Value::from("fixed") }),
            }
            plan.gone.push(one.line(scene));
        }
        // A side of a service that loses all its ports also loses the values of its direction.
        let empty_sides = sides_that_go(project, &cuts);
        cuts.extend(empty_sides);

        let whole = |cuts: Vec<Vec<Step>>, data: &Value, schema: &str| {
            let mut cuts = cuts;
            cuts.sort_unstable_by_key(|at| super::scene::shown(at));
            cuts.dedup();
            scene.with_empty_parents(data, schema, cuts)
        };
        let known = cuts.clone();
        let cuts = whole(cuts, project, "project");
        plan.gone.extend(cuts.iter().filter(|at| !known.contains(at)).map(|at| emptied(&scene.project, at)));
        // What stands below something that goes needs no change of its own.
        plan.project.retain(|change| !matches!(change, Change::Put { at, .. } if cuts.iter().any(|cut| at.starts_with(cut))));
        plan.project.extend(cuts.into_iter().map(|at| Change::Remove { at }));
        if !layout_cuts.is_empty() {
            let layout = scene.layout()?;
            let known = layout_cuts.clone();
            let cuts = whole(layout_cuts, &layout.data, "helper-files");
            plan.gone.extend(cuts.iter().filter(|at| !known.contains(at)).map(|at| emptied(layout, at)));
            plan.layout = cuts.into_iter().map(|at| Change::Remove { at }).collect();
        }

        if !kept.is_empty() {
            plan.notes.push(format!("{} still names {}. It belongs to this PC and was not changed.", scene.local.name, kept.join(", ")));
        }
        let words: Vec<String> = going.things.iter().take(asked).flat_map(|(_, words, _)| words.clone()).collect();
        plan.notes.extend(scene.what_was_not_changed(&words));
        Ok(plan)
    }
}

/// The sentence about something that has a place on a body that goes.
fn on_the_world(project: &Value, key: &[Step]) -> Option<String> {
    let thing = &key[..key.len() - 1];
    let has_place = value_at(project, thing)?.has("at");
    has_place.then(|| format!("The place of {} counts from the world now.", thing[thing.len() - 1]))
}

fn sides_that_go(project: &Value, cuts: &[Vec<Step>]) -> Vec<Vec<Step>> {
    let mut out = Vec::new();
    for (link, facts) in project.map("links") {
        for (side, ports) in facts.map("ports") {
            let count = ports.as_list().map_or(0, <[Value]>::len);
            let at = steps(&["links", link, "ports", side]);
            let from = steps(&["links", link, "from", side]);
            if count > 0 && cuts.iter().filter(|cut| cut.len() == 5 && cut.starts_with(&at)).count() == count && value_at(project, &from).is_some() {
                out.push(from);
            }
        }
    }
    out
}
