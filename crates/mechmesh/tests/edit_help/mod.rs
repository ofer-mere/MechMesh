//! Shared by the tests of `edit` and `new`: a work folder with copies of the examples, and the real program.
#![allow(dead_code)]

use serde_json::Value as Json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

pub fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

pub fn walk_file(name: &str) -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/walk").join(name)).unwrap()
}

pub fn copy(from: &Path, to: &Path) {
    if from.is_dir() {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            copy(&entry.path(), &to.join(entry.file_name()));
        }
    } else {
        fs::copy(from, to).unwrap();
    }
}

/// An empty work folder of this name.
pub fn work(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("edit").join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

/// The program in this folder, with the core library of the repository.
pub fn program(folder: &Path, arguments: &[&str]) -> Command {
    let mut program = Command::new(env!("CARGO_BIN_EXE_mechmesh"));
    program.current_dir(folder).env("MECHMESH_CORE", repository().join("library")).env_remove("MECHMESH_SOURCES").args(arguments);
    program
}

pub fn run(folder: &Path, arguments: &[&str]) -> Output {
    program(folder, arguments).output().unwrap()
}

pub fn said(output: &Output) -> String {
    format!("{:?} {}{}", output.status.code(), String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

/// `mechmesh edit . <words>` must work.
pub fn edit(folder: &Path, words: &str) {
    let mut arguments = vec!["edit", "."];
    arguments.extend(words.split(' '));
    let output = run(folder, &arguments);
    assert_eq!(output.status.code(), Some(0), "{words}: {}", said(&output));
}

/// Send a request on the standard input. Returns the exit code and the answer.
pub fn request(folder: &Path, target: &str, request: &str) -> (Option<i32>, Json) {
    let mut child = program(folder, &["edit", target, "--request", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), request.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    (output.status.code(), serde_json::from_slice(&output.stdout).unwrap_or_else(|_| Json::String(said(&output))))
}

/// One project of the repository, copied into a work folder with its library beside it.
pub struct Project {
    pub name: String,
    pub file: PathBuf,
    pub first: Files,
}

/// The two files that an edit can change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Files {
    pub project: String,
    pub layout: Option<String>,
}

pub fn layout_of(file: &Path) -> PathBuf {
    file.with_file_name(file.file_name().unwrap().to_str().unwrap().replace(".yaml", ".layout.yaml"))
}

impl Files {
    pub fn read(file: &Path) -> Files {
        Files { project: fs::read_to_string(file).unwrap(), layout: fs::read_to_string(layout_of(file)).ok() }
    }

    pub fn write(&self, file: &Path) {
        fs::write(file, &self.project).unwrap();
        match &self.layout {
            Some(text) => fs::write(layout_of(file), text).unwrap(),
            None => drop(fs::remove_file(layout_of(file))),
        }
    }

    pub fn map(&self, change: impl Fn(&str) -> String) -> Files {
        Files { project: change(&self.project), layout: self.layout.as_deref().map(change) }
    }
}

pub fn checker(folder: &Path) -> mm_check::Checker {
    mm_check::Checker::new(mm_check::Places { root: mm_check::resolve(folder), core: repository().join("library").canonicalize().unwrap(), sources: None })
}

/// Every project under `examples/` and the sample of the app that can be read, in a work folder of this name.
pub fn projects(name: &str) -> Vec<Project> {
    let folder = work(name);
    copy(&repository().join("examples"), &folder.join("examples"));
    copy(&repository().join("library"), &folder.join("library"));
    copy(&repository().join("app/samples/remote-rover"), &folder.join("app/samples/remote-rover"));
    let mut files = Vec::new();
    let mut todo = vec![folder.join("examples"), folder.join("app")];
    while let Some(at) = todo.pop() {
        for entry in fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            let is_yaml = path.extension().is_some_and(|end| end == "yaml");
            match path.is_dir() {
                true => todo.push(path),
                false if is_yaml && fs::read_to_string(&path).is_ok_and(|text| text.contains("kind: project")) => files.push(path),
                false => {}
            }
        }
    }
    files.sort();
    let mut checker = checker(&folder);
    files.retain(|file| checker.view(file).is_ok_and(|view| as_json(&view)["view"]["readable"] == true));
    let name = |file: &Path| file.strip_prefix(&folder).unwrap().display().to_string();
    assert!(files.len() > 5, "the examples were not found");
    files.into_iter().map(|file| Project { name: name(&file), first: Files::read(&file), file }).collect()
}

pub fn as_json(view: &mm_check::View) -> Json {
    let mut out = Vec::new();
    view.write(&mut out).unwrap();
    serde_json::from_slice(&out).unwrap()
}

/// An edit in this process, with the libraries kept. `Ok` holds the inside of `ok`, `Err` the inside of `error`.
pub fn ask(checker: &mut mm_check::Checker, file: &Path, request: &Json) -> Result<Json, Json> {
    let (answer, is_ok) = checker.edit(file, &request.to_string(), false, &mut || {}).unwrap_or_else(|why| panic!("{request}: {why}"));
    let mut answer: Json = serde_json::from_str(&answer).unwrap();
    if is_ok { Ok(answer["ok"].take()) } else { Err(answer["error"].take()) }
}

pub fn ops(ops: Json) -> Json {
    serde_json::json!({ "form": "edit-1", "ops": ops })
}

pub fn undo(answer: &Json) -> Json {
    serde_json::json!({ "form": "edit-1", "take_back": answer["patch"] })
}

/// Lines with their numbers from 1.
pub type Numbered = Vec<(usize, String)>;

/// The lines that are only in the old text and those that are only in the new one, each with its number from 1.
/// Its own comparison, not the splices of the program.
pub fn compare(old: &str, new: &str) -> (Numbered, Numbered) {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.split_inclusive('\n').collect(), new.split_inclusive('\n').collect());
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (x, y) = (&a[start..a.len() - end], &b[start..b.len() - end]);
    // The longest list of lines that both have, in this order.
    let mut longest = vec![vec![0u32; y.len() + 1]; x.len() + 1];
    for i in (0..x.len()).rev() {
        for j in (0..y.len()).rev() {
            longest[i][j] = if x[i] == y[j] { longest[i + 1][j + 1] + 1 } else { longest[i + 1][j].max(longest[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut gone, mut came) = (0, 0, Vec::new(), Vec::new());
    while i < x.len() || j < y.len() {
        if i < x.len() && j < y.len() && x[i] == y[j] {
            (i, j) = (i + 1, j + 1);
        } else if j == y.len() || i < x.len() && longest[i + 1][j] >= longest[i][j + 1] {
            gone.push((start + i + 1, x[i].to_string()));
            i += 1;
        } else {
            came.push((start + j + 1, y[j].to_string()));
            j += 1;
        }
    }
    (gone, came)
}
