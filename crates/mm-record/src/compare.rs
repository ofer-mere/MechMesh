//! Is what happened in two runs the same? Records are compared as data, not as text.
//!
//! First the `run` lines: every value that differs is named. Then record by record, up to the first difference. Only one
//! record ahead is looked at, to name a missing or an exchanged record, so the memory does not grow with the length of
//! the files. Both files are read to their end, so that a damaged or unfinished one is always seen.

use crate::{ReadError, Reader};
use mm_contract::{Item, Offer, Record, RunRecord};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::BufRead;
use std::path::Path;

/// The first or the second of the two recordings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    A,
    B,
}

/// One of the two files cannot be read, so they cannot be compared.
#[derive(Debug, PartialEq, Eq)]
pub struct CompareError {
    pub side: Side,
    pub error: ReadError,
}

impl fmt::Display for CompareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", if self.side == Side::A { "the first recording" } else { "the second recording" }, self.error)
    }
}
impl std::error::Error for CompareError {}

/// A value of the `run` line that differs.
#[derive(Debug, PartialEq, Eq)]
pub struct FieldDifference {
    /// The names on the way, joined by dots: `system.seed`, `program`, `system.parts.reader.behaviour.code.files.sha256`.
    /// Parts and links are named, not numbered.
    pub path: String,
    /// As JSON text. `None`: the first recording does not have it.
    pub a: Option<String>,
    pub b: Option<String>,
}

/// The first difference after the `run` line.
#[derive(Debug, PartialEq)]
pub enum RecordDifference {
    /// At this place the two hold different records.
    Changed {
        a: Box<Record>,
        b: Box<Record>,
        /// For two records with bytes: the first position, from 0, at which they differ.
        byte: Option<usize>,
    },
    /// The second recording lacks this record of the first.
    OnlyInA(Box<Record>),
    /// The first recording lacks this record of the second.
    OnlyInB(Box<Record>),
    /// Two records of the first stand in the other order in the second.
    Exchanged { first: Box<Record>, second: Box<Record> },
}

