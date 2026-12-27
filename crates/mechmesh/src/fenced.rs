//! `mechmesh fenced`: this program as the fence around another one. Only the engine starts it.

use mm_host::fence::{Role, serve};
use std::process::ExitCode;

#[derive(clap::Args)]
pub struct Args {
    /// Stay beside the program as its keeper.
    #[arg(long, conflicts_with = "below_keeper")]
    keep: bool,
    /// Build the walls for a keeper.
    #[arg(long)]
    below_keeper: bool,
}

pub fn fenced(args: &Args) -> ExitCode {
    let role = match args {
        Args { keep: true, .. } => Role::Keeper,
        Args { below_keeper: true, .. } => Role::BelowKeeper,
        _ => Role::Alone,
    };
    ExitCode::from(serve(role))
}
