//! Changing a few places of a text, and nothing else.
//!
//! This is the interface of the text layer (design of milestone 2, part 2). It is the seam between
//! the layer of meaning (`mm-check`), which decides what must change in the data, and the text, of
//! which it knows nothing. The cases in `tests/data/edit` say what it must do.
//!
//! How it works: each change is done on the data in memory and on the text. Then the text is read again
//! with the strict reader and must hold exactly the data. What was taken from the text is checked once more
//! by `guard.rs`, which shares no code with this file. If anything is not as it should be, nothing changes.

use crate::data::{Data, Fault, behind, nested, order_of_work, same, show};
use crate::spans::{Below, Node, find, line_break, line_end, line_start, next_code};
use crate::strict::{Step, Style, load};
use crate::{guard, write};
use mm_types::Value;
use sha2::{Digest, Sha256};

/// One change of the data. A path is a list of steps.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// Replace a value, or make a key. Missing parents are made.
    Put { at: Vec<Step>, value: Value },
    /// One more item at the end of a list.
    Append { at: Vec<Step>, value: Value },
    /// An entry of a map or an item of a list.
    Remove { at: Vec<Step> },
    /// Give a key another name.
    RenameKey { at: Vec<Step>, name: String },
}

impl Change {
    pub(crate) fn path(&self) -> &[Step] {
        match self {
            Change::Put { at, .. } | Change::Append { at, .. } | Change::Remove { at } | Change::RenameKey { at, .. } => at,
        }
    }
}

/// At byte `at`, take away `old` and put `new`. `at` counts in the text as the splice before left it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Splice {
    pub at: usize,
    pub old: String,
    pub new: String,
}

/// The result of [`edit`]. Line numbers count in the text before the edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edited {
    pub text: String,
    pub splices: Vec<Splice>,
    pub comments_gone: Vec<(usize, String)>,
    pub comments_left: Vec<usize>,
}

/// Why nothing was changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub code: Code,
    pub line: usize,
    pub why: String,
}

/// As words: `cannot-edit-here`, `unreadable`, `no-such-place`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    CannotEditHere,
    Unreadable,
    NoSuchPlace,
}

/// Change the text. `order` holds the top-level keys in the order of the schema, for the place of a new one.
///
/// All changes are done, or none. Every index in a path means the list as it was before this call, and so does
/// every key that was there before it.
pub fn edit(text: &str, order: &[&str], changes: &[Change]) -> Result<Edited, Refused> {
    edit_with(text, order, changes, Switches { repair: true, guard: true })
}

/// Undo the splices, from the last to the first. Refuses if the text is not the one that the splices left.
pub fn take_back(text: &str, splices: &[Splice]) -> Result<String, Refused> {
    let mut out = text.to_string();
    for splice in splices.iter().rev() {
        let end = splice.at.checked_add(splice.new.len());
        if end.and_then(|end| out.get(splice.at..end)) != Some(splice.new.as_str()) {
            let mut at = splice.at.min(out.len());
            while !out.is_char_boundary(at) {
                at -= 1;
            }
            return Err(Refused { code: Code::CannotEditHere, line: line_of(&out, at), why: "the text is not the one that this step left, so the step cannot be undone".into() });
        }
        out.replace_range(splice.at..splice.at + splice.new.len(), &splice.old);
    }
    Ok(out)
}

/// `sha256:` and 64 hex digits.
pub fn fingerprint(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().fold("sha256:".to_string(), |out, byte| out + &format!("{byte:02x}"))
}

/// Two protections that the tests can switch off, to show that each of them is needed.
#[derive(Clone, Copy)]
struct Switches {
    /// Find the real ends of values. Off: take the ends of the parser.
    repair: bool,
    /// Compare each splice with the table of what it may take.
    guard: bool,
}

/// A refusal at a byte of the text as it is now.
struct Stop {
    code: Code,
    at: usize,
    why: String,
}

fn stop<T>(at: usize, why: impl Into<String>) -> Result<T, Stop> {
    Err(Stop { code: Code::CannotEditHere, at, why: why.into() })
}

/// The splices of one change, and what they do to comments. Places count in the text before this change.
#[derive(Default)]
struct Work {
    splices: Vec<Splice>,
    gone: Vec<(usize, String)>,
    left: Vec<usize>,
}

impl Work {
    fn splice(mut self, at: usize, old: &str, new: impl Into<String>) -> Work {
        let new = new.into();
        if old != new {
            self.splices.push(Splice { at, old: old.to_string(), new });
        }
        self
    }
}

fn line_of(text: &str, at: usize) -> usize {
    let bytes = &text.as_bytes()[..at];
    1 + (0..at).filter(|n| bytes[*n] == b'\n' || bytes[*n] == b'\r' && text.as_bytes().get(n + 1) != Some(&b'\n')).count()
}

/// Where a byte of the text stood before the splices were done.
fn before_splices(splices: &[Splice], at: usize) -> usize {
    splices.iter().rev().fold(at, |at, s| {
        if at < s.at {
            at
        } else if at >= s.at + s.new.len() {
            at - s.new.len() + s.old.len()
        } else {
            s.at
        }
    })
}

