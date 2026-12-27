//! `mechmesh new`: a folder with the first file of a project.

use crate::edit::show;
use mm_check::edit::new_project;
use std::path::Path;
use std::process::ExitCode;

pub fn run(folder: &Path, name: Option<&str>, is_json: bool) -> ExitCode {
    show(new_project(folder, name), is_json, false, |ok| format!("Made the project {} in {}", ok["name"].as_str().unwrap_or(""), folder.display()))
}
