//! The text editor on real files: every value, every key and every list of the examples, in several written forms.
//!
//! What must not change is compared with code of this file. It never uses the places that the editor reports.

use indexmap::IndexMap;
use mm_format::edit::{Change, Code, Edited, Refused, Splice, edit, fingerprint, take_back};
use mm_format::{Step, load};
use mm_types::{Decimal, Value};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const BOM: &str = "\u{feff}";
/// A name and a text that stand in no example.
const NEW: &str = "zz_new_9";
const ORDER: [&str; 15] =
    ["format", "kind", "name", "description", "libraries", "world", "bodies", "components", "links", "flows", "run", "variants", "scenarios", "tests", "accepted"];

/// A small generator of random numbers (SplitMix64). The same seed gives the same changes on every PC.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn one<'t, T>(&mut self, of: &'t [T]) -> &'t T {
        &of[self.below(of.len())]
    }
}

// ---------------------------------------------------------------- the files

struct File {
    name: String,
    text: String,
}

fn yaml_files(folder: &str) -> Vec<File> {
    fn walk(folder: &Path, out: &mut Vec<PathBuf>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()).collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "yaml") {
                out.push(path);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(folder);
    let mut paths = Vec::new();
    walk(&root, &mut paths);
    let file = |path: &PathBuf| File { name: path.strip_prefix(&root).unwrap().display().to_string(), text: std::fs::read_to_string(path).unwrap().replace("\r\n", "\n") };
    paths.iter().map(file).filter(|file| load(&file.text).is_ok()).collect()
}

/// The whole projects, without the many small files of `examples/broken`.
fn projects() -> Vec<File> {
    let mut files: Vec<File> = yaml_files("examples").into_iter().filter(|file| !file.name.starts_with("broken")).collect();
    files.extend(yaml_files("app/samples/remote-rover"));
    assert!(files.len() >= 10, "{} files", files.len());
    files
}

/// Where the comment of this line starts, with the rule of this file.
fn comment_at(line: &str) -> Option<usize> {
    let (mut quote, mut before, mut spaced) = (None, ' ', true);
    let mut chars = line.char_indices();
    while let Some((at, c)) = chars.next() {
        match quote {
            Some(q) if c == q => quote = None,
            Some('"') if c == '\\' => {
                chars.next();
            }
            Some(_) => {}
            None if c == '#' && spaced => return Some(at),
            None if (c == '"' || c == '\'') && " :,[{-".contains(before) && (spaced || before != ' ') => quote = Some(c),
            None => {}
        }
        spaced = c == ' ';
        if !spaced {
            before = c;
        }
    }
    None
}

fn lines_of(text: &str) -> Vec<String> {
    text.trim_start_matches(BOM).replace("\r\n", "\n").replace('\r', "\n").split_terminator('\n').map(str::to_string).collect()
}

fn comments_in(text: &str) -> Vec<String> {
    lines_of(text).iter().filter_map(|line| comment_at(line).map(|at| line[at..].to_string())).collect()
}

const FORMS: [&str; 8] = ["as it is", "CRLF", "CR", "byte order mark", "no last line end", "comments", "long letters", "all of them"];

/// The same data in another written form.
fn form(text: &str, form: &str) -> String {
    let commented = |text: &str| -> String {
        let line = |line: &str| if line.trim().is_empty() || comment_at(line).is_some() { format!("{line}\n") } else { format!("{line}  # über, {{ x: [ \" 中\n") };
        text.lines().map(line).collect()
    };
    let out = match form {
        "as it is" => text.to_string(),
        "CRLF" => text.replace('\n', "\r\n"),
        "CR" => text.replace('\n', "\r"),
        "byte order mark" => format!("{BOM}{text}"),
        "no last line end" => text.trim_end().to_string(),
        "comments" => commented(text),
        "long letters" => format!("# é ש 中 🤖\n{text}"),
        "all of them" => format!("{BOM}# é ש 中 🤖\r\n{}", commented(text).trim_end().replace('\n', "\r\n")),
        form => panic!("{form}"),
    };
    assert!(same(&load(&out).unwrap_or_else(|e| panic!("{form}: {e}\n{out}")).0, &load(text).unwrap().0), "{form}");
    out
}

