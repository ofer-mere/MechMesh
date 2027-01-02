//! `mechmesh fenced`: this program as the fence around another one. Only the engine starts it.

use mm_host::fence::{Role, serve};
use std::process::ExitCode;

#[derive(clap::Args)]
pub struct Args {
    /// Stay beside the program as its keeper.
    #[arg(long, conflicts_with = "below_keeper")]
    keep: bool,
    /// Be the second of its two processes.
    #[arg(long, requires = "keep")]
    inner: bool,
    /// Build the walls for a keeper.
    #[arg(long)]
    below_keeper: bool,
}

pub fn fenced(args: &Args) -> ExitCode {
    let role = match args {
        Args { keep: true, inner: true, .. } => Role::InnerKeeper,
        Args { keep: true, .. } => Role::Keeper,
        Args { below_keeper: true, .. } => Role::BelowKeeper,
        _ => Role::Alone,
    };
    ExitCode::from(serve(role))
}
