//! `place`: where the boxes sit in the drawing. Only the layout file changes.

use super::names::{Spot, boxes, spot, steps};
use super::scene::Scene;
use super::{Kind, Plan, Refusal, Stop, Thing};
use mm_format::edit::Change;
use mm_types::Value;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::Number;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Place {
    places: Option<Vec<OnePlace>>,
    forget: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OnePlace {
    on: Thing,
    at: [Number; 2],
}

/// The keys of the layout file that hold places.
const GROUPS: [&str; 2] = ["components", "links"];

fn number(n: &Number) -> Result<Value, Stop> {
    let text = n.to_string();
    let decimal = text.parse::<Decimal>().or_else(|_| Decimal::from_scientific(&text));
    let number = decimal.map_err(|_| Stop::Failed(format!("{text} is no place in a drawing")))?.normalize();
    Ok(number.to_string().parse::<i128>().map_or(Value::Dec(number), Value::Int))
}

impl Place {
    pub(super) fn plan(&self, scene: &mut Scene) -> Result<Plan, Stop> {
        match (&self.places, self.forget) {
            (Some(places), None) if !places.is_empty() => move_boxes(places, scene),
            (None, Some(true)) => {
                let note = scene.give_up_layout()?;
                let layout = &scene.layout()?.data;
                let gone = GROUPS.iter().filter(|group| layout.has(group)).map(|group| Change::Remove { at: steps(&[group]) });
                Ok(Plan { title: "Arrange again".to_string(), layout: gone.collect(), notes: note.into_iter().collect(), ..Plan::default() })
            }
            _ => Err(Stop::Failed("'place' has either 'places' with at least one place, or 'forget': true".to_string())),
        }
    }
}

fn move_boxes(places: &[OnePlace], scene: &Scene) -> Result<Plan, Stop> {
    let project = &scene.project.data;
    let mut layout = Vec::new();
    for OnePlace { on, at: [x, y] } in places {
        let group = match (on.kind, spot(project, on)?) {
            (Kind::Part, Spot::Inside { name, .. }) | (Kind::Link, Spot::Inside { name, .. }) => {
                return Err(Refusal::new("inside-an-assembly", format!("'{}' is inside {name}. The app arranges what is inside an assembly", on.path)).into());
            }
            (Kind::Part, _) if !boxes(project).contains(&on.path) => {
                let text = format!("'{0}' has several copies, and each one has a box of its own. Take one of them, for example '{0}1'", on.path);
                return Err(Refusal::new("no-such-thing", text).into());
            }
            (Kind::Part, _) => "components",
            (Kind::Link, _) => "links",
            (kind, _) => return Err(Refusal::new("no-such-thing", format!("a {} has no box in the drawing. Only parts and links have a place", kind.as_str())).into()),
        };
        let place = Value::List(vec![number(x)?, number(y)?]);
        layout.push(Change::Put { at: steps(&[group, &on.path, "at"]), value: place });
    }
    let title = if let [one] = places { format!("Move {}", one.on.path) } else { format!("Move {} boxes", places.len()) };
    Ok(Plan { title, layout, ..Plan::default() })
}
