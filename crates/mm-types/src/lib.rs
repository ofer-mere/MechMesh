//! MechMesh: values, numbers and units.
//!
//! This crate knows nothing about files, processes or parts. Everything else builds on it.

pub mod units;
pub mod value;

pub use rust_decimal::Decimal;
pub use units::{Quantity, Units, with_article};
pub use value::{Map, Value};
