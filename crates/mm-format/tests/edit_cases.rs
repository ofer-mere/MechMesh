//! The cases of the text editor, written before the editor (milestone 2, package W1a).
//!
//! Each folder of `tests/data/edit` holds one case; `README.md` there describes the form.
//! The tests that run now read every case, check the data of each pair with code of their own,
//! and show with a small false editor that the runner can fail. The test that runs the real
//! editor is ignored until package W1b writes it.

use indexmap::IndexMap;
use mm_format::edit::{self, Change, Code, Edited, Refused, Splice};
use mm_format::{Step, load};
use mm_types::{Decimal, Map, Value};
use serde_json::Value as Json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const BOM: &str = "\u{feff}";

// ---------------------------------------------------------------- reading a case

#[derive(Clone)]
struct Case {
    name: String,
    before: String,
    /// The text after the edit, or nothing if the edit is refused.
    after: Option<String>,
    /// The first line of `refused.txt`.
    refused: Option<String>,
    changes: String,
    /// `gone <line> <words>` and `left <line>`, lines of the text before the edit.
    comments: String,
    /// The line ends of the text before the edit, if `form.txt` changed them.
    line_end: &'static str,
}

struct Wanted {
    order: Vec<String>,
    changes: Vec<Change>,
    covers: Vec<String>,
    /// The `old` of every splice that takes something away, if the case fixes it.
    takes: Option<Vec<String>>,
    /// Every splice, in order, if the case fixes them all.
    splices: Option<Vec<Splice>>,
}

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/edit")
}

/// The top-level keys of the project file, in the order of `properties` of its schema.
fn project_order() -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../format/schema/project.schema.json");
    let schema: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    schema["properties"].as_object().unwrap().keys().cloned().collect()
}

/// The order of the layout file, as design 2.1 lists it.
const LAYOUT_ORDER: [&str; 6] = ["format", "kind", "components", "links", "notes", "view"];

/// Apply `form.txt` to a stored text, which has `\n` line ends.
/// Words: `crlf`, `cr`, `bom`, `no-final-line-end`, and `before-ends` or `after-ends` followed by
/// `lf`, `crlf` or `cr` once for each line of that file.
fn shape(text: &str, form: &str, which: &str) -> String {
    let mut out = text.to_string();
    for line in form.lines() {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("crlf") => out = out.replace('\n', "\r\n"),
            Some("cr") => out = out.replace('\n', "\r"),
            Some("bom") => out = format!("{BOM}{out}"),
            Some("no-final-line-end") => {
                while out.ends_with(['\n', '\r']) {
                    out.pop();
                }
            }
            Some(word) if word == format!("{which}-ends") => {
                let ends: Vec<&str> = words
                    .map(|w| match w {
                        "lf" => "\n",
                        "crlf" => "\r\n",
                        "cr" => "\r",
                        w => panic!("line end '{w}'"),
                    })
                    .collect();
                let lines: Vec<&str> = out.lines().collect();
                assert_eq!(lines.len(), ends.len(), "{which}-ends must name every line");
                out = lines.iter().zip(ends).map(|(line, end)| format!("{line}{end}")).collect();
            }
            Some("before-ends" | "after-ends") | None => {}
            Some(word) => panic!("unknown word '{word}' in form.txt"),
        }
    }
    out
}

fn read_case(dir: &Path) -> Case {
    let name = dir.file_name().unwrap().to_str().unwrap().to_string();
    let file = |f: &str| std::fs::read_to_string(dir.join(f)).ok();
    // Git may have written the stored files with CRLF. Every special form comes from form.txt.
    let stored = |f: &str| file(f).map(|text| text.replace("\r\n", "\n"));
    let form = stored("form.txt").unwrap_or_default();
    let before = stored("before.yaml").unwrap_or_else(|| panic!("{name}: no before.yaml"));
    let after = stored("after.yaml").map(|text| shape(&text, &form, "after"));
    let refused = stored("refused.txt").map(|text| text.lines().next().unwrap_or("").trim().to_string());
    assert!(after.is_some() != refused.is_some(), "{name}: exactly one of after.yaml and refused.txt");
    let word = |w: &str| form.lines().any(|line| line == w);
    let line_end = if word("crlf") {
        "\r\n"
    } else if word("cr") {
        "\r"
    } else {
        "\n"
    };
    Case {
        before: shape(&before, &form, "before"),
        after,
        refused,
        changes: stored("changes.json").unwrap_or_else(|| panic!("{name}: no changes.json")),
        comments: stored("comments.txt").unwrap_or_default(),
        line_end,
        name,
    }
}

