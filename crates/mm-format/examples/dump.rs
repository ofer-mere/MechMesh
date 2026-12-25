//! Prints what the strict reader makes of each file, one JSON line per file.
//! Used to compare this reader with the reference reader, file by file:
//!     cargo run -p mm-format --example dump -- a.yaml b.yaml
//!     cargo run -p mm-format --example dump -- cases cases.json
use mm_format::{Step, load};
use mm_types::Value;
use serde_json::{Value as Json, json};

fn to_json(v: &Value) -> Json {
    match v {
        Value::Bool(b) => json!(b),
        Value::Int(n) => serde_json::from_str(&n.to_string()).unwrap(),
        Value::Dec(d) => serde_json::from_str(&d.to_string()).unwrap(),
        Value::Text(s) => json!(s),
        Value::List(l) => Json::Array(l.iter().map(to_json).collect()),
        Value::Map(m) => Json::Object(m.iter().map(|(k, v)| (k.clone(), to_json(v))).collect()),
    }
}

fn dump(name: &str, text: &str) {
    let out = match load(text) {
        Ok((data, lines)) => {
            let mut places: Vec<(Vec<Json>, usize)> = lines
                .iter()
                .map(|(path, line)| {
                    (
                        path.iter()
                            .map(|s| match s {
                                Step::Key(k) => json!(k),
                                Step::Index(n) => json!(n),
                            })
                            .collect(),
                        line,
                    )
                })
                .collect();
            places.sort_by_key(|(path, _)| serde_json::to_string(path).unwrap());
            json!({ "file": name, "data": to_json(&data), "lines": places })
        }
        Err(e) => json!({ "file": name, "error": { "line": e.line, "message": e.message } }),
    };
    println!("{out}");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("cases") {
        // a JSON list of YAML texts
        let cases: Vec<String> = serde_json::from_str(&std::fs::read_to_string(&args[1]).unwrap()).unwrap();
        for (n, text) in cases.iter().enumerate() {
            dump(&format!("case {n}"), text);
        }
    } else {
        for file in &args {
            let text = std::fs::read_to_string(file).unwrap_or_else(|e| panic!("{file}: {e}"));
            dump(file, &text);
        }
    }
}
