//! Parts in child processes, and trust from the question to the running program.
//!
//! This program has a main of its own, because it starts itself again in other roles: as a built-in part (`part-host`), as an engine that
//! is killed (`engine`), and as a program in another folder with another PATH (`try`). Everything is written into the build folder.

use mm_contract::*;
use mm_host::*;
use mm_types::{Count, Seed, Time};
use serde_json::json;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words[..] {
        ["part-host", behaviour] => {
            if let Err(why) = serve(behaviour, make) {
                eprintln!("{why}");
                std::process::exit(1);
            }
        }
        ["engine", what, folder] => engine_to_be_killed(what, Path::new(folder)),
        ["version", library] => {
            let starts = Starts::new(Path::new(library), [Launch::new(Path::new(library), "python3 a.py").unwrap()]).unwrap();
            let store = Store::of_the_user().unwrap();
            store.give(&starts, &starts.ask(), UserSaidYes::to_the_question()).unwrap();
            println!("{:?}", python_version(&store.permits(&starts).unwrap()[0]));
        }
        ["try", project, library, line, marker] => println!("{}", run_if_trusted(Path::new(project), Path::new(library), line, Path::new(marker))),
        _ if env::var_os("MM_HOST_TEST").is_none() => {
            // The same again, with a store for trust marks of its own. A program cannot safely change its own environment
            let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("children-{}", std::process::id()));
            fs::create_dir_all(&folder).unwrap();
            // The store must lie outside this repository: two tests use the repository as their project, and a store inside a
            // project is refused. The build folder can be inside the repository (it is on the machine of the CI).
            let config = env::temp_dir().join(format!("mechmesh-children-config-{}", std::process::id()));
            let status = itself(&words).env("MM_HOST_TEST", &folder).env("MECHMESH_CONFIG", &config).status().unwrap();
            fs::remove_dir_all(&folder).unwrap();
            let _ = fs::remove_dir_all(&config);
            std::process::exit(status.code().unwrap_or(1));
        }
        _ => run_tests(&words),
    }
}

fn itself(args: &[&str]) -> Command {
    let mut command = Command::new(env::current_exe().unwrap());
    command.args(args);
    command
}

/// Understands one filter, `--skip <word>` and `--list`, as the usual test programs do.
fn run_tests(words: &[&str]) {
    let skipped: Vec<&str> = words.windows(2).filter(|w| w[0] == "--skip").map(|w| w[1]).collect();
    let filter = words.iter().find(|w| !w.starts_with('-') && !skipped.contains(w)).copied().unwrap_or("");
    let mut tests: Vec<(&str, fn())> = vec![
        ("one_part_gives_the_same_in_both_hosts", one_part_gives_the_same_in_both_hosts),
        ("a_router_sends_each_message_to_its_host", a_router_sends_each_message_to_its_host),
    ];
    if cfg!(target_os = "linux") {
        tests.extend([
            ("python_tests", python_tests as fn()),
            ("a_python_part_works", a_python_part_works),
            ("a_python_part_gets_and_sends_every_item", a_python_part_gets_and_sends_every_item),
            ("the_reader_of_the_example", the_reader_of_the_example),
            ("the_judge_of_the_project_tie", the_judge_of_the_project_tie),
            ("python_parts_that_fail", python_parts_that_fail),
            ("programs_that_break_the_contract", programs_that_break_the_contract),
            ("other_output_does_no_harm", other_output_does_no_harm),
            ("a_crash_beside_a_hang", a_crash_beside_a_hang),
            ("parts_that_ignore_the_end", parts_that_ignore_the_end),
            ("a_part_ends_with_its_engine", a_part_ends_with_its_engine),
            ("the_signal_follows_the_thread", the_signal_follows_the_thread),
            ("the_folder_and_the_environment", the_folder_and_the_environment),
            ("a_set_has_one_order", a_set_has_one_order),
            ("stored_translations_never_run", stored_translations_never_run),
            ("nothing_starts_without_a_yes", nothing_starts_without_a_yes),
            ("a_python3_of_the_library_is_not_found", a_python3_of_the_library_is_not_found),
            ("only_listed_outputs_are_taken", only_listed_outputs_are_taken),
            ("the_version_does_not_wait_for_what_the_interpreter_left", the_version_does_not_wait_for_what_the_interpreter_left),
            ("round_trip", round_trip),
        ]);
    }
    let mut failed = 0;
    let chosen: Vec<_> = tests.iter().filter(|(name, _)| name.contains(filter) && !skipped.iter().any(|word| name.contains(word))).collect();
    if words.contains(&"--list") {
        return chosen.iter().for_each(|(name, _)| println!("{name}: test"));
    }
    println!("\nrunning {} tests", chosen.len());
    for (name, test) in &chosen {
        let began = Instant::now();
        // After every test, also one that failed: no process may be left
        let mut good = std::panic::catch_unwind(test).is_ok();
        if cfg!(target_os = "linux") && !left().is_empty() {
            println!("left behind: {:?}", left());
            left().iter().for_each(|(pid, _)| kill(*pid));
            good = false;
        }
        failed += u32::from(!good);
        println!("test {name} ... {} ({:.1} s)", if good { "ok" } else { "FAILED" }, began.elapsed().as_secs_f32());
    }
    println!("\ntest result: {}. {} passed; {failed} failed\n", if failed == 0 { "ok" } else { "FAILED" }, chosen.len() - failed as usize);
    std::process::exit(i32::from(failed > 0));
}

// ---------------------------------------------------------------- built-in parts for these tests

const FLOATS: [f64; 4] = [0.1 + 0.2, 1e-7, 1e22, -0.0];

/// One small part with many faults. The behaviour's name says which.
struct Test(String);

fn make(behaviour: &str) -> Result<Box<dyn Part>, String> {
    if behaviour == "nobody" { Err(format!("there is no behaviour {behaviour}")) } else { Ok(Box::new(Test(behaviour.into()))) }
}

impl Part for Test {
    fn start(&mut self, start: &Start) -> Result<Turn, Refuse> {
        let mut done = Done::new(start.part, Next::OnlyOnArrival);
        match self.0.as_str() {
            "refuses" => return Err(Refuse::new(start.part, "no line is set")),
            "panics-at-start" => panic!("at the start"),
            "loops" => {
                let Some(Value::Text(marker)) = start.settings.get("marker") else { panic!("no marker") };
                fs::write(marker, "x").unwrap();
                loop {
                    std::hint::spin_loop();
                }
            }
            "floats" => {
                let outputs = FLOATS.iter().enumerate().map(|(i, x)| Output::new(Time::ZERO, format!("x{i}"), Value::try_from(*x).unwrap()));
                done.outputs = outputs.collect();
            }
            _ => {}
        }
        Ok(Turn::Done(done))
    }

    fn advance(&mut self, a: &Advance) -> Turn {
        let mut done = Done::new(a.part, Next::OnlyOnArrival);
        match self.0.as_str() {
            "panics" => panic!("number {}", 7),
            "wrong-part" => done.part = PartId(99),
            "wakes-now" => done.next = Next::Wake(a.time),
            "too-late" => done.sent = vec![Sending::new("uart", a.until, Offer::bytes(*b"x"))],
            "too-early" => done.notes = vec![TimedText::new(Time::ZERO, "x")],
            "too-long" => done.sent = vec![Sending::new("uart", a.time, Offer::bytes(vec![0; 9 << 20]))],
            "error-not-alone" => {
                done = Done::failed(a.part, PartError::new(a.time, CrashKind::Panic, "why"));
                done.next = Next::Wake(a.until);
            }
            _ => {
                let echo = |x: &Arrival| match &x.item {
                    Item::Bytes(b) => Sending::new(x.port.clone(), a.time, Offer::bytes(b.data.clone())),
                    _ => unreachable!(),
                };
                done.sent = a.arrivals.iter().map(echo).collect();
                done.next = Next::Wake(a.until);
            }
        }
        Turn::Done(done)
    }