fn all_cases() -> Vec<Case> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(data_dir()).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    dirs.iter().map(|dir| read_case(dir)).collect()
}

fn case_named(name: &str) -> Case {
    read_case(&data_dir().join(name))
}

fn value_of(json: &Json) -> Value {
    match json {
        Json::Bool(b) => Value::Bool(*b),
        Json::String(s) => Value::Text(s.clone()),
        Json::Number(n) => {
            let text = n.to_string();
            if text.contains(['.', 'e', 'E']) { Value::Dec(Decimal::from_str_exact(&text).expect("decimal")) } else { Value::Int(text.parse().expect("whole number")) }
        }
        Json::Array(items) => Value::List(items.iter().map(value_of).collect()),
        Json::Object(entries) => Value::Map(entries.iter().map(|(k, v)| (k.clone(), value_of(v))).collect()),
        Json::Null => panic!("there is no null in a MechMesh file"),
    }
}

fn path_of(json: &Json) -> Vec<Step> {
    json.as_array()
        .expect("a path is a list")
        .iter()
        .map(|step| match step {
            Json::String(key) => Step::Key(key.clone()),
            Json::Number(n) => Step::Index(n.as_u64().expect("an index") as usize),
            other => panic!("a step is a text or a number, not {other}"),
        })
        .collect()
}

fn wanted(case: &Case) -> Result<Wanted, String> {
    let json: Json = serde_json::from_str(&case.changes).map_err(|e| format!("changes.json: {e}"))?;
    let strings = |v: &Json| v.as_array().map(|a| a.iter().map(|s| s.as_str().expect("text").to_string()).collect::<Vec<_>>());
    for key in json.as_object().ok_or("changes.json is not a map")?.keys() {
        if !["order", "changes", "covers", "takes", "splices"].contains(&key.as_str()) {
            return Err(format!("changes.json: unknown key {key}"));
        }
    }
    let changes = json["changes"]
        .as_array()
        .ok_or("no list 'changes'")?
        .iter()
        .map(|c| {
            let change = if let Some(at) = c.get("put") {
                Change::Put { at: path_of(at), value: value_of(&c["value"]) }
            } else if let Some(at) = c.get("append") {
                Change::Append { at: path_of(at), value: value_of(&c["value"]) }
            } else if let Some(at) = c.get("remove") {
                Change::Remove { at: path_of(at) }
            } else if let Some(at) = c.get("rename") {
                Change::RenameKey { at: path_of(at), name: c["name"].as_str().ok_or("no name")?.to_string() }
            } else {
                return Err(format!("unknown change {c}"));
            };
            Ok(change)
        })
        .collect::<Result<Vec<_>, String>>()?;
    let text = |v: &Json| v.as_str().expect("text").to_string();
    let splice = |s: &Json| Splice { at: s[0].as_u64().expect("a byte") as usize, old: text(&s[1]), new: text(&s[2]) };
    Ok(Wanted {
        order: strings(&json["order"]).unwrap_or_else(project_order),
        changes,
        covers: strings(&json["covers"]).unwrap_or_default(),
        takes: strings(&json["takes"]),
        splices: json["splices"].as_array().map(|list| list.iter().map(splice).collect()),
    })
}

// ---------------------------------------------------------------- the data, with code of its own

/// Equal content and equal order of the keys.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Map(a), Value::Map(b)) => a.len() == b.len() && a.iter().zip(b).all(|((ka, va), (kb, vb))| ka == kb && same(va, vb)),
        (Value::List(a), Value::List(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (a, b) => a == b && std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

fn child<'a>(value: &'a mut Value, step: &Step) -> Result<&'a mut Value, String> {
    match (value, step) {
        (Value::Map(m), Step::Key(k)) => m.get_mut(k).ok_or(format!("no key {k}")),
        (Value::List(l), Step::Index(n)) => l.get_mut(*n).ok_or(format!("no item {n}")),
        (_, step) => Err(format!("cannot step to {step}")),
    }
}

fn down<'a>(mut value: &'a mut Value, path: &[Step]) -> Result<&'a mut Value, String> {
    for step in path {
        value = child(value, step)?;
    }
    Ok(value)
}

