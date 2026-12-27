use crate::{Nanometres, NotYet, PositionSource};
use mm_contract::{PathPoint, Pose};
use mm_types::Time;
use std::fmt;

/// The most lines of a path. A choice of MechMesh.
pub const LONGEST_PATH: usize = 100_000;

/// The most bytes of one line of a path file. A choice of MechMesh.
pub const LONGEST_LINE: usize = 1024;

/// A path that somebody wrote down: between two points a straight line at constant speed.
///
/// Before the first point the body stands at the first one, after the last one at the last one. Each value is
/// `p0 + (p1 - p0) * (t - t0) / (t1 - t0)` in 128-bit whole numbers, rounded down, from the two points and never from the last answer. Angles go
/// straight in numbers: from 350 to 370 degrees turns by 20, and from 350 to 10 turns back by 340.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrittenPath {
    points: Vec<PathPoint>,
    /// The moments of the points.
    corners: Vec<Time>,
    /// The length of the way up to each point.
    ways: Vec<Nanometres>,
}

/// What is wrong with a path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadPath {
    /// The line in the text, from 1. None: it concerns the whole text.
    pub line: Option<usize>,
    /// One sentence without the number of the line.
    pub why: String,
}

impl fmt::Display for BadPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.why),
            None => f.write_str(&self.why),
        }
    }
}
impl std::error::Error for BadPath {}

impl WrittenPath {
    /// Refuses no point at all, more than [`LONGEST_PATH`], and times that do not rise. Here `line` is the position of the point, from 1.
    pub fn new(points: Vec<PathPoint>) -> Result<WrittenPath, BadPath> {
        todo!("milestone 3, the package of the positions")
    }
}

impl PositionSource for WrittenPath {
    fn pose(&self, t: Time) -> Result<Pose, NotYet> {
        todo!("milestone 3, the package of the positions")
    }

    fn way(&self, t: Time) -> Option<Nanometres> {
        todo!("milestone 3, the package of the positions")
    }

    fn corners(&self) -> Vec<Time> {
        self.corners.clone()
    }
}

/// Reads the text of a path file, in the form that the setting `path` of `scripted-motion` describes. The checker uses this too, so there is one
/// reader. It refuses with the number of the line: a line longer than [`LONGEST_LINE`], a number that does not fit, times that do not rise,
/// too many lines.
pub fn read_path(text: &str) -> Result<Vec<PathPoint>, BadPath> {
    todo!("milestone 3, the package of the positions")
}
