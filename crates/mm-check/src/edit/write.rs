//! Writing the files of a project. Nothing else in MechMesh writes into a project folder.
//!
//! A folder may come from a stranger, so nothing is ever written through a symbolic link. The new text goes into a new
//! file beside the old one and takes its place in one step. The new file of the project is also the lock: the system
//! gives its name to one program only.

use super::{Refusal, Stop};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Behind the name of a file: its new text, until it takes the place of the old one.
const NEW: &str = ".mechmesh-new";
/// How often the lock is tried again. The caller waits between two tries.
const TRIES: usize = 20;

fn failed(path: &Path, what: &str, e: &io::Error) -> Stop {
    Stop::Failed(format!("{} {what}: {e}", path.display()))
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn new_name(path: &Path) -> PathBuf {
    path.with_file_name(name_of(path) + NEW)
}

/// Is this a normal file? Nothing if it is not there. A symbolic link is never followed.
pub(super) fn is_normal(path: &Path) -> Result<bool, Stop> {
    match path.symlink_metadata() {
        Ok(facts) if facts.is_file() => Ok(true),
        Ok(facts) => {
            let what = if facts.is_symlink() { "a symbolic link" } else { "no file" };
            Err(Refusal::new("not-a-normal-file", format!("{} is {what}. Only a normal file is changed", name_of(path))).into())
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(failed(path, "cannot be read", &e)),
    }
}

/// The bytes that stand there now. Nothing if there is no file.
fn bytes(path: &Path) -> Result<Option<Vec<u8>>, Stop> {
    if !is_normal(path)? {
        return Ok(None);
    }
    fs::read(path).map(Some).map_err(|e| failed(path, "cannot be read", &e))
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

    /// Write and flush, so that a full disk is noticed here.
    fn write(&mut self, text: &[u8], like: Option<&Path>) -> io::Result<()> {
        let Some(file) = &mut self.file else { return Ok(()) };
        file.write_all(text)?;
        if let Some(facts) = like.and_then(|path| path.symlink_metadata().ok()) {
            file.set_permissions(facts.permissions())?;
        }
        file.sync_all()
    }

    fn holds(&mut self, text: &[u8]) -> bool {
        let mut is = Vec::new();
        let read = self.file.as_mut().is_some_and(|file| file.seek(SeekFrom::Start(0)).and_then(|_| file.read_to_end(&mut is)).is_ok());
        read && is == text && self.is_ours()
    }

    /// Take the place of the old file.
    fn replace(mut self, old: &Path) -> io::Result<()> {
        // Windows moves no file that is open.
        let file = self.file.take();
        drop(file);
        fs::rename(&self.path, old).inspect_err(|_| drop(fs::remove_file(&self.path)))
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
    fn is_one(&self) -> bool {
        self.old != self.new
    }
}

/// Only one program at a time edits a project. The lock is the new file of the project, still empty.
pub(super) struct Lock {
    project: Made,
}

impl Lock {
    /// `wait` is called between two tries.
    pub(super) fn take(project: &Path, wait: &mut dyn FnMut()) -> Result<Lock, Stop> {
        let path = new_name(project);
        for left in (0..=TRIES).rev() {
            match Made::new(path.clone()) {
                Ok(project) => return Ok(Lock { project }),
                Err(e) if e.kind() == ErrorKind::AlreadyExists && left > 0 => wait(),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => return Err(busy(&path)),
                Err(e) => return Err(failed(&path, "cannot be made", &e)),
            }
        }
        Err(busy(&path))
    }

    /// Write both files, or none. `before_the_end` is for tests: something that happens just before the files are compared.
    pub(super) fn write(mut self, project: &Change, layout: &Change, before_the_end: &dyn Fn()) -> Result<(), Stop> {
        let mut new_layout = None;
        if let Some(text) = layout.new.filter(|_| layout.is_one()) {
            let path = new_name(layout.path);
            let mut made = Made::new(path.clone()).map_err(|e| if e.kind() == ErrorKind::AlreadyExists { busy(&path) } else { failed(&path, "cannot be made", &e) })?;
            made.write(text, Some(layout.path)).map_err(|e| failed(&path, "cannot be written", &e))?;
            new_layout = Some((made, text));
        }
        let new_project = project.new.filter(|_| project.is_one()).unwrap_or_default();
        self.project.write(new_project, Some(project.path)).map_err(|e| failed(&self.project.path, "cannot be written", &e))?;

        before_the_end();
        for file in [project, layout] {
            if bytes(file.path)?.as_deref() != file.old {
                return Err(changed(file.path));
            }
        }
        if !self.project.holds(new_project) || new_layout.as_mut().is_some_and(|(made, text)| !made.holds(text)) {
            return Err(busy(&self.project.path));
        }

        if layout.is_one() {
            match new_layout {
                Some((made, _)) => made.replace(layout.path),
                None => fs::remove_file(layout.path),
            }
            .map_err(|e| failed(layout.path, "cannot be replaced", &e))?;
        }
        if project.is_one() {
            if let Err(e) = self.project.replace(project.path) {
                let why = failed(project.path, "cannot be replaced", &e);
                return Err(match layout.is_one().then(|| put_back(layout)) {
                    Some(Err(second)) => Stop::Failed(format!("{why}. The change of {} could not be taken back: {second}", layout.path.display())),
                    _ => why,
                });
            }
        }
        Ok(())
    }
}

/// The layout as it was, after the project could not be written.
fn put_back(layout: &Change) -> io::Result<()> {
    let Some(old) = layout.old else { return fs::remove_file(layout.path) };
    let mut made = Made::new(new_name(layout.path))?;
    made.write(old, Some(layout.path))?;
    made.replace(layout.path)
}

pub(super) fn changed(path: &Path) -> Stop {
    Refusal::new("changed-since", format!("{} was changed since you last read it. Nothing was written", name_of(path))).into()
}

fn busy(lock: &Path) -> Stop {
    let text = "Another MechMesh may be editing this project. If none is running, the lock can be removed";
    Refusal { lock: Some(name_of(lock)), ..Refusal::new("busy", text) }.into()
}

/// Remove the lock that a program has left behind, and nothing else. Returns the names of the files that went.
pub fn break_lock(project: &Path) -> Result<Vec<String>, Stop> {
    let files = [Some(project.to_path_buf()), super::layout_of(project)];
    let locks: Vec<PathBuf> = files.into_iter().flatten().map(|path| new_name(&path)).collect();
    let mut gone = Vec::new();
    let mut there = Vec::new();
    // First all of them are looked at.
    for lock in &locks {
        if is_normal(lock)? {
            there.push(lock);
        }
    }
    for lock in there {
        fs::remove_file(lock).map_err(|e| failed(lock, "cannot be removed", &e))?;
        gone.push(name_of(lock));
    }
    Ok(gone)
}

/// The first file of a new project. The folder is made, or it must be empty.
pub(super) fn new_project(folder: &Path, text: &str) -> Result<(), Stop> {
    let not_empty = |why: &str| Stop::from(Refusal::new("not-empty", why));
    match folder.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => fs::create_dir_all(folder).map_err(|e| failed(folder, "cannot be made", &e))?,
        Err(e) => return Err(failed(folder, "cannot be read", &e)),
        Ok(_) if !folder.is_dir() => return Err(not_empty("there is a file with this name. Give the name of a new folder, or of an empty one")),
        Ok(_) => {
            if fs::read_dir(folder).map_err(|e| failed(folder, "cannot be read", &e))?.next().is_some() {
                return Err(not_empty("the folder has files in it. Choose an empty one"));
            }
        }
    }
    // The file gets its name when it is whole, and never takes the place of another one.
    let path = folder.join("project.yaml");
    let mut made = Made::new(new_name(&path)).map_err(|e| failed(&path, "cannot be made", &e))?;
    made.write(text.as_bytes(), None).map_err(|e| failed(&path, "cannot be written", &e))?;
    if is_normal(&path)? {
        return Err(not_empty("the folder has files in it. Choose an empty one"));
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
        put_back(&Change { path: &layout, old: Some(b"places"), new: Some(b"new places") }).unwrap();
        assert_eq!(text(&folder, "project.layout.yaml"), "places");
        put_back(&Change { path: &layout, old: None, new: Some(b"places") }).unwrap();
        assert!(!layout.exists());
    }

    #[test]
    fn the_lock_is_tried_again() {
        let folder = folder("write-wait");
        let project = folder.join("project.yaml");
        fs::write(new_name(&project), "").unwrap();
        let mut waits = 0;
        assert!(Lock::take(&project, &mut || waits += 1).is_err());
        assert_eq!(waits, TRIES);
        let mut waits = 0;
        let lock = Lock::take(&project, &mut || {
            waits += 1;
            if waits == 3 {
                fs::remove_file(new_name(&project)).unwrap();
            }
        });
        assert!(lock.is_ok() && waits == 3);
        drop(lock);
        assert!(!new_name(&project).exists());
    }
}
