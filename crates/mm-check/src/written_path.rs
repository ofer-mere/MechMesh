//! The file of a written path: is it there, inside the project, small enough, and a path?
//!
//! What its lines mean is read by `mm-world`. Nothing of the file is read before the name was looked at.
//! The check and a run go through [`points_of`], so they say the same words about the same fault.

use crate::checker::Checker;
use crate::folders::{NoPath, NotRead, contained, read_file};
use crate::model::{Model, Part};
use crate::place::Thing;
use crate::report::Report;
use std::collections::BTreeMap;
use std::path::Path;

/// The behaviour that moves a body along such a file, and the name of the file in `run.files`.
const BEHAVIOUR: &str = "path-from-file";
const FILE: &str = "path";

/// The largest file with a path. A limit of ours.
const MAX_PATH_FILE: u64 = 16 * 1024 * 1024;

/// The most points of all written paths of a project, each file as often as parts follow it. A limit of ours: all of them
/// stand in one line of the recording.
const MOST_POINTS: usize = 200_000;

/// The text of a path file that a project names. The error is a sentence for the user.
fn text_of_path(folder: &Path, name: &str) -> Result<String, String> {
    // A name without a folder in front is the folder in which the checker runs.
    let folder = if folder.as_os_str().is_empty() { Path::new(".") } else { folder };
    let path = contained(folder, name).map_err(|why| match why {
        NoPath::Missing => format!("there is no file '{name}' in the folder of the project"),
        NoPath::Outside => format!("'{name}' is outside the folder of the project, so it was not read"),
        NoPath::Unreadable(why) => format!("'{name}' cannot be read: {why}"),
    })?;
    let bytes = read_file(&path, MAX_PATH_FILE).map_err(|why| match why {
        NotRead::TooLarge(why) | NotRead::Unreadable(why) => format!("'{name}' cannot be used: {why}"),
    })?;
    let line_of = |at: usize| 1 + bytes[..at].iter().filter(|b| **b == b'\n').count();
    let bad = std::str::from_utf8(&bytes).err().map(|e| line_of(e.valid_up_to()));
    match (bad, String::from_utf8(bytes)) {
        (None, Ok(text)) => Ok(text),
        (line, _) => Err(format!("{name}, line {}: this is no text in UTF-8", line.unwrap_or(1))),
    }
}

/// The points of a path file. The error is a sentence for the user, with the name of the file and the number of the line.
fn points_of(folder: &Path, name: &str) -> Result<Vec<mm_contract::PathPoint>, String> {
    #[cfg(test)]
    tests::READS.set(tests::READS.get() + 1);
    let text = text_of_path(folder, name)?;
    mm_world::read_path(&text).map_err(|bad| match bad.line {
        Some(line) => format!("{name}, line {line}: {}", bad.why),
        None => format!("{name}: {}", bad.why),
    })
}

impl Model<'_> {
    /// The name of the path file of this part, if its chosen way follows one.
    pub(crate) fn path_file<'p>(&self, part: &'p Part) -> Option<&'p str> {
        part.run.map("files").get(FILE).and_then(mm_types::Value::as_str).filter(|_| part.way_facts().str("behaviour") == Some(BEHAVIOUR))
    }

    /// All path files of the project, without a variant. `folder` is that of the project.
    pub(crate) fn check_path_files(&self, folder: &Path, report: &mut Report) {
        // Many copies can follow one file, and it is read once.
        let mut files: BTreeMap<&str, (Result<usize, String>, usize)> = BTreeMap::new();
        for (path, part) in &self.parts {
            let Some(name) = self.path_file(part) else { continue };
            let (points, parts) = files.entry(name).or_insert_with(|| (points_of(folder, name).map(|points| points.len()), 0));
            *parts += 1;
            if let Err(why) = points {
                self.error(report, "path-file", Thing::Part(path), why.clone());
            }
        }
        let known = || files.iter().filter_map(|(name, (points, parts))| Some((*points.as_ref().ok()?, *parts, *name)));
        let all: usize = known().map(|(points, parts, _)| points.saturating_mul(parts)).fold(0, usize::saturating_add);
        if let Some((points, _, name)) = known().max_by_key(|(points, ..)| *points).filter(|_| all > MOST_POINTS) {
            let message = format!(
                "the written paths have {all} points, a file counted once for each part that follows it, and {MOST_POINTS} is the limit. The largest file is {name} with {points} points"
            );
            report.error("path-file", &self.at, message);
        }
    }
}

