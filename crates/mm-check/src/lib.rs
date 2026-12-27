//! MechMesh: the rules of the checker and its findings.
//!
//! The checker answers "does it all fit together?" before anything runs.
//! It reads files. It never starts code.

pub mod addresses;
mod air;
mod bodies;
pub mod checker;
pub mod definition;
pub mod evidence;
pub mod files;
mod fit;
mod flows;
mod folders;
mod handed_on;
pub mod library;
mod links;
pub mod model;
mod networks;
mod pairs;
#[cfg(test)]
mod pairwise;
mod paths;
pub mod place;
mod placing;
pub mod ports;
mod power;
mod project;
pub mod protocols;
pub mod quotes;
mod registers;
pub mod report;
pub mod rules;
mod same;
mod scenarios;
pub mod system;
#[cfg(test)]
mod testing;
pub mod values;
pub mod view;
mod wiring;
pub mod wording;
pub mod work;
mod written_units;

pub use checker::{Checker, Places, resolve};
pub use library::Library;
pub use report::{Finding, Level, Report};
pub use view::View;
