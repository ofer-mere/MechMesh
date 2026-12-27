//! `mechmesh compare`: are two recordings of runs equal, and if not, where is the first difference?

use crate::fail;
use mm_contract::Record;
use mm_record::{Comparison, Outcome, RecordDifference, compare_paths};
use std::io::{self, ErrorKind, Write};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(clap::Args)]
pub struct Args {
    /// A recording, or the folder of a run that holds a recording.jsonl.
    first: PathBuf,
    /// The other one.
    second: PathBuf,
}

pub fn compare(args: &Args) -> ExitCode {
    let found = match compare_paths(&args.first, &args.second) {
        Ok(found) => found,
        Err(e) => return fail(&e.to_string()),
    };
    match tell(&found) {
        Err(e) if e.kind() != ErrorKind::BrokenPipe => fail(&format!("the result cannot be written: {e}")),
        // Unfinished comes first: how far the two would have been equal, nobody can say
        _ if found.unfinished.contains(&true) => ExitCode::from(2),
        _ => match found.outcome() {
            Outcome::Equal => ExitCode::SUCCESS,
            Outcome::Different => ExitCode::from(1),
            Outcome::DidNotFinish => ExitCode::from(2),
        },
    }
}

fn tell(found: &Comparison) -> io::Result<()> {
    let mut to = io::stdout().lock();
    let value = |v: &Option<String>| v.clone().unwrap_or_else(|| "nothing".into());
    for field in &found.run {
        writeln!(to, "the runs were started differently: {} is {} in the first, {} in the second", field.path, value(&field.a), value(&field.b))?;
    }
    if let Some((line, difference)) = &found.record {
        writeln!(to, "the first difference, at line {line} of the first recording: {}", place(difference.record()))?;
        match difference {
            RecordDifference::Changed { a, b, byte } => {
                if let Some(byte) = byte {
                    writeln!(to, "  the bytes differ from byte {byte} on, counted from 0")?;
                }
                writeln!(to, "  first:  {}\n  second: {}", written(a), written(b))?;
            }
            RecordDifference::OnlyInA(a) => writeln!(to, "  only in the first: {}", written(a))?,
            RecordDifference::OnlyInB(b) => writeln!(to, "  only in the second: {}", written(b))?,
            RecordDifference::Exchanged { first, second } => writeln!(to, "  two records stand in another order: {}\n  and {}", written(first), written(second))?,
        }
    }
    for (is_unfinished, which) in found.unfinished.iter().zip(["first", "second"]) {
        if *is_unfinished {
            writeln!(to, "the run of the {which} recording did not finish")?;
        }
    }
    let word = match found.outcome() {
        Outcome::Equal => "equal",
        Outcome::Different if found.unfinished.contains(&true) => "different, and a run that did not finish cannot be compared to its end",
        Outcome::Different => "different",
        Outcome::DidNotFinish => "nothing differs as far as they go, but a run that did not finish is never equal to another one",
    };
    writeln!(to, "{word}")?;
    to.flush()
}

fn written(record: &Record) -> String {
    serde_json::to_string(record).unwrap_or_else(|e| e.to_string())
}

/// Time, kind of record, and the link or the part. Taken from the written form, so a new kind of record needs nothing here.
fn place(record: &Record) -> String {
    let json = serde_json::to_value(record).unwrap_or_default();
    let Some((kind, facts)) = json.as_object().and_then(|o| o.iter().next()) else { return String::new() };
    let mut text = facts["time_ns"].as_u64().map_or_else(String::new, |ns| format!("at {}.{:09} s, ", ns / 1_000_000_000, ns % 1_000_000_000));
    for name in ["link", "part", "name", "from", "to"] {
        if let Some(value) = facts[name].as_str() {
            text += &format!("{} {value}, ", if name == "name" { "part" } else { name });
        }
    }
    text + &format!("record {kind}")
}
