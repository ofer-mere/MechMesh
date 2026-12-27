//! The hidden command `mechmesh fenced`: the real program is the fence. What the fence does is tested in `mm-host`.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use mm_host::fence::{CoreLimitForbidden, Fenced, Form, How, KeeperLimits, Limits, News, Placing, Policy, Program, Start};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const MECHMESH: &str = env!("CARGO_BIN_EXE_mechmesh");

fn start() -> Start {
    let policy = Policy {
        files: None,
        calls: None,
        descriptors: vec![],
        limits: Limits::default(),
        own_session: true,
        placing: Placing::Random,
        core_limit_forbidden: CoreLimitForbidden::StartAndSay,
        keeper: KeeperLimits::default(),
    };
    let program = Program { file: "/bin/sh".into(), arguments: vec!["-c".into(), "exit 7".into()], environment: Default::default(), folder: "/".into() };
    Start { policy, program }
}

#[test]
fn the_program_is_the_fence_in_both_forms() {
    let mut kept = Fenced::start(Path::new(MECHMESH), Form::WithKeeper, &start(), &[]).unwrap();
    match kept.next(Duration::from_secs(60)) {
        Ok(Some(News::Ended(ended))) => assert_eq!((ended.how, ended.left), (How::Exit(7), 0)),
        other => panic!("{other:?}"),
    }
    let mut alone = Fenced::start(Path::new(MECHMESH), Form::Alone, &start(), &[]).unwrap();
    assert_eq!(alone.process().wait().unwrap().code(), Some(7));
}

#[test]
fn a_person_is_not_invited() {
    let by_hand = Command::new(MECHMESH).arg("fenced").stdin(Stdio::null()).output().unwrap();
    assert_eq!(by_hand.status.code(), Some(70));
    assert!(String::from_utf8_lossy(&by_hand.stderr).contains("only MechMesh itself"));
    let help = Command::new(MECHMESH).arg("--help").output().unwrap();
    assert!(!String::from_utf8_lossy(&help.stdout).contains("fenced"));
}