/// Put a new key into the top-level map at its place in `order`.
fn insert_top(map: &mut Map, order: &[String], key: &str, value: Value) {
    let rank = |k: &str| order.iter().position(|o| o == k);
    let mine = rank(key);
    let after = map.keys().enumerate().filter(|(_, k)| rank(k).is_some() && rank(k) < mine).map(|(n, _)| n + 1).next_back().unwrap_or(0);
    let mut entries: Vec<(String, Value)> = std::mem::take(map).into_iter().collect();
    entries.insert(after, (key.to_string(), value));
    *map = entries.into_iter().collect();
}

/// The data that the changes ask for. Indices mean the lists as they were before the call, so
/// puts and renames come first, then removals from the highest index down, then appends.
fn apply(data: &Value, order: &[String], changes: &[Change]) -> Result<Value, String> {
    let mut data = data.clone();
    for change in changes {
        match change {
            Change::Put { at, value } => {
                let mut here = &mut data;
                for (n, step) in at.iter().enumerate() {
                    let last = n + 1 == at.len();
                    match (here, step) {
                        (Value::Map(map), Step::Key(key)) => {
                            if !map.contains_key(key) {
                                let fresh = if last { value.clone() } else { Value::Map(IndexMap::new()) };
                                if n == 0 {
                                    insert_top(map, order, key, fresh)
                                } else {
                                    map.insert(key.clone(), fresh);
                                }
                            }
                            here = map.get_mut(key).unwrap();
                        }
                        (other, step) => here = child(other, step)?,
                    }
                    if last {
                        *here = value.clone();
                    }
                }
            }
            Change::RenameKey { at, name } => {
                let (Some(Step::Key(old)), parent) = (at.last(), &at[..at.len() - 1]) else { return Err("rename needs a key".into()) };
                let Value::Map(map) = down(&mut data, parent)? else { return Err("rename needs a map".into()) };
                if !map.contains_key(old) || map.contains_key(name) {
                    return Err(format!("cannot rename {old} to {name}"));
                }
                *map = std::mem::take(map).into_iter().map(|(k, v)| if &k == old { (name.clone(), v) } else { (k, v) }).collect();
            }
            _ => {}
        }
    }
    let mut removals: Vec<&Vec<Step>> = changes
        .iter()
        .filter_map(|c| match c {
            Change::Remove { at } => Some(at),
            _ => None,
        })
        .collect();
    removals.sort_by_key(|at| {
        std::cmp::Reverse(
            at.iter()
                .map(|s| match s {
                    Step::Index(n) => *n + 1,
                    Step::Key(_) => 0,
                })
                .collect::<Vec<_>>(),
        )
    });
    for at in removals {
        let (step, parent) = at.split_last().ok_or("empty path")?;
        match (down(&mut data, parent)?, step) {
            (Value::Map(m), Step::Key(k)) => {
                m.shift_remove(k).ok_or(format!("no key {k}"))?;
            }
            (Value::List(l), Step::Index(n)) if *n < l.len() => {
                l.remove(*n);
            }
            _ => return Err(format!("nothing to remove at {step}")),
        }
    }
    for change in changes {
        if let Change::Append { at, value } = change {
            let Value::List(list) = down(&mut data, at)? else { return Err("append needs a list".into()) };
            list.push(value.clone());
        }
    }
    Ok(data)
}

// ---------------------------------------------------------------- the splices, design 2.2

/// The rules of the check. A test switches one off or on to show that it does something.
#[derive(Clone, Copy)]
struct Rules {
    /// Only a removal may take a comment, and each one must be in `comments_gone`.
    comments_are_counted: bool,
    /// A put may take the value that it replaces.
    value_may_be_taken: bool,
}

const RULES: Rules = Rules { comments_are_counted: true, value_may_be_taken: true };

/// The lines of a text, without their ends. A single `\r` ends a line too.
fn lines_of(text: &str) -> Vec<String> {
    text.trim_start_matches(BOM).replace("\r\n", "\n").replace('\r', "\n").split_terminator('\n').map(str::to_string).collect()
}

