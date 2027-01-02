//! From a checked project to everything that one run needs.
//!
//! The checker writes the system out ([`Checker::prepared`]). This file adds what hangs on this program and this PC: the links themselves, the code that
//! would start, the limits and the speed.
//!
//! **Nothing that a project says is ignored without a word.** What this version cannot run is refused here, before anything starts,
//! and all of it at once. What does not change the exchange of data, but is not simulated either, becomes a note in the report.

use crate::forms::{Modelled, Realism, RealismOf};
use crate::lines::Files;
use crate::look::files;
use crate::watch::Pass;
use crate::{CannotStart, Lists, Speed, Wishes, trusted};
use mm_check::system::{Checked, Flat, Placed, declared};
use mm_check::{Checker, Report};
use mm_contract::{Asked, BehaviourRef, Code, How, Link, PartId, Payload, Present, System, TestSpec};
use mm_host::{Launch, Limits, Outputs, Starts};
use mm_scenario::Schedule;
use mm_types::{Time, Value as Written};
use mm_world::Bodies;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A project that can be run once.
pub struct Prepared {
    pub system: System,
    /// The tests of this run, in the order of the file.
    pub tests: Vec<TestSpec>,
    /// The project file as findings name it.
    pub file: String,
    /// What the checker found. There is no error in it.
    pub findings: Report,
    /// What the user should know about this run: sentences for the report.
    pub notes: Vec<String>,
    /// Everything that this run would start by a launch line.
    pub starts: Starts,
    /// The files of the project with their fingerprints.
    pub(crate) files: Files,
    /// What everything that can be changed is at the beginning.
    pub(crate) present: Present,
    pub(crate) bodies: Bodies,
    pub(crate) links: Vec<Box<dyn Link>>,
    pub(crate) launches: BTreeMap<PartId, Launch>,
    /// What each part that runs can put out, as its definition lists it.
    pub(crate) outputs: Outputs,
    pub(crate) limits: Limits,
    /// The speed that the project asks for.
    pub(crate) pace: Option<Speed>,
    /// How true to life each part and link is, for the report.
    pub(crate) realism: RealismOf,
    /// Full names of the computers that run a written list in place of the user's programs.
    pub(crate) stand_ins: Vec<String>,
    pub(crate) pass: Pass,
}

/// A run that the project file does not describe: the quiet pass and the generated scenario of `mechmesh test --break-links`. It has no tests of the project,
/// and no crash is expected.
pub(crate) struct Bare {
    /// None: without a scenario.
    pub name: Option<String>,
    pub events: Vec<Asked>,
    pub end: Time,
    pub pass: Pass,
}

/// Collects everything that stands in the way of a run.
struct Refusals(Vec<String>);

impl Refusals {
    fn add(&mut self, what: &str, why: impl AsRef<str>) {
        self.0.push(format!("{what}: {}. MechMesh cannot run this yet", why.as_ref()));
    }

    /// A sentence of a link or a library that already says everything.
    fn say(&mut self, sentence: String) {
        self.0.push(sentence);
    }
}

/// Reads and checks the project at `path`, a project file or its folder, and gets it ready for one run. It starts nothing.
pub fn prepare(path: &Path, checker: &mut Checker, wishes: &Wishes, lists: &Lists) -> Result<Prepared, CannotStart> {
    let read = Read::new(path, checker)?;
    read.scenario(checker, wishes, lists).map_err(CannotStart::NotYet)
}

/// A project that was read once and has no error. Each of its scenarios can be made ready from it.
pub(crate) struct Read {
    checked: Checked,
    files: Files,
}

impl Read {
    pub fn new(path: &Path, checker: &mut Checker) -> Result<Read, CannotStart> {
        let files = files(path);
        let checked = checker.system(path).map_err(CannotStart::NoProject)?;
        if checked.system.is_none() { Err(CannotStart::Findings(Box::new(checked.report))) } else { Ok(Read { checked, files }) }
    }

    /// The project file as it is written.
    pub fn project(&self) -> Option<&Written> {
        self.checked.system.as_ref().map(|flat| &flat.project)
    }

    pub fn scenario(&self, checker: &Checker, wishes: &Wishes, lists: &Lists) -> Result<Prepared, Vec<String>> {
        // The checker knows nothing of the options of a command, so the two sentences about them are made here. What else is wrong is told all the same
        let all = self.project().map(|project| project.map("scenarios")).filter(|all| !all.is_empty());
        let (mut scenario, mut end, mut no) = (wishes.scenario.as_deref(), wishes.end, vec![]);
        match all {
            Some(all) if scenario.is_none() && all.len() > 1 => {
                let names = all.keys().map(String::as_str).collect::<Vec<_>>().join(", ");
                no.push(format!("the project has several scenarios. Choose one with --scenario: {names}"));
                scenario = all.keys().next().map(String::as_str);
            }
            None if scenario.is_none() && end.is_none() => {
                no.push("the project has no scenario, so nobody says how long the run lasts. Say it with --for, for example --for 10s".into());
                end = Some(Time::ZERO);
            }
            _ => {}
        }
        self.prepared(checker, scenario, end, None, lists, no)
    }

