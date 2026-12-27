//! Runs that do not pass: a part that fails is told, never passed. Python parts, so Linux only.
#![cfg(target_os = "linux")]

mod run_support;

use run_support::*;
use serde_json::{Value as Json, json};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const TWO_SECONDS: &str = "scenarios: { s: { duration: 2s } }";

/// What the last line, the lines about parts that are gone, and the report say.
fn told(out: &std::path::Path) -> (Json, Vec<Json>, Json) {
    let records = records(out);
    (of_kind(&records, "end").next().unwrap().clone(), of_kind(&records, "life").cloned().collect(), report(out))
}

#[test]
fn a_part_that_fails() {
    let place = Place::new("fails");
    // Garbage goes into every pipe of the process, because the package hides the one to the engine
    let garbage = "        for fd in range(3, 30):\n            try:\n                os.write(fd, b'garbage' * 9)\n            except OSError:\n                pass";
    let second = 1_000_000_000u64;
    for (name, act, end_ns, reason, life, text) in [
        ("raises", "        raise ValueError('no such thing')", 2 * second, "crashed", json!({ "what": "crashed", "kind": "ValueError" }), "no such thing"),
        ("ends", "        os._exit(3)", 2 * second, "crashed", json!({ "what": "crashed", "kind": "ended" }), "3"),
        ("garbage", garbage, 2 * second, "crashed", json!({ "what": "crashed", "kind": "broke-contract" }), ""),
        ("hangs", "        while True: pass", second, "no-answer", json!({ "what": "no-answer" }), ""),
    ] {
        let code = format!("    def act():\n{act}\n    part.after(mechmesh.SECOND, act)");
        let project = place.python_part(name, &code, &format!("time: {{ freeze_limit: 1500ms }}\n{TWO_SECONDS}"));
        let (end, lives, report) = told(&place.recorded(&project, &format!("{name}-out"), &[], 1));
        assert_eq!((&end["verdict"], &end["reason"], &end["time_ns"]), (&json!("failed"), &json!(reason), &json!(end_ns)), "{name}");
        let mut expected = life;
        expected["name"] = json!("p");
        expected["time_ns"] = json!(second);
        assert_eq!(lives, [expected], "{name}");
        assert_eq!((&report["verdict"], &report["reason"]), (&json!("failed"), &json!(reason)), "{name}");
        let full = report["lives"][0]["text"].as_str().unwrap();
        assert!(full.contains(text) && (name == "hangs" || !full.is_empty()), "{name}: {full}");
        // A part that hangs says nothing, so the report tells the limit
        assert_eq!(report["notes"].to_string().contains("1.5s of the PC's time"), name == "hangs", "{report}");
    }
}

#[test]
fn a_crash_that_is_expected() {
    let place = Place::new("expected");
    let project = place.python_part("raises", "    raise ValueError('at the start')", "scenarios: { s: { duration: 2s, expect_crash: [p] } }");
    let (end, lives, _) = told(&place.recorded(&project, "out", &[], 0));
    assert_eq!((&end["verdict"], lives.len()), (&json!("passed"), 1));
}

#[test]
fn a_part_that_refuses() {
    let place = Place::new("refuses");
    let project = place.python_part("refuses", "    raise mechmesh.Refuse('this part needs a rate')", TWO_SECONDS);
    let out = place.0.join("out");
    let said = place.run(&project).arg("--out").arg(&out).output().unwrap();
    assert_eq!(said.status.code(), Some(1), "{}", words(&said));
    assert!(words(&said).contains("this part needs a rate"), "{}", words(&said));
    assert_eq!(told(&out).0["reason"], "refused");
}

/// The text of an error can hold folders of the user, so it stands in the report only.
#[test]
fn the_same_crash_in_two_folders_gives_equal_recordings() {
    let place = Place::new("folders");
    let run = |folder: &str| {
        let project = place.python_part(folder, "    part.after(5, lambda: open(__file__ + '/nothing'))", TWO_SECONDS);
        place.recorded(&project, &format!("out-{}", folder.len()), &[], 1)
    };
    let (a, b) = (run("here"), run("somewhere/else"));
    let said = place.compare(&a, &b);
    assert_eq!(said.status.code(), Some(0), "{}", words(&said));
    assert!(bytes(&a) == bytes(&b));
    let text = |out| report(out)["lives"][0]["text"].as_str().unwrap().to_string();
    assert!(text(&a).contains("/here/parts") && text(&b).contains("/somewhere/else/parts"), "the texts must differ, or this shows nothing: {}", text(&a));
}

/// Processes whose parent is `parent`, from /proc.
fn children_of(parent: u32) -> Vec<u32> {
    let stat = |pid: u32| std::fs::read_to_string(format!("/proc/{pid}/stat")).ok();
    let parent_of = |pid| stat(pid)?.rsplit_once(") ")?.1.split(' ').nth(1)?.parse::<u32>().ok();
    let all = std::fs::read_dir("/proc").unwrap().filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok());
    all.filter(|pid| parent_of(*pid) == Some(parent)).collect()
}

fn is_running(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| !s.contains(") Z "))
}

fn wait_for(what: &str, mut is_so: impl FnMut() -> bool) {
    let began = Instant::now();
    while !is_so() {
        assert!(began.elapsed() < Duration::from_secs(60), "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Ctrl-C goes to the process group of the engine. Every part has a group of its own, and ends with the engine.
#[test]
fn ctrl_c_leaves_no_part_and_no_last_line() {
    let project = repository().join("examples/first-run-python");
    let place = Place::new("ctrl-c");
    place.trust_known(&project);
    for name in ["a", "b"] {
        let out = place.0.join(name);
        let mut engine =
            place.run(&project).args(["--for", "2400h", "--processes", "each", "--out"]).arg(&out).process_group(0).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        wait_for("a recording", || std::fs::metadata(out.join("recording.jsonl")).is_ok_and(|f| f.len() > 20_000));
        let parts = children_of(engine.id());
        assert_eq!(parts.len(), 2, "a sensor and a reader");
        let sent = Command::new("bash").args(["-c", &format!("kill -INT -- -{}", engine.id())]).status().unwrap();
        assert!(sent.success());
        assert_eq!(engine.wait().unwrap().code(), None, "it ended by the signal");
        wait_for("the end of the parts", || !parts.iter().any(|pid| is_running(*pid)));
        assert!(of_kind(&whole_lines(&out), "end").next().is_none());
    }
    let said = place.compare(&place.0.join("a"), &place.0.join("a"));
    assert_eq!(said.status.code(), Some(2), "{}", words(&said));
    assert!(words(&said).contains("did not finish"), "{}", words(&said));
    assert!(place.compare(&place.0.join("a"), &place.0.join("b")).status.code() != Some(0));
}

/// The records of a run that was cut off. The last line can be half a line.
fn whole_lines(out: &std::path::Path) -> Vec<(String, Json)> {
    let text = String::from_utf8(bytes(out)).unwrap();
    text.split_inclusive('\n')
        .filter(|line| line.ends_with('\n'))
        .map(|line| {
            let Json::Object(record) = serde_json::from_str(line).unwrap() else { panic!("{line}") };
            record.into_iter().next().unwrap()
        })
        .collect()
}
