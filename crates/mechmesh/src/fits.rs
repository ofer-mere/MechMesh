//! `mechmesh fits`: where a link from one port may end.

use crate::fail;
use crate::library::print_answer;
use mm_check::{Checker, resolve};
use std::path::Path;
use std::process::ExitCode;

pub fn run(target: &Path, from: &str, without: Option<&str>, checker: &mut Checker) -> ExitCode {
    match checker.fits_answer(&resolve(target), from, without) {
        Ok((answer, is_ok)) => print_answer(&answer, is_ok),
        Err(why) => fail(&why),
    }
}
