//! `mechmesh edit`: change a project, in words that a person can type or with a request of a program.

use crate::Folders;
use crate::fail;
use crate::library::print_answer;
use clap::{Args, Subcommand};
use mm_check::Checker;
use mm_check::edit::{answer_of, break_lock, check_patch};
use serde_json::{Value as Json, json};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

#[derive(Args)]
pub struct Edit {
    /// A project file, or a folder with a project.yaml.
    target: PathBuf,
    #[command(subcommand)]
    operation: Option<Operation>,
    /// Do what a request in this file asks for. - reads it from the standard input. The form is described in proto/. The answer is always JSON.
    #[arg(long, value_name = "FILE")]
    request: Option<PathBuf>,
    /// Remove the lock that a program has left behind when it was stopped in the middle of an edit.
    #[arg(long)]
    break_lock: bool,
    /// Do everything but write.
    #[arg(long, global = true)]
    dry_run: bool,
    /// Print the answer as JSON. Keep it to undo the edit with take-back.
    #[arg(long, global = true)]
    json: bool,
    #[command(flatten)]
    folders: Folders,
}

/// Things are named as in the project: gps, gps.uart, gps_computer. Write body:robot if a part has the same name.
#[derive(Subcommand)]
enum Operation {
    /// Add a part, for example lib/gps-receiver.
    AddPart {
        #[arg(value_name = "TYPE")]
        type_: String,
        #[arg(long)]
        name: Option<String>,
        /// The body that carries it.
        #[arg(long)]
        body: Option<String>,
    },
    /// Add a body, which can carry parts.
    AddBody {
        #[arg(long)]
        name: Option<String>,
    },
    /// Join two or more ports with a new link, or add one port to a link that is there.
    Connect {
        #[arg(required = true)]
        ports: Vec<String>,
        /// The type of the link, for example lib/serial-cable. Without it, the usual one.
        #[arg(long = "type", value_name = "TYPE")]
        type_: Option<String>,
        #[arg(long)]
        name: Option<String>,
        /// Only for a service: the side of each port, in the same order.
        #[arg(long, value_delimiter = ',', value_name = "SIDE,SIDE")]
        sides: Option<Vec<String>>,
        /// Add the port to this bus, air or service.
        #[arg(long, conflicts_with_all = ["type_", "name", "sides"])]
        link: Option<String>,
        /// Only with --link, for a service: the side of the port.
        #[arg(long, requires = "link")]
        side: Option<String>,
    },
    /// Move one end of a link to another port. The link keeps everything else.
    Replug { link: String, from: String, to: String },
    /// Take a port off a bus, an air or a service.
    Disconnect { port: String, link: String },
    /// Remove things.
    Remove {
        #[arg(required = true)]
        things: Vec<String>,
        /// Remove also what names them: links, events, tests. Without this, such places are only listed.
        #[arg(long)]
        with_uses: bool,
    },
    /// Give a thing another name, everywhere.
    Rename { thing: String, name: String },
    /// Set a value: the thing, the names of the key, and the value. For example: set gps.uart baud 115200
    Set {
        /// The thing. project stands for the project itself.
        thing: String,
        #[arg(required = true, num_args = 2.., allow_hyphen_values = true, value_name = "KEY... VALUE")]
        words: Vec<String>,
    },
    /// Take a value out of the project, so that the usual one counts again.
    Unset {
        thing: String,
        #[arg(required = true)]
        key: Vec<String>,
    },
    /// Say where a box sits in the drawing, or forget all places.
    Place {
        #[arg(required_unless_present = "forget")]
        thing: Option<String>,
        #[arg(allow_hyphen_values = true, required_unless_present = "forget")]
        x: Option<String>,
        #[arg(allow_hyphen_values = true, required_unless_present = "forget")]
        y: Option<String>,
        #[arg(long, conflicts_with = "thing")]
        forget: bool,
    },
    /// Undo an edit. The file holds its answer, as --json printed it.
    TakeBack { answer: PathBuf },
}

/// The largest request that is read.
const MOST: u64 = 256 * 1024 * 1024;

/// Another program holds the lock: wait a moment. The only place in this program that waits.
fn wait() {
    std::thread::sleep(Duration::from_millis(50));
}

