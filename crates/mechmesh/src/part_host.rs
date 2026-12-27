//! `mechmesh part-host <behaviour>`: this program as the process of one built-in part. Only the engine starts it.

use crate::fail;
use std::process::ExitCode;

#[derive(clap::Args)]
pub struct Args {
    /// The name of the behaviour in the library.
    behaviour: String,
}

pub fn part_host(args: &Args) -> ExitCode {
    match mm_host::serve(&args.behaviour, mm_parts::make) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => fail(&why.to_string()),
    }
}
