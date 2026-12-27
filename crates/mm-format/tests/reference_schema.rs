//! The shape check against the reference, on 995 cases.
//!
//! `tests/data/schema_cases.jsonl` holds real MechMesh files as data, and damaged copies
//! of them (a key removed or renamed, a value of another kind, and so on; made with a
//! fixed seed). They are copies from that day: three definitions that left the library since then
//! are in it as `outside-simulator-1` to `-3`. Each case has the findings of the reference: the Python package
//! `jsonschema` with the same schema files. Place and words must be the same here.
//!
//! The order of findings may differ in one case: the reference walks a set of unknown
//! keys in an order that changes from run to run. So the findings are compared sorted.

use mm_format::{Schemas, Step};
use mm_types::{Decimal, Value};
use serde_json::Value as Json;
use std::str::FromStr;

fn from_json(j: &Json) -> Value {
    match j {
        Json::Null => panic!("the cases hold no null"),
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => {
            let text = n.to_string();
            match text.parse::<i128>() {
                Ok(n) => Value::Int(n),
                Err(_) => Value::Dec(Decimal::from_str(&text).or_else(|_| Decimal::from_scientific(&text)).unwrap()),
            }
        }
        Json::String(s) => Value::Text(s.clone()),
        Json::Array(a) => Value::List(a.iter().map(from_json).collect()),
        Json::Object(o) => Value::Map(o.iter().map(|(k, v)| (k.clone(), from_json(v))).collect()),
    }
}

#[test]
fn agrees_with_the_reference_shape_check() {
    let cases = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/schema_cases.jsonl")).unwrap();
    let schemas = Schemas::built_in();
    let (mut total, mut with_findings) = (0, 0);
    let mut wrong = Vec::new();
    for line in cases.lines() {
        let case: Json = serde_json::from_str(line).unwrap();
        let mut ours: Vec<String> = schemas
            .findings(case["kind"].as_str().unwrap(), &from_json(&case["data"]))
            .into_iter()
            .map(|(path, message)| format!("{}: {message}", path.iter().map(Step::to_string).collect::<Vec<_>>().join(".")))
            .collect();
        let mut theirs: Vec<String> = case["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                let path: Vec<String> = f[0].as_array().unwrap().iter().map(|s| s.as_str().map(str::to_string).unwrap_or_else(|| s.to_string())).collect();
                format!("{}: {}", path.join("."), f[1].as_str().unwrap())
            })
            .collect();
        ours.sort();
        theirs.sort();
        total += 1;
        with_findings += usize::from(!theirs.is_empty());
        if ours != theirs {
            wrong.push(format!("{}\n  reference: {theirs:?}\n  here:      {ours:?}", case["name"]));
        }
    }
    assert!(wrong.is_empty(), "{} of {total} cases differ from the reference:\n{}", wrong.len(), wrong[..wrong.len().min(10)].join("\n"));
    assert_eq!((total, with_findings), (995, 527));
}