/// Where the comment of this line starts. A quote opens quoted text only where a value can start.
fn comment_at(line: &str) -> Option<usize> {
    let (mut quote, mut before, mut spaced) = (None, ' ', true);
    let mut chars = line.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match quote {
            Some(q) if c == q => quote = None,
            Some('"') if c == '\\' => {
                chars.next();
            }
            Some(_) => {}
            None if c == '#' && spaced => return Some(at),
            None if (c == '"' || c == '\'') && " :,[{-".contains(before) => quote = Some(c),
            None => {}
        }
        spaced = c == ' ' || c == '\t';
        if !spaced {
            before = c;
        }
    }
    None
}

fn comments_in(text: &str) -> usize {
    lines_of(text).iter().filter(|line| comment_at(line).is_some()).count()
}

/// The commas of `text` outside quotes and brackets, or nothing if the brackets do not pair up.
fn outer_commas(text: &str) -> Option<usize> {
    let (mut quote, mut depth, mut commas) = (None, 0i32, 0usize);
    for c in text.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => match c {
                '"' | '\'' => quote = Some(c),
                '[' | '{' => depth += 1,
                ']' | '}' => depth -= 1,
                ',' if depth == 0 => commas += 1,
                _ => {}
            },
        }
        if depth < 0 {
            return None;
        }
    }
    (depth == 0).then_some(commas)
}

fn blank_or_comment(line: &str) -> bool {
    let line = line.trim_start();
    line.is_empty() || line.starts_with('#')
}

/// Whether one splice takes only what some row of the table allows, for changes of these kinds.
fn allowed(text: &str, splice: &Splice, changes: &[Change], rules: Rules) -> Result<(), String> {
    let has = |f: fn(&Change) -> bool| changes.iter().any(f);
    let put = has(|c| matches!(c, Change::Put { .. }));
    let adds = put || has(|c| matches!(c, Change::Append { .. }));
    let removes = has(|c| matches!(c, Change::Remove { .. }));
    let renames = has(|c| matches!(c, Change::RenameKey { .. }));
    let (old, new) = (splice.old.as_str(), splice.new.as_str());
    let head = &text[..splice.at];
    let tail = &text[splice.at + old.len()..];
    if text.starts_with(BOM) && splice.at < BOM.len() {
        return Err("the byte order mark must stay first".into());
    }
    if old.is_empty() {
        let closes_emptied = removes && ((new == " {}" || new == " []") && head.ends_with(':') || new == "{}" && head.ends_with("- "));
        return if adds || closes_emptied { Ok(()) } else { Err(format!("nothing may be added here: {new:?}")) };
    }
    let one_line = !old.contains(['\n', '\r']);
    // Put, over a value.
    if put && rules.value_may_be_taken && old.trim() == old && !old.starts_with('#') && load(&format!("v: {old}\n")).is_ok() {
        let starts = [": ", "- ", "[", "{", ", "].iter().any(|s| head.ends_with(s));
        let ends = tail.is_empty() || tail.starts_with([' ', ',', ']', '}', '\n', '\r']);
        if starts && ends && comments_in(old) == 0 {
            return Ok(());
        }
    }
    // The first entry into {} or [] that becomes a block.
    if adds && new.is_empty() && old.starts_with(' ') && matches!(old.trim_start(), "{}" | "[]") && head.ends_with(':') {
        return Ok(());
    }
    // Rename: the key with its quotes, not the colon.
    if renames && one_line && old.trim() == old && tail.trim_start_matches(' ').starts_with(':') && !old.ends_with(':') {
        return Ok(());
    }
    if !removes || !(new.is_empty() || new == "{}" && head.ends_with("- ")) {
        return Err(format!("no row of the table allows taking {old:?} and putting {new:?}"));
    }
    // Whole lines.
    let line_start = head.is_empty() || head == BOM || head.ends_with(['\n', '\r']);
    let at_line_end = |o: &str| o.ends_with(['\n', '\r']);
    let whole = line_start && at_line_end(old);
    let last = tail.is_empty() && old.starts_with(['\n', '\r']) && !at_line_end(old);
    if whole || last {
        let lines = lines_of(old.trim_start_matches(['\n', '\r']));
        if lines.first().is_some_and(|l| blank_or_comment(l)) || lines.last().is_some_and(|l| blank_or_comment(l)) {
            return Err(format!("comment lines and empty lines around an entry stay: {old:?}"));
        }
        return Ok(());
    }
    // Inside { } or [ ].
    if one_line && comments_in(old) == 0 {
        let commas = outer_commas(old);
        let behind = old.trim_end_matches(' ').ends_with(',') && commas == Some(1) && !old.starts_with(' ');
        let before = old.starts_with(',') && commas == Some(1);
        let only = head.ends_with(['{', '[']) && tail.starts_with(['}', ']']) && commas.is_some_and(|n| n <= 1);
        if behind || before || only {
            return Ok(());
        }
    }
    // The only entry behind a dash: `- {}` is left (decision 14).
    let behind_dash = head.ends_with("- ") && (tail.is_empty() || tail.starts_with(['\n', '\r']));
    if behind_dash && one_line && comments_in(old) == 0 && (new.is_empty() || new == "{}") {
        return Ok(());
    }
    // An entry behind a dash: from its start to the start of the next entry of the item.
    let dash = head.trim_end_matches(' ').ends_with('-') && head.ends_with(' ');
    if dash && !old.starts_with([' ', '\n', '\r']) && old.trim_end_matches(' ').ends_with(['\n', '\r']) && old.ends_with(' ') {
        return Ok(());
    }
    Err(format!("no row of the table allows removing {old:?}"))
}

