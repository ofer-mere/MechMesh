//! What a client sees of a run while it goes on.

mod engine_support;
mod run_support;

use engine_support::*;
use run_support::*;
use serde_json::{Value as Json, json};
use std::time::Duration;

/// Records shown + skipped = records in the recording, for a client that reads and for one that reads nothing for a while.
#[test]
fn no_record_is_left_out_in_silence() {
    let place = Place::new("live-skipped");
    let project = busy(&place);
    for (name, limit, speed, sleeps) in [("quick", 1_000_000, json!("max"), false), ("few", 50, json!(30), false), ("sleeps", 1_000_000, json!("max"), true)] {
        let mut client = Client::new(&place, &project);
        let out = place.0.join(name);
        client.ok(start("minute", speed, true, Some(&out)));
        client.ok(json!({ "watch_link": { "link": "cable", "limit": limit } }));
        client.send(json!({ "resume": {} }));
        if sleeps {
            // The run ends although nobody reads: it never waits for a client
            while !out.join("report.json").exists() {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert_eq!(client.ended()["verdict"], "passed");
        let (code, _, events) = client.close();
        assert_eq!(code, Some(0));
        let client = Seen(events);
        let all: Vec<Json> = records(&out).into_iter().filter(|(kind, _)| kind == "tx" || kind == "rx").map(|(kind, record)| json!({ kind: record })).collect();
        let (shown, skipped) = client.shown_and_skipped();
        assert_eq!(shown.len() as u64 + skipped, all.len() as u64, "{name}: {} shown", shown.len());
        assert!(all.len() > 100_000 && !shown.is_empty(), "{name}");
        // `skipped` stands before the records of the same event, so it tells where they belong
        let mut at = 0;
        for event in client.0.iter().filter_map(|e| e.get("traffic")) {
            at += event["skipped"].as_u64().unwrap() as usize;
            for record in event["records"].as_array().unwrap() {
                assert_eq!(record, &all[at], "{name}, record {at}");
                at += 1;
            }
        }
        if limit == 50 {
            assert!(skipped > 0 && shown.len() < 1000, "{name}: {} shown", shown.len());
        }
    }
}

struct Seen(Vec<Json>);
impl Seen {
    fn shown_and_skipped(&self) -> (Vec<Json>, u64) {
        let traffic: Vec<&Json> = self.0.iter().filter_map(|e| e.get("traffic")).collect();
        let shown = traffic.iter().flat_map(|t| t["records"].as_array().unwrap().clone()).collect();
        (shown, traffic.iter().map(|t| t["skipped"].as_u64().unwrap()).sum())
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_part_that_fails_is_told_with_its_full_text() {
    let place = Place::new("live-fails");
    let garbage = "        for fd in range(3, 30):\n            try:\n                os.write(fd, b'garbage' * 9)\n            except OSError:\n                pass";
    let second = 1_000_000_000u64;
    for (name, act, reason, what, text) in [
        ("raises", "        raise ValueError('no such thing')", "crashed", json!({ "what": "crashed", "kind": "ValueError" }), "no such thing"),
        ("ends", "        os._exit(3)", "crashed", json!({ "what": "crashed", "kind": "ended" }), "3"),
        ("garbage", garbage, "crashed", json!({ "what": "crashed", "kind": "broke-contract" }), ""),
        ("hangs", "        while True: pass", "no-answer", json!({ "what": "no-answer" }), ""),
    ] {
        let code = format!("    def act():\n{act}\n    part.after(mechmesh.SECOND, act)");
        let project = place.python_part(name, &code, "time: { freeze_limit: 1500ms }\nscenarios: { s: { duration: 2s } }");
        let mut client = Client::new(&place, &project);
        let out = place.0.join(format!("{name}-out"));
        client.ok(start("s", json!("max"), false, Some(&out)));
        let end = client.ended();
        assert_eq!((&end["verdict"], &end["reason"]), (&json!("failed"), &json!(reason)), "{name}");
        assert!(!end["text"].as_str().unwrap().is_empty(), "{name}");
        let [life] = &client.of_kind("life")[..] else { panic!("{name}: {:?}", client.events) };
        let mut expected = what;
        (expected["part"], expected["time_ns"], expected["text"]) = (json!("p"), json!(second), life["text"].clone());
        assert_eq!(*life, expected, "{name}");
        let full = life["text"].as_str().unwrap();
        assert!(full.contains(text) && *full == report(&out)["lives"][0]["text"], "{name}: {full}");
        // The recording holds the kind only
        if !text.is_empty() && name == "raises" {
            assert!(full.contains("Traceback") && !String::from_utf8(bytes(&out)).unwrap().contains(text), "{full}");
        }
    }
}

/// A part that prints far more than a client can want: the texts come as events, never on the output of their own, and the run does not wait.
#[cfg(target_os = "linux")]
#[test]
fn a_part_that_prints_all_the_time() {
    let place = Place::new("live-prints");
    let code = "    n = [0]\n    def act():\n        n[0] += 1\n        print(n[0], 'x' * 2000)\n        os.write(1, b'past the package\\n')\n    part.every(1000, act)";
    let project = place.python_part("prints", code, "scenarios: { s: { duration: 5s } }");
    let mut client = Client::new(&place, &project);
    let out = place.0.join("out");
    client.send(start("s", json!("max"), false, Some(&out)));
    while !out.join("report.json").exists() {
        std::thread::sleep(Duration::from_millis(10));
    }
    client.ended();
    let texts = client.of_kind("text");
    let skipped: u64 = texts.iter().map(|t| t["skipped"].as_u64().unwrap()).sum();
    let recorded: usize = of_kind(&records(&out), "part").map(|p| p["text"].as_array().map_or(0, Vec::len)).sum();
    assert_eq!(texts.len() as u64 + skipped, recorded as u64);
    assert!(skipped > 0 && recorded >= 4000, "{skipped} of {recorded}");
    assert!(client.events.iter().all(|e| e.as_object().unwrap().len() == 1));
    let plain = place.recorded(&project, "plain", &[], 0);
    assert!(bytes(&plain) == bytes(&out), "a client that does not read changes nothing");
}
