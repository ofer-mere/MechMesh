//! `mechmesh run`: one run of a project, from its start to its end, as fast as possible.

use crate::{fail, print};
use mm_check::{Checker, Places, resolve};
use mm_contract::Verdict;
use mm_host::Starts;
use mm_session::{CannotStart, How, Lists, Order, Processes, Report, Wishes, prepare};
use mm_types::{Time, Units, Value};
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
    /// Where the parts of this program run: all in one process, or each in a process of its own. It changes no recording.
    #[arg(long, value_enum, default_value_t = InProcesses::One)]
    processes: InProcesses,
    /// The folder of the core library. Default: the folder library beside this program.
    #[arg(long)]
    core: Option<PathBuf>,
    /// The folder with run_part.py, which runs parts written in Python. Default: the folder python beside this program.
    #[arg(long, value_name = "FOLDER")]
    python_helper: Option<PathBuf>,
    /// The order in which the engine calls parts and visits links: by-name, reversed or shuffled:<number>. For tests: it must change nothing.
    #[arg(long, hide = true, default_value = "by-name", value_parser = order)]
    order: Order,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum InProcesses {
    One,
    Each,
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
fn beside_the_program(name: &str) -> Option<PathBuf> {
    let program = std::env::current_exe().and_then(|p| p.canonicalize()).ok()?;
    Some(program.parent()?.join(name)).filter(|folder| folder.is_dir())
}

fn length(text: &str, units: &Units) -> Result<Time, String> {
    let ns = units.nanoseconds(&Value::from(text)).map_err(|why| format!("--for: {why}"))?;
    let ns = u64::try_from(ns).map_err(|_| format!("--for: {text} is below 0"))?;
    // Longer than any run: the session refuses it in words
    Ok(Time::new(ns).unwrap_or(Time::MAX))
}

pub fn run(args: Args) -> ExitCode {
    let root = std::env::current_dir().unwrap_or_default();
    let Some(core) = args.core.or_else(|| beside_the_program("library")) else {
        return fail("the core library was not found beside this program. Name its folder with --core");
    };
    let mut checker = Checker::new(Places { root, core, sources: None });
    let end = match args.length.map(|text| length(&text, &checker.units)).transpose() {
        Ok(end) => end,
        Err(why) => return fail(&why),
    };
    let (wishes, lists) = (Wishes { scenario: args.scenario, end }, Lists::default());
    let how = How {
        processes: match args.processes {
            InProcesses::One => Processes::One,
            InProcesses::Each => Processes::Each,
        },
        order: args.order,
        helper: args.python_helper.map(|folder| resolve(&folder)).or_else(|| beside_the_program("python")),
        out: args.out,
    };
    let done = prepare(&resolve(&args.project), &mut checker, &wishes, &lists).and_then(|prepared| {
        let warnings = prepared.findings.items().iter().any(|f| f.level == mm_check::Level::Warning);
        if warnings {
            let _ = writeln!(io::stderr(), "mechmesh: the checker has warnings for this project: {}", prepared.findings.summary());
        }
        mm_session::run(prepared, &how, &lists)
    });
    match done {
        Ok(report) => match tell(&report, how.out.as_deref()) {
            Err(e) if e.kind() != ErrorKind::BrokenPipe => fail(&format!("the result cannot be written: {e}")),
            _ if report.verdict == Some(Verdict::Passed) => ExitCode::SUCCESS,
            _ => ExitCode::from(1),
        },
        Err(CannotStart::Findings(findings)) => {
            let _ = print(&findings);
            fail("the project has errors, so it cannot run")
        }
        Err(CannotStart::NotYet(why)) => why.iter().fold(ExitCode::from(2), |_, sentence| fail(&plain(sentence))),
        Err(CannotStart::NotTrusted(starts)) => fail(&plain(&ask(&starts, &args.project))),
        Err(e @ (CannotStart::NoProject(_) | CannotStart::Pc(_))) => fail(&plain(&e.to_string())),
    }
}

/// What this project would start, for a user who has not said yes.
fn ask(starts: &Starts, project: &Path) -> String {
    // A folder may have a line break in its name. It must not look like a line of ours
    let one = |path: &Path| plain(&path.display().to_string()).replace('\n', "\\n");
    let mut text = format!("this project starts code that you have not trusted yet, so nothing was started.\nThe project: {}", one(starts.project()));
    for launch in starts.launches() {
        text += &format!("\nIt would start: {}\n  in the folder {}", launch.line(), one(launch.folder()));
    }
    if let Some(python) = starts.interpreter() {
        text += &format!("\nWith the program: {}", one(python));
    }
    text + &format!("\nThis code runs with your rights. MechMesh does not fence it in yet.\nIf you want that: mechmesh trust {}", one(project))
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
    for note in &report.notes {
        writeln!(to, "note: {}", plain(note))?;
    }
    let count = |at: &serde_json::Value| at.as_u64().unwrap_or(0);
    for (link, n) in report.json["links"].as_object().into_iter().flatten() {
        writeln!(to, "{link}: {} sent, {} delivered, {} lost, {} on the way at the end", count(&n["sent"]), count(&n["delivered"]), count(&n["lost"]), count(&n["in_flight"]))?;
    }
    if let Some(out) = out {
        writeln!(to, "the recording and the report are in {}", out.display())?;
    }
    let word = report.json["verdict"].as_str().unwrap_or("");
    match report.json["reason"].as_str() {
        Some(reason) => writeln!(to, "{word} ({reason})")?,
        None => writeln!(to, "{word}")?,
    }
    to.flush()
}

/// Text of a project or of a part, with its control characters written out. It cannot send commands to the terminal.
fn plain(text: &str) -> String {
    text.chars().map(|c| if c.is_control() && c != '\n' { c.escape_default().to_string() } else { c.to_string() }).collect()
}
