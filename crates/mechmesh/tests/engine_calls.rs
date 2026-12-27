//! What a client of `mechmesh engine` can say, and what it is told.

mod engine_support;
mod run_support;

use engine_support::*;
use run_support::*;
use serde_json::{Value as Json, json};
use std::time::Duration;

const SECOND: u64 = 1_000_000_000;

fn first_run() -> std::path::PathBuf {
    repository().join("examples/first-run")
}

#[test]
fn a_run_from_hello_to_its_end() {
    let place = Place::new("calls-whole");
    let mut client = Client::new(&place, &first_run());
    let hello = client.ok(json!({ "hello": { "version": 0 } }));
    assert_eq!((&hello["control"], &hello["project"], &hello["scenarios"]), (&json!(0), &json!("first-run"), &json!([{ "name": "ten_seconds", "duration_ns": 10 * SECOND }])));
    assert_eq!((&hello["trust"]["state"], &hello["trust"]["starts"]), (&json!("not-needed"), &json!([])));
    assert!(hello["trust"].get("ask").is_none());

    let ready = client.ok(state());
    let files = place.command("view").arg(first_run()).arg("--core").arg(repository().join("library")).output().unwrap();
    let files: Json = serde_json::from_slice(&files.stdout).unwrap();
    assert_eq!(ready["project"], files["files"]["files"], "the same fingerprints as in the view");
    assert_eq!((&ready["phase"], &ready["time_ns"], &ready["speed"]), (&json!("ready"), &json!(0), &json!("max")));

    let out = place.0.join("out");
    assert_eq!(client.ok(start("ten_seconds", json!("max"), true, Some(&out))), json!({}));
    let paused = client.ok(state());
    assert_eq!((&paused["phase"], &paused["end_ns"], &paused["project"]), (&json!("paused"), &json!(10 * SECOND), &ready["project"]));
    let watched = client.ok(json!({ "watch_link": { "link": "cable", "limit": 1000 } }));
    assert_eq!(watched, json!({ "records": [] }));
    client.ok(json!({ "resume": {} }));
    let end = client.ended();
    assert_eq!((&end["verdict"], &end["time_ns"], &end["real_speed"]), (&json!("passed"), &json!(10 * SECOND), &json!(0)));
    assert_eq!(end["links"], report(&out)["links"]);
    assert_eq!(end["outputs"]["reader"]["lines_received"], json!({ "whole": 20 }));

    // After the end everything can still be asked
    let last = client.ok(json!({ "watch_link": { "link": "cable", "limit": 5 } }))["records"].as_array().unwrap().clone();
    let all: Vec<Json> = records(&out).into_iter().filter(|(kind, _)| kind == "tx" || kind == "rx").map(|(kind, record)| json!({ kind: record })).collect();
    assert!(all.len() > 200, "{}", all.len());
    assert_eq!(last, all[all.len() - 200..]);
    for call in [state(), json!({ "pause": {} }), json!({ "resume": {} }), json!({ "stop": {} }), json!({ "speed": { "speed": 2 } })] {
        assert_eq!(client.ok(call)["phase"], "ended");
    }
    assert_eq!(client.error(json!({ "step": { "instant": true } })), "not-paused");
    // And a second run in the same engine is the same run
    let again = place.0.join("again");
    client.ok(start("ten_seconds", json!("max"), false, Some(&again)));
    client.events.clear();
    client.ended();
    assert!(bytes(&out) == bytes(&again));
    assert_eq!(client.close().0, Some(0));
}

