//! The written form of messages and records: the samples of `proto/samples/m1` read and written by Rust.
//! `proto/samples/check.mjs` checks the same files against the schemas.

use mm_contract::*;
use mm_types::{Count, Time};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

/// Of milestone 1 or 3: `m1`, `m3`.
fn samples(of: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../proto/samples").join(of)
}

/// Name and text of every file in a folder of samples.
fn files(of: &str, folder: &str) -> Vec<(String, String)> {
    let mut out: Vec<_> = fs::read_dir(samples(of).join(folder))
        .unwrap()
        .map(|e| e.unwrap().path())
        .map(|p| (format!("{folder}/{}", p.file_name().unwrap().to_str().unwrap()), fs::read_to_string(&p).unwrap()))
        .collect();
    out.sort();
    out
}

/// Reads one text in both ways that serde_json has: directly, and through a `Value`. What the direct way accepts, the
/// other accepts too, with the same result. It may accept more: a `Value` has already dropped a name that is given twice.
fn read<T: DeserializeOwned + PartialEq + std::fmt::Debug>(text: &str) -> Result<T, String> {
    let direct = serde_json::from_str::<T>(text).map_err(|e| e.to_string());
    if let Ok(a) = &direct {
        let through_value = serde_json::from_str::<serde_json::Value>(text).and_then(serde_json::from_value::<T>);
        assert_eq!(Some(a), through_value.as_ref().ok(), "{text}: {through_value:?}");
    }
    direct
}

/// For each bad sample a word of the message of the schema, and one of the message of Rust. So a sample that is refused
/// for another reason than the one in its name is found.
fn reasons(of: &str) -> BTreeMap<String, Vec<String>> {
    serde_json::from_str(&fs::read_to_string(samples(of).join("reasons.json")).unwrap()).unwrap()
}