    /// The project without its scenarios and tests.
    pub fn bare(&mut self, checker: &Checker, bare: Bare, lists: &Lists) -> Result<Prepared, Vec<String>> {
        if let Some(Written::Map(project)) = self.checked.system.as_mut().map(|flat| &mut flat.project) {
            project.retain(|key, _| key != "scenarios" && key != "tests");
        }
        let end = bare.end;
        self.prepared(checker, None, Some(end), Some(bare), lists, vec![])
    }

    fn prepared(&self, checker: &Checker, scenario: Option<&str>, end: Option<Time>, bare: Option<Bare>, lists: &Lists, no: Vec<String>) -> Result<Prepared, Vec<String>> {
        let Some(flat) = &self.checked.system else { return Err(vec![format!("{} has errors, so it cannot run", self.checked.file)]) };
        let mut work = Work { checker, flat, no: Refusals(no), notes: vec![], pace: None };
        work.time();
        let limits = work.limits();
        let mut made = match checker.prepared(&self.checked, scenario, end) {
            Ok(made) => made,
            Err(why) => {
                work.no.0.extend(why);
                return Err(work.no.0);
            }
        };
        let pass = match bare {
            Some(bare) => {
                (made.system.scenario, made.system.events) = (bare.name, bare.events);
                bare.pass
            }
            None => Pass::Judged,
        };
        if let (Some(name), Some(_)) = (&made.system.scenario, &made.script) {
            work.no.add(&format!("scenarios.{name}"), "the scenario has a script");
        }
        for test in made.tests.iter().filter(|test| !matches!(test.how, How::Look { .. })) {
            work.no.add(&format!("the test {}", test.name), "it is a script");
        }
        let (launches, outputs) = work.parts(&mut made.system, lists);
        let links = work.links(&made.system, lists);
        work.events(&made.system, &links, &made.present);
        let bodies = Bodies::new(&made.system.bodies).map_err(|why| work.no.say(why.0)).ok();
        let Work { no: Refusals(mut no), notes, pace, .. } = work;
        // Only when nothing else is wrong: it looks for an interpreter on this PC
        let starts = if no.is_empty() { Starts::new(&real(&self.checked.folder), launches.values().cloned()).map_err(|why| no.push(why)).ok() } else { None };
        let (Some(starts), Some(bodies)) = (starts, bodies) else { return Err(no) };
        let stand_ins = made.system.parts.iter().filter(|part| matches!(part.payload, Some(Payload::StandIn { .. }))).map(|part| part.name.clone()).collect();
        Ok(Prepared {
            system: made.system,
            tests: made.tests,
            file: self.checked.file.clone(),
            findings: self.checked.report.clone(),
            notes: [notes, made.notes].concat(),
            starts,
            files: self.files.clone(),
            present: made.present,
            bodies,
            links,
            launches,
            outputs,
            limits,
            pace,
            realism: realism(flat),
            stand_ins,
            pass,
        })
    }
}

fn real(folder: &Path) -> PathBuf {
    if folder.as_os_str().is_empty() { PathBuf::from(".") } else { folder.to_path_buf() }
}

struct Work<'w> {
    checker: &'w Checker,
    flat: &'w Flat,
    no: Refusals,
    notes: Vec<String>,
    pace: Option<Speed>,
}

