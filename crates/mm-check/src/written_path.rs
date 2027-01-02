//! The file of a written path: is it there, inside the project, and small enough?
//!
//! What its lines mean is read by `mm-world`. Nothing of the file is read before the name was looked at.

use crate::checker::Checker;
use crate::folders::{NoPath, NotRead, contained, read_file};
use crate::model::{Model, Part};
use crate::place::Thing;
use crate::report::Report;
use mm_world::LONGEST_LINE;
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
    // A line without an end can be as long as the file, so this comes before anything reads the lines.
    if let Some((n, line)) = bytes.split(|b| *b == b'\n').enumerate().find(|(_, line)| line.len() > LONGEST_LINE) {
        return Err(format!("{name}, line {}: the line has {} bytes, and {LONGEST_LINE} is the limit", n + 1, line.len()));
    }
    let bad = std::str::from_utf8(&bytes).err().map(|e| line_of(e.valid_up_to()));
    match (bad, String::from_utf8(bytes)) {
        (None, Ok(text)) => Ok(text),
        (line, _) => Err(format!("{name}, line {}: this is no text in UTF-8", line.unwrap_or(1))),
    }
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
            // A line that is not empty is one point.
            let count = || text_of_path(folder, name).map(|text| text.lines().filter(|line| !line.trim().is_empty()).count());
            let (points, parts) = files.entry(name).or_insert_with(|| (count(), 0));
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
        let text = text_of_path(folder, name)?;
        mm_world::read_path(&text).map_err(|bad| match bad.line {
            Some(line) => format!("{name}, line {line}: {}", bad.why),
            None => format!("{name}: {}", bad.why),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::folder;
    use std::fs;

    #[test]
    fn only_a_small_text_inside_the_project_is_read() {
        let top = folder("path-files");
        fs::create_dir_all(top.join("project")).unwrap();
        let project = top.join("project");
        fs::write(top.join("secret"), "0,0,0,0,0,0,0\n").unwrap();
        fs::write(project.join("good.csv"), "0,0,0,0,0,0,0\r\n\r\n1,0,0,0,0,0,0").unwrap();
        fs::write(project.join("no-ends.csv"), vec![b'1'; 5000]).unwrap();
        fs::write(project.join("long.csv"), format!("0,0,0,0,0,0,0\n{}\n", "1".repeat(1025))).unwrap();
        fs::write(project.join("just.csv"), "1".repeat(1024)).unwrap();
        fs::write(project.join("bytes.csv"), b"0,0\n1,\xff\n").unwrap();
        fs::write(project.join("large.csv"), "0,0,0,0,0,0,0\n".repeat(1_300_000)).unwrap();
        assert_eq!(text_of_path(&project, "./good.csv").unwrap(), "0,0,0,0,0,0,0\r\n\r\n1,0,0,0,0,0,0");
        assert!(text_of_path(&project, "just.csv").is_ok());
        for (name, why) in [
            ("none.csv", "there is no file 'none.csv' in the folder of the project"),
            ("../secret", "'../secret' is outside the folder of the project, so it was not read"),
            ("/etc/passwd", "'/etc/passwd' is outside the folder of the project, so it was not read"),
            (".", "'.' cannot be used: it is not a normal file"),
            ("no-ends.csv", "no-ends.csv, line 1: the line has 5000 bytes, and 1024 is the limit"),
            ("long.csv", "long.csv, line 2: the line has 1025 bytes, and 1024 is the limit"),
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
