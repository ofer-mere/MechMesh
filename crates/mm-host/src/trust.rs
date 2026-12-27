//! The trust mark: no code of a project or a library starts before its user has said yes.
//!
//! The way of a launch line: [`Launch::new`] checks it. [`Starts`] is the list of everything that one project would start.
//! The user sees this list and says yes, and [`Store::give`] writes that down. Only then [`Store::permits`] gives a
//! [`Permit`] for each line, and nothing in this crate starts a launch line without one. Behaviours that are compiled into the program
//! need none.
//!
//! **What a mark covers:** the real path of the project folder, and the exact list of library folders with their launch
//! lines. If this list changes in any way, the user is asked again. If only the content of a file changes, or another
//! interpreter is found, the user is not asked again. The list always shows the interpreter.
//!
//! **What it does not do:** a program that was trusted has all rights of its user, and could write a mark itself.

use crate::fingerprint::fingerprint;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// The line `launch: python3 behaviours/x.py` of a library, checked. Nothing is started by it: that needs a [`Permit`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Launch {
    folder: PathBuf,
    line: String,
    file: PathBuf,
}

impl Launch {
    /// `library` is the folder that holds `library.yaml`. The line must be exactly `python3 <file>`, and the file must be a
    /// normal file inside this folder, also when all links are followed.
    ///
    /// On other systems than Linux every line is refused in this version.
    pub fn new(library: &Path, line: &str) -> Result<Launch, String> {
        if !cfg!(target_os = "linux") {
            return Err("this version runs parts written in Python on Linux only".into());
        }
        let refuse = |why: &str| format!("the launch line {line:?} of the library {} cannot be used: {why}", library.display());
        let file = line.strip_prefix("python3 ").filter(|file| !file.is_empty() && !file.starts_with('-') && !file.contains(|c: char| c.is_whitespace() || c.is_control()));
        let file = Path::new(file.ok_or_else(|| refuse("it must be exactly \"python3 \" and the name of one file, without spaces in it"))?);
        // Before anything on the disk is touched, so the answer never tells whether a file outside exists
        let outside = || refuse("the file must lie inside the folder of the library");
        if !file.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)) {
            return Err(outside());
        }
        let folder = real_folder(library)?;
        let real = folder.join(file).canonicalize().map_err(|e| refuse(&format!("the file cannot be found: {e}")))?;
        if !real.starts_with(&folder) {
            return Err(outside());
        }
        if !real.is_file() {
            return Err(refuse("this is not a normal file"));
        }
        Ok(Launch { folder, line: line.into(), file: real })
    }

    /// The real path of the library's folder.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The line as the library writes it.
    pub fn line(&self) -> &str {
        &self.line
    }

    /// The real path of the file.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// The fingerprint of the code, for [`Code::Files`](mm_contract::Code::Files): all normal files of the folder in which the file lies, with
    /// its subfolders. Files that the code imports from elsewhere are not in it.
    pub fn fingerprint(&self) -> Result<String, String> {
        fingerprint(self.file.parent().unwrap_or(&self.folder))
    }
}

/// The real path of a folder. It must be plain text, because it is shown, stored and compared as text.
fn real_folder(folder: &Path) -> Result<PathBuf, String> {
    let real = folder.canonicalize().map_err(|e| format!("the folder {} cannot be found: {e}", folder.display()))?;
    if !real.is_dir() {
        return Err(format!("{} is not a folder", real.display()));
    }
    if real.to_str().is_none() {
        return Err(format!("the name of the folder {} is not plain text (UTF-8)", real.display()));
    }
    Ok(real)
}

/// Everything that a run of one project would start by a launch line: what the user is asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Starts {
    project: PathBuf,
    /// Sorted, each once.
    launches: Vec<Launch>,
    interpreter: Option<PathBuf>,
}

impl Starts {
    /// `launches` holds the lines that are in use, in any order. If there is one, the interpreter must be there too: it is the
    /// program that `MECHMESH_PYTHON` names, or the first `python3` on the PATH.
    pub fn new(project: &Path, launches: impl IntoIterator<Item = Launch>) -> Result<Starts, String> {
        let mut launches: Vec<Launch> = launches.into_iter().collect();
        launches.sort();
        launches.dedup();
        let find = || find_python(std::env::var_os("MECHMESH_PYTHON"), std::env::var_os("PATH"));
        let interpreter = if launches.is_empty() { None } else { Some(find()?) };
        Ok(Starts { project: real_folder(project)?, launches, interpreter })
    }

