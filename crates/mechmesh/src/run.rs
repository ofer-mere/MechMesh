//! `mechmesh run`: one run of a project, from its start to its end.

use crate::{fail, print};
use mm_check::{Checker, Places, resolve};
use mm_contract::Verdict;
use mm_host::{Starts, TRUSTING_MEANS};
use mm_session::{CannotStart, How, Lists, Order, Processes, Report, Speed, Wishes, prepare};
use mm_types::{Time, Value};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(clap::Args)]
pub struct Args {
    /// A project file, or a folder with a project.yaml.
    project: PathBuf,
    /// A new or an empty folder for the recording (recording.jsonl) and the report (report.json). Without it nothing is stored.
    #[arg(long)]
    out: Option<PathBuf>,
    /// The scenario to run. Default: the only one of the project.
    #[arg(long)]
    scenario: Option<String>,
    /// How long the run lasts in simulated time, for example 10s. Default: the duration of the scenario.
    #[arg(long = "for", value_name = "TIME")]
    length: Option<String>,
    /// How fast simulated time goes: a number from 0.0001 to 1000 (1 is real time), or max. It changes no recording. Default: time.pace of the project, or else max.
    #[arg(long)]
    speed: Option<Speed>,
    /// Where the parts of this program run: all in one process, or each in a process of its own. It changes no recording.
    #[arg(long, value_enum, default_value_t = InProcesses::One)]
    processes: InProcesses,
    /// The folder of the core library. Default: the folder library beside this program.
    #[arg(long)]
    core: Option<PathBuf>,
    /// The order in which the engine calls parts and visits links: by-name, reversed or shuffled:<number>. For tests: it must change nothing.
    #[arg(long, hide = true, default_value = "by-name", value_parser = order)]
    order: Order,
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub(crate) enum InProcesses {
    One,
    Each,
}

impl From<InProcesses> for Processes {
    fn from(word: InProcesses) -> Processes {
        match word {
            InProcesses::One => Processes::One,
            InProcesses::Each => Processes::Each,
        }
    }
}

fn order(text: &str) -> Result<Order, String> {
    match text {
        "by-name" => Ok(Order::ByName),
        "reversed" => Ok(Order::Reversed),
        _ => text.strip_prefix("shuffled:").and_then(|n| n.parse().ok()).map(Order::Shuffled).ok_or_else(|| "it must be by-name, reversed or shuffled:<number>".into()),
    }
}

/// A folder that came with this program. Not from the current folder and not from the environment: a downloaded folder could then bring
/// its own core library, with code in it.
pub(crate) fn beside_the_program(name: &str) -> Option<PathBuf> {
    let program = std::env::current_exe().and_then(|p| p.canonicalize()).ok()?;
    Some(program.parent()?.join(name)).filter(|folder| folder.is_dir())
}

fn length(text: &str, checker: &Checker) -> Result<Time, String> {
    let ns = checker.units.nanoseconds(&Value::from(text)).map_err(|why| format!("--for: {why}"))?;
    let ns = u64::try_from(ns).map_err(|_| format!("--for: {text} is below 0"))?;
    // Longer than any run: the session refuses it in words
    Ok(Time::new(ns).unwrap_or(Time::MAX))
}

/// The checker with the core library, and the length that `--for` gives.
pub(crate) fn begin(core: Option<&Path>, for_: Option<&str>) -> Result<(Checker, Option<Time>), String> {
    let root = std::env::current_dir().unwrap_or_default();
    let core = core.map(Path::to_path_buf).or_else(|| beside_the_program("library"));
    let core = core.ok_or("the core library was not found beside this program. Name its folder with --core")?;
    let checker = Checker::new(Places { root, core, sources: None });
    let length = for_.map(|text| length(text, &checker)).transpose()?;
    Ok((checker, length))
}

/// Says why nothing has started.
pub(crate) fn cannot_start(why: &CannotStart, project: &Path, core: Option<&Path>) -> ExitCode {
    match why {
        CannotStart::Findings(findings) => {
            let _ = print(findings);
            fail("the project has errors, so it cannot run")
        }
        CannotStart::NotYet(why) => why.iter().fold(ExitCode::from(2), |_, sentence| fail(&plain(sentence))),
        CannotStart::NotTrusted(starts) => fail(&plain(&ask(starts, project, core))),
        CannotStart::NoProject(_) | CannotStart::Pc(_) => fail(&plain(&why.to_string())),
    }
}

pub(crate) fn run(args: Args) -> ExitCode {
    let (mut checker, end) = match begin(args.core.as_deref(), args.length.as_deref()) {
        Ok(begun) => begun,
        Err(why) => return fail(&why),
    };
    let (wishes, lists) = (Wishes { scenario: args.scenario, end }, Lists::default());
    let how = How { processes: args.processes.into(), order: args.order, speed: args.speed, out: args.out };
    let done = prepare(&resolve(&args.project), &mut checker, &wishes, &lists).and_then(|prepared| {
        let warnings = prepared.findings.items().iter().any(|f| f.level == mm_check::Level::Warning);
        if warnings {
            let _ = writeln!(io::stderr(), "mechmesh: the checker has warnings for this project: {}", prepared.findings.summary());
        }
        mm_session::run(prepared, &how, &lists)
    });
    match done {
        Ok(report) => {
            if let Err(e) = tell(&report, how.out.as_deref()).or_else(|e| if e.kind() == ErrorKind::BrokenPipe { Ok(()) } else { Err(e) }) {
                // The run is over, so the exit code is that of the run
                let _ = writeln!(io::stderr(), "mechmesh: the run ended ({}), but its result cannot be written to the standard output: {e}", word(&report));
            }
            if report.verdict == Some(Verdict::Passed) { ExitCode::SUCCESS } else { ExitCode::from(1) }
        }
        Err(why) => cannot_start(&why, &args.project, args.core.as_deref()),
    }
}

/// What this project would start, for a user who has not said yes. With the command that asks.
fn ask(starts: &Starts, project: &Path, core: Option<&Path>) -> String {
    let one = |path: &Path| path.display().to_string().replace('\n', "\\n");
    let core = core.map(|core| format!(" --core {}", one(core))).unwrap_or_default();
    let list = crate::trust::list(starts);
    format!("this project starts code that you have not trusted yet, so nothing was started.\n{list}\n{TRUSTING_MEANS}\nIf you want that: mechmesh trust {}{core}", one(project))
}

fn tell(report: &Report, out: Option<&Path>) -> io::Result<()> {
    let mut to = io::stdout().lock();
    for (part, went, text) in &report.lives {
        writeln!(to, "{part} {went}")?;
        for line in text.lines() {
            writeln!(to, "    {}", plain(line))?;
        }
    }
    if let Some(error) = &report.error {
        writeln!(to, "the run ended early: {}", plain(error))?;
    }
    for note in &report.file.notes {
        writeln!(to, "note: {}", plain(note))?;
    }
    for (link, state) in &report.file.links {
        let n = state.counters;
        writeln!(to, "{link}: {} sent, {} delivered, {} lost, {} on the way at the end", n.sent, n.delivered, n.lost, n.in_flight)?;
    }
    for test in &report.file.tests {
        writeln!(to, "{}", plain(&test.text))?;
    }
    match (out, &report.not_stored) {
        (Some(_), Some(why)) => writeln!(to, "the run is not stored: {}", plain(why))?,
        (Some(out), None) => writeln!(to, "the recording and the report are in {}", out.display())?,
        (None, _) => {}
    }
    writeln!(to, "{}", word(report))?;
    to.flush()
}

/// The verdict, with its reason in brackets.
pub(crate) fn word(report: &Report) -> String {
    let word = |word: serde_json::Result<serde_json::Value>| word.ok().and_then(|word| word.as_str().map(str::to_string)).unwrap_or_default();
    let verdict = report.file.verdict.map_or_else(|| "did not finish".to_string(), |verdict| word(serde_json::to_value(verdict)));
    report.file.reason.map_or_else(|| verdict.clone(), |reason| format!("{verdict} ({})", word(serde_json::to_value(reason))))
}

/// Text of a project or of a part, with its control characters written out. It cannot send commands to the terminal.
pub(crate) fn plain(text: &str) -> String {
    text.chars().map(|c| if c.is_control() && c != '\n' { c.escape_default().to_string() } else { c.to_string() }).collect()
}