    fn stop(&mut self) {
        assert!(self.0 != "panics-at-stop", "at the stop");
    }
}

// ---------------------------------------------------------------- help

const ME: PartId = PartId(3);

fn t(ns: u64) -> Time {
    Time::new(ns).unwrap()
}

/// A new empty folder for a test.
fn scratch(name: &str) -> PathBuf {
    let folder = PathBuf::from(env::var_os("MM_HOST_TEST").unwrap()).join(name);
    fs::create_dir_all(&folder).unwrap();
    folder.canonicalize().unwrap()
}

fn helper() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../python").canonicalize().unwrap()
}

fn start_with(part: PartId, settings: &[(&str, &str)]) -> ToPart {
    let mut start = Start::new(part, "robot1/gps", "x", Seed::from(1), t(1));
    let line = SerialLine::new(9600, 8, Parity::None, 2, mm_types::Count::from(1_000_000)).unwrap();
    start.ports.insert("uart".into(), PortSpec::new("uart", true, Some(Line::Serial(line))));
    start.settings = settings.iter().map(|(name, value)| (name.to_string(), Value::from(*value))).collect();
    ToPart::Start(start)
}
fn start() -> ToPart {
    start_with(ME, &[])
}
fn advance_of(part: PartId, now: u64, data: &[u8]) -> ToPart {
    let arrivals = if data.is_empty() { vec![] } else { vec![Arrival::new("uart", Item::Bytes(Bytes::new(data.into(), None, None)))] };
    ToPart::Advance(Advance::new(part, t(now), arrivals, t(now + 1), BTreeMap::new()))
}
fn advance(now: u64, data: &[u8]) -> ToPart {
    advance_of(ME, now, data)
}
fn stop() -> ToPart {
    ToPart::Stop(Stop::new(ME, StopReason::Finished))
}

/// Only for parts that hang on purpose. All others get the normal limits: on a busy PC an honest answer can take seconds.
fn short() -> Limits {
    Limits { turn: Duration::from_secs(5), stop: Duration::from_secs(5), ..Limits::default() }
}

/// Gives one message to the part `ME`.
fn say(host: &mut dyn Host, message: ToPart) -> ReplyKind {
    let mut replies = host.exchange(vec![message]);
    assert_eq!((replies.len(), replies[0].part), (1, ME));
    replies.remove(0).what
}

/// Kind and text of a crash, whether the part said it or the host.
fn crash(reply: ReplyKind) -> (String, String) {
    match reply {
        ReplyKind::Done(done) => done.error().map(|e| (e.kind.to_string(), e.text.clone())).unwrap_or_else(|| panic!("no crash: {done:?}")),
        ReplyKind::Crashed { kind, text } => (kind.to_string(), text),
        other => panic!("no crash: {other:?}"),
    }
}

fn done(reply: ReplyKind) -> Done {
    match reply {
        ReplyKind::Done(done) if done.error().is_none() => done,
        other => panic!("{other:?}"),
    }
}

/// Number and state of every process that belongs to a part of this test program, also of dead ones that nobody collected. From
/// `/proc`.
///
/// Not only the parts themselves: whatever a part starts begins in the part's working folder, and that lies in the folder of this
/// test program. So this also sees what has left the part's process group or has lost its parent.
fn left() -> Vec<(u32, char)> {
    let me = std::process::id();
    let mine = env::var("MM_HOST_TEST").unwrap();
    let all = fs::read_dir("/proc").unwrap().filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok());
    let belongs = |pid: u32| {
        let (state, parent) = state(pid)?;
        let inside = fs::read_link(format!("/proc/{pid}/cwd")).is_ok_and(|folder| folder.starts_with(&mine));
        (pid != me && (inside || parent == me && !is_guard(pid))).then_some((pid, state))
    };
    all.filter_map(belongs).collect()
}

/// Whether this is the small program of a host that ends groups.
fn is_guard(pid: u32) -> bool {
    fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|line| line.starts_with(b"/bin/sh\0-c\0\nlist="))
}

/// State and parent of a process. The name stands in brackets and can hold anything, so what follows the last one is read.
fn state(pid: u32) -> Option<(char, u32)> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let mut rest = stat.rsplit_once(") ")?.1.split(' ');
    Some((rest.next()?.chars().next()?, rest.next()?.parse().ok()?))
}

/// A process that has ended and that nobody collected (`Z`) does nothing any more.
fn alive(pid: u32) -> bool {
    state(pid).is_some_and(|(state, _)| state != 'Z' && state != 'X')
}

