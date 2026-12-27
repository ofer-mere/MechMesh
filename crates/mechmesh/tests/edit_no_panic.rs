//! No input makes `edit` or `new` end with a panic: the exit code is 0, 1 or 2, and on 1 and 2 no file has changed.
//!
//! The made-up inputs come from a written seed, so each run tries the same ones.

mod edit_help;

use edit_help::{program, run, said, walk_file, work};
use serde_json::{Value as Json, json};
use std::fs;
use std::path::{Path, PathBuf};

/// Small and good enough for choices: xorshift.
struct Luck(u64);

impl Luck {
    fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % most as u64) as usize
    }

    fn of<'t, T>(&mut self, all: &'t [T]) -> &'t T {
        &all[self.below(all.len())]
    }
}

struct Try {
    folder: PathBuf,
    project: String,
    layout: String,
}

impl Try {
    fn new(name: &str) -> Try {
        let folder = work(name);
        let project = walk_file("05-connected.yaml");
        let layout = "format: 1\nkind: layout\n\ncomponents:\n  gps: { at: [1, 2] }\n".to_string();
        let new = Try { folder, project, layout };
        new.write();
        new
    }

    fn write(&self) {
        fs::write(self.folder.join("project.yaml"), &self.project).unwrap();
        fs::write(self.folder.join("project.layout.yaml"), &self.layout).unwrap();
    }

    /// `input` goes into a file, and `words` name it. Returns the exit code.
    fn give(&self, words: &[&str], input: &str) -> i32 {
        fs::write(self.folder.join("input.json"), input).unwrap();
        let output = program(&self.folder, words).output().unwrap();
        let code = output.status.code();
        assert!(matches!(code, Some(0..=2)), "{words:?} with {input}: {}", said(&output));
        let is_same = fs::read_to_string(self.folder.join("project.yaml")).unwrap() == self.project
            && fs::read_to_string(self.folder.join("project.layout.yaml")).ok().as_ref() == Some(&self.layout);
        assert!(is_same || code == Some(0), "{words:?} with {input}: a file has changed. {}", said(&output));
        assert!(!self.folder.join("project.yaml.mechmesh-new").exists(), "{words:?} with {input}: a lock is left");
        if !is_same {
            self.write();
        }
        code.unwrap()
    }
}

const TAKE_BACK: [&str; 4] = ["edit", ".", "take-back", "input.json"];
const REQUEST: [&str; 4] = ["edit", ".", "--request", "input.json"];

#[test]
fn json_that_is_no_answer() {
    let folder = Try::new("no-panic-files");
    for input in ["[1]", "5", "\"x\"", "true", "{\"ok\":[1]}", "{\"ok\":5}", "null", "{}", "", "{", "{\"ok\":{\"patch\":7}}", "{\"ok\":{\"patch\":[]}}"] {
        assert_eq!(folder.give(&TAKE_BACK, input), 2, "{input}");
        assert_eq!(folder.give(&REQUEST, input), 2, "{input}");
    }
}

/// Any JSON, a few steps deep. Some words of the forms are in it, so that not all of it ends at the first look.
fn any(luck: &mut Luck, deep: usize) -> Json {
    const WORDS: [&str; 16] = ["ok", "patch", "form", "files", "ops", "take_back", "patch-1", "edit-1", "file", "before", "after", "splices", "project.yaml", "at", "", "\u{0}é"];
    match luck.below(if deep == 0 { 5 } else { 8 }) {
        0 => Json::Null,
        1 => json!(luck.below(2) == 0),
        2 => json!(luck.of(&[0i64, -1, 1, i64::MAX, i64::MIN])),
        3 => json!(1e300),
        4 => json!(luck.of(&WORDS)),
        5 => (0..luck.below(4)).map(|_| any(luck, deep - 1)).collect(),
        _ => Json::Object((0..luck.below(5)).map(|_| (luck.of(&WORDS).to_string(), any(luck, deep - 1))).collect()),
    }
}

/// Change one place somewhere in good JSON: another value, a value from elsewhere, or nothing there.
fn spoil(luck: &mut Luck, good: &mut Json, others: &[Json]) {
    let go_on = luck.below(6) != 0;
    match good {
        Json::Object(map) if !map.is_empty() && go_on => {
            let key = map.keys().nth(luck.below(map.len())).unwrap().clone();
            if luck.below(12) == 0 { drop(map.remove(&key)) } else { spoil(luck, &mut map[&key], others) }
        }
        Json::Array(list) if !list.is_empty() && go_on => {
            let n = luck.below(list.len());
            if luck.below(12) == 0 { drop(list.remove(n)) } else { spoil(luck, &mut list[n], others) }
        }
        _ => *good = if luck.below(4) == 0 { any(luck, 1) } else { luck.of(others).clone() },
    }
}

#[test]
fn made_up_json() {
    let folder = Try::new("no-panic-luck");
    let mut luck = Luck(0x6d65_6368);
    for _ in 0..150 {
        let input = any(&mut luck, 4).to_string();
        folder.give(&TAKE_BACK, &input);
        folder.give(&REQUEST, &input);
    }
}

