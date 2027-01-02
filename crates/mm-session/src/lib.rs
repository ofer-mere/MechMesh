//! MechMesh: one run from the project to the verdict.
//!
//! [`prepare`] reads and checks a project and refuses what this version cannot run. [`run`] then runs it once, from its start to its
//! end, and judges its tests. [`test`] runs and judges all scenarios of a project. [`serve`] runs one for a client that watches and steers it. All know links and parts only through the two functions in [`Lists`], so a new kind of link or part changes
//! nothing here.
//!
//! This crate knows nothing about screens or how a part computes. It never asks the user anything and never prints: a project that
//! would start code without the user's mark gives [`CannotStart::NotTrusted`], and the caller says so.

#![forbid(unsafe_code)]

mod conduct;
mod control;
pub mod forms;
mod lines;
mod live;
mod look;
mod pace;
mod prepare;
mod report;
mod run;
mod suite;
mod trusted;
mod watch;

pub use control::{Served, serve};
pub use lines::{BadSpeed, Speed};
pub use look::{Look, look};
pub use mm_engine::Order;
pub use prepare::{Prepared, prepare};
pub use report::Report;
pub use run::{Drive, drive, run};
pub use suite::{Suite, TestWishes, Tested, test};

use mm_contract::{Link, LinkSpec, PortName, PortSpec};

use mm_host::{Make, Starts};
use mm_types::{Seed, Time};
use std::fmt;
use std::path::PathBuf;

/// Makes the link that a [`LinkSpec`] describes, as [`mm_links::make`] does.
pub type MakeLink = fn(&LinkSpec, &[(PortName, PortSpec)], &Seed) -> Result<Box<dyn Link>, String>;

/// The links and the parts that are compiled into the program.
#[derive(Clone, Copy)]
pub struct Lists {
    pub link: MakeLink,
    pub part: Make,
}

impl Default for Lists {
    fn default() -> Lists {
        Lists { link: mm_links::make, part: mm_parts::make }
    }
}

/// What the user asks of this run, beside the project.
#[derive(Clone, Debug, Default)]
pub struct Wishes {
    /// The name of a scenario. Without it: the only one of the project.
    pub scenario: Option<String>,
    /// How long the run lasts. Without it: the duration of the scenario.
    pub end: Option<Time>,
}

/// Where parts that are compiled into the program run. It changes no recording. A part with a launch line always has a process of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Processes {
    /// All in the engine's process.
    #[default]
    One,
    /// Each in a process of its own.
    Each,
}

/// How the run is done on this PC. Nothing of it stands in the recording, and all of it in the report.
#[derive(Clone, Debug)]
pub struct How {
    pub processes: Processes,
    pub order: Order,
    /// How fast simulated time goes. None: as the project says in `time`, or as fast as possible.
    pub speed: Option<Speed>,
    /// A new or an empty folder for the recording and the report. Without it nothing is stored.
    pub out: Option<PathBuf>,
}

impl How {
    /// In one process, in the order of the names, as fast as the project says, and nothing is stored.
    pub fn new() -> How {
        How { processes: Processes::One, order: Order::ByName, speed: None, out: None }
    }
}

impl Default for How {
    fn default() -> How {
        How::new()
    }
}

/// Why there is no run. Nothing of the project has started, and nothing is stored.
pub enum CannotStart {
    /// There is no project at this place, in a sentence.
    NoProject(String),
    /// The checker found errors. All findings are here.
    Findings(Box<mm_check::Report>),
    /// What stands in the way: one sentence each.
    NotYet(Vec<String>),
    /// The user has not said yes to the code that this project would start.
    NotTrusted(Box<Starts>),
    /// This PC cannot run it: one sentence.
    Pc(String),
}

impl fmt::Display for CannotStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CannotStart::NoProject(why) | CannotStart::Pc(why) => f.write_str(why),
            CannotStart::Findings(report) => write!(f, "the checker found errors in the project: {}", report.summary()),
            CannotStart::NotYet(why) => f.write_str(&why.join("\n")),
            CannotStart::NotTrusted(_) => mm_host::NoPermit::NotTrusted.fmt(f),
        }
    }
}

impl fmt::Debug for CannotStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
impl std::error::Error for CannotStart {}
