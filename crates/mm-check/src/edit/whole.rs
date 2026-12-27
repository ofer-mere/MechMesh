//! What a single value can do to whole things: `unset` takes none of them out, and another type or count of a part leaves
//! nothing behind that names what is not there any more.

use super::add::check_part_type;
use super::names::{copies, copy_name_is_free, entry, no_such_type, steps};
use super::scene::{Scene, shown, value_at};
use super::uses::InFile;
use super::{Kind, Plan, Refusal, Stop, Thing, UseLine};
use crate::report::{Finding, Level};
use crate::wiring::SHAPES;
use mm_format::Step;
use mm_format::edit::Change;
use mm_types::Value;
use std::collections::HashSet;

/// The places of the format that hold things with names, and what one of them is called. `*` is any name.
const GROUPS: [(&[&str], &str); 13] = [
    (&["components"], "part"),
    (&["links"], "link"),
    (&["bodies"], "body"),
    (&["flows"], "flow"),
    (&["variants"], "variant"),
    (&["scenarios"], "scenario"),
    (&["tests"], "test"),
    (&["accepted"], "accepted finding"),
    (&["world", "obstacles"], "obstacle"),
    (&["scenarios", "*", "tests"], "test"),
    (&["scenarios", "*", "events"], "event"),
    (&["components", "*", "has_ports"], "port"),
    (&["components", "*", "run", "programs"], "program"),
];

/// Keys below a part that hold several values, each with a name that is not fixed.
const SEVERAL: [&str; 6] = ["settings", "ports", "copies", "set", "env", "files"];

/// Findings that say: this names something that a type does not have.
const NOT_THERE: [&str; 9] = ["unknown-setting", "unknown-port", "unknown-port-setting", "unknown-way", "unknown-condition", "service-side", "bad-path", "wrong-kind", "payload"];

const BY_HAND: &str = "Remove or change these first";

fn is_in(at: &[Step], group: &[&str]) -> bool {
    at.len() >= group.len() && group.iter().zip(at).all(|(word, step)| *word == "*" || *step == Step::from(*word))
}

fn cannot(why: String) -> Refusal {
    Refusal::new("cannot-set", why)
}

/// How this thing goes out instead.
fn how(at: &[Step], group: &[&str], what: &str) -> String {
    match (at.get(group.len()), what) {
        (Some(name), "part" | "link" | "body") => format!("To take out the whole {what}, use remove: remove {name}"),
        (None, "part" | "link" | "body") => "Use remove for each of them".to_string(),
        _ => format!("remove takes out parts, links and bodies. Take out {} {what} in a text editor", if what.starts_with(['a', 'e', 'o']) { "an" } else { "a" }),
    }
}

/// May `unset` take out what stands at `at`? `cuts` is all that would go.
pub(super) fn check_unset(project: &Value, at: &[Step], cuts: &[Vec<Step>]) -> Result<(), Refusal> {
    let Some(highest) = cuts.iter().filter(|cut| at.starts_with(cut)).map(Vec::len).min() else { return Ok(()) };
    if let Some((group, what)) = GROUPS.iter().find(|(group, _)| is_in(at, group) && highest <= group.len() + 1) {
        let holds =
            if highest <= group.len() { format!("'{}' holds things of their own", shown(&at[..highest])) } else { format!("this would take out the {what} {}", at[group.len()]) };
        return Err(cannot(format!("unset takes out one value, and {holds}. {}", how(&at[..highest], group, what))));
    }
    let is_group = matches!(at, [.., above, Step::Key(last)] if SEVERAL.contains(&last.as_str()) && *above != Step::from("settings"));
    if is_group && value_at(project, at).is_some_and(|value| value.as_map().is_some()) {
        let why = format!("unset takes out one value, and '{}' holds several. Take them out one by one", shown(at));
        return Err(cannot(format!("{why}. {}", what_instead(at).unwrap_or_default())));
    }
    Ok(())
}

/// Behind the sentence that something must be there: how to take out the thing that cannot be without it.
pub(super) fn what_instead(at: &[Step]) -> Option<String> {
    let (group, what) = GROUPS.iter().filter(|(group, _)| is_in(at, group) && at.len() > group.len()).max_by_key(|(group, _)| group.len())?;
    Some(how(at, group, what))
}

/// Other places name what would not be there any more. Nobody offers to take them out: they are about other things.
fn named(text: String, mut uses: Vec<UseLine>) -> Stop {
    uses.sort_by_key(|one| one.line);
    let places = if uses.len() == 1 { "place" } else { "places" };
    let refusal = Refusal::new("has-uses", format!("{text} in {} {places}. {BY_HAND}", uses.len()));
    Refusal { uses: Some(uses), ..refusal }.into()
}

/// Another number of copies. `new` is 0 when the part shall have none.
pub(super) fn check_count(scene: &Scene, name: &str, new: i128) -> Result<(), Stop> {
    let project = &scene.project.data;
    let old = copies(project, name).len() as i128;
    for n in old + 1..=new.min(super::names::MOST_COPIES) {
        copy_name_is_free(project, Kind::Part, &format!("{name}{n}"), &[])?;
    }
    let gone: Vec<String> = (new.max(0) + 1..=old).map(|n| format!("{name}{n}")).collect();
    let all = scene.uses()?;
    let uses: Vec<UseLine> =
        all.iter().filter(|one| one.file != InFile::Layout && one.names_one_of(Kind::Part, &gone)).map(|one| UseLine { goes: false, ..one.use_line(scene) }).collect();
    if uses.is_empty() {
        return Ok(());
    }
    let what = if let [one] = &gone[..] { format!("{one} would go, and it is used") } else { format!("{} would go, and they are used", gone.join(", ")) };
    Err(named(what, uses))
}

