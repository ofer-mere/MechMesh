//! All scenarios of a project, one after the other, each judged: what `mechmesh test` does.
//!
//! The project is read and checked once, and every scenario is made ready before the first one runs. So what is wrong is told at once, and not after an
//! hour. A scenario that fails does not stop the next one.

use crate::forms::{ScenarioResult, Tests, TestsForm};
use crate::prepare::{Bare, Read};
use crate::run::{alone, begin};
use crate::watch::Pass;
use crate::{CannotStart, How, Lists, Prepared, Report, Wishes, trusted};
use mm_check::Checker;
use mm_contract::Verdict;
use mm_scenario::{Generated, Quiet, generate};
use mm_types::Time;
use std::collections::BTreeSet;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

const FILE_NAME: &str = "tests.json";
/// The name of the scenario that MechMesh makes itself.
const BREAK_LINKS: &str = "break-links";

/// What the user asks of `mechmesh test`, beside the project.
#[derive(Clone, Debug, Default)]
pub struct TestWishes {
    /// Names of scenarios. Empty: all of the project. They run in the order of the file, each once.
    pub scenarios: Vec<String>,
    /// How long a project without scenarios runs. With scenarios it is refused, because each says its own length.
    pub length: Option<Time>,
    /// One scenario more, which breaks every link.
    pub break_links: bool,
}

/// One scenario that had its turn.
pub struct Tested<'t> {
    /// Empty: the project without a scenario.
    pub name: &'t str,
    /// None: it could not begin. The sentences say why.
    pub report: Result<&'t Report, &'t [String]>,
    /// The scenario that MechMesh made, as the project file would hold it. None: it stands there already.
    pub written: Option<String>,
}

/// What came of all scenarios.
pub struct Suite {
    /// As it lies in `tests.json`.
    pub tests: Tests,
    /// The folder with `tests.json`, and with one folder for each scenario.
    pub folder: PathBuf,
    /// How many results there are.
    pub judged: usize,
    /// Every scenario passed, and everything is stored.
    pub passed: bool,
    /// `tests.json` could not be written: one sentence.
    pub not_stored: Option<String>,
}

/// Runs the scenarios of a project and judges each. `tell` hears of each as soon as it is over.
///
/// `out`: a new or an empty folder. Without it a new folder in the PC's folder for temporary files. [`How::out`] does not count here.
///
/// An error means that nothing was judged: nothing has started, and nothing is stored.
pub fn test(project: &Path, checker: &mut Checker, wishes: &TestWishes, how: &How, lists: &Lists, out: Option<&Path>, tell: &mut dyn FnMut(&Tested)) -> Result<Suite, CannotStart> {
    let mut read = Read::new(project, checker)?;
    let (names, judges) = chosen(&read, wishes)?;
    let own_name = own_name(&read);
    let mut ready: Vec<(String, Ready)> = vec![];
    for name in names {
        let wishes = Wishes { scenario: Some(name.clone()).filter(|name| !name.is_empty()), end: wishes.length };
        let prepared = read.scenario(checker, &wishes, lists);
        ready.push((name, prepared));
    }
    let quiet = if wishes.break_links {
        let end = Time::new(Quiet::LENGTH_NS).unwrap_or(Time::MAX);
        Some(read.bare(checker, Bare { name: None, events: vec![], end, pass: Pass::Quiet }, lists))
    } else {
        None
    };
    let everything = || ready.iter().map(|(_, one)| one).chain(&quiet);
    let Some(one) = everything().find_map(|one| one.as_ref().ok()) else {
        // Most of it stands in the way of every scenario
        let mut told = BTreeSet::new();
        let why = everything().filter_map(|one| one.as_ref().err()).flatten().filter(|why| told.insert(why.as_str()));
        return Err(CannotStart::NotYet(why.cloned().collect()));
    };
    let breaks = quiet.iter().flatten().any(|one| one.system.links.iter().any(|link| link.break_test.is_some()));
    if !judges && !breaks {
        let why = if wishes.break_links { "there is no test, and no link says how it can be broken" } else { "there is no test" };
        return Err(CannotStart::NotYet(vec![format!("{why}, so nothing was run")]));
    }
    // All scenarios have the same parts, so this answer holds for all of them
    trusted::permits(&one.starts)?;

    let suite = Suite { tests: Tests { form: TestsForm::One, scenarios: vec![] }, folder: folder(out).map_err(CannotStart::Pc)?, judged: 0, passed: true, not_stored: None };
    let mut all = All { suite, how, lists, taken: BTreeSet::new(), tell };
    for (name, prepared) in ready {
        all.run(&name, prepared, None);
    }
    if let Some(quiet) = quiet {
        let mut written = None;
        let broken = match quiet.and_then(|quiet| look_first(quiet, how, lists)) {
            Ok((seen, note)) => {
                let generated = generate(seen);
                written = Some(as_written(&own_name, &generated));
                let bare = Bare { name: Some(own_name.clone()), events: generated.events.clone(), end: generated.end, pass: Pass::Breaking(generated) };
                read.bare(checker, bare, lists).map(|mut prepared| {
                    prepared.notes.extend(note);
                    prepared
                })
            }
            Err(why) => Err(why),
        };
        all.run(&own_name, broken, written);
    }
    Ok(all.finish())
}

