//! `add-part` and `add-body`.

use super::names::{check_name, definition, new_name, no_such, no_such_type, steps};
use super::scene::Scene;
use super::{Kind, Plan, Refusal, Stop};
use mm_format::edit::Change;
use mm_types::{Map, Value};
use serde::Deserialize;

/// The type of a part that no library describes.
const UNKNOWN: &str = "unknown";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AddPart {
    r#type: String,
    name: Option<String>,
    body: Option<String>,
}

/// Can a part have this type?
pub(super) fn check_part_type(scene: &mut Scene, type_: &str) -> Result<(), Stop> {
    if type_ == UNKNOWN {
        let why = "a part of unknown type needs a list of its ports, 'has_ports'. Write it in a text editor";
        return Err(Refusal::new("cannot-set", why).into());
    }
    let no = |why: &str| Err(Refusal::new("no-such-thing", format!("{type_} {why}")));
    Ok(scene.system(|model, _, project| match definition(model, type_) {
        None => Err(no_such_type(model, project, "part type", type_)),
        Some(d) if d.text("kind") == "link" => no("is a type of link, not of a part"),
        Some(d) if d.flag("base_only") => no("is only a base for other definitions. It cannot be placed"),
        Some(_) => Ok(()),
    })??)
}

impl AddPart {
    pub(super) fn plan(&self, scene: &mut Scene) -> Result<Plan, Stop> {
        if let Some(name) = &self.name {
            check_name(&scene.project.data, Kind::Part, name)?;
        }
        if let Some(body) = self.body.as_ref().filter(|body| !scene.project.data.map("bodies").contains_key(*body)) {
            return Err(no_such("body", body).into());
        }
        check_part_type(scene, &self.r#type)?;
        let id = self.r#type.split_once('/').map_or("", |(_, id)| id);
        let name = new_name(&scene.project.data, Kind::Part, self.name.as_deref(), id)?;
        let mut part = Map::new();
        part.insert("type".to_string(), Value::from(self.r#type.as_str()));
        part.extend(self.body.as_ref().map(|body| ("body".to_string(), Value::from(body.as_str()))));
        let project = vec![Change::Put { at: steps(&["components", &name]), value: Value::Map(part) }];
        Ok(Plan { title: format!("Add {name}"), names: vec![name], project, ..Plan::default() })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AddBody {
    name: Option<String>,
}

impl AddBody {
    pub(super) fn plan(&self, scene: &mut Scene) -> Result<Plan, Stop> {
        let name = new_name(&scene.project.data, Kind::Body, self.name.as_deref(), "body")?;
        let body = Value::Map(Map::from_iter([("motion".to_string(), Value::from("fixed"))]));
        let project = vec![Change::Put { at: steps(&["bodies", &name]), value: body }];
        Ok(Plan { title: format!("Add {name}"), names: vec![name], project, ..Plan::default() })
    }
}
