//! One run from its start to its end.

use crate::{CannotStart, How, Lists, Prepared, Processes, Report};
use mm_contract::{Code, Host, Link, PartId, Sink, SinkError, System};
use mm_engine::{CannotRun, Engine, Finish, Finished, Life, NotFinished, Order, RunError, Summary, strict_window};
use mm_host::{ChildHost, InProcess, Limits, NoPermit, Permit, Program, Router, Store, python_version};
use mm_record::FileSink;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

/// Nothing is stored.
struct Nowhere;

impl Sink for Nowhere {
    fn put(&mut self, _: &mm_contract::Record) -> Result<(), SinkError> {
        Ok(())
    }
    fn flush(&mut self) -> Result<(), SinkError> {
        Ok(())
    }
}

/// What came of the instants of a run, before anybody writes a report about it.
pub struct Drive<S> {
    /// Every part that is gone, with its full text.
    pub lives: Vec<Life>,
    /// Why the run ended early.
    pub error: Option<RunError>,
    /// The engine's summary with its verdict. None: the recording has no last line, and the run never counts as passed.
    pub summary: Option<Summary>,
    pub sink: S,
}

/// Works through all instants, as fast as possible.
pub fn drive<S: Sink>(mut engine: Engine<S>) -> Drive<S> {
    let (mut lives, mut error) = (vec![], None);
    while engine.next_time().is_some() {
        match engine.step() {
            Ok(progress) => lives.extend(progress.lives),
            Err(stopped) => {
                lives.extend(stopped.progress.lives);
                error = Some(stopped.error);
                break;
            }
        }
    }
    match engine.finish(Finish::AtEnd) {
        Ok(Finished { summary, sink, .. }) => Drive { lives, error, summary: Some(summary), sink },
        // The error of the instant says more than the one of the end, which follows from it
        Err(NotFinished { error: last, sink, .. }) => Drive { lives, error: error.or(Some(last)), summary: None, sink },
    }
}

/// Runs a project once. The answer is the report. With [`How::out`] it also lies beside the recording in that folder.
pub fn run(prepared: Prepared, how: &How, lists: &Lists) -> Result<Report, CannotStart> {
    let pc = CannotStart::Pc;
    // Before each run, and before anything is made on the disk
    let permits = if prepared.launches.is_empty() {
        vec![]
    } else {
        Store::of_the_user().map_err(pc)?.permits(&prepared.starts).map_err(|e| match e {
            NoPermit::NotTrusted => CannotStart::NotTrusted(Box::new(prepared.starts.clone())),
            NoPermit::BadStore(why) => CannotStart::Pc(why),
        })?
    };
    let python = permits.first().map(|permit| (permit.interpreter().to_path_buf(), python_version(permit)));
    let (host, hosting) = host(&prepared, how, lists, &permits).map_err(pc)?;
    let Prepared { system, file, findings, notes, links, realism, .. } = prepared;
    let sink: Box<dyn Sink> = match &how.out {
        Some(folder) => Box::new(FileSink::create(folder).map_err(|e| CannotStart::Pc(e.to_string()))?),
        None => Box::new(Nowhere),
    };
    let began = Instant::now();
    let engine = engine(&system, links, host, sink, how.order).map_err(|e| CannotStart::Pc(e.to_string()))?;
    let driven = drive(engine);
    let took = began.elapsed();
    let mut report = Report::new(&system, &file, &findings, &notes, realism, &driven, how, &hosting, python, took);
    if let Some(folder) = &how.out {
        report.store(folder);
    }
    Ok(report)
}

/// The engine as every run of milestone 1 has it: nobody runs ahead.
fn engine<S: Sink>(system: &System, links: Vec<Box<dyn Link>>, host: Box<dyn Host>, sink: S, order: Order) -> Result<Engine<S>, CannotRun> {
    Engine::new(system, links, host, sink, strict_window(system), order)
}

/// Where each part with a behaviour runs, in words for the report.
type Hosting = BTreeMap<String, &'static str>;

/// Every part with a behaviour gets its host.
fn host(prepared: &Prepared, how: &How, lists: &Lists, permits: &[Permit]) -> Result<(Box<dyn Host>, Hosting), String> {
    let (mut here, mut children, mut hosting) = (vec![], vec![], BTreeMap::new());
    for (part, id) in prepared.system.parts.iter().zip((0..).map(PartId)) {
        let Some(behaviour) = &part.behaviour else { continue };
        let place = match (&behaviour.code, how.processes) {
            (Code::BuiltIn, Processes::One) => {
                here.push((id, behaviour.name.clone()));
                "in the engine's process"
            }
            (Code::BuiltIn, Processes::Each) => {
                children.push((id, Program::built_in(behaviour.name.clone())));
                "in a process of its own"
            }
            (Code::Files { .. }, _) => {
                let permit = prepared.launches.get(&id).and_then(|launch| permits.iter().find(|p| p.launch() == launch));
                let permit = permit.ok_or_else(|| format!("this is a fault in MechMesh, not in the project: there is no permit for {}", part.name))?;
                let helper = how.helper.as_deref().ok_or("the folder with MechMesh's helper for Python parts was not found beside the program. Name it with --python-helper")?;
                children.push((id, Program::python(permit.clone(), helper)?));
                "in a process of its own, written in Python"
            }
        };
        hosting.insert(part.name.clone(), place);
    }
    Ok((router(here, children, lists, prepared.limits)?, hosting))
}

fn router(here: Vec<(PartId, String)>, children: Vec<(PartId, Program)>, lists: &Lists, limits: Limits) -> Result<Box<dyn Host>, String> {
    let mut router = Router::new();
    let ids = |of: &[(PartId, String)]| of.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    if !here.is_empty() {
        router.add(ids(&here), Box::new(InProcess::new(here, lists.part)));
    }
    if !children.is_empty() {
        let ids: Vec<PartId> = children.iter().map(|(id, _)| *id).collect();
        router.add(ids, Box::new(ChildHost::new(children, limits, &temporary())?));
    }
    Ok(Box::new(router))
}

/// Children run in an empty folder that is made for the run. It lies in the PC's folder for temporary files, and never in the project.
fn temporary() -> PathBuf {
    std::env::temp_dir()
}