// ---------------------------------------------------------------- the data, with code of its own

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Map(a), Value::Map(b)) => a.len() == b.len() && a.iter().zip(b).all(|((ka, va), (kb, vb))| ka == kb && same(va, vb)),
        (Value::List(a), Value::List(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (a, b) => a == b && std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

fn at<'a>(data: &'a mut Value, path: &[Step]) -> &'a mut Value {
    path.iter().fold(data, |value, step| match (value, step) {
        (Value::Map(map), Step::Key(key)) => map.get_mut(key).unwrap(),
        (Value::List(items), Step::Index(n)) => &mut items[*n],
        _ => panic!("no such place"),
    })
}

/// One change on the data. New keys are only made below a map that is there, and at the end.
fn changed(data: &Value, change: &Change) -> Value {
    let mut data = data.clone();
    match change {
        Change::Put { at: path, value } => match (at(&mut data, &path[..path.len() - 1]), path.last().unwrap()) {
            (Value::Map(map), Step::Key(key)) => {
                map.insert(key.clone(), value.clone());
            }
            (Value::List(items), Step::Index(n)) => items[*n] = value.clone(),
            _ => panic!(),
        },
        Change::Append { at: path, value } => match at(&mut data, path) {
            Value::List(items) => items.push(value.clone()),
            _ => panic!(),
        },
        Change::Remove { at: path } => match (at(&mut data, &path[..path.len() - 1]), path.last().unwrap()) {
            (Value::Map(map), Step::Key(key)) => {
                map.shift_remove(key).unwrap();
            }
            (Value::List(items), Step::Index(n)) => {
                items.remove(*n);
            }
            _ => panic!(),
        },
        Change::RenameKey { at: path, name } => {
            let (Value::Map(map), Step::Key(old)) = (at(&mut data, &path[..path.len() - 1]), path.last().unwrap()) else { panic!() };
            *map = std::mem::take(map).into_iter().map(|(k, v)| (if k == *old { name.clone() } else { k }, v)).collect::<IndexMap<_, _>>();
        }
    }
    data
}

/// Another value of the same type. Not for a map or list.
fn other(value: &Value) -> Option<Value> {
    Some(match value {
        Value::Bool(b) => Value::Bool(!b),
        Value::Int(_) => Value::Int(987_654_321),
        Value::Dec(_) => Value::Dec(Decimal::from_str_exact("98765.4321").unwrap()),
        Value::Text(_) => Value::Text(NEW.into()),
        _ => return None,
    })
}

/// Every path of the data below the root, with its value.
fn paths(data: &Value) -> Vec<(Vec<Step>, &Value)> {
    let mut out: Vec<(Vec<Step>, &Value)> = vec![(Vec::new(), data)];
    let mut n = 0;
    while n < out.len() {
        let (path, value) = out[n].clone();
        let deeper = |step: Step| path.iter().cloned().chain([step]).collect::<Vec<_>>();
        match value {
            Value::Map(map) => out.extend(map.iter().map(|(key, value)| (deeper(key.as_str().into()), value))),
            Value::List(items) => out.extend(items.iter().enumerate().map(|(n, value)| (deeper(n.into()), value))),
            _ => {}
        }
        n += 1;
    }
    out
}

/// Every single change that the tests do with a file: each value, each key, each map, each list.
fn all_changes(data: &Value) -> Vec<Change> {
    let mut out = Vec::new();
    let top = data.as_map().map_or(0, |map| map.len());
    for (path, value) in paths(data) {
        if let Some(value) = other(value) {
            out.push(Change::Put { at: path.clone(), value });
        }
        if value.is_map() {
            out.push(Change::Put { at: path.iter().cloned().chain([NEW.into()]).collect(), value: NEW.into() });
        }
        if value.as_list().is_some() {
            out.push(Change::Append { at: path.clone(), value: NEW.into() });
        }
        if path.len() > 1 || path.len() == 1 && top > 1 {
            out.push(Change::Remove { at: path.clone() });
        }
        if let Some(Step::Key(_)) = path.last() {
            out.push(Change::RenameKey { at: path, name: NEW.into() });
        }
    }
    out
}

// ---------------------------------------------------------------- only the intended bytes

