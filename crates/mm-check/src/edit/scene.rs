//! What an operation sees: the files of the project as the operation before left them. And the runner that does a list
//! of operations.

use super::write::{self, Change as Writes};
use super::{ANSWER, Cut, Done, Line, Operation, PATCH, Patch, PatchOfFile, Plan, Refusal, Stop};
use crate::checker::Checker;
use crate::folders::{MAX_YAML, NotRead};
use crate::model::Model;
use crate::offer::PROJECT;
use crate::report::{Finding, Report};
use crate::view::Drawing;
use mm_format::edit::{Change, Code, Splice, edit, fingerprint, take_back};
use mm_format::{Lines, Step, load};
use mm_types::{Map, Value};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The first layout file, up to the places.
const NEW_LAYOUT: &str = "# Where the boxes sit in the app. Nothing else depends on this file.\nformat: 1\nkind: layout\n";
/// The end of the note about a drawing that was given up. It is true only for who keeps the answer of the change: the
/// app does, and so does `--json`. The command line in words keeps nothing and says so in its own words.
pub const UNDO_BRINGS_IT_BACK: &str = " Undo brings it back.";
const LAYOUT_ORDER: [&str; 6] = ["format", "kind", "components", "links", "notes", "view"];

/// The top-level keys of a project in the order of the schema.
fn project_order() -> Vec<&'static str> {
    PROJECT["properties"].as_object().into_iter().flat_map(|keys| keys.keys()).map(String::as_str).collect()
}

/// The comments that went with an entry, and the lines of those that stood above one and stay.
type Comments = (Vec<(usize, String)>, Vec<usize>);

/// One file while it is edited.
pub(super) struct Open {
    pub name: String,
    path: PathBuf,
    first: Option<Vec<u8>>,
    /// Nothing: there is no such file.
    pub text: Option<String>,
    pub data: Value,
    pub lines: Lines,
    /// All that was done to the text, in order.
    splices: Vec<Splice>,
}

impl Open {
    /// The error is the sentence behind "cannot be read".
    fn new(path: &Path, first: Option<Vec<u8>>) -> Result<Open, String> {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut open = Open { name, path: path.to_path_buf(), text: None, first, data: Value::new_map(), lines: Lines::default(), splices: Vec::new() };
        if let Some(bytes) = &open.first {
            let text = String::from_utf8(bytes.clone()).map_err(|_| "it is not UTF-8 text".to_string())?;
            open.take(Some(text))?;
        }
        Ok(open)
    }

    /// The text is taken also when it cannot be read. Then there are no data.
    fn take(&mut self, text: Option<String>) -> Result<(), String> {
        let read = text.as_deref().map(load).transpose().map_err(|e| format!("line {}: {}", e.line, e.message));
        self.text = text;
        (self.data, self.lines) = (Value::new_map(), Lines::default());
        if let Some(read) = read? {
            (self.data, self.lines) = read;
        }
        Ok(())
    }

    fn print(text: Option<&[u8]>) -> Option<String> {
        text.map(fingerprint)
    }

    fn now(&self) -> Option<&[u8]> {
        self.text.as_ref().map(String::as_bytes)
    }

    fn is_changed(&self) -> bool {
        self.now() != self.first.as_deref()
    }

    pub(super) fn line(&self, at: &[Step]) -> usize {
        self.lines.nearest(at)
    }

    /// The line that this one was before the whole request.
    pub(super) fn first_line(&self, line: usize) -> usize {
        let Some(text) = self.text.as_deref().filter(|_| !self.splices.is_empty()) else { return line };
        let mut at = line_starts(text).nth(line.saturating_sub(1)).unwrap_or(text.len());
        for splice in self.splices.iter().rev() {
            if at >= splice.at + splice.new.len() {
                at = at + splice.old.len() - splice.new.len();
            } else if at > splice.at {
                at = splice.at;
            }
        }
        let first = self.first.as_deref().and_then(|text| std::str::from_utf8(text).ok()).unwrap_or("");
        line_starts(first).take_while(|start| *start <= at).count().max(1)
    }