impl RecordDifference {
    /// The record that names the place: that of the first recording, where there is one.
    pub fn record(&self) -> &Record {
        match self {
            RecordDifference::Changed { a, .. } | RecordDifference::OnlyInA(a) => a,
            RecordDifference::OnlyInB(b) => b,
            RecordDifference::Exchanged { first, .. } => first,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Equal,
    Different,
    /// Nothing differs as far as they go, but one of them, or both, did not finish. Never "equal".
    DidNotFinish,
}

#[derive(Debug, PartialEq)]
pub struct Comparison {
    /// Empty: the `run` lines are equal.
    pub run: Vec<FieldDifference>,
    /// The line of the first recording at which the difference stands, from 1, and the difference.
    pub record: Option<(u64, RecordDifference)>,
    /// Whether the first and the second recording did not finish.
    pub unfinished: [bool; 2],
}

impl Comparison {
    pub fn outcome(&self) -> Outcome {
        if !self.run.is_empty() || self.record.is_some() {
            Outcome::Different
        } else if self.unfinished.contains(&true) {
            Outcome::DidNotFinish
        } else {
            Outcome::Equal
        }
    }
}

/// A recording with one record ahead.
struct Ahead<R> {
    reader: Reader<R>,
    side: Side,
    /// The records not yet used, at most two, with their lines.
    held: Vec<(u64, Record)>,
}

impl<R: BufRead> Ahead<R> {
    fn fill(&mut self, wanted: usize) -> Result<(), CompareError> {
        while self.held.len() < wanted {
            match self.reader.next().map_err(|error| CompareError { side: self.side, error })? {
                Some(record) => self.held.push((self.reader.line(), record)),
                None => break,
            }
        }
        Ok(())
    }

    /// The record at this place ahead, 0 or 1.
    fn get(&self, at: usize) -> Option<&Record> {
        self.held.get(at).map(|(_, r)| r)
    }

    /// Reads the rest, one record at a time. True: the recording did not finish.
    fn drain(mut self) -> Result<bool, CompareError> {
        loop {
            self.held.clear();
            self.fill(1)?;
            if self.held.is_empty() {
                return Ok(!self.reader.finished());
            }
        }
    }
}

pub fn compare_paths(a: &Path, b: &Path) -> Result<Comparison, CompareError> {
    let open = |path, side| Reader::open(path).map_err(|error| CompareError { side, error });
    compare_readers(open(a, Side::A)?, open(b, Side::B)?)
}

/// Compares two recordings.
pub fn compare<A: BufRead, B: BufRead>(a: A, b: B) -> Result<Comparison, CompareError> {
    compare_readers(Reader::new(a), Reader::new(b))
}

fn compare_readers<A: BufRead, B: BufRead>(a: Reader<A>, b: Reader<B>) -> Result<Comparison, CompareError> {
    let mut a = Ahead { reader: a, side: Side::A, held: Vec::with_capacity(2) };
    let mut b = Ahead { reader: b, side: Side::B, held: Vec::with_capacity(2) };
    a.fill(1)?;
    b.fill(1)?;
    // The reader answers with a `run` record first, or with an error
    let mut run = vec![];
    if let (Some(Record::Run(x)), Some(Record::Run(y))) = (a.get(0), b.get(0)) {
        run_differences(x, y, &mut run);
    }
    let mut record = None;
    loop {
        a.held.drain(..a.held.len().min(1));
        b.held.drain(..b.held.len().min(1));
        a.fill(1)?;
        b.fill(1)?;
        // A side that has no more records did not finish: after `end` nothing can differ
        let (Some(x), Some(y)) = (a.get(0), b.get(0)) else { break };
        if x == y {
            continue;
        }
        a.fill(2)?;
        b.fill(2)?;
        let line = a.held[0].0;
        let (x, y) = (a.held[0].1.clone(), b.held[0].1.clone());
        let x_later = b.get(1) == Some(&x);
        let y_later = a.get(1) == Some(&y);
        let difference = match (x_later, y_later) {
            (true, true) => RecordDifference::Exchanged { first: Box::new(x), second: Box::new(y) },
            (true, false) => RecordDifference::OnlyInB(Box::new(y)),
            (false, true) => RecordDifference::OnlyInA(Box::new(x)),
            (false, false) => {
                let byte = first_byte(&x, &y);
                RecordDifference::Changed { a: Box::new(x), b: Box::new(y), byte }
            }
        };
        record = Some((line, difference));
        break;
    }
    let unfinished = [a.drain()?, b.drain()?];
    Ok(Comparison { run, record, unfinished })
}

fn bytes(record: &Record) -> Option<&[u8]> {
    match record {
        Record::Tx(tx) => match &tx.item {
            Item::Bytes(b) => Some(&b.data),
            _ => None,
        },
        Record::NoLink(n) => match &n.item {
            Offer::Bytes(b) => Some(&b.data),
            _ => None,
        },
        _ => None,
    }
}

fn first_byte(a: &Record, b: &Record) -> Option<usize> {
    let (a, b) = (bytes(a)?, bytes(b)?);
    a.iter().zip(b).position(|(x, y)| x != y).or_else(|| (a.len() != b.len()).then(|| a.len().min(b.len())))
}

fn run_differences(a: &RunRecord, b: &RunRecord, out: &mut Vec<FieldDifference>) {
    // Through JSON, so that a new field of the `run` line is compared without a change here
    let value = |r: &RunRecord| serde_json::to_value(r).unwrap_or(Value::Null);
    walk(String::new(), Some(&value(a)), Some(&value(b)), out);
}

/// The entries of a list in which every entry has a name of its own.
fn by_name(list: &[Value]) -> Option<BTreeMap<&str, &Value>> {
    let named: BTreeMap<_, _> = list.iter().filter_map(|v| Some((v.get("name")?.as_str()?, v))).collect();
    (named.len() == list.len()).then_some(named)
}

fn walk(path: String, a: Option<&Value>, b: Option<&Value>, out: &mut Vec<FieldDifference>) {
    if a == b {
        return;
    }
    let under = |name: &str| if path.is_empty() { name.to_string() } else { format!("{path}.{name}") };
    match (a, b) {
        (Some(Value::Object(x)), Some(Value::Object(y))) => {
            for name in x.keys().chain(y.keys()).collect::<BTreeSet<_>>() {
                walk(under(name), x.get(name), y.get(name), out);
            }
            return;
        }
        (Some(Value::Array(x)), Some(Value::Array(y))) => {
            if let (Some(x), Some(y)) = (by_name(x), by_name(y)) {
                let before = out.len();
                for name in x.keys().chain(y.keys()).copied().collect::<BTreeSet<_>>() {
                    walk(under(name), x.get(name).copied(), y.get(name).copied(), out);
                }
                // The same entries in another order is a difference too
                if out.len() > before {
                    return;
                }
            }
        }
        _ => {}
    }
    out.push(FieldDifference { path, a: a.map(Value::to_string), b: b.map(Value::to_string) });
}
