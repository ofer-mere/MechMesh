//! Hosting a script and a program that judges, with a small helper of these tests in place of the real one: only what the host itself does.
#![cfg(target_os = "linux")]

use mm_contract::*;
use mm_host::*;
use mm_types::Time;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use std::{env, fs};

/// Speaks the form of the messages and nothing more. The file of the test has `answer(turn, message)`, which gives a message, or raw bytes.
const HELPER: &str = r#"
import json, os, sys
file = sys.argv[1]
source, sink = os.fdopen(os.dup(0), "rb"), os.fdopen(os.dup(1), "wb")
def say(turn, message):
    body = json.dumps({"turn": turn, "message": message}).encode()
    sink.write(len(body).to_bytes(4, "little") + body)
    sink.flush()
def raw(data):
    sink.write(data)
    sink.flush()
def done(**more):
    return {"done": {"watch": [], "events": [], "text": [], **more}}
scope = {"say": say, "raw": raw, "done": done, "args": sys.argv[2:]}
exec(open(file).read(), scope)
if "answer" in scope:
    while head := source.read(4):
        asked = json.loads(source.read(int.from_bytes(head, "little")))
        given = scope["answer"](asked["turn"], asked["message"])
        if given is not None:
            say(asked["turn"], given)
"#;

/// Beside this program, where the host looks first.
fn helpers() {
    let helpers = scratch("python");
    fs::write(helpers.join("run_script.py"), HELPER).unwrap();
    fs::write(helpers.join("run_check.py"), HELPER).unwrap();
}

fn all() {
    helpers();
    run(&[
        ("a_script_from_its_start_to_its_end", a_script_from_its_start_to_its_end),
        ("scripts_that_break_the_rules", scripts_that_break_the_rules),
        ("a_script_that_hangs", a_script_that_hangs),
        ("scripts_that_do_not_end", scripts_that_do_not_end),
        ("a_script_that_is_dropped", a_script_that_is_dropped),
        ("the_limit_of_an_answer", the_limit_of_an_answer),
        ("the_environment_of_a_script", the_environment_of_a_script),
        ("nothing_starts_without_the_mark", nothing_starts_without_the_mark),
        ("judges", judges),
    ]);
}

/// Runs all tests of this file in a copy of this program: beside a copy can lie a helper of our own, and it gets a store for trust marks of its
/// own. A program cannot safely change its own environment.
#[test]
fn in_a_program_of_its_own() {
    if env::var_os("MM_HOST_TEST").is_some() {
        return all();
    }
    copy_of_this_program("in_a_program_of_its_own");
}

/// A check that waits for a repair of the host.
#[test]
#[ignore = "M3-W4d"]
fn in_a_program_of_its_own_too() {
    if env::var_os("MM_HOST_TEST").is_some() {
        helpers();
        return run(&[("a_message_that_is_too_long", a_message_that_is_too_long)]);
    }
    copy_of_this_program("in_a_program_of_its_own_too");
}

fn copy_of_this_program(test: &str) {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{test}-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let copy = folder.join("program");
    fs::copy(env::current_exe().unwrap(), &copy).unwrap();
    // Outside of the repository, which can be a project: see `children.rs`
    let config = env::temp_dir().join(format!("mechmesh-{test}-config-{}", std::process::id()));
    let mut command = Command::new(&copy);
    command.args(["--exact", test, "--include-ignored", "--nocapture"]).env("MM_HOST_TEST", &folder).env("MECHMESH_CONFIG", &config);
    let status = command.status().unwrap();
    fs::remove_dir_all(&folder).unwrap();
    let _ = fs::remove_dir_all(&config);
    assert!(status.success(), "one of them failed");
}