impl Work<'_> {
    /// `time` of the project, without what the checker has read already and without `freeze_limit`.
    fn time(&mut self) {
        let time = self.flat.project.map("time");
        let mode = time.get("mode").and_then(Written::as_str);
        let pace = time.get("pace");
        match (mode, pace) {
            (Some("real"), _) => self.no.add("time.mode", "the project asks for real time"),
            (Some("fast"), Some(_)) => {
                self.notes.push("the project gives a pace (time.pace) and asks for a run as fast as possible (time.mode: fast), so the pace was not used".into())
            }
            (_, Some(pace)) => match pace.as_decimal().and_then(|n| n.to_string().parse().ok()) {
                Some(speed) => self.pace = Some(speed),
                None => self.no.say(format!("time.pace: {} cannot be used: {}", pace.show(), crate::BadSpeed)),
            },
            (Some("paced"), None) => self.pace = Some(Speed::REAL_TIME),
            _ => {}
        }
    }

    fn limits(&mut self) -> Limits {
        let mut limits = Limits::default();
        if let Some(written) = self.flat.project.map("time").get("freeze_limit") {
            match self.checker.units.nanoseconds(written).map(u64::try_from) {
                Ok(Ok(ns)) => limits.turn = Duration::from_nanos(ns),
                _ => self.no.add("time.freeze_limit", format!("{} is not a time that can be used", written.show())),
            }
        }
        limits
    }

    /// The code of every part that runs: what starts it, with its fingerprint, and what it can put out.
    fn parts(&mut self, system: &mut System, lists: &Lists) -> (BTreeMap<PartId, Launch>, Outputs) {
        let flat: BTreeMap<&str, &Placed<_>> = self.flat.parts.iter().map(|part| (part.name.as_str(), part)).collect();
        let (mut launches, mut outputs) = (BTreeMap::new(), Outputs::new());
        // By the file that is started: many parts can share one behaviour
        let mut fingerprints: BTreeMap<PathBuf, Result<String, String>> = BTreeMap::new();
        for (part, id) in system.parts.iter_mut().zip((0..).map(PartId)) {
            let Some(BehaviourRef { code, name: behaviour, .. }) = &mut part.behaviour else { continue };
            let Some(placed) = flat.get(part.name.as_str()) else { continue };
            outputs.insert(id, placed.is.def.map("outputs").keys().cloned().collect());
            match code {
                Code::BuiltIn => {
                    if let Err(why) = (lists.part)(behaviour) {
                        self.no.add(&part.name, why);
                    }
                }
                Code::Files { sha256 } => {
                    let found = placed.library.as_ref().and_then(|library| declared(library, "behaviours", behaviour));
                    let Some((home, line)) = found.and_then(|(home, how)| Some((home, how.str("launch")?))) else {
                        self.no.add(&part.name, format!("no library has the behaviour {behaviour:?}"));
                        continue;
                    };
                    let launch = Launch::new(&home.folder, line).and_then(|launch| {
                        *sha256 = fingerprints.entry(launch.file().to_path_buf()).or_insert_with(|| trusted::fingerprint(&launch)).clone()?;
                        Ok(launch)
                    });
                    match launch {
                        Ok(launch) => drop(launches.insert(id, launch)),
                        Err(why) => self.no.say(format!("{}: {why}", part.name)),
                    }
                }
            }
        }
        (launches, outputs)
    }

    /// The links themselves. Only when everything else can be run: a link that was refused already would be refused a second time.
    fn links(&mut self, system: &System, lists: &Lists) -> Vec<Box<dyn Link>> {
        if !self.no.0.is_empty() {
            return vec![];
        }
        let mut links = vec![];
        for spec in &system.links {
            let ends: Vec<_> = spec.ends.iter().filter_map(|end| Some((end.clone(), system.port(end)?.clone()))).collect();
            match (lists.link)(spec, &ends, &system.seed) {
                Ok(link) => links.push(link),
                Err(why) => self.no.say(why),
            }
        }
        links
    }

    /// Every event must be one that its link can take and that the schedule can carry. Later, in the middle of the run, a refusal would be a fault.
    fn events(&mut self, system: &System, links: &[Box<dyn Link>], present: &Present) {
        if !self.no.0.is_empty() {
            return;
        }
        for asked in &system.events {
            for (link, change) in asked.verb.does().for_links(system) {
                if let Err(why) = links[link].can_change(&change) {
                    let words = asked.written.iter().map(|(key, text)| format!("{key}: {text}")).collect::<Vec<_>>().join(", ");
                    self.no.say(format!("the event at {} ({words}) cannot happen: {why}", asked.at.map_or_else(String::new, crate::report::seconds)));
                }
            }
        }
        if let Err(why) = Schedule::new(system.events.clone(), present.clone(), system.end, system.script_reaction) {
            self.no.say(why.to_string());
        }
    }
}

/// What the definitions say about how true to life they are.
fn realism(flat: &Flat) -> RealismOf {
    let label = |way: Option<&Written>| {
        let way = way.filter(|way| way.has("modelled"))?;
        let modelled = match way.get("modelled")? {
            Written::Map(sides) => Modelled::Sides(sides.iter().map(|(side, word)| (side.clone(), word.show())).collect()),
            word => Modelled::Word(word.show()),
        };
        Some(Realism { modelled, checked: way.str("checked").map(str::to_string), not_modelled: way.list("not_modelled").iter().map(Written::show).collect() })
    };
    RealismOf {
        parts: flat.parts.iter().filter_map(|part| Some((part.name.clone(), label(Some(part.is.way_facts()))?))).collect(),
        links: flat.links.iter().filter_map(|link| Some((link.name.clone(), label(link.is.def.map("ways").get(link.is.way.as_ref()?))?))).collect(),
    }
}