fn edit_with(text: &str, order: &[&str], changes: &[Change], switches: Switches) -> Result<Edited, Refused> {
    let (before, mut lines) = load(text).map_err(|e| Refused { code: Code::Unreadable, line: e.line, why: e.message })?;
    let mut data = Data::new(&before, lines.in_block_style());
    let mut out = Edited { text: text.to_string(), splices: Vec::new(), comments_gone: Vec::new(), comments_left: Vec::new() };
    for n in order_of_work(changes) {
        // The lines are asked for again, because a refusal is rare and a second copy of them is large.
        let refuse = |(code, why): Fault| Refused { code, line: load(text).map_or(1, |(_, lines)| lines.nearest(changes[n].path())), why };
        let root =
            find(&out.text, lines, switches.repair).ok_or_else(|| refuse((Code::CannotEditHere, "this file is written in a form that MechMesh can read but not change".into())))?;
        // Before anything is cut out of the text: a wrong place must end in a refusal, not in a panic.
        if !root.fits(&out.text) {
            return Err(refuse((
                Code::CannotEditHere,
                format!("MechMesh cannot change {} here without the risk of changing more: the places of its parts do not fit the text", show(changes[n].path())),
            )));
        }
        let change = data.apply(&changes[n], order).map_err(refuse)?;
        let here = |at: usize| line_of(text, before_splices(&out.splices, at));
        let work = Doc { text: &out.text, root: &root }.change(&change, order).map_err(|s| Refused { code: s.code, line: here(s.at), why: s.why })?;
        let unsure = |why: &str| refuse((Code::CannotEditHere, format!("MechMesh cannot change {} here without the risk of changing more: {why}", show(changes[n].path()))));
        let comments: Vec<&str> = work.gone.iter().map(|(_, comment)| comment.as_str()).collect();
        if switches.guard {
            guard::check(&out.text, &change, &work.splices, &comments).map_err(|why| unsure(&why))?;
        }
        out.comments_gone.extend(work.gone.iter().map(|(at, comment)| (here(*at), comment.clone())));
        out.comments_left.extend(work.left.iter().map(|at| here(*at)));
        for splice in &work.splices {
            out.text.replace_range(splice.at..splice.at + splice.old.len(), &splice.new);
        }
        out.splices.extend(work.splices);
        let (read, new_lines) = load(&out.text).map_err(|e| unsure(&format!("the result could not be read ({})", e.message)))?;
        if !same(&read, &data.now) {
            return Err(unsure("the result would hold something else"));
        }
        lines = new_lines;
    }
    // A comment that was left above one removed line can go with another removal of the same call.
    out.comments_gone.sort_unstable();
    out.comments_left.sort_unstable();
    out.comments_left.dedup();
    let gone: Vec<usize> = out.comments_gone.iter().map(|(line, _)| *line).collect();
    out.comments_left.retain(|line| !gone.contains(line));
    Ok(out)
}

/// The text as it is before one change, with the places in it.
struct Doc<'a> {
    text: &'a str,
    root: &'a Node,
}

/// A thing on the way down to a path.
struct Found<'a> {
    /// The path from the root, the root first and the thing itself last.
    nodes: Vec<&'a Node>,
    /// The number of the thing in the map or list above it.
    index: usize,
}

impl<'a> Doc<'a> {
    fn change(&self, change: &Change, order: &[&str]) -> Result<Work, Stop> {
        match change {
            Change::Put { at, value } => self.put(at, value, order),
            Change::Append { at, value } => {
                let (found, _) = self.descend(at)?;
                let depth = found.nodes.len();
                self.add(found.nodes[depth - 1], depth == 2, None, value)
            }
            Change::Remove { at } => self.remove(&self.walk(at)?),
            Change::RenameKey { at, name } => {
                let found = self.walk(at)?;
                let above = found.nodes[found.nodes.len() - 2];
                let Some(key) = found.nodes.last().and_then(|node| node.key.as_ref()) else { return stop(above.head, "only a key can be renamed") };
                let new = write::key(name, key.style, above.style != Style::Block);
                Ok(Work::default().splice(key.at.start, &self.text[key.at.clone()], new))
            }
        }
    }

    /// Go down as far as the path is there. Gives the nodes and the number of steps that were done.
    fn descend(&self, path: &[Step]) -> Result<(Found<'a>, usize), Stop> {
        let mut found = Found { nodes: vec![self.root], index: 0 };
        let mut here = self.root;
        for (n, step) in path.iter().enumerate() {
            let index = match (&here.below, step) {
                (Below::Keys(keys), Step::Key(key)) => keys.get_index_of(key),
                (Below::Items(items), Step::Index(n)) => (*n < items.len()).then_some(*n),
                _ => None,
            };
            let Some(node) = index.and_then(|index| here.below.nth(index)) else { return Ok((found, n)) };
            if node.key.as_ref().is_some_and(|key| key.question) {
                return stop(node.head, "a key that is written as \"? name\" can only be changed by hand");
            }
            here = node;
            found.nodes.push(node);
            found.index = index.unwrap_or(0);
        }
        Ok((found, path.len()))
    }

