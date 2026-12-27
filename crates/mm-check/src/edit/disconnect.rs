//! `disconnect`: a port leaves a bus, an air or a service.

use super::connect::find_end;
use super::scene::{Scene, value_at};
use super::set::emptied;
use super::{Plan, Refusal, Stop, Thing};
use crate::wiring::split_port;
use mm_format::Step;
use mm_format::edit::Change;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Disconnect {
    port: Thing,
    link: Thing,
}

impl Disconnect {
    pub(super) fn plan(&self, scene: &mut Scene) -> Result<Plan, Stop> {
        let link = self.link.path.as_str();
        let (at, port) = find_end(scene, &self.link, &self.port)?;
        let project = &scene.project.data;
        if project.map("links").get(link).is_some_and(|link| link.has("cable")) {
            return Err(Refusal::new("cable-needs-two", "a cable needs two ports. Plug this end elsewhere, or remove the cable").into());
        }
        let direction = |of: &str| [Step::from("links"), link.into(), "from".into(), of.into()].to_vec();
        let mut cuts = vec![at.clone()];
        if value_at(project, &direction(&port)).is_some() {
            cuts.push(direction(&port));
        }
        let mut all = scene.with_empty_parents(project, "project", cuts);
        if all.contains(&at) {
            let list = &at[..at.len() - 1];
            if value_at(project, list).and_then(|list| list.as_list()).is_some_and(|ports| ports.len() == 1) {
                return Err(Refusal::new("would-be-unreadable", format!("{} is the last port of {link}. Remove the link", self.port.path)).into());
            }
        } else if let Some([.., Step::Key(side)]) = all.iter().find(|cut| at.starts_with(cut)).map(Vec::as_slice) {
            // The side of a service went with its last port, so nothing is left that sends from there.
            if value_at(project, &direction(side)).is_some() {
                all.push(direction(side));
                all = scene.with_empty_parents(project, "project", all);
            }
        }
        let gone = all.iter().filter(|cut| **cut != at).map(|cut| emptied(&scene.project, cut)).collect();
        let project = all.into_iter().map(|at| Change::Remove { at }).collect();
        Ok(Plan { title: format!("Disconnect {} from {link}", split_port(&port).0), project, gone, ..Plan::default() })
    }
}