/// If `long` is `short` with one more piece in one place: the piece. Several places can fit; `want` chooses.
fn one_piece(short: &str, long: &str, want: impl Fn(&str) -> bool) -> bool {
    let Some(extra) = long.len().checked_sub(short.len()) else { return false };
    let (s, l) = (short.as_bytes(), long.as_bytes());
    let same_start = s.iter().zip(l).take_while(|(a, b)| a == b).count();
    let same_end = s.iter().rev().zip(l.iter().rev()).take_while(|(a, b)| a == b).count();
    (short.len().saturating_sub(same_end)..=same_start).any(|at| long.get(at..at + extra).is_some_and(&want))
}

/// `after` is `before` with exactly one word replaced by `new`. Gives back the old word.
fn one_word<'a>(before: &'a str, after: &str, new: &str) -> Option<&'a str> {
    after.match_indices(new).find_map(|(at, _)| {
        let end = before.len().checked_sub(after.len() - at - new.len())?;
        (before.get(..at)? == &after[..at] && before.get(end..)? == &after[at + new.len()..]).then(|| before.get(at..end)).flatten()
    })
}

/// What the change may do to the bytes of the text, checked without the editor's own words.
fn only_the_intended(before: &str, data: &Value, change: &Change, edited: &Edited) -> Result<(), String> {
    let after = edited.text.as_str();
    let (read, _) = load(after).map_err(|e| format!("not readable: {e}"))?;
    if !same(&read, &changed(data, change)) {
        return Err("other data".into());
    }
    // Every comment is still there or was named.
    let mut all = comments_in(after);
    all.extend(edited.comments_gone.iter().map(|(_, words)| words.clone()));
    let mut wanted = comments_in(before);
    all.sort();
    wanted.sort();
    if all != wanted {
        return Err(format!("comments {all:?}, wanted {wanted:?}"));
    }
    let lines = lines_of(before);
    for (line, words) in &edited.comments_gone {
        if !lines[line - 1].ends_with(words.as_str()) {
            return Err(format!("the comment {words:?} is not on line {line}"));
        }
    }
    for line in &edited.comments_left {
        if !lines[line - 1].trim_start().starts_with('#') {
            return Err(format!("line {line} is no comment line"));
        }
    }
    let is = |ok: bool, why: &str| if ok { Ok(()) } else { Err(why.to_string()) };
    let word_is = |new: &str, reads: &dyn Fn(&str) -> bool| {
        let old = one_word(before, after, new).ok_or("more than one word changed")?;
        is(old.trim() == old && comments_in(old).is_empty() && reads(old), &format!("the word that went is {old:?}"))
    };
    match change {
        Change::Put { at: path, value } if path.last() != Some(&NEW.into()) => {
            let old = at(&mut data.clone(), path).clone();
            let new = match value {
                Value::Text(text) => ["\"", "'", ""].iter().map(|q| format!("{q}{text}{q}")).find(|t| after.contains(t.as_str())).unwrap(),
                Value::Dec(d) => d.to_string(),
                Value::Int(n) => n.to_string(),
                value => value.show().to_lowercase(),
            };
            word_is(&new, &|word| load(&format!("v: {word}\n")).is_ok_and(|(read, _)| same(read.get("v").unwrap(), &old)))
        }
        Change::RenameKey { at: path, name } => {
            let new = ["\"", "'", ""].iter().map(|q| format!("{q}{name}{q}")).find(|t| after.contains(t.as_str())).unwrap();
            word_is(&new, &|word| load(&format!("{word}: 1\n")).is_ok_and(|(read, _)| read.as_map().unwrap().get_index(0).unwrap().0 == &path.last().unwrap().to_string()))
        }
        Change::Remove { at: path } => {
            let siblings = match at(&mut data.clone(), &path[..path.len() - 1]) {
                Value::Map(map) => map.len(),
                Value::List(items) => items.len(),
                _ => 0,
            };
            // The piece that went has no empty line and no comment line at its edges, if it is made of lines.
            let piece = |piece: &str| {
                let lines = lines_of(piece.trim_start_matches(['\n', '\r']));
                let blank = |line: Option<&String>| line.is_none_or(|line| line.trim().is_empty() || line.trim().starts_with('#'));
                !blank(lines.first()) && (!blank(lines.last()) || lines.len() == 2 && lines[1].trim().is_empty())
            };
            if one_piece(after, before, piece) {
                return Ok(());
            }
            let closed = [" {}", " []", "{}", "[]"]
                .iter()
                .any(|empty| after.match_indices(empty).any(|(at, _)| one_piece(&format!("{}{}", &after[..at], &after[at + empty.len()..]), before, piece)));
            is(siblings == 1 && closed, "more than one piece went")
        }
        Change::Put { .. } | Change::Append { .. } => {
            if after.matches(NEW).count() == 0 {
                return Err("nothing new".into());
            }
            if one_piece(before, after, |piece| piece.contains(NEW)) {
                return Ok(());
            }
            // One new line, and beside it only a comma for the entry before, or `{}` that became a block.
            let start = after.find(NEW).map(|at| after[..at].rfind(['\n', '\r']).map_or(0, |n| n + 1)).unwrap();
            let end = after[start..].find(['\n', '\r']).map_or(after.len(), |n| start + n);
            let line_end = if after[end..].starts_with("\r\n") { 2 } else { 1 };
            let rest = if end < after.len() {
                format!("{}{}", &after[..start], &after[end + line_end..])
            } else {
                let cut = &after[..start];
                cut.strip_suffix("\r\n").unwrap_or_else(|| &cut[..start - 1]).to_string()
            };
            is(one_piece(before, &rest, |piece| piece == ",") || one_piece(&rest, before, |piece| matches!(piece, " {}" | " []")), "more than a new line was added")
        }
    }
}

