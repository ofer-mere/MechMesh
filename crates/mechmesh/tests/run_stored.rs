//! What a run leaves on the disk, and what the program says about it at the end. Linux only: folders with an open file in them cannot be moved
//! on Windows, and there is no `/dev/full`.
#![cfg(target_os = "linux")]

mod engine_support;
mod run_support;

use engine_support::{Client, start};
use run_support::*;
use serde_json::json;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

fn wait_for(what: &str, is_so: impl Fn() -> bool) {
    let began = Instant::now();
    while !is_so() {
        assert!(began.elapsed() < Duration::from_secs(60), "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Runs the first example for a second of real time, and does something to its folder in the middle.
fn meanwhile(place: &Place, out: &Path, act: impl FnOnce()) -> Output {
    let mut run = place.run(&projects()[0]);
    let run = run.args(["--speed", "1", "--for", "1s", "--out"]).arg(out).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    wait_for("the recording", || out.join("recording.jsonl").exists());
    act();
    run.wait_with_output().unwrap()
}

#[test]
fn a_recording_that_is_gone_is_not_stored() {
    let place = Place::new("gone");
    let is_failed = |said: &Output| {
        let words = words(said);
        assert_eq!(said.status.code(), Some(1), "{words}");
        assert!(words.contains("the recording was removed or moved during the run") && words.contains("failed (cannot-record)"), "{words}");
        assert!(!words.contains("the report are in"), "{words}");
    };
    let out = place.0.join("removed");
    is_failed(&meanwhile(&place, &out, || fs::remove_dir_all(&out).unwrap()));
    assert!(!out.exists());

    // Moved, and a link to another folder stands in its place: nothing is written there
    let (out, moved, other) = (place.0.join("out"), place.0.join("moved"), place.0.join("other"));
    fs::create_dir(&other).unwrap();
    is_failed(&meanwhile(&place, &out, || {
        fs::rename(&out, &moved).unwrap();
        std::os::unix::fs::symlink(&other, &out).unwrap();
    }));
    assert_eq!(fs::read_dir(&other).unwrap().count(), 0);
    // Both are together where the folder is now, and the report says it too
    assert_eq!(records(&moved).last().unwrap().1["verdict"], "passed");
    let report = report(&moved);
    assert_eq!((&report["verdict"], &report["reason"]), (&json!("failed"), &json!("cannot-record")));
    assert!(report["error"].as_str().unwrap().contains("removed or moved"));

    // The control: nobody touches it
    let out = place.0.join("untouched");
    let said = meanwhile(&place, &out, || ());
    assert!(said.status.success() && words(&said).contains("the recording and the report are in"), "{}", words(&said));
}

#[test]
fn a_client_is_told_that_the_recording_is_gone() {
    let place = Place::new("gone-client");
    let out = place.0.join("out");
    let mut client = Client::new(&place, &projects()[0]);
    client.ok(start("ten_seconds", json!(1), true, Some(&out)));
    fs::remove_dir_all(&out).unwrap();
    client.ok(json!({ "speed": { "speed": "max" } }));
    client.ok(json!({ "resume": {} }));
    let state = client.ended();
    assert_eq!((&state["verdict"], &state["reason"]), (&json!("failed"), &json!("cannot-record")), "{state}");
    assert!(state["text"].as_str().unwrap().contains("removed or moved"), "{state}");
}

/// Runs the first example, and no file of the program can get longer than this many blocks of the shell (512 or 1024 bytes).
fn with_files_up_to(place: &Place, blocks: u32, out: &Path) -> Output {
    let run = place.run(&projects()[0]);
    let mut limited = Command::new("sh");
    limited.args(["-c", &format!("trap '' XFSZ; ulimit -f {blocks}; exec \"$0\" \"$@\"")]).arg(run.get_program()).args(run.get_args()).arg("--out").arg(out);
    for (name, value) in run.get_envs() {
        match value {
            Some(value) => limited.env(name, value),
            None => limited.env_remove(name),
        };
    }
    limited.output().unwrap()
}

#[test]
fn a_disk_that_is_full() {
    let place = Place::new("full");
    // From the first byte: there is no report either, and no empty file with its name
    let out = place.0.join("nothing");
    let said = with_files_up_to(&place, 0, &out);
    assert_eq!(said.status.code(), Some(1), "{}", words(&said));
    assert!(words(&said).contains("the report could not be written: ") && !words(&said).contains("the report are in"), "{}", words(&said));
    assert!(!out.join("report.json").exists());
    // In the middle of the recording: the report has room and tells it
    let out = place.0.join("half");
    let said = with_files_up_to(&place, 20, &out);
    assert_eq!(said.status.code(), Some(1), "{}", words(&said));
    assert!(words(&said).contains("the recording cannot be written") && words(&said).contains("did not finish"), "{}", words(&said));
    assert!(report(&out)["error"].as_str().unwrap().contains("the recording cannot be written"));
    assert_eq!(place.compare(&out, &out).status.code(), Some(2));
}

/// The code of the run counts, and not that of the last sentence about it.
#[test]
fn a_result_that_cannot_be_printed() {
    let place = Place::new("print");
    let code = |project: &Path| {
        let said = place.run(project).stdout(File::options().write(true).open("/dev/full").unwrap()).output().unwrap();
        assert!(words(&said).contains("cannot be written to the standard output"), "{}", words(&said));
        said.status.code()
    };
    assert_eq!(code(&projects()[0]), Some(0));
    let project = place.python_part("raises", "    raise ValueError('no')", "scenarios: { s: { duration: 1s } }");
    assert_eq!(code(&project), Some(1));
}

/// A part that puts something out and then hangs. The second value is the file with its process number.
fn hangs(place: &Place) -> (PathBuf, PathBuf) {
    let number = place.0.join("number");
    let code = format!(
        "    part.output('a', 1)\n    def act():\n        with open({:?}, 'w') as file:\n            file.write(str(os.getpid()) + '.')\n        while True: pass\n    part.after(5, act)",
        number.to_str().unwrap()
    );
    (place.python_part("hangs", &code, "time: { freeze_limit: 100s }\nscenarios: { s: { duration: 1s } }"), number)
}

fn temporary(place: &Place) -> usize {
    fs::read_dir(place.0.join("tmp")).unwrap().count()
}

/// What was recorded before the engine waits for the part is in the file, and the folder for temporary files goes.
fn is_left_well(place: &Place, out: &Path) {
    let records = records(out);
    assert!(of_kind(&records, "run").count() == 1 && of_kind(&records, "part").count() >= 1 && of_kind(&records, "end").count() == 0, "{records:?}");
    wait_for("the end of the folder", || temporary(place) == 0);
}

#[test]
fn an_engine_that_is_killed_while_a_part_hangs() {
    let place = Place::new("killed");
    let (project, number) = hangs(&place);
    let out = place.0.join("out");
    let mut run = place.run(&project).arg("--out").arg(&out).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    wait_for("the part", || fs::read_to_string(&number).is_ok_and(|n| n.ends_with('.')));
    assert_eq!(temporary(&place), 1);
    run.kill().unwrap();
    run.wait().unwrap();
    is_left_well(&place, &out);
}

#[test]
fn a_client_that_goes_away_while_a_part_hangs() {
    let place = Place::new("left");
    let (project, number) = hangs(&place);
    let out = place.0.join("out");
    let mut client = Client::new(&place, &project);
    client.ok(start("s", json!("max"), false, Some(&out)));
    wait_for("the part", || fs::read_to_string(&number).is_ok_and(|n| n.ends_with('.')));
    assert_eq!(client.close().0, Some(0));
    is_left_well(&place, &out);
}

/// Built-in parts in the engine's own process: a client can pause a run and end the engine by force.
#[test]
fn a_paused_run_is_in_its_file() {
    let place = Place::new("paused");
    let out = place.0.join("out");
    let mut client = Client::new(&place, &projects()[0]);
    client.ok(start("ten_seconds", json!("max"), true, Some(&out)));
    assert_eq!(records(&out)[0].0, "run");
    client.ok(json!({ "step": { "to_ns": 1_000_000_000 } }));
    client.until(|event| event["state"]["phase"] == "paused" && event["state"]["time_ns"].as_u64() > Some(0));
    assert!(records(&out).len() > 10);
}

#[test]
fn an_output_that_the_definition_does_not_list() {
    let place = Place::new("outputs");
    let python = place.python_part("python", "    part.after(5, lambda: part.output('speed', 1))", "scenarios: { s: { duration: 1s } }");
    // A built-in behaviour under a definition that lists one of its three outputs
    let built_in = place.0.join("built-in");
    let library = "format: 1\nkind: library\nname: test/parts\nversion: 0.1.0\nlicense: Apache-2.0\nlibraries: { core: core }\n";
    let part = "format: 1\nkind: component\nid: p\nname: P\nsummary: For a test\nplaceholder_values: true\nports: { uart: { type: uart, level: 3.3V, baud: 9600, protocol: x-text-lines } }\noutputs: { bytes_received: { type: whole } }\ndefault_way: model\nways: { model: { kind: model, behaviour: serial-stream, modelled: traffic, checked: not-checked } }\n";
    let project = "libraries: { lib: core, mine: ./parts }\ncomponents: { s: { type: lib/line-sensor }, p: { type: mine/p } }\nlinks: { cable: { cable: lib/serial-cable, ports: [s.uart, p.uart] } }\nscenarios: { s: { duration: 1s } }\n";
    place.write("built-in/parts/library.yaml", library);
    place.write("built-in/parts/components/p.yaml", part);
    place.write("built-in/project.yaml", &format!("{HEAD}{project}"));
    // The control: a part that is based on another one has the outputs of that one, without a word about them
    let based = part.lines().filter(|line| !["ports", "outputs", "default_way", "ways"].iter().any(|key| line.starts_with(key))).collect::<Vec<_>>().join("\n");
    place.write("based/parts/library.yaml", library);
    place.write("based/parts/components/p.yaml", &format!("{based}\nbased_on: core/line-reader\n"));
    place.write("based/project.yaml", &format!("{HEAD}{project}"));
    let ran = records(&place.recorded(&place.0.join("based"), "based-out", &[], 0));
    assert!(of_kind(&ran, "part").any(|r| r["name"] == "p" && r["outputs"].get("last_line").is_some()), "{ran:?}");
    for (project, processes, output) in [(&python, "one", "speed"), (&built_in, "one", "lines_received"), (&built_in, "each", "lines_received")] {
        let out = place.recorded(project, &format!("{output}-{processes}"), &["--processes", processes], 1);
        let records = records(&out);
        let life = of_kind(&records, "life").next().unwrap();
        assert_eq!((&life["name"], &life["what"], &life["kind"]), (&json!("p"), &json!("crashed"), &json!("broke-contract")));
        let text = report(&out)["lives"][0]["text"].as_str().unwrap().to_string();
        assert!(text.contains(output) && text.contains("the definition lists no such output"), "{text}");
        // Nothing that the definition does not list is recorded of this part, whether it crashes at its start or later
        let put_out = of_kind(&records, "part").filter(|r| r["name"] == "p").map(|r| r["outputs"].to_string()).collect::<String>();
        assert!(!put_out.contains(output) && !put_out.contains("last_line"), "{put_out}");
    }
}

/// At one bit a second, a second of this sensor takes months on the wire, more than a time can hold.
#[test]
fn a_cable_that_is_far_too_slow_is_named() {
    let place = Place::new("slow");
    let part = |id: &str, base: &str| {
        format!(
            "format: 1\nkind: component\nid: {id}\nname: X\nsummary: For a test\nplaceholder_values: true\nbased_on: core/{base}\nports: {{ uart: {{ baud: 1, speeds: [1] }} }}\n"
        )
    };
    place.write("slow/parts/library.yaml", "format: 1\nkind: library\nname: test/parts\nversion: 0.1.0\nlicense: Apache-2.0\nlibraries: { core: core }\n");
    place.write("slow/parts/components/s.yaml", &part("s", "line-sensor"));
    place.write("slow/parts/components/r.yaml", &part("r", "line-reader"));
    let line = "x".repeat(1000);
    let project = format!(
        "libraries: {{ lib: core, mine: ./parts }}\ncomponents: {{ s: {{ type: mine/s, settings: {{ rate: 1000Hz, line: {line} }} }}, r: {{ type: mine/r }} }}\nlinks: {{ cable: {{ cable: lib/serial-cable, ports: [s.uart, r.uart] }} }}\nscenarios: {{ s: {{ duration: 1s }} }}\n"
    );
    place.write("slow/project.yaml", &format!("{HEAD}{project}"));
    let said = place.run(&place.0.join("slow")).output().unwrap();
    let words = words(&said);
    assert_eq!(said.status.code(), Some(1), "{words}");
    assert!(words.contains("s.uart sends faster than the cable carries: ") && words.contains(" bytes wait already"), "{words}");
}
