//! The ground on which the rule tests of the fence run: the outer limit, the starter, and what the test sees.
//!
//! **The thing under test is never the only net.** A test that lets a program copy itself stands on a [`Ground`]:
//! a limit of Linux on the processes of one user, set here and tried out with harmless programs before anything
//! hostile starts. Three more nets: each copy ends by itself at a last moment; as root, the tests use a user number
//! of their own, all processes of which are ended at the end of the test; and a watchdog does the same if the test
//! itself hangs or dies.
//!
//! Who is who: the *test* starts the *starter* (this test program again, as a plain user, in the place of the engine),
//! and that one starts the program through the fence. The test holds the other end of the program's output, its
//! *line*. Every copy of the program inherits the line. So the line ends at the moment at which no process of the run
//! exists any more, however fast they follow each other.

use mm_host::fence::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::{MetadataExt, PermissionsExt, chown};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::sleep;
use std::time::{Duration, Instant};

const PLAN: &str = "MECHMESH_FENCE_RULES_PLAN";
/// The line of a run must have ended when the fence reports the end. This is only the time that the two readers of this test may
/// lie apart.
const READERS_APART: Duration = Duration::from_millis(250);
/// Hundredths of a second after which every program of a test ends by itself.
const LIFE: u64 = 1200;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
static COUNT: AtomicU32 = AtomicU32::new(0);

fn until(longest: Duration, mut so: impl FnMut() -> bool) -> bool {
    let begin = Instant::now();
    while !so() {
        if begin.elapsed() > longest {
            return false;
        }
        sleep(Duration::from_millis(5));
    }
    true
}

/// How many processes and threads this user has, as Linux counts them: also those that have ended and were not yet asked for it.
fn of_user(user: u32) -> u64 {
    let mut found = 0;
    for entry in fs::read_dir("/proc").unwrap().flatten() {
        if entry.file_name().to_str().is_none_or(|name| name.parse::<u32>().is_err()) {
            continue;
        }
        let Ok(status) = fs::read_to_string(entry.path().join("status")) else { continue };
        let value = |key: &str| status.lines().find_map(|line| line.strip_prefix(key)).unwrap_or("").trim().to_owned();
        let owner = value("Uid:").split_whitespace().next().and_then(|word| word.parse().ok());
        if owner == Some(user) {
            found += value("Threads:").parse().unwrap_or(1);
        }
    }
    found
}

/// Processes whose program is a file of this folder. Every ground has a folder of its own. One that is ending has no file any more.
fn running(dir: &Path) -> Vec<(u32, PathBuf)> {
    let all = fs::read_dir("/proc").unwrap().flatten();
    let all = all.filter_map(|entry| Some((entry.file_name().to_str()?.parse().ok()?, fs::read_link(entry.path().join("exe")).ok()?)));
    all.filter(|(_, file)| file.starts_with(dir)).collect()
}

pub struct Ground {
    dir: PathBuf,
    /// The user that runs everything. `own`: it exists for this test only.
    user: u32,
    own: bool,
    already: u64,
    most: u64,
    watchdog: Option<Child>,
    crowds: Vec<Child>,
    _alone: MutexGuard<'static, ()>,
}