pub fn run(edit: Edit) -> ExitCode {
    let Edit { target, mut operation, request, break_lock: is_breaking, mut dry_run, mut json, folders } = edit;
    if let Some(Operation::Set { words, .. }) = &mut operation {
        // A value may begin with a minus, so clap leaves the options behind it among the words.
        words.retain(|word| match word.as_str() {
            "--json" => {
                json = true;
                false
            }
            "--dry-run" => {
                dry_run = true;
                false
            }
            _ => true,
        });
        if let Some(word) = words.iter().find(|word| word.starts_with("--")) {
            return fail(&format!("set has no option {word}"));
        }
        if words.len() < 2 {
            return fail("set needs a key and a value");
        }
    }
    let mut checker = folders.checker();
    let target = target_file(&target);
    match (operation, request, is_breaking) {
        (None, None, true) => broken(&target, json),
        (None, Some(file), false) => match read(&file) {
            Ok(request) => show(checker.edit(&target, &request, dry_run, &mut wait), true, false, |_| String::new()),
            Err(why) => fail(&why),
        },
        (Some(operation), None, false) => {
            let removes = matches!(operation, Operation::Remove { .. });
            let answer_file = if let Operation::TakeBack { answer } = &operation { Some(answer.clone()) } else { None };
            match request_of(operation, &target, &mut checker) {
                Ok(request) => {
                    show(checker.edit(&target, &request.to_string(), dry_run, &mut wait).map(|answer| with_the_file(answer, answer_file.as_deref())), json, removes, |ok| {
                        done(ok, dry_run)
                    })
                }
                Err(why) => fail(&why),
            }
        }
        _ => fail("give one operation, or --request, or --break-lock"),
    }
}

/// A patch that does not fit is a fault of the file that the person named.
fn with_the_file((answer, is_ok): (String, bool), file: Option<&Path>) -> (String, bool) {
    let Some(file) = file.filter(|_| !is_ok) else { return (answer, is_ok) };
    let mut read: Json = serde_json::from_str(&answer).unwrap_or_default();
    if read["error"]["code"] != "bad-patch" {
        return (answer, is_ok);
    }
    let text = format!("{}: {}", file.display(), words(&read["error"]["text"]));
    read["error"]["text"] = json!(text);
    (read.to_string(), is_ok)
}

/// Symbolic links are not followed here: the edit itself refuses a project file that is one.
fn target_file(target: &Path) -> PathBuf {
    match target.file_name().filter(|_| !target.is_dir()) {
        Some(name) => mm_check::resolve(target.parent().filter(|folder| !folder.as_os_str().is_empty()).unwrap_or(Path::new("."))).join(name),
        None => mm_check::resolve(target),
    }
}

fn read(file: &Path) -> Result<String, String> {
    let mut text = String::new();
    let read = if file == Path::new("-") {
        io::stdin().take(MOST).read_to_string(&mut text)
    } else {
        std::fs::File::open(file).and_then(|open| open.take(MOST).read_to_string(&mut text))
    };
    read.map(|_| text).map_err(|e| format!("{} cannot be read: {e}", file.display()))
}

/// The answer of an earlier edit holds the patch that takes it back.
fn take_back(file: &Path) -> Result<Json, String> {
    let no_answer = |why: &str| format!("{} is no answer of an edit: {why}", file.display());
    let mut answer: Json = serde_json::from_str(&read(file)?).map_err(|e| no_answer(&e.to_string()))?;
    let patch = answer.pointer_mut("/ok/patch").map(Json::take).filter(|patch| !patch.is_null());
    let patch = patch.ok_or_else(|| no_answer("it has no patch, so there is nothing to undo"))?;
    check_patch(&patch).map_err(|why| no_answer(&why))?;
    Ok(json!({ "form": "edit-1", "take_back": patch }))
}

