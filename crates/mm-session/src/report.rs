//! The report of a run: everything that a page needs to show it, and what must not stand in the recording, because it hangs on this PC.

use crate::forms::{GeneratedPart, Hosting, NotBrokenLink, Pc, ProcessesWord, ProjectFacts, Python, ReportFile, ReportForm, StretchLine, StretchWord, TestLine};
use crate::lines::{LifeEvent, Reason, VerdictWord};
use crate::run::About;
use crate::{Drive, Processes};
use mm_contract::{By, EndReason, LifeKind, Moves, TestResult, Value, Verb, Verdict, WrittenEvent};
use mm_engine::{Order, RunError};
use mm_record::Folder;
use mm_scenario::{Generated, StretchKind, TestOutcome};
use mm_types::{Count, Time};
use std::time::Duration;

const FILE_NAME: &str = "report.json";
/// What everybody must know who sees a body move in this version.
pub(crate) const ABOUT_PATHS: &str = "The bodies follow written paths. They do not react to the drives.";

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
    /// Everything, as it lies in `report.json`.
    pub file: ReportFile,
}

impl Report {
    pub(crate) fn new<S>(about: About, driven: &Drive<S>, took: Duration) -> Report {
        let About { system, tests, files, findings, mut notes, realism, stand_ins, how, python, too_late, generated, .. } = about;
        let (summary, seen) = (driven.summary.as_ref(), &driven.seen);
        if let Some(s) = summary {
            if s.held.get() > 0 {
                notes.push(format!("{} things that parts had planned for a later time were not done, because the run ended before", s.held));
            }
            if s.dropped.get() > 0 {
                notes.push(format!(
                    "{} things that parts had planned for a later time were dropped, because their part crashed, lost its power or was started again before",
                    s.dropped
                ));
            }
            notes.extend(s.no_link.iter().map(|(port, n)| format!("{port} is on no link: {n} things that were sent there are lost")));
        }
        for asked in &too_late {
            let what = asked.written.iter().find(|(key, _)| is_verb(key)).map_or_else(String::new, |(verb, on)| format!("{verb}: {on}, "));
            notes.push(format!("an event comes after the end of the run, so it did nothing: {what}at: {}", asked.at.map_or_else(String::new, seconds)));
        }
        let error = driven.error.as_ref().map(|e| match e {
            RunError::NoAnswer { text, .. } if !text.is_empty() => format!("{e}. {text}"),
            _ => e.to_string(),
        });
        let verdict = summary.map(|s| s.verdict);
        let (word, reason) = match verdict {
            Some(Verdict::Passed) => (Some(VerdictWord::Passed), None),
            Some(Verdict::Failed(reason)) => (Some(VerdictWord::Failed), Some(Reason::from(reason))),
            Some(Verdict::Stopped) => (Some(VerdictWord::Stopped), None),
            None => (None, None),
        };
        let needs = |name: &str| tests.iter().find(|test| test.name == name).map(|test| test.needs.clone()).unwrap_or_default();
        let test = |TestOutcome { record, sentence, .. }: &TestOutcome| TestLine {
            name: record.name.clone(),
            result: record.result,
            text: sentence.clone(),
            looks: record.looks,
            first: record.first,
            value: record.value.clone(),
            needs: needs(&record.name),
        };
        let live = |life: &mm_engine::Life| LifeEvent { part: life.record.name.clone(), time: life.record.time, what: life.record.what.clone(), text: life.text.clone() };
        let (generated, not_broken) = generated.map_or((None, vec![]), |generated| (Some(stretches(&generated)), not_broken(generated)));
        let file = ReportFile {
            form: ReportForm::One,
            program: env!("CARGO_PKG_VERSION").into(),
            project: ProjectFacts { name: system.project.clone(), files, seed: system.seed.clone() },
            scenario: system.scenario.clone(),
            verdict: word,
            reason,
            text: error.clone().or_else(|| sentence(driven)),
            time: summary.map(|s| s.time).or(seen.until),
            end: system.end,
            realism,
            stand_ins,
            about_paths: system.bodies.iter().any(|body| matches!(body.moves, Moves::Path { .. })).then(|| ABOUT_PATHS.to_string()),
            tests: seen.tests.iter().map(test).collect(),
            events: seen.asked.clone(),
            by_hand: seen.asked.iter().filter(|asked| asked.by == By::Hand).map(|asked| line(asked.time, &asked.verb, &asked.written)).collect(),
            too_late,
            generated,
            not_broken,
            links: seen.links.clone(),
            lives: driven.lives.iter().map(live).collect(),
            notes,
            findings: findings.items().iter().map(ToString::to_string).collect(),
            hosting: Hosting {
                processes: match how.processes {
                    Processes::One => ProcessesWord::One,
                    Processes::Each => ProcessesWord::Each,
                },
                order: match how.order {
                    Order::ByName => "by-name".to_string(),
                    Order::Reversed => "reversed".to_string(),
                    Order::Shuffled(seed) => format!("shuffled:{seed}"),
                },
                speed: how.speed,
            },
            pc: Pc {
                system: std::env::consts::OS.into(),
                processor: std::env::consts::ARCH.into(),
                processors: std::thread::available_parallelism().ok().and_then(|n| u32::try_from(n.get()).ok()),
                python: python.map(|(path, version)| Python { program: path.to_string_lossy().into_owned(), version: version.unwrap_or_else(|why| why) }),
            },
            real_time_ms: u64::try_from(took.as_millis()).ok().and_then(|ms| Count::new(ms).ok()).unwrap_or(Count::MAX),
        };
        let lives = driven.lives.iter().map(|life| (life.record.name.clone(), went(&life.record.what, life.record.time), life.text.clone())).collect();
        Report { verdict, not_stored: None, lives, error, file }
    }