/// Do the splices one after the other and check each.
fn replay(before: &str, splices: &[Splice], changes: &[Change], rules: Rules) -> Result<String, String> {
    let mut text = before.to_string();
    for (n, splice) in splices.iter().enumerate() {
        if text.get(splice.at..splice.at + splice.old.len()) != Some(splice.old.as_str()) {
            return Err(format!("splice {n}: {:?} does not stand at byte {}", splice.old, splice.at));
        }
        allowed(&text, splice, changes, rules).map_err(|why| format!("splice {n}: {why}"))?;
        text.replace_range(splice.at..splice.at + splice.old.len(), &splice.new);
    }
    Ok(text)
}

// ---------------------------------------------------------------- the runner

type EditFn = dyn Fn(&str, &[&str], &[Change]) -> Result<Edited, Refused>;
type TakeBackFn = dyn Fn(&str, &[Splice]) -> Result<String, Refused>;

struct Editor<'a> {
    edit: &'a EditFn,
    take_back: &'a TakeBackFn,
}

fn word(code: Code) -> &'static str {
    match code {
        Code::CannotEditHere => "cannot-edit-here",
        Code::Unreadable => "unreadable",
        Code::NoSuchPlace => "no-such-place",
    }
}

/// `gone <line> <the comment from its #>` and `left <line>`.
fn check_comments(case: &Case, edited: &Edited) -> Result<(), String> {
    let (mut gone, mut left) = (BTreeMap::new(), Vec::new());
    for line in case.comments.lines().filter(|l| !l.is_empty()) {
        let mut parts = line.splitn(3, ' ');
        let kind = parts.next().unwrap_or("");
        let number: usize = parts.next().and_then(|n| n.parse().ok()).ok_or(format!("comments.txt: {line}"))?;
        match kind {
            "gone" => {
                gone.insert(number, parts.next().unwrap_or("").to_string());
            }
            "left" => left.push(number),
            _ => return Err(format!("comments.txt: {line}")),
        }
    }
    let mut got: Vec<&(usize, String)> = edited.comments_gone.iter().collect();
    got.sort();
    if got.len() != gone.len() || !got.iter().zip(&gone).all(|((n, text), (m, words))| n == m && *text == *words) {
        return Err(format!("comments_gone is {:?}, wanted {gone:?}", edited.comments_gone));
    }
    let mut got = edited.comments_left.clone();
    got.sort_unstable();
    left.sort_unstable();
    if got != left {
        return Err(format!("comments_left is {got:?}, wanted {left:?}"));
    }
    Ok(())
}

/// The checks of a case that need no editor.
fn check_data(case: &Case) -> Result<(), String> {
    let wanted = wanted(case)?;
    let before = load(&case.before);
    match (&case.after, case.refused.as_deref()) {
        (Some(after), None) => {
            let (before, _) = before.map_err(|e| format!("before.yaml: {e}"))?;
            let (after_data, _) = load(after).map_err(|e| format!("after.yaml: {e}"))?;
            if case.before == *after {
                return Err("before.yaml and after.yaml are equal".into());
            }
            let asked = apply(&before, &wanted.order, &wanted.changes)?;
            if !same(&asked, &after_data) {
                return Err("after.yaml does not hold the data that the changes ask for".into());
            }
        }
        (None, Some("unreadable")) => {
            if before.is_ok() {
                return Err("the strict reader accepts a file that should be unreadable".into());
            }
        }
        (None, Some("cannot-edit-here")) => {
            before.map_err(|e| format!("before.yaml: {e}"))?;
        }
        (None, Some("no-such-place")) => {
            let (before, _) = before.map_err(|e| format!("before.yaml: {e}"))?;
            if apply(&before, &wanted.order, &wanted.changes).is_ok() {
                return Err("every place of the changes is there".into());
            }
        }
        _ => return Err(format!("unknown code word {:?}", case.refused)),
    }
    Ok(())
}

