//! What the tests of whole runs share: they start the real program, as a user does.
#![allow(dead_code, reason = "each test file uses its own part of this")]

use serde_json::{Value as Json, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// The four projects of the whole-run tests. Those with a part in Python run on Linux only.
pub fn projects() -> Vec<PathBuf> {
    let mut all = vec!["examples/first-run", "crates/mm-session/tests/projects/two-way-loss"];
    if cfg!(target_os = "linux") {
        all.extend(["examples/first-run-python", "crates/mm-session/tests/projects/tie"]);
    }
    all.into_iter().map(|p| repository().join(p)).collect()
}

/// A folder for one test, with trust marks of its own. It is removed at the end.
pub struct Place(pub PathBuf);

impl Place {
    pub fn new(name: &str) -> Place {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("run-{}-{name}", std::process::id()));
        fs::create_dir_all(folder.join("tmp")).unwrap();
        Place(folder.canonicalize().unwrap())
    }

    pub fn write(&self, file: &str, text: &str) -> PathBuf {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    /// The program with this command, its marks and its temporary files in this folder.
    pub fn command(&self, what: &str) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_mechmesh"));
        command.arg(what).env("MECHMESH_CONFIG", self.0.join("config")).env("TMPDIR", self.0.join("tmp")).env_remove("MECHMESH_PYTHON").env_remove("MECHMESH_CORE");
        command
    }

    pub fn run(&self, project: &Path) -> Command {
        let mut command = self.command("run");
        command.arg(project).arg("--core").arg(repository().join("library")).arg("--python-helper").arg(repository().join("python"));
        command
    }

    /// Runs a project and gives the folder with the recording. The run must end with this exit code.
    pub fn recorded(&self, project: &Path, name: &str, more: &[&str], code: i32) -> PathBuf {
        let out = self.0.join(name);
        let said = self.run(project).args(more).arg("--out").arg(&out).output().unwrap();
        assert_eq!(said.status.code(), Some(code), "{} {more:?}: {}", project.display(), words(&said));
        out
    }

    pub fn compare(&self, a: &Path, b: &Path) -> Output {
        self.command("compare").arg(a).arg(b).output().unwrap()
    }

    /// Writes down that the user has said yes, as `mechmesh trust` does. `folders` are those with a launch line in use.
    pub fn trust(&self, project: &Path, folders: &[(&Path, &[&str])]) {
        let real = |p: &Path| p.canonicalize().unwrap().to_str().unwrap().to_string();
        let lines: serde_json::Map<String, Json> = folders.iter().map(|(folder, lines)| (real(folder), json!(lines))).collect();
        let file = self.0.join("config/trust.json");
        let mut marks: Json = fs::read(&file).map_or_else(|_| json!({ "trust": 1, "projects": {} }), |bytes| serde_json::from_slice(&bytes).unwrap());
        marks["projects"][real(project)] = Json::Object(lines);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, marks.to_string()).unwrap();
    }

    /// Trusts one of the projects of [`projects`], if it needs that.
    pub fn trust_known(&self, project: &Path) {
        for (library, line) in [("my-parts", "python3 behaviours/read_lines.py"), ("order-parts", "python3 behaviours/report_order.py")] {
            if project.join(library).is_dir() {
                self.trust(project, &[(&project.join(library), &[line])]);
            }
        }
    }

    /// A project with one Python part `p` on no link that runs `code`, trusted. `more` stands at the end of the project file.
    pub fn python_part(&self, name: &str, code: &str, more: &str) -> PathBuf {
        let project = self.0.join(name);
        self.write(&format!("{name}/project.yaml"), &format!("{HEAD}libraries: {{ lib: core, mine: ./parts }}\ncomponents: {{ p: {{ type: mine/p }} }}\n{more}\n"));
        self.write(
            &format!("{name}/parts/library.yaml"),
            "format: 1\nkind: library\nname: test/parts\nversion: 0.1.0\nlicense: Apache-2.0\nbehaviours: { p: { launch: python3 behaviours/p.py } }\n",
        );
        self.write(
            &format!("{name}/parts/components/p.yaml"),
            "format: 1\nkind: component\nid: p\nname: P\nsummary: For a test\nplaceholder_values: true\nports: { uart: { type: uart, level: 3.3V, baud: 9600 } }\noutputs: { a: { type: number }, b: { type: number }, c: { type: number }, d: { type: number } }\ndefault_way: model\nways: { model: { kind: model, behaviour: p, modelled: behaviour, checked: not-checked } }\n",
        );
        self.write(&format!("{name}/parts/behaviours/p.py"), &format!("import mechmesh, os\n\ndef build(part):\n{code}\n\nmechmesh.run(build)\n"));
        self.trust(&project, &[(&project.join("parts"), &["python3 behaviours/p.py"])]);
        project
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        // What a failed test left behind is there to be read
        if !std::thread::panicking() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

pub const HEAD: &str = "format: 1\nkind: project\nname: test\nworld: { start: \"2026-06-01T10:00:00Z\", seed: 1 }\n";

pub fn words(out: &Output) -> String {
    format!("exit {:?}\n{}{}", out.status.code(), String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
}

pub fn bytes(out: &Path) -> Vec<u8> {
    fs::read(out.join("recording.jsonl")).unwrap()
}

/// The records of a run, each with its kind.
pub fn records(out: &Path) -> Vec<(String, Json)> {
    let text = String::from_utf8(bytes(out)).unwrap();
    text.lines()
        .map(|line| {
            let Json::Object(record) = serde_json::from_str(line).unwrap() else { panic!("{line}") };
            record.into_iter().next().unwrap()
        })
        .collect()
}

pub fn of_kind<'r>(records: &'r [(String, Json)], kind: &'r str) -> impl Iterator<Item = &'r Json> {
    records.iter().filter(move |(k, _)| k == kind).map(|(_, r)| r)
}

pub fn report(out: &Path) -> Json {
    serde_json::from_slice(&fs::read(out.join("report.json")).unwrap()).unwrap()
}

/// Every way to run a project that must change nothing.
pub const WAYS: [&[&str]; 6] = [
    &["--processes", "one"],
    &["--processes", "each"],
    &["--order", "reversed"],
    &["--order", "shuffled:7"],
    &["--processes", "each", "--order", "reversed"],
    &["--processes", "each", "--order", "shuffled:11"],
];
