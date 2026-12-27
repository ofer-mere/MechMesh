//! `mechmesh trust`: shows the code that a project would start, asks, and keeps the answer.

use crate::run::{beside_the_program, plain};
use crate::{fail, print};
use mm_check::{Places, resolve};
use mm_host::{Starts, Store, TRUSTING_MEANS, Trust, UserSaidYes};
use mm_session::{CannotStart, Lists, look};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(clap::Args)]
pub struct Args {
    /// A project file, or a folder with a project.yaml.
    project: PathBuf,
    /// Do not ask. Whoever writes this has read the list.
    #[arg(long, conflicts_with = "remove")]
    yes: bool,
    /// Take the trust back. The project then starts no code until you trust it again.
    #[arg(long)]
    remove: bool,
    /// The folder of the core library. Default: the folder library beside this program.
    #[arg(long)]
    core: Option<PathBuf>,
}

pub fn trust(args: &Args) -> ExitCode {
    match if args.remove { remove(&args.project) } else { give(args) } {
        Ok(code) => code,
        Err(why) => fail(&plain(&why)),
    }
}

fn give(args: &Args) -> Result<ExitCode, String> {
    let core = args.core.clone().or_else(|| beside_the_program("library"));
    let core = core.ok_or("the core library was not found beside this program. Name its folder with --core")?;
    let places = Places { root: std::env::current_dir().unwrap_or_default(), core, sources: None };
    let project = resolve(&args.project);
    let look = || look(&project, &places, &Lists::default());
    let starts = match look() {
        Ok(look) => look.starts,
        Err(CannotStart::Findings(findings)) => {
            let _ = print(&findings);
            return Err("the project has errors, so nobody can say what it would start".into());
        }
        Err(why) => return Err(why.to_string()),
    };
    let store = Store::of_the_user()?;
    match store.trust(&starts)? {
        Trust::NotNeeded => return say("This project starts no code of its own, so there is nothing to trust.").map(|()| ExitCode::SUCCESS),
        Trust::Given => return say(&format!("You trust this project already.\n{}", list(&starts))).map(|()| ExitCode::SUCCESS),
        Trust::Needed => {}
    }
    say(&format!("This project starts code that came with it or with a library.\n{}\n{TRUSTING_MEANS}", list(&starts)))?;
    if !args.yes && !asked().map_err(|e| format!("the question cannot be asked: {e}"))? {
        say("Nothing was changed. The project is not trusted.")?;
        return Ok(ExitCode::from(1));
    }
    // The yes belongs to the list that was shown, and the files may have changed while the user read it
    let now = look().map_err(|why| why.to_string())?.starts;
    store.give(&now, &starts.ask(), UserSaidYes::to_the_question())?;
    say("You trust this project now.")?;
    Ok(ExitCode::SUCCESS)
}

/// Only the word yes is a yes. An empty line and the end of the input are none.
fn asked() -> io::Result<bool> {
    let mut to = io::stdout().lock();
    write!(to, "Trust it? Write yes or no: ")?;
    to.flush()?;
    let mut answer = String::new();
    io::stdin().lock().read_line(&mut answer)?;
    if !answer.ends_with('\n') {
        writeln!(to)?;
    }
    Ok(answer.trim().eq_ignore_ascii_case("yes"))
}

/// Works for a project that can no longer be read, and for a folder that is gone.
fn remove(project: &Path) -> Result<ExitCode, String> {
    let project = resolve(project);
    let is_file = project.is_file() || (!project.exists() && project.extension().is_some_and(|e| e == "yaml"));
    let folder = if is_file { project.parent().unwrap_or(&project) } else { &project };
    match Store::of_the_user()?.take_back(folder)? {
        true => say("The project is not trusted any more."),
        false => say("The project was not trusted, so nothing was changed."),
    }?;
    Ok(ExitCode::SUCCESS)
}

/// What a project would start, for the user's eyes.
pub(crate) fn list(starts: &Starts) -> String {
    // A folder may have a line break in its name. It must not look like a line of ours
    let one = |path: &Path| plain(&path.display().to_string()).replace('\n', "\\n");
    let mut text = format!("The project: {}", one(starts.project()));
    for launch in starts.launches() {
        text += &format!("\nIt would start: {}\n  in the folder {}", plain(launch.line()), one(launch.folder()));
    }
    if let Some(python) = starts.interpreter() {
        text += &format!("\nWith the program: {}", one(python));
    }
    text + "\nThis code runs with your rights. MechMesh does not fence it in yet."
}

fn say(text: &str) -> Result<(), String> {
    let mut to = io::stdout().lock();
    writeln!(to, "{text}").and_then(|()| to.flush()).map_err(|e| format!("the answer cannot be written: {e}"))
}
