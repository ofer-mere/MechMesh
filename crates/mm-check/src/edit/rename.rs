//! `rename`: the thing, and every place that names it.

use super::names::{check_name, copies, entry, is_taken, steps};
use super::scene::Scene;
use super::uses::{InFile, words};
use super::{Kind, Plan, Refusal, Stop, Thing};
use mm_format::edit::Change;
use mm_types::Value;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rename {
    on: Thing,
    name: String,
}

const NEW_LUCK: &str = "A run gives another recording now: luck and order follow from the names.";

impl Rename {
    pub(super) fn plan(&self, scene: &mut Scene) -> Result<Plan, Stop> {
        let Thing { kind, path } = &self.on;
        let title = |old: &str| format!("Rename {old} to {}", self.name);
        if *kind == Kind::Project {
            return self.project(scene);
        }
        let project = &scene.project.data;
        let own = entry(project, &self.on, "rename")?;
        if *kind == Kind::Port {
            return Err(Refusal::new("cannot-set", format!("the name of {path} comes from the type of the part. It cannot be changed here")).into());
        }
        check_name(project, *kind, &self.name)?;
        let old = words(project, *kind, path);
        let count = copies(project, path).len();
        let new: Vec<String> = std::iter::once(self.name.clone()).chain((1..=count).map(|n| format!("{}{n}", self.name))).collect();
        if let Some(name) = new.iter().skip(1).find(|name| is_taken(project, *kind, name) && !old.contains(name)) {
            return Err(Refusal::new("name-taken", format!("the name '{name}' is in use, and one copy would get it")).into());
        }
        let new_name = |word: &str| old.iter().position(|name| name == word).map(|n| new[n].clone());

        let mut plan = Plan { title: title(path), ..Plan::default() };
        let mut kept = Vec::new();
        for one in scene.uses()? {
            let Some(change) = one.renamed(*kind, &new_name) else { continue };
            match one.file {
                InFile::Project => plan.project.push(change),
                InFile::Layout => plan.layout.push(change),
                InFile::Local => kept.push(one.written),
            }
        }
        plan.project.push(Change::RenameKey { at: own, name: self.name.clone() });
        // A key keeps its old name until everything below it is done.
        plan.project.sort_by_key(|change| std::cmp::Reverse(depth(change)));
        if !kept.is_empty() {
            plan.notes.push(format!("{} still names {}. It belongs to this PC and was not changed.", scene.local.name, kept.join(", ")));
        }
        plan.notes.extend(scene.what_was_not_changed(&old));
        plan.notes.push(NEW_LUCK.to_string());
        Ok(plan)
    }

    fn project(&self, scene: &Scene) -> Result<Plan, Stop> {
        let (at, value) = (steps(&["name"]), Value::from(self.name.as_str()));
        if !super::is_project_name(&self.name) {
            return Err(Refusal::new("bad-name", super::no_project_name(&self.name)).into());
        }
        let title = format!("Rename {} to {}", scene.project.data.text("name"), self.name);
        Ok(Plan { title, project: vec![Change::Put { at, value }], ..Plan::default() })
    }
}

fn depth(change: &Change) -> usize {
    match change {
        Change::Put { at, .. } | Change::Append { at, .. } | Change::Remove { at } | Change::RenameKey { at, .. } => at.len(),
    }
}
