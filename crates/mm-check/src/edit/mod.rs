//! Changing a project: the requests and answers of `proto/edit.schema.json`.
//!
//! This is the layer of meaning. It knows parts, links and names, and it asks the text layer
//! ([`mm_format::edit`]) for a few changes of the data. It never touches the text itself. Each operation has a file of
//! its own, and one line in the list [`Operation`]. An operation works out all its changes before the first one is done,
//! and knows things by their place in the format, never by the name of a type.

mod add;
mod connect;
mod disconnect;
mod names;
mod new;
mod place;
mod remove;
mod rename;
mod replug;
mod scene;
mod set;
mod typed;
mod uses;
mod whole;
mod write;

pub use new::new_project;
pub use scene::UNDO_BRINGS_IT_BACK;
pub use write::break_lock;

use crate::checker::Checker;
use crate::offer;
use scene::Scene;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use write::Lock;

/// The form of the program's answers, in one place.
const ANSWER: &str = "edit-answer-1";
const PATCH: &str = "patch-1";

/// Why nothing was changed. `code` is a fixed word for programs.
#[derive(Debug, Serialize)]
pub struct Refusal {
    pub code: &'static str,
    pub text: String,
    /// With `has-uses`: every place that names the thing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uses: Option<Vec<UseLine>>,
    /// With `busy`: the name of the lock.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lock: Option<String>,
}

impl Refusal {
    fn new(code: &'static str, text: impl Into<String>) -> Refusal {
        Refusal { code, text: text.into(), uses: None, lock: None }
    }
}

impl From<offer::Refused> for Refusal {
    fn from(refused: offer::Refused) -> Refusal {
        Refusal::new(refused.code, refused.text)
    }
}

/// Why there is no edit: the answer says no, or the program could not do its work.
#[derive(Debug)]
pub enum Stop {
    Refused(Refusal),
    Failed(String),
}

impl<R: Into<Refusal>> From<R> for Stop {
    fn from(refused: R) -> Stop {
        Stop::Refused(refused.into())
    }
}

impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Stop::Refused(refused) => &refused.text,
            Stop::Failed(why) => why,
        })
    }
}

/// A line that went, with one sentence about it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Line {
    pub file: String,
    pub line: usize,
    pub text: String,
}

/// A place that names a thing. `goes`: it goes together with the thing.
#[derive(Clone, Debug, Serialize)]
pub struct UseLine {
    pub file: String,
    pub line: usize,
    pub text: String,
    pub goes: bool,
}

/// What a request can name: `{"kind": "port", "path": "gps.uart"}`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Thing {
    pub kind: Kind,
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Project,
    Part,
    Port,
    Link,
    Body,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Project => "project",
            Kind::Part => "part",
            Kind::Port => "port",
            Kind::Link => "link",
            Kind::Body => "body",
        }
    }
}

/// The list of all operations.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Operation {
    AddPart(add::AddPart),
    AddBody(add::AddBody),
    Connect(connect::Connect),
    Replug(replug::Replug),
    Disconnect(disconnect::Disconnect),
    Remove(remove::Remove),
    Rename(rename::Rename),
    Set(set::Set),
    Unset(set::Unset),
    Place(place::Place),
}

impl Operation {
    fn plan(&self, scene: &mut Scene) -> Result<Plan, Stop> {
        match self {
            Operation::AddPart(op) => op.plan(scene),
            Operation::AddBody(op) => op.plan(scene),
            Operation::Connect(op) => op.plan(scene),
            Operation::Replug(op) => op.plan(scene),
            Operation::Disconnect(op) => op.plan(scene),
            Operation::Remove(op) => op.plan(scene),
            Operation::Rename(op) => op.plan(scene),
            Operation::Set(op) => op.plan(scene),
            Operation::Unset(op) => op.plan(scene),
            Operation::Place(op) => op.plan(scene),
        }
    }
}

/// What one operation does. All paths mean the data as the operation finds it.
#[derive(Debug, Default)]
struct Plan {
    /// A few words for the undo menu.
    title: String,
    /// The names that new things get.
    names: Vec<String>,
    notes: Vec<String>,
    project: Vec<mm_format::edit::Change>,
    layout: Vec<mm_format::edit::Change>,
    gone: Vec<Line>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    form: String,
    made_for: Option<BTreeMap<String, Option<String>>>,
    ops: Option<Vec<Operation>>,
    take_back: Option<Patch>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Patch {
    form: String,
    files: Vec<PatchOfFile>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PatchOfFile {
    file: String,
    before: Option<String>,
    after: Option<String>,
    splices: Vec<Cut>,
}

/// [`Splice`] in the form of the patch.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Cut {
    at: usize,
    old: String,
    new: String,
}

#[derive(Serialize)]
struct Done {
    form: &'static str,
    title: String,
    names: Vec<String>,
    notes: Vec<String>,
    gone: Vec<Line>,
    patch: Patch,
}

/// The name of the layout file of this project file.
fn layout_of(project: &Path) -> Option<PathBuf> {
    let name = project.file_name()?.to_str()?.strip_suffix(".yaml")?;
    Some(project.with_file_name(format!("{name}.layout.yaml")))
}

/// An answer as the program prints it, on one line. The second value: the edit was done.
type Answer = (String, bool);

/// The answer that says no. The error is a plain sentence: the program could not do its work.
pub fn answer_of(stop: Stop) -> Result<Answer, String> {
    match stop {
        Stop::Refused(refusal) => Ok((format!("{{\"error\":{}}}", as_json(&refusal)), false)),
        Stop::Failed(why) => Err(why),
    }
}

fn as_json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("plain data can always be written as JSON")
}

