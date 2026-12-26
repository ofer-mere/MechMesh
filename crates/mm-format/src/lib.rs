//! MechMesh: the strict text reader and the project and definition files.
//!
//! This crate knows nothing about the clock or about the rules of the checker.

pub mod edit;
pub mod schema;
pub mod strict;

pub use schema::{SchemaError, Schemas};
pub use strict::{Lines, Step, StrictError, load};
