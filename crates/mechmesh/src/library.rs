//! `mechmesh library`: everything that can be added to a project.

use crate::fail;
use mm_check::{Checker, resolve};
use std::io::{self, ErrorKind, Write};
use std::path::Path;
use std::process::ExitCode;

pub fn run(target: &Path, checker: &mut Checker) -> ExitCode {
    match checker.library_answer(&resolve(target)) {
        Ok((answer, is_ok)) => print_answer(&answer, is_ok),
        Err(why) => fail(&why),
    }
}

/// Write an answer on one line. An answer that says no ends the program with 1.
pub fn print_answer(answer: &str, is_ok: bool) -> ExitCode {
    let mut out = io::stdout().lock();
    match writeln!(out, "{answer}").and_then(|()| out.flush()) {
        Err(e) if e.kind() != ErrorKind::BrokenPipe => fail(&format!("the answer cannot be written: {e}")),
        _ if is_ok => ExitCode::SUCCESS,
        _ => ExitCode::from(1),
    }
}
