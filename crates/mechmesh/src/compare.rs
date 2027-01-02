//! `mechmesh compare`: are two recordings of runs equal, and if not, where is the first difference?

use crate::fail;
use crate::run::plain;
use mm_contract::{Phase, Record};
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

/// Time, kind of record, and what it is about. Taken from the written form, so a new kind of record needs nothing here.
fn place(record: &Record) -> String {
    let json = serde_json::to_value(record).unwrap_or_default();
    let Some((kind, facts)) = json.as_object().and_then(|o| o.iter().next()) else { return String::new() };
    let mut text = facts["time_ns"].as_u64().map_or_else(String::new, |ns| format!("at {}.{:09} s, ", ns / 1_000_000_000, ns % 1_000_000_000));
    match record {
        Record::Test(test) => return format!("the test {}", plain(&test.name)),
        // An event has no name. The words of the project file say which one it is
        Record::Asked(asked) => {
            let words: Vec<String> = asked.written.iter().map(|(key, value)| format!("{key}: {value}")).collect();
            return text + &format!("the event {}", plain(&words.join(", ")));
        }
        Record::Event(event) => {
            let does = serde_json::to_string(&event.does).unwrap_or_default();
            let of = if event.phase == Phase::Undo { "the end of event" } else { "event" };
            return text + &format!("{of} {} by {}, {does}", event.number.get(), facts["by"].as_str().unwrap_or_default());
        }
        _ => {}
    }
    for name in ["link", "part", "name", "from", "to"] {
        if let Some(value) = facts[name].as_str() {
            text += &format!("{} {value}, ", if name == "name" { "part" } else { name });
        }
    }
    text + &format!("record {kind}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the lines of a recording have them.
    #[test]
    fn a_difference_names_its_place() {
        for (line, name) in [
            (r#"{"test":{"name":"arrives","result":"passed","looks":3}}"#, "the test arrives"),
            (
                r#"{"asked":{"time_ns":2000000000,"by":"scenario","number":0,"verb":{"cut":{"link":"can"}},"written":{"cut":"can","for":"1s"},"for_ns":1000000000}}"#,
                "at 2.000000000 s, the event cut: can, for: 1s",
            ),
            (
                r#"{"event":{"time_ns":3000000000,"by":"scenario","number":4,"phase":"undo","does":{"link":{"link":"can","change":"restore"}}}}"#,
                r#"at 3.000000000 s, the end of event 4 by scenario, {"link":{"link":"can","change":"restore"}}"#,
            ),
            (r#"{"report":{"time_ns":5,"link":"can","to":"computer.can0","what":{"queue_full":{"count":2}}}}"#, "at 0.000000005 s, link can, to computer.can0, record report"),
        ] {
            assert_eq!(place(&serde_json::from_str(line).unwrap()), name);
        }
    }
}