/// What the case says about comments and about what is taken, checked against its own two files.
fn check_expectations(case: &Case) -> Result<(), String> {
    let wanted = wanted(case)?;
    let lines = lines_of(&case.before);
    let mut gone = 0;
    for entry in case.comments.lines().filter(|l| !l.is_empty()) {
        let mut parts = entry.splitn(3, ' ');
        let kind = parts.next().unwrap_or("");
        let number = parts.next().and_then(|n| n.parse::<usize>().ok()).ok_or(entry)?;
        let line = number.checked_sub(1).and_then(|n| lines.get(n)).ok_or(format!("no line {number}"))?;
        let comment = comment_at(line).map(|at| &line[at..]).ok_or(format!("line {number} has no comment"))?;
        match kind {
            "gone" if comment == parts.next().unwrap_or("") => gone += 1,
            "left" if blank_or_comment(line) => {}
            _ => return Err(format!("comments.txt does not fit line {number}: {line:?}")),
        }
    }
    if let Some(after) = &case.after {
        if comments_in(&case.before) != comments_in(after) + gone {
            return Err("comments.txt does not name the comments that after.yaml no longer has".into());
        }
    }
    let takes: Vec<String> = wanted.takes.iter().flatten().map(|t| t.replace('\n', case.line_end)).collect();
    if let Some(take) = takes.iter().find(|t| !case.before.contains(t.as_str())) {
        return Err(format!("before.yaml does not hold {take:?}"));
    }
    // A removal that adds nothing: taking these texts out gives the result.
    let removal = wanted.changes.iter().all(|c| matches!(c, Change::Remove { .. }));
    let closes = wanted.covers.iter().any(|c| c == "remove-last-of-block" || c == "remove-only");
    if let (Some(after), true, false, false) = (&case.after, removal, closes, takes.is_empty()) {
        let mut text = case.before.clone();
        for take in &takes {
            text = text.replacen(take.as_str(), "", 1);
        }
        if text != *after {
            return Err(format!("taking out what `takes` names gives {text:?}"));
        }
    }
    Ok(())
}

fn run_case(case: &Case, editor: &Editor, rules: Rules) -> Result<(), String> {
    check_data(case)?;
    let wanted = wanted(case)?;
    let order: Vec<&str> = wanted.order.iter().map(String::as_str).collect();
    let result = (editor.edit)(&case.before, &order, &wanted.changes);
    let Some(after) = &case.after else {
        return match result {
            Err(refused) if Some(word(refused.code)) == case.refused.as_deref() => Ok(()),
            Err(refused) => Err(format!("refused with {}, wanted {:?}", word(refused.code), case.refused)),
            Ok(edited) => Err(format!("not refused; the text became {:?}", edited.text)),
        };
    };
    let edited = result.map_err(|r| format!("refused with {} at line {}: {}", word(r.code), r.line, r.why))?;
    if edited.text != *after {
        return Err(format!("the text is\n{:?}\nwanted\n{after:?}", edited.text));
    }
    let replayed = replay(&case.before, &edited.splices, &wanted.changes, rules)?;
    if replayed != edited.text {
        return Err(format!("the splices give {replayed:?}, not the text"));
    }
    if rules.comments_are_counted {
        let removes = wanted.changes.iter().any(|c| matches!(c, Change::Remove { .. }));
        if !removes && !edited.comments_gone.is_empty() {
            return Err("only a removal may take a comment".into());
        }
        if comments_in(&case.before) != comments_in(&edited.text) + edited.comments_gone.len() {
            return Err("a comment is missing that comments_gone does not name, or one was added".into());
        }
        check_comments(case, &edited)?;
    }
    if let Some(takes) = &wanted.takes {
        let mut takes: Vec<String> = takes.iter().map(|t| t.replace('\n', case.line_end)).collect();
        let mut got: Vec<String> = edited.splices.iter().filter(|s| !s.old.is_empty()).map(|s| s.old.clone()).collect();
        takes.sort();
        got.sort();
        if takes != got {
            return Err(format!("the splices take {got:?}, wanted {takes:?}"));
        }
    }
    if let Some(splices) = &wanted.splices {
        if *splices != edited.splices {
            return Err(format!("the splices are {:?}, wanted these splices: {splices:?}", edited.splices));
        }
    }
    let back = (editor.take_back)(&edited.text, &edited.splices).map_err(|r| format!("take_back refused: {}", r.why))?;
    if back != case.before {
        return Err(format!("take_back gives {back:?}"));
    }
    Ok(())
}

