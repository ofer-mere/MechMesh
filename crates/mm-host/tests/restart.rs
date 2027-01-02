//! A second `start` of one part: a new life. Whatever runs for the part is ended first, with everything that it has started.
#![cfg(target_os = "linux")]

use mm_contract::*;
use mm_host::*;
use mm_types::{Count, Seed, Time};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use std::{env, fs};

fn all() {
    run(&[
        ("a_new_life_knows_nothing_of_the_old_one", a_new_life_knows_nothing_of_the_old_one),
        ("the_old_life_is_ended_before_the_new_one_begins", the_old_life_is_ended_before_the_new_one_begins),
        ("a_part_that_crashed_starts_again", a_part_that_crashed_starts_again),
        ("a_part_that_does_not_answer", a_part_that_does_not_answer),
        ("several_begin_again_together", several_begin_again_together),
        ("a_mark_that_was_taken_back", a_mark_that_was_taken_back),
    ]);
}

/// Runs all tests of this file in a copy of this program: beside a copy can lie a helper of our own, and it gets a store for trust marks of its
/// own. A program cannot safely change its own environment.
#[test]
fn in_a_program_of_its_own() {
    if env::var_os("MM_HOST_TEST").is_some() {
        return all();
    }
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("restart-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let copy = folder.join("program");
    fs::copy(env::current_exe().unwrap(), &copy).unwrap();
    // Outside of the repository, which can be a project: see `children.rs`
    let config = env::temp_dir().join(format!("mechmesh-restart-config-{}", std::process::id()));
    let mut command = Command::new(&copy);
    command.args(["--exact", "in_a_program_of_its_own", "--nocapture"]).env("MM_HOST_TEST", &folder).env("MECHMESH_CONFIG", &config);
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

fn start(part: u32, at: u64, life: u64) -> ToPart {
    let mut start = Start::new(PartId(part), format!("p{part}"), "x", Seed::from(1), t(at + 1));
    (start.at, start.life) = (t(at), Count::new(life).unwrap());
    ToPart::Start(start)
}

fn advance(part: u32, now: u64) -> ToPart {
    ToPart::Advance(Advance::new(PartId(part), t(now), vec![], t(now + 1), BTreeMap::new()))
}

fn say(host: &mut dyn Host, message: ToPart) -> ReplyKind {
    let mut replies = host.exchange(vec![message]);
    assert_eq!(replies.len(), 1);
    replies.remove(0).what
}

/// The texts of a good answer.
fn texts(reply: ReplyKind) -> Vec<String> {
    match reply {
        ReplyKind::Done(done) if done.error().is_none() => done.text.into_iter().map(|line| line.text).collect(),
        other => panic!("{other:?}"),
    }
}

/// Counts its turns, and says so. Its first turn also writes down who is still there from an earlier life.
struct Counts(u32);
static ALIVE: AtomicU32 = AtomicU32::new(0);
impl Counts {
    fn done(&mut self, part: PartId, now: Time) -> Turn {
        self.0 += 1;
        assert!(now != t(66), "at 66");
        let mut done = Done::new(part, Next::Wake(now.after(1).unwrap()));
        done.text = vec![TimedText::new(now, format!("turn {} of {}", self.0, ALIVE.load(Ordering::SeqCst)))];
        Turn::Done(done)
    }
}
impl Part for Counts {
    fn start(&mut self, start: &Start) -> Result<Turn, Refuse> {
        ALIVE.fetch_add(1, Ordering::SeqCst);
        Ok(self.done(start.part, start.at))
    }
    fn advance(&mut self, advance: &Advance) -> Turn {
        self.done(advance.part, advance.time)
    }
}
impl Drop for Counts {
    fn drop(&mut self) {
        ALIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The same in Python. A file in the working folder counts too: the new life has a new folder.
const COUNTS: &str = "import mechmesh, os
def build(part):
    turns = []
    def beat():
        turns.append(1)
        seen = len(os.listdir('.'))
        open(f'turn{len(turns)}', 'w').close()
        if part.now_ns == 66:
            raise ValueError('at 66')
        print(f'turn {len(turns)} of 1, files {seen}')
        part.after(1, beat)
    beat()
mechmesh.run(build)
";

fn child(name: &str, code: &str, limits: Limits) -> ChildHost {
    ChildHost::new([(PartId(3), Program::python(permit(name, code)).unwrap())], limits, &scratch("runs")).unwrap()
}

fn in_process() -> InProcess {
    InProcess::new([(PartId(3), "counts".into())], |_| Ok(Box::new(Counts(0))))
}

fn a_new_life_knows_nothing_of_the_old_one() {
    let mut inside = in_process();
    assert_eq!(texts(say(&mut inside, start(3, 0, 0))), ["turn 1 of 1"]);
    assert_eq!(texts(say(&mut inside, advance(3, 1))), ["turn 2 of 1"]);
    assert_eq!(texts(say(&mut inside, start(3, 5, 1))), ["turn 1 of 1"], "a new one, and the old one was dropped before");
    assert_eq!(texts(say(&mut inside, advance(3, 6))), ["turn 2 of 1"]);

    let mut child = child("counts", COUNTS, Limits::default());
    assert_eq!(texts(say(&mut child, start(3, 0, 0))), ["turn 1 of 1, files 0"]);
    assert_eq!(texts(say(&mut child, advance(3, 1))), ["turn 2 of 1, files 1"]);
    for life in 1..4 {
        assert_eq!(texts(say(&mut child, start(3, 5 * life, life))), ["turn 1 of 1, files 0"], "life {life}");
        assert_eq!(texts(say(&mut child, advance(3, 5 * life + 1))), ["turn 2 of 1, files 1"], "life {life}");
        assert_eq!(left().len(), 1, "life {life}: only the new one runs");
    }
    assert_eq!(say(&mut child, ToPart::Stop(Stop::new(PartId(3), StopReason::Finished))), ReplyKind::Stopped);
}

/// It does not listen to the signal that asks it to end, and it has started a program of its own, which does not listen either.
const STAYS: &str = "import mechmesh, os, signal, subprocess
signal.signal(signal.SIGTERM, signal.SIG_IGN)
def build(part):
    here = [p for p in os.listdir('/proc') if p.isdigit() and p != str(os.getpid())]
    def folder(p):
        try:
            return os.readlink(f'/proc/{p}/cwd')
        except OSError:
            return ''
    mine = os.path.dirname(os.getcwd())
    print('others', len([p for p in here if folder(p).startswith(mine)]))
    subprocess.Popen(['sleep', '1000'])
    part.after(1, lambda: None)
mechmesh.run(build)
";

fn the_old_life_is_ended_before_the_new_one_begins() {
    let mut host = child("stays", STAYS, Limits::default());
    for life in 0..3 {
        assert_eq!(texts(say(&mut host, start(3, life, life))), ["others 0"], "life {life}");
        assert_eq!(left().len(), 2, "life {life}: the part and its program");
    }
    drop(host);
    assert!(left().is_empty());
}

fn a_part_that_crashed_starts_again() {
    let crashed = |reply: ReplyKind| matches!(&reply, ReplyKind::Done(done) if done.error().is_some()) || matches!(reply, ReplyKind::Crashed { .. });
    let mut hosts: [Box<dyn Host>; 2] = [Box::new(in_process()), Box::new(child("crashes", COUNTS, Limits::default()))];
    for host in &mut hosts {
        texts(say(&mut **host, start(3, 0, 0)));
        assert!(crashed(say(&mut **host, advance(3, 66))));
        assert!(texts(say(&mut **host, start(3, 70, 1)))[0].starts_with("turn 1 of 1"));
        texts(say(&mut **host, advance(3, 71)));
    }
}

/// It hangs in its first life. The engine ends the run then; the host can start it again all the same, and nothing is left of the old one.
fn a_part_that_does_not_answer() {
    let marker = scratch("hangs").join("hung");
    let code = format!(
        "import mechmesh, os, signal, subprocess
signal.signal(signal.SIGTERM, signal.SIG_IGN)
def build(part):
    def beat():
        if not os.path.exists({marker:?}):
            open({marker:?}, 'w').close()
            subprocess.Popen(['sleep', '1000'])
            while True: pass
        print('alive')
    part.after(1, beat)
mechmesh.run(build)
"
    );
    let mut host = child("hangs", &code, short());
    texts(say(&mut host, start(3, 0, 0)));
    assert!(matches!(say(&mut host, advance(3, 1)), ReplyKind::NoAnswer { .. }));
    assert!(left().is_empty(), "{:?}", left());
    texts(say(&mut host, start(3, 5, 1)));
    assert_eq!(texts(say(&mut host, advance(3, 6))), ["alive"]);
}

/// One batch with two that begin again and one that goes on.
fn several_begin_again_together() {
    let program = Program::python(permit("several", COUNTS)).unwrap();
    let mut host = ChildHost::new((1..4).map(|n| (PartId(n), program.clone())), Limits::default(), &scratch("runs")).unwrap();
    let said = |replies: Vec<Reply>| replies.into_iter().map(|r| (r.part.0, texts(r.what).remove(0))).collect::<Vec<_>>();
    said(host.exchange((1..4).map(|n| start(n, 0, 0)).collect()));
    let replies = said(host.exchange(vec![start(1, 1, 1), advance(2, 1), start(3, 1, 1)]));
    assert_eq!(replies, [(1, "turn 1 of 1, files 0".to_string()), (2, "turn 2 of 1, files 1".into()), (3, "turn 1 of 1, files 0".into())]);
    assert_eq!(left().len(), 3);
}

/// Every start asks for the permit, also a later one.
fn a_mark_that_was_taken_back() {
    let mut host = child("taken-back", COUNTS, Limits::default());
    texts(say(&mut host, start(3, 0, 0)));
    assert!(Store::of_the_user().unwrap().take_back(&scratch("taken-back")).unwrap());
    let ReplyKind::Refuse(refuse) = say(&mut host, start(3, 1, 1)) else { panic!("it started") };
    assert!(refuse.reason.contains("trust mark"), "{}", refuse.reason);
    assert!(left().is_empty());
}