type EditFn = dyn Fn(&str, &[&str], &[Change]) -> Result<Edited, Refused> + Sync;

/// Do every change of `all_changes` with a text. Gives the failures.
fn try_all(name: &str, text: &str, edit: &EditFn) -> (usize, Vec<String>) {
    let (data, _) = load(text).unwrap();
    let changes = all_changes(&data);
    let failed = changes
        .iter()
        .filter_map(|change| {
            let answer = match edit(text, &ORDER, std::slice::from_ref(change)) {
                Err(refused) => Err(format!("refused at line {}: {}", refused.line, refused.why)),
                Ok(edited) => {
                    only_the_intended(text, &data, change, &edited).map_err(|why| format!("{why}\n{}", edited.text)).and_then(|()| match take_back(&edited.text, &edited.splices) {
                        Ok(back) if back == text => Ok(()),
                        other => Err(format!("taken back: {other:?}")),
                    })
                }
            };
            answer.err().map(|why| format!("{name}: {change:?}: {why}"))
        })
        .collect();
    (changes.len(), failed)
}

/// Several files at the same time, because there are many changes.
fn in_parallel<T: Sync>(work: &[T], one: impl Fn(&T) -> (usize, Vec<String>) + Sync) -> usize {
    let (next, count) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let failed: Vec<String> = std::thread::scope(|scope| {
        let run = || {
            let mut failed = Vec::new();
            while let Some(work) = work.get(next.fetch_add(1, Ordering::Relaxed)) {
                let (n, more) = one(work);
                count.fetch_add(n, Ordering::Relaxed);
                failed.extend(more);
            }
            failed
        };
        let threads: Vec<_> = (0..4).map(|_| scope.spawn(run)).collect();
        threads.into_iter().flat_map(|thread| thread.join().unwrap()).collect()
    });
    let count = count.into_inner();
    assert!(failed.is_empty(), "{} of {count} changes failed. The first ones:\n{}", failed.len(), failed[..failed.len().min(12)].join("\n\n"));
    count
}

#[test]
fn every_change_of_every_project_in_every_form() {
    let files = projects();
    let work: Vec<(&File, &str)> = files.iter().flat_map(|file| FORMS.map(|form| (file, form))).collect();
    let count = in_parallel(&work, |(file, name)| try_all(&format!("{} ({name})", file.name), &form(&file.text, name), &edit));
    println!("{count} changes in {} files, {} forms", files.len(), FORMS.len());
    assert!(count > 10_000);
}

#[test]
fn every_change_of_every_small_example() {
    let files: Vec<File> = yaml_files("examples/broken");
    assert!(files.len() > 100);
    let work: Vec<(&File, &str)> = files.iter().flat_map(|file| ["as it is", "all of them"].map(|form| (file, form))).collect();
    let count = in_parallel(&work, |(file, name)| try_all(&format!("{} ({name})", file.name), &form(&file.text, name), &edit));
    println!("{count} changes in {} files", files.len());
}

#[test]
fn every_change_of_every_file_of_the_library() {
    let files = yaml_files("library");
    assert!(files.len() > 40);
    let count = in_parallel(&files, |file| try_all(&file.name, &file.text, &edit));
    println!("{count} changes in {} files", files.len());
}

