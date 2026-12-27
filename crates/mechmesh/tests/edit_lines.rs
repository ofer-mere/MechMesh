//! "Only the intended lines change": every operation on every thing of every project of the repository that can be read.
//! The files are compared with code of this test, not with what the program says about itself.

mod edit_help;

use edit_help::{Files, Project, as_json, ask, compare, ops, projects, undo};
use mm_check::Checker;
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;

/// What an operation may do to the lines.
#[derive(Clone, Debug)]
enum May {
    /// New lines, and `{}` that becomes a block.
    Add,
    /// One line gets another value, or new lines come.
    Set,
    /// One line loses something, or lines go.
    Unset,
    /// Words in lines get another name: the old ones and the new ones.
    Rename(Vec<(String, String)>),
    /// Lines go, and each one was announced. The names of what was removed.
    Remove(Vec<String>),
    /// Only the layout file.
    Draw,
}

struct Op {
    request: Json,
    may: May,
}

fn names(of: &Json, key: &str) -> Vec<String> {
    of.as_array().into_iter().flatten().filter_map(|one| Some(one[key].as_str()?.to_string())).collect()
}

/// Every operation that this project offers. `few`: only one of so many values and pairs of ports.
fn operations(checker: &mut Checker, project: &Project, few: usize) -> Vec<Op> {
    let whole = as_json(&checker.view(&project.file).unwrap());
    let view = &whole["view"];
    let mut out = Vec::new();
    let mut add = |request: Json, may: May| out.push(Op { request: json!([request]), may });
    let thing = |kind: &str, path: &str| json!({ "kind": kind, "path": path });

    let library: Json = serde_json::from_str(&checker.library_answer(&project.file).unwrap().0).unwrap();
    let types = names(&library["ok"]["parts"], "type");
    for type_ in types.iter().step_by(few) {
        add(json!({ "add-part": { "type": type_ } }), May::Add);
    }
    add(json!({ "add-body": {} }), May::Add);

    let top = |list: Vec<String>| list.into_iter().filter(|name| !name.contains('/')).collect::<Vec<_>>();
    let (parts, links, bodies) = (top(names(&view["parts"], "path")), top(names(&view["links"], "path")), top(names(&view["bodies"], "path")));
    let counted: Vec<String> =
        view["parts"].as_array().unwrap().iter().filter_map(|part| Some(part["copy_of"]["path"].as_str()?.to_string())).filter(|name| !name.contains('/')).collect();
    let mut all: Vec<(&str, String)> = Vec::new();
    all.extend(parts.iter().chain(&counted).map(|name| ("part", name.clone())));
    all.extend(links.iter().map(|name| ("link", name.clone())));
    all.extend(bodies.iter().map(|name| ("body", name.clone())));
    all.dedup();
    for (kind, name) in &all {
        let count = view["parts"].as_array().unwrap().iter().filter(|part| part["copy_of"]["path"] == name.as_str()).count();
        let mut renamed = vec![(name.clone(), "zz_new".to_string())];
        renamed.extend((1..=count).map(|n| (format!("{name}{n}"), format!("zz_new{n}"))));
        add(json!({ "rename": { "on": thing(kind, name), "name": "zz_new" } }), May::Rename(renamed.clone()));
        add(json!({ "remove": { "things": [thing(kind, name)], "with_uses": true } }), May::Remove(renamed.into_iter().map(|(old, _)| old).collect()));
        if *kind != "body" {
            add(json!({ "place": { "places": [{ "on": thing(kind, name), "at": [12.5, -40] }] } }), May::Draw);
        }
    }
    add(json!({ "place": { "forget": true } }), May::Draw);

    for one in whole["values"]["things"].as_array().unwrap() {
        for value in one["values"].as_array().unwrap().iter().step_by(few) {
            let typed = value["text"].as_str().unwrap_or("7");
            add(json!({ "set": { "on": one["on"], "key": value["key"], "typed": format!("{typed}1") } }), May::Set);
            add(json!({ "unset": { "on": one["on"], "key": value["key"] } }), May::Unset);
        }
    }

    let ports: Vec<String> = view["parts"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|part| {
            let path = part["path"].as_str().unwrap().to_string();
            names(&part["ports"], "name").into_iter().map(move |port| format!("{path}.{port}"))
        })
        .collect();
    for link in view["links"].as_array().unwrap() {
        let name = link["path"].as_str().unwrap();
        for end in link["ends"].as_array().unwrap() {
            let port = format!("{}.{}", end["part"].as_str().unwrap_or(""), end["port"].as_str().unwrap_or(""));
            add(json!({ "disconnect": { "port": thing("port", &port), "link": thing("link", name) } }), May::Unset);
            for other in ports.iter().step_by(few) {
                let words = vec![(port.clone(), other.clone())];
                add(json!({ "replug": { "link": thing("link", name), "from": thing("port", &port), "to": thing("port", other) } }), May::Rename(words));
            }
        }
        for port in ports.iter().step_by(few) {
            add(json!({ "connect": { "port": thing("port", port), "link": thing("link", name) } }), May::Set);
        }
    }
    for (n, one) in ports.iter().enumerate() {
        for other in ports[n + 1..].iter().step_by(few) {
            add(json!({ "connect": { "ports": [thing("port", one), thing("port", other)] } }), May::Add);
        }
    }
    out
}