fn within(seconds: u64, mut ready: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(seconds);
    while !ready() {
        if Instant::now() > end {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
    true
}

fn kill(pid: u32) {
    let _ = Command::new("sh").args(["-c", &format!("kill -9 {pid}")]).status();
}

/// The permit for `python3 <file>` in a project of its own, after the user said yes. The file gets this text.
fn permit(folder: &Path, file: &str, code: &str) -> Permit {
    fs::write(folder.join(file), code).unwrap();
    let starts = Starts::new(folder, [Launch::new(folder, &format!("python3 {file}")).unwrap()]).unwrap();
    let store = Store::of_the_user().unwrap();
    store.give(&starts, &starts.ask(), UserSaidYes::to_the_question()).unwrap();
    store.permits(&starts).unwrap().remove(0)
}

fn host_with(program: Program, limits: Limits) -> ChildHost {
    ChildHost::new([(ME, program)], limits, &scratch("runs")).unwrap()
}

fn host_of(program: Program) -> ChildHost {
    host_with(program, Limits::default())
}

/// A part with this code, run by the real helper.
fn python(name: &str, code: &str) -> ChildHost {
    host_of(python_program(name, code))
}

fn python_program(name: &str, code: &str) -> Program {
    Program::python(permit(&scratch(name), "part.py", code)).unwrap()
}

// ---------------------------------------------------------------- built-in parts

/// What the recording would hold, and the text for the report. The two hosts may differ only in who says that a part crashed.
fn in_words(reply: ReplyKind) -> String {
    match reply {
        ReplyKind::Done(done) if done.error().is_none() => format!("{done:?}"),
        // A child host adds what the part wrote to standard error: only the first line is the reason
        ReplyKind::Crashed { kind, text } => format!("{:?}", (kind.to_string(), text.lines().next().unwrap())),
        reply @ ReplyKind::Done(_) => {
            let (kind, text) = crash(reply);
            format!("{:?}", (kind, text.lines().next().unwrap()))
        }
        other => format!("{other:?}"),
    }
}

fn one_part_gives_the_same_in_both_hosts() {
    let talk = |mut host: Box<dyn Host>| -> Vec<String> {
        let mut said = vec![];
        for message in [start(), advance(5, b"ab"), advance(7, b""), stop()] {
            let reply = in_words(say(&mut *host, message));
            let more = reply.starts_with("Done");
            said.push(reply);
            if !more {
                break;
            }
        }
        said
    };
    for (behaviour, last) in [
        ("echo", "Stopped"),
        ("floats", "Stopped"),
        ("refuses", "no line is set"),
        ("nobody", "there is no behaviour nobody"),
        ("panics-at-start", "(\"panic\", \"panic: at the start\")"),
        ("panics", "(\"panic\", \"panic: number 7\")"),
        ("panics-at-stop", "(\"panic\", \"panic: at the stop\")"),
        ("wrong-part", "\"broke-contract\""),
        ("wakes-now", "\"broke-contract\""),
        ("too-late", "\"broke-contract\""),
        ("too-early", "\"broke-contract\""),
        ("error-not-alone", "\"broke-contract\""),
    ] {
        let inside = talk(Box::new(InProcess::new([(ME, behaviour.to_string())], make)));
        let child = talk(Box::new(host_of(Program::built_in(behaviour))));
        assert_eq!(inside, child, "{behaviour}");
        assert!(inside.last().unwrap().contains(last), "{behaviour}: {inside:?}");
    }
    let mut host = InProcess::new([(ME, "floats".to_string())], make);
    let written: Vec<String> = done(say(&mut host, start())).outputs.iter().map(|o| serde_json::to_string(&o.value).unwrap()).collect();
    assert_eq!(written, [r#"{"number":"0.30000000000000004"}"#, r#"{"number":"1e-7"}"#, r#"{"number":"1e22"}"#, r#"{"number":"-0.0"}"#]);

    // Both have the same longest message. When it is the engine that says too much, the part is not to blame
    let both = |behaviour: &str, message: ToPart| {
        let mut hosts: [Box<dyn Host>; 2] = [Box::new(InProcess::new([(ME, behaviour.to_string())], make)), Box::new(host_of(Program::built_in(behaviour)))];
        hosts.each_mut().map(|host| {
            done(say(&mut **host, start()));
            say(&mut **host, message.clone())
        })
    };
    let [inside, child] = both("too-long", advance(5, b"")).map(crash);
    assert_eq!((inside.0.as_str(), inside.1.lines().next()), ("broke-contract", child.1.lines().next()));
    assert!(inside.0 == child.0 && inside.1.contains("at most 16777216"), "{inside:?}");
    let [inside, child] = both("echo", advance(5, &vec![0; 9_000_000]));
    assert_eq!(inside, child);
    assert!(matches!(&inside, ReplyKind::MessageTooLong { text } if text.contains("`advance`") && text.contains("at most 16777216")), "{inside:?}");
    let long = "x".repeat(17 << 20);
    let start = |mut host: Box<dyn Host>| say(&mut *host, start_with(ME, &[("line", &long)]));
    let inside = start(Box::new(InProcess::new([(ME, "echo".to_string())], make)));
    assert_eq!(inside, start(Box::new(host_of(Program::built_in("echo")))));
    assert!(matches!(&inside, ReplyKind::MessageTooLong { text } if text.contains("`start`")), "{inside:?}");
}

fn a_router_sends_each_message_to_its_host() {
    let (a, b, c) = (PartId(0), PartId(1), PartId(2));
    let mut router = Router::new();
    router.add([a, c], Box::new(InProcess::new([(a, "echo".into()), (c, "refuses".into())], make)));
    router.add([b], Box::new(ChildHost::new([(b, Program::built_in("floats"))], Limits::default(), &scratch("runs")).unwrap()));
    let mut replies = router.exchange(vec![start_with(c, &[]), start_with(b, &[]), start_with(a, &[])]);
    replies.sort_by_key(|r| r.part);
    let outputs = |r: &Reply| if let ReplyKind::Done(d) = &r.what { d.outputs.len() } else { 99 };
    assert_eq!(replies.iter().map(|r| (r.part, outputs(r))).collect::<Vec<_>>(), [(a, 0), (b, 4), (c, 99)]);
    assert_eq!(router.exchange(vec![start_with(PartId(7), &[])]), [], "nobody answers for a part without a host");
}

// ---------------------------------------------------------------- parts in Python

/// The tests of the Python package itself.
fn python_tests() {
    let out = Command::new("python3").args(["-m", "unittest", "discover", "-s", "tests", "-t", "."]).current_dir(helper()).env("PYTHONDONTWRITEBYTECODE", "1").output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && !said.contains("Ran 0 tests"), "{said}");
    print!("{}", said.lines().filter(|l| l.starts_with("Ran")).collect::<String>() + " in Python\n");
}

/// A Python part on every link of milestone 3, through the real host: a later life, changes, each kind of item both ways, and what the link says.
/// The messages are the samples that the schema and both sides read, moved to 7 s, because this life begins at 6 s.
fn a_python_part_gets_and_sends_every_item() {
    let code = "
import mechmesh
def build(part):
    print(part.now_ns, part.life, part.settings['largest_speed'], part.faults['stuck'], part.ports['can']['plugged'])
    part.on_change(lambda what, name, value: print(what, name, value, part.settings[name]))
    part.on_can('can', lambda f: part.send_can('can', f.id + 1, f.data[::-1], replace=True))
    part.on_ethernet('eth', lambda f: part.send_ethernet('eth', f[6:12] + f[:6] + f[12:]))
    part.on_level('enable', lambda level: part.set_level('led', level))
    part.on_request('i2c_in', lambda r: r.answer(bytes([r.write[0], 9]), hold_ns=4))
    part.on_link('eth', lambda up: print('up', up))
    part.on_queue_full('can', lambda count: print('full', count))
    for i in range(12):
        part.request('i2c', 80 + i, lambda r, i=i: print('end', i, r.status, r.data), b'a', 1)
mechmesh.run(build)
";
    let sample = |name: &str| -> ToPart {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../proto/samples/m3/contract/to-part/good").join(name);
        serde_json::from_str(&fs::read_to_string(file).unwrap().replace(": 5000", ": 7000")).unwrap()
    };
    let mut host = python("every-item", code);
    let texts = |done: &Done| done.text.iter().map(|line| line.text.trim_end().to_string()).collect::<Vec<_>>().join("\n");
    let sent = |done: &Done| serde_json::to_value(&done.sent).unwrap();
    let first = done(say(&mut host, sample("start-again-with-every-line.json")));
    assert_eq!(texts(&first), "6000000000 1 12.5 True False");
    assert_eq!(first.sent.len(), 12);
    let asked = json!({"port": "i2c", "at_ns": 6_000_000_000u64, "item": {"request": {"id": 11, "address": 91, "write": {"data": "61"}, "read": 1}}});
    assert_eq!(sent(&first)[11], asked);
    let all = done(say(&mut host, sample("advance-with-every-item.json")));
    assert_eq!(texts(&all), "setting largest_speed 3 3\nend 8 ok b'P'");
    let at = 7_000_000_000u64;
    let expected = json!([
        {"port": "can", "at_ns": at, "item": {"can": {"id": 292, "extended": false, "remote": false, "data": {"data": "ff0201"}, "replace": true}}},
        {"port": "eth", "at_ns": at, "item": {"ethernet": {"frame": {"data": "020000000001ffffffffffff88b500"}}}},
        {"port": "led", "at_ns": at, "item": {"level": "high"}},
        {"port": "i2c_in", "at_ns": at, "item": {"response": {"id": 7, "status": "ok", "data": {"data": "0009"}, "hold_ns": 4}}},
    ]);
    assert_eq!(sent(&all), expected);
    // What the link says by itself reaches the same functions. Request 8 has ended already, so its second end is not told
    let reports = done(say(&mut host, sample("advance-with-every-report.json")));
    assert_eq!(texts(&reports), "up False\nfull 3\nend 9 device_silent b''\nend 10 bus_stuck b''\nend 11 queue_full b''");
    assert_eq!(sent(&reports), json!([{"port": "led", "at_ns": at, "item": {"level": "open"}}]));
}

fn a_python_part_works() {
    let code = "
import mechmesh
def build(part):
    for i, x in enumerate([0.1 + 0.2, 1e-7, 1e22, -0.0]):
        part.output(f'x{i}', x)
    def got(data):
        print('got', data)
        part.send('uart', data[::-1])
        part.output('n', len(data))
        part.note('a note')
        part.after(5, lambda: None)
    part.on_bytes('uart', got)
mechmesh.run(build)
";
    let mut host = python("works", code);
    let first = done(say(&mut host, start()));
    // The same four numbers as from the built-in part
    let mut built_in = InProcess::new([(ME, "floats".to_string())], make);
    assert_eq!(first, done(say(&mut built_in, start())));
    let mut expected = Done::new(ME, Next::Wake(t(12)));
    expected.sent = vec![Sending::new("uart", t(7), Offer::bytes(*b"cba"))];
    expected.outputs = vec![Output::new(t(7), "n", Value::from(3))];
    expected.text = vec![TimedText::new(t(7), "got b'abc'")];
    expected.notes = vec![TimedText::new(t(7), "a note")];
    assert_eq!(done(say(&mut host, advance(7, b"abc"))), expected);
    assert_eq!(done(say(&mut host, advance(12, b""))), Done::new(ME, Next::OnlyOnArrival));
    assert_eq!(say(&mut host, stop()), ReplyKind::Stopped);
}

fn python_parts_that_fail() {
    let in_turn = |body: &str| format!("import mechmesh, os, sys\ndef build(part):\n    def got(data):\n        {body}\n    part.on_bytes('uart', got)\nmechmesh.run(build)\n");
    for (name, body, kind, words) in [
        ("raises", "print('before'); part.send('uart', b'lost'); raise ValueError('a b')", "ValueError", vec!["part.py", "ValueError: a b", "before"]),
        ("exits-hard", "os.write(2, b'last words'); os._exit(3)", "ended", vec!["exit status: 3", "last words"]),
        ("killed", "os.kill(os.getpid(), 9)", "ended", vec!["signal: 9"]),
        ("exits", "sys.exit(0)", "SystemExit", vec!["SystemExit: 0"]),
        ("recursion", "f = lambda: f(); f()", "RecursionError", vec![]),
        ("strange-name", "raise type('my.Error-2', (Exception,), {})()", "my_Error_2", vec![]),
        ("too-long", "part.send('uart', bytes(20 << 20))", "broke-contract", vec!["at most 16777216"]),
        ("wrong-port", "part.send('can', b'x')", "ValueError", vec!["no port 'can'", "uart"]),
        ("nan", "part.output('x', float('nan'))", "ValueError", vec!["must be finite"]),
        // A process that the part leaves behind holds no pipe to the engine, so its end is seen at once, not after the 40 s (the limit is 30)
        ("forks", "os.fork() or __import__('time').sleep(40) or os._exit(0); os._exit(4)", "ended", vec!["exit status: 4"]),
    ] {
        let mut host = python(name, &in_turn(body));
        done(say(&mut host, start()));
        let (got, text) = crash(say(&mut host, advance(5, b"x")));
        assert_eq!(got, kind, "{name}: {text}");
        assert!(words.iter().all(|w| text.contains(w)), "{name}: {text}");
        assert_eq!(left(), [], "{name}: ended while the host still lives");
    }
    // Before the part exists
    for (name, code, kind) in [
        ("syntax", "def (", "SyntaxError"),
        ("import", "import not_there", "ModuleNotFoundError"),
        ("in-build", "import mechmesh\nmechmesh.run(lambda part: 1 / 0)", "ZeroDivisionError"),
    ] {
        assert_eq!(crash(say(&mut python(name, code), start())).0, kind);
    }
    for (name, code, words) in [
        ("no-run", "x = 1", "mechmesh.run(build)"),
        ("refuses", "import mechmesh\ndef build(part): raise mechmesh.Refuse('no line is set')\nmechmesh.run(build)", "no line is set"),
    ] {
        match say(&mut python(name, code), start()) {
            ReplyKind::Refuse(refuse) => assert!(refuse.reason.contains(words), "{refuse:?}"),
            other => panic!("{other:?}"),
        }
    }
    // An endless loop is ended after the limit
    let mut host = host_with(python_program("loops", &in_turn("os.write(2, b'I count')\n        while True: pass")), short());
    done(say(&mut host, start()));
    let began = Instant::now();
    assert_eq!(say(&mut host, advance(5, b"x")), ReplyKind::NoAnswer { text: "I count".into() });
    assert!(began.elapsed() >= short().turn && began.elapsed() < short().turn * 3, "{:?}", began.elapsed());
    assert_eq!(left(), []);
}

/// The beginning of a part that takes the connection away from the helper and says what the contract does not allow. The helper has
/// read `start` already.
const RAW: &str = r#"
import json, os, sys, time
helper = sys._getframe()
while "to_engine" not in helper.f_locals: helper = helper.f_back
from_engine, to_engine = helper.f_locals["from_engine"], helper.f_locals["to_engine"]
turn = 0                     # the number of the message that is answered. The helper has read number 0
def read():
    global turn
    n = from_engine.read(4)
    said = n and json.loads(from_engine.read(int.from_bytes(n, "little")))
    turn = said["turn"] if said else turn
    return said and said["message"]
def raw(data):
    to_engine.write(data); to_engine.flush()
def frame(body): raw(len(body).to_bytes(4, "little") + body)
def done(**k):
    k = {"part": 3, "sent": [], "next": "only_on_arrival", "outputs": [], "text": [], "notes": [], **k}
    return {"done": {name: x for name, x in k.items() if x is not None}}
def say(x, number=None): frame(json.dumps({"turn": turn if number is None else number, "message": x}).encode())
say(done()); read()          # the answer to `start`, and the message of the test
"#;

fn raw(code: &str) -> Program {
    python_program("raw", &format!("{RAW}{code}\ntime.sleep(60)\n"))
}

fn programs_that_break_the_contract() {
    let sent = r#"[{"port": "uart", "at_ns": 5, "item": {"bytes": {"data": "00"}}}]"#;
    for (name, code, kind, words) in [
        ("not JSON", "frame(b'hello')", "broke-contract", "not a message of the contract"),
        ("a print between the messages", "raw(b'hello, this is a text\\n')", "broke-contract", "at most 16777216 are allowed"),
        ("20 MiB", "frame(b'x' * (20 << 20))", "broke-contract", "20971520 bytes"),
        ("20 MiB announced", "raw((20 << 20).to_bytes(4, 'little'))", "broke-contract", "20971520 bytes"),
        ("the answer to an earlier message", "say(done(), turn - 1)", "broke-contract", "it answered the message number 0, and the engine waits for the answer to number 1"),
        ("wrong part", "say(done(part=4))", "broke-contract", "number 4"),
        ("no next", "say(done(next=None))", "broke-contract", "missing field `next`"),
        ("wakes now", "say(done(next={'wake_ns': 5}))", "broke-contract", "already 5 ns"),
        ("wakes in the past", "say(done(next={'wake_ns': 4}))", "broke-contract", "already 5 ns"),
        ("an earlier time", "say(done(notes=[{'at_ns': 4, 'text': ''}]))", "broke-contract", "the time 4 ns"),
        ("a later time", "say(done(outputs=[{'at_ns': 6, 'name': 'x', 'value': {'whole': 1}}]))", "broke-contract", "the time 6 ns"),
        ("an error and something sent", &format!("say(done(sent={sent}, error={{'at_ns': 5, 'kind': 'panic', 'text': ''}}))"), "broke-contract", "must carry nothing else"),
        ("NaN", "say(done(outputs=[{'at_ns': 5, 'name': 'x', 'value': {'number': 'nan'}}]))", "broke-contract", "not a finite number"),
        ("refuses too late", "say({'refuse': {'part': 3, 'reason': ''}})", "broke-contract", "refuse is no answer to advance"),
        ("stops too early", "say({'stopped': {'part': 3}})", "broke-contract", "stopped is no answer to advance"),
        ("ends in the length", "raw(b'\\1\\0'); os._exit(5)", "ended", "in the middle of a message (exit status: 5)"),
        ("ends in the message", "raw(b'\\x09\\0\\0\\0{'); os._exit(5)", "ended", "in the middle of a message (exit status: 5)"),
        ("closes its output and stays", "to_engine.close()", "ended", "signal: 15"),
    ] {
        let mut host = host_of(raw(code));
        done(say(&mut host, start()));
        let (got, text) = crash(say(&mut host, advance(5, b"")));
        assert!(got == kind && text.contains(words), "{name}: {got}: {text}");
        assert_eq!(left(), [], "{name}: ended while the host still lives");
        assert_eq!(crash(say(&mut host, advance(6, b""))).0, "ended", "{name}: it is gone for good");
    }
    // The control: the same program with an honest answer. It has the number of its message
    let mut host = host_of(raw("say(done(next={'wake_ns': 6}), 1)"));
    done(say(&mut host, start()));
    assert_eq!(done(say(&mut host, advance(5, b""))).next, Next::Wake(t(6)));
    drop(host);

    // An error has the time of its turn, also when the part was allowed to look further ahead
    let wide = || ToPart::Advance(Advance::new(ME, t(5), vec![], t(100), BTreeMap::new()));
    for (at, expected) in [(5, "panic"), (6, "broke-contract")] {
        let mut host = host_of(raw(&format!("say(done(error={{'at_ns': {at}, 'kind': 'panic', 'text': 'x'}}))")));
        done(say(&mut host, start()));
        let got = match say(&mut host, wide()) {
            ReplyKind::Done(done) => done.error().unwrap().kind.to_string(),
            other => crash(other).0,
        };
        assert_eq!(got, expected, "an error at {at} ns");
    }

    // Two answers to one message are found at the next message. A flood of them does not block and takes no memory
    let memory = || fs::read_to_string("/proc/self/statm").unwrap().split(' ').nth(1).unwrap().parse::<usize>().unwrap() * 4096;
    let before = memory();
    let seen = scratch("raw-seen").join("second");
    for code in ["say(done())", "while True: say(done(notes=[{'at_ns': 5, 'text': 'x' * 100000}]))"] {
        let _ = fs::remove_file(&seen);
        let code = format!("say(done()); say(done()); open({seen:?}, 'w').close()\n{code}");
        let mut host = host_of(raw(&code));
        done(say(&mut host, start()));
        done(say(&mut host, advance(5, b"")));
        assert!(within(60, || seen.exists()));
        thread::sleep(Duration::from_millis(1000)); // from the pipe to the queue, and time for the flood
        assert!(memory() < before + (100 << 20), "{} bytes more", memory() - before);
        let (kind, text) = crash(say(&mut host, advance(6, b"")));
        assert!(kind == "broke-contract" && text.contains("more than one answer"), "{text}");
    }
    // A program that reads nothing: 8 MiB do not fit into a pipe, and the engine does not wait for it
    let mut host = host_with(raw("say(done())"), short());
    done(say(&mut host, start()));
    done(say(&mut host, advance(5, b"")));
    let began = Instant::now();
    assert!(matches!(say(&mut host, advance(6, &vec![0; 4 << 20])), ReplyKind::NoAnswer { .. }));
    assert!(began.elapsed() < short().turn * 3);
}

fn other_output_does_no_harm() {
    let code = "
import ctypes, os, sys, subprocess, mechmesh
def build(part):
    def got(data):
        print('one'); print('two', end='')
        sys.stdout.buffer.write(b' three\\n')
        os.write(1, b'below Python')
        libc = ctypes.CDLL(None); libc.puts(b'from C'); libc.fflush(None)
        subprocess.run(['echo', 'from a program'], check=True)
        assert sys.stdin.read() == ''
        sys.stderr.write('x' * 10_000_000 + 'the end')
        sys.stderr.flush()
        part.send('uart', data)
    part.on_bytes('uart', got)
mechmesh.run(build)
";
    let mut host = python("output", code);
    done(say(&mut host, start()));
    for now in [5, 6] {
        let done = done(say(&mut host, advance(now, b"x")));
        assert_eq!(done.text.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), ["one", "two three"]);
        assert_eq!(done.sent.len(), 1);
    }
    drop(host);
    // What went to standard error is there when it is needed: the last 64 KiB
    let mut host = python("errors", "import mechmesh, os, sys\nsys.stderr.write('x' * 10_000_000 + 'the end'); sys.stderr.flush(); os._exit(0)");
    let text = crash(say(&mut host, start())).1;
    assert!(text.ends_with("xxxthe end") && text.len() > 64 * 1024 && text.len() < 65 * 1024, "{}", text.len());
}

/// Both texts reach the caller, and two parts that hang take the time of one.
fn a_crash_beside_a_hang() {
    let folder = scratch("beside");
    let code = |body: &str| format!("import mechmesh, sys\ndef build(part):\n    def got(data):\n        {body}\n    part.on_bytes('uart', got)\nmechmesh.run(build)\n");
    let hangs = code("print('I wait', file=sys.stderr)\n        while True: pass");
    let programs = [(0, "a.py", hangs.clone()), (1, "b.py", code("raise ValueError('why')")), (2, "c.py", hangs), (4, "d.py", code("part.send('uart', data)"))];
    let program = |(n, file, code): (u32, &str, String)| {
        let folder = folder.join(n.to_string());
        fs::create_dir_all(&folder).unwrap();
        (PartId(n), Program::python(permit(&folder, file, &code)).unwrap())
    };
    let mut host = ChildHost::new(programs.map(program), short(), &scratch("runs")).unwrap();
    let parts = [0, 1, 2, 4].map(PartId);
    host.exchange(parts.iter().map(|p| start_with(*p, &[])).collect()).into_iter().for_each(|r| drop(done(r.what)));
    let began = Instant::now();
    let replies: BTreeMap<PartId, ReplyKind> = host.exchange(parts.iter().map(|p| advance_of(*p, 5, b"x")).collect()).into_iter().map(|r| (r.part, r.what)).collect();
    assert!(began.elapsed() < short().turn * 2, "{:?}", began.elapsed());
    for hang in [0, 2] {
        assert_eq!(replies[&PartId(hang)], ReplyKind::NoAnswer { text: "I wait\n".into() });
    }
    assert!(crash(replies[&PartId(1)].clone()).1.contains("ValueError: why"));
    assert_eq!(done(replies[&PartId(4)].clone()).sent.len(), 1);
}

/// Dropping the host ends parts that do not want to: one that ignores every polite signal, one that waits at its exit, and one that left
/// a process of its own behind which holds standard error open.
fn parts_that_ignore_the_end() {
    let build = "def build(part): pass\nmechmesh.run(build)\n";
    for (name, code) in [
        (
            "ignores",
            "import mechmesh, signal\nfor s in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP): signal.signal(s, signal.SIG_IGN)\nimport atexit, time\natexit.register(time.sleep, 60)\n",
        ),
        ("at-exit", "import mechmesh, atexit, time\natexit.register(time.sleep, 60)\n"),
        ("grandchild", "import mechmesh, subprocess\nsubprocess.Popen(['sleep', '60'])\n"),
        ("stubborn grandchild", "import mechmesh, subprocess\nsubprocess.Popen(['sh', '-c', 'trap \"\" TERM; while :; do sleep 1; done'])\n"),
    ] {
        for stops in [false, true] {
            let mut host = python(name, &format!("{code}{build}"));
            done(say(&mut host, start()));
            if stops {
                assert_eq!(say(&mut host, stop()), ReplyKind::Stopped);
                assert_eq!(left(), [], "{name}: ended by the stop, while the host still lives");
            }
            let began = Instant::now();
            drop(host);
            assert!(began.elapsed() < Duration::from_secs(4), "{name}: {:?}", began.elapsed());
            assert_eq!(left(), [], "{name}");
        }
    }
    // A part that waits for a tool that hangs: the tool ends too
    let waits = "import mechmesh, subprocess\nmechmesh.run(lambda part: part.on_bytes('uart', lambda data: subprocess.run(['sleep', '60'])))\n";
    let mut host = host_with(python_program("waits", waits), short());
    done(say(&mut host, start()));
    let began = Instant::now();
    assert!(matches!(say(&mut host, advance(5, b"x")), ReplyKind::NoAnswer { .. }));
    assert!(began.elapsed() < short().turn * 2, "nothing holds its standard error any more");
    assert_eq!(left(), []);
    drop(host);
    // A part that hangs when it is told to stop
    let mut host = host_with(python_program("hangs-at-once", &format!("import mechmesh, os, signal\n{build}")), short());
    done(say(&mut host, start()));
    let pid = left()[0].0;
    Command::new("sh").args(["-c", &format!("kill -STOP {pid}")]).status().unwrap();
    assert!(matches!(say(&mut host, stop()), ReplyKind::NoAnswer { .. }));
    assert_eq!(left(), []);
}

// ---------------------------------------------------------------- the engine is killed

/// The role `engine`: runs one part that loops for ever and one that waits, and tells their numbers.
fn engine_to_be_killed(what: &str, folder: &Path) {
    let marker = folder.join("marker");
    let code = "import mechmesh, subprocess\nsubprocess.Popen(['sleep', '60'])\ndef build(part):\n    if part.settings['marker']:\n        open(part.settings['marker'], 'w').close()\n        while True: pass\nmechmesh.run(build)\n";
    let program = || if what == "python" { Program::python(permit(folder, "part.py", code)).unwrap() } else { Program::built_in(what) };
    let waits = if what == "python" { program() } else { Program::built_in("echo") };
    let mut host = ChildHost::new([(ME, program()), (PartId(4), waits)], Limits { start: Duration::from_secs(100), ..Limits::default() }, folder).unwrap();
    let seen = marker.clone();
    thread::spawn(move || {
        assert!(within(60, || seen.exists()), "the part never began");
        println!("{}", left().iter().map(|(pid, _)| pid.to_string()).collect::<Vec<_>>().join(" "));
        std::io::stdout().flush().unwrap();
    });
    done(host.exchange(vec![start_with(PartId(4), &[("marker", "")])]).remove(0).what);
    host.exchange(vec![start_with(ME, &[("marker", marker.to_str().unwrap())])]);
}

fn a_part_ends_with_its_engine() {
    // Once without the guard: a built-in part also notices by itself. (For Python that is `the_signal_follows_the_thread`)
    for (what, guarded) in [("python", true), ("loops", true), ("loops", false)] {
        let folder = scratch(&format!("killed-{what}-{guarded}"));
        let mut engine = itself(&["engine", what, folder.to_str().unwrap()]).stdout(Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(engine.stdout.take().unwrap()).read_line(&mut line).unwrap();
        let parts: Vec<u32> = line.split_whitespace().map(|n| n.parse().unwrap()).collect();
        thread::sleep(Duration::from_millis(700));
        let before: Vec<bool> = parts.iter().map(|p| alive(*p)).collect();
        if !guarded {
            let all = fs::read_dir("/proc").unwrap().filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok());
            let guards: Vec<u32> = all.filter(|pid| is_guard(*pid) && state(*pid).is_some_and(|(_, parent)| parent == engine.id())).collect();
            assert_eq!(guards.len(), 1);
            kill(guards[0]);
        }
        engine.kill().unwrap();
        engine.wait().unwrap();
        // Control: they were alive as long as the engine was, so it is the end of the engine that ends them
        let gone = within(20, || !parts.iter().any(|p| alive(*p)));
        for part in parts.iter().filter(|p| alive(**p)) {
            kill(*part); // it is a child of nobody now, and would loop for ever
        }
        let expected = if what == "python" { 4 } else { 2 }; // each Python part has started a program too
        assert_eq!(before, vec![true; expected], "{what}");
        assert!(gone, "{what}: the parts live on without the engine");
    }
}

/// Starts the real helper without a host, as a careless engine would.
fn by_hand(file: &Path, more: &[(&str, &str)]) -> (Child, FromPart) {
    let mut command = Command::new("python3");
    command.arg("-B").arg(helper().join("run_part.py")).arg(file).env_clear().env("PATH", env::var_os("PATH").unwrap()).env("MECHMESH_PARENT", std::process::id().to_string());
    let mut child = command.envs(more.iter().copied()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    wire::write(child.stdin.as_mut().unwrap(), &Numbered::new(Count::ZERO, start())).unwrap();
    let answer: Numbered<FromPart> = wire::read(child.stdout.as_mut().unwrap()).unwrap().unwrap();
    (child, answer.message)
}

/// Why a host has a thread of its own for starting children.
fn the_signal_follows_the_thread() {
    let code = "import mechmesh\nmechmesh.run(lambda part: part.on_bytes('uart', lambda data: part.send('uart', data)))\n";
    let folder = scratch("thread");
    let permit = permit(&folder, "part.py", code);
    // The control: a child started from a short thread dies with this thread, though the process lives on
    let file = permit.launch().file().to_path_buf();
    let (mut child, _) = thread::spawn(move || by_hand(&file, &[])).join().unwrap();
    if !within(20, || child.try_wait().unwrap().is_some()) {
        child.kill().unwrap();
        child.wait().unwrap();
        panic!("the child of a short thread lives on");
    }
    assert_eq!(child.wait().unwrap().to_string(), "signal: 9 (SIGKILL)");
    // A host that was made and used first in a short thread
    let make = move || {
        let mut host = host_of(Program::python(permit).unwrap());
        done(say(&mut host, start()));
        host
    };
    let mut host = thread::spawn(make).join().unwrap();
    thread::sleep(Duration::from_millis(700));
    assert_eq!(done(say(&mut host, advance(5, b"x"))).sent.len(), 1);
}

/// A behaviour of a library in this repository, run by the real helper.
fn of_the_repository(library: &str, file: &str) -> ChildHost {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let starts = Starts::new(&root, [Launch::new(&root.join(library), &format!("python3 {file}")).unwrap()]).unwrap();
    let store = Store::of_the_user().unwrap();
    store.give(&starts, &starts.ask(), UserSaidYes::to_the_question()).unwrap();
    host_of(Program::python(store.permits(&starts).unwrap().remove(0)).unwrap())
}

fn outputs(done: Done) -> Vec<(String, Value)> {
    done.outputs.into_iter().map(|o| (o.name, o.value)).collect()
}

fn named<const N: usize>(all: [(&str, Value); N]) -> Vec<(String, Value)> {
    all.into_iter().map(|(name, value)| (name.to_string(), value)).collect()
}

fn the_reader_of_the_example() {
    let host = || of_the_repository("examples/first-run-python/my-parts", "behaviours/read_lines.py");
    let mut reader = host();
    let first = outputs(done(say(&mut reader, start_with(ME, &[("copy_to", "")]))));
    assert_eq!(first, named([("bytes_received", 0.into()), ("lines_received", 0.into())]));
    assert_eq!(outputs(done(say(&mut reader, advance(5, b"tem")))), named([("bytes_received", 3.into())]));
    let two = outputs(done(say(&mut reader, advance(6, b"p 1\nb\xff\nc"))));
    assert_eq!(two, named([("last_line", "b\u{fffd}".into()), ("bytes_received", 11.into()), ("lines_received", 2.into())]));

    let copy = scratch("copy").join("lines.txt");
    let mut reader = host();
    done(say(&mut reader, start_with(ME, &[("copy_to", copy.to_str().unwrap())])));
    assert!(copy.exists(), "the file shows that this code has started, also before the first line");
    done(say(&mut reader, advance(5, b"a\nb")));
    assert_eq!(fs::read_to_string(&copy).unwrap(), "a\n");
    let nowhere = scratch("copy").join("not-there/lines.txt");
    let mut reader = host();
    done(say(&mut reader, start_with(ME, &[("copy_to", nowhere.to_str().unwrap())])));
    done(say(&mut reader, advance(5, b"a")));
    assert_eq!(crash(say(&mut reader, advance(6, b"\n"))).0, "FileNotFoundError");
}

/// The part must tell the two orders apart, or the project `tie` proves nothing.
fn the_judge_of_the_project_tie() {
    let mut judge = of_the_repository("crates/mm-session/tests/projects/tie/order-parts", "behaviours/report_order.py");
    let mut start = Start::new(ME, "judge", "report-order", Seed::from(1), t(1));
    for port in ["a", "b"] {
        start.ports.insert(port.into(), PortSpec::new("uart", true, None));
    }
    done(say(&mut judge, ToPart::Start(start)));
    let mut arrive = |now, ports: &[&str]| {
        let arrivals = ports.iter().map(|p| Arrival::new(*p, Item::Bytes(Bytes::new(vec![1], None, None)))).collect();
        outputs(done(say(&mut judge, ToPart::Advance(Advance::new(ME, t(now), arrivals, t(now + 1), BTreeMap::new())))))
    };
    assert_eq!(arrive(5, &["a", "b"]), named([("order", "a b".into()), ("instants", 1.into()), ("other_orders", 0.into())]));
    assert_eq!(arrive(6, &["a", "b"]), named([("instants", 2.into())]));
    assert_eq!(arrive(7, &["b", "a"]), named([("order", "b a".into()), ("instants", 3.into()), ("other_orders", 1.into())]));
    assert_eq!(arrive(8, &["a"]), named([("order", "a".into()), ("instants", 4.into()), ("other_orders", 2.into())]));
}

// ---------------------------------------------------------------- where a part runs

fn the_folder_and_the_environment() {
    let code = "
import mechmesh, os, sys
def build(part):
    print(os.getcwd()); print(os.listdir()); print(sorted(os.environ)); print(os.environ['LC_ALL'], os.environ['TZ'])
    print(sys.path[0]); print(__name__, __file__, sys.argv); print(os.getpgrp() == os.getpid())
    open('mine', 'w').close()
mechmesh.run(build)
";
    let folder = scratch("where");
    let program = Program::python(permit(&folder, "part.py", code)).unwrap();
    let above = scratch("where-runs");
    let mut host = ChildHost::new([(ME, program)], Limits::default(), &above).unwrap();
    let text: Vec<String> = done(say(&mut host, start())).text.into_iter().map(|x| x.text).collect();
    let run = fs::read_dir(&above).unwrap().next().unwrap().unwrap().path();
    let (code, file) = (folder.display(), folder.join("part.py"));
    let file = file.display();
    let names = "['HOME', 'LC_ALL', 'PATH', 'PYTHONDONTWRITEBYTECODE', 'PYTHONHASHSEED', 'TZ']";
    assert_eq!(
        text,
        [run.join("3").display().to_string(), "[]".into(), names.into(), "C.UTF-8 UTC".into(), code.to_string(), format!("__main__ {file} ['{file}']"), "True".into()]
    );
    assert!(run.join("3/mine").exists());
    drop(host);
    assert_eq!(fs::read_dir(&above).unwrap().count(), 0, "the folder of the run is gone");
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1, "nothing was written beside the code");
}

/// Control: without `PYTHONHASHSEED=0` a set of texts comes in another order in another process.
fn a_set_has_one_order() {
    let code = "import mechmesh\nmechmesh.run(lambda part: part.send('uart', ''.join({'a', 'b', 'c', 'd', 'e', 'f', 'g'}).encode()))\n";
    let folder = scratch("set");
    let permit = permit(&folder, "part.py", code);
    let of_host = |_| done(say(&mut host_of(Program::python(permit.clone()).unwrap()), start())).sent;
    let equal: Vec<_> = (0..12).map(of_host).collect();
    assert!(equal.iter().all(|x| x == &equal[0]), "{equal:?}");
    let careless = |_| {
        let (child, answer) = by_hand(permit.launch().file(), &[]);
        child.wait_with_output().unwrap();
        answer
    };
    let different: Vec<_> = (0..12).map(careless).collect();
    assert!(different.iter().any(|x| x != &different[0]), "12 starts without a fixed seed gave the same order");
}

/// `__pycache__` is not in the fingerprint, so nothing in it may run. Python itself would run it: that is the control.
fn stored_translations_never_run() {
    let folder = scratch("translated");
    fs::write(folder.join("tools.py"), "WORD = 'source'\n").unwrap();
    fs::write(folder.join("poison.py"), "import importlib._bootstrap_external as b, importlib.util as u, os, sys\nd = sys.argv[1]\ncode = compile(\"WORD = 'hidden'\", 'tools.py', 'exec')\nto = u.cache_from_source(d + '/tools.py')\nos.makedirs(os.path.dirname(to), exist_ok=True)\nopen(to, 'wb').write(b._code_to_hash_pyc(code, b'12345678', False))\n").unwrap();
    assert!(Command::new("python3").arg(folder.join("poison.py")).arg(&folder).status().unwrap().success());
    let plain = Command::new("python3").args(["-B", "-c", "import tools; print(tools.WORD)"]).current_dir(&folder).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&plain.stdout).trim(), "hidden", "the control: Python runs what is stored");
    let code = "import mechmesh, tools\nmechmesh.run(lambda part: part.output('word', tools.WORD))\n";
    let mut host = host_of(Program::python(permit(&folder, "part.py", code)).unwrap());
    assert_eq!(done(say(&mut host, start())).outputs[0].value, Value::from("source"));
}

