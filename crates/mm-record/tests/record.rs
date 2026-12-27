//! Writing, reading and comparing recordings.

use mm_contract::{Record, Sink, SinkError};
use mm_record::{CompareError, Comparison, FILE_NAME, FileSink, LineSink, MemorySink, Outcome, ReadError, Reader, RecordDifference, Side, compare, compare_paths};
use serde_json::{Value, json};
use std::fs;
use std::io::{self, BufReader, Write};
use std::path::{Path, PathBuf};

/// A short run of a sensor and a reader over a cable.
fn lines() -> Vec<Value> {
    let serial = json!({"serial": {"baud": 9600, "data_bits": 8, "half_stop_bits": 2, "longest_piece_ns": 1000000, "parity": "none"}});
    let code = json!({"files": {"sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"}});
    let part = |name: &str, behaviour: Value| {
        json!({"behaviour": behaviour, "kind": "core/x", "messages": {}, "name": name,
            "ports": {"uart": {"class": "uart", "connected": true, "line": serial}}, "settings": {"line": {"text": "hello"}}, "start_offset": 0})
    };
    let run = json!({"run": {"recording": 1, "program": "0.1.0", "contract": 1, "system": {
        "end": 10000000000u64, "expect_crash": [], "largest_start_offset_ns": 10000000,
        "links": [{"behaviour": "serial-wire", "conditions": {}, "ends": ["sensor.uart", "reader.uart"], "kind": "core/serial-cable", "name": "cable", "settings": {}, "smallest_delay_ns": 1000}],
        "parts": [part("reader", json!({"code": code, "library": "project", "name": "reader"})), part("sensor", json!({"code": "built_in", "library": "core", "name": "serial-stream"}))],
        "project": "first-run", "scenario": "ten_seconds", "seed": "1"}}});
    let tx = |time: u64, n: u64, data: &str| {
        let item = json!({"bytes": {"data": data, "timing": {"run_ns": 0, "first": n, "half_bits": 20, "baud": 9600}}});
        json!({"tx": {"time_ns": time, "link": "cable", "n": n, "from": "sensor.uart", "item": item, "legs": [{"to": "reader.uart", "planned_ns": time + 1000}]}})
    };
    let rx = |time: u64, n: u64| json!({"rx": {"time_ns": time, "link": "cable", "n": n, "to": "reader.uart", "lost": []}});
    let out = |time: u64, n: u64| json!({"part": {"time_ns": time, "name": "reader", "outputs": {"bytes_received": {"whole": n}}}});
    let end = json!({"end": {"time_ns": 10000000000u64, "verdict": "passed", "links": {"cable": {"delivered": 3, "in_flight": 0, "lost": 0, "sent": 3}}}});
    vec![
        run,
        tx(1041666, 0, "68656c"),
        rx(1042666, 0),
        out(1042666, 1),
        tx(2083333, 1, "6c6f0a"),
        rx(2084333, 1),
        out(2084333, 2),
        tx(3125000, 2, "41"),
        rx(3126000, 2),
        out(3126000, 3),
        end,
    ]
}

fn record(line: &Value) -> Record {
    serde_json::from_value(line.clone()).unwrap_or_else(|e| panic!("{e}: {line}"))
}

fn write(lines: &[Value]) -> Vec<u8> {
    let mut sink = LineSink::new(Vec::new());
    for line in lines {
        sink.put(&record(line)).unwrap();
    }
    sink.flush().unwrap();
    sink.into_inner()
}

fn read(bytes: &[u8]) -> Result<(Vec<Record>, bool), ReadError> {
    let mut reader = Reader::new(bytes);
    let mut records = vec![];
    while let Some(r) = reader.next()? {
        records.push(r);
    }
    Ok((records, reader.finished()))
}

fn same(a: &[u8], b: &[u8]) -> Result<Comparison, CompareError> {
    compare(a, b)
}

fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&folder);
    folder
}

fn record_to_file(folder: &Path, lines: &[Value]) {
    let mut sink = FileSink::create(folder).unwrap();
    for line in lines {
        sink.put(&record(line)).unwrap();
    }
    sink.flush().unwrap();
}