/// Each test, and after each one, also after one that failed: no process may be left.
fn run(tests: &[(&str, fn())]) {
    let mut failed = vec![];
    for (name, test) in tests {
        let good = std::panic::catch_unwind(test).is_ok();
        let left = left();
        left.iter().for_each(|pid| drop(Command::new("sh").args(["-c", &format!("kill -9 {pid}")]).status()));
        println!("{name}: {}{}", if good { "ok" } else { "FAILED" }, if left.is_empty() { String::new() } else { format!(", left behind: {left:?}") });
        if !good || !left.is_empty() {
            failed.push(*name);
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}

/// Every process whose working folder lies in the folder of this test, whatever its group and its parent are. Also one whose folder is gone.
fn left() -> Vec<u32> {
    let mine = env::var("MM_HOST_TEST").unwrap();
    let all = fs::read_dir("/proc").unwrap().filter_map(|e| e.ok()?.file_name().to_str()?.parse::<u32>().ok());
    all.filter(|pid| fs::read_link(format!("/proc/{pid}/cwd")).is_ok_and(|folder| folder.starts_with(&mine))).collect()
}

/// A new empty folder for a test.
fn scratch(name: &str) -> PathBuf {
    let folder = PathBuf::from(env::var_os("MM_HOST_TEST").unwrap()).join(name);
    fs::create_dir_all(&folder).unwrap();
    folder.canonicalize().unwrap()
}

/// The permit for a file with this text in a project of its own, after the user said yes.
fn permit(name: &str, code: &str) -> Permit {
    let folder = scratch(name);
    fs::write(folder.join("it.py"), code).unwrap();
    let starts = Starts::new(&folder, [Launch::new(&folder, "python3 it.py").unwrap()]).unwrap();
    let store = Store::of_the_user().unwrap();
    store.give(&starts, &starts.ask(), UserSaidYes::to_the_question()).unwrap();
    store.permits(&starts).unwrap().remove(0)
}

/// Only for programs that hang on purpose. All others get the normal limits: on a busy PC an honest answer can take seconds.
fn short() -> Limits {
    Limits { turn: Duration::from_secs(5), stop: Duration::from_secs(1), start: Duration::from_secs(5) }
}

fn t(ns: u64) -> Time {
    Time::new(ns).unwrap()
}

fn first() -> ScriptStart {
    ScriptStart::new("cut", t(1000), t(10))
}

fn look(at: u64) -> ScriptLook {
    ScriptLook::new(t(at), BTreeMap::from([("a.x".to_string(), Value::from("one"))]))
}

fn start(name: &str, code: &str, limits: Limits) -> Result<(Script, ScriptDone), ScriptFailure> {
    Script::start(&permit(name, code), limits, &scratch("runs"), first())
}

/// The failure at the first `look`, or at the start.
fn failure(name: &str, code: &str, limits: Limits) -> ScriptFailure {
    start(name, code, limits).and_then(|(mut script, _)| script.look(look(5))).unwrap_err()
}

fn crash(failure: ScriptFailure) -> (String, String) {
    match failure {
        ScriptFailure::Crashed { kind, text } => (kind.to_string(), text),
        other => panic!("{other:?}"),
    }
}

fn a_script_from_its_start_to_its_end() {
    let gone = scratch("whole").join("gone");
    let code = format!(
        "def answer(turn, message):
    (kind, said), = message.items()
    if kind == 'end':
        open({gone:?}, 'w').write(str(said))
        return 'ended'
    if kind == 'look':
        return done(wake_ns=said['time_ns'] + 1, events=[{{'cut': 'a wire', 'at': '7s'}}], text=[str(turn), said['values']['a.x']['text']])
    return done(watch=[kind, str(said.get('refused')), str(said.get('script_reaction_ns'))])
"
    );
    let (mut script, done) = start("whole", &code, Limits::default()).unwrap();
    assert_eq!(done, ScriptDone::new(vec!["start".into(), "None".into(), "10".into()]));
    let done = script.look(look(5)).unwrap();
    assert_eq!((done.wake, done.text), (Some(t(6)), vec!["1".to_string(), "one".into()]));
    assert_eq!(done.events, [BTreeMap::from([("cut".to_string(), "a wire".to_string()), ("at".into(), "7s".into())])]);
    let done = script.refused(t(5), vec![RefusedEvent::new(0, "no")]).unwrap();
    assert_eq!(done.watch, ["refused", "[{'event': 0, 'why': 'no'}]", "None"]);
    script.end(t(1000));
    assert_eq!(fs::read_to_string(&gone).unwrap(), "{'time_ns': 1000}");
}

fn scripts_that_break_the_rules() {
    let at_look = |what: &str| format!("def answer(turn, message):\n    if turn == 0: return done()\n    {what}\n");
    for (name, what, kind, words) in [
        ("garbage", "raw(b'hello, this is no message\\n')", "broke-contract", "a message has"),
        ("no-json", "raw((4).to_bytes(4, 'little') + b'{x: ')", "broke-contract", "not a message of the contract"),
        ("many-events", "return done(events=[{}] * 1001)", "broke-contract", "1001 events in one answer, and at most 1000"),
        ("wake-is-over", "return done(wake_ns=5)", "broke-contract", "5 ns, and that is over"),
        ("ended-too-early", "return 'ended'", "broke-contract", "nobody asked"),
        ("wrong-number", "say(7, done())", "broke-contract", "number 7"),
        ("failed", "return {'failed': {'kind': 'ValueError', 'text': 'the whole story'}}", "ValueError", "the whole story"),
        ("exits", "import sys; sys.stderr.write('last words'); sys.exit(3)", "ended", "the program of this script ended (exit status: 3)\nlast words"),
        ("cut-off", "raw(b'\\x09\\x00\\x00\\x00abc'); import os; os._exit(0)", "ended", "in the middle of a message"),
    ] {
        let (got, text) = crash(failure(name, &at_look(what), Limits::default()));
        assert!(got == kind && text.contains(words), "{name}: {got}, {text}");
        assert!(left().is_empty(), "{name}");
    }
    // As many events as are allowed, and an answer that nobody asked for before the next question
    start("full", "def answer(turn, message): return done(events=[{}] * 1000)", Limits::default()).unwrap();
    let twice = "def answer(turn, message):\n    say(turn, done())\n    return done()\n";
    let (mut script, _) = start("twice", twice, Limits::default()).unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert!(crash(script.look(look(5)).unwrap_err()).1.contains("more than one answer"));
    assert!(crash(script.look(look(6)).unwrap_err()).1.contains("not running"), "after an error it is over");
    script.end(t(7));
}

/// With a program of its own that would stay, and deaf to the signal that asks. It waits, computes, or never comes to the end of a message.
fn a_script_that_hangs() {
    let deaf = "import signal, subprocess, time\nsignal.signal(signal.SIGTERM, signal.SIG_IGN)\nsubprocess.Popen(['sleep', '1000'])\n";
    for (name, what) in [("waits", "time.sleep(1000)"), ("computes", "\n        while True: pass"), ("no-end", "raw(b'\\x09\\x00\\x00\\x00abc'); time.sleep(1000)")] {
        for first in [true, false] {
            let when = if first { "turn == 0" } else { "turn == 1" };
            let code = format!("{deaf}def answer(turn, message):\n    if {when}: {what}\n    return done()\n");
            let began = Instant::now();
            let failure = failure(&format!("{name}-{first}"), &code, short());
            assert!(matches!(failure, ScriptFailure::NoAnswer { .. }), "{name}: {failure:?}");
            assert!(began.elapsed() < Duration::from_secs(30), "{name}");
            assert!(left().is_empty(), "{name}: {:?}", left());
        }
    }
}

/// MechMesh's own message to a script can be longer than the 16 MiB that a message may have: many values, or the reason of a refusal. The script did nothing
/// wrong, so this is not "no answer" and not a crash but a failure of its own, `MessageTooLong`, as `ReplyKind::MessageTooLong` is for a part: the message is
/// never sent, nothing is waited for, and the text says whose message it was and what the limit is. The script is ended with all that it started. The first message too.
fn a_message_that_is_too_long() {
    const LONGEST: usize = 16 << 20;
    let code = "import subprocess, time\nsubprocess.Popen(['sleep', '1000'])\ndef answer(turn, message):\n    said = str(message)\n    if 'hang' in said: time.sleep(1000)\n    return done(text=[str(len(said) > 1000000)])\n";
    // Far more time than is needed: who waits for a limit is found by the clock
    let patient = Limits { start: Duration::from_secs(60), turn: Duration::from_secs(60), stop: Duration::from_secs(20) };
    let began = |name: &str| start(name, code, patient).unwrap().0;
    let refused = |script: &mut Script, why: &str| script.refused(t(5), vec![RefusedEvent::new(0, why)]);
    let look = |script: &mut Script, value: &str| script.look(ScriptLook::new(t(5), BTreeMap::from([("a.x".to_string(), Value::from(value))])));
    let too_long = |name: &str, since: Instant, failure: ScriptFailure| {
        let said: String = format!("{failure:?}").chars().take(2000).collect();
        assert!(said.starts_with("MessageTooLong") && said.contains("MechMesh's message") && said.contains("at most 16777216"), "{name}: {said}");
        assert!(since.elapsed() < Duration::from_secs(15), "{name}: {:?}", since.elapsed());
        assert!(left().is_empty(), "{name}: {:?}", left());
    };
    let long = "x".repeat(LONGEST);

    let mut script = began("long-refusal");
    let since = Instant::now();
    too_long("long-refusal", since, refused(&mut script, &long).unwrap_err());
    assert!(crash(refused(&mut script, "no").unwrap_err()).1.contains("not running"), "after an error it is over");
    let mut script = began("long-look");
    let since = Instant::now();
    too_long("long-look", since, look(&mut script, &long).unwrap_err());
    let (permit, since) = (permit("long-start", code), Instant::now());
    let failure = Script::start(&permit, patient, &scratch("runs"), ScriptStart::new(&long, t(1000), t(10))).map(|_| ()).unwrap_err();
    too_long("long-start", since, failure);

    // Just below the limit it is sent, and a script that says nothing still gives no answer
    let mut script = began("nearly-too-long");
    assert_eq!(refused(&mut script, &long[1000..]).unwrap().text, ["True"]);
    drop(script);
    let (mut script, _) = start("hangs-later", code, short()).unwrap();
    assert!(matches!(refused(&mut script, "hang"), Err(ScriptFailure::NoAnswer { .. })));
    assert!(left().is_empty(), "{:?}", left());
}

/// `end` never waits for ever, and leaves nothing: for one that says nothing, and for one that answers and stays.
fn scripts_that_do_not_end() {
    for (name, last) in [("silent", "None"), ("stays", "say(turn, 'ended') or time.sleep(1000)")] {
        let code = format!("import subprocess, time\nsubprocess.Popen(['sleep', '1000'])\ndef answer(turn, message):\n    return done() if turn == 0 else {last}\n");
        let (script, _) = start(name, &code, short()).unwrap();
        assert_eq!(left().len(), 2, "{name}");
        let began = Instant::now();
        script.end(t(1000));
        assert!(began.elapsed() < Duration::from_secs(20) && left().is_empty(), "{name}: {:?}", left());
    }
}

fn a_script_that_is_dropped() {
    let code = "import subprocess\nsubprocess.Popen(['sleep', '1000'])\ndef answer(turn, message): return done()\n";
    let (script, _) = start("dropped", code, Limits::default()).unwrap();
    assert_eq!(left().len(), 2);
    drop(script);
    assert!(left().is_empty(), "{:?}", left());
}

/// 1 MiB and one byte more. The message around the text is counted too.
fn the_limit_of_an_answer() {
    let code = |more: usize| {
        format!(
            "def answer(turn, message):\n    import json\n    around = len(json.dumps({{'turn': turn, 'message': done(text=[''])}}))\n    return done(text=['x' * ({} - around)])\n",
            LONGEST_ANSWER + more
        )
    };
    assert!(start("just-fits", &code(0), Limits::default()).is_ok());
    let (kind, text) = crash(failure("too-long", &code(1), Limits::default()));
    assert!(kind == "broke-contract" && text.contains("1048577 bytes, and at most 1048576"), "{kind}, {text}");
}

fn the_environment_of_a_script() {
    let code = "import os\ndef answer(turn, message): return done(text=[os.getcwd(), str(os.listdir('.')), ' '.join(sorted(os.environ)), str(os.getpgid(0) == os.getpid())])\n";
    let (_script, done) = start("environment", code, Limits::default()).unwrap();
    assert!(Path::new(&done.text[0]).starts_with(scratch("runs")), "{}", done.text[0]);
    assert_eq!(done.text[1..], ["[]", "HOME LC_ALL MECHMESH_PARENT PATH PYTHONDONTWRITEBYTECODE PYTHONHASHSEED TZ", "True"]);
}

fn nothing_starts_without_the_mark() {
    let marker = scratch("no-mark").join("marker");
    let permit = permit("no-mark", &format!("open({marker:?}, 'w').close()\n"));
    assert!(Store::of_the_user().unwrap().take_back(&scratch("no-mark")).unwrap());
    let (_, text) = crash(Script::start(&permit, Limits::default(), &scratch("runs"), first()).map(|_| ()).unwrap_err());
    assert!(text.contains("trust mark"), "{text}");
    let judged = judge(&permit, Limits::default(), &scratch("runs"), &scratch("no-mark"));
    assert!(matches!(&judged, Judged::Invalid(why) if why.contains("trust mark")), "{judged:?}");
    assert!(!marker.exists());
}

fn judges() {
    let recording = scratch("recording");
    let judged = |name: &str, code: &str, limits| judge(&permit(name, code), limits, &scratch("runs"), &recording);
    let usual = Limits::default();
    let path = format!("say(0, 'passed' if args == [{recording:?}] else {{'invalid': str(args)}})");
    assert_eq!(judged("passes", &path, usual), Judged::Passed);
    assert_eq!(judged("fails", "say(0, {'failed': 'too late'})", usual), Judged::Failed("too late".into()));
    assert_eq!(judged("invalid", "say(0, {'invalid': 'a KeyError'})", usual), Judged::Invalid("a KeyError".into()));
    let hangs = "import subprocess, time\nsubprocess.Popen(['sleep', '1000'])\ntime.sleep(1000)";
    let short = Limits { start: Duration::from_secs(2), turn: Duration::from_secs(1), ..usual };
    for (name, code, limits, words) in [
        ("leaves-early", "import os; os._exit(0)", usual, "exit status: 0"),
        ("prints", "print('passed', flush=True)", usual, "bytes, and at most"),
        ("hangs", hangs, short, "within 3 s"),
    ] {
        let judged = judged(name, code, limits);
        assert!(matches!(&judged, Judged::Invalid(why) if why.contains(words)), "{name}: {judged:?}");
        assert!(left().is_empty(), "{name}");
    }
    let nowhere = judge(&permit("nowhere", &path), usual, &scratch("runs"), &recording.join("nothing"));
    assert!(matches!(&nowhere, Judged::Invalid(why) if why.contains("there is no recording")), "{nowhere:?}");
}