/// A run that can begin, or the sentences that say why not.
type Ready = Result<Prepared, Vec<String>>;

/// The names of the scenarios in the order of the file, and whether there is a test in any of them. An empty name: the project without one. No name: only the
/// links are broken.
fn chosen(read: &Read, wishes: &TestWishes) -> Result<(Vec<String>, bool), CannotStart> {
    let no = |why: String| Err(CannotStart::NotYet(vec![why]));
    let Some(project) = read.project() else { return Ok((vec![], false)) };
    let (all, common) = (project.map("scenarios"), !project.map("tests").is_empty());
    if let Some(name) = wishes.scenarios.iter().find(|name| !all.contains_key(*name)) {
        let names = all.keys().map(String::as_str).collect::<Vec<_>>().join(", ");
        return no(if all.is_empty() {
            format!("there is no scenario {name:?}: the project has none")
        } else {
            format!("there is no scenario {name:?}. The project has: {names}")
        });
    }
    if all.is_empty() {
        return match wishes.length {
            Some(_) => Ok((vec![String::new()], common)),
            None if wishes.break_links => Ok((vec![], false)),
            None => no("the project has no scenario. Say how long with --for, for example --for 10s, or write a scenario with a duration".into()),
        };
    }
    if wishes.length.is_some() {
        return no("--for is only for a project without scenarios: each scenario of this project says its own length with its duration".into());
    }
    let mine = all.iter().filter(|(name, _)| wishes.scenarios.is_empty() || wishes.scenarios.contains(name));
    let judges = common || mine.clone().any(|(_, scenario)| !scenario.map("tests").is_empty());
    Ok((mine.map(|(name, _)| name.clone()).collect(), judges))
}

/// A name for the scenario of MechMesh that the project does not use.
fn own_name(read: &Read) -> String {
    let is_taken = |name: &String| read.project().is_some_and(|project| project.map("scenarios").contains_key(name));
    let others = (2u32..).map(|n| format!("{BREAK_LINKS}-{n}"));
    std::iter::once(BREAK_LINKS.to_string()).chain(others).find(|name| !is_taken(name)).unwrap_or_default()
}

/// The first pass. The second part of the answer is a note for the report, if this pass did not come to its end as it should.
fn look_first(prepared: Prepared, how: &How, lists: &Lists) -> Result<(Quiet, Option<String>), Vec<String>> {
    let begun = begin(prepared, &How { out: None, ..how.clone() }, lists, None).map_err(|why| vec![why.to_string()])?;
    let driven = alone(begun.engine, begun.speed, begun.watch);
    let why = driven.error.as_ref().map(ToString::to_string).or_else(|| crate::report::sentence(&driven));
    let note = why.map(|why| format!("the first pass, which only measures how often something arrives, did not end as it should: {why}"));
    let quiet = driven.seen.quiet.ok_or_else(|| vec!["this is a fault in MechMesh, not in the project: nobody looked at the first pass".to_string()])?;
    Ok((quiet, note))
}