// ---------------------------------------------------------------- chains

/// A text that is hard to write.
const HARD: [&str; 14] = ["x", "yes", "010", "a, b", "a: b", "# c", "it's", "\"", "{}", "a #b", "", "é 中", "two\nlines", " "];

fn random_change(data: &Value, random: &mut Random) -> Change {
    let all = paths(data);
    loop {
        let (path, value) = random.one(&all);
        let fresh = random.next();
        let new = match random.below(4) {
            0 => Value::Int(i128::from(fresh % 1000)),
            1 => Value::List(vec![(*random.one(&HARD)).into(), true.into()]),
            2 => Value::Map([("k".to_string(), (*random.one(&HARD)).into()), ((*random.one(&HARD)).to_string(), Value::Int(1))].into_iter().collect()),
            _ => (*random.one(&HARD)).into(),
        };
        let name = format!("{}{}", random.one(&HARD), fresh % 1000);
        match (random.below(5), value) {
            (0, Value::Bool(_) | Value::Int(_) | Value::Dec(_) | Value::Text(_)) => return Change::Put { at: path.clone(), value: new },
            (1, Value::Map(map)) if !map.contains_key(&name) => return Change::Put { at: path.iter().cloned().chain([Step::Key(name)]).collect(), value: new },
            (2, Value::List(_)) => return Change::Append { at: path.clone(), value: new },
            // The last entries of a file stay, so that a chain does not end early.
            (3, _) if path.len() > 1 => return Change::Remove { at: path.clone() },
            (4, _) if matches!(path.last(), Some(Step::Key(_))) && all.iter().all(|(other, _)| other.last() != Some(&Step::Key(name.clone()))) => {
                return Change::RenameKey { at: path.clone(), name };
            }
            _ => {}
        }
    }
}

const CHAINS: usize = 1000;
const LENGTH: usize = 20;

/// Run one chain. Gives the first text, the last text, all splices in one list, and the refusals.
fn chain(files: &[File], seed: u64) -> (String, String, Vec<Splice>, Vec<String>) {
    let mut random = Random(seed);
    let first = form(&random.one(files).text, random.one(&FORMS));
    let (mut text, mut splices, mut refused) = (first.clone(), Vec::new(), Vec::new());
    for _ in 0..LENGTH {
        let (data, _) = load(&text).unwrap();
        let change = random_change(&data, &mut random);
        match edit(&text, &ORDER, std::slice::from_ref(&change)) {
            Ok(edited) => {
                let (read, _) = load(&edited.text).unwrap();
                if !matches!(change, Change::Put { ref at, .. } if at.len() == 1) {
                    assert!(same(&read, &changed(&data, &change)), "seed {seed}: {change:?}");
                }
                let mut comments = comments_in(&edited.text).len() + edited.comments_gone.len();
                // A new text in quotes can hold a line that looks like a comment to this file's own rule.
                comments = comments.min(comments_in(&text).len());
                assert_eq!(comments, comments_in(&text).len(), "seed {seed}: {change:?}");
                text = edited.text;
                splices.extend(edited.splices);
            }
            Err(why) => refused.push(format!("seed {seed}: {change:?}: line {}: {}", why.line, why.why)),
        }
    }
    (first, text, splices, refused)
}

#[test]
fn chains_of_random_changes_go_back_byte_for_byte() {
    let files = projects();
    let seeds: Vec<u64> = (0..CHAINS as u64).map(|n| 0x4d32_0000 + n).collect();
    let refusals = AtomicUsize::new(0);
    in_parallel(&seeds, |seed| {
        let (first, last, splices, refused) = chain(&files, *seed);
        refusals.fetch_add(refused.len(), Ordering::Relaxed);
        let mut failed = refused;
        match take_back(&last, &splices) {
            Ok(back) if back == first => {}
            Ok(_) => failed.push(format!("seed {seed}: another text came back")),
            Err(why) => failed.push(format!("seed {seed}: not taken back: {}", why.why)),
        }
        // And all done again.
        let mut again = first;
        for s in &splices {
            assert_eq!(&again[s.at..s.at + s.old.len()], s.old);
            again.replace_range(s.at..s.at + s.old.len(), &s.new);
        }
        assert_eq!(again, last, "seed {seed}");
        (LENGTH, failed)
    });
}

