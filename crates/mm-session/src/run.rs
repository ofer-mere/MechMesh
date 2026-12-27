//! One run from its start to its end.

use crate::conduct::{Begin, conduct};
use crate::lines::Speed;
use crate::live::{Live, Seen};
use crate::{CannotStart, How, Lists, Prepared, Processes, Report, trusted};
use mm_contract::{Code, Host, Link, PartId, Sink, SinkError, System};
use mm_engine::{CannotRun, Engine, Life, Order, RunError, Summary, strict_window};
use mm_host::{ChildHost, InProcess, Limits, Permit, Program, Router};
use mm_record::Folder;
use serde_json::Value as Json;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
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
pub fn drive<S: Sink>(engine: Engine<S>) -> Drive<S> {
    alone(engine, Speed::Max)
}

/// Works through all instants without a client.
fn alone<S: Sink>(engine: Engine<S>, speed: Speed) -> Drive<S> {
    // As long as `nobody` is there the run goes on, and it never says anything
    let (nobody, asks) = mpsc::channel();
    let (driven, _) = conduct(engine, Begin { end: mm_types::Time::ZERO, speed, paused: false }, &asks, None);
    drop(nobody);
    driven
}

/// A run in which nothing has happened yet.
pub(crate) struct Begun {
    pub engine: Engine<Box<dyn Sink>>,
    pub speed: Speed,
    pub about: About,
    /// The folder for temporary files that parts in processes of their own run in. It goes with the engine.
    pub temporary: Option<PathBuf>,
}

/// Everything that the report says beside what happened.
pub(crate) struct About {
    pub system: System,
    file: String,
    findings: mm_check::Report,
    notes: Vec<String>,
    realism: Json,
    limits: Limits,
    how: How,
    hosting: Hosting,
    python: Option<(PathBuf, Result<String, String>)>,
    /// Where the recording goes. None: nowhere.
    folder: Option<Folder>,
    began: Instant,
}

/// Asks for the user's permits, makes the folder and the host, and writes the first line of the recording. The first instant starts the parts.
/// `live` gets every record too.
pub(crate) fn begin(prepared: Prepared, how: &How, lists: &Lists, live: Option<Arc<Live>>) -> Result<Begun, CannotStart> {
    let pc = CannotStart::Pc;
    // Before each run, and before anything is made on the disk
    let permits = trusted::permits(&prepared.starts)?;
    let python = trusted::python(&permits);
    let (host, hosting, temporary) = host(&prepared, how, lists, &permits).map_err(pc)?;
    let Prepared { system, file, findings, mut notes, links, limits, realism, pace, .. } = prepared;
    let speed = how.speed.or(pace).unwrap_or(Speed::Max);
    if let Some(pace) = pace.filter(|pace| *pace != speed) {
        notes.push(format!("the project asks for the speed {pace} (time.pace), and this run was started with the speed {speed}"));
    }
    let (folder, mut sink): (_, Box<dyn Sink>) = match &how.out {
        Some(path) => {
            let (folder, file) = Folder::create(path).map_err(|e| CannotStart::Pc(e.to_string()))?;
            // A part in a process of its own can hang, and a client can go away. What was recorded is on the disk before anybody waits for them
            let file = if temporary.is_some() || live.is_some() { file.write_through() } else { file };
            (Some(folder), Box::new(file))
        }
        None => (None, Box::new(Nowhere)),
    };
    if let Some(live) = live {
        sink = Box::new(Seen { to: sink, live });
    }
    let began = Instant::now();
    let engine = engine(&system, links, host, sink, how.order).map_err(|e| CannotStart::Pc(e.to_string()))?;
    let how = How { speed: Some(speed), ..how.clone() };
    Ok(Begun { engine, speed, about: About { system, file, findings, notes, realism, limits, how, hosting, python, folder, began }, temporary })
}

impl About {
    /// The report of the run. With [`How::out`] it also lies beside the recording in that folder.
    pub fn report<S>(mut self, driven: &Drive<S>) -> Report {
        let took = self.began.elapsed();
        if let Some(RunError::NoAnswer { .. }) = driven.error {
            self.notes.push(format!("a part has {:?} of the PC's time for each answer. The project can change that with time.freeze_limit", self.limits.turn));
        }
        let About { system, file, findings, notes, realism, how, hosting, python, folder, .. } = self;
        let mut report = Report::new(&system, &file, &findings, &notes, realism, driven, &how, &hosting, python, took);
        if let Some(folder) = &folder {
            report.store(folder);
        }
        report
    }
}

/// Runs a project once. The answer is the report. With [`How::out`] it also lies beside the recording in that folder.
pub fn run(prepared: Prepared, how: &How, lists: &Lists) -> Result<Report, CannotStart> {
    let Begun { engine, speed, about, .. } = begin(prepared, how, lists, None)?;
    Ok(about.report(&alone(engine, speed)))
}

/// The engine as every run of milestone 1 has it: nobody runs ahead.
fn engine<S: Sink>(system: &System, links: Vec<Box<dyn Link>>, host: Box<dyn Host>, sink: S, order: Order) -> Result<Engine<S>, CannotRun> {
    Engine::new(system, links, host, sink, strict_window(system), order)
}

