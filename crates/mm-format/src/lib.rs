//! MechMesh: the strict text reader and the project and definition files.
//!
//! This crate knows nothing about the clock or about the rules of the checker.

mod data;
pub mod edit;
mod guard;
pub mod schema;
mod spans;
pub mod strict;
mod write;

pub use schema::{SchemaError, Schemas};
pub use strict::{Lines, Step, StrictError, load};
