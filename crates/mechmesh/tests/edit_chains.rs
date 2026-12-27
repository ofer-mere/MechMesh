//! Long chains of edits by chance, from a written seed; then all undone, then all done again. Equal at both ends, byte
//! for byte. `MECHMESH_CHAINS=1000` tries as many as the design asks for.

mod edit_help;

use edit_help::{Files, as_json, ask, ops, projects, undo};
use mm_check::Checker;
use serde_json::{Value as Json, json};
use std::path::Path;

const LENGTH: usize = 20;

/// Numbers by chance from a seed (splitmix64, public domain).
struct Luck(u64);

impl Luck {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, count: usize) -> usize {
        (self.next() % count.max(1) as u64) as usize
    }

    fn one<'t>(&mut self, of: &'t [Json]) -> Option<&'t Json> {
        if of.is_empty() { None } else { Some(&of[self.below(of.len())]) }
    }
}

const TYPES: [&str; 6] = ["lib/gps-receiver", "lib/linux-computer", "lib/battery", "lib/can-motor-drive", "lib/ethernet-switch", "lib/nothing"];
const TYPED: [&str; 8] = ["115200", "9600", "true", "5V", "a text # with: marks", "0m, 1m, 2m", "robot", "\u{fc}ber \"all\""];

/// One operation that the project may take or refuse.
fn operation(luck: &mut Luck, view: &Json, n: usize) -> Option<Json> {
    let things = view["values"]["things"].as_array()?;
    let of = |kind: &str| things.iter().map(|one| one["on"].clone()).filter(|on| on["kind"] == kind).collect::<Vec<_>>();
    let (ports, links) = (of("port"), of("link"));
    let named: Vec<Json> = ["part", "link", "body"].into_iter().flat_map(of).collect();
    let name = format!("n{n}");
    Some(match luck.below(12) {
        0 | 1 => json!({ "add-part": { "type": TYPES[luck.below(TYPES.len())] } }),
        2 => json!({ "add-body": { "name": name } }),
        3 | 4 => json!({ "connect": { "ports": [luck.one(&ports)?, luck.one(&ports)?] } }),
        5 => json!({ "connect": { "port": luck.one(&ports)?, "link": luck.one(&links)? } }),
        6 => json!({ "rename": { "on": luck.one(&named)?, "name": name } }),
        7 => json!({ "remove": { "things": [luck.one(&named)?], "with_uses": luck.below(4) > 0 } }),
        8 => json!({ "place": { "places": [{ "on": luck.one(&named)?, "at": [luck.below(900), luck.below(900)] }] } }),
        9 => {
            let link = luck.one(view["view"]["links"].as_array()?)?;
            let end = luck.one(link["ends"].as_array()?)?;
            let port = json!({ "kind": "port", "path": format!("{}.{}", end["part"].as_str()?, end["port"].as_str()?) });
            let on = json!({ "kind": "link", "path": link["path"] });
            if luck.below(2) == 0 { json!({ "disconnect": { "port": port, "link": on } }) } else { json!({ "replug": { "link": on, "from": port, "to": luck.one(&ports)? } }) }
        }
        what => {
            let one = luck.one(things)?;
            let value = luck.one(one["values"].as_array()?)?;
            if what == 10 {
                json!({ "set": { "on": one["on"], "key": value["key"], "typed": TYPED[luck.below(TYPED.len())] } })
            } else {
                json!({ "unset": { "on": one["on"], "key": value["key"] } })
            }
        }
    })
}

/// Returns how many edits were done.
fn chain(checker: &mut Checker, file: &Path, seed: u64) -> usize {
    let mut luck = Luck(seed);
    let first = Files::read(file);
    let mut view = as_json(&checker.view(file).unwrap());
    let mut answers = Vec::new();
    let mut n = 0;
    let mut tries = 0;
    while answers.len() < LENGTH && tries < 40 * LENGTH {
        (n, tries) = (n + 1, tries + 1);
        let Some(op) = operation(&mut luck, &view, n) else { continue };
        let before = Files::read(file);
        match ask(checker, file, &ops(json!([op]))) {
            Ok(answer) => {
                view = as_json(&checker.view(file).unwrap());
                if answer["result"]["view"].is_object() {
                    // What the answer shows is what `mechmesh view` shows afterwards.
                    assert_eq!(answer["result"], view, "seed {seed}: {op}");
                }
                assert_eq!(view["view"]["readable"], true, "seed {seed}: {op}");
                answers.push(answer);
            }
            Err(_) => assert_eq!(Files::read(file), before, "seed {seed}: {op}"),
        }
    }
    let last = Files::read(file);
    let back: Vec<Json> = answers.iter().rev().map(|answer| ask(checker, file, &undo(answer)).unwrap_or_else(|error| panic!("seed {seed}: {error}"))).collect();
    assert_eq!(Files::read(file), first, "seed {seed}: undone");
    for answer in back.iter().rev() {
        ask(checker, file, &undo(answer)).unwrap_or_else(|error| panic!("seed {seed}: {error}"));
    }
    assert_eq!(Files::read(file), last, "seed {seed}: done again");
    first.write(file);
    answers.len()
}

#[test]
fn undone_and_done_again() {
    let chains: usize = std::env::var("MECHMESH_CHAINS").ok().and_then(|count| count.parse().ok()).unwrap_or(40);
    let all = projects("chains");
    let mut checker = edit_help::checker(all[0].file.parent().unwrap());
    let mut done = 0;
    for seed in 0..chains {
        done += chain(&mut checker, &all[seed % all.len()].file, seed as u64);
    }
    println!("{done} edits in {chains} chains");
    assert!(done > chains * LENGTH / 2);
}