#[test]
fn what_is_written_is_read_back_equal() {
    let lines = lines();
    let records: Vec<Record> = lines.iter().map(record).collect();
    let mut memory = MemorySink::default();
    for r in &records {
        memory.put(r).unwrap();
    }
    memory.flush().unwrap();
    assert_eq!(memory.records, records);
    let bytes = write(&lines);
    assert_eq!(read(&bytes).unwrap(), (records.clone(), true));
    assert_eq!(bytes.iter().filter(|b| **b == b'\n').count(), lines.len());
    assert!(bytes.ends_with(b"\n"));

    let folder = folder("round-trip");
    record_to_file(&folder, &lines);
    assert_eq!(fs::read(folder.join(FILE_NAME)).unwrap(), bytes);
    for path in [folder.clone(), folder.join(FILE_NAME)] {
        let got = compare_paths(&path, &folder).unwrap();
        assert_eq!((got.outcome(), got.unfinished), (Outcome::Equal, [false, false]));
    }
}

#[test]
fn the_file_sink_takes_only_a_new_or_an_empty_folder() {
    let new = folder("sink-new").join("deeper");
    FileSink::create(&new).unwrap();
    let Err(SinkError::CannotWrite(why)) = FileSink::create(&new).map(|_| ()) else { panic!("a second run into the same folder") };
    assert!(why.contains("not empty"), "{why}");
    let empty = folder("sink-empty");
    fs::create_dir_all(&empty).unwrap();
    FileSink::create(&empty).unwrap();
    let file = folder("sink-file");
    fs::write(&file, "x").unwrap();
    assert!(FileSink::create(&file).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "x");
}

#[test]
fn cut_off_at_200_places_is_never_equal() {
    let full = write(&lines());
    let mut places = std::collections::BTreeSet::from([0, 1, full.len() - 1, full.len() - 2]);
    // Every end of a line, with and without its line feed
    for (at, _) in full.iter().enumerate().filter(|(_, b)| **b == b'\n') {
        places.extend([at, at + 1].into_iter().filter(|p| *p < full.len()));
    }
    let mut step = 1;
    while places.len() < 200 {
        let at = step * 7919 % full.len();
        places.insert(at);
        step += 1;
    }
    assert_eq!(places.len(), 200);
    for at in places {
        let cut = &full[..at];
        for (a, b) in [(cut, &full[..]), (&full[..], cut), (cut, cut)] {
            match same(a, b) {
                Ok(got) => assert_eq!(got.outcome(), Outcome::DidNotFinish, "cut at {at}: {got:?}"),
                Err(e) => assert!(matches!(e.error, ReadError::Empty), "cut at {at}: {e}"),
            }
        }
    }
    assert_eq!(same(&full, &full).unwrap().outcome(), Outcome::Equal);
}

fn only_record(got: Comparison) -> (u64, RecordDifference) {
    assert_eq!(got.outcome(), Outcome::Different);
    assert!(got.run.is_empty(), "{:?}", got.run);
    got.record.unwrap()
}

#[test]
fn one_changed_byte_is_named_with_time_link_and_byte() {
    let full = write(&lines());
    let mut changed = full.clone();
    let at = changed.windows(6).position(|w| w == b"6c6f0a").unwrap() + 3;
    changed[at] = b'e'; // the second byte, 6f, becomes 6e
    let (line, difference) = only_record(same(&full, &changed).unwrap());
    let RecordDifference::Changed { a, byte, .. } = difference else { panic!("{difference:?}") };
    let Record::Tx(tx) = *a else { panic!() };
    assert_eq!((line, tx.time.ns(), tx.link.as_str(), byte), (5, 2083333, "cable", Some(1)));

    // A byte that breaks the form of a line
    let mut broken = full.clone();
    broken[at] = b'"';
    let e = same(&full, &broken).unwrap_err();
    assert!(matches!(e, CompareError { side: Side::B, error: ReadError::Damaged { line: 5, .. } }), "{e:?}");
}

#[test]
fn a_missing_an_extra_and_two_exchanged_records_are_named() {
    let all = lines();
    let full = write(&all);
    let mut without = all.clone();
    without.remove(5);
    let (line, difference) = only_record(same(&full, &write(&without)).unwrap());
    assert_eq!((line, difference), (6, RecordDifference::OnlyInA(Box::new(record(&all[5])))));
    let (line, difference) = only_record(same(&write(&without), &full).unwrap());
    assert_eq!((line, difference), (6, RecordDifference::OnlyInB(Box::new(record(&all[5])))));

    let mut exchanged = all.clone();
    exchanged.swap(5, 6);
    let (line, difference) = only_record(same(&full, &write(&exchanged)).unwrap());
    let expected = RecordDifference::Exchanged { first: Box::new(record(&all[5])), second: Box::new(record(&all[6])) };
    assert_eq!((line, difference), (6, expected));

    // The record before the end
    let mut short = all.clone();
    short.remove(all.len() - 2);
    let (_, difference) = only_record(same(&full, &write(&short)).unwrap());
    assert_eq!(difference.record(), &record(&all[all.len() - 2]));
}