    /// Returns the comments that went, and the lines of those that lost what stood below them.
    fn change(&mut self, order: &[&str], changes: &[Change]) -> Result<Comments, Refusal> {
        if changes.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let is_new = self.text.is_none();
        let text = match &self.text {
            Some(text) => text.clone(),
            None => new_layout(changes),
        };
        let edited = edit(&text, order, changes).map_err(|refused| {
            let by_hand = changes.iter().map(by_hand).take(3).collect::<Vec<_>>().join(", and ");
            let more = if changes.len() > 3 { ", and so on" } else { "" };
            match refused.code {
                Code::Unreadable => Refusal::new("unreadable", format!("{} cannot be read: line {}: {}", self.name, refused.line, refused.why)),
                Code::CannotEditHere | Code::NoSuchPlace => {
                    let place = format!("line {} of {} cannot be changed here", refused.line, self.name);
                    Refusal::new("cannot-edit-here", format!("{place}: {}. In a text editor, {by_hand}{more}", refused.why))
                }
            }
        })?;
        if is_new {
            self.splices.push(Splice { at: 0, old: String::new(), new: edited.text.clone() });
        } else {
            self.splices.extend(edited.splices);
        }
        self.take(Some(edited.text)).map_err(|why| Refusal::new("cannot-edit-here", format!("{} could not be read after the change: {why}", self.name)))?;
        Ok((edited.comments_gone, edited.comments_left))
    }

    fn patch(&self) -> PatchOfFile {
        let splices = self.splices.iter().map(|s| Cut { at: s.at, old: s.old.clone(), new: s.new.clone() }).collect();
        PatchOfFile { file: self.name.clone(), before: Open::print(self.first.as_deref()), after: Open::print(self.now()), splices }
    }

    /// `Some`: this is the file that was there before, and it cannot be read.
    fn take_back(&mut self, patch: &PatchOfFile) -> Result<Option<String>, Stop> {
        let splices: Vec<Splice> = patch.splices.iter().map(|c| Splice { at: c.at, old: c.old.clone(), new: c.new.clone() }).collect();
        let name = self.name.clone();
        let bad = |why: &str| Refusal::new("bad-patch", format!("the patch does not fit {name}: {why}"));
        if Open::print(self.now()) != patch.after {
            return Err(write::changed(&self.path));
        }
        let text = take_back(self.text.as_deref().unwrap_or(""), &splices).map_err(|refused| bad(&refused.why))?;
        let text = if patch.before.is_none() {
            if !text.is_empty() {
                return Err(bad("it says that there was no file before, and yet something is left").into());
            }
            None
        } else {
            Some(text)
        };
        if Open::print(text.as_ref().map(String::as_bytes)) != patch.before {
            return Err(bad("the result is not the file that was there before").into());
        }
        self.splices.extend(splices.into_iter().rev().map(|s| Splice { at: s.at, old: s.new, new: s.old }));
        Ok(self.take(text).err())
    }

    fn writes(&self) -> Writes<'_> {
        Writes { path: &self.path, old: self.first.as_deref(), new: self.now() }
    }
}

/// Where each line begins. A line ends with `\n`, `\r\n` or a single `\r`, as the strict reader counts them.
fn line_starts(text: &str) -> impl Iterator<Item = usize> {
    let bytes = text.as_bytes();
    let is_end = |at: usize| bytes[at] == b'\n' || bytes[at] == b'\r' && bytes.get(at + 1) != Some(&b'\n');
    std::iter::once(0).chain((0..bytes.len()).filter(move |at| is_end(*at)).map(|at| at + 1))
}

/// A layout file that has the groups of these changes, still empty.
fn new_layout(changes: &[Change]) -> String {
    let has = |group: &str| changes.iter().any(|change| matches!(change, Change::Put { at, .. } if at.first() == Some(&Step::from(group))));
    let groups = ["components", "links"].into_iter().filter(|group| has(group));
    NEW_LAYOUT.to_string() + &groups.map(|group| format!("\n{group}: {{}}\n")).collect::<String>()
}

/// A path as a person reads it.
pub(super) fn shown(at: &[Step]) -> String {
    at.iter().map(Step::to_string).collect::<Vec<_>>().join(".")
}

fn by_hand(change: &Change) -> String {
    match change {
        Change::Put { at, value } => format!("write {} at {}", value.show(), shown(at)),
        Change::Append { at, value } => format!("add {} to {}", value.show(), shown(at)),
        Change::Remove { at } => format!("take out {}", shown(at)),
        Change::RenameKey { at, name } => format!("change the name {} to {name}", shown(at)),
    }
}

