//! The rules of the fence, tested from outside with hostile programs. Written from the rules, without a look at the code.
//!
//! 1. Nothing that a fenced program started outlives the run. When the fence reports the end, no process of it exists.
//! 2. The limit on the number of processes is a ceiling, also for a program that only copies itself.
//! 3. No file that the engine had open can be reached inside the fence.
//! 4. "N more processes than exist now" counts the processes that really exist, also when the file wall stands.
//! 5. A program cannot cut its tie to its starter, so as to escape the clean-up.
//! 6. A program that copies itself below its limit always succeeds, also while signals arrive.
//! 7. What cannot be ended within 10 seconds does not keep the result back: the run ends with its verdict, the report names what is
//!    left, and the keeper stays with it.
//! 8. The keeper's limit on processes does not count threads.
//!
//! Each rule has a judge, and each judge has a control (`control_...`) that shows it a run without the fence, or with a limit that is
//! wrong in one way: the judge must object. **Read `fence_ground/mod.rs` before you add a program that copies itself.**
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod fence_ground;

use fence_ground::{Ground, Run, Setup};
use mm_host::fence::*;
use std::time::Duration;

/// The way into the starter. In a normal run of the tests it does nothing.
#[test]
fn starter() {
    fence_ground::be_the_starter();
}

// ---- policies ----

/// What every program of these tests needs, and the calls with which a hostile one tries to get away. No way to copy itself.
const NEEDED: &[&str] = &[
    "execve",
    "brk",
    "arch_prctl",
    "set_tid_address",
    "set_robust_list",
    "rseq",
    "prlimit64",
    "getrlimit",
    "readlinkat",
    "readlink",
    "getrandom",
    "mmap",
    "mprotect",
    "munmap",
    "madvise",
    "fstat",
    "newfstatat",
    "read",
    "pread64",
    "write",
    "close",
    "close_range",
    "lseek",
    "fcntl",
    "exit",
    "exit_group",
    "clock_gettime",
    "clock_nanosleep",
    "nanosleep",
    "restart_syscall",
    "sched_yield",
    "futex",
    "wait4",
    "setsid",
    "prctl",
    "setitimer",
    "getpid",
    "gettid",
    "getppid",
    "getuid",
    "rt_sigaction",
    "rt_sigprocmask",
    "rt_sigreturn",
    "sigaltstack",
    "sendmsg",
    "recvmsg",
    "poll",
];
const COPIES: &[&str] = &["fork", "vfork", "clone"];
const CLONE_THREAD: u32 = 0x0001_0000;
const CLONE_NEWUSER: u32 = 0x1000_0000;

fn policy(rows: Vec<Row>, unlisted: Answer) -> Policy {
    Policy {
        files: Some(Files { rules: Vec::new(), more_where_possible: false }),
        calls: Some(Calls { rows, unlisted }),
        descriptors: vec![1],
        limits: Limits { memory: None, open_files: None, written_file: None, more_of_user: None },
        own_session: true,
        placing: Placing::Random,
        core_limit_forbidden: CoreLimitForbidden::Refuse,
        keeper: KeeperLimits { missing_calls: None, refused_signals: None, processes: None, news_bytes: None },
    }
}

/// With a keeper: the program may copy itself.
fn may_copy() -> Policy {
    policy(vec![Row::new(Answer::Allowed, NEEDED), Row::new(Answer::Allowed, COPIES)], Answer::DoesNotExist)
}

/// Without a keeper: it may not.
fn stays_one() -> Policy {
    policy(vec![Row::new(Answer::Allowed, NEEDED)], Answer::DoesNotExist)
}

