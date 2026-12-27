//! `edit` decides with the same functions as the answers that a person saw before. If the two ever disagreed, the app
//! would offer something that is refused then.

mod edit_help;

use edit_help::{Files, as_json, ask, ops, projects};
use serde_json::{Value as Json, json};
use std::collections::BTreeSet;

fn step(usual: usize) -> usize {
    if std::env::var_os("MECHMESH_ALL_EDITS").is_some() { 1 } else { usual }
}

/// The findings about these things, without the lines. `fits` does not look at the variants.
fn about(view: &Json, things: &[&Json]) -> BTreeSet<String> {
    let all = view["findings"]["findings"].as_array().unwrap().iter().filter(|item| things.contains(&&item["on"]) && item["variant"].is_null());
    all.map(|item| format!("{} {} {}", item["level"], item["rule"], item["text"])).collect()
}

/// The answer tells what `fits` said about a mistake.
fn says(answer: &Json, text: &Json) -> bool {
    let wanted = format!("{}. `mechmesh check` reports it", text.as_str().unwrap());
    answer["notes"].as_array().unwrap().iter().any(|note| *note == wanted.as_str())
}

/// `connect` does what `fits` offers and refuses what `fits` refuses, for a new link and for one more port.
#[test]
fn connect_and_fits() {
    let mut wrong = Vec::new();
    let mut count = [0, 0];
    for project in projects("agree-connect") {
        let mut checker = edit_help::checker(project.file.parent().unwrap());
        let view = as_json(&checker.view(&project.file).unwrap());
        let ports: Vec<Json> = view["values"]["things"].as_array().unwrap().iter().map(|one| one["on"].clone()).filter(|on| on["kind"] == "port").collect();
        let few = if ports.len() > 12 { step(17) } else { 1 };
        for from in ports.iter().step_by(few) {
            let (text, is_ok) = checker.fits_answer(&project.file, from["path"].as_str().unwrap(), None).unwrap();
            if !is_ok {
                continue;
            }
            let fits: Json = serde_json::from_str(&text).unwrap();
            for end in fits["ok"]["ends"].as_array().unwrap().iter().step_by(few) {
                let request = match end["on"]["kind"].as_str().unwrap() {
                    "link" => json!([{ "connect": { "port": from, "link": end["on"] } }]),
                    _ => json!([{ "connect": { "ports": [from, end["on"]] } }]),
                };
                let done = ask(&mut checker, &project.file, &ops(request.clone()));
                let may = end["verdict"] != "no";
                count[usize::from(may)] += 1;
                match &done {
                    Ok(_) if !may => wrong.push(format!("{}: fits says no, and it was done: {request}: {}", project.name, end["text"])),
                    Err(error) if may && error["code"] != "cannot-edit-here" => {
                        wrong.push(format!("{}: fits says {}, and it was refused: {request}: {error}", project.name, end["verdict"]))
                    }
                    Err(error) if !may && !["no-link-fits", "inside-an-assembly"].contains(&error["code"].as_str().unwrap()) => {
                        wrong.push(format!("{}: {request}: {error}", project.name))
                    }
                    Ok(answer) if end["verdict"] == "mistake" && !says(answer, &end["text"]) => {
                        wrong.push(format!("{}: {request}: a mistake, and the notes are {}", project.name, answer["notes"]))
                    }
                    Ok(answer) if end["on"]["kind"] == "port" => {
                        let name = answer["names"][0].as_str().unwrap();
                        let link = answer["result"]["view"]["links"].as_array().unwrap().iter().find(|link| link["path"] == name).unwrap_or_else(|| panic!("no {name}"));
                        if link["type"] != end["types"][0] {
                            wrong.push(format!("{}: {request}: {} is not the first of {}", project.name, link["type"], end["types"]));
                        }
                        // A link that fits brings no finding with it.
                        let on = json!({ "kind": "link", "path": name });
                        let new: Vec<String> = about(&answer["result"], &[&on]).into_iter().filter(|text| text.starts_with("\"error") || text.starts_with("\"warning")).collect();
                        if end["verdict"] == "fits" && !new.is_empty() {
                            wrong.push(format!("{}: {request}: fits, and yet {new:?}", project.name));
                        }
                    }
                    _ => {}
                }
                if done.is_ok() {
                    project.first.write(&project.file);
                }
            }
        }
    }
    println!("{} were refused and {} done", count[0], count[1]);
    assert!(count[0] > 100 && count[1] > 100);
    assert!(wrong.is_empty(), "{} are wrong. The first ones:\n{}", wrong.len(), wrong.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}

/// `replug` takes the ends that `fits --without` offers with the type of the link, and no other ones.
#[test]
fn replug_and_fits() {
    let mut wrong = Vec::new();
    let mut backs = 0;
    let mut count = [0, 0];
    for project in projects("agree-replug") {
        let mut checker = edit_help::checker(project.file.parent().unwrap());
        let view = as_json(&checker.view(&project.file).unwrap());
        let cables = view["view"]["links"].as_array().unwrap().iter().filter(|link| link["shape"] == "cable" && !link["path"].as_str().unwrap().contains('/'));
        for link in cables {
            let ends: Vec<String> =
                link["ends"].as_array().unwrap().iter().map(|end| format!("{}.{}", end["part"].as_str().unwrap_or(""), end["port"].as_str().unwrap_or(""))).collect();
            let [stays, moves] = &ends[..] else { continue };
            let path = link["path"].as_str().unwrap();
            let (text, is_ok) = checker.fits_answer(&project.file, stays, Some(path)).unwrap();
            if !is_ok {
                continue;
            }
            let fits: Json = serde_json::from_str(&text).unwrap();
            let all: Vec<&Json> = fits["ok"]["ends"].as_array().unwrap().iter().filter(|end| end["on"]["kind"] == "port" && end["on"]["path"] != moves.as_str()).collect();
            let few = if all.len() > 40 { step(13) } else { 1 };
            for end in all.into_iter().step_by(few) {
                let request = json!([{ "replug": { "link": { "kind": "link", "path": path }, "from": { "kind": "port", "path": moves }, "to": end["on"] } }]);
                let done = ask(&mut checker, &project.file, &ops(request.clone()));
                let may = end["types"].as_array().unwrap().contains(&link["type"]);
                count[usize::from(may)] += 1;
                match &done {
                    Ok(_) if !may => wrong.push(format!("{}: fits does not offer it, and it was done: {request}: {end}", project.name)),
                    Err(error) if may && error["code"] != "cannot-edit-here" => wrong.push(format!("{}: fits offers it, and it was refused: {request}: {error}", project.name)),
                    _ => {}
                }
                if done.is_ok() {
                    // And back again: the same bytes, when the first port may be taken at all.
                    let back = json!([{ "replug": { "link": { "kind": "link", "path": path }, "from": end["on"], "to": { "kind": "port", "path": moves } } }]);
                    if ask(&mut checker, &project.file, &ops(back)).is_ok() {
                        backs += 1;
                        assert_eq!(Files::read(&project.file).project, project.first.project, "{}: {request} and back", project.name);
                    }
                    project.first.write(&project.file);
                }
            }
        }
    }
    println!("{} were refused and {} done", count[0], count[1]);
    assert!(count[0] > 50 && count[1] > 10 && backs > 10);
    assert!(wrong.is_empty(), "{} are wrong. The first ones:\n{}", wrong.len(), wrong.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}

/// `set` writes every value that says `can_set`, and refuses every other one with the sentence of `why_not`.
/// The text of the value is written again, so the system must be the same afterwards.
#[test]
fn set_and_can_set() {
    let mut wrong = Vec::new();
    let mut count = [0, 0];
    for project in projects("agree-set") {
        let mut checker = edit_help::checker(project.file.parent().unwrap());
        let view = as_json(&checker.view(&project.file).unwrap());
        let things = view["values"]["things"].as_array().unwrap();
        let all: Vec<(&Json, &Json)> = things.iter().flat_map(|one| one["values"].as_array().unwrap().iter().map(move |value| (&one["on"], value))).collect();
        let few = if all.len() > 150 { step(17) } else { step(3) };
        for (on, value) in all.into_iter().step_by(few) {
            let Some(typed) = value["text"].as_str() else { continue };
            let request = json!([{ "set": { "on": on, "key": value["key"], "typed": typed } }]);
            let done = ask(&mut checker, &project.file, &ops(request.clone()));
            let may = value["can_set"] == true;
            count[usize::from(may)] += 1;
            match &done {
                Ok(_) if !may => wrong.push(format!("{}: can_set is false, and it was done: {request}", project.name)),
                Err(error) if may && error["code"] != "cannot-edit-here" => wrong.push(format!("{}: can_set is true, and it was refused: {request}: {error}", project.name)),
                Err(error) if !may && !error["text"].as_str().unwrap().contains(value["why_not"].as_str().unwrap()) => {
                    wrong.push(format!("{}: {request}: {error} has not the reason {}", project.name, value["why_not"]))
                }
                Ok(answer) => {
                    let same = answer["result"]["values"]["things"].as_array().unwrap().iter().find(|one| one["on"] == *on);
                    let now = same.and_then(|one| one["values"].as_array()?.iter().find(|one| one["key"] == value["key"]).cloned());
                    if now.as_ref().is_none_or(|now| now["text"] != value["text"] || now["from"] != "project") {
                        wrong.push(format!("{}: {request}: afterwards it is {now:?}", project.name));
                    }
                }
                _ => {}
            }
            if done.is_ok() {
                project.first.write(&project.file);
            }
            assert_eq!(Files::read(&project.file), project.first);
        }
    }
    println!("{} were refused and {} done", count[0], count[1]);
    assert!(count[0] > 50 && count[1] > 100);
    assert!(wrong.is_empty(), "{} are wrong. The first ones:\n{}", wrong.len(), wrong.iter().take(14).cloned().collect::<Vec<_>>().join("\n"));
}