    /// Writes `report.json` into the folder of the recording, and looks whether both lie where the user asked for them.
    pub(crate) fn store(&mut self, folder: &Folder) {
        if let Err(why) = folder.has_the_recording() {
            self.is_not_stored(why);
        }
        let written = serde_json::to_vec_pretty(&self.file).map_err(|e| e.to_string()).and_then(|mut text| {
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
        (self.file.verdict, self.file.reason) = (Some(VerdictWord::Failed), Some(Reason::CannotRecord));
        if self.error.is_none() {
            self.file.text = Some(why.clone());
        }
        (self.verdict, self.not_stored) = (None, Some(why));
    }
}

/// Why a run that came to its end did not pass.
pub(crate) fn sentence<S>(driven: &Drive<S>) -> Option<String> {
    let of_tests = |result: TestResult| {
        let mut all = driven.seen.tests.iter().filter(|test| test.record.result == result);
        let first = all.next()?;
        Some(match all.count() {
            0 => format!("The test {}.", first.sentence),
            1 => format!("The test {}. One more test did the same.", first.sentence),
            more => format!("The test {}. {more} more tests did the same.", first.sentence),
        })
    };
    match driven.summary.as_ref()?.verdict {
        Verdict::Failed(EndReason::Crashed) => {
            let part = driven.lives.iter().rev().find(|life| matches!(life.record.what, LifeKind::Crashed(_))).map_or("", |life| &life.record.name);
            Some(format!("The part {part} crashed, and nothing in the project expects that."))
        }
        Verdict::Failed(EndReason::TestFailed) => of_tests(TestResult::Failed),
        Verdict::Failed(EndReason::TestInvalid) => of_tests(TestResult::Invalid),
        _ => None,
    }
}

fn stretches(generated: &Generated) -> GeneratedPart {
    let word = |kind: StretchKind| match kind {
        StretchKind::Slow => StretchWord::Slow,
        StretchKind::Cut => StretchWord::Cut,
        StretchKind::Repaired => StretchWord::Repaired,
        _ => StretchWord::Normal,
    };
    let line = |stretch: &mm_scenario::Stretch| StretchLine { link: stretch.link.clone(), kind: word(stretch.kind), from: stretch.from, to: stretch.to };
    GeneratedPart { stretches: generated.stretches.iter().map(line).collect() }
}

fn not_broken(generated: Generated) -> Vec<NotBrokenLink> {
    generated.not_broken.into_iter().map(|link| NotBrokenLink { link: link.link, why: link.why }).collect()
}

/// A moment or a length in seconds, with the digits that it has.
pub(crate) fn seconds(t: Time) -> String {
    let text = format!("{}.{:09}", t.ns() / 1_000_000_000, t.ns() % 1_000_000_000);
    format!("{} s", text.trim_end_matches('0').trim_end_matches('.'))
}

fn went(what: &LifeKind, t: Time) -> String {
    let at = format!("at {}.{:09} s", t.ns() / 1_000_000_000, t.ns() % 1_000_000_000);
    match what {
        LifeKind::Crashed(kind) => format!("crashed {at} ({})", String::from(kind.clone())),
        LifeKind::Refused => format!("refused to run {at}"),
        LifeKind::NoAnswer => format!("gave no answer {at}"),
        LifeKind::MessageTooLong => format!("could not be told what happened {at}"),
    }
}

// ---- events as lines of the project file -----------------------------------------------------------------------------------------

/// The keys of an event that do not say what is done. All others do.
const MORE: [&str; 5] = ["to", "from", "as", "over", "for"];

fn is_verb(key: &str) -> bool {
    !MORE.contains(&key)
}

/// One event as a line for `events` of a scenario, with its moment in whole nanoseconds. In the project file it does the same again.
pub(crate) fn line(at: Time, verb: &Verb, written: &WrittenEvent) -> String {
    let is_text = matches!(verb, Verb::Set { to: Value::Text(_), .. });
    let verbs = written.iter().filter(|(key, _)| is_verb(key));
    let more = MORE.iter().filter_map(|key| written.get_key_value(*key));
    let all: String = verbs.chain(more).map(|(key, text)| format!(", {key}: {}", scalar(text, is_text && key == "to"))).collect();
    format!("- {{ at: {}ns{all} }}", at.ns())
}

/// A value between `{` and `}` of the project file. `is_text`: it is a text for the part too, so it must not be read as a number or a switch.
fn scalar(text: &str, is_text: bool) -> String {
    let begins = text.chars().next().is_some_and(|c| c.is_alphanumeric() || (c == '-' && text[1..].starts_with(|c: char| c.is_ascii_digit())));
    let is_plain = begins && text.chars().all(|c| c.is_alphanumeric() || "_./%+-".contains(c));
    let word = text.to_lowercase();
    let is_other = !text.starts_with(char::is_alphabetic) || ["true", "false", "null", "yes", "no", "on", "off", "y", "n"].contains(&word.as_str());
    // A text of JSON is a text of YAML
    if is_plain && !(is_text && is_other) { text.to_string() } else { serde_json::Value::from(text).to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mm_contract::Target;

    fn t(ns: u64) -> Time {
        Time::new(ns).unwrap()
    }

    fn written(words: &[(&str, &str)], verb: Verb) -> String {
        line(t(5_000_000_001), &verb, &words.iter().map(|(key, text)| (key.to_string(), text.to_string())).collect())
    }

    #[test]
    fn an_event_as_a_line_of_the_file() {
        let set = |to: Value| Verb::Set { on: Target::Setting { part: "a".into(), key: "b".into() }, to };
        let cut = Verb::Cut { link: "bus".into() };
        assert_eq!(written(&[("for", "2s"), ("cut", "robot/bus")], cut), "- { at: 5000000001ns, cut: robot/bus, for: 2s }");
        let words = |to| [("for", "3s"), ("over", "1s"), ("set", "a.b"), ("to", to)];
        assert_eq!(written(&words("5%"), set(1u32.into())), "- { at: 5000000001ns, set: a.b, to: 5%, over: 1s, for: 3s }");
        assert_eq!(written(&words("-2.5mV"), set(1u32.into())), "- { at: 5000000001ns, set: a.b, to: -2.5mV, over: 1s, for: 3s }");
        let to = |text: &str| written(&[("set", "a.b"), ("to", text)], set(text.into())).split_once("to: ").unwrap().1.trim_end_matches(" }").to_string();
        for (text, line) in [
            ("left", "left"),
            ("true", "\"true\""),
            ("12", "\"12\""),
            ("", "\"\""),
            ("a: b", "\"a: b\""),
            ("x }, { y", "\"x }, { y\""),
            ("say \"no\"", "\"say \\\"no\\\"\""),
            ("two\nlines", "\"two\\nlines\""),
            ("# none", "\"# none\""),
        ] {
            assert_eq!(to(text), line);
            // The reader of the project file gives the text back
            let (data, _) = mm_format::load(&format!("x: {line}\n")).unwrap();
            assert_eq!(data.text("x"), text);
        }
        assert_eq!(written(&[("set", "a.b"), ("to", "true")], set(true.into())), "- { at: 5000000001ns, set: a.b, to: true }");
    }

    #[test]
    fn a_moment_in_seconds() {
        for (ns, text) in [(0, "0 s"), (10_000_000_000, "10 s"), (1_500_000_000, "1.5 s"), (1, "0.000000001 s")] {
            assert_eq!(seconds(t(ns)), text);
        }
    }
}
