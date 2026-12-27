//! MechMesh: values, numbers, units, time and seeded luck.
//!
//! This crate knows nothing about files, processes or parts. Everything else builds on it.

pub mod can;
pub mod luck;
pub mod serial;
pub mod span;
pub mod time;
pub mod units;
pub mod value;

pub use luck::{Draw, Seed, Share};
pub use rust_decimal::Decimal;
pub use serial::Baud;
pub use span::{BadBitRate, BitRate, span};
pub use time::{Count, ExactDecimal, LARGEST_WHOLE, LONGEST_RUN, Rhythm, Time, TooLarge, TooLate};
pub use units::{Quantity, Units, with_article};
pub use value::{Map, Value};
