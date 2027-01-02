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
mod path;
mod turn;

use mm_contract::{BodySpec, Moves, Pose, Value, Whole};
use mm_types::{Count, Decimal, Time};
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
    /// Its carrier is so far away that the place of the body needs more than 2^53 nanometres, about 9000 km.
    TooFar(String),
}

impl fmt::Display for NoPose {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoPose::NotYet(body) => write!(f, "nobody has said yet where {body} is at this moment"),
            NoPose::NoSuchBody(body) => write!(f, "there is no body with the name {body}"),
            NoPose::TooFar(body) => write!(f, "{body} is more than 9007 km from the origin, and that is too far"),
        }
    }
}
impl std::error::Error for NoPose {}

/// A body that never moves. Its way is 0, and it has no corners.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fixed(pub Pose);

impl PositionSource for Fixed {
    fn pose(&self, _: Time) -> Result<Pose, NotYet> {
        Ok(self.0)
    }

    fn way(&self, _: Time) -> Option<Nanometres> {
        Some(Count::ZERO)
    }
}

/// Every body of a project. The only way to a pose for everybody who reads: tests, the top view, later links on the air.
pub struct Bodies {
    /// By full name.
    sources: BTreeMap<String, Body>,
}

struct Body {
    source: Box<dyn PositionSource>,
    /// The corners of the source, which is asked for them once.
    corners: Vec<Time>,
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

/// The square of the length of the straight way between two places, in nanometres. Exact.
fn distance_squared(from: &Pose, to: &Pose) -> u128 {
    let square = |a: Whole, b: Whole| u128::from(a.get().abs_diff(b.get())).pow(2);
    square(from.east, to.east) + square(from.north, to.north) + square(from.up, to.up)
}

/// Nanometres in metres, exactly.
fn metres(n: Whole) -> Value {
    Value::Decimal(Decimal::new(n.get(), 9).into())
}

/// The source of a body. The one place that knows which source belongs to which case of [`Moves`].
fn source(body: &BodySpec) -> Result<Box<dyn PositionSource>, String> {
    match &body.moves {
        Moves::Fixed => Ok(Box::new(Fixed(body.place))),
        Moves::Path { points, .. } => Ok(Box::new(WrittenPath::new(points.clone()).map_err(|bad| format!("its path: {bad}"))?)),
        other => Err(format!("this version cannot move a body by {other:?}")),
    }
}

impl Bodies {
    /// From [`System::bodies`](mm_contract::System::bodies).
    pub fn new(bodies: &[BodySpec]) -> Result<Bodies, BadBodies> {
        let mut sources = BTreeMap::new();
        for spec in bodies {
            let bad = |why| BadBodies(format!("the body {}: {why}", spec.name));
            let source = source(spec).map_err(bad)?;
            let body = Body { corners: source.corners(), source, attached_to: spec.attached_to.clone() };
            if sources.insert(spec.name.clone(), body).is_some() {
                return Err(bad("this name is there twice".into()));
            }
        }
        let bodies = Bodies { sources };
        for name in bodies.names() {
            bodies.check_carriers(name).map_err(|why| BadBodies(format!("the body {name}: {why}")))?;
        }
        Ok(bodies)
    }

    /// Each body has a last carrier, which nobody carries.
    fn check_carriers(&self, name: &str) -> Result<(), String> {
        let mut body = &self.sources[name];
        for _ in 0..self.sources.len() {
            let Some(carrier) = &body.attached_to else { return Ok(()) };
            body = self.sources.get(carrier).ok_or_else(|| format!("{carrier} should carry it, and there is no such body"))?;
        }
        Err("it is carried by a body that it carries itself".into())
    }

    /// The full names, sorted.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.sources.keys().map(String::as_str)
    }

    /// The body, the one that carries it, and so on up to the one that nobody carries. At least one. [`Bodies::new`] has made sure that it ends.
    fn carriers<'b>(&'b self, name: &'b str) -> Result<Vec<(&'b str, &'b Body)>, NoPose> {
        let mut chain = vec![];
        let mut next = Some(name);
        while let Some(name) = next {
            let body = self.sources.get(name).ok_or_else(|| NoPose::NoSuchBody(name.into()))?;
            chain.push((name, body));
            next = body.attached_to.as_deref();
        }
        Ok(chain)
    }

    /// Where the body is in the world at `t`. A body that is attached is carried: its place turns with its carrier, in whole numbers only, so
    /// every PC gives the same nanometre.
    pub fn at(&self, name: &str, t: Time) -> Result<Pose, NoPose> {
        let mut world: Option<Pose> = None;
        for (name, body) in self.carriers(name)?.into_iter().rev() {
            let own = body.source.pose(t).map_err(|NotYet| NoPose::NotYet(name.into()))?;
            world = Some(match world {
                None => own,
                Some(carrier) => turn::carried(&carrier, &own).ok_or_else(|| NoPose::TooFar(name.into()))?,
            });
        }
        world.ok_or_else(|| NoPose::NoSuchBody(name.into()))
    }

    /// The moments at which the speed of any body jumps, sorted, each once. An attached body has the corners of its carrier too.
    pub fn corners(&self) -> Vec<Time> {
        let mut all: Vec<Time> = self.sources.values().flat_map(|body| &body.corners).copied().collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// One value for a test or a view: `east`, `north`, `height` in metres, `speed` in metres a second, `moved` in metres. The first three are
    /// exact, as [`Value::Decimal`]. `speed` and `moved` need a square root, so they are [`Value::Number`].
    ///
    /// `speed` is that of the piece of the path that begins at `t` or before it. For an attached body `speed` and `moved` are those of the
    /// body that carries it. Ok(None): this value is not known, because its source does not say it. A name that is none of these five gives
    /// None too: the checker has refused it before.
    pub fn value(&self, name: &str, value: &str, t: Time) -> Result<Option<Value>, NoPose> {
        // The one that nobody carries
        let carriers = self.carriers(name)?;
        let Some((_, first)) = carriers.last() else { return Ok(None) };
        let number = |n: f64| Value::try_from(n).ok();
        Ok(match value {
            "east" => Some(metres(self.at(name, t)?.east)),
            "north" => Some(metres(self.at(name, t)?.north)),
            "height" => Some(metres(self.at(name, t)?.up)),
            "speed" => first.speed(t).and_then(number),
            "moved" => first.source.way(t).and_then(|way| number(way.get() as f64 / 1e9)),
            _ => None,
        })
    }
}

impl Body {
    /// In metres a second, which is nanometres a nanosecond. Between two corners it goes in a straight line, so the two ends of the piece are enough.
    fn speed(&self, t: Time) -> Option<f64> {
        let next = self.corners.partition_point(|corner| *corner <= t);
        if self.corners.is_empty() {
            // No corners: it never moves, or its source does not know them
            return (self.source.way(Time::MAX) == Some(Count::ZERO)).then_some(0.0);
        }
        let from = next.checked_sub(1).map_or(Time::ZERO, |last| self.corners[last]);
        let to = self.corners.get(next).copied().unwrap_or(Time::MAX);
        if from == to {
            return Some(0.0);
        }
        let way = (distance_squared(&self.source.pose(from).ok()?, &self.source.pose(to).ok()?) as f64).sqrt();
        Some(way / (to.ns() - from.ns()) as f64)
    }
}
