//! 12 of 12: the same run gives the same recording, on a quiet PC and on one that is busy with something else.
//!
//! In a file of its own: its load must not slow down other tests that have a time limit. The load takes the whole PC, so that half runs
//! only when somebody asks for it: `cargo test -p mechmesh --test run_twelve -- --ignored`.

mod run_support;

use run_support::*;
use std::sync::atomic::{AtomicBool, Ordering};

#[test]
fn six_of_six() {
    twelve(false);
}

#[test]
#[ignore = "it keeps all processors of the PC busy"]
fn twelve_of_twelve_half_of_them_under_load() {
    twelve(true);
}

fn twelve(also_under_load: bool) {
    let places: Vec<_> = projects()
        .into_iter()
        .map(|project| {
            let place = Place::new(&format!("twelve-{also_under_load}-{}", project.file_name().unwrap().to_str().unwrap()));
            place.trust_known(&project);
            (project, place)
        })
        .collect();
    let mut first: Vec<Option<Vec<u8>>> = vec![None; places.len()];
    let mut equal = vec![0; places.len()];
    let mut round = |numbers: std::ops::Range<usize>| {
        for n in numbers {
            for (which, (project, place)) in places.iter().enumerate() {
                let processes = if n % 2 == 0 { "one" } else { "each" };
                let made = bytes(&place.recorded(project, &n.to_string(), &["--processes", processes], 0));
                equal[which] += usize::from(*first[which].get_or_insert_with(|| made.clone()) == made);
            }
        }
    };
    round(0..6);
    if !also_under_load {
        assert_eq!(equal, vec![6; places.len()], "equal runs of each project, out of 6");
        return;
    }
    // Every processor has something to compute, twice over
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..2 * std::thread::available_parallelism().map_or(1, usize::from) {
            scope.spawn(|| {
                let mut n = 0u64;
                while !stop.load(Ordering::Relaxed) {
                    n = std::hint::black_box(n.wrapping_mul(31).wrapping_add(7));
                }
            });
        }
        // Also when a run fails, so that the threads end
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| round(6..12)));
        stop.store(true, Ordering::Relaxed);
        if let Err(why) = done {
            std::panic::resume_unwind(why);
        }
    });
    assert_eq!(equal, vec![12; places.len()], "equal runs of each project, out of 12");
}