/// The generated scenario as the project file would hold it.
fn as_written(name: &str, generated: &Generated) -> String {
    let mut text = format!("scenarios:\n  {name}:\n    duration: {}ns\n    events:\n", generated.end.ns());
    for asked in &generated.events {
        text += &format!("      {}\n", crate::report::line(asked.at.unwrap_or(Time::ZERO), &asked.verb, &asked.written));
    }
    text
}

struct All<'a> {
    suite: Suite,
    how: &'a How,
    lists: &'a Lists,
    /// The names of folders, in small letters: some PCs do not tell `A` from `a`.
    taken: BTreeSet<String>,
    tell: &'a mut dyn FnMut(&Tested),
}

impl All<'_> {
    fn run(&mut self, name: &str, prepared: Ready, written: Option<String>) {
        let folder = self.folder(name);
        let how = How { out: Some(self.suite.folder.join(&folder)), ..self.how.clone() };
        let done = prepared.and_then(|prepared| {
            crate::run(prepared, &how, self.lists).map_err(|why| match why {
                CannotStart::NotYet(why) => why,
                why => vec![why.to_string()],
            })
        });
        let mut result = ScenarioResult { name: name.into(), folder, verdict: None, reason: None, text: None };
        match &done {
            Ok(report) => {
                (result.verdict, result.reason, result.text) = (report.file.verdict, report.file.reason, report.file.text.clone());
                self.suite.judged += report.file.tests.len();
                self.suite.passed &= report.verdict == Some(Verdict::Passed);
            }
            Err(why) => {
                result.text = Some(why.join("\n"));
                self.suite.passed = false;
            }
        }
        self.suite.tests.scenarios.push(result);
        (self.tell)(&Tested { name, report: done.as_ref().map_err(Vec::as_slice), written });
    }

    /// The name of a folder for a scenario. A name can hold signs that no folder may have.
    fn folder(&mut self, name: &str) -> String {
        let name: String = name.chars().take(60).map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
        let name = if name.is_empty() { "run".to_string() } else { name };
        let all = std::iter::once(name.clone()).chain((2u32..).map(|n| format!("{name}-{n}")));
        let free = all.into_iter().find(|name| !self.taken.contains(&name.to_lowercase())).unwrap_or(name);
        self.taken.insert(free.to_lowercase());
        free
    }

    fn finish(mut self) -> Suite {
        let path = self.suite.folder.join(FILE_NAME);
        let written = serde_json::to_vec_pretty(&self.suite.tests).map_err(|e| e.to_string()).and_then(|mut text| {
            text.push(b'\n');
            let mut file = fs::File::create_new(&path).map_err(|e| e.to_string())?;
            file.write_all(&text).map_err(|e| e.to_string())
        });
        if let Err(why) = written {
            self.suite.not_stored = Some(format!("the list of the results could not be written to {}: {why}", path.display()));
            self.suite.passed = false;
        }
        self.suite
    }
}

/// The folder for the results: new or empty, so that nothing of the user is overwritten.
fn folder(out: Option<&Path>) -> Result<PathBuf, String> {
    let cannot = |path: &Path, why: &dyn std::fmt::Display| format!("the results cannot be stored in {}: {why}", path.display());
    if let Some(out) = out {
        fs::create_dir_all(out).map_err(|e| cannot(out, &e))?;
        if fs::read_dir(out).map_err(|e| cannot(out, &e))?.next().is_some() {
            return Err(cannot(out, &"the folder is not empty. The results need a new or an empty folder"));
        }
        return Ok(out.to_path_buf());
    }
    let place = std::env::temp_dir();
    for n in 1..10_000u32 {
        let path = place.join(format!("mechmesh-test-{}-{n}", std::process::id()));
        match new_folder(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(cannot(&path, &e)),
        }
    }
    Err(cannot(&place, &"there is no free name for a new folder"))
}

/// Only the user can look into it: everybody on a PC shares the folder for temporary files.
fn new_folder(path: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}