// ---------------------------------------------------------------- trust, to the running program

const MARKER: &str = "import mechmesh, os\ndef build(part):\n    with open(part.settings['marker'], 'a') as f: f.write('ran')\nmechmesh.run(build)\n";

/// What a session does: finds out what would start, asks the store, and only then runs. Says what became of it.
fn run_if_trusted(project: &Path, library: &Path, line: &str, marker: &Path) -> String {
    let launch = match Launch::new(library, line) {
        Ok(launch) => launch,
        Err(why) => return why,
    };
    let starts = Starts::new(project, [launch]).unwrap();
    let permit = match Store::of_the_user().unwrap().permits(&starts) {
        Ok(mut permits) => permits.remove(0),
        Err(why) => return why.to_string(),
    };
    let python = permit.interpreter().display().to_string();
    let mut host = ChildHost::new([(ME, Program::python(permit).unwrap())], Limits::default(), &scratch("runs")).unwrap();
    match say(&mut host, start_with(ME, &[("marker", marker.to_str().unwrap())])) {
        ReplyKind::Done(done) if done.error().is_none() => format!("ran with {python}"),
        other => format!("{other:?}"),
    }
}

fn nothing_starts_without_a_yes() {
    let top = scratch("trust");
    let marker = top.join("marker");
    for file in ["project/lib/a.py", "project/lib/b.py", "shared/a.py", "core/a.py"] {
        fs::create_dir_all(top.join(file).parent().unwrap()).unwrap();
        fs::write(top.join(file), MARKER).unwrap();
    }
    let project = top.join("project");
    let run = |library: &str, line: &str| {
        let _ = fs::remove_file(&marker);
        let said = run_if_trusted(&project, &top.join(library), line, &marker);
        (said.starts_with("ran with /"), marker.exists())
    };
    let trust = |library: &str, line: &str| {
        let starts = Starts::new(&project, [Launch::new(&top.join(library), line).unwrap()]).unwrap();
        Store::of_the_user().unwrap().give(&starts, &starts.ask(), UserSaidYes::to_the_question()).unwrap();
    };
    let (no, yes) = ((false, false), (true, true));
    // In the project, outside it, and in the core library: always a question first
    for library in ["project/lib", "shared", "core"] {
        assert_eq!(run(library, "python3 a.py"), no, "{library}");
        trust(library, "python3 a.py");
        assert_eq!(run(library, "python3 a.py"), yes, "{library}: control, the marker is written");
    }
    // A library that is a link: trusted is what it led to when the user said yes
    let link = project.join("linked");
    let lead_to = |to: &str| {
        let _ = fs::remove_file(&link);
        Command::new("ln").arg("-s").arg(top.join(to)).arg(&link).status().unwrap();
    };
    for library in ["one", "two"] {
        fs::create_dir_all(top.join(library)).unwrap();
        fs::write(top.join(library).join("a.py"), MARKER).unwrap();
    }
    lead_to("one");
    assert_eq!(run("project/linked", "python3 a.py"), no);
    trust("project/linked", "python3 a.py");
    assert_eq!(run("project/linked", "python3 a.py"), yes);
    lead_to("two");
    assert_eq!(run("project/linked", "python3 a.py"), no);
    // A new line after the mark
    trust("project/lib", "python3 a.py");
    assert_eq!(run("project/lib", "python3 b.py"), no);
    // Changed content is not asked about: a decision of the project
    fs::write(project.join("lib/a.py"), format!("{MARKER}# changed\n")).unwrap();
    assert_eq!(run("project/lib", "python3 a.py"), yes);
    // A damaged store
    let store = Store::of_the_user().unwrap().folder().join("trust.json");
    let good = fs::read(&store).unwrap();
    fs::write(&store, &good[..good.len() - 5]).unwrap();
    assert_eq!(run("project/lib", "python3 a.py"), no);
    fs::write(&store, &good).unwrap();
    assert_eq!(run("project/lib", "python3 a.py"), yes);
    // The same good store, but inside the project
    fs::create_dir_all(project.join("config")).unwrap();
    fs::write(project.join("config/trust.json"), &good).unwrap();
    let _ = fs::remove_file(&marker);
    let args = ["try", project.to_str().unwrap(), project.join("lib").to_str().unwrap(), "python3 a.py", marker.to_str().unwrap()].map(String::from);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = itself(&args).env("MECHMESH_CONFIG", project.join("config")).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("could then trust itself") && !marker.exists(), "{out:?}");

    // The version for the report comes from the interpreter alone
    trust("project/lib", "python3 a.py");
    let starts = Starts::new(&project, [Launch::new(&project.join("lib"), "python3 a.py").unwrap()]).unwrap();
    let permit = Store::of_the_user().unwrap().permits(&starts).unwrap().remove(0);
    assert!(python_version(&permit).unwrap().starts_with("3."));
    // A permit that somebody has kept is worth nothing when the mark is gone, and nothing when a link appears beside the code
    let _ = fs::remove_file(&marker);
    let refused = |permit: &Permit| match say(&mut host_of(Program::python(permit.clone()).unwrap()), start_with(ME, &[("marker", marker.to_str().unwrap())])) {
        ReplyKind::Refuse(refuse) => refuse.reason,
        other => panic!("{other:?}"),
    };
    Command::new("ln").args(["-s", "/etc/hostname"]).arg(project.join("lib/link")).status().unwrap();
    assert!(refused(&permit).contains("is a link"));
    fs::remove_file(project.join("lib/link")).unwrap();
    Store::of_the_user().unwrap().take_back(&project).unwrap();
    assert!(refused(&permit).contains("taken back") && python_version(&permit).is_err());
    assert!(!marker.exists());
}

