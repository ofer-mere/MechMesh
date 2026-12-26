//! Where a check starts: any one file or folder.

use crate::checker::{Checker, resolve};
use crate::library::{PARTS, check_files, check_id};
use crate::place::At;
use crate::report::Report;
use crate::work::Budget;
use mm_types::Value;
use std::path::{Path, PathBuf};

impl Checker {
    /// Check any one file. A folder means the `project.yaml` or `library.yaml` in it.
    ///
    /// A definition is checked together with the library it belongs to (the folder above it,
    /// or the core library), so that `based_on` works.
    pub fn check_file(&mut self, path: &Path, report: &mut Report) {
        let mut path = path.to_path_buf();
        if path.is_dir() {
            match ["project.yaml", "library.yaml"].iter().find(|name| path.join(name).is_file()) {
                Some(name) => path = path.join(name),
                None => {
                    report.error("no-file", self.show(&path), "this folder has no project.yaml and no library.yaml");
                    return;
                }
            }
        }
        if !path.is_file() {
            report.error("no-file", At::file(&self.show(&path)), "there is no such file");
            return;
        }
        let Some((data, _lines)) = self.read(&path, report) else {
            return;
        };
        // A part may be called `library` or `project` too.
        if !is_in_part_folder(&path) && !self.has_kind_of_its_name(&path, &data, report) {
            return;
        }
        match data.text("kind") {
            "library" => self.check_library_file(&path, report),
            "component" | "link" | "assembly" => self.check_definition_file(&path, data, report),
            "project" => {
                self.check_project(&path, &data, false, report);
            }
            // A helper file has nothing more to check on its own. It is compared with its project when that is checked.
            _ => {}
        }
    }

    /// Does a file called `library.yaml` or `project.yaml` hold what its name says? Without this, the check
    /// of a folder could end without a finding although nothing was checked.
    pub(crate) fn has_kind_of_its_name(&self, path: &Path, data: &Value, report: &mut Report) -> bool {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let Some(kind) = ["library", "project"].into_iter().find(|kind| name == format!("{kind}.yaml")) else { return true };
        if data.text("kind") != kind {
            report.error("schema", At::file(&self.show(path)).line(1), format!("'kind' must be {kind} in a file with this name"));
        }
        data.text("kind") == kind
    }

    /// The whole library, with every remark. A project only hears about its errors and warnings.
    fn check_library_file(&mut self, path: &Path, report: &mut Report) {
        let folder = resolve(&folder_of(path));
        self.work.restart(Budget::Libraries);
        self.library(&folder, report);
        for item in self.library_report(&folder).into_iter().flat_map(Report::items) {
            report.push(item.clone());
        }
    }

    /// One definition, with the library that it belongs to.
    fn check_definition_file(&mut self, path: &Path, mut data: Value, report: &mut Report) {
        let beside = folder_of(path);
        let above = folder_of(&beside);
        let folder = if above.join("library.yaml").exists() { resolve(&above) } else { self.places.core.clone() };
        // The findings about other definitions of the library do not belong here. A mistake in library.yaml does.
        self.work.restart(Budget::Libraries);
        let library = self.library(&folder, &mut Report::new());
        self.work.restart(Budget::Project);
        for item in self.library_report(&folder).into_iter().flat_map(Report::errors).filter(|i| i.at.to_string().contains("library.yaml")) {
            report.push(item.clone());
        }
        check_id(&data, path, &At::file(&self.show(path)), report);
        let base = self.base_types(&data, &library);
        self.check_evidence(&mut data, &base, report, if is_in_part_folder(path) { &above } else { &beside }, &library.protocols);
        check_files(&data, &folder, report);
        if data.has("based_on") {
            let before = report.items().len();
            match self.extend(&data, &library, report) {
                Some(whole) => data = whole,
                None => {
                    // The findings about the other file are not shown here, so the reason would be missing.
                    if report.items().len() == before {
                        let message = format!("{} could not be read, so this definition was not checked. Check the library to see why", data.text("based_on"));
                        report.error("based-on", data.text("id"), message);
                    }
                    return;
                }
            }
        }
        self.check_definition(&data, report, &library);
        self.marks(&data, report, &library.protocols);
        if data.text("kind") == "assembly" {
            self.check_assembly_inside(At::file(&self.show(path)), &data, &library, report);
        }
        if let Some(message) = self.work.too_much("this definition") {
            report.error("too-large", data.text("id"), message);
        }
    }
}

/// Is this file in a folder of a library that holds definitions?
pub(crate) fn is_in_part_folder(path: &Path) -> bool {
    folder_of(path).file_name().is_some_and(|name| PARTS.iter().any(|part| name == *part))
}

/// The folder that a file or folder is in.
fn folder_of(path: &Path) -> PathBuf {
    path.parent().unwrap_or(path).to_path_buf()
}
