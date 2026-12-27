//! Writing the files of a project. Nothing else in MechMesh writes into a project folder.
//!
//! A folder may come from a stranger, so nothing is ever written through a symbolic link. The new text goes into a new
//! file beside the old one and takes its place in one step.
//!
//! An edit can change two files, and the program can be stopped between the two steps. So this is the order:
//! 1. The lock is made, still empty. The system gives its name to one program only.
//! 2. The new texts are written beside the files, and flushed.
//! 3. The files are compared with what was read, and then the lock gets one line of facts: the fingerprints of both
//!    files before and after the edit. From here on the edit can be finished by anybody.
//! 4. The files take their places, first the layout and then the project.
//! 5. The lock goes.
//!
//! Without facts in the lock no file has changed. With them, [`break_lock`] can bring both files into one state.

use super::{Refusal, Stop};
use mm_format::edit::fingerprint;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Behind the name of the project file: the lock.
const LOCK: &str = ".mechmesh-new";
/// Behind the name of a file: its new text, until it takes the place of the old one.
const NEXT: &str = ".mechmesh-next";
/// How often the lock is tried again. The caller waits between two tries.
const TRIES: usize = 20;

fn failed(path: &Path, what: &str, e: &io::Error) -> Stop {
    Stop::Failed(format!("{} {what}: {e}", path.display()))
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn beside(path: &Path, end: &str) -> PathBuf {
    path.with_file_name(name_of(path) + end)
}

/// What stands there, if it is no normal file.
fn no_normal_file(path: &Path) -> Option<&'static str> {
    let facts = path.symlink_metadata().ok().filter(|facts| !facts.is_file())?;
    Some(if facts.is_symlink() {
        "a symbolic link"
    } else if facts.is_dir() {
        "a folder"
    } else {
        "no normal file"
    })
}