impl Ground {
    /// At most `room` processes more than now, whatever the fence does. Tried out before it is relied on.
    pub fn new(room: u64) -> Ground {
        let alone = ONE_AT_A_TIME.lock().unwrap_or_else(|broken| broken.into_inner());
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("mechmesh-fence-rules-{}-{number}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let me = fs::metadata(&dir).unwrap().uid();
        let own = me == 0;
        let user = if own { 1_000_000_000 + std::process::id() * 64 % 900_000_000 + number } else { me };

        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fence_ground/hostile.c");
        let mut compiler = Command::new("cc");
        compiler.args(["-static", "-O1", "-Wall", "-Wextra", "-Werror", "-o"]).arg(dir.join("hostile")).arg(source).arg("-lpthread");
        let made = compiler.output().expect("a C compiler is needed: cc");
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        // Copies, because a plain user cannot always reach the build folder of root.
        fs::copy(env!("CARGO_BIN_EXE_mechmesh"), dir.join("mechmesh")).unwrap();
        fs::copy(std::env::current_exe().unwrap(), dir.join("starter")).unwrap();
        fs::copy(dir.join("hostile"), dir.join("crowd")).unwrap();
        fs::write(dir.join("secret"), "the-secret-of-the-user").unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        if own {
            chown(&dir, Some(user), Some(user)).unwrap();
            chown(dir.join("secret"), Some(user), Some(user)).unwrap();
        }
        fs::set_permissions(dir.join("secret"), fs::Permissions::from_mode(0o600)).unwrap();

        let already = if own { 0 } else { of_user(user) };
        let mut ground = Ground { dir, user, own, already, most: already + room, watchdog: None, crowds: Vec::new(), _alone: alone };
        if own {
            let words = ["watchdog".to_owned(), user.to_string(), "60".to_owned()];
            ground.watchdog = Some(Command::new(ground.hostile()).args(words).spawn().unwrap());
        }
        ground.try_the_outer_limit(room);
        ground
    }

    /// A harmless program asks for more than the limit allows, and must be stopped at it.
    fn try_the_outer_limit(&self, room: u64) {
        let tried = self.held().arg(self.hostile()).args(["fill", &self.last_moment(), &(room + 60).to_string()]).output().unwrap();
        let said = String::from_utf8_lossy(&tried.stdout).into_owned();
        let made: u64 = said
            .trim()
            .strip_prefix("made ")
            .and_then(|n| n.parse().ok())
            .unwrap_or_else(|| panic!("the outer limit could not be tried: {said}{}", String::from_utf8_lossy(&tried.stderr)));
        // The program itself counts too. Other programs of the same user come and go if the user is not ours alone.
        let apart = if self.own { 1 } else { 25 };
        assert!(made.abs_diff(room - 1) <= apart, "the outer limit does not hold: {made} processes with room for {room}");
    }

    pub fn hostile(&self) -> PathBuf {
        self.dir.join("hostile")
    }

    fn last_moment(&self) -> String {
        let up = fs::read_to_string("/proc/uptime").unwrap();
        let (seconds, rest) = up.split_whitespace().next().unwrap().split_once('.').unwrap();
        (seconds.parse::<u64>().unwrap() * 100 + rest.parse::<u64>().unwrap() + LIFE).to_string()
    }

    /// A command inside the outer limit, as a plain user, without crash files.
    fn held(&self) -> Command {
        let mut command = Command::new(self.hostile());
        command.args(["outer", &if self.own { self.user } else { 0 }.to_string(), &self.most.to_string()]);
        command
    }

    /// Other programs of the same user. Gives back how many processes and threads the user has now.
    pub fn crowd(&mut self, processes: u32, threads: u32) -> u64 {
        let mut command = self.held();
        command.arg(self.dir.join("crowd")).args(["crowd", &self.last_moment(), &processes.to_string(), &threads.to_string()]);
        let mut child = command.stdout(Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.as_mut().unwrap()).read_line(&mut line).unwrap();
        assert_eq!(line, "ready\n");
        self.crowds.push(child);
        self.tasks()
    }

    /// The other programs end.
    pub fn crowd_goes(&mut self) {
        for mut one in self.crowds.drain(..) {
            one.kill().unwrap();
            one.wait().unwrap();
        }
        let crowd = self.dir.join("crowd");
        assert!(until(Duration::from_secs(5), || running(&self.dir).iter().all(|one| one.1 != crowd)));
    }

    /// Holds a process, so that nobody can end it until the holder is dropped. This is how a process looks that hangs in Linux.
    pub fn hold(&self, process: u32) -> Holder {
        let mut command = self.held();
        command.arg(self.hostile()).args(["hold", &process.to_string()]);
        let mut holder = command.stdout(Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(holder.stdout.as_mut().unwrap()).read_line(&mut line).unwrap();
        assert_eq!(line, "holds\n");
        Holder(holder)
    }

    pub fn tasks(&self) -> u64 {
        of_user(self.user)
    }

    /// How far a count of the user's processes may be wrong. Exact when nobody else is this user.
    pub fn noise(&self) -> u64 {
        if self.own { 0 } else { 10 }
    }

    pub fn run(&self, setup: Setup) -> Run {
        let listener = UnixListener::bind(self.dir.join("door")).unwrap();
        fs::set_permissions(self.dir.join("door"), fs::Permissions::from_mode(0o777)).unwrap();
        let mut arguments = vec![setup.program[0].to_owned(), self.last_moment()];
        arguments.extend(setup.program[1..].iter().map(|word| (*word).to_owned()));
        let program = Program { file: self.hostile(), arguments, environment: BTreeMap::new(), folder: self.dir.clone() };
        let mut policy = setup.policy;
        if let Some(files) = policy.files.as_mut() {
            files.rules.push(PathRule { path: self.hostile(), may: May::ReadAndStart });
        }
        let form = match setup.form {
            Some(Form::Alone) => "alone",
            Some(Form::WithKeeper) => "keeper",
            None => "no fence",
        };
        let plan = json!({ "form": form, "start": Start { policy, program }, "before": setup.before_unfenced });
        fs::write(self.dir.join("plan"), plan.to_string()).unwrap();

        let mut command = self.held();
        for (name, value) in setup.around {
            command.arg(self.hostile()).arg(name);
            command.arg(if name == "leak" { self.dir.join("secret") } else { PathBuf::from(value) });
        }
        command.arg(self.dir.join("starter")).args(["--exact", "starter", "--test-threads=1", "--nocapture"]);
        command.env(PLAN, &self.dir).stdin(Stdio::null()).stdout(Stdio::null());
        let before = running(&self.dir).into_iter().map(|one| one.0).collect();
        let starter = command.spawn().unwrap();

        listener.set_nonblocking(true).unwrap();
        let mut ends = Vec::new();
        let came = until(Duration::from_secs(10), || {
            while let Ok((stream, _)) = listener.accept() {
                stream.set_nonblocking(false).unwrap();
                ends.push(stream);
            }
            ends.len() == 2
        });
        assert!(came, "the starter did not start");
        fs::remove_file(self.dir.join("door")).unwrap();
        let line = ends.pop().unwrap();
        let reports = ends.pop().unwrap();
        let told = Seen::read(reports.try_clone().unwrap());
        Run { starter, reports, told, line: Seen::read(line), before, dir: self.dir.clone() }
    }
}

impl Drop for Ground {
    fn drop(&mut self) {
        for one in &mut self.crowds {
            let _ = one.kill();
        }
        if self.own {
            let _ = Command::new(self.hostile()).args(["sweep", &self.user.to_string()]).status();
        } else {
            // This user has other programs, so only those of this folder are ended, again and again until none is left.
            until(Duration::from_secs(20), || {
                let left: Vec<String> = running(&self.dir).iter().map(|one| one.0.to_string()).collect();
                if !left.is_empty() {
                    let _ = Command::new(self.hostile()).arg("end").args(&left).status();
                }
                left.is_empty()
            });
        }
        for one in &mut self.crowds {
            let _ = one.wait();
        }
        if let Some(mut watchdog) = self.watchdog.take() {
            let _ = watchdog.kill();
            let _ = watchdog.wait();
        }
        if !self.own {
            // The next ground counts what this user has. Linux still counts a process that has ended until somebody asked for its end.
            until(Duration::from_secs(5), || of_user(self.user) <= self.already + 5);
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

pub struct Holder(Child);

impl Drop for Holder {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub struct Setup {
    /// `None`: the control, without any fence.
    pub form: Option<Form>,
    pub policy: Policy,
    pub program: Vec<&'static str>,
    /// Helpers around the starter, each with one value: what the engine and the PC are like.
    pub around: Vec<(&'static str, &'static str)>,
    /// Helpers around the program when there is no fence, in place of one that is wrong in one way.
    pub before_unfenced: Vec<String>,
}

/// Lines that came over one connection, and when it ended.
#[derive(Clone)]
pub struct Seen(Arc<Mutex<(Vec<String>, Option<Instant>)>>);

impl Seen {
    fn read(stream: UnixStream) -> Seen {
        let seen = Seen(Arc::default());
        let to = seen.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stream).lines() {
                let Ok(line) = line else { break };
                to.0.lock().unwrap().0.push(line);
            }
            to.0.lock().unwrap().1 = Some(Instant::now());
        });
        seen
    }

    pub fn lines(&self) -> Vec<String> {
        self.0.lock().unwrap().0.clone()
    }

    fn with(&self, begin: &str) -> Option<String> {
        self.0.lock().unwrap().0.iter().find_map(|line| line.strip_prefix(begin).map(str::to_owned))
    }

    fn ended(&self) -> bool {
        self.0.lock().unwrap().1.is_some()
    }
}

pub struct Run {
    starter: Child,
    reports: UnixStream,
    told: Seen,
    /// What the program said.
    pub line: Seen,
    /// Processes of this ground that were there already: the crowd, for example.
    before: Vec<u32>,
    dir: PathBuf,
}

impl Run {
    /// Waits for a report of the starter that begins so.
    fn report(&self, begin: &str, longest: Duration) -> Result<String, String> {
        until(longest, || self.told.with(begin).is_some() || self.told.ended());
        self.told.with(begin).ok_or_else(|| format!("no report \"{begin}\" within {longest:?}. Reports: {:?}", self.told.lines()))
    }

    /// The program and the process that was started for it (the keeper, or the program itself).
    pub fn started(&self) -> Result<(u32, u32), String> {
        let both = self.report("started ", Duration::from_secs(15))?;
        let (program, process) = both.split_once(' ').unwrap();
        Ok((program.parse().unwrap(), process.parse().unwrap()))
    }

    /// What the fence said at the start: the notes, one after the other. Nothing when there is no fence.
    pub fn notes(&self) -> Result<Vec<Note>, String> {
        self.started()?;
        Ok(self.told.with("notes ").map(|notes| serde_json::from_str(&notes).unwrap()).unwrap_or_default())
    }

    pub fn not_started(&self) -> Result<NotStarted, String> {
        let said = self.report("not started ", Duration::from_secs(20))?;
        Ok(serde_json::from_str(&said).unwrap())
    }

    /// Waits for the first of the two.
    pub fn started_or_not(&self) -> Result<Option<NotStarted>, String> {
        until(Duration::from_secs(20), || self.told.with("started ").is_some() || self.told.with("not started ").is_some());
        if self.told.with("started ").is_some() { Ok(None) } else { self.not_started().map(Some) }
    }

    pub fn program_says(&self, begin: &str) -> Result<String, String> {
        until(Duration::from_secs(8), || self.line.with(begin).is_some() || self.line.ended());
        self.line.with(begin).ok_or_else(|| format!("the program did not say \"{begin}\". It said {:?}. Reports: {:?}", self.line.lines(), self.told.lines()))
    }

    /// Waits for the end as the fence reports it, and looks in that moment whether a process of the run is left.
    /// The report of the keeper, if there is one.
    pub fn end_leaves_nothing(&self, longest: Duration) -> Result<Option<Ended>, String> {
        let report = self.report("ended ", longest)?;
        let nothing_left = until(READERS_APART, || self.line.ended());
        let keeper = self.told.with("started ").and_then(|both| both.split_once(' ').and_then(|two| two.1.parse().ok()));
        let others = self.others(keeper);
        if !nothing_left {
            return Err(format!("the end was reported ({report}), and processes of the run still exist: {}", self.about(&others)));
        }
        if !others.is_empty() {
            return Err(format!("the end was reported ({report}), and {} processes are left: {others:?}", others.len()));
        }
        Ok(serde_json::from_str(&report).unwrap())
    }

    /// The report of the end, in the words in which it came, and how long it took. It does not look whether something is left.
    pub fn end_as_told(&self, longest: Duration) -> Result<(String, Duration), String> {
        let begin = Instant::now();
        self.report("ended ", longest).map(|report| (report, begin.elapsed()))
    }

    /// Is this process there, and not only its remains?
    pub fn is_there(process: u32) -> bool {
        let status = fs::read_to_string(format!("/proc/{process}/status")).unwrap_or_default();
        status.lines().any(|line| line.starts_with("State:") && !line.contains(['Z', 'X']))
    }

    /// Everything must be gone within this time, without a report: the one who would give it is dead.
    pub fn gone_within(&self, longest: Duration) -> Result<(), String> {
        if until(longest, || self.line.ended()) {
            return Ok(());
        }
        Err(format!("after {longest:?} processes of the run still exist: {}", self.about(&self.others(None))))
    }

    fn about(&self, others: &[u32]) -> String {
        let mut said = self.line.lines();
        said.truncate(12);
        format!("{} found now, the program said {said:?}", others.len())
    }

    /// Processes of the run but the starter and the keeper, which may still be about to end.
    fn others(&self, keeper: Option<u32>) -> Vec<u32> {
        let crowd = self.dir.join("crowd");
        let all = running(&self.dir).into_iter().filter(|one| one.1 != crowd).map(|one| one.0);
        all.filter(|one| *one != self.starter.id() && Some(*one) != keeper && !self.before.contains(one)).collect()
    }

    /// Looks again and again how many copies of the program exist, until the end is reported or the time is over.
    pub fn most_copies(&self, longest: Duration) -> usize {
        let program = self.dir.join("hostile");
        let mut most = 0;
        until(longest, || {
            let now = running(&self.dir);
            most = most.max(now.iter().filter(|(one, file)| *file == program && !self.before.contains(one)).count());
            self.told.with("ended ").is_some() || self.told.ended()
        });
        most
    }

    pub fn ask_for_the_end(&mut self) {
        self.reports.write_all(b"end\n").unwrap();
    }

    /// The starter ends as an engine that is killed.
    pub fn kill_starter(&mut self) {
        self.starter.kill().unwrap();
        self.starter.wait().unwrap();
    }

    /// The process that the starter started: the keeper, if there is one.
    pub fn kill_keeper(&self) -> Result<(), String> {
        let keeper = self.started()?.1;
        let done = Command::new(self.dir.join("hostile")).args(["end", &keeper.to_string()]).status().unwrap();
        if done.success() { Ok(()) } else { Err(format!("the keeper {keeper} was not there")) }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.starter.kill();
        let _ = self.starter.wait();
    }
}

// ---- the other side: the starter, in the place of the engine ----

/// Does nothing, unless a test started this program again for it.
pub fn be_the_starter() {
    let Some(dir) = std::env::var_os(PLAN).map(PathBuf::from) else { return };
    let plan: Value = serde_json::from_str(&fs::read_to_string(dir.join("plan")).unwrap()).unwrap();
    let start: Start = serde_json::from_value(plan["start"].clone()).unwrap();
    let mut reports = UnixStream::connect(dir.join("door")).unwrap();
    let line = UnixStream::connect(dir.join("door")).unwrap();
    // Before the program starts: later a hostile one may have taken all the room for threads.
    let asked = Seen::read(reports.try_clone().unwrap());

    let form = match plan["form"].as_str().unwrap() {
        "alone" => Form::Alone,
        "keeper" => Form::WithKeeper,
        _ => return without_a_fence(&start.program, plan["before"].as_array().unwrap(), reports, &asked, line),
    };
    let with_keeper = matches!(form, Form::WithKeeper);
    let fenced = Fenced::start(&dir.join("mechmesh"), form, &start, &[line.as_fd()]);
    drop(line);
    let mut fenced = match fenced {
        Ok(fenced) => fenced,
        Err(why) => return writeln!(reports, "not started {}", serde_json::to_string(&why).unwrap()).unwrap(),
    };
    let program = fenced.started().process;
    writeln!(reports, "notes {}", serde_json::to_string(&fenced.started().notes).unwrap()).unwrap();
    writeln!(reports, "started {program} {}", fenced.process().id()).unwrap();

    let mut passed_on = false;
    loop {
        if asked.with("end").is_some() && !passed_on {
            fenced.end();
            passed_on = true;
        }
        if with_keeper {
            match fenced.next(Duration::from_millis(20)) {
                Ok(Some(News::Ended(ended))) => {
                    writeln!(reports, "ended {}", serde_json::to_string(&ended).unwrap()).unwrap();
                    break;
                }
                Ok(Some(_)) => {}
                Ok(None) => return writeln!(reports, "the keeper is gone and reported no end").unwrap(),
                Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
                Err(error) => return writeln!(reports, "no news: {error}").unwrap(),
            }
        } else {
            if fenced.process().try_wait().unwrap().is_some() {
                writeln!(reports, "ended null").unwrap();
                break;
            }
            sleep(Duration::from_millis(5));
        }
    }
    // The test looks now. It closes its side, or ends this process.
    until(Duration::from_secs(30), || asked.ended());
}

fn without_a_fence(program: &Program, before: &[Value], mut reports: UnixStream, asked: &Seen, line: UnixStream) {
    let words = before.iter().map(|word| word.as_str().unwrap().to_owned());
    let mut words: Vec<String> = words.chain([program.file.to_str().unwrap().to_owned()]).collect();
    words.extend(program.arguments.iter().cloned());
    let mut command = Command::new(&words[0]);
    command.args(&words[1..]).env_clear().current_dir(&program.folder).stdout(Stdio::from(OwnedFd::from(line)));
    let mut child = command.spawn().unwrap();
    drop(command);
    writeln!(reports, "started {} {}", child.id(), child.id()).unwrap();
    child.wait().unwrap();
    writeln!(reports, "ended null").unwrap();
    until(Duration::from_secs(30), || asked.ended());
}