#[test]
fn good_requests_with_something_wrong_in_them() {
    let folder = Try::new("no-panic-spoiled");
    let on = |kind: &str, path: &str| json!({ "kind": kind, "path": path });
    let good = [
        json!({ "add-part": { "type": "lib/gps-receiver", "name": "other", "body": "robot" } }),
        json!({ "add-body": { "name": "base" } }),
        json!({ "connect": { "ports": [on("port", "gps.uart"), on("port", "computer.uart0")], "type": "lib/serial-cable", "sides": ["a", "b"] } }),
        json!({ "connect": { "port": on("port", "gps.uart"), "link": on("link", "gps_computer") } }),
        json!({ "replug": { "link": on("link", "gps_computer"), "from": on("port", "gps.uart"), "to": on("port", "computer.uart0") } }),
        json!({ "disconnect": { "port": on("port", "gps.uart"), "link": on("link", "gps_computer") } }),
        json!({ "remove": { "things": [on("part", "gps"), on("link", "gps_computer")], "with_uses": true } }),
        json!({ "rename": { "on": on("part", "gps"), "name": "sky" } }),
        json!({ "set": { "on": on("part", "gps"), "key": ["count"], "typed": "3" } }),
        json!({ "set": { "on": on("link", "gps_computer"), "key": ["type"], "typed": "lib/can-bus" } }),
        json!({ "unset": { "on": on("project", ""), "key": ["world", "seed"] } }),
        json!({ "place": { "places": [{ "on": on("part", "gps"), "at": [1, 2.5] }] } }),
        json!({ "place": { "forget": true } }),
    ];
    let others = [
        json!(""),
        json!("project"),
        json!("part"),
        json!("port"),
        json!("link"),
        json!("body"),
        json!("gps"),
        json!("gps.uart"),
        json!("gps_computer"),
        json!("."),
        json!("/"),
        json!("a/b/c.d"),
        json!("links"),
        json!("components"),
        json!("bodies"),
        json!("type"),
        json!("ports"),
        json!("[1, 2"),
        json!("é.é"),
        json!([]),
        json!([""]),
        json!(["world"]),
        json!(["components", "gps"]),
        json!("100000000000000000"),
        json!(-1),
    ];
    // The number is refused only at the end, and the second operation must not count so far.
    let far = json!([{ "set": { "on": on("part", "gps"), "key": ["count"], "typed": "99999999999999" } }, { "remove": { "things": [on("part", "gps")] } }]);
    folder.give(&REQUEST, &json!({ "form": "edit-1", "ops": far }).to_string());
    let mut luck = Luck(0x726f_626f);
    let mut done = [0; 3];
    for _ in 0..400 {
        let mut ops: Vec<Json> = (0..1 + luck.below(3)).map(|_| luck.of(&good).clone()).collect();
        let n = luck.below(ops.len());
        spoil(&mut luck, &mut ops[n], &others);
        done[folder.give(&REQUEST, &json!({ "form": "edit-1", "ops": ops }).to_string()) as usize] += 1;
    }
    assert!(done.iter().all(|count| *count > 10), "the test tries too little: {done:?}");
}

#[test]
fn a_good_answer_with_something_wrong_in_it() {
    let folder = Try::new("no-panic-answers");
    let output = run(&folder.folder, &["edit", ".", "--json", "remove", "gps", "--with-uses"]);
    let good: Json = serde_json::from_slice(&output.stdout).unwrap();
    let after = fs::read_to_string(folder.folder.join("project.yaml")).unwrap();
    let after_layout = fs::read_to_string(folder.folder.join("project.layout.yaml")).unwrap();
    let now = Try { folder: folder.folder.clone(), project: after, layout: after_layout };
    now.write();
    let good = json!({ "ok": { "patch": good["ok"]["patch"] } });
    assert_eq!(now.give(&TAKE_BACK, &good.to_string()), 0);
    let others = [json!(0), json!(1), json!(1_000_000), json!(-1), json!(""), json!("é"), Json::Null, json!([]), json!("project.yaml"), json!("../project.yaml")];
    let mut luck = Luck(0x7461_6b65);
    for _ in 0..200 {
        let mut answer = good.clone();
        spoil(&mut luck, &mut answer, &others);
        now.give(&TAKE_BACK, &answer.to_string());
    }
}

/// Words that a person can type, also strange ones.
#[test]
fn strange_words() {
    let folder = Try::new("no-panic-words");
    let all: [&[&str]; 26] = [
        &["set", "gps.", "a", "b"],
        &["set", ".", "a", "b"],
        &["set", "/", "a", "b"],
        &["set", "", "", ""],
        &["set", ":", "a", "b"],
        &["set", "part:", "type", "x"],
        &["set", "project", "components", "{}"],
        &["set", "gps.é", "é", "é"],
        &["set", "gps", "count", "99999999999999999999999999999999999999999999"],
        &["set", "gps", "count", "-1"],
        &["unset", "", ""],
        &["unset", "project", ""],
        &["unset", "gps", "é"],
        &["unset", "port:", "x"],
        &["rename", "", ""],
        &["rename", "gps", ""],
        &["rename", "gps", "é"],
        &["remove", ""],
        &["remove", "gps", "gps", "--with-uses"],
        &["remove", "project:"],
        &["connect", ".", "."],
        &["connect", "", ""],
        &["replug", "", "", ""],
        &["disconnect", "", ""],
        &["place", "", "0", "0"],
        &["place", "gps", "1e999", "nan"],
    ];
    for words in all {
        let words: Vec<&str> = ["edit", "."].iter().chain(words).copied().collect();
        folder.give(&words, "");
    }
    let new = work("no-panic-new");
    for words in
        [&["new", ""][..], &["new", "."], &["new", "é"], &["new", "a\u{1}b"], &["new", ".."], &["new", "/"], &["new", "x", "--name", ""], &["new", "x", "--name", "\u{2028}"]]
    {
        let output = run(Path::new(&new), words);
        assert!(matches!(output.status.code(), Some(0..=2)), "{words:?}: {}", said(&output));
        let _ = fs::remove_file(new.join("project.yaml"));
    }
}