    /// The real path of the project's folder.
    pub fn project(&self) -> &Path {
        &self.project
    }

    /// The launch lines, sorted by folder and line, each once.
    pub fn launches(&self) -> &[Launch] {
        &self.launches
    }

    /// The full path of the program that starts them all. None if there is no launch line.
    pub fn interpreter(&self) -> Option<&Path> {
        self.interpreter.as_deref()
    }

    /// A fingerprint of everything that the user is shown, the interpreter too. [`Store::give`] wants it back, so that
    /// nothing else is trusted than what was shown.
    pub fn ask(&self) -> String {
        let mut hash = Sha256::new();
        let mut add = |text: &str| {
            hash.update((text.len() as u64).to_le_bytes());
            hash.update(text);
        };
        add("mechmesh-trust-1");
        add(&text(&self.project));
        add(&self.interpreter.as_deref().map(text).unwrap_or_default());
        for launch in &self.launches {
            add(&text(&launch.folder));
            add(&launch.line);
        }
        hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }

    /// What is written down: folder to launch lines.
    fn folders(&self) -> BTreeMap<String, Vec<String>> {
        let mut out = BTreeMap::<String, Vec<String>>::new();
        for launch in &self.launches {
            out.entry(text(&launch.folder)).or_default().push(launch.line.clone());
        }
        out
    }
}

/// `real_folder` has refused every path that is not plain text. The interpreter's path is only shown and compared.
fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// The full path of the interpreter. `named` is `MECHMESH_PYTHON`, `search` is the PATH.
///
/// It is not resolved to what a link leads to: Python finds a virtual environment by the path it is started with.
/// Relative and empty entries of the PATH mean the current folder, which can be the folder of a stranger. They are skipped.
fn find_python(named: Option<OsString>, search: Option<OsString>) -> Result<PathBuf, String> {
    if let Some(named) = named.filter(|n| !n.is_empty()) {
        let path = PathBuf::from(named);
        return if path.is_absolute() && is_program(&path) {
            Ok(path)
        } else {
            Err(format!("MECHMESH_PYTHON must be the full path of a Python program, and {} is not", path.display()))
        };
    }
    let found = std::env::split_paths(&search.unwrap_or_default()).filter(|folder| folder.is_absolute()).map(|folder| folder.join("python3")).find(|p| is_program(p));
    found.ok_or_else(|| "no python3 was found on the PATH. Install Python 3.10 or newer, or name it with MECHMESH_PYTHON".into())
}

fn is_program(path: &Path) -> bool {
    let Ok(about) = fs::metadata(path) else { return false };
    #[cfg(unix)]
    let may_run = std::os::unix::fs::PermissionsExt::mode(&about.permissions()) & 0o111 != 0;
    #[cfg(not(unix))]
    let may_run = true;
    about.is_file() && may_run
}

/// The right to start one launch line with one interpreter. [`Store::permits`] is the only place that makes one.
///
/// It does not last by itself: at each start the mark is read again, so a permit that somebody has kept is worth nothing after
/// [`Store::take_back`].
///
/// ```compile_fail
/// # fn no(launch: mm_host::Launch, old: mm_host::Permit) -> mm_host::Permit {
/// mm_host::Permit { launch, ..old } // the fields are private, and that is the only thing wrong here
/// # }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permit {
    launch: Launch,
    interpreter: PathBuf,
    /// The store and the list that this came from.
    given: Arc<(Store, Starts)>,
}

impl Permit {
    pub fn launch(&self) -> &Launch {
        &self.launch
    }

    /// The full path of the program.
    pub fn interpreter(&self) -> &Path {
        &self.interpreter
    }