fn request_of(operation: Operation, target: &Path, checker: &mut Checker) -> Result<Json, String> {
    if let Operation::TakeBack { answer } = &operation {
        return take_back(answer);
    }
    let mut thing = |name: &str| checker.thing_called(target, name).map(|thing| json!(thing));
    let port = |name: &String| json!({ "kind": "port", "path": name.strip_prefix("port:").unwrap_or(name) });
    let link = |name: &String| json!({ "kind": "link", "path": name.strip_prefix("link:").unwrap_or(name) });
    let op = match operation {
        Operation::AddPart { type_, name, body } => json!({ "add-part": { "type": type_, "name": name, "body": body } }),
        Operation::AddBody { name } => json!({ "add-body": { "name": name } }),
        Operation::Connect { ports, link: Some(on), side, .. } => match &ports[..] {
            [one] => json!({ "connect": { "port": port(one), "link": link(&on), "side": side } }),
            _ => return Err("connect --link takes one port".to_string()),
        },
        Operation::Connect { ports, type_, name, sides, .. } => {
            if ports.len() < 2 {
                return Err("a link needs at least two ports. Or give one port and --link".to_string());
            }
            json!({ "connect": { "ports": ports.iter().map(port).collect::<Vec<_>>(), "type": type_, "name": name, "sides": sides } })
        }
        Operation::Replug { link: on, from, to } => json!({ "replug": { "link": link(&on), "from": port(&from), "to": port(&to) } }),
        Operation::Disconnect { port: from, link: on } => json!({ "disconnect": { "port": port(&from), "link": link(&on) } }),
        Operation::Remove { things, with_uses } => {
            json!({ "remove": { "things": things.iter().map(|name| thing(name)).collect::<Result<Vec<_>, _>>()?, "with_uses": with_uses } })
        }
        Operation::Rename { thing: on, name } => json!({ "rename": { "on": thing(&on)?, "name": name } }),
        Operation::Set { thing: on, mut words } => {
            let typed = words.pop();
            json!({ "set": { "on": thing(&on)?, "key": words, "typed": typed } })
        }
        Operation::Unset { thing: on, key } => json!({ "unset": { "on": thing(&on)?, "key": key } }),
        Operation::Place { forget: true, .. } => json!({ "place": { "forget": true } }),
        Operation::Place { thing: on, x, y, .. } => {
            let number = |text: Option<String>| {
                let text = text.unwrap_or_default();
                serde_json::from_str::<serde_json::Number>(&text).map_err(|_| format!("'{text}' is no number"))
            };
            json!({ "place": { "places": [{ "on": thing(&on.unwrap_or_default())?, "at": [number(x)?, number(y)?] }] } })
        }
        Operation::TakeBack { .. } => return Err("take-back stands alone".to_string()),
    };
    // What the person did not say is left out.
    let op: serde_json::Map<String, Json> = op.as_object().into_iter().flatten().map(|(name, facts)| (name.clone(), without_nothing(facts))).collect();
    Ok(json!({ "form": "edit-1", "ops": [op] }))
}

fn without_nothing(facts: &Json) -> Json {
    facts.as_object().into_iter().flatten().filter(|(_, value)| !value.is_null()).map(|(key, value)| (key.clone(), value.clone())).collect()
}

/// Print an answer of an edit or of `new`: as it is, or in words. `removes`: the option --with-uses can help. `in_words`
/// gets the inside of `ok`.
pub fn show(answer: Result<(String, bool), String>, is_json: bool, removes: bool, in_words: impl Fn(&Json) -> String) -> ExitCode {
    let (answer, is_ok) = match answer {
        Ok(answer) => answer,
        Err(why) => return fail(&why),
    };
    if is_json {
        return print_answer(&answer, is_ok);
    }
    let answer: Json = serde_json::from_str(&answer).unwrap_or_default();
    if is_ok {
        let ok = &answer["ok"];
        return print_answer(&(in_words(ok) + &lines(&ok["notes"], |note| format!("\n  Note: {}", words(note)))), true);
    }
    let error = &answer["error"];
    let uses = lines(&error["uses"], |one| {
        format!("\n  {}:{}: {}{}", words(&one["file"]), one["line"], words(&one["text"]), if !removes || one["goes"] == true { "" } else { " (stays)" })
    });
    let hint = match error["code"].as_str() {
        Some("has-uses") if removes => "\nWith --with-uses these go too.",
        // Not for a link or a folder with the name of the lock: nobody removes that but a person.
        Some("busy") if !words(&error["text"]).ends_with("by hand") => "\nmechmesh edit PROJECT --break-lock removes it.",
        _ => "",
    };
    let _ = writeln!(io::stderr(), "mechmesh: {}{uses}{hint}", words(&error["text"]));
    ExitCode::from(1)
}

fn words(text: &Json) -> &str {
    text.as_str().unwrap_or("")
}

fn lines(list: &Json, line: impl Fn(&Json) -> String) -> String {
    list.as_array().into_iter().flatten().map(line).collect()
}

fn done(ok: &Json, is_dry: bool) -> String {
    let title = format!("{}{}", words(&ok["title"]), if is_dry { " (nothing was written)" } else { "" });
    title + &lines(&ok["gone"], |one| format!("\n  Gone: {}:{}: {}", words(&one["file"]), one["line"], words(&one["text"])))
}

fn broken(target: &Path, is_json: bool) -> ExitCode {
    let file = if target.is_dir() { target.join("project.yaml") } else { target.to_path_buf() };
    match break_lock(&file) {
        Ok(what) => print_answer(&what, true),
        Err(stop) => show(answer_of(stop), is_json, false, |_| String::new()),
    }
}