/// Is this a normal file? Nothing if it is not there. A symbolic link is never followed.
pub(super) fn is_normal(path: &Path) -> Result<bool, Stop> {
    match path.symlink_metadata() {
        Ok(facts) if facts.is_file() => Ok(true),
        Ok(_) => {
            let what = no_normal_file(path).unwrap_or("no normal file");
            let text = format!("{} is {what}. Only a normal file is changed. Put a normal file in its place, or take it away, by hand", name_of(path));
            Err(Refusal::new("not-a-normal-file", text).into())
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(failed(path, "cannot be read", &e)),
    }
}

/// A person who made a file read-only meant that nobody changes it. The new text would take its place all the same, so this
/// is asked before. A file that nobody may write counts too, or the administrator would never see this sentence.
pub(super) fn may_be_changed(path: &Path) -> Result<(), Stop> {
    let Ok(facts) = path.symlink_metadata() else { return Ok(()) };
    // Opening changes nothing, and the system knows every way to forbid it.
    let is_forbidden = || matches!(OpenOptions::new().write(true).open(path), Err(e) if e.kind() == ErrorKind::PermissionDenied);
    if facts.permissions().readonly() || is_forbidden() {
        return Err(Refusal::new("read-only", format!("{} is read-only; MechMesh does not change it", name_of(path))).into());
    }
    Ok(())
}

/// The bytes that stand there now. Nothing if there is no file.
fn bytes(path: &Path) -> Result<Option<Vec<u8>>, Stop> {
    if !is_normal(path)? {
        return Ok(None);
    }
    fs::read(path).map(Some).map_err(|e| failed(path, "cannot be read", &e))
}

fn print_of(path: &Path) -> Result<Option<String>, Stop> {
    Ok(bytes(path)?.as_deref().map(fingerprint))
}

/// A new file that this program made. It goes away with this value, unless somebody else has put another one there.
struct Made {
    path: PathBuf,
    /// Open for as long as the file is ours: so the system cannot give its number to another file.
    file: Option<File>,
}

impl Made {
    /// The name must not exist yet. A symbolic link with this name counts as there.
    fn new(path: PathBuf) -> io::Result<Made> {
        let file = OpenOptions::new().read(true).write(true).create_new(true).open(&path)?;
        Ok(Made { path, file: Some(file) })
    }

    fn is_ours(&self) -> bool {
        self.file.as_ref().is_some_and(|file| is_the_same(file, &self.path))
    }

    /// Write and flush, so that a full disk is noticed here. The file gets the rights of `like` first, so that nobody can
    /// read the text who could not read the old one.
    fn write(&mut self, text: &[u8], like: Option<&Path>) -> io::Result<()> {
        let Some(file) = &mut self.file else { return Ok(()) };
        if let Some(facts) = like.and_then(|path| path.symlink_metadata().ok()) {
            file.set_permissions(facts.permissions())?;
        }
        file.write_all(text)?;
        file.sync_all()
    }

    fn holds(&mut self, text: &[u8]) -> bool {
        let mut is = Vec::new();
        let read = self.file.as_mut().is_some_and(|file| file.seek(SeekFrom::Start(0)).and_then(|_| file.read_to_end(&mut is)).is_ok());
        read && is == text && self.is_ours()
    }

    /// Take the place of the old file. If this fails, the new one is still there.
    fn replace(&mut self, old: &Path) -> io::Result<()> {
        // Windows moves no file that is open.
        self.file = None;
        fs::rename(&self.path, old).inspect_err(|_| self.file = File::open(&self.path).ok())
    }

    /// Leave the file where it is.
    fn stays(mut self) {
        self.file = None;
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        if self.is_ours() {
            self.file = None;
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(unix)]
fn is_the_same(file: &File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (file.metadata(), path.symlink_metadata()) {
        (Ok(a), Ok(b)) => (a.dev(), a.ino()) == (b.dev(), b.ino()),
        _ => false,
    }
}

/// Elsewhere the standard library has no number of a file. The bytes are compared all the same, see [`Made::holds`].
#[cfg(not(unix))]
fn is_the_same(file: &File, path: &Path) -> bool {
    match (file.metadata(), path.symlink_metadata()) {
        (Ok(a), Ok(b)) => b.is_file() && a.len() == b.len() && a.created().ok() == b.created().ok(),
        _ => false,
    }
}

/// One file of a project, before and after. Nothing: there is no such file.
pub(super) struct Change<'t> {
    pub path: &'t Path,
    pub old: Option<&'t [u8]>,
    pub new: Option<&'t [u8]>,
}

impl Change<'_> {
    pub(super) fn is_one(&self) -> bool {
        self.old != self.new
    }

    /// Does the new state stand there already?
    fn is_done(&self) -> bool {
        bytes(self.path).is_ok_and(|now| now.as_deref() == self.new)
    }

    fn facts(&self) -> Facts {
        Facts { file: name_of(self.path), before: self.old.map(fingerprint), after: self.new.map(fingerprint) }
    }

    /// The file as it was, after a later step has failed.
    fn put_back(&self) -> io::Result<()> {
        let Some(old) = self.old else { return fs::remove_file(self.path) };
        let mut made = Made::new(beside(self.path, NEXT))?;
        made.write(old, Some(self.path))?;
        made.replace(self.path)
    }
}

/// What a lock says about one file: its fingerprints before and after the edit. Nothing: there is no such file.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Facts {
    file: String,
    before: Option<String>,
    after: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct InLock {
    form: String,
    /// First the layout, then the project: the order in which they take their places.
    files: [Facts; 2],
}

const IN_LOCK: &str = "lock-1";

/// Only one program at a time edits a project.
pub(super) struct Lock {
    file: Made,
}

impl Lock {
    /// `wait` is called between two tries.
    pub(super) fn take(project: &Path, wait: &mut dyn FnMut()) -> Result<Lock, Stop> {
        let path = beside(project, LOCK);
        for left in (0..=TRIES).rev() {
            match Made::new(path.clone()) {
                Ok(file) => return Ok(Lock { file }),
                // A link or a folder with this name does not go away by itself.
                Err(e) if e.kind() == ErrorKind::AlreadyExists && left > 0 && no_normal_file(&path).is_none() => wait(),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => return Err(busy(&path)),
                Err(e) => return Err(failed(&path, "cannot be made", &e)),
            }
        }
        Err(busy(&path))
    }

    /// Write both files, or none. `before_the_end` is for tests: something that happens just before the files are compared.
    pub(super) fn write(self, project: &Change, layout: &Change, before_the_end: &dyn Fn()) -> Result<(), Stop> {
        self.write_with(project, layout, before_the_end, &|| {})
    }

    /// `with_facts` is for tests too: something that happens before the first file takes its place.
    fn write_with(mut self, project: &Change, layout: &Change, before_the_end: &dyn Fn(), with_facts: &dyn Fn()) -> Result<(), Stop> {
        let mut texts = Vec::new();
        for file in [layout, project] {
            let mut made = None;
            if let Some(text) = file.new.filter(|_| file.is_one()) {
                let path = beside(file.path, NEXT);
                let mut new = Made::new(path.clone()).map_err(|e| if e.kind() == ErrorKind::AlreadyExists { busy(&path) } else { failed(&path, "cannot be made", &e) })?;
                new.write(text, Some(file.path)).map_err(|e| failed(&path, "cannot be written", &e))?;
                made = Some((new, text));
            }
            texts.push((file, made));
        }

        before_the_end();
        for file in [project, layout] {
            if bytes(file.path)?.as_deref() != file.old {
                return Err(changed(file.path));
            }
        }
        if !self.file.holds(b"") {
            return Err(busy(&self.file.path));
        }
        let facts = super::as_json(&InLock { form: IN_LOCK.to_string(), files: [layout.facts(), project.facts()] });
        self.file.write(facts.as_bytes(), None).map_err(|e| failed(&self.file.path, "cannot be written", &e))?;
        with_facts();
        // Somebody may remove the lock at any moment. With the facts in it, `break_lock` does the steps below itself, and what
        // it has done counts. If the lock went without that, another program may have made its own files.
        let is_lost = |(file, made): &mut (&Change, Option<(Made, &[u8])>)| made.as_mut().is_some_and(|(made, text)| !made.holds(text)) && !file.is_done();
        if texts.iter_mut().any(is_lost) {
            return Err(busy(&self.file.path));
        }
        if !self.file.is_ours() {
            return if project.is_done() && layout.is_done() { Ok(()) } else { Err(busy(&self.file.path)) };
        }

        let mut moved: Vec<&Change> = Vec::new();
        for (file, made) in &mut texts {
            if !file.is_one() {
                continue;
            }
            let step = match made {
                Some((made, _)) => made.replace(file.path),
                None => fs::remove_file(file.path),
            };
            let e = match step {
                Err(e) if !file.is_done() => e,
                // Or somebody removes the lock in this moment, and has done this step for us.
                _ => {
                    moved.push(file);
                    continue;
                }
            };
            let why = failed(file.path, "cannot be replaced", &e);
            for before in moved {
                if let Err(second) = before.put_back() {
                    // The lock and the texts stay, so that the edit can still be finished.
                    texts.into_iter().filter_map(|(_, made)| made).for_each(|(made, _)| made.stays());
                    self.file.stays();
                    let name = before.path.display();
                    let how = "When the cause is gone, 'mechmesh edit PROJECT --break-lock' brings both files into one state";
                    return Err(Stop::Failed(format!("{why}. The change of {name} could not be taken back: {second}. {how}")));
                }
            }
            return Err(why);
        }
        Ok(())
    }
}

pub(super) fn changed(path: &Path) -> Stop {
    Refusal::new("changed-since", format!("{} was changed since you last read it. Nothing was written", name_of(path))).into()
}

/// `lock` is the file that is in the way. The text says what it is.
fn busy(lock: &Path) -> Stop {
    let name = name_of(lock);
    let text = match no_normal_file(lock) {
        Some(what) => format!("{name} is {what}, and MechMesh makes a file with this name while it edits. No MechMesh made this one. Remove it by hand"),
        None if facts_in(lock).is_some() => format!(
            "Another MechMesh may be editing this project, or it was stopped in the middle. If none is running, --break-lock brings the files into one state with what {name} holds. Do not remove that file by hand"
        ),
        None => format!("Another MechMesh may be editing this project. If none is running, the lock can be removed: {name}"),
    };
    Refusal { lock: Some(name), ..Refusal::new("busy", text) }.into()
}

/// What a lock holds.
enum Held {
    /// Nothing, or the beginning of the facts: no file has changed.
    NoFacts,
    Facts(InLock),
    /// Not from this program.
    Other,
}

fn held(lock: &Path) -> Held {
    // The folder may come from a stranger, and facts are short.
    let mut text = Vec::new();
    let is_read = File::open(lock).and_then(|file| file.take(64 * 1024).read_to_end(&mut text)).is_ok();
    let begin = format!("{{\"form\":\"{IN_LOCK}\"");
    match serde_json::from_slice::<InLock>(&text) {
        Ok(facts) if facts.form == IN_LOCK => Held::Facts(facts),
        Err(e) if is_read && e.is_eof() && (text.starts_with(begin.as_bytes()) || begin.as_bytes().starts_with(&text)) => Held::NoFacts,
        _ => Held::Other,
    }
}

fn facts_in(lock: &Path) -> Option<InLock> {
    if let Held::Facts(facts) = held(lock) { Some(facts) } else { None }
}

/// Remove the lock that a program has left behind. If it was stopped while the files took their places, the edit is
/// finished first, so that both files are in one state. Returns what was done, in words.
pub fn break_lock(project: &Path) -> Result<String, Stop> {
    let layout = super::layout_of(project).ok_or_else(|| Stop::Failed(format!("{} is no project file: its name must end in .yaml", project.display())))?;
    let lock = beside(project, LOCK);
    let files = [layout.as_path(), project];
    let texts = files.map(|file| beside(file, NEXT));
    // First all of them are looked at.
    let mut there = Vec::new();
    for path in texts.iter().chain([&lock]) {
        if let Some(what) = no_normal_file(path) {
            return Err(Refusal::new("not-a-normal-file", format!("{} is {what}, and no MechMesh made it. Remove it by hand", name_of(path))).into());
        }
        if is_normal(path)? {
            there.push(path);
        }
    }
    if there.is_empty() {
        return Ok("There was no lock".to_string());
    }
    let is_there = there.contains(&&lock);
    let is_finished = match held(&lock) {
        Held::Facts(facts) if facts.files.iter().zip(files).all(|(facts, file)| facts.file == name_of(file)) => Some(finish(&facts.files, files, &texts, &there)?),
        Held::NoFacts => Some(false),
        _ if !is_there => Some(false),
        _ => None,
    };
    let is_text = |path: &&PathBuf| (**path != lock || is_finished.is_none()) && fs::metadata(path).is_ok_and(|facts| facts.len() > 0);
    let lost = is_finished != Some(true) && there.iter().any(is_text);
    let mut gone = Vec::new();
    // The lock is the last one: who is stopped here can begin again.
    for path in there {
        match fs::remove_file(path) {
            Ok(()) => gone.push(name_of(path)),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(failed(path, "cannot be removed", &e)),
        }
    }
    let removed = format!("Removed {}", gone.join(", "));
    let state = match is_finished {
        Some(true) => "after the edit that was stopped",
        Some(false) => "before the edit that was stopped",
        None => {
            let text = format!("{} held something that this program does not know, and its text is gone. Nothing else was changed. {removed}", name_of(&lock));
            return Ok(text);
        }
    };
    let lost = if lost { ". What the edit had written so far is gone" } else { "" };
    Ok(format!("{} and its layout are as {state}{lost}. {removed}", name_of(project)))
}

/// Give both files their new state. False: both have the old one, and the new texts are not there any more.
fn finish(facts: &[Facts; 2], files: [&Path; 2], texts: &[PathBuf; 2], there: &[&PathBuf]) -> Result<bool, Stop> {
    let by_hand = |why: String| {
        let all = there.iter().map(|path| name_of(path)).collect::<Vec<_>>().join(", ");
        Refusal::new("changed-since", format!("{why}. Nothing was done. Compare the files of the project with those that the edit left, and then remove these by hand: {all}"))
    };
    let mut is_new = [false; 2];
    // The program that made the lock may still run and move a file between two looks. So a text that is missing counts only
    // if it is still missing after more looks.
    for look in 1..=3 {
        let mut is_old = true;
        let mut can_go_on = true;
        for n in 0..2 {
            let now = print_of(files[n])?;
            if now != facts[n].before && now != facts[n].after {
                return Err(by_hand(format!("{} was changed after the edit was stopped", name_of(files[n]))).into());
            }
            is_new[n] = now == facts[n].after;
            is_old &= now == facts[n].before;
            can_go_on &= is_new[n] || facts[n].after.is_none() || print_of(&texts[n])? == facts[n].after;
        }
        if can_go_on {
            break;
        }
        if look == 3 {
            return if is_old { Ok(false) } else { Err(by_hand("One file has its new state, and the new text of the other one is not there".to_string()).into()) };
        }
    }
    for n in 0..2 {
        if !is_new[n] {
            let step = if facts[n].after.is_some() { fs::rename(&texts[n], files[n]) } else { fs::remove_file(files[n]) };
            // The program that made the lock may still run and do the same.
            if let Err(e) = step.or_else(|e| if print_of(files[n]).is_ok_and(|now| now == facts[n].after) { Ok(()) } else { Err(e) }) {
                return Err(failed(files[n], "cannot be replaced", &e));
            }
        }
    }
    Ok(true)
}

/// The first file of a new project. The folder is made, or it must be empty; a folder of Git does not count.
/// If it fails, the folders that were made for it go away again.
pub(super) fn new_project(folder: &Path, text: &str) -> Result<(), Stop> {
    let missing: Vec<&Path> = folder.ancestors().take_while(|above| !above.as_os_str().is_empty() && above.symlink_metadata().is_err()).collect();
    let made = first_file(folder, text);
    if made.is_err() {
        // From the inside to the outside. One that somebody else uses by now is not empty, and stays.
        missing.iter().for_each(|above| drop(fs::remove_dir(above)));
    }
    made
}

fn first_file(folder: &Path, text: &str) -> Result<(), Stop> {
    let not_empty = |why: String| Stop::from(Refusal::new("not-empty", why));
    match folder.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => fs::create_dir_all(folder).map_err(|e| failed(folder, "cannot be made", &e))?,
        Err(e) => return Err(failed(folder, "cannot be read", &e)),
        Ok(_) if !folder.is_dir() => return Err(not_empty("there is a file with this name. Give the name of a new folder, or of an empty one".to_string())),
        Ok(_) => {
            let names = fs::read_dir(folder).and_then(|all| all.map(|one| Ok(one?.file_name().to_string_lossy().into_owned())).collect::<io::Result<Vec<_>>>());
            let names = names.map_err(|e| failed(folder, "cannot be read", &e))?;
            if let Some(first) = names.iter().filter(|name| *name != ".git").min() {
                return Err(not_empty(if [LOCK, NEXT].iter().any(|end| *first == format!("project.yaml{end}")) && !names.iter().any(|name| name == "project.yaml") {
                    format!("the folder holds {first}, which a MechMesh that was stopped has left. If none is running, remove this file and try again")
                } else {
                    format!("the folder has files in it, the first one is {first}. Choose an empty one")
                }));
            }
        }
    }
    // The file gets its name when it is whole, and never takes the place of another one.
    let path = folder.join("project.yaml");
    let mut made = Made::new(beside(&path, NEXT)).map_err(|e| failed(&path, "cannot be made", &e))?;
    made.write(text.as_bytes(), None).map_err(|e| failed(&path, "cannot be written", &e))?;
    if is_normal(&path)? {
        return Err(not_empty("the folder has files in it, the first one is project.yaml. Choose an empty one".to_string()));
    }
    made.replace(&path).map_err(|e| failed(&path, "cannot be made", &e))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::folder;

    fn code(result: Result<(), Stop>) -> &'static str {
        match result {
            Ok(()) => "done",
            Err(Stop::Refused(refusal)) => refusal.code,
            Err(Stop::Failed(_)) => "failed",
        }
    }

    /// `between` happens after the new files are written and before they take the place of the old ones.
    fn try_it(name: &str, between: &dyn Fn(&Path)) -> (&'static str, PathBuf) {
        let folder = folder(name);
        let (project, layout) = (folder.join("project.yaml"), folder.join("project.layout.yaml"));
        fs::write(&project, "old").unwrap();
        let lock = Lock::take(&project, &mut || {}).ok().unwrap();
        let project = Change { path: &project, old: Some(b"old"), new: Some(b"new") };
        let layout = Change { path: &layout, old: None, new: Some(b"places") };
        (code(lock.write(&project, &layout, &|| between(&folder))), folder)
    }

    fn text(folder: &Path, name: &str) -> String {
        fs::read_to_string(folder.join(name)).unwrap_or_else(|_| "-".to_string())
    }

    #[test]
    fn both_files_or_none() {
        let (code, folder) = try_it("write-both", &|_| {});
        assert_eq!((code, text(&folder, "project.yaml").as_str(), text(&folder, "project.layout.yaml").as_str()), ("done", "new", "places"));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
    }

    #[test]
    fn a_file_that_changes_in_the_last_moment_is_kept() {
        let (code, folder) = try_it("write-changed", &|folder| fs::write(folder.join("project.yaml"), "mine").unwrap());
        assert_eq!((code, text(&folder, "project.yaml").as_str()), ("changed-since", "mine"));
        let (code, folder) = try_it("write-changed-layout", &|folder| fs::write(folder.join("project.layout.yaml"), "mine").unwrap());
        assert_eq!((code, text(&folder, "project.layout.yaml").as_str()), ("changed-since", "mine"));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
    }

    /// A person removed the lock and a second program made it again, even with the same text.
    #[test]
    fn a_lock_of_another_program_is_left_alone() {
        for other in ["", "new"] {
            let (code, folder) = try_it("write-lock", &|folder| {
                let lock = folder.join("project.yaml.mechmesh-new");
                fs::remove_file(&lock).unwrap();
                fs::write(&lock, other).unwrap();
            });
            assert_eq!((code, text(&folder, "project.yaml").as_str()), ("busy", "old"));
            assert_eq!(text(&folder, "project.yaml.mechmesh-new"), other);
            assert!(!folder.join("project.layout.yaml").exists());
        }
        let (code, folder) = try_it("write-no-lock", &|folder| fs::remove_file(folder.join("project.yaml.mechmesh-new")).unwrap());
        assert_eq!((code, text(&folder, "project.yaml").as_str()), ("busy", "old"));
    }

    #[test]
    fn the_layout_is_put_back() {
        let folder = folder("write-back");
        let layout = folder.join("project.layout.yaml");
        fs::write(&layout, "new places").unwrap();
        Change { path: &layout, old: Some(b"places"), new: Some(b"new places") }.put_back().unwrap();
        assert_eq!(text(&folder, "project.layout.yaml"), "places");
        Change { path: &layout, old: None, new: Some(b"places") }.put_back().unwrap();
        assert!(!layout.exists());
    }

    /// Somebody removed the lock while the edit wrote, and with it the edit was finished. That is no failure.
    #[test]
    fn another_program_finished_the_edit() {
        let folder = folder("write-finished");
        let (project, layout) = (folder.join("project.yaml"), folder.join("project.layout.yaml"));
        fs::write(&project, "old").unwrap();
        let (a, b) = (Change { path: &project, old: Some(b"old"), new: Some(b"new") }, Change { path: &layout, old: None, new: Some(b"places") });
        let facts = super::super::as_json(&InLock { form: IN_LOCK.to_string(), files: [b.facts(), a.facts()] });
        for done in 0..3 {
            fs::write(&project, if done > 1 { "new" } else { "old" }).unwrap();
            let _ = fs::remove_file(&layout);
            if done > 0 {
                fs::write(&layout, "places").unwrap()
            } else {
                fs::write(beside(&layout, NEXT), "places").unwrap()
            }
            if done < 2 {
                fs::write(beside(&project, NEXT), "new").unwrap();
            }
            fs::write(beside(&project, LOCK), &facts).unwrap();
            assert!(break_lock(&project).unwrap().contains("as after the edit"));
            assert!(a.is_done() && b.is_done());
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        }
    }

    /// Somebody removes the lock at the very moment in which the files take their places. Both go on, and both files are new.
    #[test]
    fn the_lock_is_broken_between_the_steps() {
        for steps in 0..3 {
            let folder = folder("write-both-at-once");
            let (project, layout) = (folder.join("project.yaml"), folder.join("project.layout.yaml"));
            fs::write(&project, "old").unwrap();
            fs::write(&layout, "old places").unwrap();
            let (a, b) = (Change { path: &project, old: Some(b"old"), new: Some(b"new") }, Change { path: &layout, old: Some(b"old places"), new: Some(b"places") });
            let between = || {
                if steps > 0 {
                    fs::rename(beside(&layout, NEXT), &layout).unwrap();
                }
                if steps > 1 {
                    assert!(break_lock(&project).unwrap().contains("as after the edit"));
                }
            };
            let lock = Lock::take(&project, &mut || {}).ok().unwrap();
            assert_eq!(code(lock.write_with(&a, &b, &|| {}, &between)), "done");
            assert!(a.is_done() && b.is_done());
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        }
    }

    /// Facts about other files, or of a form that is not known, are no facts.
    #[test]
    fn a_lock_with_other_facts() {
        let folder = folder("write-facts");
        let project = folder.join("project.yaml");
        for held in [
            r#"{"form":"lock-1","files":[{"file":"../x","before":null,"after":null},{"file":"project.yaml","before":null,"after":null}]}"#,
            r#"{"form":"lock-2","files":[{"file":"project.layout.yaml","before":null,"after":null},{"file":"project.yaml","before":null,"after":null}]}"#,
            "[1]",
            "name: x",
        ] {
            fs::write(&project, "old").unwrap();
            fs::write(beside(&project, NEXT), "new").unwrap();
            fs::write(beside(&project, LOCK), held).unwrap();
            let said = break_lock(&project).unwrap();
            assert!(!said.contains("as before the edit") && said.contains("is gone"), "{said}");
            assert_eq!((text(&folder, "project.yaml").as_str(), fs::read_dir(&folder).unwrap().count()), ("old", 1));
        }
    }

    #[test]
    fn the_lock_is_tried_again() {
        let folder = folder("write-wait");
        let project = folder.join("project.yaml");
        fs::write(beside(&project, LOCK), "").unwrap();
        let mut waits = 0;
        assert!(Lock::take(&project, &mut || waits += 1).is_err());
        assert_eq!(waits, TRIES);
        let mut waits = 0;
        let lock = Lock::take(&project, &mut || {
            waits += 1;
            if waits == 3 {
                fs::remove_file(beside(&project, LOCK)).unwrap();
            }
        });
        assert!(lock.is_ok() && waits == 3);
        drop(lock);
        assert!(!beside(&project, LOCK).exists());
    }
}
