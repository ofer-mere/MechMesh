//! The checker: its vocabulary, how it reads a file, and where a check starts.
//!
//! The rules follow the reference checker (`tools/validate.py` of the format work),
//! function by function, so that both can be compared finding by finding.
//! `docs/checker/differences-from-the-reference.md` lists every place where this
//! checker differs on purpose.

use crate::folders::{MAX_YAML, NotRead, read_file};
use crate::library::Loading;
use crate::place::At;
use crate::protocols::Protocols;
use crate::report::Report;
use crate::work::{WORK_LIMIT, Work};
use crate::written_units::WrittenUnits;
use mm_format::{Lines, Schemas, Step, load};
use mm_types::{Units, Value};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

/// The kinds of file, and the schema file that describes each.
pub const SCHEMA_FOR: [(&str, &str); 8] = [
    ("project", "project"),
    ("component", "definition"),
    ("link", "definition"),
    ("assembly", "definition"),
    ("layout", "helper-files"),
    ("lock", "helper-files"),
    ("local", "helper-files"),
    ("library", "helper-files"),
];

const PORT_TYPES: &str = include_str!("../../../format/vocabulary/port-types.yaml");
const PROTOCOLS: &str = include_str!("../../../format/vocabulary/protocols.yaml");
const UNITS: &str = include_str!("../../../format/vocabulary/units.yaml");

/// Where the checker finds things on this PC.
#[derive(Clone, Debug)]
pub struct Places {
    /// Paths in findings are shown from this folder on. Usually the folder in which the command runs.
    pub root: PathBuf,
    /// The folder of the core library (`libraries: { lib: core }`).
    pub core: PathBuf,
    /// A folder with stored copies of makers' documents, for the comparison of quotes. May not exist.
    pub sources: Option<PathBuf>,
}

/// One checker. It reads files, and it never starts code.
pub struct Checker {
    pub schemas: Schemas,
    /// `format/vocabulary/port-types.yaml`: port types, world items, conditions.
    pub vocab: Value,
    /// The protocol names of the vocabulary. Each library has a list of its own, see [`Protocols`].
    pub protocols: Protocols,
    /// The `quantities` map of `units.yaml`, as data.
    pub quantities: Value,
    pub units: Units,
    /// The spellings of units that count in quotes.
    pub(crate) written: WrittenUnits,
    pub places: Places,
    /// Texts that count in the place of what is on the disk, by the path of the file. Nothing: as if there were no such file.
    instead: HashMap<PathBuf, Option<Vec<u8>>>,
    /// The libraries that were read, by their folder.
    pub(crate) libraries: HashMap<PathBuf, Loading>,
    /// About how many bytes their definitions take.
    pub(crate) memory: usize,
    /// The steps of the check that runs now.
    pub(crate) work: Work,
}

/// An absolute path without `.` and `..`. Links are followed if the path exists.
pub fn resolve(path: &Path) -> PathBuf {
    if let Ok(real) = path.canonicalize() {
        return usual(real);
    }
    let absolute = if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(path) };
    let mut out = PathBuf::new();
    for part in absolute.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// Windows writes a real path as `\\?\D:\robots`. This gives the way in which people write it, `D:\robots`.