// ---------------------------------------------------------------- the tests

#[test]
#[ignore = "the editor is written by package M2-W1b"]
fn the_editor_passes_every_case() {
    let editor = Editor { edit: &edit::edit, take_back: &edit::take_back };
    let failed: Vec<String> = all_cases().iter().filter_map(|c| run_case(c, &editor, RULES).err().map(|e| format!("{}: {e}", c.name))).collect();
    assert!(failed.is_empty(), "{} cases failed:\n{}", failed.len(), failed.join("\n"));
}

#[test]
fn every_case_reads_and_asks_for_the_data_of_its_result() {
    let failed: Vec<String> = all_cases().iter().filter_map(|c| check_data(c).err().map(|e| format!("{}: {e}", c.name))).collect();
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

#[test]
fn every_stated_order_is_the_order_of_the_schema() {
    let project = project_order();
    for case in all_cases() {
        let w = wanted(&case).unwrap_or_else(|e| panic!("{}: {e}", case.name));
        let layout = case.before.contains("\nkind: layout\n");
        let right: Vec<String> = if layout { LAYOUT_ORDER.map(String::from).to_vec() } else { project.clone() };
        assert_eq!(w.order, right, "{}", case.name);
    }
}

/// The rows of the table in design 2.2.
const TABLE: [&str; 10] =
    ["put-value", "new-entry", "first-entry", "rename", "remove-block", "remove-last-of-block", "remove-inline", "remove-only", "remove-own-line", "remove-dash"];

#[test]
fn every_row_has_its_cases() {
    let cases = all_cases();
    for row in 1..=21 {
        let count = cases.iter().filter(|c| c.name.get(..2) == Some(&format!("{row:02}"))).count();
        let least = if [4, 6, 7, 8, 12, 15, 16].contains(&row) { 3 } else { 2 };
        assert!(count >= least, "row {row}: {count} cases, at least {least}");
    }
    for start in ["20a-", "20b-", "20c-", "21-anchor", "21-alias", "21-tag", "21-merge", "order-"] {
        assert!(cases.iter().any(|c| c.name.starts_with(start)), "no case {start}");
    }
    let covered: Vec<String> = cases.iter().flat_map(|c| wanted(c).unwrap().covers).collect();
    for point in 1..=17 {
        assert!(cases.iter().any(|c| c.name.starts_with(&format!("23-{point:02}-"))), "no case for point {point} of the decisions");
    }
    for row in TABLE {
        assert!(covered.iter().any(|c| c == row), "no case for the row {row} of the table in 2.2");
    }
    assert!(covered.iter().all(|c| TABLE.contains(&c.as_str())), "{covered:?}");
}

// ---------------------------------------------------------------- the check of the runner

/// A false editor that does exactly these splices. Each is given as the text before it, the old text, the new text.
fn false_editor(
    splices: &'static [(&'static str, &'static str, &'static str)],
    gone: &'static [(usize, &'static str)],
    left: &'static [usize],
) -> impl Fn(&str, &[&str], &[Change]) -> Result<Edited, Refused> {
    move |before, _, _| {
        let mut text = before.to_string();
        let mut done = Vec::new();
        for (ahead, old, new) in splices {
            let at = text.find(&format!("{ahead}{old}")).expect("the false editor finds its place") + ahead.len();
            text.replace_range(at..at + old.len(), new);
            done.push(Splice { at, old: old.to_string(), new: new.to_string() });
        }
        let comments_gone = gone.iter().map(|(n, t)| (*n, t.to_string())).collect();
        Ok(Edited { text, splices: done, comments_gone, comments_left: left.to_vec() })
    }
}