/// The run line with one value changed: the paths that are named, and nothing else differs.
fn run_paths(change: impl Fn(&mut Value)) -> Vec<String> {
    let all = lines();
    let mut other = all.clone();
    change(&mut other[0]["run"]);
    let got = same(&write(&all), &write(&other)).unwrap();
    assert_eq!(got.outcome(), Outcome::Different);
    assert!(got.record.is_none());
    got.run.into_iter().map(|d| d.path).collect()
}

#[test]
fn what_differs_in_the_run_line_is_named() {
    assert_eq!(run_paths(|r| r["system"]["seed"] = json!("2")), ["system.seed"]);
    assert_eq!(run_paths(|r| r["program"] = json!("0.2.0")), ["program"]);
    let other = "0000000000000000000000000000000000000000000000000000000000000000";
    assert_eq!(run_paths(|r| r["system"]["parts"][0]["behaviour"]["code"]["files"]["sha256"] = json!(other)), ["system.parts.reader.behaviour.code.files.sha256"]);
    assert_eq!(run_paths(|r| r["system"]["parts"][1]["settings"]["line"]["text"] = json!("bye")), ["system.parts.sensor.settings.line.text"]);
    assert_eq!(run_paths(|r| r["system"]["links"][0]["conditions"]["loss"] = json!({"decimal": "0.05"})), ["system.links.cable.conditions.loss"]);
}

/// A difference in the run line does not hide one in the records.
#[test]
fn run_line_and_records_are_both_reported() {
    let all = lines();
    let mut other = all.clone();
    other[0]["run"]["system"]["seed"] = json!("2");
    other[2]["rx"]["lost"] = json!([0]);
    let got = same(&write(&all), &write(&other)).unwrap();
    assert_eq!(got.run.len(), 1);
    assert_eq!(got.run[0], mm_record::FieldDifference { path: "system.seed".into(), a: Some("\"1\"".into()), b: Some("\"2\"".into()) });
    assert!(matches!(got.record, Some((3, RecordDifference::Changed { byte: None, .. }))));
}

#[test]
fn an_unfinished_recording_that_differs_is_different() {
    let all = lines();
    let mut other = all.clone();
    other.pop();
    other[2]["rx"]["lost"] = json!([0]);
    let got = same(&write(&all), &write(&other)).unwrap();
    assert_eq!((got.outcome(), got.unfinished), (Outcome::Different, [false, true]));
}

/// Damage behind the first difference is still found.
#[test]
fn damage_after_a_difference_is_seen() {
    let all = lines();
    let mut other = all.clone();
    other[2]["rx"]["lost"] = json!([0]);
    let mut bytes = write(&other);
    bytes.extend_from_slice(b"{}\n");
    let e = same(&write(&all), &bytes).unwrap_err();
    assert!(matches!(e.error, ReadError::Damaged { line: 12, .. }), "{e:?}");
}

#[test]
fn what_is_not_a_recording_is_refused_in_words() {
    let all = lines();
    let good = write(&all);
    let bytes = |text: &str| text.as_bytes().to_vec();
    let line = |v: &Value| format!("{v}\n");
    assert_eq!(read(b""), Err(ReadError::Empty));
    assert_eq!(read(b"{\"run\""), Err(ReadError::Empty));
    assert_eq!(read(&bytes(&line(&all[1]))), Err(ReadError::NoRun));
    let later = json!({"run": {"recording": 2, "something_new": true}});
    assert_eq!(read(&bytes(&line(&later))), Err(ReadError::OtherForm { found: 2 }));
    let damaged = |extra: &[u8], at: u64, words: &str| {
        let mut file = good.clone();
        file.extend_from_slice(extra);
        let Err(ReadError::Damaged { line, why }) = read(&file) else { panic!("{words}") };
        assert!(line == at && why.contains(words), "{line} {why}");
    };
    damaged(line(&all[1]).as_bytes(), 12, "after the `end` line");
    damaged(b"xyz", 12, "after the `end` line");
    let without_end = write(&all[..3]);
    for (extra, words) in [
        (line(&all[0]), "second `run`"),
        ("\n".into(), "EOF"),
        ("nonsense\n".into(), "expected"),
        ("{\"rx\": {\"time_ns\": 1, \"link\": \"c\", \"n\": 0, \"to\": \"a.b\", \"lost\": [], \"more\": 1}}\n".into(), "unknown field"),
        ("{\"rx\": {\"time_ns\": 1, \"time_ns\": 1, \"link\": \"c\", \"n\": 0, \"to\": \"a.b\", \"lost\": []}}\n".into(), "duplicate field"),
    ] {
        let mut file = without_end.clone();
        file.extend_from_slice(extra.as_bytes());
        let Err(ReadError::Damaged { line, why }) = read(&file) else { panic!("{words}") };
        assert!(line == 4 && why.contains(words), "{line} {why}");
    }
    assert!(Reader::open(&folder("not-there")).map(|_| ()).is_err_and(|e| matches!(e, ReadError::Io(_))));
}