fn usual(path: PathBuf) -> PathBuf {
    let drive = if cfg!(windows) { path.to_str().and_then(|text| text.strip_prefix(r"\\?\")).filter(|rest| rest.as_bytes().get(1) == Some(&b':')) } else { None };
    drive.map(PathBuf::from).unwrap_or(path)
}

impl Checker {
    pub fn new(places: Places) -> Checker {
        let read = |text: &str, what: &str| load(text).unwrap_or_else(|e| panic!("the built-in vocabulary file {what} cannot be read: {e}")).0;
        let vocab = read(PORT_TYPES, "port-types.yaml");
        let words = read(PROTOCOLS, "protocols.yaml");
        let all_units = read(UNITS, "units.yaml");
        let written = WrittenUnits::from_value(&all_units).unwrap_or_else(|e| panic!("the built-in vocabulary file units.yaml is wrong: {e}"));
        let quantities = all_units.get("quantities").cloned().unwrap_or_else(Value::new_map);
        let units = Units::from_value(&quantities).unwrap_or_else(|e| panic!("the built-in vocabulary file units.yaml is wrong: {e}"));
        let places = Places { root: resolve(&places.root), core: resolve(&places.core), sources: places.sources };
        Checker {
            schemas: Schemas::built_in(),
            vocab,
            protocols: Protocols::from_vocabulary(&words),
            quantities,
            units,
            written,
            places,
            instead: HashMap::new(),
            libraries: HashMap::new(),
            memory: 0,
            work: Work::new(WORK_LIMIT, WORK_LIMIT),
        }
    }

    /// The same checker with another limit for the work of a project, for tests. Nothing else should use it:
    /// the limit is a part of the rules, and with another one a project would get other findings.
    pub fn with_work_limit(self, steps: u64) -> Checker {
        self.with_work_limits(steps, WORK_LIMIT)
    }

    /// The same for the work of a project and that of all its libraries.
    pub fn with_work_limits(self, project: u64, libraries: u64) -> Checker {
        Checker { work: Work::new(project, libraries), ..self }
    }

    /// How many steps the last check of a project or of one definition needed, for tests.
    pub fn steps(&self) -> u64 {
        self.work.used()
    }

    /// A path for a finding: from the root folder on, with `/`. A path outside the root is shown in full.
    /// The root folder itself is `.`, so that no finding has an empty place.
    pub fn show(&self, path: &Path) -> String {
        match path.strip_prefix(&self.places.root) {
            Ok(inside) if inside.as_os_str().is_empty() => ".".to_string(),
            Ok(inside) => inside.to_string_lossy().replace('\\', "/"),
            // Not on Linux, where a file name can hold a `\`.
            Err(_) if cfg!(windows) => path.to_string_lossy().replace('\\', "/"),
            Err(_) => path.to_string_lossy().into_owned(),
        }
    }

    /// From now on, this text counts as the content of the file, whatever is on the disk. Nothing: there is no such file.
    /// So a project can be checked as it would be after a change, before anything is written.
    pub fn read_instead(&mut self, path: &Path, text: Option<Vec<u8>>) {
        self.instead.insert(path.to_path_buf(), text);
    }

    /// From now on, the file on the disk counts again.
    pub fn read_from_disk(&mut self, path: &Path) {
        self.instead.remove(path);
    }

    pub(crate) fn is_instead(&self, path: &Path) -> bool {
        self.instead.contains_key(path)
    }

    /// The bytes of a file of the project or of a definition. Every such file is read here and nowhere else.
    pub(crate) fn bytes(&self, path: &Path) -> Result<Vec<u8>, NotRead> {
        match self.instead.get(path) {
            Some(Some(text)) if text.len() as u64 > MAX_YAML => {
                Err(NotRead::TooLarge(format!("the file would be larger than {} MiB, and that is the limit for a file of this kind", MAX_YAML / 1024 / 1024)))
            }
            Some(Some(text)) => Ok(text.clone()),
            Some(None) => Err(NotRead::Unreadable("there is no such file".to_string())),
            None => read_file(path, MAX_YAML),
        }
    }

    /// Is there anything with this name? The answer says whether it is a symbolic link.
    pub(crate) fn look(&self, path: &Path) -> Option<bool> {
        match self.instead.get(path) {
            Some(text) => text.as_ref().map(|_| false),
            // Not `exists`, because a link that leads nowhere is no missing file.
            None => path.symlink_metadata().ok().map(|facts| facts.is_symlink()),
        }
    }

    /// A folder for a message, so that nobody takes it for a name: `./robots/lib`, or the full path.
    pub(crate) fn show_folder(&self, folder: &Path) -> String {
        let shown = self.show(folder);
        match shown.as_str() {
            "." => shown,
            _ if Path::new(&shown).is_absolute() => shown,
            _ => format!("./{shown}"),
        }
    }

    /// Strict reading and the shape check. Returns the data and its lines, or nothing after reporting why.
    pub fn read(&self, path: &Path, report: &mut Report) -> Option<(Value, Lines)> {
        let at = At::file(&self.show(path));
        let (rule, why) = match self.bytes(path).map(String::from_utf8) {
            Ok(Ok(text)) => return self.read_text(at, &text, report),
            Ok(Err(_)) => ("yaml", "the file cannot be read as UTF-8 text: stream did not contain valid UTF-8".to_string()),
            Err(NotRead::Unreadable(why)) => ("yaml", format!("the file cannot be read as UTF-8 text: {why}")),
            Err(NotRead::TooLarge(why)) => ("too-large", why),
        };
        report.error(rule, at.line(0), why);
        None
    }

    fn read_text(&self, at: At, text: &str, report: &mut Report) -> Option<(Value, Lines)> {
        let (data, lines) = match load(text) {
            Ok(read) => read,
            Err(e) => {
                report.error("yaml", at.line(e.line), e.message);
                return None;
            }
        };
        let kind = data.str("kind").unwrap_or("");
        if !SCHEMA_FOR.iter().any(|(k, _)| *k == kind) {
            let kinds: Vec<&str> = SCHEMA_FOR.iter().map(|(k, _)| *k).collect();
            report.error("schema", at.line(1), format!("'kind' must be one of {}", kinds.join(", ")));
            return None;
        }
        // Addresses and registers are usually written in hexadecimal, so the reader allows it. Nobody expects it of the seed.
        let seed = [Step::from("world"), Step::from("seed")];
        if let Some(written) = lines.written(&seed, text).filter(|written| kind == "project" && written.starts_with("0x")) {
            let number = data.get("world").and_then(|world| world.get("seed")).map(Value::show).unwrap_or_default();
            let message = format!("'{written}' is read as the number {number}. Write the seed as a plain whole number: {number}, or another one");
            report.error("yaml", at.clone().line(lines.nearest(&seed)), message);
        }
        self.check_schema(&data, kind, report, &at, Some(&lines)).then_some((data, lines))
    }

    /// The shape check. `lines` is nothing for a definition that was put together from two files.
    pub fn check_schema(&self, data: &Value, kind: &str, report: &mut Report, at: &At, lines: Option<&Lines>) -> bool {
        let schema = SCHEMA_FOR.iter().find(|(k, _)| *k == kind).map(|(_, s)| *s).expect("a kind without a schema");
        let found = self.schemas.findings(schema, data);
        for (path, message) in &found {
            let here = lines.map_or_else(|| format!("{at}:merged").into(), |l| at.clone().line(l.nearest(path)));
            let place = if path.is_empty() { "file".to_string() } else { path.iter().map(Step::to_string).collect::<Vec<_>>().join(".") };
            report.error("schema", here, format!("{place}: {message}"));
        }
        found.is_empty()
    }
}
