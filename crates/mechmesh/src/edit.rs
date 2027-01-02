//! `mechmesh edit`: change a project, in words that a person can type or with a request of a program.

use crate::Folders;
use crate::fail;
use crate::library::print_answer;
use clap::{Args, Parser, Subcommand};
use mm_check::Checker;
use mm_check::edit::{Kind, Stop, Thing, UNDO_BRINGS_IT_BACK, answer_of, break_lock, check_patch};
use serde_json::{Value as Json, json};
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

#[derive(Args)]
#[command(after_help = "Join several operations with --and: all of them are done, or none.\n  add-body --name robot --and set gps body robot")]
pub struct Edit {
    /// A project file, or a folder with a project.yaml.
    target: PathBuf,
    #[command(subcommand)]
    operation: Option<Operation>,
    /// Do what a request in this file asks for. - reads it from the standard input. The form is described in proto/. The answer is always JSON.
    #[arg(long, value_name = "FILE")]
    request: Option<PathBuf>,
    /// After a program was stopped in the middle of an edit: bring the files into one state, and remove its lock.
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

/// What stands behind an `--and`: one more operation, with the options that every operation has.
#[derive(Parser)]
#[command(name = "mechmesh edit PROJECT", no_binary_name = true, disable_version_flag = true)]
struct More {
    #[command(subcommand)]
    operation: Operation,
    #[arg(long, global = true)]
    dry_run: bool,
    #[arg(long, global = true)]
    json: bool,
}

/// Between two operations that are done together.
const AND: &str = "--and";

fn is_edit(words: &[OsString]) -> bool {
    words.get(1).is_some_and(|word| word == "edit")
}

/// The words of the command line up to the first `--and`. The operations behind it are read by [`run`]: the words of a
/// command can hold only one.
pub fn first_operation(mut words: Vec<OsString>) -> Vec<OsString> {
    if is_edit(&words) {
        words.truncate(words.iter().position(|word| word == AND).unwrap_or(words.len()));
    }
    words
}

/// The operations behind each `--and`.
fn more_operations(words: Vec<OsString>) -> Result<Vec<More>, String> {
    let mut parts = words.split(|word| word == AND);
    let _first = parts.next();
    let read = |part: &[OsString]| match part {
        [] => Err(NOT_BETWEEN.to_string()),
        words => Ok(More::try_parse_from(words).unwrap_or_else(|e| e.exit())),
    };
    parts.map(read).collect()
}

const NOT_BETWEEN: &str = "--and stands between two operations, for example: add-body --name robot --and set gps body robot";

/// Another program holds the lock: wait a moment. The only place in this program that waits.
fn wait() {
    std::thread::sleep(Duration::from_millis(50));
}

pub fn run(edit: Edit) -> ExitCode {
    let Edit { target, operation, request, break_lock: is_breaking, mut dry_run, mut json, folders } = edit;
    let more = match more_operations(std::env::args_os().collect()) {
        Ok(more) if more.is_empty() || operation.is_some() => more,
        Ok(_) => return fail(NOT_BETWEEN),
        Err(why) => return fail(&why),
    };
    let mut operations = Vec::from_iter(operation);
    for one in more {
        (dry_run, json) = (dry_run || one.dry_run, json || one.json);
        operations.push(one.operation);
    }
    for operation in &mut operations {
        if let Err(why) = take_options(operation, &mut json, &mut dry_run) {
            return fail(&why);
        }
    }
    let mut checker = folders.checker();
    let target = target_file(&target);
    match (&operations[..], request, is_breaking) {
        ([], None, true) => broken(&target, json),
        ([], Some(file), false) => match read(&file) {
            Ok(request) => show(checker.edit(&target, &request, dry_run, &mut wait), true, false, |_| String::new()),
            Err(why) => fail(&why),
        },
        ([_, ..], None, false) => {
            let removes = operations.iter().any(|one| matches!(one, Operation::Remove { .. }));
            let more = operations.len() - 1;
            let answer_file = operations.iter().find_map(|one| if let Operation::TakeBack { answer } = one { Some(answer.clone()) } else { None });
            let answer = match request_of(operations, &target, &mut checker) {
                Ok(request) => checker.edit(&target, &request.to_string(), dry_run, &mut wait),
                Err(stop) => answer_of(stop),
            };
            let answer = match answer_file {
                Some(file) => answer.map(|answer| with_the_file(answer, &file)),
                None => answer,
            };
            show(answer, json, removes, |ok| done(ok, more, dry_run))
        }
        _ => fail("give one operation, or --request, or --break-lock"),
    }
}

/// A value may begin with a minus, so clap leaves the options behind it among the words of `set`.
fn take_options(operation: &mut Operation, json: &mut bool, dry_run: &mut bool) -> Result<(), String> {
    let Operation::Set { words, .. } = operation else { return Ok(()) };
    words.retain(|word| match word.as_str() {
        "--json" => {
            *json = true;
            false
        }
        "--dry-run" => {
            *dry_run = true;
            false
        }
        _ => true,
    });
    if let Some(word) = words.iter().find(|word| word.starts_with("--")) {
        return Err(format!("set has no option {word}. A value that begins with -- can only be given with --request"));
    }
    if words.len() < 2 { Err("set needs a key and a value".to_string()) } else { Ok(()) }
}

/// A patch that does not fit is a fault of the file that the person named.
fn with_the_file((answer, is_ok): (String, bool), file: &Path) -> (String, bool) {
    let mut read: Json = serde_json::from_str(&answer).unwrap_or_default();
    if is_ok || read["error"]["code"] != "bad-patch" {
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

fn request_of(operations: Vec<Operation>, target: &Path, checker: &mut Checker) -> Result<Json, Stop> {
    if operations.iter().any(|one| matches!(one, Operation::TakeBack { .. })) {
        return take_back(operations);
    }
    // What an operation before has made is not in the file yet.
    let mut made = Vec::new();
    let mut ops = Vec::new();
    for operation in operations {
        let new = match &operation {
            Operation::AddPart { name: Some(name), .. } => Some((Kind::Part, name.clone())),
            Operation::AddBody { name: Some(name) } => Some((Kind::Body, name.clone())),
            Operation::Connect { name: Some(name), .. } => Some((Kind::Link, name.clone())),
            Operation::Rename { thing, name } => checker.thing_called(target, thing, &made).ok().map(|thing| (thing.kind, name.clone())),
            _ => None,
        };
        ops.push(op_of(operation, target, checker, &made)?);
        made.extend(new.map(|(kind, path)| Thing { kind, path }));
    }
    Ok(json!({ "form": "edit-1", "ops": ops }))
}

fn take_back(operations: Vec<Operation>) -> Result<Json, Stop> {
    let [Operation::TakeBack { answer: file }] = &operations[..] else {
        return Err(Stop::Failed("take-back stands alone. It cannot be joined with --and".to_string()));
    };
    let no_answer = |why: String| Stop::Failed(format!("{} is no answer of an edit: {why}", file.display()));
    let mut answer: Json = serde_json::from_str(&read(file).map_err(Stop::Failed)?).map_err(|e| no_answer(e.to_string()))?;
    let patch = answer.pointer_mut("/ok/patch").map(Json::take).filter(|patch| !patch.is_null());
    let patch = patch.ok_or_else(|| no_answer("it has no patch, so there is nothing to undo".to_string()))?;
    check_patch(&patch).map_err(no_answer)?;
    Ok(json!({ "form": "edit-1", "take_back": patch }))
}

fn op_of(operation: Operation, target: &Path, checker: &mut Checker, made: &[Thing]) -> Result<Json, Stop> {
    let mut thing = |name: &str| checker.thing_called(target, name, made).map(|thing| json!(thing));
    let no = |why: &str| Err(Stop::Failed(why.to_string()));
    let port = |name: &String| json!({ "kind": "port", "path": name.strip_prefix("port:").unwrap_or(name) });
    let link = |name: &String| json!({ "kind": "link", "path": name.strip_prefix("link:").unwrap_or(name) });
    let op = match operation {
        Operation::AddPart { type_, name, body } => json!({ "add-part": { "type": type_, "name": name, "body": body } }),
        Operation::AddBody { name } => json!({ "add-body": { "name": name } }),
        Operation::Connect { ports, link: Some(on), side, .. } => match &ports[..] {
            [one] => json!({ "connect": { "port": port(one), "link": link(&on), "side": side } }),
            _ => return no("connect --link takes one port"),
        },
        Operation::Connect { ports, type_, name, sides, .. } => {
            if ports.len() < 2 {
                return no("a link needs at least two ports. Or give one port and --link");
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
                serde_json::from_str::<serde_json::Number>(&text).map_err(|_| Stop::Failed(format!("'{text}' is no number")))
            };
            json!({ "place": { "places": [{ "on": thing(&on.unwrap_or_default())?, "at": [number(x)?, number(y)?] }] } })
        }
        Operation::TakeBack { .. } => return no("take-back stands alone"),
    };
    // What the person did not say is left out.
    Ok(Json::Object(op.as_object().into_iter().flatten().map(|(name, facts)| (name.clone(), without_nothing(facts))).collect()))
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
        return print_answer(&(in_words(ok) + &lines(&ok["notes"], |note| format!("\n  Note: {}", in_a_terminal(words(note))))), true);
    }
    let error = &answer["error"];
    let uses = lines(&error["uses"], |one| {
        format!("\n  {}:{}: {}{}", words(&one["file"]), one["line"], words(&one["text"]), if !removes || one["goes"] == true { "" } else { " (stays)" })
    });
    let hint = match error["code"].as_str() {
        Some("has-uses") if removes => "\nWith --with-uses these go too.",
        // Not for a link or a folder with the name of the lock: nobody removes that but a person.
        Some("busy") if !words(&error["text"]).ends_with("by hand") => "\nmechmesh edit PROJECT --break-lock removes it.",
        _ if words(&error["text"]).contains("use place --forget") => "\nAdd --json and keep the answer: take-back can then bring the old file back.",
        _ => "",
    };
    let _ = writeln!(io::stderr(), "mechmesh: {}{uses}{hint}", words(&error["text"]));
    ExitCode::from(1)
}

/// A note as the command line in words can say it. It keeps no answer, so it cannot promise an undo.
fn in_a_terminal(note: &str) -> String {
    match note.strip_suffix(UNDO_BRINGS_IT_BACK) {
        Some(before) => format!("{before} Only an answer printed with --json holds its old text for take-back; this one was not."),
        None => note.to_string(),
    }
}

fn words(text: &Json) -> &str {
    text.as_str().unwrap_or("")
}

fn lines(list: &Json, line: impl Fn(&Json) -> String) -> String {
    list.as_array().into_iter().flatten().map(line).collect()
}

fn done(ok: &Json, more: usize, is_dry: bool) -> String {
    let and = match more {
        0 => String::new(),
        1 => ", and 1 more operation".to_string(),
        _ => format!(", and {more} more operations"),
    };
    let title = format!("{}{and}{}", words(&ok["title"]), if is_dry { " (nothing was written)" } else { "" });
    title + &lines(&ok["gone"], |one| format!("\n  Gone: {}:{}: {}", words(&one["file"]), one["line"], words(&one["text"])))
}

fn broken(target: &Path, is_json: bool) -> ExitCode {
    let file = if target.is_dir() { target.join("project.yaml") } else { target.to_path_buf() };
    match break_lock(&file) {
        Ok(what) => print_answer(&what, true),
        Err(stop) => show(answer_of(stop), is_json, false, |_| String::new()),
    }
}