impl Checker {
    /// The points of a path file that a part of a checked project names in `run.files`. `folder` is that of the project.
    pub fn path_points(&self, folder: &Path, name: &str) -> Result<Vec<mm_contract::PathPoint>, String> {
        points_of(folder, name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::folder;
    use crate::{Places, resolve};
    use std::cell::Cell;
    use std::fs;

    thread_local! {
        /// How often [`points_of`] was called on this thread.
        pub(super) static READS: Cell<usize> = const { Cell::new(0) };
    }

    /// The findings of a project in which so many parts follow one path file with this content, and how often the file was read.
    fn checked(name: &str, parts: usize, path: &[u8]) -> (Vec<String>, usize) {
        let walk = format!("  walk: {{ type: lib/own-path, count: {parts}, settings: {{ route: ./path.csv }} }}\n");
        checked_project(name, &walk, |top| fs::write(top.join("path.csv"), path).unwrap())
    }

    /// The same for one part for each name of a file, in this order. `files` writes them.
    fn checked_names(name: &str, routes: &[&str], files: impl FnOnce(&Path)) -> (Vec<String>, usize) {
        let walk = |(n, route): (usize, &&str)| format!("  walk{n}: {{ type: lib/own-path, settings: {{ route: \"{route}\" }} }}\n");
        checked_project(name, &routes.iter().enumerate().map(walk).collect::<String>(), files)
    }

    fn checked_project(name: &str, components: &str, files: impl FnOnce(&Path)) -> (Vec<String>, usize) {
        let top = resolve(&folder(name));
        let core = resolve(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/m3/core"));
        let project = format!(
            "format: 1\nkind: project\nname: p\nlibraries: {{ lib: core }}\nworld: {{ start: \"2026-06-01T10:00:00Z\", seed: 1 }}\ncomponents:\n{components}"
        );
        fs::write(top.join("project.yaml"), project).unwrap();
        files(&top);
        let mut checker = Checker::new(Places { root: top.clone(), core, sources: None });
        let mut report = Report::new();
        READS.set(0);
        checker.check_file(&top.join("project.yaml"), &mut report);
        let reads = READS.get();
        fs::remove_dir_all(top).unwrap();
        (report.items().iter().map(ToString::to_string).filter(|line| line.contains("[path-file]")).collect(), reads)
    }

    #[test]
    fn many_names_of_one_file_are_read_once() {
        let names = ["./path.csv", "././path.csv", "./s/../path.csv", "path.csv", "./hard.csv"];
        let files = |top: &Path| {
            fs::create_dir_all(top.join("s")).unwrap();
            fs::write(top.join("path.csv"), "0,0,0,0,0,0,0\nno point\n").unwrap();
            fs::hard_link(top.join("path.csv"), top.join("hard.csv")).unwrap();
        };
        let (found, reads) = checked_names("path-names", &names, files);
        // A system that cannot tell a hard link reads the file a second time.
        assert_eq!(reads, if cfg!(unix) { 1 } else { 2 });
        // Each part still hears of the name that it wrote itself.
        assert_eq!(found.len(), names.len(), "{found:?}");
        for (name, line) in names.iter().zip(&found) {
            assert!(line.contains(&format!(" {name}, line 2: ")), "{name}: {line}");
        }
    }

    #[test]
    fn reading_stops_when_the_limit_is_passed() {
        let points: String = (0..100_000).map(|k| format!("{k},0,0,0,0,0,0\n")).collect();
        let files = |top: &Path| {
            for name in ["a.csv", "b.csv", "c.csv", "d.csv"] {
                fs::write(top.join(name), &points).unwrap();
            }
        };
        // Three files are over the limit, so the fourth is not read. A part that follows a file already read still counts.
        let (found, reads) = checked_names("path-stop", &["a.csv", "b.csv", "c.csv", "d.csv", "a.csv"], files);
        assert_eq!(reads, 3);
        assert!(found.len() == 1 && found[0].contains("the written paths have at least 400000 points"), "{found:?}");
    }

    #[test]
    fn many_parts_read_one_file_once() {
        assert_eq!(checked("path-once-good", 300, b"0,0,0,0,0,0,0\n"), (vec![], 1));
        // One finding for each part that names a file with a fault
        let (found, reads) = checked("path-once-bad", 300, b"0,0,0,0,0,0,0\n0,0,0,0,0,0,0\n");
        assert_eq!((found.len(), reads), (300, 1), "{:?}", found.first());
        assert!(found.iter().all(|line| line.contains("path.csv, line 2: the time 0.000000000 s does not come after")), "{found:?}");
    }

    #[test]
    fn a_file_without_a_point() {
        let (found, _) = checked("path-empty", 1, b"");
        assert!(found.len() == 1 && found[0].ends_with("path.csv: a path needs at least one point"), "{found:?}");
    }

    /// A file of half the largest size. The reader stops at the first point that is too much and says nothing of the bad line at the end.
    #[test]
    fn a_large_file_is_not_read_to_its_end() {
        let mut text: String = (0..500_000).map(|k| format!("{k},0,0,0,0,0,0\n")).collect();
        text.truncate(8 * 1024 * 1024);
        text += "\nno point";
        let (found, _) = checked("path-8mib", 1, text.as_bytes());
        assert!(found.len() == 1 && found[0].ends_with("path.csv, line 100001: a path has at most 100000 points"), "{found:?}");
    }

    /// A line of Windows with as many bytes as a line may have. Its end is not one of them.
    #[test]
    fn the_longest_line_of_windows() {
        let line = format!("{:<1024}\r\n", "0,0,0,0,0,0,0");
        assert_eq!(checked("path-crlf", 1, line.as_bytes()).0, [""; 0]);
    }

    #[test]
    fn only_a_small_text_inside_the_project_is_read() {
        let top = folder("path-files");
        fs::create_dir_all(top.join("project")).unwrap();
        let project = top.join("project");
        fs::write(top.join("secret"), "0,0,0,0,0,0,0\n").unwrap();
        fs::write(project.join("good.csv"), "0,0,0,0,0,0,0\r\n\r\n1,0,0,0,0,0,0").unwrap();
        fs::write(project.join("bytes.csv"), b"0,0\n1,\xff\n").unwrap();
        fs::write(project.join("large.csv"), "0,0,0,0,0,0,0\n".repeat(1_300_000)).unwrap();
        assert_eq!(text_of_path(&project, "./good.csv").unwrap(), "0,0,0,0,0,0,0\r\n\r\n1,0,0,0,0,0,0");
        for (name, why) in [
            ("none.csv", "there is no file 'none.csv' in the folder of the project"),
            ("../secret", "'../secret' is outside the folder of the project, so it was not read"),
            ("/etc/passwd", "'/etc/passwd' is outside the folder of the project, so it was not read"),
            (".", "'.' cannot be used: it is not a normal file"),
            ("bytes.csv", "bytes.csv, line 2: this is no text in UTF-8"),
            ("large.csv", "'large.csv' cannot be used: the file is larger than 16 MiB, and that is the limit for a file of this kind"),
        ] {
            assert_eq!(text_of_path(&project, name).unwrap_err(), why);
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(top.join("secret"), project.join("link.csv")).unwrap();
            assert_eq!(text_of_path(&project, "link.csv").unwrap_err(), "'link.csv' is outside the folder of the project, so it was not read");
        }
        fs::remove_dir_all(top).unwrap();
    }
}