// ---------------------------------------------------------------- damaged and hostile input

/// Cut, double or replace something at a random place, on a letter border.
fn damage(text: &str, random: &mut Random) -> String {
    const PIECES: [&str; 24] =
        ["\"", "'", "#", " #", ": ", "- ", "? ", "[", "]", "{", "}", ",", "|", ">-", "\n", "\r", "\t", "é", "🤖", "  ", "{}", "a: |\n  x\n", "\n# c\n", "---\n"];
    let mut text = text.to_string();
    for _ in 0..1 + random.below(3) {
        let border = |random: &mut Random, text: &str| (0..=random.below(text.len() + 1)).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(0);
        let (a, b) = (border(random, &text), border(random, &text));
        let (from, to) = (a.min(b), a.max(b).min(a.min(b) + 12));
        let to = (from..=to).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(from);
        match random.below(3) {
            0 => text.replace_range(from..to, ""),
            1 => text.insert_str(from, random.one(&PIECES)),
            _ => text.replace_range(from..to, random.one(&PIECES)),
        }
    }
    text
}

#[test]
fn damaged_files_never_break_the_editor() {
    let mut files = yaml_files("examples");
    files.extend(yaml_files("app/samples"));
    files.extend(yaml_files("library"));
    let numbered: Vec<(usize, &File)> = files.iter().enumerate().collect();
    let readable = AtomicUsize::new(0);
    let count = in_parallel(&numbered, |(n, file)| {
        let mut random = Random(0xda0a_0000 + *n as u64);
        let mut failed = Vec::new();
        for _ in 0..60 {
            let text = damage(&file.text, &mut random);
            let data = load(&text).map(|(data, _)| data);
            let change = match &data {
                Ok(data @ Value::Map(map)) if !map.is_empty() => random_change(data, &mut random),
                _ => Change::Put { at: vec!["a".into(), 3.into()], value: 1.into() },
            };
            let answer = catch_unwind(AssertUnwindSafe(|| edit(&text, &ORDER, std::slice::from_ref(&change)).map(|edited| (take_back(&edited.text, &edited.splices), edited))));
            match (answer, data) {
                (Err(_), _) => failed.push(format!("{}: a panic with {change:?} in\n{text}", file.name)),
                (Ok(Err(refused)), Err(_)) if refused.code == Code::Unreadable => {}
                (Ok(Ok(_)), Err(_)) => failed.push(format!("{}: an unreadable text was changed", file.name)),
                (Ok(Ok((Ok(back), _))), Ok(_)) if back == text => {
                    readable.fetch_add(1, Ordering::Relaxed);
                }
                (Ok(Err(refused)), Ok(_)) if refused.code != Code::Unreadable => {}
                (Ok(other), _) => failed.push(format!("{}: {change:?}: {other:?}", file.name)),
            }
        }
        (60, failed)
    });
    let changed = readable.into_inner();
    println!("{count} damaged texts, {changed} of them were changed and taken back");
    assert!(changed > count / 10);
}

#[test]
fn hostile_splices_are_refused() {
    let text = "a: é\n";
    let splice = |at: usize, new: &str| Splice { at, old: "x".into(), new: new.into() };
    for (at, new) in [(0, "b"), (4, ""), (4, "\u{a9}"), (6, "\n\n"), (7, "a"), (usize::MAX, ""), (usize::MAX, "a"), (usize::MAX - 1, "aaa")] {
        assert_eq!(take_back(text, &[splice(at, new)]).unwrap_err().code, Code::CannotEditHere, "{at} {new:?}");
    }
    assert_eq!(take_back(text, &[splice(3, "é")]).unwrap(), "a: x\n");
    assert_eq!(take_back(text, &[]).unwrap(), text);
}