/// Where each part with a behaviour runs, in words for the report.
type Hosting = BTreeMap<String, &'static str>;

/// A host for all parts, where each part runs, and the folder of those in processes of their own, if there are any.
type Hosted = (Box<dyn Host>, Hosting, Option<PathBuf>);

/// Every part with a behaviour gets its host.
fn host(prepared: &Prepared, how: &How, lists: &Lists, permits: &[Permit]) -> Result<Hosted, String> {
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
                let launch = prepared.launches.get(&id).ok_or_else(|| format!("this is a fault in MechMesh, not in the project: {} has no launch line", part.name))?;
                children.push((id, trusted::program(launch, permits)?));
                "in a process of its own, written in Python"
            }
        };
        hosting.insert(part.name.clone(), place);
    }
    let (router, temporary) = router(here, children, lists, prepared)?;
    Ok((router, hosting, temporary))
}

fn router(here: Vec<(PartId, String)>, children: Vec<(PartId, Program)>, lists: &Lists, prepared: &Prepared) -> Result<(Box<dyn Host>, Option<PathBuf>), String> {
    let mut router = Router::new();
    let mut folder = None;
    let ids = |of: &[(PartId, String)]| of.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    if !here.is_empty() {
        router.add(ids(&here), Box::new(InProcess::new(here, lists.part).with_outputs(prepared.outputs.clone())));
    }
    if !children.is_empty() {
        let ids: Vec<PartId> = children.iter().map(|(id, _)| *id).collect();
        let host = ChildHost::new(children, prepared.limits, &temporary())?.with_outputs(prepared.outputs.clone());
        folder = Some(host.folder().to_path_buf());
        router.add(ids, Box::new(host));
    }
    Ok((Box::new(router), folder))
}

/// Children run in an empty folder that is made for the run. It lies in the PC's folder for temporary files, and never in the project.
fn temporary() -> PathBuf {
    std::env::temp_dir()
}

// The project `tie` names a part in Python, and those run on Linux only
#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::{Wishes, prepare};
    use mm_contract::{Advance, Done, Next, Output, Part, Record, Refuse, Start, Turn, Value};
    use mm_record::MemorySink;

    /// The judge of the project `tie` once more, as a built-in part: it puts out the order of its arrivals in each instant.
    struct Judge;

    impl Part for Judge {
        fn start(&mut self, start: &Start) -> Result<Turn, Refuse> {
            Ok(Turn::Done(Done::new(start.part, Next::OnlyOnArrival)))
        }
        fn advance(&mut self, advance: &Advance) -> Turn {
            let mut done = Done::new(advance.part, Next::OnlyOnArrival);
            let order: Vec<_> = advance.arrivals.iter().map(|a| a.port.as_str()).collect();
            done.outputs.push(Output::new(advance.time, "order", Value::from(order.join(" "))));
            Turn::Done(done)
        }
    }

    fn make(behaviour: &str) -> Result<Box<dyn Part>, String> {
        if behaviour == "serial-stream" { mm_parts::make(behaviour) } else { Ok(Box::new(Judge)) }
    }

    /// Runs `tie`, with the engine as it is or without its sorting. Gives the records and every order that the judge saw.
    fn tie(order: Order, sorts: bool) -> (Vec<Record>, Vec<Value>) {
        let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let mut checker = mm_check::Checker::new(mm_check::Places { core: root.join("library"), root, sources: None });
        let lists = Lists { part: make, ..Lists::default() };
        let project = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/projects/tie");
        let Prepared { system, links, .. } = prepare(&project, &mut checker, &Wishes::default(), &lists).unwrap();
        let parts = system.parts.iter().zip((0..).map(PartId)).map(|(part, id)| (id, part.behaviour.as_ref().unwrap().name.clone()));
        let engine = engine(&system, links, Box::new(InProcess::new(parts, make)), MemorySink::default(), order).unwrap();
        let driven = drive(if sorts { engine } else { engine.unsorted_for_tests() });
        assert!(driven.error.is_none());
        let orders = driven.sink.records.iter().filter_map(|r| if let Record::Part(p) = r { p.outputs.get("order").cloned() } else { None }).collect();
        (driven.sink.records, orders)
    }

    #[test]
    fn an_engine_that_sorts_nothing_is_found_on_tie() {
        let all = [Order::ByName, Order::Reversed, Order::Shuffled(1), Order::Shuffled(2)];
        let right = |orders: &[Value]| !orders.is_empty() && orders.iter().all(|o| *o == Value::from("a b"));
        let first = tie(Order::ByName, true);
        for order in all {
            let found = tie(order, true);
            assert!(right(&found.1) && found.0 == first.0, "{order:?}");
        }
        // The control: the same test finds an engine without the sorting, by the fixed value and by the recording
        let unsorted: Vec<_> = all.map(|order| tie(order, false)).into();
        assert!(unsorted.iter().any(|u| !right(&u.1)), "the fixed value found nothing");
        assert!(unsorted.iter().any(|u| u.0 != unsorted[0].0), "all orders gave one recording");
    }
}