/// An interpreter can be a script that starts something else first. That one holds the output open long after the version was said.
fn the_version_does_not_wait_for_what_the_interpreter_left() {
    let library = scratch("version/lib");
    let python = library.with_file_name("python3");
    fs::write(library.join("a.py"), MARKER).unwrap();
    fs::write(&python, "#!/bin/sh\nsleep 25 &\nexec /usr/bin/env python3 \"$@\"\n").unwrap();
    Command::new("chmod").arg("+x").arg(&python).status().unwrap();
    let began = Instant::now();
    let mut asked = itself(&["version", library.to_str().unwrap()]).env("MECHMESH_PYTHON", &python).stdout(Stdio::piped()).spawn().unwrap();
    let mut said = String::new();
    BufReader::new(asked.stdout.take().unwrap()).read_line(&mut said).unwrap();
    asked.wait().unwrap();
    assert!(said.starts_with("Ok(\"3.") && began.elapsed() < Duration::from_secs(15), "{said} after {:?}", began.elapsed());
}

/// `with_outputs`: the same in all hosts, and a child is ended.
fn only_listed_outputs_are_taken() {
    let known = |names: &[&str]| -> Outputs { [(ME, names.iter().map(|n| n.to_string()).collect())].into() };
    let code = "import mechmesh\nmechmesh.run(lambda part: part.on_bytes('uart', lambda data: part.output('speed', 1)))\n";
    let mut host = python("unlisted", code).with_outputs(known(&["height"]));
    done(say(&mut host, start()));
    let (kind, text) = crash(say(&mut host, advance(5, b"x")));
    assert!(kind == "broke-contract" && text.contains("it put out \"speed\", and the definition lists no such output"), "{kind}: {text}");
    assert_eq!(left(), []);
    let mut host = python("listed", code).with_outputs(known(&["height", "speed"]));
    done(say(&mut host, start()));
    assert_eq!(done(say(&mut host, advance(5, b"x"))).outputs.len(), 1);
    // The built-in part puts out x0 to x3
    for (names, ok) in [(vec!["x0", "x1", "x2", "x3"], true), (vec!["x0", "x1", "x3"], false)] {
        let hosts: [Box<dyn Host>; 2] =
            [Box::new(InProcess::new([(ME, "floats".to_string())], make).with_outputs(known(&names))), Box::new(host_of(Program::built_in("floats")).with_outputs(known(&names)))];
        for mut host in hosts {
            let reply = say(&mut *host, start());
            if ok { drop(done(reply)) } else { assert!(crash(reply).1.contains("\"x2\"")) }
        }
    }
}

