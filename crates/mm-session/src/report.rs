//! The report of a run: everything that must not stand in the recording, because it hangs on this PC, and the full texts of errors.

use crate::{Drive, How, Processes};
use mm_contract::{LifeKind, System, Verdict};
use mm_engine::{Order, RunError};
use mm_record::Folder;
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

/// The number of the form of a report.
const FORM: u32 = 0;
const FILE_NAME: &str = "report.json";

/// What came of a run.
#[derive(Clone, Debug)]
pub struct Report {
    /// As the engine found it. None: the recording has no last line, or it is [not stored](Report::not_stored). Such a run never counts as passed.
    pub verdict: Option<Verdict>,
    /// The user asked for a recording and a report, and one of them does not lie where they asked for it: one sentence. Such a run has failed.
    pub not_stored: Option<String>,
    /// The parts that are gone: name, what happened and when, and the full text.
    pub lives: Vec<(String, String, String)>,
    /// Why the run ended early, with the full text.
    pub error: Option<String>,
    /// What the user should know: what was not simulated, and what was left over at the end.
    pub notes: Vec<String>,
    /// Everything, as it lies in `report.json`.
    pub json: Json,
}

impl Report {
    #[allow(clippy::too_many_arguments, reason = "one call from one place")]
    pub(crate) fn new<S>(
        system: &System,
        file: &str,
        findings: &mm_check::Report,
        notes: &[String],
        realism: Json,
        driven: &Drive<S>,
        how: &How,
        hosting: &BTreeMap<String, &'static str>,
        python: Option<(PathBuf, Result<String, String>)>,
        took: Duration,
    ) -> Report {
        let summary = driven.summary.as_ref();
        let mut notes = notes.to_vec();
        if let Some(s) = summary {
            if s.held.get() > 0 {
                notes.push(format!("{} things that parts had planned for a later time were not done, because the run ended before", s.held));
            }
            if s.dropped.get() > 0 {
                notes.push(format!("{} things that parts had planned for a later time were dropped, because their part crashed before", s.dropped));
            }
            notes.extend(s.no_link.iter().map(|(port, n)| format!("{port} is on no link: {n} things that were sent there are lost")));
        }
        let error = driven.error.as_ref().map(|e| match e {
            RunError::NoAnswer { text, .. } if !text.is_empty() => format!("{e}. {text}"),
            _ => e.to_string(),
        });
        let verdict = summary.map(|s| s.verdict);
        let (word, reason) = match verdict {
            Some(Verdict::Passed) => ("passed", None),
            Some(Verdict::Failed(reason)) => ("failed", Some(reason)),
            Some(Verdict::Stopped) => ("stopped", None),
            None => ("did not finish", None),
        };
        let lives: Vec<_> = driven.lives.iter().map(|life| (life.record.name.clone(), went(&life.record.what, life.record.time.ns()), life.text.clone())).collect();
        let json = json!({
            "report": FORM,
            "program": env!("CARGO_PKG_VERSION"),
            "project": { "name": system.project, "file": file, "scenario": system.scenario, "seed": system.seed, "end_ns": system.end },
            "verdict": word,
            "reason": reason,
            "error": error,
            "lives": driven.lives.iter().map(|life| json!({ "record": life.record, "text": life.text })).collect::<Vec<_>>(),
            "time_ns": summary.map(|s| s.time),
            "instants": summary.map(|s| s.instants),
            "links": summary.map(|s| &s.links),
            "no_link": summary.map(|s| &s.no_link),
            "held": summary.map(|s| s.held),
            "dropped": summary.map(|s| s.dropped),
            "notes": notes,
            "checker": { "summary": findings.summary(), "findings": findings.items().iter().map(ToString::to_string).collect::<Vec<_>>() },
            "realism": realism,
            "hosting": {
                "processes": match how.processes { Processes::One => "one", Processes::Each => "each" },
                "order": match how.order {
                    Order::ByName => "by-name".to_string(),
                    Order::Reversed => "reversed".to_string(),
                    Order::Shuffled(seed) => format!("shuffled:{seed}"),
                },
                "speed": how.speed,
                "parts": hosting,
            },
            "pc": {
                "system": std::env::consts::OS,
                "processor": std::env::consts::ARCH,
                "processors": std::thread::available_parallelism().ok().map(usize::from),
                "python": python.as_ref().map(|(path, version)| json!({ "program": path.to_string_lossy(), "version": version.as_ref().unwrap_or_else(|why| why) })),
            },
            "real_time_ms": u64::try_from(took.as_millis()).unwrap_or(u64::MAX),
        });
        Report { verdict, not_stored: None, lives, error, notes, json }
    }

    /// Writes `report.json` into the folder of the recording, and looks whether both lie where the user asked for them.
    pub(crate) fn store(&mut self, folder: &Folder) {
        if let Err(why) = folder.has_the_recording() {
            self.is_not_stored(why);
        }
        let written = serde_json::to_vec_pretty(&self.json).map_err(|e| e.to_string()).and_then(|mut text| {
            text.push(b'\n');
            folder.write_new(FILE_NAME, &text)
        });
        // Where the recording is gone, the report is too, and one sentence says it
        if let Err(why) = written.map_err(|why| format!("the report could not be written: {why}")) {
            if self.not_stored.is_none() {
                self.is_not_stored(why);
            }
        }
    }

    fn is_not_stored(&mut self, why: String) {
        (self.json["verdict"], self.json["reason"]) = (json!("failed"), json!("cannot-record"));
        if self.error.is_none() {
            self.json["error"] = json!(why);
        }
        (self.verdict, self.not_stored) = (None, Some(why));
    }
}

fn went(what: &LifeKind, ns: u64) -> String {
    let at = format!("at {}.{:09} s", ns / 1_000_000_000, ns % 1_000_000_000);
    match what {
        LifeKind::Crashed(kind) => format!("crashed {at} ({})", String::from(kind.clone())),
        LifeKind::Refused => format!("refused to run {at}"),
        LifeKind::NoAnswer => format!("gave no answer {at}"),
        LifeKind::MessageTooLong => format!("could not be told what happened {at}"),
    }
}