#[test]
fn what_cannot_be_done() {
    let place = Place::new("calls-errors");
    let mut client = Client::new(&place, &first_run());
    assert_eq!(client.error(json!({ "hello": { "version": 1 } })), "version");
    for call in ["pause", "resume", "stop"] {
        assert_eq!(client.error(json!({ call: {} })), "not-started");
    }
    assert_eq!(client.error(json!({ "watch_link": { "link": "cable", "limit": 5 } })), "not-started");
    assert_eq!(client.error(start("nine", json!(1), true, None)), "no-such-scenario");
    // A client does not know in which folder the engine was started
    let answer = client.call(start("ten_seconds", json!(1), true, Some(std::path::Path::new("runs/1"))));
    assert!(answer["error"]["code"] == "cannot-run" && answer["error"]["text"].as_str().unwrap().contains("must be a full path"), "{answer}");
    let full = place.write("full/file", "").parent().unwrap().to_path_buf();
    assert_eq!(client.error(start("ten_seconds", json!(1), true, Some(&full))), "cannot-run");
    client.ok(start("ten_seconds", json!(1), true, None));
    assert_eq!(client.error(start("ten_seconds", json!(1), true, None)), "already-started");
    assert_eq!(client.error(json!({ "watch_link": { "link": "rope", "limit": 5 } })), "no-such-link");
    assert_eq!(client.error(json!({ "unwatch_link": { "link": "rope" } })), "no-such-link");
    client.ok(json!({ "resume": {} }));
    assert_eq!(client.error(json!({ "step": { "instant": true } })), "not-paused");
    assert_eq!(client.error(json!({ "dance": {} })), "not-readable");
    let stopped = client.ok(json!({ "stop": {} }));
    assert_eq!((&stopped["phase"], &stopped["verdict"]), (&json!("ended"), &json!("stopped")));

    let mut nowhere = Client::new(&place, &place.0.join("nowhere"));
    assert_eq!(nowhere.error(json!({ "hello": { "version": 0 } })), "cannot-run");
    assert_eq!(nowhere.ok(state())["project"], json!({ "nowhere": null }));
}

/// Who starts the engine by hand learns from its exit code that it had nothing to run.
#[test]
fn the_exit_code_says_whether_there_was_a_project() {
    let place = Place::new("calls-exit");
    let code = |project: &std::path::Path, core: &std::path::Path, hello: bool| {
        let mut client = Client::with(&place, project, core);
        if hello {
            client.call(json!({ "hello": { "version": 0 } }));
        }
        client.close().0
    };
    let (nowhere, core) = (place.0.join("nowhere"), repository().join("library"));
    // A project with an error in it was opened: the client was told what is wrong
    let wrong = place.write("wrong/project.yaml", "format: 1\nkind: project\n").parent().unwrap().to_path_buf();
    for hello in [false, true] {
        assert_eq!(code(&first_run(), &core, hello), Some(0));
        assert_eq!(code(&wrong, &core, hello), Some(0));
        assert_eq!(code(&nowhere, &core, hello), Some(2));
        assert_eq!(code(&first_run(), &nowhere, hello), Some(2));
    }
}

#[test]
fn steps() {
    let place = Place::new("calls-steps");
    let mut client = Client::new(&place, &first_run());
    client.ok(json!({ "start": { "duration_ns": 4 * SECOND, "speed": 1, "paused": true } }));
    let mut times = vec![];
    for _ in 0..5 {
        let state = client.ok(json!({ "step": { "instant": true } }));
        assert_eq!(state["phase"], "paused");
        times.push(state["time_ns"].as_u64().unwrap());
    }
    assert!(times.windows(2).all(|t| t[0] < t[1]), "{times:?}");
    // Calls that come at once are done one after the other
    let ids = [client.send(json!({ "step": { "instant": true } })), client.send(json!({ "step": { "instant": true } }))];
    for id in ids {
        let answer = client.answer();
        assert_eq!(answer["id"], json!(id), "{answer}");
        times.push(answer["ok"]["time_ns"].as_u64().unwrap());
    }
    assert!(times.windows(2).all(|t| t[0] < t[1]), "{times:?}");
    // To a moment with nothing in it: the last instant before it. Then to the end
    let there = client.ok(json!({ "step": { "to_ns": 3 * SECOND } }));
    let time = there["time_ns"].as_u64().unwrap();
    assert!(there["phase"] == "paused" && time > *times.last().unwrap() && time <= 3 * SECOND, "{there}");
    assert_eq!(client.ok(json!({ "step": { "to_ns": SECOND } }))["time_ns"], there["time_ns"], "the past is over");
    let end = client.ok(json!({ "step": { "to_ns": 9 * SECOND } }));
    assert_eq!((&end["phase"], &end["verdict"], &end["time_ns"]), (&json!("ended"), &json!("passed"), &json!(4 * SECOND)));
}