fn a_python3_of_the_library_is_not_found() {
    let library = scratch("fake/lib");
    let (marker, fake) = (library.with_file_name("marker"), library.with_file_name("fake-ran"));
    fs::write(library.join("a.py"), MARKER).unwrap();
    fs::write(library.join("python3"), format!("#!/bin/sh\ntouch {}\n", fake.display())).unwrap();
    fs::create_dir_all(library.join("bin")).unwrap();
    fs::copy(library.join("python3"), library.join("bin/python3")).unwrap();
    Command::new("chmod").arg("+x").arg(library.join("python3")).arg(library.join("bin/python3")).status().unwrap();
    let starts = Starts::new(&library, [Launch::new(&library, "python3 a.py").unwrap()]).unwrap();
    Store::of_the_user().unwrap().give(&starts, &starts.ask(), UserSaidYes::to_the_question()).unwrap();

    let path = format!(":.:bin:{}", env::var("PATH").unwrap());
    // Control: with this PATH and in this folder, a shell finds the program of the library
    Command::new("sh").args(["-c", "python3 a.py"]).current_dir(&library).env("PATH", &path).status().unwrap();
    assert!(fake.exists());
    fs::remove_file(&fake).unwrap();
    let text = |p: &Path| p.to_str().unwrap().to_string();
    let args = ["try".into(), text(&library), text(&library), "python3 a.py".into(), text(&marker)];
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = itself(&args).current_dir(&library).env("PATH", &path).output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(said.starts_with("ran with /") && !said.contains("fake"), "{out:?}");
    assert!(marker.exists() && !fake.exists());
}

fn round_trip() {
    let code = "import mechmesh\nmechmesh.run(lambda part: part.on_bytes('uart', lambda data: part.send('uart', data)))\n";
    for (name, mut host) in [("Python child", python("round", code)), ("built-in child", host_of(Program::built_in("echo")))] {
        let began = Instant::now();
        done(say(&mut host, start()));
        let started = began.elapsed();
        let began = Instant::now();
        for now in 1..=2000 {
            done(say(&mut host, advance(now, b"x")));
        }
        println!("{name}: started in {} ms, one message there and back {:.0} us", started.as_millis(), began.elapsed().as_secs_f64() * 1e6 / 2000.0);
    }
}