    /// Every start asks this first. The line must still lead to the same file, the user's mark must still be there, and the folder of the
    /// code must hold only what a fingerprint can cover: no links, and at most 16 MiB.
    pub(crate) fn still_true(&self) -> Result<(), String> {
        if Launch::new(&self.launch.folder, &self.launch.line)? != self.launch {
            return Err(format!("the launch line {:?} leads to another file than before", self.launch.line));
        }
        let (store, starts) = &*self.given;
        if store.trust(starts)? != Trust::Given {
            return Err("the trust mark of this project was taken back or has changed".into());
        }
        self.launch.fingerprint().map(|_| ())
    }
}

/// What a yes means. Everybody who asks the user shows this text, word for word, below the list of what would start.
pub const TRUSTING_MEANS: &str = "Trusting this folder lets MechMesh start its programs now and after you change them. It does not ask again when a file changes.";

/// The user has seen the list and [`TRUSTING_MEANS`], and has said yes. [`Store::give`] wants it.
///
/// **Only two places may make one:** the question of `mechmesh trust`, and the call `trust` of the control interface, which the app sends after
/// its own question. A project file, a recording, a page or a default must never lead to it. A test in this file looks for every other use.
#[derive(Debug)]
pub struct UserSaidYes(());

impl UserSaidYes {
    pub fn to_the_question() -> UserSaidYes {
        UserSaidYes(())
    }
}

/// Whether a project may start its code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    /// It starts nothing by a launch line.
    NotNeeded,
    Needed,
    Given,
}

/// Why there is no permit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoPermit {
    /// The user has not said yes to this list.
    NotTrusted,
    /// The marks cannot be used. With a sentence for the user.
    BadStore(String),
}

impl fmt::Display for NoPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoPermit::NotTrusted => f.write_str("this project starts code that you have not trusted yet"),
            NoPermit::BadStore(why) => f.write_str(why),
        }
    }
}
impl std::error::Error for NoPermit {}

/// The trust marks of this user: the file `trust.json` in the user's configuration folder.
///
/// That folder is the one that `MECHMESH_CONFIG` names. Without it: `$XDG_CONFIG_HOME/mechmesh` or `~/.config/mechmesh`, and on
/// Windows `%APPDATA%\MechMesh`. A file that is damaged means that nothing is trusted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Store {
    folder: PathBuf,
}

const FILE: &str = "trust.json";
/// A larger file counts as damaged. The number is a choice.
const MOST_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Marks {
    /// The version of this file.
    trust: u32,
    /// The folder of a project to its library folders with their launch lines.
    projects: BTreeMap<String, BTreeMap<String, Vec<String>>>,
}

impl Store {
    /// The store of the user who runs this program.
    pub fn of_the_user() -> Result<Store, String> {
        config_folder(|name| std::env::var_os(name)).map(|folder| Store { folder })
    }

    /// The folder of the store.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Whether the user has said yes to exactly this list.
    pub fn trust(&self, starts: &Starts) -> Result<Trust, String> {
        if starts.launches.is_empty() {
            return Ok(Trust::NotNeeded);
        }
        self.outside_of(starts)?;
        let given = self.read().projects.get(&text(&starts.project)) == Some(&starts.folders());
        Ok(if given { Trust::Given } else { Trust::Needed })
    }

    /// Writes down that the user said yes to this list. `ask` is [`Starts::ask`] of the list that the user was shown. If the list
    /// has changed since, nothing is trusted.
    ///
    /// **Only a direct act of the user may lead here:** see [`UserSaidYes`].
    pub fn give(&self, starts: &Starts, ask: &str, _: UserSaidYes) -> Result<(), String> {
        if starts.ask() != ask {
            return Err("what this project would start has changed since you were asked. Look at the list again".into());
        }
        self.outside_of(starts)?;
        let mut marks = self.read();
        if starts.launches.is_empty() {
            return Ok(());
        }
        marks.projects.insert(text(&starts.project), starts.folders());
        self.write(&marks)
    }

    /// Takes the mark of a project back. `Ok(false)`: there was none. The folder of the project may be gone already.
    pub fn take_back(&self, project: &Path) -> Result<bool, String> {
        let project = project.canonicalize().or_else(|_| std::path::absolute(project)).map_err(|e| format!("{} is not a folder: {e}", project.display()))?;
        let mut marks = self.read();
        if marks.projects.remove(&text(&project)).is_none() {
            return Ok(false);
        }
        self.write(&marks).map(|()| true)
    }