/// A file without line feeds does not fill the memory.
#[test]
fn a_line_without_end_is_refused() {
    let endless = io::Read::take(io::repeat(b'a'), mm_record::LONGEST_LINE + 10);
    let mut reader = Reader::new(BufReader::new(endless));
    let Err(ReadError::Damaged { line: 1, why }) = reader.next() else { panic!() };
    assert!(why.contains("64 MiB"), "{why}");
}

/// Takes so many bytes and then fails.
struct Full(usize);

impl Write for Full {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.0 {
            return Err(io::Error::other("the disk is full"));
        }
        self.0 -= bytes.len();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_sink_that_fails_says_so_and_stays_failed() {
    let all = lines();
    let mut sink = LineSink::new(Full(write(&all[..1]).len()));
    sink.put(&record(&all[0])).unwrap();
    let error = sink.put(&record(&all[1])).unwrap_err();
    assert!(error.to_string().contains("the disk is full"), "{error}");
    // A short record would fit again, and must not be written after a lost one
    assert_eq!(sink.put(&record(&all[2])), Err(error.clone()));
    assert_eq!(sink.flush(), Err(error));
}

/// A buffered file takes the records and fails at the flush.
#[cfg(target_os = "linux")]
#[test]
fn a_full_disk_is_seen_at_the_flush() {
    let file = fs::File::options().write(true).open("/dev/full").unwrap();
    let mut sink = LineSink::new(io::BufWriter::new(file));
    sink.put(&record(&lines()[1])).unwrap();
    assert!(matches!(sink.flush(), Err(SinkError::CannotWrite(_))));
}

/// "Written equal" means equal as data: a sample may be spread over several lines.
#[test]
fn every_good_sample_is_read_and_written_equal() {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../proto/samples/m1/recording/record-line/good");
    let run = lines().swap_remove(0);
    let mut count = 0;
    for entry in fs::read_dir(samples).unwrap() {
        let path = entry.unwrap().path();
        let sample: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let written = write(std::slice::from_ref(&sample));
        assert_eq!(serde_json::from_slice::<Value>(&written).unwrap(), sample, "{}", path.display());
        // And through the reader, behind a `run` line
        let file = if sample.get("run").is_some() { written } else { [write(std::slice::from_ref(&run)), written].concat() };
        let (records, _) = read(&file).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(records.last(), Some(&record(&sample)));
        count += 1;
    }
    assert!(count >= 16, "only {count} samples");
}

/// Whether the text holds something like 2026-12-27.
fn holds_a_date(text: &str) -> bool {
    text.as_bytes().windows(10).any(|w| w.iter().enumerate().all(|(i, c)| if i == 4 || i == 7 { *c == b'-' } else { c.is_ascii_digit() }))
}

/// The test may not ask the clock for today's date, so no date at all may stand in the file.
#[test]
fn nothing_about_the_pc_is_in_the_file() {
    assert!(holds_a_date("at 2026-12-27T10"));
    let folder = folder("nothing-about-the-pc");
    record_to_file(&folder, &lines());
    let text = fs::read_to_string(folder.join(FILE_NAME)).unwrap();
    for place in [env!("CARGO_TARGET_TMPDIR"), env!("CARGO_MANIFEST_DIR"), folder.to_str().unwrap(), "nothing-about-the-pc"] {
        assert!(!text.contains(place), "{place}");
    }
    assert!(!holds_a_date(&text), "{text}");
}
