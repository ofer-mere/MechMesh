//! A client of `mechmesh engine` for the tests. It speaks lines, as the desktop app does.
#![allow(dead_code, reason = "each test file uses its own part of this")]

use crate::run_support::*;
use serde_json::{Value as Json, json};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// Far longer than anything here takes. It only ends a test that hangs.
const PATIENCE: Duration = Duration::from_secs(120);

pub struct Client {
    pub engine: Child,
    to: Option<ChildStdin>,
    /// Set until somebody reads.
    from: Option<ChildStdout>,
    lines: Option<Receiver<Json>>,
    next: u64,
    /// Every event so far, in its order, without the word `event`.
    pub events: Vec<Json>,
}

impl Client {
    /// Nobody reads what the engine says until the first answer is asked for.
    pub fn new(place: &Place, project: &Path) -> Client {
        Client::with(place, project, &repository().join("library"))
    }

    pub fn with(place: &Place, project: &Path, core: &Path) -> Client {
        let mut command = place.command("engine");
        command.arg(project).arg("--core").arg(core);
        Client::of(command)
    }

    pub fn of(mut command: std::process::Command) -> Client {
        let mut engine = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let (to, from) = (engine.stdin.take(), engine.stdout.take());
        Client { engine, to, from, lines: None, next: 1, events: vec![] }
    }

    pub fn raw(&mut self, bytes: &[u8]) {
        self.to.as_mut().unwrap().write_all(bytes).unwrap();
    }

    /// Sends a call and gives its id.
    pub fn send(&mut self, call: Json) -> u64 {
        let id = self.next;
        self.next += 1;
        self.raw(format!("{}\n", json!({ "id": id, "call": call })).as_bytes());
        id
    }

    fn read(&mut self) {
        if let Some(from) = self.from.take() {
            let (put, lines) = channel();
            self.lines = Some(lines);
            std::thread::spawn(move || {
                for line in BufReader::new(from).lines().map_while(Result::ok) {
                    // Nothing but lines of the interface may come here
                    let line = serde_json::from_str(&line).unwrap_or_else(|e| json!({ "no line of the interface": line, "why": e.to_string() }));
                    if put.send(line).is_err() {
                        return;
                    }
                }
            });
        }
    }

    /// The next line. None: the engine has closed its output.
    fn line(&mut self) -> Option<Json> {
        self.read();
        let line = match self.lines.as_ref().unwrap().recv_timeout(PATIENCE) {
            Ok(line) => line,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return None,
            Err(e) => panic!("{e}. The last event: {:?}", self.events.last()),
        };
        if let Some(event) = line.get("event") {
            self.events.push(event.clone());
        } else {
            assert!(line.get("ok").is_some() != line.get("error").is_some() && line.get("id").is_some(), "{line}");
        }
        Some(line)
    }

    /// The next answer, whole.
    pub fn answer(&mut self) -> Json {
        loop {
            let line = self.line().expect("the engine ended");
            if line.get("event").is_none() {
                return line;
            }
        }
    }

    pub fn call(&mut self, call: Json) -> Json {
        let id = self.send(call.clone());
        let answer = self.answer();
        assert_eq!(answer["id"], json!(id), "{answer}");
        answer
    }

    pub fn ok(&mut self, call: Json) -> Json {
        let answer = self.call(call.clone());
        answer.get("ok").unwrap_or_else(|| panic!("{call}: {answer}")).clone()
    }

    /// The code of the error.
    pub fn error(&mut self, call: Json) -> String {
        let answer = self.call(call.clone());
        let error = answer.get("error").unwrap_or_else(|| panic!("{call}: {answer}"));
        assert!(!error["text"].as_str().unwrap().is_empty());
        error["code"].as_str().unwrap().to_string()
    }

    /// Reads until this holds for an event, also for one that came before.
    pub fn until(&mut self, mut holds: impl FnMut(&Json) -> bool) -> Json {
        let mut seen = 0;
        loop {
            while let Some(event) = self.events.get(seen) {
                if holds(event) {
                    return event.clone();
                }
                seen += 1;
            }
            self.line().expect("the engine ended");
        }
    }

    /// The last state of the run.
    pub fn ended(&mut self) -> Json {
        self.until(|event| event["state"]["phase"] == "ended")["state"].clone()
    }

    /// Everything of one kind that came so far.
    pub fn of_kind(&self, kind: &str) -> Vec<Json> {
        self.events.iter().filter_map(|event| event.get(kind).cloned()).collect()
    }

    /// Closes the input, reads what is left, and gives the exit code and how long that took.
    pub fn close(mut self) -> (Option<i32>, Duration, Vec<Json>) {
        drop(self.to.take());
        let began = Instant::now();
        while self.line().is_some() {}
        (self.engine.wait().unwrap().code(), began.elapsed(), std::mem::take(&mut self.events))
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.engine.kill();
        let _ = self.engine.wait();
    }
}

/// Waits until the run is over, without reading a line of what the engine says.
pub fn wait_for_the_report(out: &Path) {
    let began = Instant::now();
    while !out.join("report.json").exists() {
        assert!(began.elapsed() < PATIENCE, "the run waits for its client");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A start of the whole length of a scenario.
pub fn start(scenario: &str, speed: Json, paused: bool, out: Option<&Path>) -> Json {
    let mut start = json!({ "scenario": scenario, "speed": speed, "paused": paused });
    if let Some(out) = out {
        start["out"] = json!(out);
    }
    json!({ "start": start })
}

pub fn state() -> Json {
    json!({ "state": {} })
}

/// A sensor that sends 1000 short lines in a second, for a minute: more than any client wants to see.
pub fn busy(place: &Place) -> std::path::PathBuf {
    place.write(
        "busy/project.yaml",
        &format!(
            "{HEAD}libraries: {{ lib: core }}\ncomponents:\n  sensor: {{ type: lib/line-sensor, settings: {{ rate: 1000Hz, line: x }}, ports: {{ uart: {{ baud: 115200 }} }} }}\n  reader: {{ type: lib/line-reader, ports: {{ uart: {{ baud: 115200 }} }} }}\nlinks: {{ cable: {{ cable: lib/serial-cable, ports: [sensor.uart, reader.uart] }} }}\nscenarios: {{ minute: {{ duration: 60s }} }}\n"
        ),
    );
    place.0.join("busy")
}
