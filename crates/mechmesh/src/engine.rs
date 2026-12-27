//! `mechmesh engine`: serves one client over the standard input and output, one JSON object on each line. The desktop app starts it.
//!
//! Only lines of the control interface go to the standard output. Everything else, also what a part prints by mistake, goes to the error output.

use crate::fail;
use crate::run::beside_the_program;
use mm_check::{Places, resolve};
use mm_session::{Lists, Served, serve};
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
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
    let project = resolve(&args.project);
    let must_open = [("project", project.clone(), "project.yaml"), ("core library", places.core.clone(), "library.yaml")];
    let missing = || {
        must_open.iter().find_map(|(what, path, inside)| {
            let file = if path.is_dir() { path.join(inside) } else { path.clone() };
            Some(format!("the {what} cannot be opened: {}: {}", file.display(), opened(&file).err()?))
        })
    };
    let at_the_start = missing();
    serve(Served { project, places, lists: Lists::default(), program: env!("CARGO_PKG_VERSION").into() }, io::stdin(), io::stdout());
    // The client was served all the same, and its calls got answers that say it. A file that was there at one of the two moments is not missing.
    // Threads that still wait for a part end with the program
    match at_the_start.and_then(|_| missing()) {
        Some(why) => fail(&crate::run::plain(&why)),
        None => ExitCode::SUCCESS,
    }
}

fn opened(file: &Path) -> io::Result<()> {
    // Opening a pipe would wait for its other end
    if file.metadata()?.is_file() { File::open(file).map(|_| ()) } else { Err(io::Error::other("this is not a file")) }
}
