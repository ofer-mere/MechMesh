//! `mechmesh engine`: serves one client over the standard input and output, one JSON object on each line. The desktop app starts it.
//!
//! Only lines of the control interface go to the standard output. Everything else, also what a part prints by mistake, goes to the error output.

use crate::fail;
use crate::run::beside_the_program;
use mm_check::{Places, resolve};
use mm_session::{Lists, Served, serve};
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(clap::Args)]
pub struct Args {
    /// A project file, or a folder with a project.yaml.
    project: PathBuf,
    /// The folder of the core library. Default: the folder library beside this program.
    #[arg(long)]
    core: Option<PathBuf>,
}

pub fn engine(args: Args) -> ExitCode {
    // Not from the environment: whoever sets a variable could then bring a core library with code in it
    let Some(core) = args.core.or_else(|| beside_the_program("library")) else {
        return fail("the core library was not found beside this program. Name its folder with --core");
    };
    let places = Places { root: std::env::current_dir().unwrap_or_default(), core, sources: None };
    let served = Served { project: resolve(&args.project), places, lists: Lists::default(), program: env!("CARGO_PKG_VERSION").into() };
    serve(served, io::stdin(), io::stdout());
    // Threads that still wait for a part end with the program
    ExitCode::SUCCESS
}