    /// The thing at this path. The data has it, so the text has it too.
    fn walk(&self, path: &[Step]) -> Result<Found<'a>, Stop> {
        let (found, steps) = self.descend(path)?;
        if steps < path.len() || path.is_empty() {
            let at = found.nodes[found.nodes.len() - 1].head;
            return Err(Stop { code: Code::NoSuchPlace, at, why: format!("{} is not there", show(path)) });
        }
        Ok(found)
    }

    fn put(&self, path: &[Step], value: &Value, order: &[&str]) -> Result<Work, Stop> {
        let (found, steps) = self.descend(path)?;
        let node = found.nodes[found.nodes.len() - 1];
        if steps == path.len() {
            let above = found.nodes[found.nodes.len() - 2];
            return self.replace(node, value, above.style != Style::Block);
        }
        let (Step::Key(name), Some(value)) = (&path[steps], nested(&path[steps + 1..], value)) else {
            return Err(Stop { code: Code::NoSuchPlace, at: node.head, why: format!("{} is not there", show(path)) });
        };
        if steps == 0 && node.style == Style::Block {
            return self.add_top_level(name, &value, order);
        }
        self.add(node, steps == 1, Some(name), &value)
    }

    fn replace(&self, node: &Node, value: &Value, in_brackets: bool) -> Result<Work, Stop> {
        match node.style {
            Style::Block | Style::Pair | Style::BlockText => return stop(node.value.start, "this value stands on several lines and can only be replaced by hand"),
            Style::Brackets if !self.comments(node, node.value.clone()).is_empty() => return stop(node.value.start, "there is a comment inside this value, and it would get lost"),
            _ => {}
        }
        Ok(Work::default().splice(node.value.start, &self.text[node.value.clone()], write::value(value, node.style, in_brackets)))
    }

    // ------------------------------------------------------------ adding

    /// One more entry (`name` and `value`) or item (`value`) in a map or list that is there.
    fn add(&self, node: &Node, top_level: bool, name: Option<&str>, value: &Value) -> Result<Work, Stop> {
        let entry = |in_brackets: bool| match name {
            Some(name) => write::entry(name, value, in_brackets),
            None => write::value(value, Style::Plain, in_brackets),
        };
        match node.style {
            Style::Block => {
                let count = node.below.len();
                let (Some(first), Some(last)) = (node.below.nth(0), node.below.nth(count.wrapping_sub(1))) else { return stop(node.head, "an empty block") };
                let mut line = " ".repeat(self.column(first.head));
                if name.is_none() {
                    // The dash, and the spaces behind it as in the item before.
                    let spaces = self.text[last.after_mark..].bytes().take_while(|b| *b == b' ').count();
                    let on_this_line = last.value.start <= line_end(self.text, last.head);
                    line += &format!("-{}", " ".repeat(if on_this_line { spaces.max(1) } else { 1 }));
                }
                Ok(self.new_lines(Work::default(), last.value.end, 0, &[line + &entry(false)]))
            }
            Style::Brackets if node.below.len() == 0 && top_level && self.becomes_a_block(node) => {
                let from = node.after_mark;
                let old = &self.text[from..node.value.end];
                let dash = if name.is_none() { "- " } else { "" };
                let line = format!("{}{dash}{}", " ".repeat(self.column(node.head) + 2), entry(false));
                Ok(self.new_lines(Work::default().splice(from, old, ""), node.value.end, old.len(), &[line]))
            }
            Style::Brackets => Ok(self.add_in_brackets(node, &entry(true), name.is_some())),
            _ => stop(node.head, "nothing can be added here"),
        }
    }

    /// `key: {}` or `key: []` on one line, at the top level of a file without brackets.
    fn becomes_a_block(&self, node: &Node) -> bool {
        let spaces = |range: std::ops::Range<usize>| self.text[range].bytes().all(|b| b == b' ');
        self.root.style == Style::Block && spaces(node.after_mark..node.value.start) && spaces(node.value.start + 1..node.value.end - 1)
    }

    fn add_in_brackets(&self, node: &Node, entry: &str, map: bool) -> Work {
        let (open, close) = (node.value.start, node.value.end - 1);
        let has_line_end = |from: usize| self.text[from..close].contains(['\n', '\r']);
        let work = Work::default();
        let Some(last) = node.below.len().checked_sub(1).and_then(|n| node.below.nth(n)) else {
            let close_line = line_start(self.text, close);
            if close_line > open && self.text[close_line..close].trim().is_empty() {
                // The bracket closes on a line of its own: the entry gets a line too, before this one.
                let above = self.line_above(close_line);
                return self.new_lines(work, above, 0, &[format!("{}  {entry}", &self.text[close_line..close])]);
            }
            let inside = &self.text[open + 1..close];
            let new = match (map, inside.is_empty()) {
                (true, true) => format!(" {entry} "),
                (false, true) => entry.to_string(),
                (_, false) => format!(" {entry}"),
            };
            return work.splice(open + 1, "", new);
        };
        let end = last.value.end;
        let comma = Some(next_code(self.text, end, false)).filter(|at| self.text.as_bytes()[*at] == b',');
        let anchor = comma.map_or(end, |at| at + 1);
        if !has_line_end(anchor) {
            return match comma {
                Some(_) => work.splice(anchor, "", format!(" {entry},")),
                None => work.splice(end, "", format!(", {entry}")),
            };
        }
        // The bracket closes on a later line, so the new entry gets a line of its own.
        let last_line = line_start(self.text, last.head);
        let indent = |line: usize| self.text[line..].bytes().take_while(|b| *b == b' ').count();
        let spaces = if last_line > open { indent(last_line) } else { indent(line_start(self.text, open)) + 2 };
        let line = " ".repeat(spaces) + entry;
        match comma {
            Some(_) => self.new_lines(work, anchor, 0, &[line + ","]),
            None => {
                let mut work = work.splice(end, "", ",");
                work = self.new_lines(work, anchor, 0, &[line]);
                work.splices[1].at += 1;
                work
            }
        }
    }

    fn add_top_level(&self, name: &str, value: &Value, order: &[&str]) -> Result<Work, Stop> {
        let Below::Keys(keys) = &self.root.below else { return stop(self.root.head, "this file is a list") };
        let names: mm_types::Map = keys.keys().map(|key| (key.clone(), Value::Bool(true))).collect();
        let Some(first) = self.root.below.nth(0) else { return stop(self.root.head, "an empty file") };
        let indent = " ".repeat(self.column(first.head));
        let head = format!("{indent}{}:", write::key(name, Style::Plain, false));
        let mut lines: Vec<String> = match value {
            Value::Map(map) if !map.is_empty() => {
                let entries = map.iter().map(|(name, value)| format!("{indent}  {}", write::entry(name, value, false)));
                [head].into_iter().chain(entries).collect()
            }
            Value::List(items) if !items.is_empty() => {
                let items = items.iter().map(|item| format!("{indent}  - {}", write::value(item, Style::Plain, false)));
                [head].into_iter().chain(items).collect()
            }
            value => vec![format!("{head} {}", write::value(value, Style::Plain, false))],
        };
        let Some(before) = behind(&names, order, name) else {
            // The first of all keys. It gets the line end of the line behind it.
            let at = line_start(self.text, first.head);
            let end = match line_break(self.text, line_end(self.text, at)) {
                "" => "\n",
                end => end,
            };
            lines.push(String::new());
            return Ok(Work::default().splice(at, "", lines.join(end)));
        };
        let (last, next) = (self.root.below.nth(before), self.root.below.nth(before + 1));
        // Between the two keys at this place, or before the last key if the new one is the last.
        let gap = match (last, next, before.checked_sub(1).and_then(|n| self.root.below.nth(n))) {
            (Some(a), Some(b), _) | (Some(b), None, Some(a)) => self.text.get(line_end(self.text, a.value.end)..b.head).unwrap_or(""),
            _ => "",
        };
        let gap = gap.replace("\r\n", "\n").replace('\r', "\n");
        let between: Vec<&str> = gap.split('\n').skip(1).collect();
        if between.split_last().is_some_and(|(_, lines)| lines.iter().any(|line| line.trim().is_empty())) {
            lines.insert(0, String::new());
        }
        Ok(self.new_lines(Work::default(), last.map_or(0, |node| node.value.end), 0, &lines))
    }

    /// New lines behind the line that holds `after`. `taken` bytes before it were taken away by the splice before.
    fn new_lines(&self, work: Work, after: usize, taken: usize, lines: &[String]) -> Work {
        let at = line_end(self.text, after);
        match line_break(self.text, at) {
            "" => {
                // The last line has no line end, and the new last line gets none either.
                let end = self.line_break_before(at);
                let new: String = lines.iter().map(|line| format!("{end}{line}")).collect();
                work.splice(at - taken, "", new)
            }
            end => {
                let new: String = lines.iter().map(|line| format!("{line}{end}")).collect();
                work.splice(at + end.len() - taken, "", new)
            }
        }
    }

    /// The nearest line end before this place, or `\n` if there is none.
    fn line_break_before(&self, at: usize) -> &'a str {
        let start = line_start(self.text, at);
        match &self.text[self.line_above(start)..start] {
            "" | crate::spans::BOM => "\n",
            end => end,
        }
    }

    /// The end of the line above the line that starts here, before its line end.
    fn line_above(&self, start: usize) -> usize {
        let above = &self.text[..start];
        above.strip_suffix("\r\n").or_else(|| above.strip_suffix(['\n', '\r'])).unwrap_or(above).len()
    }

    /// How many characters stand before this place on its line.
    fn column(&self, at: usize) -> usize {
        self.text[line_start(self.text, at)..at].chars().count()
    }

    // ------------------------------------------------------------ removing

    fn remove(&self, found: &Found) -> Result<Work, Stop> {
        let count = found.nodes.len();
        let (node, above) = (found.nodes[count - 1], found.nodes[count - 2]);
        match above.style {
            Style::Block => self.remove_from_block(node, above, found.index, count == 2),
            Style::Brackets => self.remove_from_brackets(node, above, found.index),
            _ => stop(node.head, "this entry stands inside a list without brackets of its own and can only be removed by hand"),
        }
    }

    /// Take the bytes away, and name the comments that go with them.
    fn take(&self, node: &Node, from: usize, to: usize, new: &str) -> Work {
        let mut work = Work::default().splice(from, &self.text[from..to], new);
        work.gone = self.comments(node, from..to);
        work
    }

    fn remove_from_block(&self, node: &Node, above: &Node, index: usize, top_level: bool) -> Result<Work, Stop> {
        let only = above.below.len() == 1;
        let empty = if above.below.nth(0).is_some_and(|node| node.key.is_some()) { "{}" } else { "[]" };
        if only && top_level {
            return stop(node.head, "this is the only entry of the file");
        }
        let start = line_start(self.text, node.head);
        let before = &self.text[start..node.head];
        let end = line_end(self.text, node.value.end);
        if before.trim().is_empty() {
            // At the top of a file, a comment line can stand before everything.
            let limit = match index.checked_sub(1).and_then(|n| above.below.nth(n)) {
                Some(previous) => previous.value.end,
                None if top_level => 0,
                None => above.after_mark,
            };
            let mut work = self.take_lines(node, start, end);
            work.left = self.comment_lines_above(start, limit);
            return Ok(if only { work.splice(above.after_mark, "", format!(" {empty}")) } else { work });
        }
        if !before.trim_end().ends_with('-') {
            return stop(node.head, "this entry can only be removed by hand");
        }
        if only {
            // `- {}` stays. A comment behind the entry goes with it.
            let to = if self.text[node.value.end..end].trim().is_empty() { node.value.end } else { end };
            return Ok(self.take(node, node.head, to, empty));
        }
        let rest = &self.text[end..];
        let next = end + rest.len() - rest.trim_start().len();
        Ok(self.take(node, node.head, next, ""))
    }

    /// Whole lines with their line end. If the last one has none, the line end before them goes in its place.
    fn take_lines(&self, node: &Node, start: usize, end: usize) -> Work {
        match line_break(self.text, end) {
            "" => self.take(node, self.line_above(start), end, ""),
            line_break => self.take(node, start, end + line_break.len(), ""),
        }
    }

    /// The unbroken comment lines directly above a line, but not above `limit`.
    fn comment_lines_above(&self, mut start: usize, limit: usize) -> Vec<usize> {
        let mut out = Vec::new();
        loop {
            let above = line_start(self.text, self.line_above(start));
            if above >= start || limit > 0 && above <= limit {
                break;
            }
            let line = &self.text[above..start];
            let comment = line.trim_start_matches(' ');
            if !comment.starts_with('#') {
                break;
            }
            out.push(above + line.len() - comment.len());
            start = above;
        }
        out
    }

    fn remove_from_brackets(&self, node: &Node, above: &Node, index: usize) -> Result<Work, Stop> {
        let bytes = self.text.as_bytes();
        let (open, close) = (above.value.start, above.value.end - 1);
        let (from, to) = (node.head, node.value.end);
        let has_line_end = |from: usize, to: usize| self.text[from..to].contains(['\n', '\r']);
        let next = next_code(self.text, to, false);
        let comma_behind = Some(next).filter(|at| bytes[*at] == b',');
        let previous = index.checked_sub(1).and_then(|n| above.below.nth(n));
        let comma_before = previous.map(|node| next_code(self.text, node.value.end, false));

        // Alone on its lines: they go as a whole.
        let start = line_start(self.text, from);
        let comma_here = comma_behind.filter(|comma| !has_line_end(to, *comma));
        let rest_from = comma_here.map_or(to, |comma| comma + 1);
        let end = line_end(self.text, rest_from);
        let rest = self.text[rest_from..end].trim_start();
        let lead = comma_before.is_some_and(|comma| comma >= start);
        let alone = start > open && self.text[start..from].bytes().all(|b| b == b' ' || lead && b == b',') && (rest.is_empty() || rest.starts_with('#'));
        let commas_fit = if lead { comma_here.is_none() } else { comma_here.is_some() || next == close };
        if alone && commas_fit {
            let mut work = self.take_lines(node, start, end);
            work.left = self.comment_lines_above(start, previous.map_or(open, |node| node.value.end));
            return Ok(work);
        }

        if let Some(comma) = comma_behind {
            if self.text[to..comma].contains('#') {
                return stop(from, "a comment stands between this entry and its comma. This can only be changed by hand");
            }
        }

        let spaces = |at: usize| at + bytes[at..].iter().take_while(|b| **b == b' ').count();
        // `#` needs a space before it, so before a comment the spaces only go if there is one before the entry.
        let with_spaces = |at: usize| if bytes[spaces(at)] == b'#' && bytes[from - 1] != b' ' { at } else { spaces(at) };
        let (from, to) = match (comma_behind, comma_before) {
            _ if above.below.len() == 1 && !has_line_end(open, close) => (open + 1, close),
            (Some(comma), _) => (from, with_spaces(comma + 1)),
            (None, Some(comma)) if !has_line_end(comma, from) => (comma, to),
            // The comma stands on a line before. It stays: the reader accepts it.
            _ => (from, with_spaces(to)),
        };
        Ok(self.take(node, from, to, ""))
    }

    // ------------------------------------------------------------ comments

    /// The comments in a range that holds `node` and what stands beside it. A `#` inside a text is none.
    fn comments(&self, node: &Node, range: std::ops::Range<usize>) -> Vec<(usize, String)> {
        let mut texts = Vec::new();
        texts_of(node, &mut texts);
        let mut out = Vec::new();
        let mut add = |from: usize| {
            let end = line_end(self.text, from);
            out.push((from, self.text[from..end].to_string()));
            end
        };
        let bytes = self.text.as_bytes();
        let mut texts = texts.iter().peekable();
        let mut at = range.start;
        while at < range.end {
            if let Some((_, end, block)) = texts.next_if(|(from, ..)| *from <= at) {
                if *block {
                    // Behind the mark `|` there can be a comment too.
                    let line = line_end(self.text, at).min(*end);
                    if let Some(n) = self.text[at..line].find('#') {
                        add(at + n);
                    }
                }
                at = (*end).max(at);
            } else if bytes[at] == b'#' {
                at = add(at);
            } else {
                at += 1;
            }
        }
        out
    }
}

