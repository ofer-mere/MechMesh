//! The strict reader against the reference reader, on 8,149 awkward YAML texts.
//!
//! `tests/data/strict_cases.jsonl` holds each text with what the reference reader
//! (the Python prototype, on PyYAML) made of it: the data, or why it refused.
//! This reader must:
//! - read the same data wherever both read,
//! - never read a text that the reference refuses,
//! - refuse more than the reference only for the reasons listed in `STRICTER`.

use mm_format::load;
use mm_types::Value;
use serde_json::Value as Json;

/// Reasons for which this reader refuses a text that the reference reads. Each is on purpose:
/// see `docs/checker/differences-from-the-reference.md`.
const STRICTER: [&str; 5] = [
    "text that starts with ':'",
    "text that starts with '?'",
    "has more digits than MechMesh can keep exactly",
    "not valid YAML: plain scalar cannot start with '-'",
    "not valid YAML: comments must be separated from other tokens",
];

fn same(value: &Value, reference: &Json) -> bool {
    match (value, reference) {
        (Value::Bool(a), Json::Bool(b)) => a == b,
        (Value::Text(a), Json::String(b)) => a == b,
        (Value::Int(_) | Value::Dec(_), Json::Number(n)) => {
            // the reference keeps decimal numbers as binary floats
            let ours: f64 = value.as_decimal().map(|d| d.to_string().parse().unwrap()).unwrap();
            n.to_string().parse::<f64>().is_ok_and(|theirs| ours == theirs)
        }
        (Value::List(a), Json::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Value::Map(a), Json::Object(b)) => a.len() == b.len() && a.iter().zip(b).all(|((ka, va), (kb, vb))| ka == kb && same(va, vb)),
        _ => false,
    }
}

#[test]
fn agrees_with_the_reference_reader() {
    let cases = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/strict_cases.jsonl")).unwrap();
    let (mut both_read, mut both_refuse, mut stricter) = (0, 0, 0);
    let mut wrong = Vec::new();
    for line in cases.lines() {
        let case: Json = serde_json::from_str(line).unwrap();
        let text = case["text"].as_str().unwrap();
        match (case.get("data"), load(text)) {
            (Some(data), Ok((ours, _))) if same(&ours, data) => both_read += 1,
            (Some(data), Ok((ours, _))) => wrong.push(format!("{text:?}: read {} but the reference read {data}", ours.show_quoted())),
            (None, Ok((ours, _))) => wrong.push(format!("{text:?}: read {} but the reference refuses it: {}", ours.show_quoted(), case["refused"][1])),
            (Some(_), Err(e)) if STRICTER.iter().any(|reason| e.message.contains(reason)) => stricter += 1,
            (Some(data), Err(e)) => wrong.push(format!("{text:?}: refused ({}) but the reference reads {data}", e.message)),
            (None, Err(_)) => both_refuse += 1,
        }
    }
    assert!(wrong.is_empty(), "{} cases differ from the reference:\n{}", wrong.len(), wrong[..wrong.len().min(20)].join("\n"));
    // the totals are written down so that a change of behaviour does not pass unnoticed
    assert_eq!((both_read, both_refuse, stricter), (4316, 3687, 146));
}

/// A comment changes nothing, also a comment with letters outside ASCII.
///
/// The parser counts characters and the reader looks into the text by bytes. An earlier version mixed the two,
/// so that after such a comment a tab or a question mark was looked for in the wrong place: of these same
/// texts, 161 then got another answer. Here every text gets the comment as a new first line. The answer must
/// be the same data with every line one further down, or the same refusal one line further down.
#[test]
fn a_comment_with_letters_outside_ascii_changes_nothing() {
    let cases = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/strict_cases.jsonl")).unwrap();
    let (mut read, mut refused) = (0, 0);
    let mut wrong = Vec::new();
    for line in cases.lines() {
        let case: Json = serde_json::from_str(line).unwrap();
        let text = case["text"].as_str().unwrap();
        let with = format!("# שלום 日本語 😀 é\n{text}");
        match (load(text), load(&with)) {
            (Ok((plain, plain_lines)), Ok((data, lines))) => {
                let down: Vec<_> = plain_lines.iter().map(|(path, line)| (path, line + 1)).collect();
                if plain.show_quoted() == data.show_quoted() && down == lines.iter().collect::<Vec<_>>() {
                    read += 1;
                } else {
                    wrong.push(format!("{text:?}: other data or other lines with the comment in front"));
                }
            }
            // a file without a document has no line of its own: the reader always says line 1
            (Err(plain), Err(e)) if plain.message == e.message && (e.line == plain.line + 1 || e.message == "a file must hold exactly one document") => refused += 1,
            (Err(plain), Err(e)) => wrong.push(format!("{text:?}: refused at line {} ({}), with the comment at line {} ({})", plain.line, plain.message, e.line, e.message)),
            (Ok(_), Err(e)) => wrong.push(format!("{text:?}: is read, but refused with the comment in front: {}", e.message)),
            (Err(e), Ok(_)) => wrong.push(format!("{text:?}: is refused ({}), but read with the comment in front", e.message)),
        }
    }
    assert!(wrong.is_empty(), "{} cases change with a comment in front:\n{}", wrong.len(), wrong[..wrong.len().min(20)].join("\n"));
    assert_eq!((read, refused), (4316, 3833));
}
