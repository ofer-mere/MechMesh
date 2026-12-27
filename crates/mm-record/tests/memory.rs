//! Comparing does not hold the files in memory. In a test program of its own, so that no other test adds to what is
//! measured. Linux only: the measure is the largest memory of the process, from `/proc`.
#![cfg(target_os = "linux")]

use mm_record::{Outcome, compare};
use std::io::{self, BufReader, Read};

const RECORDS: u64 = 300_000;
const RUN: &str = r#"{"run":{"recording": 1,"program":"0.1.0","contract": 1,"system":{"end":10000000000,"expect_crash":[],"largest_start_offset_ns":10000000,"links":[],"parts":[],"project":"p","seed":"1"}}}"#;

/// A long recording that is made while it is read.
struct Long {
    next: u64,
    line: Vec<u8>,
    used: usize,
}

impl Long {
    fn new() -> Long {
        Long { next: 0, line: vec![], used: 0 }
    }
}

impl Read for Long {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.used == self.line.len() {
            if self.next > RECORDS + 1 {
                return Ok(0);
            }
            let n = self.next;
            let text = match n {
                0 => RUN.to_string(),
                _ if n <= RECORDS => format!(r#"{{"part":{{"time_ns":{n},"name":"reader","outputs":{{"bytes_received":{{"whole":{n}}}}}}}}}"#),
                _ => r#"{"end":{"time_ns":10000000000,"verdict":"passed","links":{}}}"#.to_string(),
            };
            self.line = text.into_bytes();
            self.line.push(b'\n');
            self.used = 0;
            self.next += 1;
        }
        let n = out.len().min(self.line.len() - self.used);
        out[..n].copy_from_slice(&self.line[self.used..self.used + n]);
        self.used += n;
        Ok(n)
    }
}

/// The largest memory this process has had, in KiB.
fn peak() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:")).unwrap();
    line.trim().trim_end_matches("kB").trim().parse().unwrap()
}

#[test]
fn memory_does_not_grow_with_the_length_of_the_files() {
    let before = peak();
    let got = compare(BufReader::new(Long::new()), BufReader::new(Long::new())).unwrap();
    assert_eq!(got.outcome(), Outcome::Equal);
    let grown = peak() - before;
    // The two files are about 25 MB each. Held as records they would need more than this
    assert!(grown < 8 * 1024, "the largest memory grew by {grown} KiB");
}
