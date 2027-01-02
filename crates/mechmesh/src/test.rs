//! `mechmesh test`: runs the scenarios of a project, one after the other, and judges their tests.

use crate::fail;
use crate::run::{InProcesses, begin, cannot_start, plain, word};
use mm_check::resolve;
use mm_session::{How, Lists, Speed, Suite, TestWishes, Tested};
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(clap::Args)]
pub struct Args {
    /// A project file, or a folder with a project.yaml.
    project: PathBuf,
    /// Only this scenario. Can be given more than once. Default: all, in the order of the file.
    #[arg(long = "scenario", value_name = "NAME")]
    scenarios: Vec<String>,
    /// How long the run lasts in simulated time, for example 10s. Only for a project without scenarios: each scenario says its own length.
    #[arg(long = "for", value_name = "TIME")]
    length: Option<String>,
    /// Slow down, cut and repair every link, one after the other, and say for each whether this was seen. The tests of the project do not count in it.
    #[arg(long)]
    break_links: bool,
    /// Print the scenario that breaks every link, in the form of the project file.
    #[arg(long, requires = "break_links")]
    show: bool,
    /// A new or an empty folder for the results: tests.json, and for each scenario a folder with its recording and its report. Default: a new folder for temporary files.
    #[arg(long)]
    out: Option<PathBuf>,
    /// The folder of the core library. Default: the folder library beside this program.
    #[arg(long)]
    core: Option<PathBuf>,
    /// Where the parts of this program run: all in one process, or each in a process of its own. It changes no result.
    #[arg(long, value_enum, default_value_t = InProcesses::One)]
    processes: InProcesses,
}

pub fn test(args: &Args) -> ExitCode {
    let (mut checker, length) = match begin(args.core.as_deref(), args.length.as_deref()) {
        Ok(begun) => begun,
        Err(why) => return fail(&why),
    };
    let wishes = TestWishes { scenarios: args.scenarios.clone(), length, break_links: args.break_links };
    let how = How { processes: args.processes.into(), speed: Some(Speed::Max), ..How::new() };
    // The results lie in the folder. Who closes the output early wants no more lines, and the exit code stays the same
    let mut tell = |tested: &Tested| drop(say(tested, args.show));
    match mm_session::test(&resolve(&args.project), &mut checker, &wishes, &how, &Lists::default(), args.out.as_deref(), &mut tell) {
        Ok(suite) => {
            let _ = last(&suite);
            match suite {
                Suite { passed: false, .. } => ExitCode::from(1),
                Suite { judged: 0, .. } => ExitCode::from(2),
                _ => ExitCode::SUCCESS,
            }
        }
        Err(why) => cannot_start(&why, &args.project, args.core.as_deref()),
    }
}

/// One line for each test, and one for the scenario.
fn say(tested: &Tested, show: bool) -> io::Result<()> {
    let mut to = io::stdout().lock();
    let name = if tested.name.is_empty() { "the project" } else { tested.name };
    if let Some(written) = tested.written.as_ref().filter(|_| show) {
        write!(to, "{}", plain(written))?;
    }
    match tested.report {
        Ok(report) => {
            let none = if report.file.tests.is_empty() { ", no tests" } else { "" };
            writeln!(to, "{}: {}{none}", plain(name), word(report))?;
            for test in &report.file.tests {
                writeln!(to, "  {}", plain(&test.text))?;
            }
            for link in &report.file.not_broken {
                writeln!(to, "  {} was not broken: {}", plain(&link.link), plain(&link.why))?;
            }
            // A failed test has said it in its own line
            if let Some(why) = report.error.as_ref().or(report.not_stored.as_ref()) {
                writeln!(to, "  {}", plain(why))?;
            }
            for (part, went, text) in &report.lives {
                writeln!(to, "  {part} {went}")?;
                for line in text.lines() {
                    writeln!(to, "      {}", plain(line))?;
                }
            }
        }
        Err(why) => {
            writeln!(to, "{}: it could not begin", plain(name))?;
            for sentence in why {
                writeln!(to, "  {}", plain(sentence))?;
            }
        }
    }
    to.flush()
}

fn last(suite: &Suite) -> io::Result<()> {
    let mut to = io::stdout().lock();
    if let Some(why) = &suite.not_stored {
        writeln!(to, "{}", plain(why))?;
    }
    writeln!(to, "the recordings and the reports are in {}", suite.folder.display())?;
    writeln!(to, "{}", if suite.passed { "passed" } else { "failed" })?;
    to.flush()
}