#[test]
fn the_fingerprint_has_its_form() {
    // The published test value of SHA-256 for "abc" (FIPS 180-2, appendix B.1).
    assert_eq!(fingerprint(b"abc"), "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}

/// Times depend on what else the PC does, so this does not run in the ordinary test run. On a quiet PC:
/// `cargo test --release -p mm-format --test edit_files -- --ignored --nocapture one_change`
#[test]
#[ignore = "measures time: run it in a release build on a quiet PC"]
fn one_change_in_a_file_of_one_mebibyte() {
    let mut text = String::from("format: 1\ncomponents:\n");
    let mut n = 0;
    while text.len() < 1 << 20 {
        text += &format!("  part{n}: {{ type: lib/gps-receiver, body: robot, at: [0.1m, 0m, 0.5m], label: \"Nr. {n}\" }}  # é\n");
        n += 1;
    }
    let last = |key: &str| vec!["components".into(), format!("part{}", n - 1).as_str().into(), key.into()];
    for change in [Change::Put { at: last("body"), value: "x".into() }, Change::Remove { at: last("at") }, Change::Put { at: last("new"), value: "x".into() }] {
        // The best of five: other programs on the PC must not decide.
        let best = |work: &dyn Fn()| {
            let times = (0..5).map(|_| {
                let start = std::time::Instant::now();
                work();
                start.elapsed()
            });
            times.min().unwrap()
        };
        let edited = edit(&text, &ORDER, std::slice::from_ref(&change)).unwrap();
        let took = best(&|| drop(edit(&text, &ORDER, std::slice::from_ref(&change)).unwrap()));
        println!("{} bytes, {n} parts: {took:?}, of this two times reading {:?}", text.len(), best(&|| drop(load(&text).unwrap())));
        assert_eq!(take_back(&edited.text, &edited.splices).unwrap(), text);
        // The limit counts for the build that users get.
        assert!(cfg!(debug_assertions) || took.as_millis() < 500, "{took:?}");
    }
}

// ---------------------------------------------------------------- controls: false editors that these tests must find

/// An editor that writes the whole file new from its data. The data is right, and everything else is lost.
fn writes_the_whole_file(text: &str, _: &[&str], changes: &[Change]) -> Result<Edited, Refused> {
    let (data, _) = load(text).unwrap();
    let data = changes.iter().fold(data, |data, change| changed(&data, change));
    // Every value in one line, with every text in quotes.
    fn written(value: &Value) -> String {
        match value {
            Value::Text(text) => format!("{text:?}"),
            Value::Map(map) => format!("{{ {} }}", map.iter().map(|(k, v)| format!("{k:?}: {}", written(v))).collect::<Vec<_>>().join(", ")),
            Value::List(items) => format!("[{}]", items.iter().map(written).collect::<Vec<_>>().join(", ")),
            Value::Dec(d) => d.to_string(),
            Value::Int(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
        }
    }
    let new: String = data.as_map().unwrap().iter().map(|(key, value)| format!("{key}: {}\n", written(value))).collect();
    Ok(Edited { splices: vec![Splice { at: 0, old: text.into(), new: new.clone() }], text: new, comments_gone: Vec::new(), comments_left: Vec::new() })
}

#[test]
fn control_an_editor_that_writes_the_whole_file_is_found() {
    for file in projects() {
        let (count, failed) = try_all(&file.name, &file.text, &writes_the_whole_file);
        assert!(failed.len() > count / 2, "{}: only {} of {count} were found", file.name, failed.len());
        assert!(!failed.iter().any(|why| why.contains("other data")), "the data is right, so only the bytes can show it");
    }
}

#[test]
fn control_taking_back_from_the_first_splice_is_found() {
    let files = projects();
    let wrong = |text: &str, splices: &[Splice]| -> Option<String> {
        let mut text = text.to_string();
        for s in splices {
            text.get(s.at..s.at + s.new.len()).filter(|t| *t == s.new)?;
            text.replace_range(s.at..s.at + s.new.len(), &s.old);
        }
        Some(text)
    };
    let found = (0..50).filter(|n| {
        let (first, last, splices, _) = chain(&files, 0x4d32_0000 + n);
        wrong(&last, &splices) != Some(first)
    });
    assert!(found.count() > 45);
}

#[test]
fn control_a_text_that_was_changed_outside_is_not_taken_back() {
    let text = "a: 1\nb: 2\n";
    let edited = edit(text, &[], &[Change::Put { at: vec!["b".into()], value: 3.into() }]).unwrap();
    let outside = edited.text.replace("a: 1", "a: 10");
    assert!(take_back(&outside, &edited.splices).is_err());
    // Without the comparison with `new`, the wrong place would be written over.
    let s = &edited.splices[0];
    let mut careless = outside.clone();
    careless.replace_range(s.at..s.at + s.new.len(), &s.old);
    assert_ne!(careless, "a: 10\nb: 2\n");
}