/// Another type for a part or a link. The type of a link stands behind the word for its shape.
pub(super) fn change_type(on: &Thing, typed: &str, scene: &mut Scene) -> Result<Plan, Stop> {
    let at = entry(&scene.project.data, on, "change")?;
    let type_ = typed.trim();
    let project = if on.kind == Kind::Part {
        check_part_type(scene, type_)?;
        vec![Change::Put { at: [&at[..], &steps(&["type"])].concat(), value: Value::from(type_) }]
    } else {
        another_link_type(on, &at, type_, scene)?
    };
    let mut changed = scene.project.data.clone();
    for change in &project {
        match change {
            Change::Put { at, value } => super::scene::put(&mut changed, at, value.clone()),
            Change::RenameKey { at, name } => {
                let value = value_at(&changed, at).cloned().unwrap_or_else(|| Value::from(type_));
                super::scene::cut(&mut changed, at);
                super::scene::put(&mut changed, &[&at[..at.len() - 1], &steps(&[name])].concat(), value);
            }
            Change::Append { .. } | Change::Remove { .. } => {}
        }
    }
    let known: HashSet<String> = scene.findings(&scene.project.data.clone()).iter().map(Finding::to_string).collect();
    let runs = value_at(&changed, &at).is_some_and(|part| part.has("run"));
    let is_new = |one: &&Finding| one.level == Level::Error && NOT_THERE.contains(&one.rule.as_str()) && (runs || one.rule != "payload") && !known.contains(&one.to_string());
    let mut uses: Vec<UseLine> = Vec::new();
    for one in scene.findings(&changed).iter().filter(is_new) {
        let line = scene.project.line(&place_of(&scene.project.data, one));
        // The list of what there is instead is long, and a person asks the library for it.
        let what = one.message.split(". It has: ").next().unwrap_or_default();
        let text = format!("{}: {what}", one.at.place);
        if !uses.iter().any(|other| other.line == line && other.text == text) {
            uses.push(UseLine { file: scene.project.name.clone(), line, text, goes: false });
        }
    }
    if !uses.is_empty() {
        return Err(named(format!("{type_} does not have what is used"), uses));
    }
    Ok(Plan { title: format!("Change type of {}", on.path), project, ..Plan::default() })
}

fn another_link_type(on: &Thing, at: &[Step], type_: &str, scene: &mut Scene) -> Result<Vec<Change>, Stop> {
    let shape = scene.system(|model, _, project| match super::names::definition(model, type_) {
        None => Err(no_such_type(model, project, "type of link", type_)),
        Some(d) if d.text("kind") != "link" => Err(Refusal::new("no-such-thing", format!("{type_} is a type of part, not of a link"))),
        Some(d) => Ok(d.text("shape").to_string()),
    })??;
    let link = value_at(&scene.project.data, at).unwrap_or(&Value::Bool(false));
    let Some(old) = SHAPES.into_iter().find(|shape| link.has(shape)) else { return Err(cannot(format!("{} has no type", on.path)).into()) };
    if (old == "service") != (shape == "service") {
        let why = format!("{} is a {old}, and {type_} is a {shape}. A service lists its ports by side, so remove the link and connect the ports again", on.path);
        return Err(cannot(why).into());
    }
    if shape == "cable" && link.list("ports").len() != 2 {
        return Err(cannot(format!("a cable joins two ports, and {} has {}", on.path, link.list("ports").len())).into());
    }
    let place = [at, &steps(&[old])].concat();
    let mut project = vec![Change::Put { at: place.clone(), value: Value::from(type_) }];
    if old != shape {
        project.push(Change::RenameKey { at: place, name: shape });
    }
    Ok(project)
}

/// Where the project file holds what this finding is about, as near as its words say.
fn place_of(project: &Value, finding: &Finding) -> Vec<Step> {
    let place = finding.at.place.as_str();
    if finding.rule == "bad-path" {
        if let Some((variant, _)) = project.map("variants").iter().find(|(_, changes)| changes.has(place)) {
            return steps(&["variants", variant, place]);
        }
    }
    let first = place.split(['.', '/', ' ']).next().unwrap_or("");
    let mut at = if let Some((counted, _)) = super::names::copy_of(project, first) {
        steps(&["components", counted, "copies", first])
    } else if project.map("components").contains_key(first) {
        steps(&["components", first])
    } else if project.map("links").contains_key(first) {
        steps(&["links", first])
    } else {
        // `scenarios.day.events[2]` counts from 1.
        let words = place.split(['.', '[']).map(|word| match word.strip_suffix(']').and_then(|n| n.parse::<usize>().ok()) {
            Some(n) => Step::from(n.saturating_sub(1)),
            None => Step::from(word),
        });
        let at: Vec<Step> = words.collect();
        // A test beside the scenarios counts in each of them.
        return if at.len() > 3 && value_at(project, &at).is_none() { at[2..].to_vec() } else { at };
    };
    // Most sentences put the name of the key into quotes: `gps has no setting 'accuracy'`.
    let quoted = finding.message.split('\'').nth(1).unwrap_or("");
    let below = |at: &[Step]| {
        let port = place.split_once('.').map_or("", |(_, port)| port);
        let ways = [vec![quoted], vec!["settings", quoted], vec!["ports", port, quoted], vec!["ports", port], vec!["run", "files", quoted]];
        ways.into_iter().map(|words| [at, &steps(&words)].concat()).find(|at| value_at(project, at).is_some())
    };
    if let Some(found) = below(&at) {
        return found;
    }
    // Not written for this copy, so it is in the part for all of them.
    if at.get(2) == Some(&Step::from("copies")) {
        at.truncate(2);
        return below(&at).unwrap_or(at);
    }
    at
}
