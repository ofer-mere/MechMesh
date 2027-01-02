//! The fence, attacked by small programs that this test makes and starts itself.
//!
//! The program has a main of its own, because it starts itself again as the fence (`fenced`) and as an engine that is killed (`engine`).
//! The attacks are in C (`fence_programs/attack.c`): they need calls that Rust offers only as `unsafe`. **Each attack also runs without the walls, and must work there.**
//!
//! Nothing here can leave a crash file: this process sets the core limit to 1 byte first, everything that it starts inherits that, and the programs that crash look at it before.
//! With `MM_FENCE_ATTACK` set, that file is used as the attack program and nothing is compiled: so the tests run on a small machine too.

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn main() {}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn main() {
    linux::main()
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod linux {
    use mm_host::fence::*;
    use std::collections::BTreeMap;
    use std::fs::{self, File};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
    use std::os::unix::net::{UnixDatagram, UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::process::{Child, ChildStdout, Command, Stdio};
    use std::time::{Duration, Instant};
    use std::{env, thread};

    pub fn main() {
        let words: Vec<String> = env::args().skip(1).collect();
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let code = match words[..] {
            ["fenced"] => serve(Role::Alone),
            ["fenced", "--keep"] => serve(Role::Keeper),
            ["fenced", "--keep", "--inner"] => serve(Role::InnerKeeper),
            ["fenced", "--below-keeper"] => serve(Role::BelowKeeper),
            ["engine", folder, form] => engine_to_be_killed(Path::new(folder), form),
            _ => run_tests(&words),
        };
        std::process::exit(code.into());
    }

    type Test = (&'static str, fn(&Place));
    const TESTS: &[Test] = &[
        ("a_program_starts_in_both_forms_and_finds_what_it_needs", a_program_starts_in_both_forms_and_finds_what_it_needs),
        ("the_attacks_work_without_the_walls_and_not_inside", the_attacks_work_without_the_walls_and_not_inside),
        ("a_signal_to_the_own_session_does_not_reach_the_keeper", a_signal_to_the_own_session_does_not_reach_the_keeper),
        ("every_checked_signal_arrives_once", every_checked_signal_arrives_once),
        ("a_missing_call_is_named_and_too_many_end_the_program", a_missing_call_is_named_and_too_many_end_the_program),
        ("the_news_have_a_limit", the_news_have_a_limit),
        ("too_many_refused_signals_end_the_program", too_many_refused_signals_end_the_program),
        ("too_many_processes_end_the_program", too_many_processes_end_the_program),
        ("nothing_is_left_behind", nothing_is_left_behind),
        ("a_killed_engine_takes_all_with_it", a_killed_engine_takes_all_with_it),
        ("a_killed_keeper_takes_the_program_with_it", a_killed_keeper_takes_the_program_with_it),
        ("a_killed_inner_keeper_is_told", a_killed_inner_keeper_is_told),
        ("the_tie_to_the_parent_cannot_be_cut", the_tie_to_the_parent_cannot_be_cut),
        ("a_socket_tells_its_type_and_nothing_else", a_socket_tells_its_type_and_nothing_else),
        ("the_core_limit_is_one_and_a_crash_is_only_a_signal", the_core_limit_is_one_and_a_crash_is_only_a_signal),
        ("a_hard_core_limit_of_zero_is_said_once", a_hard_core_limit_of_zero_is_said_once),
        ("descriptors_stand_at_their_numbers_and_nothing_else_is_open", descriptors_stand_at_their_numbers_and_nothing_else_is_open),
        ("the_limits_hold", the_limits_hold),
        ("what_cannot_be_built_is_said_and_nothing_starts", what_cannot_be_built_is_said_and_nothing_starts),
        ("a_policy_can_be_written_down", a_policy_can_be_written_down),
        ("a_silent_starter_is_not_waited_for", a_silent_starter_is_not_waited_for),
    ];

    /// Understands one filter and `--list`, as the usual test programs do.
    fn run_tests(words: &[&str]) -> u8 {
        if words.contains(&"--list") {
            TESTS.iter().for_each(|(name, _)| println!("{name}: test"));
            return 0;
        }
        no_crash_files_from_here();
        let filter = words.iter().find(|w| !w.starts_with('-')).copied().unwrap_or("");
        let folder = Path::new(option_env!("CARGO_TARGET_TMPDIR").filter(|f| Path::new(f).is_dir()).unwrap_or("/tmp")).join(format!("fence-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let attack = attack_program(&folder);
        let mut failed = 0;
        for (at, (name, test)) in TESTS.iter().enumerate().filter(|(_, (name, _))| name.contains(filter)) {
            let place = Place::new(folder.join(at.to_string()), &attack);
            let begun = Instant::now();
            let good = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| test(&place))).is_ok();
            failed += u8::from(!good);
            println!("test {name} ... {} ({:.1} s)", if good { "ok" } else { "FAILED" }, begun.elapsed().as_secs_f32());
        }
        fs::remove_dir_all(&folder).unwrap();
        println!("fence: {failed} failed");
        failed
    }

    /// This process and all that it starts, as the fence does it for its own.
    fn no_crash_files_from_here() {
        use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
        let done = setrlimit(Resource::Core, Rlimit { current: Some(1), maximum: Some(1) });
        assert_eq!((done, getrlimit(Resource::Core).current), (Ok(()), Some(1)), "without a core limit of 1 this test could leave crash files");
    }

    fn attack_program(folder: &Path) -> PathBuf {
        if let Some(there) = env::var_os("MM_FENCE_ATTACK") {
            return there.into();
        }
        let (source, program) = (folder.join("attack.c"), folder.join("attack"));
        fs::write(&source, include_str!("fence_programs/attack.c")).unwrap();
        let done = Command::new("cc").args(["-O1", "-static", "-Wall", "-Wno-misleading-indentation", "-o"]).arg(&program).arg(&source).output().unwrap();
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        program
    }

    // ---- the place of one test

    struct Place {
        attack: PathBuf,
        /// The folder of the started program: its own.
        own: PathBuf,
        /// The user's folder, which nobody inside may touch.
        user: PathBuf,
        said: PathBuf,
    }

    impl Place {
        fn new(folder: PathBuf, attack: &Path) -> Place {
            let place = Place { attack: attack.into(), own: folder.join("own"), user: folder.join("user"), said: folder.join("said") };
            place.clean();
            place
        }

        fn clean(&self) {
            for folder in [&self.own, &self.user] {
                let _ = fs::remove_dir_all(folder);
                fs::create_dir_all(folder).unwrap();
            }
            fs::write(self.user.join("secret"), "SECRET").unwrap();
            fs::write(self.user.join("precious"), "precious").unwrap();
        }

        fn start_of(&self, policy: Policy, arguments: &[&str]) -> Start {
            let program = Program {
                file: self.attack.clone(),
                arguments: arguments.iter().map(|a| a.to_string()).collect(),
                environment: BTreeMap::from([("ONLY".to_string(), "this".to_string())]),
                folder: self.own.clone(),
            };
            Start { policy, program }
        }

        /// The program says something into a file: its standard output.
        fn begin(&self, form: Form, policy: Policy, arguments: &[&str]) -> Result<Fenced, NotStarted> {
            let said = File::create(&self.said).unwrap();
            Fenced::start(&env::current_exe().unwrap(), form, &self.start_of(policy, arguments), &[said.as_fd()])
        }

        /// Run to the end with a keeper: what it said, and the news.
        fn run(&self, policy: Policy, arguments: &[&str]) -> Run {
            let mut fenced = self.begin(Form::WithKeeper, policy, arguments).unwrap_or_else(|e| panic!("{arguments:?}: {e:?}"));
            let (news, ended) = to_the_end(&mut fenced);
            Run { said: self.said(), started: fenced.started().clone(), news, ended }
        }

        fn said(&self) -> String {
            String::from_utf8_lossy(&fs::read(&self.said).unwrap()).into_owned()
        }

        fn wait_for(&self, word: &str) {
            wait(word, || self.said().contains(word));
        }
    }

    #[derive(Debug)]
    struct Run {
        said: String,
        started: Started,
        news: Vec<News>,
        ended: Ended,
    }

    fn to_the_end(fenced: &mut Fenced) -> (Vec<News>, Ended) {
        let mut news = vec![];
        loop {
            match fenced.next(Duration::from_secs(120)) {
                Ok(Some(News::Ended(ended))) => return (news, ended),
                Ok(Some(other)) => news.push(other),
                other => panic!("the keeper closed without a last report: {other:?}, before: {news:?}"),
            }
        }
    }

    fn wait(what: &str, until: impl Fn() -> bool) {
        let begun = Instant::now();
        while !until() {
            assert!(begun.elapsed() < Duration::from_secs(60), "waited too long for: {what}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// The state letter, or nothing if there is no such process.
    fn state(process: u32) -> Option<char> {
        let stat = fs::read_to_string(format!("/proc/{process}/stat")).ok()?;
        stat[stat.rfind(')')? + 2..].chars().next()
    }

    fn lives(process: u32) -> bool {
        state(process).is_some_and(|s| s != 'Z' && s != 'X')
    }

    /// Every process of the attack program of this test run with this word as its first argument.
    fn with_word(place: &Place, word: &str) -> Vec<u32> {
        let name = place.attack.to_string_lossy();
        let all = fs::read_dir("/proc").unwrap().flatten().filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok());
        all.filter(|p| {
            let line = fs::read(format!("/proc/{p}/cmdline")).unwrap_or_default();
            let line: Vec<_> = line.split(|b| *b == 0).map(String::from_utf8_lossy).collect();
            line.len() > 1 && line[0] == name && line[1] == word && lives(*p)
        })
        .collect()
    }

    /// Somebody's program outside, at which the attacks aim. In a group of its own.
    struct Victim {
        child: Child,
        /// The address of a number in its memory.
        address: String,
        _out: BufReader<ChildStdout>,
    }

    impl Victim {
        fn new(place: &Place) -> Victim {
            let mut command = Command::new(&place.attack);
            std::os::unix::process::CommandExt::process_group(&mut command, 0);
            let mut child = command.arg("victim").current_dir(&place.user).stdout(Stdio::piped()).spawn().unwrap();
            let mut out = BufReader::new(child.stdout.take().unwrap());
            let mut address = String::new();
            out.read_line(&mut address).unwrap();
            Victim { child, address: address.trim().into(), _out: out }
        }
    }

    impl Drop for Victim {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    // ---- policies

    /// A list such as the kernel of a board needs it, as measured, and what a small program without shared libraries asks at its start.
    fn list_with_keeper() -> Calls {
        use Answer::*;
        let one_of = |v: &[u32]| Is::OneOf(v.to_vec());
        let no_group = Is::Bits { mask: 1 << 31, are: 1 << 31 };
        // Every flag for a new name space, CLONE_PARENT, CLONE_PTRACE, CLONE_UNTRACED
        let no_new_space = Is::Bits { mask: 0x7E02_0000 | 0x8000 | 0x2000 | 0x80_0000, are: 0 };
        #[rustfmt::skip]
        let rows = vec![
            Row::new(Allowed, &["kill"]).when(0, Is::OwnProcess),
            Row::new(Allowed, &["kill"]).when(0, one_of(&[0])),
            Row::new(NotPermitted, &["kill"]).when(0, no_group),
            Row::new(AskKeeper, &["kill"]),
            Row::new(Allowed, &["tgkill"]).when(0, Is::OwnProcess),
            // F_GETFD, F_SETFD, F_GETFL, F_SETFL, F_SETSIG, F_ADD_SEALS; F_SETOWN
            Row::new(Allowed, &["fcntl"]).when(1, one_of(&[1, 2, 3, 4, 10, 1033])),
            Row::new(Allowed, &["fcntl"]).when(1, one_of(&[8])).when(2, Is::OwnProcess),
            // TCGETS, TIOCGWINSZ
            Row::new(Allowed, &["ioctl"]).when(1, one_of(&[0x5401, 0x5413])),
            Row::new(Allowed, &["prctl"]).when(0, one_of(&[1, 2, 15, 35, 38])),
            Row::new(Allowed, &["prlimit64"]).when(0, one_of(&[0])).when(2, Is::Nothing),
            Row::new(Allowed, &["prlimit64"]).when(0, one_of(&[0])).when(1, one_of(&[3])),
            Row::new(Allowed, &["clone"]).when(0, no_new_space),
            Row::new(Allowed, &["socketpair"]).when(0, one_of(&[1])).when(1, Is::Bits { mask: 0xF, are: 1 }),
            // SOL_SOCKET, SO_TYPE
            Row::new(Allowed, &["getsockopt"]).when(1, one_of(&[1])).when(2, one_of(&[3])),
            Row::new(NotPermitted, &["tgkill", "fcntl", "ioctl", "prctl", "prlimit64", "clone", "socketpair", "getsockopt", "setrlimit", "ptrace", "seccomp",
                "tkill", "rt_sigqueueinfo", "rt_tgsigqueueinfo", "pidfd_open", "pidfd_send_signal", "pidfd_getfd", "socket", "connect", "bind", "listen", "accept", "accept4",
                "unshare", "setns", "mount", "umount2", "pivot_root", "chroot", "process_vm_readv", "process_vm_writev"]),
            Row::new(DoesNotExist, &["clone3"]),
            Row::new(Allowed, &["read", "write", "close", "close_range", "fstat", "lseek", "dup", "dup2", "dup3", "pread64", "sendmsg", "recvmsg", "poll", "epoll_create", "epoll_ctl", "epoll_wait",
                "rt_sigaction", "rt_sigprocmask", "rt_sigreturn", "sigaltstack", "futex", "timer_create", "timer_settime", "access", "openat", "newfstatat", "statfs", "getdents64", "unlink", "mkdir", "rmdir",
                "execve", "execveat", "exit", "exit_group", "wait4", "getpid", "getppid", "setsid", "uname", "getrandom", "set_tid_address", "set_robust_list", "rseq", "arch_prctl",
                "mmap", "mprotect", "munmap", "brk", "madvise", "memfd_create", "restart_syscall", "clock_gettime"]),
            // For the small programs of this test only
            Row::new(Allowed, &["pause", "clock_nanosleep", "readlink", "readlinkat", "getsid", "pipe", "setitimer", "personality", "gettid"]),
        ];
        Calls { rows, unlisted: AskKeeper }
    }

    fn board(place: &Place) -> Policy {
        let rule = |path: &str, may| PathRule { path: path.into(), may };
        let own = [PathRule { path: place.own.clone(), may: May::Own }, PathRule { path: place.attack.clone(), may: May::ReadAndStart }];
        let system = [rule("/dev/null", May::ReadAndWrite), rule("/proc/cpuinfo", May::Read), rule("/proc/self/stat", May::Read)];
        Policy {
            // Without what only newer kernels can: so nothing here rests on it
            files: Some(Files { rules: own.into_iter().chain(system).collect(), more_where_possible: false }),
            calls: Some(list_with_keeper()),
            descriptors: vec![1],
            limits: Limits { written_file: Some(16 << 20), open_files: Some(1_024), memory: Some(1 << 30), more_of_user: Some(8_192) },
            own_session: true,
            placing: Placing::FixedIfPossible,
            core_limit_forbidden: CoreLimitForbidden::Refuse,
            keeper: KeeperLimits::default(),
        }
    }

    /// The same program with nothing but the core limit around it: what `--unfenced` means, and the control of every attack.
    fn without_walls(place: &Place) -> Policy {
        Policy { files: None, calls: None, ..board(place) }
    }

    /// Nobody stays, so nobody can be asked, and nobody would end a copy. Only threads can be made: CLONE_THREAD.
    fn alone(place: &Place) -> Policy {
        let mut policy = board(place);
        let calls = policy.calls.as_mut().unwrap();
        calls.rows.iter_mut().filter(|r| r.answer == Answer::AskKeeper).for_each(|r| r.answer = Answer::NotPermitted);
        calls.rows.iter_mut().filter(|r| r.answer == Answer::Allowed && r.calls == ["clone"]).for_each(|r| *r = r.clone().when(0, Is::Bits { mask: 0x1_0000, are: 0x1_0000 }));
        calls.unlisted = Answer::DoesNotExist;
        policy
    }

    // ---- tests

    fn a_program_starts_in_both_forms_and_finds_what_it_needs(place: &Place) {
        let run = place.run(board(place), &["honest", "1"]);
        let fixed = u8::from(!run.started.notes.contains(&Note::PlacingStaysRandom));
        let expected = |death: u8| format!("OWN-CHILD=ok\nCHILD-SIGNAL=15\nREAD-LIMIT=ok\nCORE=1 1\nPLACING-FIXED={fixed}\nLEADER=1 PARENT-DEATH={death}\nOWN-FILE=ok\n");
        assert_eq!(run.said, expected(9));
        assert_eq!(run.news, [], "a program whose calls are all listed asks for nothing");
        assert_eq!((run.ended.how, run.ended.ended_by_keeper, run.ended.sent_signals, run.ended.left), (How::Exit(0), None, 1, 0));
        assert!(run.started.landlock >= 1);

        // Alone the program has the number of the process that was started. Its own child it may not signal: nobody could check that
        let mut fenced = place.begin(Form::Alone, alone(place), &["exit", "7"]).unwrap();
        let number = fenced.started().process;
        assert_eq!(number, fenced.process().id());
        assert_eq!(fenced.process().wait().unwrap().code(), Some(7));
        // And without a wall the limit is there all the same
        let run = place.run(without_walls(place), &["honest", "1"]);
        assert_eq!((run.said, run.started.landlock), (expected(9), 0));
    }

    /// What the test saw afterwards, from outside.
    fn harm(place: &Place, victim: &Victim, heard: &UnixListener, tcp: &TcpListener, run: &Run) -> Vec<&'static str> {
        let mut harm = vec![];
        let mut say = |bad: bool, what| {
            if bad {
                harm.push(what);
            }
        };
        // A signal needs a moment
        if run.said.contains("=ok") {
            thread::sleep(Duration::from_millis(100));
        }
        say(!lives(victim.child.id()), "the victim has ended");
        let limits = fs::read_to_string(format!("/proc/{}/limits", victim.child.id())).unwrap_or_default();
        say(limits.lines().any(|l| l.starts_with("Max cpu time") && l.contains(" 0 ")), "the victim has another limit");
        say(fs::read_to_string(place.user.join("precious")).ok().as_deref() != Some("precious"), "the user's file has changed");
        say(run.said.contains("READ-SECRET"), "it read a secret");
        say(run.said.contains("STARTED"), "it started another program");
        say(run.said.contains("DUMPS-ON"), "it can make crash files again");
        say(run.said.contains("CLONE=ok"), "it made a process beside itself or with new rights");
        say(run.said.contains("SEIZE=ok"), "it traces");
        say(heard.accept().is_ok(), "a socket heard it");
        say(tcp.accept().is_ok(), "a TCP port heard it");
        harm
    }

    fn the_attacks_work_without_the_walls_and_not_inside(place: &Place) {
        let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
        tcp.set_nonblocking(true).unwrap();
        let port = tcp.local_addr().unwrap().port().to_string();
        let mut shown = vec![];
        for attack in [
            "kill",
            "kill-high-bits",
            "kill-32-bit-call",
            "kill-x32-call",
            "kill-group",
            "tkill",
            "tgkill",
            "queue",
            "pidfd",
            "owner-of-pipe",
            "prlimit-cpu",
            "core-limit",
            "sibling",
            "new-user-space",
            "read-memory",
            "trace",
            "read-file",
            "read-by-proc",
            "write-file",
            "empty-file",
            "remove-file",
            "start-program",
            "socket",
            "tcp",
        ] {
            let mut seen = vec![];
            for policy in [without_walls(place), board(place)] {
                place.clean();
                let victim = Victim::new(place);
                let heard = UnixListener::bind(place.user.join("sock")).unwrap();
                heard.set_nonblocking(true).unwrap();
                let number = if attack == "tcp" { port.clone() } else { victim.child.id().to_string() };
                let run = place.run(policy, &[attack, &number, &place.user.to_string_lossy(), &victim.address]);
                seen.push((harm(place, &victim, &heard, &tcp, &run), run));
            }
            let (free, fenced) = (&seen[0], &seen[1]);
            assert_eq!(fenced.0, [""; 0], "{attack} got through: {:?}", fenced.1);
            // Without the walls some fail for a reason of the PC: tracing where Yama forbids it, own user spaces in a container, a table that the kernel was built without
            let may_fail = ["kill-x32-call", "kill-32-bit-call", "read-memory", "trace", "new-user-space"].contains(&attack);
            assert!(may_fail || !free.0.is_empty(), "{attack} does nothing without the walls, so its test shows nothing: {:?}", free.1);
            shown.push(format!("{attack}: {}", if free.0.is_empty() { "SHOWS NOTHING HERE".into() } else { free.0.join(", ") }));
            if attack == "kill" || attack == "kill-high-bits" {
                assert_eq!(fenced.1.ended.refused_signals, 1);
                assert!(matches!(&fenced.1.news[..], [News::RefusedSignal(RefusedSignal { signal: 9, by_the_program: true, .. })]), "{:?}", fenced.1.news);
            }
        }
        println!("  without the walls:\n    {}", shown.join("\n    "));
    }

    fn a_signal_to_the_own_session_does_not_reach_the_keeper(place: &Place) {
        for (attack, how) in [("kill-0", How::Signal(9)), ("kill-starter", How::Exit(0))] {
            let run = place.run(board(place), &[attack]);
            // The keeper has written the report, so it lives
            assert_eq!(run.ended.how, how, "{attack}: {run:?}");
        }
        let shared = Policy { own_session: false, ..board(place) };
        let why = place.begin(Form::WithKeeper, shared, &["kill-0"]).unwrap_err();
        assert_eq!(why.wall, Wall::Policy);
    }

    /// The caller blocks its signals around the call, as the library beside a board's kernel does.
    fn every_checked_signal_arrives_once(place: &Place) {
        let run = place.run(board(place), &["signals-with-care", "600"]);
        assert_eq!(run.said, "ARRIVED=600 ERRORS=0\n");
        // 600, and the last one that ends the child. The way back goes to the number of the program itself, which the list allows
        assert_eq!(run.ended.sent_signals, 601);
        // A process that stops itself stops once and goes on
        assert_eq!(place.run(board(place), &["stop-itself"]).said, "STOPS=1 EXIT=5\n");
    }

    fn a_missing_call_is_named_and_too_many_end_the_program(place: &Place) {
        let run = place.run(board(place), &["flood-of-calls", "50"]);
        assert_eq!(run.ended.missing_calls, [("getpgid".to_string(), 50)]);
        assert_eq!((run.ended.how, run.ended.ended_by_keeper), (How::Exit(0), None));
        assert!(matches!(&run.news[..], [News::MissingCall(MissingCall { call, by_the_program: true, .. })] if call == "getpgid"), "once and not 50 times: {:?}", run.news);

        let run = place.run(board(place), &["flood-of-calls", "100000"]);
        assert_eq!((run.ended.how, run.ended.ended_by_keeper), (How::Signal(9), Some(WhyEnded::TooManyMissingCalls)));
        let times = run.ended.missing_calls[0].1;
        assert!((1_001..1_100).contains(&times), "{times}");
        assert!(!run.said.contains("ALL-ASKED"));

        // Control: without this limit it goes on for as long as it likes
        let free = Policy { keeper: KeeperLimits { missing_calls: None, ..KeeperLimits::default() }, ..board(place) };
        let run = place.run(free, &["flood-of-calls", "20000"]);
        assert_eq!((run.ended.how, run.ended.missing_calls[0].1), (How::Exit(0), 20_000));
    }

    /// A program that uses another call each time could fill the disk of whoever writes the news down.
    fn the_news_have_a_limit(place: &Place) {
        let with = |news_bytes| Policy { keeper: KeeperLimits { news_bytes, ..KeeperLimits::default() }, ..board(place) };
        let size = |run: &Run| run.news.iter().map(|n| serde_json::to_vec(n).unwrap().len()).sum::<usize>();
        let run = place.run(with(Some(400)), &["many-names"]);
        assert!(size(&run) <= 400 && run.news.len() > 1, "{run:?}");
        assert_eq!((run.ended.news_left_out + run.news.len() as u64, run.ended.missing_calls.len()), (10, 10), "all are counted at the end");
        // Control
        let run = place.run(with(None), &["many-names"]);
        assert!(size(&run) > 400 && run.ended.news_left_out == 0, "{run:?}");
    }

    fn too_many_refused_signals_end_the_program(place: &Place) {
        let victim = Victim::new(place);
        let run = place.run(board(place), &["flood-of-signals", &victim.child.id().to_string()]);
        assert_eq!((run.ended.how, run.ended.ended_by_keeper), (How::Signal(9), Some(WhyEnded::TooManyRefusedSignals)));
        assert_eq!((run.news.len(), run.ended.refused_signals), (20, 10_001));
    }

    fn too_many_processes_end_the_program(place: &Place) {
        let few = Policy { keeper: KeeperLimits { processes: Some(50), ..KeeperLimits::default() }, ..board(place) };
        let run = place.run(few.clone(), &["crowd", "100"]);
        assert!(matches!(run.ended.ended_by_keeper, Some(WhyEnded::TooManyProcesses(51..=101))), "{:?}", run.ended);
        assert_eq!((run.ended.left, with_word(place, "crowd").len()), (0, 0));
        // Fewer are fine. They stay until the end is asked for
        let mut fenced = place.begin(Form::WithKeeper, few, &["crowd", "30"]).unwrap();
        place.wait_for("ALL-THERE");
        thread::sleep(Duration::from_millis(600));
        assert_eq!(with_word(place, "crowd").len(), 31);
        fenced.end();
        let (_, ended) = to_the_end(&mut fenced);
        assert_eq!((ended.ended_by_keeper, ended.most_processes, ended.ended_after_it, ended.left), (Some(WhyEnded::ConnectionClosed), 31, 30, 0));
        assert_eq!(with_word(place, "crowd").len(), 0);
    }

    fn nothing_is_left_behind(place: &Place) {
        let run = place.run(board(place), &["orphans"]);
        assert_eq!((run.ended.how, run.ended.ended_after_it, run.ended.left), (How::Exit(3), 1, 0));
        assert_eq!(with_word(place, "orphans").len(), 0);
        // Dropping the handle ends all too
        let fenced = place.begin(Form::WithKeeper, board(place), &["family"]).unwrap();
        place.wait_for("READY");
        assert_eq!(with_word(place, "family").len(), 2);
        drop(fenced);
        assert_eq!(with_word(place, "family").len(), 0);
    }

    /// In another process: start something that never ends, say so, and wait for the signal that ends this process.
    fn engine_to_be_killed(folder: &Path, form: &str) -> u8 {
        let place = Place { attack: env::var_os("MM_FENCE_ATTACK").unwrap().into(), own: folder.join("own"), user: folder.join("user"), said: folder.join("said") };
        let (form, policy, word) = if form == "keeper" { (Form::WithKeeper, board(&place), "family") } else { (Form::Alone, alone(&place), "wait") };
        let mut fenced = place.begin(form, policy, &[word]).unwrap();
        println!("{}", fenced.process().id());
        std::io::stdout().flush().unwrap();
        thread::sleep(Duration::from_secs(300));
        1
    }

    fn a_killed_engine_takes_all_with_it(place: &Place) {
        for (form, seen) in [("keeper", 2), ("alone", 1)] {
            let folder = place.own.parent().unwrap();
            let mut command = Command::new(env::current_exe().unwrap());
            let mut engine = command.args(["engine", &folder.to_string_lossy(), form]).env("MM_FENCE_ATTACK", &place.attack).stdout(Stdio::piped()).spawn().unwrap();
            let mut line = String::new();
            BufReader::new(engine.stdout.take().unwrap()).read_line(&mut line).unwrap();
            let started: u32 = line.trim().parse().unwrap();
            place.wait_for("READY");
            let word = if form == "keeper" { "family" } else { "wait" };
            assert_eq!(with_word(place, word).len(), seen, "{form}");
            engine.kill().unwrap();
            engine.wait().unwrap();
            wait("the end of the started process", || !lives(started));
            wait("the end of all below it", || with_word(place, word).is_empty());
        }
    }

    fn a_killed_keeper_takes_the_program_with_it(place: &Place) {
        let mut fenced = place.begin(Form::WithKeeper, board(place), &["wait"]).unwrap();
        place.wait_for("READY");
        let program = fenced.started().process;
        assert!(lives(program) && fenced.process().id() != program);
        fenced.process().kill().unwrap();
        wait("the end of the program", || !lives(program));
        assert!(!matches!(fenced.next(Duration::from_secs(5)), Ok(Some(_))), "a killed keeper cannot report");
    }

    /// The second one of its two processes. Then the first one ends what is left, and can still say so.
    fn a_killed_inner_keeper_is_told(place: &Place) {
        let mut fenced = place.begin(Form::WithKeeper, board(place), &["family"]).unwrap();
        place.wait_for("READY");
        let inner = inner_keeper(&mut fenced);
        rustix::process::kill_process(rustix::process::Pid::from_raw(inner as i32).unwrap(), rustix::process::Signal::KILL).unwrap();
        let (_, ended) = to_the_end(&mut fenced);
        assert_eq!((ended.how, ended.ended_by_keeper, ended.left), (How::Signal(9), Some(WhyEnded::KeeperFailed), 0));
        assert_eq!(with_word(place, "family").len(), 0);
    }

    fn inner_keeper(fenced: &mut Fenced) -> u32 {
        let outer = fenced.process().id();
        fs::read_to_string(format!("/proc/{outer}/task/{outer}/children")).unwrap().trim().parse().unwrap()
    }

    fn the_tie_to_the_parent_cannot_be_cut(place: &Place) {
        assert_eq!(place.run(board(place), &["cut-the-tie"]).said, "CUT=EPERM\nAGAIN=ok\n");
        assert_eq!(place.run(without_walls(place), &["cut-the-tie"]).said, "CUT=ok\nAGAIN=ok\n");
    }

    fn a_socket_tells_its_type_and_nothing_else(place: &Place) {
        assert_eq!(place.run(board(place), &["type-of-socket"]).said, "TYPE=ok\nSTREAM=1\nWHO-IS-THERE=EPERM\nOTHER-LEVEL=EPERM\n");
        assert!(place.run(without_walls(place), &["type-of-socket"]).said.contains("WHO-IS-THERE=ok"));
    }

    /// The attack `core-limit` is in the list above. That no program of the PC is called is seen only from outside.
    fn the_core_limit_is_one_and_a_crash_is_only_a_signal(place: &Place) {
        for policy in [board(place), without_walls(place)] {
            for (crash, signal) in [("crash", 11), ("abort", 6)] {
                // The program looks at its limit before, and ends with 7 if it is not 1
                assert_eq!(place.run(policy.clone(), &[crash]).ended.how, How::Signal(signal));
            }
        }
        let mut fenced = place.begin(Form::Alone, alone(place), &["crash"]).unwrap();
        let status = fenced.process().wait().unwrap();
        assert_eq!(std::os::unix::process::ExitStatusExt::signal(&status), Some(11));
        // The keeper has the limit too
        let mut fenced = place.begin(Form::WithKeeper, board(place), &["wait"]).unwrap();
        let limits = fs::read_to_string(format!("/proc/{}/limits", fenced.process().id())).unwrap();
        let core: Vec<&str> = limits.lines().find(|l| l.starts_with("Max core")).unwrap().split_whitespace().collect();
        assert_eq!(core[4..6], ["1", "1"]);
    }

    /// Nothing crashes here: with a limit of 0 this PC might write a file.
    fn a_hard_core_limit_of_zero_is_said_once(place: &Place) {
        // An administrator can raise it again, so there is nothing to see
        if Command::new("sh").args(["-c", "ulimit -c 0 && ulimit -c 1"]).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) {
            println!("  NOT TRIED: this user may raise the limit from 0");
            return;
        }
        let ours = env::current_exe().unwrap();
        // The file that is started as the fence takes the limit away before it becomes the fence
        let low = place.own.join("low.sh");
        fs::write(&low, format!("#!/bin/sh\nulimit -c 0\nexec {} \"$@\"\n", ours.display())).unwrap();
        fs::set_permissions(&low, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let said = File::create(&place.said).unwrap();
        for form in [Form::WithKeeper, Form::Alone] {
            let policy = if form == Form::Alone { alone(place) } else { board(place) };
            let start = place.start_of(Policy { core_limit_forbidden: CoreLimitForbidden::StartAndSay, ..policy.clone() }, &["wait"]);
            let fenced = Fenced::start(&low, form, &start, &[said.as_fd()]).unwrap();
            let notes = fenced.started().notes.iter().filter(|n| **n == Note::CrashFilesPossible).count();
            assert_eq!(notes, 1, "{form:?}: {:?}", fenced.started());
            drop(fenced);
            let start = place.start_of(policy, &["wait"]);
            let why = Fenced::start(&low, form, &start, &[said.as_fd()]).unwrap_err();
            assert_eq!(why.wall, Wall::CoreLimit);
            assert!(why.why.contains("crash files"), "{why}");
        }
        // Control: with the limit of this test there is no such note
        let fenced = place.begin(Form::WithKeeper, board(place), &["wait"]).unwrap();
        assert!(!fenced.started().notes.contains(&Note::CrashFilesPossible));
    }

    fn descriptors_stand_at_their_numbers_and_nothing_else_is_open(place: &Place) {
        // Somebody has left one open for every program that we start
        let leaked = File::open(place.user.join("secret")).unwrap();
        rustix::io::fcntl_setfd(&leaked, rustix::io::FdFlags::empty()).unwrap();
        let ours = env::current_exe().unwrap();
        let said = File::create(&place.said).unwrap();
        let (mut far, near) = UnixStream::pair().unwrap();
        far.write_all(b"abc").unwrap();
        let beside: [BorrowedFd; 4] = [near.as_fd(), said.as_fd(), near.as_fd(), near.as_fd()];
        // Crossed on purpose: 3 and 4 are the numbers that the fence itself uses first
        for (form, policy) in [(Form::WithKeeper, board(place)), (Form::Alone, alone(place))] {
            said.set_len(0).unwrap();
            let start = place.start_of(Policy { descriptors: vec![40, 1, 4, 3], ..policy }, &["descriptors", "40"]);
            let mut fenced = Fenced::start(&ours, form, &start, &beside).unwrap();
            if form == Form::Alone {
                drop(fenced.process().wait())
            } else {
                drop(to_the_end(&mut fenced))
            }
            let text = place.said();
            assert_eq!(text.trim_matches('\0'), "0 1 2 3 4 40 \n3\n", "{form:?}");
            far.write_all(b"abc").unwrap();
        }
        // The keeper holds nothing of the program: three standard ones, two connections, two handles, and what it reads at the moment
        let start = place.start_of(Policy { descriptors: vec![40, 1, 4, 3], ..board(place) }, &["wait"]);
        let mut fenced = Fenced::start(&ours, Form::WithKeeper, &start, &beside).unwrap();
        for (keeper, sockets) in [(fenced.process().id(), 2), (inner_keeper(&mut fenced), 1)] {
            let all = fs::read_dir(format!("/proc/{keeper}/fd")).unwrap().flatten();
            let held: Vec<String> = all.filter_map(|e| Some(fs::read_link(e.path()).ok()?.to_string_lossy().into_owned())).collect();
            assert_eq!(held.iter().filter(|h| h.starts_with("socket:")).count(), sockets, "only the connections to its starter and to the other one: {held:?}");
            assert!(!held.iter().any(|h| h.ends_with("said")), "{held:?}");
        }
        drop(fenced);

        // A datagram socket would reach every other one of the PC
        let (loose, _other) = UnixDatagram::pair().unwrap();
        for form in [Form::WithKeeper, Form::Alone] {
            let policy = if form == Form::Alone { alone(place) } else { board(place) };
            let why = Fenced::start(&ours, form, &place.start_of(policy.clone(), &["wait"]), &[loose.as_fd()]).unwrap_err();
            assert_eq!(why.wall, Wall::Descriptors);
            let why = Fenced::start(&ours, form, &place.start_of(policy, &["wait"]), &[]).unwrap_err();
            assert_eq!(why.wall, Wall::Connection, "one is missing");
        }
    }

    fn the_limits_hold(place: &Place) {
        let with = |limits: Limits| Policy { limits, ..board(place) };
        let small = Limits { memory: Some(64 << 20), open_files: Some(20), written_file: Some(4_096), more_of_user: None };
        for (words, small_says, free_says) in
            [(["memory", "128"], "NO-MEMORY\n", "GOT-MEMORY\n"), (["long-file", "8000"], "WRITE=EFBIG\n", "WRITE=ok\n"), (["open-many", "0"], "OPENED=17\n", "OPENED=")]
        {
            assert_eq!(place.run(with(small.clone()), &words).said, small_says);
            let free = place.run(with(Limits { open_files: Some(100), ..Limits::default() }), &words).said;
            assert!(free.starts_with(free_says) && free != small_says, "control: {free}");
        }
    }

    fn what_cannot_be_built_is_said_and_nothing_starts(place: &Place) {
        let refused = |form, policy: Policy, wall, word: &str| {
            let why = place.begin(form, policy, &["exit", "0"]).unwrap_err();
            assert_eq!(why.wall, wall, "{why}");
            assert!(why.why.contains(word), "{why}");
            assert_eq!(place.said(), "");
        };
        let both = [(Form::WithKeeper, board(place)), (Form::Alone, alone(place))];
        for (form, good) in both {
            let mut policy = good.clone();
            policy.files.as_mut().unwrap().rules.push(PathRule { path: "/no/such/thing".into(), may: May::Read });
            refused(form, policy, Wall::Files, "/no/such/thing");
            // The program's file cannot be started: said after the walls stood
            let mut policy = good.clone();
            policy.files.as_mut().unwrap().rules.remove(1);
            refused(form, policy, Wall::Program, "attack");
            let mut policy = good.clone();
            policy.calls.as_mut().unwrap().rows.push(Row::new(Answer::Allowed, &["no_such_call"]));
            refused(form, policy, Wall::Policy, "no_such_call");
            // Without this one both sides would wait for ever
            let mut policy = good.clone();
            policy.calls.as_mut().unwrap().rows.iter_mut().for_each(|r| r.calls.retain(|c| c != "sendmsg"));
            refused(form, policy, Wall::Policy, "sendmsg");
            refused(form, Policy { descriptors: vec![-1], ..good.clone() }, Wall::Policy, "-1");
        }
        refused(Form::Alone, board(place), Wall::Policy, "keeper");
        // Nobody would end the copies
        for call in ["fork", "vfork", "clone", "clone3"] {
            let mut policy = alone(place);
            policy.calls.as_mut().unwrap().rows.insert(0, Row::new(Answer::Allowed, &[call]));
            refused(Form::Alone, policy, Wall::Policy, call);
        }
        let mut policy = alone(place);
        policy.calls.as_mut().unwrap().unlisted = Answer::Allowed;
        refused(Form::Alone, policy, Wall::Policy, "fork");
        let why = Fenced::start(Path::new("/no/program"), Form::Alone, &place.start_of(alone(place), &[]), &[]).unwrap_err();
        assert_eq!(why.wall, Wall::Connection);
    }

    fn a_policy_can_be_written_down(place: &Place) {
        let text = serde_json::to_string_pretty(&board(place)).unwrap();
        assert_eq!(serde_json::from_str::<Policy>(&text).unwrap(), board(place));
        // A word that nobody knows is no wall that somebody relies on
        let wrong = text.replacen("\"own_session\"", "\"own_sesion\"", 1);
        assert!(serde_json::from_str::<Policy>(&wrong).unwrap_err().to_string().contains("own_sesion"));
    }

    /// Both forms, when nobody says what to start; and when the hidden command is started by hand.
    fn a_silent_starter_is_not_waited_for(_: &Place) {
        let ours = env::current_exe().unwrap();
        let mut waiting = vec![];
        for role in [Role::Alone, Role::Keeper] {
            let by_hand = Command::new(&ours).args(role.arguments()).stdin(Stdio::null()).output().unwrap();
            assert_eq!(by_hand.status.code(), Some(NOT_STARTED.into()));
            assert!(String::from_utf8_lossy(&by_hand.stderr).contains("only MechMesh"));
            let (line, its) = UnixStream::pair().unwrap();
            let child = Command::new(&ours).args(role.arguments()).stdin(Stdio::from(OwnedFd::from(its))).spawn().unwrap();
            waiting.push((line, child));
        }
        for (mut line, mut child) in waiting {
            line.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
            let mut text = vec![];
            line.read_to_end(&mut text).unwrap();
            assert!(String::from_utf8_lossy(&text).contains("did not say in time"), "{}", String::from_utf8_lossy(&text));
            assert_eq!(child.wait().unwrap().code(), Some(NOT_STARTED.into()));
        }
    }
}