/// The part of a line that is another one now: what stood there, and what stands there.
fn middle<'t>(old: &'t str, new: &'t str) -> (&'t str, &'t str) {
    let from = old.char_indices().zip(new.char_indices()).take_while(|((_, a), (_, b))| a == b).last().map_or(0, |((at, c), _)| at + c.len_utf8());
    let (a, b) = (&old[from..], &new[from..]);
    let same: usize = a.chars().rev().zip(b.chars().rev()).take_while(|(x, y)| x == y).map(|(c, _)| c.len_utf8()).sum();
    (&a[..a.len() - same], &b[..b.len() - same])
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Every whole word `old` is `new`, all at once.
fn replaced(text: &str, words: &[(String, String)]) -> String {
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let is_start = out.chars().last().is_none_or(|c| !is_word(c));
        let hit = words.iter().find(|(old, _)| is_start && rest.strip_prefix(old.as_str()).is_some_and(|rest| !rest.starts_with(is_word)));
        if let Some((old, new)) = hit {
            out.push_str(new);
            rest = &rest[old.len()..];
        } else {
            let c = rest.chars().next().unwrap();
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

fn indentation(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// Why this change of one file is more than the operation may do. Nothing: it is right.
fn too_much(may: &May, file: &str, old: &str, new: &str, answer: &Json) -> Option<String> {
    let (gone, came) = compare(old, new);
    let is_empty_group = |line: &str| line.contains("{}");
    match may {
        May::Add => {
            // A group in brackets on one line takes the new entry inside.
            let is_inside = matches!((&gone[..], &came[..]), ([(_, was)], [(_, is)]) if middle(was, is).0.is_empty());
            let is_right = is_inside || gone.iter().all(|(_, line)| is_empty_group(line)) && came.len() <= 3 + gone.len();
            (!is_right).then(|| "an addition changed other lines".to_string())
        }
        May::Set | May::Unset => {
            if gone.is_empty() {
                return (came.len() > 3 || matches!(may, May::Unset) && !came.is_empty()).then(|| "too many new lines".to_string());
            }
            if gone.len() == 1 && came.len() == 1 {
                let (was, is) = middle(&gone[0].1, &came[0].1);
                let is_right = match may {
                    May::Unset => is.is_empty(),
                    // One value: no other key can stand in it.
                    _ => !was.contains(": ") && !was.contains('}'),
                };
                return (!is_right).then(|| format!("'{was}' became '{is}'"));
            }
            // More than one line goes only when one entry with inner lines goes.
            let first = indentation(&gone[0].1);
            let is_one = came.is_empty() && gone.windows(2).all(|two| two[1].0 == two[0].0 + 1) && gone[1..].iter().all(|(_, line)| indentation(line) > first);
            let has_direction = answer["gone"].as_array().is_some_and(|gone| !gone.is_empty());
            (!is_one && !has_direction).then(|| "more than one entry changed".to_string())
        }
        May::Rename(words) => {
            if gone.len() != came.len() {
                return Some("the number of lines changed".to_string());
            }
            // A replug writes one other port, and a rename writes one other word. Each line is right with the new names.
            let wrong = gone.iter().zip(&came).find(|((_, was), (_, is))| {
                let all = replaced(was, words);
                // A word that is no name of this thing stays, so the line may lie between the two.
                all != *is && replaced(is, words) != all
            });
            wrong.map(|((line, was), (_, is))| format!("line {line}: '{was}' became '{is}'"))
        }
        May::Remove(things) => {
            let lines: Vec<&str> = old.split_inclusive('\n').collect();
            let announced: Vec<usize> = answer["gone"].as_array().unwrap().iter().filter(|one| one["file"] == file).map(|one| one["line"].as_u64().unwrap() as usize).collect();
            let is_known = |line: usize| {
                // The line itself, or the entry that it stands in.
                let mut depth = indentation(lines[line - 1]) + 1;
                (1..=line).rev().any(|at| {
                    let text = lines[at - 1];
                    if text.trim().is_empty() || indentation(text) >= depth {
                        return false;
                    }
                    depth = indentation(text);
                    announced.contains(&at) || things.iter().any(|name| text.trim_start().starts_with(&format!("{name}:")))
                })
            };
            // `components:` may become `components: {}`, and an entry may stand in brackets on one line.
            let stays_empty = |text: &str| came.iter().any(|(_, new)| new.starts_with(text.trim_end()) && new.contains("{}"));
            let holds = |text: &str| things.iter().any(|name| text.contains(&format!("{{ {name}: ")) || text.contains(&format!(", {name}: ")));
            if let Some((line, text)) = gone.iter().find(|(line, text)| !is_known(*line) && !stays_empty(text) && !holds(text)) {
                return Some(format!("line {line} went, and nobody said so: {text}"));
            }
            if came.len() > gone.len() {
                return Some("a removal wrote new lines".to_string());
            }
            // And nothing is announced that is still there.
            let is_there = announced.iter().find(|line| !gone.iter().any(|(at, _)| at == *line));
            is_there.map(|line| format!("line {line} was announced and did not go"))
        }
        May::Draw if file.ends_with(".layout.yaml") => (gone.len() > 40).then(|| "the drawing was written again".to_string()),
        May::Draw => (old != new).then(|| "the project changed".to_string()),
    }
}

/// How the lines are written: the same edit must do the same to each of them.
struct Dress {
    name: &'static str,
    on: fn(&str) -> String,
    off: fn(&str) -> String,
}

/// Another number of spaces before each line.
fn deeper(text: &str, spaces: fn(usize) -> usize) -> String {
    text.split_inclusive('\n').map(|line| " ".repeat(spaces(line.len() - line.trim_start_matches(' ').len())) + line.trim_start_matches(' ')).collect()
}

const DRESSES: [Dress; 6] = [
    // The first entry of a new top-level key stands two spaces deep in every file. Beside an entry at four, two could
    // not be read.
    Dress { name: "four spaces deep", on: |text| deeper(text, |spaces| spaces * 2), off: |text| deeper(text, |spaces| if spaces == 2 { 2 } else { spaces / 2 }) },
    Dress { name: "windows", on: |text| text.replace('\n', "\r\n"), off: |text| text.replace("\r\n", "\n") },
    Dress { name: "single \\r", on: |text| text.replace('\n', "\r"), off: |text| text.replace('\r', "\n") },
    Dress { name: "byte order mark", on: |text| format!("\u{feff}{text}"), off: |text| text.strip_prefix('\u{feff}').expect("the mark went").to_string() },
    Dress { name: "no last line end", on: |text| text.strip_suffix('\n').unwrap_or(text).to_string(), off: |text| format!("{text}\n") },
    Dress {
        name: "a comment behind every line",
        on: |text| text.split_inclusive('\n').map(|line| if line == "\n" { line.to_string() } else { line.replace('\n', "  # said\n") }).collect(),
        off: |text| text.replace("  # said", ""),
    },
];

fn try_all(work: &str, few: usize, dresses: &[Dress]) {
    let mut wrong = Vec::new();
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    for (n, project) in projects(work).into_iter().enumerate() {
        // The small wrong projects are much alike.
        if !dresses.is_empty() && project.name.contains("broken") && n % step(9) != 0 {
            continue;
        }
        let mut checker = edit_help::checker(project.file.parent().unwrap());
        for (k, Op { request, may }) in operations(&mut checker, &project, few).into_iter().enumerate() {
            // Six more edits for each: one operation of four is enough for every day.
            if !dresses.is_empty() && (n + k) % step(4) != 0 {
                continue;
            }
            let kind = request[0].as_object().unwrap().keys().next().unwrap().clone();
            let mut say = |why: String| {
                wrong.push(format!("{}: {request}: {why}", project.name));
            };
            let result = ask(&mut checker, &project.file, &ops(request.clone()));
            let after = Files::read(&project.file);
            let word = result.as_ref().map_or_else(|error| error["code"].as_str().unwrap().to_string(), |_| "done".to_string());
            *count.entry(format!("{kind}: {word}")).or_default() += 1;
            let project_name = project.file.file_name().unwrap().to_str().unwrap();
            match &result {
                Err(_) if after != project.first => say("it was refused, and a file changed".to_string()),
                Err(_) => {}
                Ok(answer) => {
                    if let Some(why) = too_much(&may, project_name, &project.first.project, &after.project, answer) {
                        say(why);
                    }
                    let layout_name = project_name.replace(".yaml", ".layout.yaml");
                    let empty = String::new();
                    let (old, new) = (project.first.layout.as_ref().unwrap_or(&empty), after.layout.as_ref().unwrap_or(&empty));
                    let of_layout = match &may {
                        May::Set | May::Unset | May::Add if old != new => Some("the drawing changed".to_string()),
                        May::Set | May::Unset | May::Add => None,
                        may => too_much(may, &layout_name, old, new, answer),
                    };
                    if let Some(why) = of_layout {
                        say(format!("layout: {why}"));
                    }
                    match ask(&mut checker, &project.file, &undo(answer)) {
                        Err(error) => say(format!("no undo: {error}")),
                        Ok(back) => {
                            if Files::read(&project.file) != project.first {
                                say("undo did not give the first files".to_string());
                            }
                            if ask(&mut checker, &project.file, &undo(&back)).is_err() || Files::read(&project.file) != after {
                                say("redo did not give the second files".to_string());
                            }
                        }
                    }
                }
            }
            for dress in dresses {
                project.first.map(dress.on).write(&project.file);
                let first = Files::read(&project.file);
                match (ask(&mut checker, &project.file, &ops(request.clone())), &result) {
                    (Ok(answer), Ok(_)) => {
                        let mut is = Files::read(&project.file);
                        is.project = (dress.off)(&is.project);
                        // A drawing that the edit made itself is written as usual.
                        if first.layout.is_some() {
                            is.layout = is.layout.as_deref().map(dress.off);
                        }
                        if is != after {
                            say(format!("{}: {:?}", dress.name, compare(&after.project, &is.project)));
                        }
                        if ask(&mut checker, &project.file, &undo(&answer)).is_err() || Files::read(&project.file) != first {
                            say(format!("{}: undo did not give the first files", dress.name));
                        }
                    }
                    (Err(a), Err(b)) if a["code"] == b["code"] => {}
                    (a, _) => say(format!("{}: another answer: {}", dress.name, a.map_or_else(|error| error.to_string(), |_| "done".to_string()))),
                }
            }
            project.first.write(&project.file);
        }
    }
    println!("{count:#?}");
    let first = wrong.iter().take(25).cloned().collect::<Vec<_>>().join("\n");
    assert!(wrong.is_empty(), "{} edits are wrong. The first ones:\n{first}", wrong.len());
}

/// `MECHMESH_ALL_EDITS=1` tries every value and every pair of ports. Without it, one of several.
fn step(usual: usize) -> usize {
    if std::env::var_os("MECHMESH_ALL_EDITS").is_some() { 1 } else { usual }
}

#[test]
fn every_operation_on_every_thing() {
    try_all("lines", step(41), &[]);
}

#[test]
fn the_same_in_files_that_are_written_in_other_ways() {
    try_all("dresses", step(97), &DRESSES);
}
