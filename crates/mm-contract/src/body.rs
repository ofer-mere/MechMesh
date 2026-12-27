//! Bodies and their written paths, as plain data. Who follows them is `mm-world`.

use crate::{Whole, strict};
use mm_types::Time;
use serde::{Deserialize, Serialize};

/// Where a body is and how it is turned.
///
/// Axes of the world: x east, y north, z up. Axes of a body: x forward, y left, z up. Whole nanometres, and whole billionths of a degree.
/// The turns are applied in the order yaw, pitch, roll. Positive yaw: to the left, seen from above. **Positive pitch: the nose goes down.**
/// Positive roll: the left side goes up. An angle may be more than a full circle: a path from 350 to 370 degrees turns by 20.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Pose {
    #[serde(rename = "east_nm")]
    pub east: Whole,
    #[serde(rename = "north_nm")]
    pub north: Whole,
    #[serde(rename = "up_nm")]
    pub up: Whole,
    #[serde(rename = "yaw_ndeg")]
    pub yaw: Whole,
    #[serde(rename = "pitch_ndeg")]
    pub pitch: Whole,
    #[serde(rename = "roll_ndeg")]
    pub roll: Whole,
}

impl Pose {
    /// `place`: east, north, up. `turned`: yaw, pitch, roll.
    pub fn new(place: [Whole; 3], turned: [Whole; 3]) -> Pose {
        let ([east, north, up], [yaw, pitch, roll]) = (place, turned);
        Pose { east, north, up, yaw, pitch, roll }
    }
}

/// One body of the project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct BodySpec {
    /// The full name.
    pub name: String,
    /// The full name of the body that carries it. Then `place` counts from that body and turns with it. No circles: the checker refuses them.
    #[serde(default, deserialize_with = "strict::given", skip_serializing_if = "Option::is_none")]
    pub attached_to: Option<String>,
    /// Where it is, if it does not move. For a body with a path: only what the project says, and nobody uses it.
    pub place: Pose,
    pub moves: Moves,
}

impl BodySpec {
    /// A body that stands still and is attached to nothing.
    pub fn new(name: impl Into<String>, place: Pose) -> BodySpec {
        BodySpec { name: name.into(), attached_to: None, place, moves: Moves::Fixed }
    }
}

/// What moves a body. MechMesh has no motion model: a place is written down, or an outside program says it (a later case).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum Moves {
    Fixed,
    /// `by`: the full name of the part that names the path. `points`: at least one, times rising.
    Path {
        by: String,
        points: Vec<PathPoint>,
    },
}

/// One line of a written path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct PathPoint {
    #[serde(rename = "at_ns")]
    pub at: Time,
    pub pose: Pose,
}

impl PathPoint {
    pub fn new(at: Time, pose: Pose) -> PathPoint {
        PathPoint { at, pose }
    }
}
