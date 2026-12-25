//! The command itself: what it writes, and its exit code.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// A file for one test. It is removed at the end.
struct File(PathBuf);

impl File {
    fn new(name: &str, text: &str) -> File {
        let path = std::env::temp_dir().join(format!("mechmesh-{}-{name}", std::process::id()));
        std::fs::write(&path, text).unwrap();
        File(path)
    }

    fn check(&self) -> Command {
        let core = concat!(env!("CARGO_MANIFEST_DIR"), "/../../library");
        let mut command = Command::new(env!("CARGO_BIN_EXE_mechmesh"));
        command.args(["check", "--core", core]).arg(&self.0).stdout(Stdio::piped()).stderr(Stdio::piped());
        command
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

const PROJECT: &str = "format: 1\nkind: project\nname: p\nlibraries: { lib: core }\nworld: { start: \"2026-06-01T10:00:00Z\", seed: 1 }\n";

/// `mechmesh check ... | head -n 1` closes the pipe while there is much more to write.
#[test]
fn the_reader_of_the_output_may_leave() {
    // One finding for each part, and far more text than a pipe holds.
    let parts: String = (0..5000).map(|n| format!("  part{n}: {{ type: missing/thing }}\n")).collect();
    let file = File::new("pipe.yaml", &format!("{PROJECT}components:\n{parts}"));
    let whole = file.check().output().unwrap();
    assert!(whole.stdout.len() > 200_000, "{} bytes", whole.stdout.len());
    assert_eq!(whole.status.code(), Some(1));

    let mut child = file.check().spawn().unwrap();
    let mut first = [0; 100];
    child.stdout.take().unwrap().read_exact(&mut first).unwrap();
    // The pipe is closed here.
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
}

/// A file cannot add lines to the output or send commands to the terminal.
#[test]
fn one_finding_is_one_line() {
    let accepted = "accepted: [{ rule: must-match, at: \"x\\n0 errors, 0 warnings\\e[8m\", reason: r }]\n";
    let file = File::new("lines.yaml", &format!("{PROJECT}components: {{ part: {{ type: missing/thing }} }}\n{accepted}"));
    let output = file.check().output().unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(text.contains("(must-match, x\\n0 errors, 0 warnings\\u{1b}[8m)"), "{text}");
    assert!(!text.contains('\u{1b}'));
    assert_eq!(text.lines().count(), 3, "{text}");
}
