//! MechMesh: writing, reading and comparing recordings.
//!
//! A recording is one file, [`FILE_NAME`], of JSON Lines: one [`Record`](mm_contract::Record) a line, each line ended by
//! a line feed. The first line is `run`, the last one `end`. **A recording without a complete `end` line did not finish.**
//! Nothing about the PC is in it: the sinks write the records as they get them and add nothing.
//!
//! | What | Type |
//! |---|---|
//! | Write to a file | [`FileSink`], or [`LineSink`] for any other writer |
//! | Hold the folder of a run | [`Folder`] |
//! | Keep in memory | [`MemorySink`] |
//! | Read | [`Reader`] |
//! | Compare two | [`compare`] |
//!
//! This crate knows nothing about the engine, links or parts. Another form of file (a later need: MCAP) is a second sink
//! and a second reader.

#![forbid(unsafe_code)]

mod compare;
mod folder;
mod read;
mod sink;

pub use compare::{CompareError, Comparison, FieldDifference, Outcome, RecordDifference, Side, compare, compare_paths};
pub use folder::Folder;
pub use read::{LONGEST_LINE, ReadError, Reader};
pub use sink::{FILE_NAME, FileSink, LineSink, MemorySink};