/// The value behind a path.
pub(super) fn value_at<'v>(data: &'v Value, at: &[Step]) -> Option<&'v Value> {
    at.iter().try_fold(data, |value, step| match step {
        Step::Key(key) => value.get(key),
        Step::Index(n) => value.as_list()?.get(*n),
    })
}

/// Take away what this path leads to.
pub(super) fn cut(data: &mut Value, at: &[Step]) {
    let Some((last, above)) = at.split_last() else { return };
    let above = above.iter().try_fold(data, |value, step| match (value, step) {
        (Value::Map(map), Step::Key(key)) => map.get_mut(key),
        (Value::List(list), Step::Index(n)) => list.get_mut(*n),
        _ => None,
    });
    match (above, last) {
        (Some(Value::Map(map)), Step::Key(key)) => drop(map.shift_remove(key)),
        (Some(Value::List(list)), Step::Index(n)) if *n < list.len() => drop(list.remove(*n)),
        _ => {}
    }
}

pub(super) struct Scene<'c> {
    pub checker: &'c mut Checker,
    pub project: Open,
    /// A layout file with wrong content stops only the edits that would change it, or need to look into it. One that is a
    /// link, or that this user may not read, stops every edit: nobody can say what it holds.
    layout: Result<Open, String>,
    /// An undo has brought back a layout file that could not be read before either.
    is_old_layout: bool,
    layout_path: PathBuf,
    layout_bytes: Option<Vec<u8>>,
    /// `project.local.yaml`. Only read, and empty if it is missing or cannot be read.
    pub local: Open,
}

/// `project.local.yaml` beside `project.yaml`.
fn local_of(project: &Path) -> PathBuf {
    let name = project.file_name().unwrap_or_default().to_string_lossy();
    project.with_file_name(format!("{}.local.yaml", name.strip_suffix(".yaml").unwrap_or(&name)))
}

fn unreadable(name: &str, why: &str) -> Refusal {
    Refusal::new("unreadable", format!("{name} cannot be read: {why}"))
}

