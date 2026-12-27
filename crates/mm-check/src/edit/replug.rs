//! `replug`: one end of a link moves to another port. The link keeps everything else.

use super::connect::{asked, find_end, judge_new, note};
use super::names::no_such;
use super::scene::{Scene, put, value_at};
use super::uses::{Fix, InFile};
use super::{Kind, Plan, Refusal, Stop, Thing};
use crate::fits::{Question, Verdict};
use crate::wiring::split_port;
use mm_format::Step;
use mm_format::edit::Change;
use mm_types::Value;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Replug {
    link: Thing,
    from: Thing,
    to: Thing,
}

impl Replug {
    pub(super) fn plan(&self, scene: &mut Scene) -> Result<Plan, Stop> {
        let link = self.link.path.as_str();
        let (at, old) = find_end(scene, &self.link, &self.from)?;
        let (new, note) = scene.system(|model, _, project| -> Result<_, Refusal> {
            let question = Question::new(model, project);
            let to = asked(model, &question, &self.to)?;
            if to.written == old {
                return Ok((to.written, None));
            }
            let written = project.map("links").get(link).ok_or_else(|| no_such("link", link))?;
            let mut other = project.clone();
            put(&mut other, &at, Value::from(to.written.as_str()));
            let new = other.map("links").get(link).ok_or_else(|| no_such("link", link))?;
            if model.links.get(link).is_some_and(|link| link.ends.iter().any(|end| (end.part.as_str(), end.port.as_str()) == split_port(&to.end.inside))) {
                return Err(Refusal::new("no-link-fits", format!("{} is already on {link}", to.written)));
            }
            // With more than two ends, a mistake between the others does not count.
            let has_others = !written.has("cable");
            let is = judge_new(&question, link, has_others.then_some(written), new, &question.uses_without(link));
            // The link itself is no reason for a port to be taken.
            let taken = question.uses.get(&split_port(&to.end.inside)).is_some_and(|on| *on != link);
            let why = is.why.as_ref().map(|why| if taken { question.sentence(why, &[&to.end]) } else { why.message.clone() });
            if is.verdict == Verdict::No {
                return Err(Refusal::new("no-link-fits", why.unwrap_or_default()));
            }
            Ok((to.written, note(is.verdict, why)))
        })??;
        let mut plan = Plan { title: format!("Plug {link} into {}", split_port(&new).0), notes: note.into_iter().collect(), ..Plan::default() };
        if new == old {
            return Ok(plan);
        }
        let direction = [Step::from("links"), link.into(), "from".into(), old.as_str().into()];
        if value_at(&scene.project.data, &direction).is_some() {
            plan.project.push(Change::RenameKey { at: direction.to_vec(), name: new.clone() });
        }
        plan.project.push(Change::Put { at, value: Value::from(new) });
        // What is about the port itself stays with the port. The user decides.
        let of_port = |text: &str| text == old || text.strip_prefix(&old).is_some_and(|rest| rest.starts_with('.'));
        let sender = format!("{link}.from.{old}.");
        for one in scene.uses()? {
            let is_about_it = matches!(one.fix, Fix::Cut(_)) && one.file == InFile::Project && one.at.first() != Some(&Step::from("links"));
            if is_about_it && (of_port(&one.written) || one.written.starts_with(&sender)) && one.names.iter().any(|named| named.kind != Kind::Body) {
                plan.notes.push(format!("Line {}: {}. It was not changed.", one.line(scene).line, one.text));
            }
        }
        Ok(plan)
    }
}
