//! MechMesh: values, numbers, units, time and seeded luck.
//!
//! This crate knows nothing about files, processes or parts. Everything else builds on it.

pub mod luck;
pub mod serial;
pub mod time;
pub mod units;
pub mod value;

pub use luck::{Draw, Seed, Share};
pub use rust_decimal::Decimal;
pub use time::{ExactDecimal, LARGEST_WHOLE, LONGEST_RUN, Rhythm, Time, TooLate};
pub use units::{Quantity, Units, with_article};
pub use value::{Map, Value};