/// Every good sample is read, and written again as the same data. Every bad one is refused for its reason. Returns the
/// kinds seen.
fn check<T: DeserializeOwned + Serialize + PartialEq + std::fmt::Debug>(of: &str, root: &str) -> BTreeSet<String> {
    let (mut kinds, mut wrong) = (BTreeSet::new(), vec![]);
    for (name, text) in files(of, &format!("{root}/good")) {
        let message: T = match read(&text) {
            Ok(message) => message,
            Err(why) => {
                wrong.push(format!("{name} is refused: {why}"));
                continue;
            }
        };
        let as_data: serde_json::Value = serde_json::from_str(&text).unwrap();
        let written = serde_json::to_string(&message).unwrap();
        assert_eq!(serde_json::from_str::<serde_json::Value>(&written).unwrap(), as_data, "{name}");
        assert_eq!(read::<T>(&written).as_ref(), Ok(&message), "{name}");
        kinds.extend(as_data.as_object().unwrap().keys().cloned());
    }
    let reasons = reasons(of);
    for (name, text) in files(of, &format!("{root}/bad")) {
        match (read::<T>(&text), reasons.get(&name).and_then(|r| r.get(1))) {
            (Ok(_), _) => wrong.push(format!("{name} is accepted")),
            (Err(why), None) => wrong.push(format!("{name} has no word for Rust in reasons.json: {why}")),
            (Err(why), Some(word)) if !why.contains(word.as_str()) => wrong.push(format!("{name}: {word:?} is not in: {why}")),
            _ => {}
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    kinds
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| n.to_string()).collect()
}

#[test]
fn samples_of_the_contract() {
    assert_eq!(check::<ToPart>("m1", "contract/to-part"), set(&["start", "advance", "stop"]));
}

#[test]
fn samples_of_the_answers() {
    assert_eq!(check::<FromPart>("m1", "contract/from-part"), set(&["done", "refuse", "stopped"]));
}

#[test]
fn samples_of_the_recording() {
    assert_eq!(check::<Record>("m1", "recording/record-line"), set(&["run", "rx", "tie", "part", "life", "no_link", "tx", "end"]));
}

#[test]
fn samples_of_milestone_3() {
    assert_eq!(check::<ToPart>("m3", "contract/to-part"), set(&["start", "advance"]));
    assert_eq!(check::<FromPart>("m3", "contract/from-part"), set(&["done"]));
    assert_eq!(check::<Numbered<ToPart>>("m3", "contract/to-part-line"), set(&["turn", "message"]));
    assert_eq!(check::<Numbered<FromPart>>("m3", "contract/from-part-line"), set(&["turn", "message"]));
    let lines = check::<Record>("m3", "recording/record-line");
    assert_eq!(lines, set(&["run", "asked", "event", "rx", "report", "drop", "life", "no_link", "tx", "test", "end"]));
}

/// The trap of design 2.1. This workspace builds serde_json with `arbitrary_precision`, and then three of serde's enum
/// forms cannot read a floating number. If this test fails one day, the rule "default form only" may be looked at again.
#[test]
fn only_the_default_form_of_an_enum_can_be_trusted() {
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case", deny_unknown_fields)]
    enum Default {
        Advance { x: f64, t: u64 },
    }
    #[derive(Debug, Deserialize)]
    #[serde(tag = "m", rename_all = "snake_case")]
    #[allow(dead_code)]
    enum Tagged {
        Advance { x: f64 },
    }
    #[derive(Debug, Deserialize)]
    #[serde(tag = "m", content = "c", rename_all = "snake_case")]
    #[allow(dead_code)]
    enum Content {
        Advance { x: f64 },
    }
    #[derive(Debug, Deserialize)]
    #[serde(untagged)]
    #[allow(dead_code)]
    enum Untagged {
        Advance { x: f64 },
    }
    #[derive(Debug, Deserialize)]
    #[allow(dead_code)]
    struct Flat {
        #[serde(flatten)]
        inner: Inner,
    }
    #[derive(Debug, Deserialize)]
    #[allow(dead_code)]
    struct Inner {
        x: f64,
    }
    let good: Default = serde_json::from_str(r#"{"advance": {"x": 0.5, "t": 9007199254740993}}"#).unwrap();
    assert_eq!(good, Default::Advance { x: 0.5, t: 9007199254740993 });
    let trap = "expected f64";
    assert!(serde_json::from_str::<Tagged>(r#"{"m": "advance", "x": 0.5}"#).unwrap_err().to_string().contains(trap));
    assert!(serde_json::from_str::<Flat>(r#"{"x": 0.5}"#).unwrap_err().to_string().contains(trap));
    assert!(serde_json::from_str::<Untagged>(r#"{"x": 0.5}"#).is_err());
    assert!(serde_json::from_str::<Content>(r#"{"m": "advance", "c": {"x": 0.5}}"#).is_ok());
    assert!(serde_json::from_str::<Content>(r#"{"c": {"x": 0.5}, "m": "advance"}"#).unwrap_err().to_string().contains(trap));
    // Unknown fields and fields given twice
    assert!(serde_json::from_str::<Default>(r#"{"advance": {"x": 0.5, "t": 1, "u": 1}}"#).is_err());
    assert!(serde_json::from_str::<Default>(r#"{"advance": {"x": 0.5, "t": 1, "t": 1}}"#).is_err());
}

/// A schema cannot see this: JSON readers keep the last one without a word.
#[test]
fn a_name_given_twice_is_refused() {
    let done = |more: &str| format!(r#"{{"done": {{"part": 0, "sent": [], "next": "only_on_arrival", "outputs": [], "text": [], "notes": []{more}}}}}"#);
    assert!(read::<FromPart>(&done("")).is_ok());
    assert!(read::<FromPart>(&done(r#", "part": 0"#)).unwrap_err().contains("duplicate field"));
    let advance = |echo: &str| format!(r#"{{"advance": {{"part": 0, "time_ns": 5, "arrivals": [], "until_ns": 6, "echo": {{{echo}}}}}}}"#);
    assert!(read::<ToPart>(&advance(r#""a": 1, "b": 1"#)).is_ok());
    assert!(read::<ToPart>(&advance(r#""a": 1, "a": 2"#)).unwrap_err().contains("\"a\" is given twice"));
    // Also in the forms that are checked as a whole after reading
    let start = |line: &str| {
        format!(
            r#"{{"start": {{"contract": 1, "part": 0, "at_ns": 0, "life": 0, "name": "a", "behaviour": "b", "seed": "1", "settings": {{}}, "ports": {{"p": {{"class": "uart", "connected": true,
            "line": {{"serial": {{"baud": 9600, "data_bits": 8, "parity": "none", "half_stop_bits": 2, "longest_piece_ns": 1{line}}}}}}}}}, "messages": {{}}, "start_offset_ns": 0, "until_ns": 1, "echo": {{}}}}}}"#
        )
    };
    assert!(read::<ToPart>(&start("")).is_ok());
    assert!(read::<ToPart>(&start(r#", "baud": 1"#)).unwrap_err().contains("duplicate field"));
    let life = |more: &str| format!(r#"{{"life": {{"time_ns": 5, "name": "a", "what": "refused"{more}}}}}"#);
    assert!(read::<Record>(&life("")).is_ok());
    assert!(read::<Record>(&life(r#", "what": "refused""#)).unwrap_err().contains("duplicate field"));
    let end = |more: &str| format!(r#"{{"end": {{"time_ns": 5, "verdict": "passed", "links": {{}}{more}}}}}"#);
    assert!(read::<Record>(&end("")).is_ok());
    assert!(read::<Record>(&end(r#", "verdict": "passed""#)).unwrap_err().contains("duplicate field"));
    assert!(read::<Record>(&end(r#", "no_link": {"a.p": 1, "a.p": 2}"#)).unwrap_err().contains("given twice"));
    let part = r#"{"part": {"time_ns": 5, "name": "x", "outputs": {"n": {"whole": 1}, "n": {"whole": 2}}}}"#;
    assert!(read::<Record>(part).unwrap_err().contains("given twice"));
}

/// JSON Schema calls 5.0 a whole number. Rust does not, and the other side must write digits only.
#[test]
fn whole_numbers_are_written_with_digits_only() {
    let stopped = |n: &str| format!(r#"{{"stopped": {{"part": {n}}}}}"#);
    assert!(read::<FromPart>(&stopped("5")).is_ok());
    for bad in ["5.0", "5e0", "-1", "4294967296", "\"5\"", "null"] {
        assert!(read::<FromPart>(&stopped(bad)).is_err(), "{bad}");
    }
}

#[derive(Deserialize)]
struct Numbers {
    written: Vec<Written>,
    read: Vec<Read>,
    refused_by_form: Vec<String>,
    refused_as_not_finite: Vec<String>,
}
#[derive(Deserialize)]
struct Written {
    text: String,
    bits: String,
}
#[derive(Deserialize)]
struct Read {
    text: String,
    written: String,
}

#[test]
fn floating_numbers_come_back_bit_for_bit() {
    let numbers: Numbers = serde_json::from_str(&fs::read_to_string(samples("m1").join("numbers.json")).unwrap()).unwrap();
    let there_and_back = |text: &str| -> Result<(String, u64), String> {
        let value: Value = read(&serde_json::json!({ "number": text }).to_string())?;
        let Value::Number(n) = value else { panic!("{text}") };
        let written = serde_json::to_value(Value::Number(n)).unwrap()["number"].as_str().unwrap().to_string();
        Ok((written, n.get().to_bits()))
    };
    for n in &numbers.written {
        assert_eq!(there_and_back(&n.text), Ok((n.text.clone(), u64::from_str_radix(&n.bits, 16).unwrap())), "{}", n.text);
    }
    for n in &numbers.read {
        assert_eq!(there_and_back(&n.text), there_and_back(&n.written), "{}", n.text);
        assert_eq!(there_and_back(&n.text).unwrap().0, n.written);
    }
    for bad in numbers.refused_by_form.iter().chain(&numbers.refused_as_not_finite) {
        assert!(there_and_back(bad).unwrap_err().contains("is not a finite number"), "{bad:?}");
    }
    assert_eq!(there_and_back(&format!("{:?}", 0.1 + 0.2)).unwrap().1, (0.1f64 + 0.2).to_bits());
    assert_ne!(Value::try_from(0.0), Value::try_from(-0.0));
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(Value::try_from(bad).is_err());
    }
}

#[test]
fn an_exact_decimal_is_never_rounded() {
    assert!(read::<Value>(r#"{"decimal": "0.1234567890123456789012345678"}"#).is_ok());
    assert!(read::<Value>(r#"{"decimal": "0.12345678901234567890123456789"}"#).unwrap_err().contains("too many digits"));
    assert_eq!(serde_json::to_string(&read::<Value>(r#"{"decimal": "0.050"}"#).unwrap()).unwrap(), r#"{"decimal":"0.05"}"#);
}

#[test]
fn whole_numbers_stop_at_2_to_the_53() {
    let limit = 1i64 << 53;
    assert!(Value::try_from(limit).is_ok() && Value::try_from(-limit).is_ok());
    for bad in [limit + 1, -limit - 1, i64::MIN] {
        assert!(Value::try_from(bad).unwrap_err().to_string().contains("beyond 9007199254740992"));
        assert!(read::<Value>(&format!(r#"{{"whole": {bad}}}"#)).is_err());
    }
}

#[test]
fn how_a_part_crashed_is_one_word() {
    for (word, kind) in [("panic", CrashKind::Panic), ("ended", CrashKind::Ended), ("broke-contract", CrashKind::BrokeContract)] {
        assert_eq!(CrashKind::try_from(word.to_string()), Ok(kind.clone()));
        assert_eq!(kind.to_string(), word);
    }
    assert!(matches!(CrashKind::try_from("My_Error2".to_string()), Ok(CrashKind::Exception(n)) if n.as_str() == "My_Error2"));
    assert!(CrashKind::try_from("A".repeat(64)).is_ok());
    for bad in ["", "no-answer", "a b", "\u{e4}", "a\n", "a.b", &"A".repeat(65)] {
        assert!(CrashKind::try_from(bad.to_string()).is_err(), "{bad:?}");
    }
    // The words of the other cases cannot be the name of an exception: a recording that is read again would differ
    assert!(ExceptionName::try_from("panic".to_string()).is_err());
}

/// The pairs that the Python helper is tested with. This pins them, and shows that each kind can be read.
#[test]
fn names_of_classes_become_kinds() {
    #[derive(Deserialize)]
    struct Pair {
        class: String,
        kind: String,
    }
    let pairs: Vec<Pair> = serde_json::from_str(&fs::read_to_string(samples("m1").join("exception-names.json")).unwrap()).unwrap();
    let long = "E".repeat(63);
    let expected = [
        ("ValueError".to_string(), "ValueError".to_string()),
        ("my.Error-2".into(), "my_Error_2".into()),
        // One character, not one byte: each of these letters is two bytes
        ("Gr\u{f6}\u{df}e_Error".into(), "Gr__e_Error".into()),
        // First replaced, then cut
        (format!("{long}\u{df}xyz"), format!("{long}_")),
        // Two names that a class may have, but that mean something else in this contract
        ("panic".into(), "panic_".into()),
        ("ended".into(), "ended_".into()),
    ];
    assert_eq!(pairs.iter().map(|p| (p.class.clone(), p.kind.clone())).collect::<Vec<_>>(), expected);
    for p in pairs {
        assert!(matches!(CrashKind::try_from(p.kind.clone()), Ok(CrashKind::Exception(n)) if n.as_str() == p.kind));
        let unchanged = matches!(CrashKind::try_from(p.class.clone()), Ok(CrashKind::Exception(_)));
        assert_eq!(unchanged, p.class == p.kind, "{}", p.class);
    }
}

/// The recording of the same data is the same text, whatever the order in which it was put together.
#[test]
fn maps_are_written_with_sorted_names() {
    let mut record = PartRecord::new(Time::ZERO, "a");
    for name in ["c", "a", "b2", "b10"] {
        record.outputs.insert(name.into(), Value::from(true));
    }
    let text = serde_json::to_string(&Record::Part(record)).unwrap();
    assert_eq!(text, r#"{"part":{"time_ns":0,"name":"a","outputs":{"a":{"switch":true},"b10":{"switch":true},"b2":{"switch":true},"c":{"switch":true}}}}"#);
}

#[test]
fn a_serial_port_has_possible_settings() {
    let line = |baud, data, stop| SerialLine::new(baud, data, Parity::None, stop, Count::from(1));
    assert_eq!(line(9600, 8, 3).unwrap().half_bits().get(), 21);
    assert!(line(1_000_000_000, 8, 2).is_ok());
    for bad in [0, 1_000_000_001, u64::MAX] {
        let said = line(bad, 8, 2).unwrap_err().to_string();
        assert!(said.contains(&format!("{bad} bit/s cannot be simulated")), "{said}");
    }
    assert_eq!(line(9600, 4, 2), Err(BadLine::DataBits(4)));
    assert!(line(9600, 8, 1).unwrap_err().to_string().contains("not 0.5"));
}