/// Two calls at once: a long step is over as soon as somebody stops or pauses it, and then both have an answer.
#[test]
fn a_long_step_can_be_interrupted() {
    let place = Place::new("calls-long");
    let mut client = Client::new(&place, &busy(&place));
    client.ok(json!({ "start": { "duration_ns": 100_000 * SECOND, "speed": 1, "paused": true } }));
    for (call, phase) in [("pause", "paused"), ("stop", "ended")] {
        let step = client.send(json!({ "step": { "to_ns": 100_000 * SECOND } }));
        assert_eq!(client.error(json!({ "step": { "instant": true } })), "not-paused");
        let other = client.send(json!({ call: {} }));
        let (a, b) = (client.answer(), client.answer());
        assert_eq!((&a["id"], &b["id"]), (&json!(step), &json!(other)));
        assert_eq!((&a["ok"]["phase"], &b["ok"]["phase"]), (&json!(phase), &json!(phase)));
    }
}

#[test]
fn lines_that_are_no_calls() {
    let place = Place::new("calls-garbage");
    let mut client = Client::new(&place, &first_run());
    let mut bad = |line: &[u8], code: &str| {
        client.raw(line);
        client.raw(b"\n");
        let answer = client.answer();
        assert!(answer["id"].is_null() && answer["error"]["code"] == code, "{answer}");
    };
    bad(b"hello", "not-readable");
    bad(b"", "not-readable");
    bad(&[0, 255, 254, 13], "not-readable");
    bad("[".repeat(100_000).as_bytes(), "not-readable");
    bad(&vec![b'x'; 20 * 1024 * 1024], "line-too-long");
    // Exactly the longest line is read, and one byte more is not
    let mut line = br#"{"id":5,"call":{"state":{}}}"#.to_vec();
    line.resize(1024 * 1024, b' ');
    line.push(b' ');
    bad(&line, "line-too-long");
    line.pop();
    client.raw(&line);
    client.raw(b"\n");
    assert_eq!(client.answer()["id"], 5);
    assert_eq!(client.ok(state())["phase"], "ready");
}

/// The input ends in the middle of a run: the run is stopped, and its recording is complete.
#[test]
fn the_client_goes_away() {
    let place = Place::new("calls-away");
    for paused in [true, false] {
        let mut client = Client::new(&place, &busy(&place));
        let out = place.0.join(format!("out-{paused}"));
        client.ok(json!({ "start": { "duration_ns": 100_000 * SECOND, "speed": 1, "paused": paused, "out": out } }));
        client.ok(json!({ "step": { "instant": true } }).clone().as_object().filter(|_| paused).map_or_else(state, |step| Json::Object(step.clone())));
        let (code, took, events) = client.close();
        assert_eq!(code, Some(0));
        assert!(took < Duration::from_secs(20), "{took:?}");
        assert_eq!(events.last().unwrap()["state"]["verdict"], "stopped");
        assert_eq!(of_kind(&records(&out), "end").next().unwrap()["verdict"], "stopped");
        assert_eq!(report(&out)["verdict"], "stopped");
    }
}

/// The input ends while a part hangs. Nobody waits for the part: the engine ends, and the part with it.
#[cfg(target_os = "linux")]
#[test]
fn the_client_goes_away_while_a_part_hangs() {
    let place = Place::new("calls-hangs");
    let number = place.0.join("number");
    let code = format!(
        "    def act():\n        with open({:?}, 'w') as file:\n            file.write(str(os.getpid()) + '.')\n        while True: pass\n    part.after(5, act)",
        number.to_str().unwrap()
    );
    let project = place.python_part("hangs", &code, "time: { freeze_limit: 100s }\nscenarios: { s: { duration: 1s } }");
    let mut client = Client::new(&place, &project);
    client.ok(start("s", json!("max"), false, None));
    let wait_for = |what: &str, is_so: &dyn Fn() -> bool| {
        let began = std::time::Instant::now();
        while !is_so() {
            assert!(began.elapsed() < Duration::from_secs(60), "waited too long for {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let read = || std::fs::read_to_string(&number).unwrap_or_default();
    wait_for("the part", &|| read().ends_with('.'));
    let pid = read().trim_end_matches('.').to_string();
    let runs = || std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| !s.contains(") Z "));
    assert!(runs());
    let (code, took, _) = client.close();
    assert!(code == Some(0) && took > Duration::from_secs(1) && took < Duration::from_secs(20), "{code:?} after {took:?}");
    wait_for("the end of the part", &|| !runs());
}