fn honest_take_back(text: &str, splices: &[Splice]) -> Result<String, Refused> {
    let mut text = text.to_string();
    for s in splices.iter().rev() {
        text.replace_range(s.at..s.at + s.new.len(), &s.old);
    }
    Ok(text)
}

/// Run a case with a false editor.
fn run_false(case: &Case, edit: &EditFn, rules: Rules) -> Result<(), String> {
    run_case(case, &Editor { edit, take_back: &honest_take_back }, rules)
}

const PUT_CASE: &str = "01-put-value-block-comment";

fn put_editor() -> impl Fn(&str, &[&str], &[Change]) -> Result<Edited, Refused> {
    false_editor(&[("rate: ", "5Hz", "10Hz")], &[], &[])
}

#[test]
fn the_runner_passes_a_right_answer() {
    run_false(&case_named(PUT_CASE), &put_editor(), RULES).unwrap();
    let block = false_editor(&[("components:", " {}", ""), ("components:\n", "", "  gps: { type: lib/gps-receiver }\n")], &[], &[]);
    run_false(&case_named("04-first-entry-components"), &block, RULES).unwrap();
    let gone = false_editor(&[("", "  old: { type: lib/gps-receiver }   # the one that broke\n", "")], &[(6, "# the one that broke")], &[]);
    run_false(&case_named("03-comment-behind-removed"), &gone, RULES).unwrap();
}

#[test]
fn the_runner_fails_when_a_byte_of_the_result_changes() {
    let mut case = case_named(PUT_CASE);
    case.after = Some(case.after.unwrap().replace("10Hz", "11Hz"));
    assert!(run_false(&case, &put_editor(), RULES).is_err());
}

#[test]
fn the_runner_fails_when_a_word_of_the_changes_changes() {
    let mut case = case_named(PUT_CASE);
    case.changes = case.changes.replace("\"rate\"", "\"rat\"");
    assert!(run_false(&case, &put_editor(), RULES).is_err());
}

#[test]
fn a_changed_splice_rule_fails_a_right_answer() {
    let case = case_named(PUT_CASE);
    let no_values = Rules { value_may_be_taken: false, ..RULES };
    assert!(run_false(&case, &put_editor(), no_values).unwrap_err().contains("splice 0"));
}

#[test]
fn a_comment_taken_by_a_put_is_caught_by_its_rule_only() {
    // This editor writes the right result but takes the comment with the value and puts it back.
    // The text is right, so only the rule about comments can find it.
    let greedy = false_editor(&[("rate: ", "5Hz   # was 1", "10Hz   # was 1")], &[], &[]);
    let case = case_named(PUT_CASE);
    let why = run_false(&case, &greedy, RULES).unwrap_err();
    assert!(why.contains("splice 0"), "{why}");
}

#[test]
fn the_runner_checks_what_is_taken_and_what_is_said_about_comments() {
    // The line above the removed entry must be named as left.
    let silent = false_editor(&[("", "  old: { type: lib/gps-receiver }   # the one that broke\n", "")], &[], &[]);
    let case = case_named("03-comment-behind-removed");
    assert!(run_false(&case, &silent, RULES).is_err());
    let off = Rules { comments_are_counted: false, ..RULES };
    run_false(&case, &silent, off).unwrap();
}

#[test]
fn every_case_says_about_comments_and_takes_what_its_files_show() {
    let failed: Vec<String> = all_cases().iter().filter_map(|c| check_expectations(c).err().map(|e| format!("{}: {e}", c.name))).collect();
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

#[test]
fn a_wrong_line_of_a_comment_is_found() {
    let mut case = case_named("03-comment-behind-removed");
    case.comments = "gone 5 # the one that broke".into();
    assert!(check_expectations(&case).is_err());
}

#[test]
fn the_runner_fails_when_the_two_splices_come_in_the_other_order() {
    let case = case_named("order-first-entry-two-splices");
    let right = false_editor(&[("components:", " {}", ""), ("components:\n", "", "  gps: { type: lib/gps-receiver }\n")], &[], &[]);
    run_false(&case, &right, RULES).unwrap();
    let swapped = false_editor(&[("components: {}\n", "", "  gps: { type: lib/gps-receiver }\n"), ("components:", " {}", "")], &[], &[]);
    let why = run_false(&case, &swapped, RULES).unwrap_err();
    assert!(why.contains("wanted these splices"), "{why}");
}
