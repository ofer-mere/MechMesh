//! Prints what the shape check finds in each case, one JSON line per case.
//! A case is `{"kind": "project", "data": ...}`; the cases file is a JSON list of them.
//! Used to compare this shape check with the reference:
//!     cargo run -p mm-format --example schema_dump -- cases.json
use mm_format::{Schemas, Step};
use mm_types::{Decimal, Value};
use serde_json::{Value as Json, json};
use std::str::FromStr;

fn from_json(j: &Json) -> Value {
    match j {
        Json::Null => Value::Text("<null>".into()),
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

fn main() {
    let file = std::env::args().nth(1).expect("give the cases file");
    let cases: Vec<Json> = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let schemas = Schemas::built_in();
    for case in &cases {
        let found: Vec<Json> = schemas
            .findings(case["kind"].as_str().unwrap(), &from_json(&case["data"]))
            .into_iter()
            .map(|(path, message)| {
                json!([
                    path.iter()
                        .map(|s| match s {
                            Step::Key(k) => json!(k),
                            Step::Index(n) => json!(n),
                        })
                        .collect::<Vec<_>>(),
                    message
                ])
            })
            .collect();
        println!("{}", Json::Array(found));
    }
}