    /// One permit for each of [`Starts::launches`], in that order, if the user has said yes to exactly this list.
    /// **The only way to a [`Permit`].**
    pub fn permits(&self, starts: &Starts) -> Result<Vec<Permit>, NoPermit> {
        match (self.trust(starts).map_err(NoPermit::BadStore)?, &starts.interpreter) {
            (Trust::NotNeeded, _) => Ok(vec![]),
            (Trust::Given, Some(python)) => {
                let given = Arc::new((self.clone(), starts.clone()));
                Ok(starts.launches.iter().map(|launch| Permit { launch: launch.clone(), interpreter: python.clone(), given: given.clone() }).collect())
            }
            _ => Err(NoPermit::NotTrusted),
        }
    }

    /// A folder of a stranger could bring its own marks, so the store may lie in none of them.
    fn outside_of(&self, starts: &Starts) -> Result<(), String> {
        let store = real_or_planned(&self.folder)?;
        let file = store.join(FILE).canonicalize().unwrap_or_else(|_| store.join(FILE));
        for folder in std::iter::once(starts.project.as_path()).chain(starts.launches.iter().map(Launch::folder)) {
            if store.starts_with(folder) || file.starts_with(folder) {
                return Err(format!(
                    "your trust marks would lie in {}, inside {}. A project could then trust itself. Choose another folder with MECHMESH_CONFIG",
                    store.display(),
                    folder.display()
                ));
            }
        }
        Ok(())
    }

    /// A file with another version than ours. For reading it counts as empty, but it must not be written over.
    fn is_newer(&self) -> bool {
        self.bytes().and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok()?.get("trust")?.as_u64()).is_some_and(|version| version > 1)
    }

    /// What is written down. Everything that cannot be read as marks means that there are none.
    fn read(&self) -> Marks {
        let marks = self.bytes().and_then(|bytes| serde_json::from_slice::<Marks>(&bytes).ok());
        marks.filter(|m| m.trust == 1).unwrap_or(Marks { trust: 1, projects: BTreeMap::new() })
    }

    fn bytes(&self) -> Option<Vec<u8>> {
        let path = self.folder.join(FILE);
        let mut bytes = vec![];
        let normal = fs::metadata(&path).is_ok_and(|about| about.is_file()); // to open a pipe could wait for ever
        let read = normal && File::open(&path).and_then(|f| f.take(MOST_BYTES + 1).read_to_end(&mut bytes)).is_ok_and(|n| n as u64 <= MOST_BYTES);
        read.then_some(bytes)
    }

    /// Writes a new file beside the old one and then puts it in its place, so nobody ever reads half a file.
    fn write(&self, marks: &Marks) -> Result<(), String> {
        let failed = |e: std::io::Error| format!("the trust mark cannot be written into {}: {e}", self.folder.display());
        let mut make = fs::DirBuilder::new();
        make.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
        make.create(&self.folder).map_err(failed)?;
        if self.is_newer() {
            return Err(format!("the trust marks in {} were written by a newer MechMesh, and writing would lose them", self.folder.display()));
        }
        let mut json = serde_json::to_vec_pretty(marks).map_err(|e| e.to_string())?;
        json.push(b'\n');
        let new = self.folder.join(format!("{FILE}.{}.new", std::process::id()));
        let _ = fs::remove_file(&new); // left by an earlier program with the same number
        let mut open = File::options();
        open.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
        let written = open.open(&new).and_then(|mut f| f.write_all(&json).and_then(|()| f.sync_all())).and_then(|()| fs::rename(&new, self.folder.join(FILE)));
        written.map_err(|e| {
            let _ = fs::remove_file(&new);
            failed(e)
        })
    }
}

/// The real path of a folder that may not exist yet: that of the nearest folder above it, and the rest of the name.
fn real_or_planned(folder: &Path) -> Result<PathBuf, String> {
    for above in folder.ancestors() {
        match above.canonicalize() {
            Ok(real) => {
                let rest = folder.strip_prefix(above).unwrap_or(Path::new(""));
                return Ok(real.join(rest));
            }
            // A link to nowhere: its target could be made later, inside the project
            Err(e) if e.kind() == ErrorKind::NotFound && fs::symlink_metadata(above).is_err() => {}
            Err(e) => return Err(format!("the folder of your trust marks, {}, cannot be used: {e}", folder.display())),
        }
    }
    Err(format!("the folder of your trust marks, {}, cannot be used", folder.display()))
}

