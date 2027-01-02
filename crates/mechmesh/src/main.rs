//! The MechMesh command line.

mod compare;
mod edit;
mod engine;
mod fits;
mod library;
mod new;
mod part_host;
mod run;
mod test;
mod trust;

use clap::{Args, Parser, Subcommand};
use mm_check::{Checker, Places, Report, View, resolve};
use std::io::{self, BufWriter, ErrorKind, Write};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "mechmesh", version, about = "Simulates robot networks and the components on them")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Find what does not fit, before anything runs. Give a project, a definition file, a library.yaml, or a folder that holds one.
    Check {
        /// Files or folders to check.
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        #[command(flatten)]
        folders: Folders,
    },
    /// Print one project for a program that draws it, as JSON: the system written out, the findings, the values of every thing, and the fingerprints of its files. The form is described in proto/.
    View {
        /// A project file, or a folder with a project.yaml.
        target: PathBuf,
        #[command(flatten)]
        folders: Folders,
    },
    /// Run a project from its start to its end.
    ///
    /// Exit code 0: the run passed. 1: it failed, or it did not finish. 2: it could not start.
    Run(run::Args),
    /// Run every scenario of a project, and judge its tests.
    ///
    /// Exit code 0: there was at least one test, and all passed. 1: a test failed or showed nothing, or a run failed. 2: nothing was judged, also because there is no test.
    Test(test::Args),
    /// Compare two recordings of runs.
    ///
    /// Exit code 0: they are equal. 1: they differ. 2: they cannot be compared, also because a run did not finish.
    Compare(compare::Args),
    /// Run a project for a program that watches and steers it, over the standard input and output. The form of the lines is described in proto/.
    ///
    /// Exit code 0: the input has ended, however the runs ended. 2: the project or the core library could not be opened.
    Engine(engine::Args),
    /// Say that you trust the code that a project starts, after a look at the list of it.
    ///
    /// Exit code 0: it is trusted, or needs no trust. 1: you did not say yes. 2: it could not be asked.
    Trust(trust::Args),
    /// One built-in part in a process of its own. Only the engine starts this.
    #[command(hide = true)]
    PartHost(part_host::Args),
    /// Print where a link from one port may end, and why not elsewhere, as JSON.
    Fits {
        /// A project file, or a folder with a project.yaml.
        target: PathBuf,
        /// The port at which the link begins, for example gps.uart.
        from: String,
        /// Answer as if this link was not there. For the question where its other end can go.
        #[arg(long, value_name = "LINK")]
        without: Option<String>,
        #[command(flatten)]
        folders: Folders,
    },
    /// Make a new project: a folder with a project.yaml.
    New {
        /// The new folder, or an empty one.
        folder: PathBuf,
        /// The name of the project. Default: made from the name of the folder.
        #[arg(long)]
        name: Option<String>,
        /// Print the answer as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Change a project. Only the lines that must change are changed.
    Edit(edit::Edit),
    /// Print everything that can be added to a project, as JSON: parts, links, and the values that each thing can have.
    Library {
        /// A project file, or a folder with a project.yaml.
        target: PathBuf,
        #[command(flatten)]
        folders: Folders,
    },
}

#[derive(Args)]
struct Folders {
    /// The folder of the core library. Default: the folder named by MECHMESH_CORE, or ./library.
    #[arg(long)]
    core: Option<PathBuf>,
    /// A folder with stored copies of makers' documents, for the comparison of quotes. Default: the folder named by MECHMESH_SOURCES.
    #[arg(long)]
    sources: Option<PathBuf>,
}

impl Folders {
    fn checker(self) -> Checker {
        let root = std::env::current_dir().unwrap_or_default();
        let core = self.core.or_else(|| std::env::var_os("MECHMESH_CORE").map(PathBuf::from)).unwrap_or_else(|| root.join("library"));
        let sources = self.sources.or_else(|| std::env::var_os("MECHMESH_SOURCES").map(PathBuf::from));
        Checker::new(Places { root, core, sources })
    }
}

fn main() -> ExitCode {
    match Cli::parse_from(edit::first_operation(std::env::args_os().collect())).command {
        Command::Check { paths, folders } => {
            let mut checker = folders.checker();
            let mut report = Report::new();
            for path in &paths {
                checker.check_file(&resolve(path), &mut report);
            }
            match print(&report) {
                // `mechmesh check ... | head` closes the pipe early. That is no mistake, and the answer stays the same.
                Err(e) if e.kind() != ErrorKind::BrokenPipe => fail(&format!("the findings cannot be written: {e}")),
                _ if report.has_errors() => ExitCode::from(1),
                _ => ExitCode::SUCCESS,
            }
        }
        Command::View { target, folders } => match folders.checker().view(&resolve(&target)) {
            Ok(view) => match print_view(&view) {
                Err(e) if e.kind() != ErrorKind::BrokenPipe => fail(&format!("the project cannot be written: {e}")),
                // Errors in the project are part of the answer.
                _ => ExitCode::SUCCESS,
            },
            Err(why) => fail(&why),
        },
        Command::Run(args) => run::run(args),
        Command::Test(args) => test::test(&args),
        Command::Compare(args) => compare::compare(&args),
        Command::Engine(args) => engine::engine(args),
        Command::Trust(args) => trust::trust(&args),
        Command::PartHost(args) => part_host::part_host(&args),
        Command::Fits { target, from, without, folders } => fits::run(&target, &from, without.as_deref(), &mut folders.checker()),
        Command::Library { target, folders } => library::run(&target, &mut folders.checker()),
        Command::New { folder, name, json } => new::run(&folder, name.as_deref(), json),
        Command::Edit(edit) => edit::run(edit),
    }
}

/// The program could not do its work.
fn fail(why: &str) -> ExitCode {
    let _ = writeln!(io::stderr(), "mechmesh: {why}");
    ExitCode::from(2)
}

fn print_view(view: &View) -> io::Result<()> {
    let mut out = BufWriter::new(io::stdout().lock());
    view.write(&mut out)?;
    out.flush()
}

/// Write one line for each finding, and the line that counts them.
fn print(report: &Report) -> io::Result<()> {
    let mut out = BufWriter::new(io::stdout().lock());
    for item in report.items() {
        writeln!(out, "{item}")?;
    }
    writeln!(out, "{}", report.summary())?;
    out.flush()
}
