//! MechMesh: the record of positions.
//!
//! It answers one question: where is this body at this moment? **MechMesh has no motion model.** A place was written down, or later an
//! outside program says it. Nothing here moves a body, and nobody who asks can change an answer.
//!
//! | Seam | Interface |
//! |---|---|
//! | Where a position comes from | [`PositionSource`]. Today [`Fixed`] and [`WrittenPath`] |
//!
//! Whoever reads cannot see which source it is, so a further one (an outside simulator, a network address, a topic) changes no reader. It gets one
//! more case of [`Moves`](mm_contract::Moves) and one more line in [`Bodies::new`].
//!
//! This crate gets text and never the name of a file: the checker reads files.

#![forbid(unsafe_code)]
// The signatures come first, the bodies later. This line goes away with the last `todo!`
#![allow(unused_variables, dead_code)]

mod path;
mod turn;

use mm_contract::{BodySpec, Pose, Value};
use mm_types::{Count, Time};
use std::collections::BTreeMap;
use std::fmt;

pub use path::{BadPath, LONGEST_LINE, LONGEST_PATH, WrittenPath, read_path};

/// A length in whole nanometres.
pub type Nanometres = Count;

/// Where one body is, at any moment.
///
/// **Asking never changes the answer:** the same moment gives the same pose, in every order and however often somebody asks. So it can be read
/// from several threads.
pub trait PositionSource: Send + Sync {
    /// Where the body is at `t`. A source that knows only what was already told says [`NotYet`] for a later moment. The two sources of today
    /// always know.
    fn pose(&self, t: Time) -> Result<Pose, NotYet>;

    /// The length of the way that the body went from 0 to `t`. None: this source does not know it.
    fn way(&self, t: Time) -> Option<Nanometres> {
        let _ = t;
        None
    }

    /// The moments at which its speed jumps, rising. Between two of them each value goes in a straight line, so whoever looks at all of them
    /// misses no largest and no smallest value. Asked once before the run, so a copy is cheap enough. Empty: there are none, or this source does not know them.
    fn corners(&self) -> Vec<Time> {
        vec![]
    }
}

/// The source does not know this moment yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotYet;

impl fmt::Display for NotYet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("nobody has said yet where this body is at this moment")
    }
}
impl std::error::Error for NotYet {}

/// Why there is no pose.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NoPose {
    /// The body, or one that carries it.
    NotYet(String),
    NoSuchBody(String),
}

impl fmt::Display for NoPose {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoPose::NotYet(body) => write!(f, "nobody has said yet where {body} is at this moment"),
            NoPose::NoSuchBody(body) => write!(f, "there is no body with the name {body}"),
        }
    }
}
impl std::error::Error for NoPose {}

/// A body that never moves. Its way is 0, and it has no corners.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fixed(pub Pose);

impl PositionSource for Fixed {
    fn pose(&self, t: Time) -> Result<Pose, NotYet> {
        todo!("milestone 3, the package of the positions")
    }

    fn way(&self, t: Time) -> Option<Nanometres> {
        todo!("milestone 3, the package of the positions")
    }
}

/// Every body of a project. The only way to a pose for everybody who reads: tests, the top view, later links on the air.
pub struct Bodies {
    /// By full name.
    sources: BTreeMap<String, Body>,
}

struct Body {
    source: Box<dyn PositionSource>,
    attached_to: Option<String>,
}

/// The bodies do not hold together: a name twice, a carrier that is not there, a circle of carriers, a bad path. The checker finds all of
/// these with a better sentence, so here it is a fault in MechMesh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadBodies(pub String);

impl fmt::Display for BadBodies {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for BadBodies {}

impl Bodies {
    /// From [`System::bodies`](mm_contract::System::bodies). The one place that knows which source belongs to which case of
    /// [`Moves`](mm_contract::Moves).
    pub fn new(bodies: &[BodySpec]) -> Result<Bodies, BadBodies> {
        todo!("milestone 3, the package of the positions")
    }

    /// The full names, sorted.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.sources.keys().map(String::as_str)
    }

    /// Where the body is in the world at `t`. A body that is attached is carried: its place turns with its carrier, in whole numbers only, so
    /// every PC gives the same nanometre.
    pub fn at(&self, name: &str, t: Time) -> Result<Pose, NoPose> {
        todo!("milestone 3, the package of the positions")
    }

    /// The moments at which the speed of any body jumps, sorted, each once. An attached body has the corners of its carrier too.
    pub fn corners(&self) -> Vec<Time> {
        todo!("milestone 3, the package of the positions")
    }

    /// One value for a test or a view: `east`, `north`, `height` in metres, `speed` in metres a second, `moved` in metres. The first three are
    /// exact, as [`Value::Decimal`]. `speed` and `moved` need a square root, so they are [`Value::Number`].
    ///
    /// `speed` is that of the piece of the path that begins at `t` or before it. For an attached body `speed` and `moved` are those of the
    /// body that carries it. Ok(None): this value is not known, because its source does not say it. A name that is none of these five gives
    /// None too: the checker has refused it before.
    pub fn value(&self, name: &str, value: &str, t: Time) -> Result<Option<Value>, NoPose> {
        todo!("milestone 3, the package of the positions")
    }
}