impl Checker {
    /// Do what a request asks for, with the project in `path`: a project file, or a folder with a `project.yaml`.
    ///
    /// All of it is done, or nothing. `is_dry`: nothing is written, and the answer is the same. `wait` is called when
    /// another program holds the lock, before the next try. Returns the answer and whether the edit was done. The error
    /// is a plain sentence: the request is none, or the program could not do its work.
    pub fn edit(&mut self, path: &Path, request: &str, is_dry: bool, wait: &mut dyn FnMut()) -> Result<Answer, String> {
        self.edit_with(path, request, is_dry, wait, &|| {}).or_else(answer_of)
    }

    fn edit_with(&mut self, path: &Path, request: &str, is_dry: bool, wait: &mut dyn FnMut(), before_the_end: &dyn Fn()) -> Result<Answer, Stop> {
        let request: Request = serde_json::from_str(request).map_err(|e| Stop::Failed(format!("the request cannot be read: {e}")))?;
        if request.form != "edit-1" {
            return Err(Stop::Failed(format!("the request has the form '{}', and this program knows edit-1", request.form)));
        }
        let path = self.project_file(path).map_err(Stop::Failed)?;
        let layout = layout_of(&path).ok_or_else(|| Stop::Failed(format!("{} is no project file: its name must end in .yaml", self.show(&path))))?;
        for file in [&path, &layout] {
            write::is_normal(file)?;
        }
        let lock = if is_dry { None } else { Some(Lock::take(&path, wait)?) };
        let mut scene = Scene::open(self, &path, &layout)?;
        scene.compare(request.made_for.as_ref())?;
        let (done, only_places) = match (&request.ops, &request.take_back) {
            (Some(ops), None) if !ops.is_empty() => (scene.run(ops)?, ops.iter().all(|op| matches!(op, Operation::Place(_)))),
            (None, Some(patch)) => (scene.take_back(patch)?, false),
            _ => return Err(Stop::Failed("a request has either 'ops' with at least one operation, or 'take_back'".to_string())),
        };
        for file in scene.changes().iter().filter(|file| file.is_one()) {
            write::may_be_changed(file.path)?;
        }
        let result = if only_places { scene.placed()? } else { scene.whole()? };
        if let Some(lock) = lock {
            let [project, layout] = scene.changes();
            lock.write(&project, &layout, before_the_end)?;
        }
        let mut answer = as_json(&done);
        answer.pop();
        Ok((format!("{{\"ok\":{answer},\"result\":{result}}}}}"), true))
    }
}

/// The form of a project name in the file format.
fn is_project_name(name: &str) -> bool {
    let is_mark = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    name.starts_with(is_mark) && name.chars().all(|c| is_mark(c) || c == '-')
}

fn no_project_name(name: &str) -> String {
    format!("'{name}' is no name for a project. Use lowercase letters, digits and '-', and start with a letter or a digit")
}

/// Does this have the form of a patch? The error is a plain sentence. Whether it fits the files is asked later.
pub fn check_patch(patch: &serde_json::Value) -> Result<(), String> {
    Patch::deserialize(patch).map(drop).map_err(|e| format!("the patch in it cannot be read: {e}"))
}

impl Checker {
    /// What a person means with a name at the command line: `gps`, `gps.uart`, `gps_computer`, or `body:robot` when two
    /// things have the name. `made`: what operations before make in the same request, so that it is not in the file yet.
    pub fn thing_called(&mut self, project: &Path, name: &str, made: &[Thing]) -> Result<Thing, Stop> {
        let thing = |kind: Kind, path: &str| Ok(Thing { kind, path: path.to_string() });
        // The word stands for the project, also in a file that has a part with this name.
        if name == Kind::Project.as_str() {
            return thing(Kind::Project, "");
        }
        if let Some((kind, path)) = name.split_once(':') {
            let all = [Kind::Project, Kind::Part, Kind::Port, Kind::Link, Kind::Body];
            let kind = all.into_iter().find(|one| one.as_str() == kind).ok_or_else(|| Stop::Failed(format!("'{kind}' is no kind of thing. Use part, port, link or body")))?;
            return thing(kind, path);
        }
        if name.contains('.') {
            return thing(Kind::Port, name);
        }
        if name.contains('/') {
            return thing(Kind::Part, name);
        }
        let path = self.project_file(project).map_err(Stop::Failed)?;
        // A file that cannot be read gets its sentence from the edit itself.
        let data = self.bytes(&path).ok().and_then(|bytes| mm_format::load(&String::from_utf8(bytes).ok()?).ok()).map_or_else(mm_types::Value::new_map, |(data, _)| data);
        let is = |kind: Kind| {
            let one = Thing { kind, path: name.to_string() };
            made.contains(&one) || names::spot(&data, &one).is_ok()
        };
        let kinds: Vec<Kind> = [Kind::Part, Kind::Link, Kind::Body].into_iter().filter(|kind| is(*kind)).collect();
        match kinds[..] {
            [] => thing(Kind::Part, name),
            [kind] => thing(kind, name),
            [one, other, ..] => {
                let why = format!("'{name}' is the name of a {0} and of a {1}. Write {0}:{name} or {1}:{name}", one.as_str(), other.as_str());
                Err(Refusal::new("two-things", why).into())
            }
        }
    }
}
