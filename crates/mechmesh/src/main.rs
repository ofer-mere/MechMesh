//! The MechMesh command line.

use clap::{Parser, Subcommand};
use mm_check::{Checker, Places, Report, resolve};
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
        /// The folder of the core library. Default: the folder named by MECHMESH_CORE, or ./library.
        #[arg(long)]
        core: Option<PathBuf>,
        /// A folder with stored copies of makers' documents, for the comparison of quotes. Default: the folder named by MECHMESH_SOURCES.
        #[arg(long)]
        sources: Option<PathBuf>,
    },
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Check { paths, core, sources } => {
            let root = std::env::current_dir().unwrap_or_default();
            let core = core.or_else(|| std::env::var_os("MECHMESH_CORE").map(PathBuf::from)).unwrap_or_else(|| root.join("library"));
            let sources = sources.or_else(|| std::env::var_os("MECHMESH_SOURCES").map(PathBuf::from));
            let mut checker = Checker::new(Places { root, core, sources });
            let mut report = Report::new();
            for path in &paths {
                checker.check_file(&resolve(path), &mut report);
            }
            match print(&report) {
                // `mechmesh check ... | head` closes the pipe early. That is no mistake, and the answer stays the same.
                Err(e) if e.kind() != ErrorKind::BrokenPipe => {
                    let _ = writeln!(io::stderr(), "mechmesh: the findings cannot be written: {e}");
                    ExitCode::from(2)
                }
                _ if report.has_errors() => ExitCode::from(1),
                _ => ExitCode::SUCCESS,
            }
        }
    }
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