/// Where the user's configuration lies. `var` gives a variable of the environment.
fn config_folder(var: impl Fn(&str) -> Option<OsString>) -> Result<PathBuf, String> {
    let plain = |path: &Path| path.is_absolute() && !path.components().any(|c| c == Component::ParentDir);
    let given = |name| var(name).filter(|v: &OsString| v != OsStr::new("")).map(PathBuf::from);
    if let Some(folder) = given("MECHMESH_CONFIG") {
        // A relative one would mean the current folder, which can be that of a stranger
        return if plain(&folder) { Ok(folder) } else { Err(format!("MECHMESH_CONFIG must be a full path without '..', and {} is not", folder.display())) };
    }
    let full = |name| given(name).filter(|p| plain(p));
    let folder = if cfg!(windows) {
        full("APPDATA").map(|f| f.join("MechMesh"))
    } else {
        full("XDG_CONFIG_HOME").or_else(|| full("HOME").map(|f| f.join(".config"))).map(|f| f.join("mechmesh"))
    };
    folder.ok_or_else(|| "there is no folder for your trust marks. Name one with MECHMESH_CONFIG".into())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::testing::folder;
    use std::os::unix::fs::{PermissionsExt, symlink};

    /// `top/project` with a library in `top/project/lib`, one outside in `top/shared`, and a program `top/bin/python3`.
    fn setting(name: &str) -> PathBuf {
        let top = folder(name);
        for file in ["project/lib/parts/a.py", "project/lib/parts/b.py", "shared/c.py", "secret.py", "bin/python3"] {
            fs::create_dir_all(top.join(file).parent().unwrap()).unwrap();
            fs::write(top.join(file), "").unwrap();
        }
        fs::set_permissions(top.join("bin/python3"), fs::Permissions::from_mode(0o755)).unwrap();
        top
    }
    fn starts(top: &Path, lines: &[(&str, &str)]) -> Starts {
        let mut launches: Vec<Launch> = lines.iter().map(|(lib, file)| Launch::new(&top.join(lib), &format!("python3 {file}")).unwrap()).collect();
        launches.sort();
        launches.dedup();
        Starts { project: top.join("project"), launches, interpreter: Some(top.join("bin/python3")) }
    }
    fn store(top: &Path) -> Store {
        Store { folder: top.join("config/deep") }
    }

    /// `UserSaidYes` is only as good as the few places that make one.
    #[test]
    fn nobody_else_says_yes_for_the_user() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let word = ["UserSaidYes", "::to_the_question"].concat();
        let mut open: Vec<PathBuf> = fs::read_dir(crates).unwrap().map(|e| e.unwrap().path().join("src")).filter(|p| p.is_dir()).collect();
        let mut found = vec![];
        while let Some(folder) = open.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    open.push(path);
                } else if fs::read_to_string(&path).is_ok_and(|text| text.contains(&word)) {
                    found.push(path.canonicalize().unwrap());
                }
            }
        }
        // This file (its tests) always, so the search does find things. The other two are the two questions
        assert!(found.iter().any(|p| p.ends_with("mm-host/src/trust.rs")));
        let may = ["mm-host/src/trust.rs", "mechmesh/src/trust.rs", "mm-session/src/control.rs"];
        found.retain(|p| !may.iter().any(|m| p.ends_with(m)));
        assert_eq!(found, Vec::<PathBuf>::new());
    }

    #[test]
    fn launch_lines() {
        let top = setting("launch");
        let lib = top.join("project/lib");
        let good = Launch::new(&lib, "python3 parts/a.py").unwrap();
        assert_eq!((good.folder(), good.line(), good.file()), (lib.as_path(), "python3 parts/a.py", lib.join("parts/a.py").as_path()));
        for bad in [
            "python3",
            "python3 ",
            "python3  parts/a.py",
            "python3 parts/a.py ",
            "python3 parts/a.py --fast",
            "python3 -m http.server",
            "python3 -c",
            "python3 parts/a.py;ls",
            "python3 parts/a.py\nls",
            "python parts/a.py",
            "/usr/bin/python3 parts/a.py",
            "PYTHON3 parts/a.py",
            " python3 parts/a.py",
            "sh parts/a.py",
            "python3\tparts/a.py",
            "python3 parts",
            "python3 parts/nothing.py",
            "python3 \"parts/a.py\"",
            "",
        ] {
            assert!(Launch::new(&lib, bad).is_err(), "{bad:?}");
        }
        // Outside: the same answer for a file that is there and one that is not
        symlink(top.join("secret.py"), lib.join("link.py")).unwrap();
        symlink(&top, lib.join("up")).unwrap();
        symlink("parts/a.py", lib.join("own.py")).unwrap();
        for bad in ["../../secret.py", "../../nothing.py", "parts/../parts/a.py", "/etc/passwd", "/nothing", "link.py", "up/secret.py"] {
            let said = Launch::new(&lib, &format!("python3 {bad}")).unwrap_err();
            assert!(said.contains("must lie inside the folder of the library"), "{bad}: {said}");
        }
        assert_eq!(Launch::new(&lib, "python3 own.py").unwrap().file(), lib.join("parts/a.py"));
        fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn the_interpreter_is_never_found_through_the_current_folder() {
        let top = setting("python");
        let path = |parts: &[&Path]| Some(std::env::join_paths(parts).unwrap());
        let (empty, here) = (Path::new(""), Path::new("."));
        let bin = top.join("bin");
        assert_eq!(find_python(None, path(&[empty, here, Path::new("bin"), &top, &bin])), Ok(bin.join("python3")));
        assert!(find_python(None, path(&[empty, here, &top])).unwrap_err().contains("no python3"));
        // A relative folder in which there really is one, seen from here
        let relative = Path::new(&"../".repeat(40)).join(bin.strip_prefix("/").unwrap());
        assert!(is_program(&relative.join("python3")));
        assert!(find_python(None, path(&[&relative])).unwrap_err().contains("no python3"));
        assert!(find_python(None, None).is_err());
        // A link stays as it is: a virtual environment is found by it
        symlink(bin.join("python3"), top.join("python3")).unwrap();
        assert_eq!(find_python(None, path(&[&top, &bin])), Ok(top.join("python3")));
        // A folder and a file that is no program are passed over
        fs::create_dir_all(top.join("f/python3")).unwrap();
        fs::write(top.join("shared/python3"), "").unwrap();
        assert_eq!(find_python(None, path(&[&top.join("f"), &top.join("shared"), &bin])), Ok(bin.join("python3")));

        let named = |p: &Path| find_python(Some(p.into()), path(&[&bin]));
        assert_eq!(named(&top.join("python3")), Ok(top.join("python3")));
        assert_eq!(named(empty), Ok(bin.join("python3")), "an empty variable is no variable");
        for bad in [Path::new("python3"), Path::new("bin/python3"), &top.join("nothing"), &top.join("shared/python3"), &bin] {
            assert!(named(bad).unwrap_err().contains("MECHMESH_PYTHON"), "{}", bad.display());
        }
        fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn the_folder_of_the_marks() {
        let of = |vars: &[(&str, &str)]| config_folder(|name| vars.iter().find(|(n, _)| *n == name).map(|(_, v)| v.into()));
        let home = ("HOME", "/home/u");
        assert_eq!(of(&[home]), Ok("/home/u/.config/mechmesh".into()));
        assert_eq!(of(&[home, ("XDG_CONFIG_HOME", "/x")]), Ok("/x/mechmesh".into()));
        assert_eq!(of(&[home, ("XDG_CONFIG_HOME", "x")]), Ok("/home/u/.config/mechmesh".into()));
        assert_eq!(of(&[home, ("MECHMESH_CONFIG", "/m")]), Ok("/m".into()));
        assert_eq!(of(&[home, ("MECHMESH_CONFIG", "")]), Ok("/home/u/.config/mechmesh".into()));
        for bad in ["m", "./m", "/a/../m"] {
            assert!(of(&[home, ("MECHMESH_CONFIG", bad)]).unwrap_err().contains("full path"), "{bad}");
        }
        assert!(of(&[]).is_err() && of(&[("HOME", "u")]).is_err());
    }

    #[test]
    fn a_mark_covers_exactly_the_list() {
        let top = setting("marks");
        let store = store(&top);
        let one = starts(&top, &[("project/lib", "parts/a.py")]);
        assert_eq!((store.trust(&one), store.permits(&one)), (Ok(Trust::Needed), Err(NoPermit::NotTrusted)));
        // What was shown is not what would be trusted now
        assert!(store.give(&starts(&top, &[("shared", "c.py")]), &one.ask(), UserSaidYes::to_the_question()).unwrap_err().contains("has changed"));
        assert!(!store.folder.exists());

        store.give(&one, &one.ask(), UserSaidYes::to_the_question()).unwrap();
        assert_eq!(store.trust(&one), Ok(Trust::Given));
        let permits = store.permits(&one).unwrap();
        assert_eq!((permits.len(), permits[0].launch(), permits[0].interpreter()), (1, &one.launches[0], top.join("bin/python3").as_path()));
        // The same line twice is one line
        assert_eq!(store.trust(&starts(&top, &[("project/lib", "parts/a.py"), ("project/lib", "parts/a.py")])), Ok(Trust::Given));

        // Another line, one more line, one more folder, the same line in another folder
        for other in [
            vec![("project/lib", "parts/b.py")],
            vec![("project/lib", "parts/a.py"), ("project/lib", "parts/b.py")],
            vec![("project/lib", "parts/a.py"), ("shared", "c.py")],
            vec![("shared", "c.py")],
        ] {
            assert_eq!(store.permits(&starts(&top, &other)), Err(NoPermit::NotTrusted), "{other:?}");
        }
        // Another project with the same library
        let other = Starts { project: top.join("shared"), ..one.clone() };
        assert_eq!(store.trust(&other), Ok(Trust::Needed));
        // Another interpreter needs no new mark, but the question was another one
        let python = Starts { interpreter: Some(top.join("other/python3")), ..one.clone() };
        assert_eq!(store.trust(&python), Ok(Trust::Given));
        assert_ne!(python.ask(), one.ask());
        // Nothing to start
        let nothing = Starts { launches: vec![], interpreter: None, ..one.clone() };
        assert_eq!((store.trust(&nothing), store.permits(&nothing)), (Ok(Trust::NotNeeded), Ok(vec![])));

        // Two projects side by side, then one mark is taken back
        store.give(&other, &other.ask(), UserSaidYes::to_the_question()).unwrap();
        assert_eq!(store.take_back(&top.join("project")), Ok(true));
        assert_eq!(store.take_back(&top.join("project")), Ok(false));
        assert_eq!((store.trust(&one), store.trust(&other)), (Ok(Trust::Needed), Ok(Trust::Given)));
        fs::remove_dir_all(top.join("shared")).unwrap();
        assert_eq!(store.take_back(&top.join("shared")), Ok(true));
        assert_eq!(fs::read_dir(&store.folder).unwrap().count(), 1, "no temporary file is left");
        fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn a_library_behind_a_link() {
        let top = setting("library-link");
        let store = store(&top);
        symlink(top.join("project/lib"), top.join("project/linked")).unwrap();
        let through = starts(&top, &[("project/linked", "parts/a.py")]);
        assert_eq!(through.launches[0].folder(), top.join("project/lib"), "the real folder is shown and marked");
        store.give(&through, &through.ask(), UserSaidYes::to_the_question()).unwrap();
        let permit = store.permits(&through).unwrap().remove(0);
        assert_eq!(permit.still_true(), Ok(()));
        // The link leads to another library now: another list
        let other = top.join("other/parts");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("a.py"), "").unwrap();
        fs::remove_file(top.join("project/linked")).unwrap();
        symlink(top.join("other"), top.join("project/linked")).unwrap();
        assert_eq!(store.trust(&starts(&top, &[("project/linked", "parts/a.py")])), Ok(Trust::Needed));
        // Taken back after the permit was given
        store.take_back(&top.join("project")).unwrap();
        assert!(permit.still_true().unwrap_err().contains("taken back"));
        store.give(&through, &through.ask(), UserSaidYes::to_the_question()).unwrap();
        assert_eq!(permit.still_true(), Ok(()));
        // A link beside the code
        symlink(top.join("secret.py"), top.join("project/lib/parts/link.py")).unwrap();
        assert!(permit.still_true().unwrap_err().contains("is a link"));
        fs::remove_file(top.join("project/lib/parts/link.py")).unwrap();
        // A file that became a link after the permit was given
        fs::remove_file(top.join("project/lib/parts/a.py")).unwrap();
        symlink("b.py", top.join("project/lib/parts/a.py")).unwrap();
        assert!(permit.still_true().unwrap_err().contains("another file"));
        fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn a_damaged_store_trusts_nothing() {
        let top = setting("damaged");
        let (store, one) = (store(&top), starts(&top, &[("project/lib", "parts/a.py")]));
        store.give(&one, &one.ask(), UserSaidYes::to_the_question()).unwrap();
        let file = store.folder.join(FILE);
        let good = fs::read_to_string(&file).unwrap();
        let bad = [
            String::new(),
            "null".into(),
            good[..good.len() / 2].into(),
            good.replace("\"trust\": 1", "\"trust\": 2"),
            good.replace("\"trust\": 1", "\"trust\": 1, \"all\": true"),
            good.replace("python3 parts/a.py", "*"),
            format!("{good}{good}"),
            format!("{good}{}", " ".repeat(MOST_BYTES as usize)),
        ];
        for text in &bad {
            fs::write(&file, text).unwrap();
            assert_eq!(store.permits(&one), Err(NoPermit::NotTrusted), "{:?}", &text[..text.len().min(200)]);
        }
        // It can be repaired by asking again
        // One of a newer program is not: it stays as it is
        let newer = good.replace("\"trust\": 1", "\"trust\": 2, \"new\": 5");
        fs::write(&file, &newer).unwrap();
        assert!(store.give(&one, &one.ask(), UserSaidYes::to_the_question()).unwrap_err().contains("newer"));
        assert_eq!(fs::read_to_string(&file).unwrap(), newer);
        fs::write(&file, "").unwrap();
        store.give(&one, &one.ask(), UserSaidYes::to_the_question()).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), good);
        // Something that is no file
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert_eq!(store.trust(&one), Ok(Trust::Needed));
        assert!(store.give(&one, &one.ask(), UserSaidYes::to_the_question()).is_err());
        fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn a_project_cannot_bring_its_own_marks() {
        let top = setting("inside");
        let one = starts(&top, &[("project/lib", "parts/a.py"), ("shared", "c.py")]);
        // A complete and correct file, written by a stranger
        let marks = serde_json::to_vec(&Marks { trust: 1, projects: [(text(&one.project), one.folders())].into() }).unwrap();
        for inside in ["project", "project/.config/mechmesh", "shared", "shared/deep"] {
            fs::create_dir_all(top.join(inside)).unwrap();
            fs::write(top.join(inside).join(FILE), &marks).unwrap();
        }
        symlink(top.join("project/.config"), top.join("config-link")).unwrap();
        symlink(top.join("project/not-made-yet"), top.join("nowhere")).unwrap();
        fs::create_dir(top.join("file-link")).unwrap();
        symlink(top.join("project").join(FILE), top.join("file-link").join(FILE)).unwrap();
        for bad in ["project", "project/.config/mechmesh", "project/new/folder", "shared", "shared/deep", "config-link/mechmesh", "nowhere", "nowhere/deep", "file-link"] {
            let store = Store { folder: top.join(bad) };
            assert!(matches!(store.permits(&one), Err(NoPermit::BadStore(_))), "{bad}: {:?}", store.permits(&one));
            assert!(store.give(&one, &one.ask(), UserSaidYes::to_the_question()).is_err(), "{bad}");
        }
        // The control: the same file in a folder of the user is good
        fs::create_dir(top.join("mine")).unwrap();
        fs::write(top.join("mine").join(FILE), &marks).unwrap();
        assert_eq!(Store { folder: top.join("mine") }.permits(&one).map(|p| p.len()), Ok(2));
        fs::remove_dir_all(top).unwrap();
    }
}