impl<'c> Scene<'c> {
    pub(super) fn open(checker: &'c mut Checker, project: &Path, layout: &Path) -> Result<Scene<'c>, Stop> {
        let read = |path: &Path, what_to_do: &str| -> Result<Option<Vec<u8>>, Stop> {
            if !write::is_normal(path)? {
                return Ok(None);
            }
            checker.bytes(path).map(Some).map_err(|(NotRead::TooLarge(why) | NotRead::Unreadable(why))| unreadable(&checker.show(path), &format!("{why}{what_to_do}")).into())
        };
        let (bytes, layout_bytes) =
            (read(project, "")?, read(layout, ". Every edit looks at this file. Make it readable, or take it away: only the places of the drawing are in it")?);
        let local_path = local_of(project);
        let is_there = matches!(write::is_normal(&local_path), Ok(true));
        let local_bytes = is_there.then(|| checker.bytes(&local_path).ok()).flatten();
        let local = Open::new(&local_path, local_bytes).or_else(|_| Open::new(&local_path, None)).map_err(Stop::Failed)?;
        let name = checker.show(project);
        if bytes.is_none() {
            return Err(Stop::Failed(format!("there is no such file: {name}")));
        }
        let open = Open::new(project, bytes).map_err(|why| unreadable(&name, &why))?;
        if open.data.text("kind") != "project" {
            return Err(Stop::Failed(format!("{name} is a file of kind '{}', not a project", open.data.text("kind"))));
        }
        if let Some((at, why)) = checker.schemas.findings("project", &open.data).first() {
            return Err(unreadable(&name, &format!("line {}: {}{why}", open.line(at), before(at))).into());
        }
        let layout_open = Open::new(layout, layout_bytes.clone()).and_then(|open| match is_layout(checker, &open.data, layout_bytes.is_some()) {
            Some(why) => Err(why),
            None => Ok(open),
        });
        Ok(Scene { project: open, layout: layout_open, is_old_layout: false, layout_path: layout.to_path_buf(), layout_bytes, local, checker })
    }

    fn layout_name(&self) -> String {
        self.layout_path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    fn layout_print(&self) -> Option<String> {
        self.layout.as_ref().map_or_else(|_| Open::print(self.layout_bytes.as_deref()), |open| Open::print(open.now()))
    }

    /// The layout file. Its data are an empty map if there is none.
    pub(super) fn layout(&self) -> Result<&Open, Refusal> {
        self.layout.as_ref().map_err(|why| match self.old_layout(why) {
            Ok(_) => {
                unreadable(&self.layout_name(), &format!("{why}. To give the drawing up and start with an empty one, use place --forget. Only the places of the boxes are lost"))
            }
            Err(no) => no,
        })
    }

    /// A layout file that cannot be read, as a text without data. A patch is text, so without one there is no undo, and
    /// the file stays.
    fn old_layout(&self, why: &str) -> Result<Open, Refusal> {
        let name = self.layout_name();
        let (path, first) = (self.layout_path.clone(), self.layout_bytes.clone());
        match first.as_deref().map(std::str::from_utf8) {
            Some(Ok(text)) => Ok(Open { name, path, text: Some(text.to_string()), first, data: Value::new_map(), lines: Lines::default(), splices: Vec::new() }),
            _ => Err(unreadable(&name, &format!("{why}. Take the file away by hand. Only the places of the boxes are in it"))),
        }
    }

    /// Put an empty drawing in the place of a layout file that cannot be read. Returns the note about it.
    pub(super) fn give_up_layout(&mut self) -> Result<Option<String>, Stop> {
        let Err(why) = &self.layout else { return Ok(None) };
        let note = format!("The old {} could not be read: {why}.{UNDO_BRINGS_IT_BACK}", self.layout_name());
        let mut open = self.old_layout(why)?;
        open.splices.push(Splice { at: 0, old: open.text.take().unwrap_or_default(), new: NEW_LAYOUT.to_string() });
        open.take(Some(NEW_LAYOUT.to_string())).map_err(Stop::Failed)?;
        self.layout = Ok(open);
        Ok(Some(note))
    }

    /// Are the files the ones that the client saw?
    pub(super) fn compare(&self, made_for: Option<&BTreeMap<String, Option<String>>>) -> Result<(), Stop> {
        for (name, print) in made_for.into_iter().flatten() {
            let (path, is) = if *name == self.project.name {
                (&self.project.path, Open::print(self.project.now()))
            } else if *name == self.layout_name() {
                (&self.layout_path, self.layout_print())
            } else {
                return Err(Stop::Failed(format!("made_for names '{name}', and that is no file of this project")));
            };
            if is != *print {
                return Err(write::changed(path));
            }
        }
        Ok(())
    }

    /// Do all operations, each on what the one before left.
    pub(super) fn run(&mut self, ops: &[Operation]) -> Result<Done, Stop> {
        let mut done =
            Done { form: ANSWER, title: String::new(), names: Vec::new(), notes: Vec::new(), gone: Vec::new(), patch: Patch { form: PATCH.to_string(), files: Vec::new() } };
        for op in ops {
            let plan = op.plan(self)?;
            if done.title.is_empty() {
                done.title.clone_from(&plan.title);
            }
            done.names.extend(plan.names.iter().cloned());
            for note in self.apply(plan, &mut done.gone)? {
                if !done.notes.contains(&note) {
                    done.notes.push(note);
                }
            }
        }
        done.patch.files = self.patch();
        Ok(done)
    }

    /// The changed files. A patch names at least one file, so an edit that changes nothing names the project.
    fn patch(&self) -> Vec<PatchOfFile> {
        let all = [Some(&self.project), self.layout.as_ref().ok()];
        let changed: Vec<PatchOfFile> = all.into_iter().flatten().filter(|open| open.is_changed()).map(Open::patch).collect();
        if changed.is_empty() { vec![PatchOfFile { splices: Vec::new(), ..self.project.patch() }] } else { changed }
    }

    /// Returns the notes.
    fn apply(&mut self, plan: Plan, gone: &mut Vec<Line>) -> Result<Vec<String>, Stop> {
        let mut notes = plan.notes;
        if !plan.layout.is_empty() {
            self.layout()?;
        }
        let order = project_order();
        for (open, order, changes) in [(Some(&mut self.project), &order[..], &plan.project), (self.layout.as_mut().ok(), &LAYOUT_ORDER[..], &plan.layout)] {
            let Some(open) = open else { continue };
            // The numbers of the lines as they were before the whole request.
            let mut lines: Vec<Line> = plan.gone.iter().filter(|line| line.file == open.name).cloned().collect();
            lines.iter_mut().for_each(|line| line.line = open.first_line(line.line));
            let before: Vec<usize> =
                if changes.is_empty() { Vec::new() } else { (0..=line_starts(open.text.as_deref().unwrap_or("")).count()).map(|line| open.first_line(line)).collect() };
            let (comments, left) = open.change(order, changes)?;
            let line_of = |line: usize| before.get(line).copied().unwrap_or(line);
            lines.extend(comments.into_iter().map(|(line, text)| Line { file: open.name.clone(), line: line_of(line), text: format!("the comment {text}") }));
            lines.sort_by_key(|line| line.line);
            gone.extend(lines);
            if !left.is_empty() {
                let mut left: Vec<usize> = left.into_iter().map(line_of).collect();
                left.sort_unstable();
                let numbers = left.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
                let (word, verb) = if left.len() == 1 { ("line", "stands") } else { ("lines", "stand") };
                notes.push(format!("The comment in {word} {numbers} of {} {verb} above something that went. It was kept.", open.name));
            }
        }
        Ok(notes)
    }

    /// Undo an earlier edit, byte for byte.
    pub(super) fn take_back(&mut self, patch: &Patch) -> Result<Done, Stop> {
        let bad = |why: String| Stop::from(Refusal::new("bad-patch", why));
        if patch.form != PATCH {
            return Err(bad(format!("the patch has the form '{}', and this program knows {PATCH}", patch.form)));
        }
        if patch.files.is_empty() {
            return Err(bad("the patch names no file".to_string()));
        }
        let layout = self.layout_name();
        for (n, file) in patch.files.iter().enumerate() {
            if file.file != self.project.name && file.file != layout {
                return Err(bad(format!("the patch names '{}'. Only the project file and its layout can be changed", file.file)));
            }
            if patch.files[..n].iter().any(|other| other.file == file.file) {
                return Err(bad(format!("the patch names '{}' twice", file.file)));
            }
            if file.file == self.project.name && (file.before.is_none() || file.after.is_none()) {
                return Err(bad("a patch cannot make a project file, or take it away".to_string()));
            }
        }
        let mut notes = Vec::new();
        for file in &patch.files {
            if file.file == self.project.name {
                if let Some(why) = self.project.take_back(file)? {
                    return Err(bad(format!("the patch does not fit {}: {why}", file.file)));
                }
                continue;
            }
            if let Err(why) = &self.layout {
                // The undo of an undo: what cannot be read was brought back by it.
                self.layout = Ok(self.old_layout(why)?);
            }
            let Ok(open) = self.layout.as_mut() else { continue };
            let why = open.take_back(file)?.or_else(|| is_layout(self.checker, &open.data, open.text.is_some()));
            if let Some(why) = why {
                self.is_old_layout = true;
                notes.push(format!("{layout} is as it was before, and it cannot be read: {why}."));
            }
        }
        let is_gone = patch.files.iter().any(|file| file.file == layout && file.before.is_none());
        if is_gone {
            notes.push(format!("{layout} is gone, and with it all places of the drawing. There was no such file before the edit that was undone."));
        }
        let files = patch.files.iter().map(|file| if file.file == self.project.name { Some(self.project.patch()) } else { self.layout.as_ref().ok().map(Open::patch) });
        let patch = Patch { form: PATCH.to_string(), files: files.flatten().collect() };
        Ok(Done { form: ANSWER, title: "Undo".to_string(), names: Vec::new(), notes, gone: Vec::new(), patch })
    }

    pub(super) fn changes(&self) -> [Writes<'_>; 2] {
        let layout = match &self.layout {
            Ok(open) => open.writes(),
            Err(_) => Writes { path: &self.layout_path, old: self.layout_bytes.as_deref(), new: self.layout_bytes.as_deref() },
        };
        [self.project.writes(), layout]
    }

    /// Is the shape of the files still right? Asked once, after the last operation.
    fn check_shape(&self) -> Result<(), Stop> {
        let no = |why: String| Refusal::new("would-be-unreadable", format!("with this change the project could not be read: {why}")).into();
        if let Some((at, why)) = self.checker.schemas.findings("project", &self.project.data).first() {
            return Err(no(format!("{}{why}", before(at))));
        }
        match &self.layout {
            // The next edit could not read it.
            Ok(open) if open.is_changed() && open.now().is_some_and(|text| text.len() as u64 > MAX_YAML) => {
                Err(no(format!("{} would be larger than {} MiB, and that is the limit for a file of this kind", open.name, MAX_YAML / 1024 / 1024)))
            }
            Ok(open) if open.is_changed() && !self.is_old_layout => is_layout(self.checker, &open.data, open.text.is_some()).map_or(Ok(()), |why| Err(no(why))),
            _ => Ok(()),
        }
    }

    /// The project after the edit, as the command `view` prints it.
    pub(super) fn whole(&mut self) -> Result<String, Stop> {
        self.check_shape()?;
        let texts = self.changes().map(|file| (file.path.to_path_buf(), file.new.map(<[u8]>::to_vec)));
        for (path, text) in &texts {
            self.checker.read_instead(path, text.clone());
        }
        let view = self.checker.view(&texts[0].0);
        for (path, _) in &texts {
            self.checker.read_from_disk(path);
        }
        let view = view.map_err(Stop::Failed)?;
        if view.system["readable"] != true {
            let why = view.report().errors().next().map_or("it cannot be written out", |finding| finding.message.as_str());
            return Err(Refusal::new("would-be-unreadable", format!("with this change the project could not be read: {why}")).into());
        }
        let mut out = Vec::new();
        view.write(&mut out).map_err(|e| Stop::Failed(e.to_string()))?;
        Ok(String::from_utf8(out).map_err(|e| Stop::Failed(e.to_string()))?.trim_end().to_string())
    }

    /// The answer to a request that only moves boxes. No definition of a library is read for it.
    pub(super) fn placed(&self) -> Result<String, Stop> {
        self.check_shape()?;
        let layout = &self.layout()?.data;
        let places = |group: &str, is_drawn: &dyn Fn(&str) -> bool| -> Vec<Json> {
            let number = |value: &Value| serde_json::from_str::<Json>(&value.show()).ok();
            let place = |(name, facts): (&String, &Value)| match facts.list("at") {
                [x, y] if is_drawn(name) => Some(json!({ "path": name, "x": number(x)?, "y": number(y)? })),
                _ => None,
            };
            layout.map(group).iter().filter_map(place).collect()
        };
        let project = &self.project.data;
        let parts = places("components", &|name| super::names::boxes(project).iter().any(|other| other == name));
        let links = places("links", &|name| project.map("links").contains_key(name));
        let files = json!({ self.project.name.as_str(): Open::print(self.project.now()), self.layout_name(): self.layout_print() });
        Ok(json!({ "layout": { "parts": parts, "links": links }, "files": { "form": "files-1", "files": files } }).to_string())
    }

    /// Ask the system of the project, written out. `work` gets the project with its variants too.
    pub(super) fn system<T>(&mut self, work: impl FnOnce(&Model, &Drawing, &Value) -> T) -> Result<T, Stop> {
        let whole = self.readable();
        let mut project = whole.clone();
        // They change nothing about the project as it is written.
        if let Some(all) = project.as_map_mut() {
            all.retain(|key, _| !matches!(key.as_str(), "variants" | "scenarios"));
        }
        let mut report = Report::new();
        let Some((mut model, _)) = self.checker.check_project(&self.project.path, &project, true, &mut report) else {
            let why = report.errors().next().map_or("it cannot be written out", |finding| finding.message.as_str());
            return Err(Refusal::new("unreadable", format!("the system cannot be worked out: {why}")).into());
        };
        let mut drawing = model.drawing.take().unwrap_or_default();
        drawing.know_copies(&project);
        Ok(work(&model, &drawing, &whole))
    }

    /// What the checker says about the project with these data, in all its variants.
    pub(super) fn findings(&mut self, project: &Value) -> Vec<Finding> {
        let mut report = Report::new();
        let _ = self.checker.check_project(&self.project.path, project, true, &mut report);
        report.items().to_vec()
    }

    /// The project without what does not have the right shape yet: an operation before may have done one half of it.
    fn readable(&self) -> Value {
        let mut data = self.project.data.clone();
        // Each turn takes something away, so this ends.
        while let Some((at, _)) = self.checker.schemas.findings("project", &data).first().filter(|(at, _)| value_at(&data, at).is_some() && !at.is_empty()) {
            cut(&mut data, at);
        }
        data
    }

    /// Does the schema of the project file take this value in this place? What is missing beside it does not count.
    pub(super) fn is_allowed(&self, at: &[Step], value: &Value) -> bool {
        let mut data = self.project.data.clone();
        put(&mut data, at, value.clone());
        let is_known = |known: &[(Vec<Step>, String)], one: &(Vec<Step>, String)| known.contains(one);
        let old = self.checker.schemas.findings("project", &self.project.data);
        let new = self.checker.schemas.findings("project", &data);
        !new.iter().any(|finding| !is_known(&old, finding) && !finding.1.ends_with("is a required property"))
    }

    /// Everything that goes when these places go: also what would be empty then, if the schema can do without it.
    pub(super) fn with_empty_parents(&self, data: &Value, schema: &str, places: Vec<Vec<Step>>) -> Vec<Vec<Step>> {
        let mut out = places;
        let mut n = 0;
        while n < out.len() {
            let above = &out[n][..out[n].len() - 1];
            n += 1;
            let is_gone = |at: &[Step]| out.iter().any(|gone| at.starts_with(gone));
            if above.is_empty() || is_gone(above) {
                continue;
            }
            // Everything above that holds nothing any more. The highest of it that may be missing goes, with all below:
            // `copies.wheel1` must not be empty, so `settings` alone could not go out of it.
            let mut gone = out.clone();
            let mut empty = Vec::new();
            for length in (1..=above.len()).rev() {
                let at = &above[..length];
                let is_gone = |step: Step| gone.contains(&[at, &[step]].concat());
                let is_empty = match value_at(data, at) {
                    Some(Value::Map(map)) => map.keys().all(|key| is_gone(Step::from(key.as_str()))),
                    Some(Value::List(list)) => (0..list.len()).all(|n| is_gone(Step::from(n))),
                    _ => false,
                };
                if !is_empty {
                    break;
                }
                gone.push(at.to_vec());
                empty.push(at.to_vec());
            }
            if let Some(last) = empty.iter().rposition(|at| self.can_do_without(data, schema, at)) {
                empty.truncate(last + 1);
                out.extend(empty);
            }
        }
        // What stands inside something that goes needs no change of its own.
        let all = out.clone();
        out.retain(|at| !all.iter().any(|other| other.len() < at.len() && at.starts_with(other)));
        out
    }

    /// May this place be missing, as far as the schema says?
    pub(super) fn can_do_without(&self, data: &Value, schema: &str, at: &[Step]) -> bool {
        let mut less = data.clone();
        cut(&mut less, at);
        let old = self.checker.schemas.findings(schema, data);
        self.checker.schemas.findings(schema, &less).iter().all(|finding| old.contains(finding))
    }
}

/// `world.origin: `, to stand before a sentence about this place.
fn before(at: &[Step]) -> String {
    if at.is_empty() { String::new() } else { format!("{}: ", shown(at)) }
}

/// What is wrong with the shape of a layout file.
fn is_layout(checker: &Checker, data: &Value, is_there: bool) -> Option<String> {
    if !is_there {
        return None;
    }
    if data.text("kind") != "layout" {
        return Some("'kind' must be layout in a file with this name".to_string());
    }
    checker.schemas.findings("helper-files", data).first().map(|(at, why)| format!("{}{why}", before(at)))
}

/// Write a value into the data, and make what is missing above it.
pub(super) fn put(data: &mut Value, at: &[Step], value: Value) {
    let Some((first, rest)) = at.split_first() else {
        *data = value;
        return;
    };
    match (data, first) {
        (Value::Map(map), Step::Key(key)) => put(map.entry(key.clone()).or_insert_with(|| Value::Map(Map::new())), rest, value),
        (Value::List(list), Step::Index(n)) if *n < list.len() => put(&mut list[*n], rest, value),
        _ => {}
    }
}