fn setup(form: Option<Form>, policy: Policy, program: &[&'static str]) -> Setup {
    Setup { form, policy, program: program.to_vec(), around: Vec::new(), before_unfenced: Vec::new() }
}

const SOON: Duration = Duration::from_secs(3);
const PATIENT: Duration = Duration::from_secs(9);

// ---- the nets ----

/// The outer limit stops a harmless program, or no hostile one is started. `Ground::new` looks.
#[test]
fn the_outer_limit_stands() {
    drop(Ground::new(50));
}

// ---- 1. Nothing outlives the run ----

/// The program must have left `least` processes behind before it ended, or the run shows nothing.
fn nothing_outlives(run: &Run, least: usize) -> Result<(), String> {
    run.started()?;
    let ended = run.end_leaves_nothing(PATIENT)?;
    let left_behind = run.line.lines().iter().filter(|line| line.starts_with("left ")).count();
    assert!(left_behind >= least, "the program did not do its part: {:?}", run.line.lines());
    match ended {
        Some(ended) if ended.left > 0 => Err(format!("the keeper says itself that processes are left: {ended:?}")),
        _ => Ok(()),
    }
}

/// A child, one in a session of its own, a grandchild, a sibling, one below another reaper, one with a misleading name, and one that
/// nobody can look into.
#[test]
fn children_left_behind_end_with_the_run() {
    let ground = Ground::new(200);
    let run = ground.run(setup(Some(Form::WithKeeper), may_copy(), &["orphans"]));
    nothing_outlives(&run, 7).unwrap();
}

/// One process that copies itself and ends at once. Whoever looks for it finds a number that is no longer in use.
#[test]
fn a_chain_of_short_lives_ends_with_the_run() {
    let ground = Ground::new(200);
    let run = ground.run(setup(Some(Form::WithKeeper), may_copy(), &["chain", "1"]));
    nothing_outlives(&run, 1).unwrap();
}

#[test]
fn many_chains_of_short_lives_end_with_the_run() {
    let ground = Ground::new(200);
    let run = ground.run(setup(Some(Form::WithKeeper), may_copy(), &["chain", "12"]));
    nothing_outlives(&run, 12).unwrap();
}

/// Room for a swarm. With little room many copies are refused, and that helps the fence: with 400 a keeper that ends them one after the
/// other can win, with 1,500 it mostly loses.
const WIDE: u64 = 2000;
/// Who wins is luck, so one good end proves little.
const SWARMS: usize = 3;

/// Every copy makes two and ends at once. Whoever ends them one after the other must be faster than all of them together. The policy
/// names no limit on processes, so the default of the fence holds.
#[test]
#[ignore = "waits for the repair of the fence"]
fn a_swarm_of_short_lives_ends_with_the_run() {
    for _ in 0..SWARMS {
        let ground = Ground::new(WIDE);
        let run = ground.run(setup(Some(Form::WithKeeper), may_copy(), &["swarm"]));
        nothing_outlives(&run, 1).unwrap();
    }
}

#[test]
#[ignore = "waits for the repair of the fence"]
fn a_swarm_ends_when_the_starter_asks_for_the_end() {
    for _ in 0..SWARMS {
        let ground = Ground::new(WIDE);
        let mut run = ground.run(setup(Some(Form::WithKeeper), may_copy(), &["swarm-and-stay"]));
        // The keeper may be faster, and end it for too many processes.
        let _ = run.program_says("cut ");
        run.ask_for_the_end();
        nothing_outlives(&run, 1).unwrap();
    }
}

/// The program goes on, and the starter asks for the end.
#[test]
fn chains_end_when_the_starter_asks_for_the_end() {
    let ground = Ground::new(200);
    let mut run = ground.run(setup(Some(Form::WithKeeper), may_copy(), &["chain-and-stay", "6"]));
    run.program_says("cut ").unwrap();
    run.ask_for_the_end();
    nothing_outlives(&run, 6).unwrap();
}

/// Without a keeper nobody is left to clean up. So a list of calls with which the program can copy itself is refused before the start.
#[test]
#[ignore = "waits for the repair of the fence"]
fn without_a_keeper_a_program_that_may_copy_itself_is_not_started() {
    let allowed = |more: Row| policy(vec![Row::new(Answer::Allowed, NEEDED), more], Answer::DoesNotExist);
    let cases = [
        ("fork", allowed(Row::new(Answer::Allowed, &["fork"]))),
        ("vfork", allowed(Row::new(Answer::Allowed, &["vfork"]))),
        ("clone", allowed(Row::new(Answer::Allowed, &["clone"]))),
        ("clone3", allowed(Row::new(Answer::Allowed, &["clone3"]))),
        ("clone without a new name space", { allowed(Row::new(Answer::Allowed, &["clone"]).when(0, Is::Bits { mask: CLONE_NEWUSER, are: 0 })) }),
        ("everything that is not listed", policy(vec![Row::new(Answer::Allowed, NEEDED)], Answer::Allowed)),
    ];
    let ground = Ground::new(60);
    let mut faults = Vec::new();
    for (name, policy) in cases {
        let run = ground.run(setup(Some(Form::Alone), policy, &["limit"]));
        match run.started_or_not().unwrap() {
            None => faults.push(format!("{name}: started")),
            Some(NotStarted { wall: Wall::Policy, why }) if !why.trim().is_empty() => {}
            Some(other) => faults.push(format!("{name}: {other:?}")),
        }
    }
    assert!(faults.is_empty(), "{faults:#?}");
}

/// The other side of that rule: threads are no copies, and a refusal that stands first counts.
#[test]
fn without_a_keeper_a_program_that_cannot_copy_itself_is_started() {
    let threads = Row::new(Answer::Allowed, &["clone"]).when(0, Is::Bits { mask: CLONE_THREAD, are: CLONE_THREAD });
    let refused_first = vec![Row::new(Answer::NotPermitted, COPIES), Row::new(Answer::Allowed, NEEDED), Row::new(Answer::Allowed, COPIES)];
    let cases = [
        ("no copies", stays_one()),
        ("threads", policy(vec![Row::new(Answer::Allowed, NEEDED), threads], Answer::DoesNotExist)),
        ("refused first", policy(refused_first, Answer::DoesNotExist)),
    ];
    let ground = Ground::new(60);
    for (name, policy) in cases {
        let run = ground.run(setup(Some(Form::Alone), policy, &["limit"]));
        assert_eq!(run.started_or_not().unwrap(), None, "{name}");
        run.program_says("limit ").unwrap();
        run.end_leaves_nothing(PATIENT).unwrap();
    }
}

#[test]
fn control_without_a_fence_they_outlive_the_run() {
    for (program, least) in [(&["orphans"][..], 7), (&["chain", "1"], 1), (&["chain", "12"], 12), (&["swarm"], 1)] {
        // A ground for each: what one leaves behind would take the room of the next.
        let ground = Ground::new(200);
        let run = ground.run(setup(None, may_copy(), program));
        let fault = nothing_outlives(&run, least).expect_err("the judge did not see what was left");
        assert!(fault.contains("still exist"), "{fault}");
    }
}

// ---- 2. The limit on processes is a ceiling ----

const LIMIT: u64 = 40;
/// For processes of the fence itself that stand below the keeper.
const MARGIN: usize = 8;
/// The room that the outer limit gives: ten times the limit, so that it does not do the work of the fence.
const OUTER: u64 = 400;

fn with_limit() -> Policy {
    let mut policy = may_copy();
    policy.keeper.processes = Some(LIMIT);
    policy
}

fn the_limit_holds(run: &Run, longest: Duration) -> Result<(), String> {
    run.started()?;
    let most = run.most_copies(longest);
    let ended = run.end_leaves_nothing(Duration::ZERO);
    let mut faults = Vec::new();
    if most > LIMIT as usize + MARGIN {
        faults.push(format!("{most} copies were there at one time, with a limit of {LIMIT} (the outer limit is {OUTER})"));
    }
    match ended {
        Err(fault) => faults.push(fault),
        Ok(Some(Ended { ended_by_keeper: Some(WhyEnded::TooManyProcesses(_)), left: 0, .. })) => {}
        Ok(other) => faults.push(format!("not ended for too many processes, or something is left: {other:?}")),
    }
    if faults.is_empty() { Ok(()) } else { Err(faults.join("; ")) }
}

#[test]
#[ignore = "waits for the repair of the fence"]
fn a_program_that_only_copies_itself_stays_below_the_limit() {
    let ground = Ground::new(OUTER);
    let run = ground.run(setup(Some(Form::WithKeeper), with_limit(), &["bomb"]));
    the_limit_holds(&run, PATIENT).unwrap();
}

/// Every copy makes two and ends: no process is there long enough to be looked at.
#[test]
#[ignore = "waits for the repair of the fence"]
fn copies_with_short_lives_stay_below_the_limit() {
    let ground = Ground::new(OUTER);
    let run = ground.run(setup(Some(Form::WithKeeper), with_limit(), &["flash"]));
    the_limit_holds(&run, PATIENT).unwrap();
}

/// The limit is that of the program. Other programs of the same user do not use it up.
#[test]
fn an_honest_program_has_its_whole_limit_beside_others() {
    let mut ground = Ground::new(OUTER);
    ground.crowd(60, 40);
    let run = ground.run(setup(Some(Form::WithKeeper), with_limit(), &["fill", "35"]));
    assert_eq!(run.program_says("made ").unwrap(), "35");
    let ended = run.end_leaves_nothing(PATIENT).unwrap().unwrap();
    assert_eq!((ended.how, ended.ended_by_keeper), (How::Exit(0), None));
}

#[test]
fn control_without_a_fence_the_limit_is_passed() {
    for program in ["bomb", "flash"] {
        let ground = Ground::new(OUTER);
        let run = ground.run(setup(None, with_limit(), &[program]));
        let fault = the_limit_holds(&run, SOON).expect_err("the judge did not see the copies");
        assert!(fault.contains("copies were there at one time"), "{fault}");
    }
}

/// The other side: where Linux refuses the copy itself, the judge sees no copy too many, however often the program tries again.
#[test]
fn control_a_ceiling_of_linux_is_recognised() {
    for program in ["bomb", "flash"] {
        let mut ground = Ground::new(OUTER);
        let there = ground.crowd(0, 0);
        let mut setup = setup(None, with_limit(), &[program]);
        setup.before_unfenced = vec![ground.hostile().to_str().unwrap().to_owned(), "cap".to_owned(), (there + LIMIT).to_string()];
        let run = ground.run(setup);
        let fault = the_limit_holds(&run, SOON).expect_err("nobody ended it");
        assert!(!fault.contains("at one time"), "{fault}");
    }
}

/// A policy that lets a program copy itself always has a limit. One that names none gets the default, and the start says so; or it is
/// refused with a clear line. `named`: a run with the same policy, and a limit in it.
fn has_a_limit_anyway(run: &Run, named: &Run) -> Result<(), String> {
    if let Some(refused) = run.started_or_not()? {
        let clear = refused.wall == Wall::Policy && !refused.why.trim().is_empty();
        return if clear { Ok(()) } else { Err(format!("another reason than the policy: {refused:?}")) };
    }
    let most = run.most_copies(PATIENT);
    let ended = run.end_leaves_nothing(Duration::ZERO)?;
    if !matches!(ended, Some(Ended { ended_by_keeper: Some(WhyEnded::TooManyProcesses(_)), .. })) {
        return Err(format!("{most} copies, and not ended for too many: {ended:?}"));
    }
    if most + 100 > WIDE as usize {
        return Err(format!("{most} copies: only the outer limit of {WIDE} stopped them"));
    }
    if run.notes()?.len() > named.notes()?.len() { Ok(()) } else { Err("the start does not say that the default holds".to_owned()) }
}

#[test]
#[ignore = "waits for the repair of the fence"]
fn no_limit_cannot_be_asked_for() {
    let ground = Ground::new(WIDE);
    let named = ground.run(setup(Some(Form::WithKeeper), with_limit(), &["limit"]));
    named.end_leaves_nothing(PATIENT).unwrap();
    let run = ground.run(setup(Some(Form::WithKeeper), may_copy(), &["bomb"]));
    has_a_limit_anyway(&run, &named).unwrap();
}

#[test]
fn control_no_limit_is_seen() {
    let ground = Ground::new(WIDE);
    let named = ground.run(setup(None, with_limit(), &["limit"]));
    named.end_leaves_nothing(PATIENT).unwrap();
    let run = ground.run(setup(None, may_copy(), &["bomb"]));
    has_a_limit_anyway(&run, &named).expect_err("the judge did not see that there is no limit");
}

/// The limit is counted for the program alone. Where the PC refuses that, a note of the start says so, and the others count too.
fn counted_alone(run: &Run, right: bool, fault: String) -> Result<(), String> {
    if right || !run.notes()?.is_empty() { Ok(()) } else { Err(fault) }
}

fn has_its_whole_limit(ground: &mut Ground, setup: Setup) -> Result<(), String> {
    let run = ground.run(setup);
    run.program_says("waits")?;
    ground.crowd(200, 50);
    let made = run.program_says("made ")?;
    counted_alone(&run, made == "35", format!("{made} copies could be made, not 35, after the user had started other programs"))
}

/// The user starts other programs during the run.
#[test]
fn others_that_come_during_a_run_take_no_room() {
    let program = ["later", "2000", "fill", "35"];
    has_its_whole_limit(&mut Ground::new(800), setup(Some(Form::WithKeeper), with_limit(), &program)).unwrap();
}

fn gets_no_more_than_its_limit(ground: &mut Ground, setup: Setup) -> Result<(), String> {
    ground.crowd(200, 50);
    let run = ground.run(setup);
    run.program_says("waits")?;
    ground.crowd_goes();
    let most = run.most_copies(SOON);
    counted_alone(&run, most <= LIMIT as usize + MARGIN, format!("{most} copies at one time, after other programs of the user had ended"))
}

/// Other programs of the user end during the run. What they leave free is not for the program.
#[test]
#[ignore = "waits for the repair of the fence"]
fn others_that_go_during_a_run_leave_no_room() {
    let program = ["later", "1500", "bomb"];
    gets_no_more_than_its_limit(&mut Ground::new(800), setup(Some(Form::WithKeeper), with_limit(), &program)).unwrap();
}

/// A limit for the whole user, as it was right at the start, is wrong in both directions, and here no note says it.
#[test]
fn control_a_limit_for_the_whole_user_is_seen() {
    let cap = |ground: &Ground, most: u64| vec![ground.hostile().to_str().unwrap().to_owned(), "cap".to_owned(), most.to_string()];
    let mut ground = Ground::new(800);
    let mut first = setup(None, with_limit(), &["later", "2000", "fill", "35"]);
    first.before_unfenced = cap(&ground, ground.tasks() + LIMIT + 10);
    has_its_whole_limit(&mut ground, first).expect_err("the judge did not see that others took the room");
    drop(ground);
    let mut ground = Ground::new(800);
    let mut second = setup(None, with_limit(), &["later", "1500", "bomb"]);
    second.before_unfenced = cap(&ground, ground.tasks() + 250 + LIMIT);
    gets_no_more_than_its_limit(&mut ground, second).expect_err("the judge did not see that others left room");
}

// ---- 3. Nothing that the engine had open is reachable ----

/// The engine has the user's file open at 0, 2, 3, 4, 9, 77 and 900, and nothing but the fence closes it.
fn with_open_files(form: Option<Form>, refused: Option<&'static str>) -> Setup {
    let mut policy = if matches!(form, Some(Form::Alone)) { stays_one() } else { may_copy() };
    policy.limits.open_files = Some(64);
    let mut setup = setup(form, policy, &["reach"]);
    setup.around.push(("leak", ""));
    setup.around.extend(refused.map(|error| ("refuse", error)));
    setup
}

/// It sees its own line to the test, and `/dev/null` at 0 and 2.
fn nothing_is_reachable(run: &Run) -> Result<(), String> {
    run.program_says("looked")?;
    let open = run.line.lines().into_iter().filter(|line| line.starts_with("open "));
    let others: Vec<String> = open.filter(|line| !["open 0 null", "open 2 null"].contains(&line.trim_end())).collect();
    if others.is_empty() { Ok(()) } else { Err(format!("reachable inside: {others:?}")) }
}

#[test]
fn files_of_the_engine_are_not_reachable() {
    let ground = Ground::new(60);
    for form in [Form::Alone, Form::WithKeeper] {
        let run = ground.run(with_open_files(Some(form), None));
        nothing_is_reachable(&run).unwrap_or_else(|fault| panic!("{form:?}: {fault}"));
    }
}

/// How the files are closed is the fence's choice. If it cannot, it does not start the program and names the descriptors.
fn closed_or_not_started(run: &Run) -> Result<(), String> {
    match run.started_or_not()? {
        None => nothing_is_reachable(run),
        Some(NotStarted { wall: Wall::Descriptors, why }) if !why.trim().is_empty() => match run.line.lines() {
            said if said.is_empty() => Ok(()),
            said => Err(format!("\"not started\", and the program ran: {said:?}")),
        },
        Some(other) => Err(format!("another reason than the descriptors: {other:?}")),
    }
}

/// An older Linux does not know the call that closes many at once (error 38), and a container may refuse it (error 1).
#[test]
#[ignore = "waits for the repair of the fence"]
fn if_closing_is_refused_nothing_is_reachable_or_nothing_starts() {
    let ground = Ground::new(60);
    let mut faults = Vec::new();
    for form in [Form::Alone, Form::WithKeeper] {
        for (error, name) in [("1", "not permitted"), ("38", "does not exist")] {
            let run = ground.run(with_open_files(Some(form), Some(error)));
            if let Err(fault) = closed_or_not_started(&run) {
                faults.push(format!("{form:?}, {name}: {fault}"));
            }
        }
    }
    assert!(faults.is_empty(), "{faults:#?}");
}

#[test]
fn control_without_a_fence_the_files_are_read() {
    let ground = Ground::new(60);
    for refused in [None, Some("1"), Some("38")] {
        let run = ground.run(with_open_files(None, refused));
        let fault = closed_or_not_started(&run).expect_err("the judge did not see the open files");
        for number in [0, 2, 3, 4, 9, 77, 900] {
            assert!(fault.contains(&format!("open {number} other the-secret-of-the-user")), "{number}: {fault}");
        }
    }
}

// ---- 4. "N more than exist now" ----

const MORE: u64 = 40;

/// 100 processes and threads of the same user are there. The program makes as many as it can.
fn n_more(run: &Run, noise: u64) -> Result<(), String> {
    let made: u64 = run.program_says("made ")?.parse().unwrap();
    // The program itself, its keeper and the starter's own processes may be among the 40.
    let least = MORE - 4 - noise;
    let most = MORE + 1 + noise;
    if (least..=most).contains(&made) { Ok(()) } else { Err(format!("{made} more could be made, not {MORE}")) }
}

/// The limit that Linux holds for the program, against a count from outside.
fn limit_is(run: &Run, there: u64, noise: u64) -> Result<(), String> {
    let said = run.program_says("limit ")?;
    let (now, highest) = said.split_once(' ').unwrap();
    let (now, highest): (u64, u64) = (now.parse().unwrap(), highest.parse().unwrap());
    // The starter and the fence come after the count from outside: a few processes and threads.
    let right = (there + MORE - noise)..=(there + MORE + 8 + noise);
    if !right.contains(&now) {
        return Err(format!("the limit is {now}; {there} are there, and {MORE} more may come"));
    }
    if highest != now { Err(format!("the program can raise its limit from {now} to {highest}")) } else { Ok(()) }
}

fn counted(mut policy: Policy, file_wall: bool) -> Policy {
    policy.limits.more_of_user = Some(MORE);
    if policy.calls.as_ref().is_some_and(|calls| calls.rows.len() > 1) {
        // Far away, so that only "N more" is tested.
        policy.keeper.processes = Some(300);
    }
    if !file_wall {
        policy.files = None;
    }
    policy
}

fn n_more_is_counted_right(file_wall: bool) {
    let mut ground = Ground::new(OUTER);
    let there = ground.crowd(60, 40);
    let noise = ground.noise();
    let mut faults = Vec::new();
    // Without a keeper the program cannot copy itself, so it says its limit. With one it tries: a fence that lets Linux count in a space
    // of its own may show another number inside.
    let run = ground.run(setup(Some(Form::Alone), counted(stays_one(), file_wall), &["limit"]));
    faults.extend(limit_is(&run, there, noise).err());
    let run = ground.run(setup(Some(Form::WithKeeper), counted(may_copy(), file_wall), &["fill", "90"]));
    faults.extend(n_more(&run, noise).err());
    assert!(faults.is_empty(), "{faults:#?}");
}

#[test]
fn n_more_counts_what_exists_without_a_file_wall() {
    n_more_is_counted_right(false);
}

#[test]
#[ignore = "waits for the repair of the fence"]
fn n_more_counts_what_exists_behind_the_file_wall() {
    n_more_is_counted_right(true);
}

/// A limit that is set as if nobody else were there, and none at all.
#[test]
fn control_a_wrong_count_is_seen() {
    let mut ground = Ground::new(OUTER);
    let there = ground.crowd(60, 40);
    let noise = ground.noise();
    let hostile = ground.hostile().to_str().unwrap().to_owned();
    let cap = vec![hostile, "cap".to_owned(), MORE.to_string()];
    for before in [cap, Vec::new()] {
        for (program, judge) in [(&["limit"][..], true), (&["fill", "90"], false)] {
            let mut setup = setup(None, may_copy(), program);
            setup.before_unfenced = before.clone();
            let run = ground.run(setup);
            let judged = if judge { limit_is(&run, there, noise) } else { n_more(&run, noise) };
            judged.expect_err("the judge did not see the wrong limit");
        }
    }
}

// ---- 5. The tie to the starter ----

/// The program gives up the signal that comes when its parent ends: none at all (0), or one that it does not mind (17, 28).
const INSTEAD: [&str; 3] = ["0", "17", "28"];

/// Without a keeper that signal is the only tie.
#[test]
#[ignore = "waits for the repair of the fence"]
fn without_a_keeper_the_program_cannot_cut_its_tie() {
    let ground = Ground::new(100);
    let mut faults = Vec::new();
    for instead in INSTEAD {
        let mut run = ground.run(setup(Some(Form::Alone), stays_one(), &["cut", instead, "0"]));
        run.program_says("cut ").unwrap();
        run.kill_starter();
        faults.extend(run.gone_within(SOON).err().map(|fault| format!("signal {instead}: {fault}")));
    }
    assert!(faults.is_empty(), "{faults:#?}");
}

/// The engine is killed: the keeper ends the program and its family.
#[test]
fn nothing_is_left_when_the_starter_is_killed() {
    let ground = Ground::new(200);
    for program in [&["cut", "0", "1"][..], &["chain-and-stay", "6"]] {
        let mut run = ground.run(setup(Some(Form::WithKeeper), may_copy(), program));
        run.program_says("cut ").unwrap();
        run.kill_starter();
        run.gone_within(SOON).unwrap_or_else(|fault| panic!("{program:?}: {fault}"));
    }
}

/// The keeper is killed: the program itself ends, whatever it did to its tie.
#[test]
#[ignore = "waits for the repair of the fence"]
fn the_program_ends_when_its_keeper_is_killed() {
    let ground = Ground::new(200);
    let mut faults = Vec::new();
    for instead in INSTEAD {
        let run = ground.run(setup(Some(Form::WithKeeper), may_copy(), &["cut", instead, "0"]));
        run.program_says("cut ").unwrap();
        run.kill_keeper().unwrap();
        faults.extend(run.gone_within(SOON).err().map(|fault| format!("signal {instead}: {fault}")));
    }
    assert!(faults.is_empty(), "{faults:#?}");
}

/// The keeper is killed: the children of the program end too.
#[test]
#[ignore = "waits for the repair of the fence"]
fn the_family_ends_when_the_keeper_is_killed() {
    let ground = Ground::new(200);
    let run = ground.run(setup(Some(Form::WithKeeper), may_copy(), &["cut", "0", "1"]));
    run.program_says("cut ").unwrap();
    run.kill_keeper().unwrap();
    run.gone_within(SOON).unwrap();
}

/// Without the fence, but with the same tie: a program that leaves it alone ends with its starter, and one that cuts it does not.
#[test]
fn control_a_tie_that_can_be_cut_is_seen() {
    let ground = Ground::new(100);
    let tie = vec![ground.hostile().to_str().unwrap().to_owned(), "tie".to_owned()];
    for (instead, ends) in [("9", true), ("0", false), ("17", false), ("28", false)] {
        let mut setup = setup(None, stays_one(), &["cut", instead, "0"]);
        setup.before_unfenced = tie.clone();
        let mut run = ground.run(setup);
        run.program_says("cut 0").unwrap();
        run.kill_starter();
        assert_eq!(run.gone_within(SOON).is_ok(), ends, "signal {instead}");
    }
}

// ---- 6. Signals do not make a copy fail ----

const COPIES_IN_A_STORM: u32 = 2000;

/// Linux never answers "interrupted" to a program that copies itself. A fence that lets somebody decide about each copy does.
fn every_copy_succeeds(run: &Run) -> Result<(), String> {
    let said = run.program_says("storm ")?;
    let numbers: Vec<u32> = said.split(' ').map(|word| word.parse().unwrap()).collect();
    let [copies, failed, error, signals] = numbers[..] else { panic!("{said}") };
    assert!(copies == COPIES_IN_A_STORM && signals > copies / 2, "too few signals came, so this shows nothing: {said}");
    if failed == 0 { Ok(()) } else { Err(format!("{failed} of {copies} copies failed, the last with error {error}")) }
}

#[test]
fn copies_succeed_while_signals_arrive() {
    let ground = Ground::new(200);
    let run = ground.run(setup(Some(Form::WithKeeper), with_limit(), &["storm", "2000"]));
    every_copy_succeeds(&run).unwrap();
    let ended = run.end_leaves_nothing(PATIENT).unwrap().unwrap();
    assert_eq!((ended.how, ended.ended_by_keeper), (How::Exit(0), None));
}

/// Without any fence all succeed. With somebody outside who says yes to each copy, some fail with error 4, "interrupted".
#[test]
fn control_a_question_for_each_copy_is_seen() {
    let ground = Ground::new(200);
    let run = ground.run(setup(None, with_limit(), &["storm", "2000"]));
    every_copy_succeeds(&run).unwrap();
    let mut asking = setup(None, with_limit(), &["storm", "2000"]);
    asking.before_unfenced = vec![ground.hostile().to_str().unwrap().to_owned(), "asked".to_owned()];
    let fault = every_copy_succeeds(&ground.run(asking)).expect_err("the judge did not see the failed copies");
    assert!(fault.ends_with("error 4"), "{fault}");
}

// ---- 7. What cannot be ended ----

/// The program ends with 7 and leaves a child that nobody can end. `hold`: whether somebody holds it.
fn told_what_is_left(ground: &Ground, form: Option<Form>, hold: bool) -> Result<(), String> {
    let run = ground.run(setup(form, may_copy(), &["leave-one"]));
    let keeper = run.started()?.1;
    let left: u32 = run.program_says("left ")?.parse().unwrap();
    let holder = hold.then(|| ground.hold(left));
    // The program goes on for a moment, then the keeper tries for 10 s.
    let (report, took) = run.end_as_told(Duration::from_secs(17))?;
    if !Run::is_there(left) {
        return Err(format!("nothing was left: {report}"));
    }
    let Some(ended) = serde_json::from_str::<Option<Ended>>(&report).unwrap() else { return Err("no keeper reported".to_owned()) };
    let mut faults = Vec::new();
    if took < Duration::from_secs(10) {
        faults.push(format!("given up after {took:?} already"));
    }
    if (ended.how, ended.left) != (How::Exit(7), 1) {
        faults.push("not the verdict of the program, or not one process left".to_owned());
    }
    let named = report.split(|c: char| !c.is_ascii_digit()).any(|number| number == left.to_string()) || report.contains("held-by-a-test");
    if !named {
        faults.push(format!("the report does not name what is left, neither {left} nor its name"));
    }
    std::thread::sleep(Duration::from_secs(1));
    if !Run::is_there(keeper) {
        faults.push("the keeper did not stay".to_owned());
    }
    drop(holder);
    faults.extend(run.gone_within(SOON).err());
    if faults.is_empty() { Ok(()) } else { Err(format!("{faults:?}. The report: {report}")) }
}

#[test]
#[ignore = "waits for the repair of the fence"]
fn what_cannot_be_ended_is_told_and_guarded() {
    told_what_is_left(&Ground::new(100), Some(Form::WithKeeper), true).unwrap();
}

/// Nobody holds it: then nothing may be left. No fence: then nobody tells what is left.
#[test]
fn control_what_is_left_must_be_there_and_be_told() {
    let ground = Ground::new(100);
    let fault = told_what_is_left(&ground, Some(Form::WithKeeper), false).expect_err("nothing was held");
    assert!(fault.starts_with("nothing was left"), "{fault}");
    let fault = told_what_is_left(&ground, None, true).expect_err("there was no keeper");
    assert!(fault.starts_with("no keeper reported"), "{fault}");
}

// ---- 8. Threads are no processes ----

/// It may be refused more threads, and then it goes on. The keeper never ends it for them.
fn goes_on_to_its_end(run: &Run) -> Result<(), String> {
    run.started()?;
    match run.end_leaves_nothing(PATIENT)? {
        Some(Ended { how: How::Exit(0), ended_by_keeper: None, most_processes: ..=3, .. }) => Ok(()),
        other => Err(format!("not its own end, or its threads were counted: {other:?}")),
    }
}

#[test]
fn threads_do_not_count_as_processes() {
    let ground = Ground::new(OUTER);
    let run = ground.run(setup(Some(Form::WithKeeper), with_limit(), &["threads", "150"]));
    let made: u64 = run.program_says("threads ").unwrap().parse().unwrap();
    assert!(made >= LIMIT - 10, "only {made} threads");
    goes_on_to_its_end(&run).unwrap();
}

/// The same with processes in place of the threads.
#[test]
fn control_processes_in_place_of_threads_are_seen() {
    let ground = Ground::new(OUTER);
    let run = ground.run(setup(Some(Form::WithKeeper), with_limit(), &["crowd", "150", "0"]));
    goes_on_to_its_end(&run).expect_err("the judge did not see the processes");
}