/// The places of all keys and texts in a node, in the order of the file: from, to, and whether it is a block text.
fn texts_of(node: &Node, out: &mut Vec<(usize, usize, bool)>) {
    if let Some(key) = &node.key {
        out.push((key.at.start, key.at.end, false));
    }
    if let Below::Nothing = node.below {
        out.push((node.value.start, node.value.end, node.style == Style::BlockText));
    }
    for n in 0..node.below.len() {
        if let Some(node) = node.below.nth(n) {
            texts_of(node, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Switches = Switches { repair: true, guard: true };
    const ORDER: [&str; 5] = ["format", "name", "parts", "links", "tests"];

    fn path(text: &str) -> Vec<Step> {
        text.split('.').filter(|s| !s.is_empty()).map(|s| s.parse::<usize>().map_or_else(|_| s.into(), Step::Index)).collect()
    }
    fn put(at: &str, value: &str) -> Change {
        Change::Put { at: path(at), value: load(&format!("v: {value}\n")).unwrap().0.get("v").unwrap().clone() }
    }
    fn append(at: &str, value: &str) -> Change {
        Change::Append { at: path(at), value: value.into() }
    }
    fn remove(at: &str) -> Change {
        Change::Remove { at: path(at) }
    }
    fn rename(at: &str, name: &str) -> Change {
        Change::RenameKey { at: path(at), name: name.into() }
    }

    /// Changes, the text before and the text after, all written by hand.
    fn gives(change: Change, before: &str, after: &str) -> Edited {
        let edited = edit(before, &ORDER, std::slice::from_ref(&change)).unwrap_or_else(|r| panic!("{change:?} in\n{before}\nline {}: {}", r.line, r.why));
        assert_eq!(edited.text, after, "{change:?} in\n{before}");
        assert_eq!(take_back(&edited.text, &edited.splices).unwrap(), before);
        edited
    }
    fn refuses(change: Change, before: &str, line: usize) {
        let refused = edit(before, &ORDER, std::slice::from_ref(&change)).expect_err(before);
        assert_eq!((refused.code, refused.line), (Code::CannotEditHere, line), "{change:?} in\n{before}\n{}", refused.why);
    }

    #[test]
    fn removing_from_brackets_over_several_lines() {
        let list = "k: [ a, b, # one\n  c, d # two\n  ]\n";
        // Beside another entry the comment of the line stays.
        assert!(gives(remove("k.1"), list, "k: [ a, # one\n  c, d # two\n  ]\n").comments_gone.is_empty());
        gives(remove("k.2"), list, "k: [ a, b, # one\n  d # two\n  ]\n");
        gives(remove("k.3"), list, "k: [ a, b, # one\n  c # two\n  ]\n");
        // The comma of the line before stays, and so does the comment behind it.
        gives(remove("k.1"), "k: [ a, # one\n  b ]\n", "k: [ a, # one\n  ]\n");
        gives(remove("k.0"), "k: [ a # one\n  ]\n", "k: [ # one\n  ]\n");
        // Commas at the start of the lines.
        gives(remove("k.1"), "k: [ a\n  , b # one\n  , c ]\n", "k: [ a\n  , c ]\n");
        gives(remove("k.0"), "k: [\n  a\n  , b ]\n", "k: [\n  b ]\n");
        refuses(remove("k.0"), "x: 1\nk: [\n  a # one\n  , b ]\n", 3);
        // An entry of several lines, with a comment inside.
        let edited = gives(remove("k.a"), "k: {\n  # above\n  a: [ x,\n    # inside\n    w ], # behind\n  b: 1\n  }\n", "k: {\n  # above\n  b: 1\n  }\n");
        assert_eq!(edited.comments_gone, [(4, "# inside".to_string()), (5, "# behind".to_string())]);
        assert_eq!(edited.comments_left, [2]);
    }

    #[test]
    fn adding_to_brackets_over_several_lines() {
        gives(append("k", "z"), "k: [\n  ]\n", "k: [\n    z\n  ]\n");
        gives(append("k", "z"), "k: [ ]\n", "k:\n  - z\n");
        gives(append("k.m", "z"), "k: { m: [ ] }\n", "k: { m: [ z ] }\n");
        gives(append("k", "z"), "k: [ a, b\n  ]\n", "k: [ a, b,\n  z\n  ]\n");
        gives(append("k", "z"), "k: [ a\n  , b\n  ]\n", "k: [ a\n  , b,\n  z\n  ]\n");
        gives(append("k", "z"), "k: [ a # one\n  , ] # two\n", "k: [ a # one\n  , z, ] # two\n");
        gives(put("k.b", "2"), "k: { # one\n  }\n", "k: { # one\n    b: 2\n  }\n");
    }

    #[test]
    fn blocks_inside_blocks() {
        gives(append("l", "z"), "l:\n- a\n-   b # one\n\nm: 1\n", "l:\n- a\n-   b # one\n-   z\n\nm: 1\n");
        gives(append("l.0", "z"), "l:\n  - - a\n    - b\n", "l:\n  - - a\n    - b\n    - z\n");
        gives(remove("l.0.0"), "l:\n  - - a # one\n    - b\n", "l:\n  - - b\n");
        gives(remove("l.0.0"), "l:\n  - - a\n", "l:\n  - []\n");
        gives(remove("l.0.a"), "l:\n  -\n    a: 1\n", "l:\n  - {}\n");
        gives(append("l", "z"), "l:\n  -\n    a: 1\n", "l:\n  -\n    a: 1\n  - z\n");
        gives(put("l.0.b", "2"), "l:\n  - a: 1\n  - c: 3\n", "l:\n  - a: 1\n    b: 2\n  - c: 3\n");
        let edited = gives(remove("l.0.a"), "l:\n  - a: 1  # one\n  - 2\n", "l:\n  - {}\n  - 2\n");
        assert_eq!(edited.comments_gone, [(2, "# one".to_string())]);
    }

    #[test]
    fn block_texts() {
        let text = "k:\n  a: |  # one\n    x # no comment\n\n    # no comment\n\n  # two\n  b: 1\n";
        let edited = gives(remove("k.a"), text, "k:\n\n  # two\n  b: 1\n");
        assert_eq!(edited.comments_gone, [(2, "# one".to_string())]);
        // The line above `b` belongs to the text of `a` and is no comment.
        assert!(gives(remove("k.b"), "k:\n  a: |\n    x\n    # text\n  b: 1\n", "k:\n  a: |\n    x\n    # text\n").comments_left.is_empty());
        gives(put("k.c", "2"), "k:\n  a: |\n    x\n\nl: 1\n", "k:\n  a: |\n    x\n  c: 2\n\nl: 1\n");
        // The empty lines are a part of this text.
        gives(put("k.c", "2"), "k:\n  a: |+\n    x\n\nl: 1\n", "k:\n  a: |+\n    x\n\n  c: 2\nl: 1\n");
        refuses(put("k.a", "x"), text, 2);
        // Without `b`, the deeper comment line would become a part of the text above it.
        refuses(remove("k.b"), "k:\n  a: |\n    x\n  b: 1\n    # deeper\n", 4);
    }

    #[test]
    fn top_level_keys() {
        // A file that is not in the order of the schema: behind the nearest earlier key.
        gives(put("links", "1"), "parts: 1\nname: 2\n", "parts: 1\nlinks: 1\nname: 2\n");
        gives(put("own", "1"), "parts: 1\nname: 2\n# end\n", "parts: 1\nname: 2\nown: 1\n# end\n");
        gives(put("format", "1"), "# head\nname: 2\n", "# head\nformat: 1\nname: 2\n");
        gives(put("name", "x"), "format: 1\n# about parts\n\nparts: 1\n", "format: 1\n\nname: x\n# about parts\n\nparts: 1\n");
        gives(put("links", "[a, b]"), "name: 2\n", "name: 2\nlinks:\n  - a\n  - b\n");
        gives(put("links", "{}"), "name: 2", "name: 2\nlinks: {}");
        gives(put("links.a", "1"), "{ name: 2 }\n", "{ name: 2, links: { a: 1 } }\n");
        gives(put("links.a", "1"), "links:\n  {}\n", "links:\n  { a: 1 }\n");
        assert_eq!(gives(remove("format"), "# head\nformat: 1\nname: 2\n", "# head\nname: 2\n").comments_left, [1]);
        refuses(remove("name"), "# head\nname: 2\n", 2);
        refuses(put("", "{ a: 1 }"), "name: 2\n", 1);
    }

    #[test]
    fn other_refusals() {
        refuses(put("k", "1"), "k: [ a, # one\n  b ]\n", 1);
        refuses(rename("k", "<<"), "k: 1\n", 1);
        refuses(remove("k.0.a"), "k: [ a: 1 ]\n", 1);
        refuses(put("k.x.z", "1"), "a: 1\nk:\n  ? x\n  : { z: 2 }\n", 3);
        gives(remove("k.0"), "k: [ a: 1, b ]\n", "k: [ b ]\n");
        gives(put("k.0.a", "2"), "k: [ a: 1, b ]\n", "k: [ a: 2, b ]\n");
        gives(put("k", "1"), "k: \"x\"\n", "k: 1\n");
        // The same value again: nothing to do.
        assert!(gives(put("k", "x"), "k: x\n", "k: x\n").splices.is_empty());
    }

    #[test]
    fn lines_count_in_the_text_before_the_edit() {
        let text = "l:\n  # one\n  - a # two\n  # three\n  - b # four\n  - c # five\n";
        let edited = edit(text, &ORDER, &[put("format", "1"), remove("l.0"), remove("l.1"), append("l", "z")]).unwrap();
        assert_eq!(edited.text, "format: 1\nl:\n  # one\n  # three\n  - c # five\n  - z\n");
        assert_eq!(edited.comments_gone, [(3, "# two".to_string()), (5, "# four".to_string())]);
        assert_eq!(edited.comments_left, [2, 4]);
        let refused = edit(text, &ORDER, &[put("format", "1"), put("l.9", "1")]).unwrap_err();
        assert_eq!((refused.code, refused.line), (Code::NoSuchPlace, 1));
        // Behind a new first line, the line in a refusal is still the line of the user's file.
        let refused = edit("k:\n  a: |\n    x\n", &ORDER, &[put("format", "1"), put("k.a", "1")]).unwrap_err();
        assert_eq!((refused.code, refused.line), (Code::CannotEditHere, 2));
    }

    #[test]
    fn an_old_path_leads_to_a_renamed_key() {
        let changes = [rename("parts.a", "b"), put("parts.a.x", "2"), put("parts.b.z", "3")];
        assert_eq!(edit("parts:\n  a: { x: 1 }\n", &ORDER, &changes).unwrap().text, "parts:\n  b: { x: 2, z: 3 }\n");
    }

    // ------------------------------------------------------------ controls

    /// Row 1 of the design with a value in quotes, whose end the parser puts behind the comment.
    const ROW_1: &str = "k:\n  rate: \"5Hz\"   # was 1\n";

    #[test]
    fn control_the_ends_of_the_parser_are_refused_by_the_guard() {
        let change = [put("k.rate", "10Hz")];
        let edited = edit_with(ROW_1, &ORDER, &change, ALL).unwrap_or_else(|r| panic!("{}", r.why));
        assert_eq!(edited.text, "k:\n  rate: \"10Hz\"   # was 1\n");
        let refused = edit_with(ROW_1, &ORDER, &change, Switches { repair: false, ..ALL }).unwrap_err();
        assert_eq!((refused.code, refused.line), (Code::CannotEditHere, 2));
        assert!(refused.why.contains("more than rate"), "{}", refused.why);
        // With the guard off too, the comment is lost, and nothing else notices it.
        let damaged = edit_with(ROW_1, &ORDER, &change, Switches { repair: false, guard: false }).unwrap_or_else(|r| panic!("{}", r.why));
        assert_eq!(damaged.text, "k:\n  rate: \"10Hz\"\n");
        assert!(damaged.comments_gone.is_empty());
    }

    /// The parser's end of `{ .. }` stands behind the comment, so the place of its bracket is inside the last letter.
    #[test]
    fn control_a_place_inside_a_letter_is_refused_before_anything_is_cut() {
        for text in ["k: { a: 1, b: 2 } # 中\nl: 1\n", "k: { a: 1, b: 2 } # é", "l: 1\nk: { a: 1, b: { c: 1 } } # 中\n"] {
            for change in [remove("k.a"), remove("k.b"), put("k.z", "1"), put("k.a", "3")] {
                let wrong = Switches { repair: false, ..ALL };
                let refused = edit_with(text, &ORDER, std::slice::from_ref(&change), wrong).expect_err(text);
                assert_eq!(refused.code, Code::CannotEditHere);
                assert!(refused.why.contains("do not fit the text"), "{}", refused.why);
                assert!(edit(text, &ORDER, &[change]).is_ok(), "{text}");
            }
        }
    }

    /// `edit()` itself, as the program calls it. The guard sees this one first and says why in its own words;
    /// without the guard, the look at the data would refuse it with other words.
    #[test]
    fn the_public_edit_runs_with_its_guard_on() {
        let text = "k:\n  a: |\n    x\n  b: 1\n    # deeper\n";
        let refused = edit(text, &ORDER, &[remove("k.b")]).unwrap_err();
        assert!(refused.why.contains("a comment would change"), "{}", refused.why);
        let without = edit_with(text, &ORDER, &[remove("k.b")], Switches { guard: false, ..ALL }).unwrap_err();
        assert!(without.why.contains("the result would hold something else"), "{}", without.why);
        // A test run is a debug build, so it cannot see a guard that only debug builds have. The code can be read.
        for code in [include_str!("edit.rs"), include_str!("guard.rs"), include_str!("spans.rs")] {
            assert!(!code.contains(concat!("debug_", "assert")), "the protections belong to every build");
        }
    }

    #[test]
    fn control_the_guard_refuses_a_whole_new_text() {
        let whole = Splice { at: 0, old: ROW_1.into(), new: "k: { rate: 10Hz }\n".into() };
        assert!(guard::check(ROW_1, &put("k.rate", "10Hz"), &[whole], &[]).is_err());
    }

    #[test]
    fn control_list_items_removed_from_the_first_to_the_last() {
        let text = "l: [a, b, c, d, e]\n";
        let changes = [remove("l.2"), remove("l.3")];
        assert_eq!(edit(text, &ORDER, &changes).unwrap().text, "l: [a, b, e]\n");
        // One call for each change: the second index then means another item.
        let wrong = changes.iter().fold(text.to_string(), |text, change| edit(&text, &ORDER, std::slice::from_ref(change)).unwrap().text);
        assert_eq!(wrong, "l: [a, b, d]\n");
    }
}
