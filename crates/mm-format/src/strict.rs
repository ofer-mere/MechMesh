//! The strict text reader.
//!
//! MechMesh files are YAML, but only the small part of YAML that every parser
//! reads in the same way. Everything else is refused with a line number:
//! a key written twice, `yes` and `no`, bare dates, numbers such as `010` or
//! `1e3`, empty values, anchors, references, tags and merge keys.
//!
//! A schema cannot do this job, because a schema only sees the data after a
//! parser has already guessed what `no` or `1:30` means.
//!
//! The files come from strangers. So the reader also refuses what could use up the
//! memory of this PC: more than [`MAX_DEPTH`] levels of nesting, and more than
//! [`MAX_VALUES`] values.

use indexmap::IndexMap;
use indexmap::map::Entry;
use mm_types::{Decimal, Map, Value};
use regex::Regex;
use saphyr_parser::{Event, Parser, ScalarStyle};
use std::iter::Peekable;
use std::sync::LazyLock;
use std::vec::IntoIter;

/// So many lists and maps may stand inside each other. Real files need fewer than ten.
pub const MAX_DEPTH: usize = 64;
/// So many keys and values may stand in one file. Real files have a few thousand at most.
pub const MAX_VALUES: usize = 200_000;
/// So many of the marks `, : [ ] { }` may stand in one file. The parser keeps everything between `[` and `]`
/// in memory before it gives anything back, so this is counted before it starts.
const MAX_MARKS: usize = 500_000;

/// One step of a path into the data: a key of a map or a place in a list.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    Key(String),
    Index(usize),
}

impl From<&str> for Step {
    fn from(key: &str) -> Step {
        Step::Key(key.to_string())
    }
}
impl From<usize> for Step {
    fn from(index: usize) -> Step {
        Step::Index(index)
    }
}

impl std::fmt::Display for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Step::Key(k) => f.write_str(k),
            Step::Index(n) => write!(f, "{n}"),
        }
    }
}

/// Where each value of a file stands: the line of each key and list item, counted from 1.
#[derive(Clone, Debug, Default)]
pub struct Lines(Option<Place>);

/// How a key or a value is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    Plain,
    SingleQuoted,
    DoubleQuoted,
    /// Text over several lines, after `|` or `>`.
    BlockText,
    /// A map in `{ }` or a list in `[ ]`.
    Brackets,
    /// A map or a list with one entry on each line.
    Block,
    /// A map without brackets inside a list with brackets: `[a: 1]`.
    Pair,
}

/// Where a key or a value stands in the text, in bytes, as the parser says it. The start is exact.
/// The end is not: a comment may be counted in. `spans.rs` finds the real end; nobody else should use this one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Raw {
    pub from: usize,
    pub to: usize,
    pub style: Style,
}

/// The line of one value, its place in the text, and the places of the values in it.
/// This has the form of the data. A table with full paths would hold a long key once for each value below it.
#[derive(Clone, Debug)]
pub(crate) struct Place {
    line: usize,
    pub key: Option<Raw>,
    pub value: Raw,
    pub below: Below,
}

#[derive(Clone, Debug)]
pub(crate) enum Below {
    Nothing,
    Items(Vec<Place>),
    Keys(IndexMap<String, Place>),
}

impl Place {
    fn step(&self, step: &Step) -> Option<&Place> {
        match (&self.below, step) {
            (Below::Items(items), Step::Index(n)) => items.get(*n),
            (Below::Keys(keys), Step::Key(key)) => keys.get(key),
            _ => None,
        }
    }
}

impl Lines {
    /// The place of the whole data, with all others in it.
    pub(crate) fn place(self) -> Option<Place> {
        self.0
    }

    /// Is the whole data a map or list without brackets around it?
    pub(crate) fn in_block_style(&self) -> bool {
        self.0.as_ref().is_some_and(|place| place.value.style == Style::Block)
    }

    /// The number, switch or text without quotes at this path, as it stands in `text`, from which these lines were read.
    pub fn written<'t>(&self, path: &[Step], text: &'t str) -> Option<&'t str> {
        let place = path.iter().try_fold(self.0.as_ref()?, |place, step| place.step(step))?;
        // The start is exact, and a word ends at a space at the latest.
        text.get(place.value.from..place.value.to).filter(|_| place.value.style == Style::Plain)?.split_whitespace().next()
    }

    /// The line of exactly this path.
    pub fn get(&self, path: &[Step]) -> Option<usize> {
        path.iter().try_fold(self.0.as_ref()?, |place, step| place.step(step)).map(|place| place.line)
    }

    /// The line of this path, or of the nearest thing above it that the file wrote. Line 1 if nothing is known.
    pub fn nearest(&self, path: &[Step]) -> usize {
        let Some(mut place) = self.0.as_ref() else { return 1 };
        for step in path {
            match place.step(step) {
                Some(next) => place = next,
                None => break,
            }
        }
        place.line
    }

    /// All paths with their lines, in the order of the file.
    pub fn iter(&self) -> impl Iterator<Item = (Vec<Step>, usize)> {
        let mut todo: Vec<(Vec<Step>, &Place)> = self.0.iter().map(|place| (Vec::new(), place)).collect();
        std::iter::from_fn(move || {
            let (path, place) = todo.pop()?;
            let deeper = |step: Step| path.iter().cloned().chain([step]).collect();
            let from = todo.len();
            match &place.below {
                Below::Nothing => {}
                Below::Items(items) => todo.extend(items.iter().enumerate().map(|(n, item)| (deeper(n.into()), item))),
                Below::Keys(keys) => todo.extend(keys.iter().map(|(key, value)| (deeper(key.as_str().into()), value))),
            }
            // The last one is taken first.
            todo[from..].reverse();
            Some((path, place.line))
        })
    }
}

/// Why a file was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StrictError {
    /// Line in the file, counted from 1. 0 if the place is not known.
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for StrictError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}
impl std::error::Error for StrictError {}

fn refuse<T>(line: usize, message: impl Into<String>) -> Result<T, StrictError> {
    Err(StrictError { line, message: message.into() })
}

static WHOLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^-?(0|[1-9][0-9]*)\z").unwrap());
static HEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^0x[0-9A-Fa-f]+\z").unwrap());
static DECIMAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^-?(0|[1-9][0-9]*)\.[0-9]+\z").unwrap());
/// Text that some parser reads as a number, a date or a time of day.
static LOOKALIKE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"^(?i:",
        r"[-+]?[0-9][0-9_]*(:[0-9]+)+(\.[0-9]*)?",        // 12:34:56
        r"|[-+]?[0-9][0-9_]*|[-+]?0[oxb][0-9a-f_]+",      // 010 1_000 0o17
        r"|[-+]?([0-9][0-9_]*)?\.[0-9_]*(e[-+]?[0-9]+)?", // .5 5. 1.5e3
        r"|[-+]?[0-9]+e[-+]?[0-9]+",                      // 1e3
        r"|[-+]?\.(inf|nan)",
        r"|[0-9]{4}-[0-9]{1,2}-[0-9]{1,2}([t ].*)?", // dates
        r")\z"
    ))
    .unwrap()
});
const WORDS: [&str; 11] = ["yes", "no", "on", "off", "y", "n", "true", "false", "null", "~", ""];

/// What a scalar without quotes means.
fn plain(text: &str, line: usize) -> Result<Value, StrictError> {
    if text == "true" || text == "false" {
        return Ok(Value::Bool(text == "true"));
    }
    // Every form below begins with one of these. Most texts do not, and are not compared with the patterns.
    let number_like = text.starts_with(|c| "+-.0123456789".contains(c));
    if number_like && WHOLE.is_match(text) {
        return match text.parse::<i128>() {
            Ok(n) => Ok(Value::Int(n)),
            Err(_) => refuse(line, format!("'{text}' is too large for a whole number")),
        };
    }
    if number_like && HEX.is_match(text) {
        return match i128::from_str_radix(&text[2..], 16) {
            Ok(n) => Ok(Value::Int(n)),
            Err(_) => refuse(line, format!("'{text}' is too large for a whole number")),
        };
    }
    if number_like && DECIMAL.is_match(text) {
        return match Decimal::from_str_exact(text) {
            Ok(d) => Ok(Value::Dec(d)),
            Err(_) => refuse(line, format!("'{text}' has more digits than MechMesh can keep exactly")),
        };
    }
    if text.is_empty() {
        return refuse(line, "empty value. Remove the key, or write \"\" for empty text");
    }
    // None of the words is longer than five letters.
    if text.len() <= 5 && WORDS.contains(&text.to_lowercase().as_str()) {
        return refuse(line, format!("'{text}' is read as true, false or nothing by some parsers. Write true or false, or put text in quotes"));
    }
    if number_like && LOOKALIKE.is_match(text) {
        return refuse(line, format!("'{text}' is read as a number, time or date by some parsers. Put it in quotes if it is text, or write a plain decimal number"));
    }
    Ok(Value::Text(text.to_string()))
}

/// One event of the parser, with its place in the text.
struct Found<'a> {
    event: Event<'a>,
    /// Where it starts and ends in the text, in bytes.
    from: usize,
    to: usize,
    line: usize,
}

/// The parser counts characters, and Rust cuts text at bytes. This table leads from one to the other.
/// Every position of the parser goes through it, and nothing else in this file knows about characters.
struct Offsets {
    /// The byte at which each character starts. Nothing for text in which every character is one byte.
    starts: Option<Vec<usize>>,
    /// The length of the text in bytes.
    end: usize,
}

impl Offsets {
    fn new(text: &str) -> Offsets {
        let starts = (!text.is_ascii()).then(|| text.char_indices().map(|(at, _)| at).collect());
        Offsets { starts, end: text.len() }
    }

    fn byte(&self, character: usize) -> usize {
        match &self.starts {
            Some(starts) => starts.get(character).copied().unwrap_or(self.end),
            None => character.min(self.end),
        }
    }
}

struct Reader<'a> {
    text: &'a str,
    events: Peekable<IntoIter<Found<'a>>>,
    /// How many `[ ]` and `{ }` are open around the current place.
    flow: usize,
}

impl Reader<'_> {
    /// The name after `&` or `*` at this place of the text.
    fn name_at(&self, from: usize, mark: char) -> String {
        let rest = self.text.get(from..).unwrap_or("");
        let rest = rest.find(mark).map(|i| &rest[i + 1..]).unwrap_or("");
        rest.chars().take_while(|c| !c.is_whitespace() && !",[]{}".contains(*c)).collect()
    }

    /// Does the list or map at this place start with `[` or `{`?
    fn opens_with(&self, from: usize, bracket: char) -> bool {
        self.text.get(from..).is_some_and(|rest| rest.starts_with(bracket))
    }

    /// The line on which the next key or item starts. If `end` closes the list or map here: where the parser says that it ends.
    fn next_line(&mut self, end: &Event) -> Result<usize, usize> {
        match self.events.next_if(|found| found.event == *end) {
            Some(found) => Err(found.to),
            None => Ok(self.events.peek().map_or(0, |found| found.line)),
        }
    }

    /// How a list or map is written that starts here.
    fn style(&self, brackets: bool) -> Style {
        match (brackets, self.flow) {
            (true, _) => Style::Brackets,
            (false, 0) => Style::Block,
            (false, _) => Style::Pair,
        }
    }

    /// Read one value with everything in it. [`parse`] has limited the depth, so this cannot overflow the stack.
    fn node(&mut self) -> Result<(Value, Place), StrictError> {
        let Some(Found { event, from, to, line }) = self.events.next() else {
            return refuse(0, "not valid YAML: a value was expected here");
        };
        let place = |style: Style, to: usize, below: Below| Place { line, key: None, value: Raw { from, to, style }, below };
        let (anchor, tag) = match &event {
            Event::Alias(_) => return refuse(line, format!("references (*{}) are not allowed", self.name_at(from, '*'))),
            Event::Scalar(_, _, anchor, tag) => (*anchor, tag.as_ref()),
            Event::SequenceStart(anchor, tag) | Event::MappingStart(anchor, tag) => (*anchor, tag.as_ref()),
            _ => return refuse(line, "not valid YAML: a value was expected here"),
        };
        if anchor != 0 {
            return refuse(line, format!("anchors (&{}) are not allowed", self.name_at(from, '&')));
        }
        if let Some(tag) = tag {
            return refuse(line, format!("tags ({}{}) are not allowed", tag.handle, tag.suffix));
        }
        match event {
            Event::Scalar(value, style, ..) => {
                let written_as = match style {
                    ScalarStyle::Plain => Style::Plain,
                    ScalarStyle::SingleQuoted => Style::SingleQuoted,
                    ScalarStyle::DoubleQuoted => Style::DoubleQuoted,
                    ScalarStyle::Literal | ScalarStyle::Folded => Style::BlockText,
                };
                if style != ScalarStyle::Plain {
                    return Ok((Value::Text(value.into_owned()), place(written_as, to, Below::Nothing)));
                }
                // the parser gives "~" for a value that is not there at all
                let written = if from == to { "" } else { value.as_ref() };
                if let Some(first) = written.chars().next().filter(|c| "?:|>@`%".contains(*c)) {
                    return refuse(line, format!("text that starts with '{first}' is not read in the same way by all parsers. Put it in quotes"));
                }
                if self.flow > 0 && written.contains('?') {
                    return refuse(line, format!("'{written}': inside [ ] or {{ }}, text with a question mark is not read in the same way by all parsers. Put it in quotes"));
                }
                Ok((plain(written, line)?, place(written_as, to, Below::Nothing)))
            }
            Event::SequenceStart(..) => {
                let flow = self.opens_with(from, '[');
                let style = self.style(flow);
                self.flow += usize::from(flow);
                let (mut out, mut places) = (Vec::new(), Vec::new());
                let end = loop {
                    if let Err(end) = self.next_line(&Event::SequenceEnd) {
                        break end;
                    }
                    let (item, at) = self.node()?;
                    out.push(item);
                    places.push(at);
                };
                self.flow -= usize::from(flow);
                Ok((Value::List(out), place(style, end, Below::Items(places))))
            }
            _ => {
                let flow = self.opens_with(from, '{');
                let style = self.style(flow);
                self.flow += usize::from(flow);
                let (mut out, mut places) = (Map::new(), IndexMap::new());
                let end = loop {
                    let key_line = match self.next_line(&Event::MappingEnd) {
                        Ok(line) => line,
                        Err(end) => break end,
                    };
                    if self.events.peek().is_some_and(|found| matches!(&found.event, Event::Scalar(v, ..) if v == "<<")) {
                        return refuse(key_line, "merge keys (<<) are not allowed");
                    }
                    let (key, key_at) = match self.node()? {
                        (Value::Text(key), at) => (key, at.value),
                        (other, _) => return refuse(key_line, format!("the key '{}' is not text. Put it in quotes or rename it", other.show())),
                    };
                    let slot = match out.entry(key.clone()) {
                        Entry::Occupied(e) => return refuse(key_line, format!("the key '{}' appears twice", e.key())),
                        Entry::Vacant(slot) => slot,
                    };
                    let (value, at) = self.node()?;
                    slot.insert(value);
                    // A value counts as written where its key is.
                    places.insert(key, Place { line: key_line, key: Some(key_at), ..at });
                };
                self.flow -= usize::from(flow);
                Ok((Value::Map(out), place(style, end, Below::Keys(places))))
            }
        }
    }
}

/// The line of the first tab that is not inside quoted text, block text or a comment.
fn stray_tab(text: &str, events: &[Found]) -> Option<usize> {
    if !text.contains('\t') {
        return None;
    }
    let mut scalars = events
        .iter()
        .filter_map(|found| match &found.event {
            Event::Scalar(_, style, ..) => Some((found.from, found.to, *style != ScalarStyle::Plain)),
            _ => None,
        })
        .peekable();
    let mut line = 1;
    let mut comment = false;
    let mut before = ' ';
    for (at, c) in text.char_indices() {
        // The scalars stand in the order of the text, so those that end before this place are done.
        while scalars.next_if(|(_, to, _)| *to <= at).is_some() {}
        let scalar = scalars.peek().filter(|(from, _, _)| *from <= at);
        if c == '#' && scalar.is_none() && before.is_whitespace() {
            comment = true;
        }
        if c == '\t' && !comment && !scalar.is_some_and(|(_, _, quoted)| *quoted) {
            return Some(line);
        }
        before = c;
        // A line can also end with a single carriage return.
        if c == '\n' || c == '\r' && text.as_bytes().get(at + 1) != Some(&b'\n') {
            line += 1;
            comment = false;
            before = ' ';
        }
    }
    None
}

/// Take the text apart. Files that are nested too deeply or hold too much stop here, before anything is built from them.
fn parse(text: &str) -> Result<Vec<Found<'_>>, StrictError> {
    if text.bytes().filter(|b| b",:[]{}".contains(b)).count() > MAX_MARKS {
        return refuse(0, format!("more than {MAX_MARKS} of the marks , : [ ] {{ }} in one file"));
    }
    let offsets = Offsets::new(text);
    let mut events = Vec::new();
    let (mut depth, mut values) = (0usize, 0usize);
    for event in Parser::new_from_str(text) {
        let (event, span) = match event {
            Ok(e) => e,
            Err(e) => return refuse(e.marker().line(), format!("not valid YAML: {}", e.info())),
        };
        let line = span.start.line();
        match &event {
            Event::SequenceStart(..) | Event::MappingStart(..) => depth += 1,
            Event::SequenceEnd | Event::MappingEnd => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth > MAX_DEPTH {
            return refuse(line, format!("more than {MAX_DEPTH} lists and maps inside each other"));
        }
        values += usize::from(matches!(event, Event::Scalar(..) | Event::SequenceStart(..) | Event::MappingStart(..)));
        if values > MAX_VALUES {
            return refuse(line, format!("more than {MAX_VALUES} keys and values in one file"));
        }
        events.push(Found { event, from: offsets.byte(span.start.index()), to: offsets.byte(span.end.index()), line });
    }
    Ok(events)
}

/// Read one file. Returns the data and the line of every value.
pub fn load(text: &str) -> Result<(Value, Lines), StrictError> {
    let mut events = parse(text)?;
    let mut documents = events.iter().enumerate().filter(|(_, found)| matches!(found.event, Event::DocumentStart(_))).map(|(n, _)| n);
    let (Some(start), None) = (documents.next(), documents.next()) else {
        return refuse(1, "a file must hold exactly one document");
    };
    if let Some(line) = stray_tab(text, &events) {
        return refuse(line, "a tab character outside quotes. Use spaces: parsers do not agree on tabs");
    }
    let content = events.split_off(start + 1);
    let mut reader = Reader { text, events: content.into_iter().peekable(), flow: 0 };
    let (data, place) = reader.node()?;
    Ok((data, Lines(Some(place))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(text: &str) -> (usize, String) {
        let e = load(text).unwrap_err();
        (e.line, e.message)
    }

    #[test]
    fn reads_plain_data_with_lines() {
        let (data, lines) = load("format: 1\nname: \"a b\"\nlist:\n  - 0x1F\n  - 1.50\n  - true\nmap: { k: 10ms }\n").unwrap();
        assert_eq!(data.get("format"), Some(&Value::Int(1)));
        assert_eq!(data.str("name"), Some("a b"));
        assert_eq!(data.list("list")[0], Value::Int(31));
        assert_eq!(data.list("list")[1].show(), "1.5");
        assert_eq!(data.list("list")[2], Value::Bool(true));
        assert_eq!(data.map("map").get("k").and_then(Value::as_str), Some("10ms"));
        assert_eq!(lines.get(&[]), Some(1));
        assert_eq!(lines.get(&["list".into()]), Some(3));
        assert_eq!(lines.get(&["list".into(), 1.into()]), Some(5));
        assert_eq!(lines.get(&["map".into(), "k".into()]), Some(7));
        assert_eq!(lines.nearest(&["map".into(), "k".into(), "deeper".into()]), 7);
        assert_eq!(lines.nearest(&["nowhere".into()]), 1);
    }

    #[test]
    fn keeps_the_order_of_keys() {
        let (data, _) = load("z: 1\na: 2\nm: 3\n").unwrap();
        let keys: Vec<&str> = data.as_map().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys, ["z", "a", "m"]);
    }

    #[test]
    fn refuses_what_parsers_read_differently() {
        assert_eq!(error("a: 1\na: 2\n"), (2, "the key 'a' appears twice".into()));
        assert_eq!(error("a: yes\n").0, 1);
        assert!(error("a: No\n").1.contains("'No' is read as true, false or nothing"));
        assert!(error("a: ~\n").1.contains("'~' is read as"));
        assert!(error("a:\nb: 1\n").1.starts_with("empty value"));
        assert!(error("x: 1\na: 2026-06-01\n").1.contains("'2026-06-01' is read as a number, time or date"));
        assert_eq!(error("x: 1\na: 2026-06-01\n").0, 2);
        for text in ["010", "1e3", "1_000", "12:30", ".5", "5.", "0o17", "+1", ".inf", ".NaN", "1.5e3", "0b11", "0X1F"] {
            assert!(error(&format!("a: {text}\n")).1.contains("is read as a number, time or date"), "{text}");
        }
        assert!(error("1: a\n").1.contains("the key '1' is not text"));
        assert!(error("true: a\n").1.contains("the key 'True' is not text"));
        assert!(error("a: &x 1\nb: *x\n").1.contains("anchors (&x) are not allowed"));
        assert!(error("a: 1\nb: *x\n").1.contains("not valid YAML") || error("a: 1\nb: *x\n").1.contains("references"));
        assert!(error("a: !!str 5\n").1.contains("tags ("));
        assert!(error("a: { <<: { b: 1 } }\n").1.contains("merge keys"));
        assert_eq!(error("a: 1\n---\nb: 2\n").1, "a file must hold exactly one document");
        assert_eq!(error("").1, "a file must hold exactly one document");
        assert!(error("a: [1, 2\n").1.starts_with("not valid YAML"));
        assert!(error("a: x\ty\n").1.starts_with("a tab character"));
        assert!(error("a:\t1\n").1.starts_with("a tab character"));
        assert!(error("a: [|, x]\n").1.contains("starts with '|'"));
        assert!(error("a: [x?, y]\n").1.contains("question mark"));
        assert!(load("a: \"x\ty\"\nb: 1 # a\tcomment\nc: is it so?\n").is_ok());
    }

    #[test]
    fn quotes_keep_text_as_text() {
        let (data, _) = load("a: \"yes\"\nb: '010'\nc: \"\"\nd: |\n  two\n  lines\n").unwrap();
        assert_eq!(data.str("a"), Some("yes"));
        assert_eq!(data.str("b"), Some("010"));
        assert_eq!(data.str("c"), Some(""));
        assert_eq!(data.str("d"), Some("two\nlines\n"));
    }

    #[test]
    fn text_that_is_safe_stays_text() {
        let (data, _) = load("a: 10ms\nb: 2.4GHz\nc: gps.uart\nd: lib/gps-receiver\ne: 80%\nf: -40degC\n").unwrap();
        for (key, want) in [("a", "10ms"), ("b", "2.4GHz"), ("c", "gps.uart"), ("d", "lib/gps-receiver"), ("e", "80%"), ("f", "-40degC")] {
            assert_eq!(data.str(key), Some(want));
        }
    }

    #[test]
    fn deep_nesting_is_refused() {
        let lists = |n: usize| format!("{}x", "- ".repeat(n));
        assert!(load(&lists(MAX_DEPTH)).is_ok());
        assert_eq!(error(&lists(MAX_DEPTH + 1)), (1, "more than 64 lists and maps inside each other".into()));
        // The 20 KB file that overflowed the stack, and a file of 2 MB.
        assert!(error(&lists(10_000)).1.starts_with("more than 64"));
        assert!(error(&lists(1_000_000)).1.starts_with("more than 64"));
        for text in ["[".repeat(100_000), "{a: ".repeat(100_000), "? ".repeat(100_000), "- - ? ".repeat(50_000)] {
            assert!(load(&text).is_err(), "{}", &text[..6]);
        }
        let maps: String = (0..2000).map(|n| format!("{}a:\n", " ".repeat(n))).collect();
        assert_eq!(error(&maps), (65, "more than 64 lists and maps inside each other".into()));
    }

    #[test]
    fn a_file_with_very_many_values_is_refused() {
        let text = "- 1\n".repeat(MAX_VALUES);
        assert_eq!(error(&text), (MAX_VALUES, "more than 200000 keys and values in one file".into()));
        assert_eq!(error(&format!("[{}a]", "a,".repeat(MAX_MARKS))).1, "more than 500000 of the marks , : [ ] { } in one file");
    }

    #[test]
    fn a_long_key_is_not_copied_for_each_value_below_it() {
        // With a full path for each value, this file of 1 MB needed 100 GB.
        let text = format!("{{ {}: [{}1] }}\n", "k".repeat(1_000_000), "1, ".repeat(100_000));
        let (_, lines) = load(&text).unwrap();
        assert_eq!(lines.nearest(&[Step::Key("k".repeat(1_000_000)), 7.into()]), 1);
    }

    /// Letters of two, three and four bytes. The parser counts characters, and text is cut at bytes.
    const LETTERS: [&str; 4] = ["é", "ש", "中", "🤖"];

    #[test]
    fn letters_of_several_bytes_do_not_move_the_rules() {
        for letter in LETTERS {
            let word = letter.repeat(12);
            // Each rule that looks at the text again, after a comment, a key and a value with such letters.
            for before in [format!("# {word}\n"), format!("a: {word}\n"), format!("{word}: x\n"), format!("a: \"{word}\" # {word}\n"), format!("a: |\n  {word}\n  {word}\n")] {
                let refused = |rest: &str| error(&format!("{before}{rest}\n"));
                let line = before.lines().count() + 1;
                assert_eq!(refused("b: [x?, z]"), (line, "'x?': inside [ ] or { }, text with a question mark is not read in the same way by all parsers. Put it in quotes".into()));
                assert!(refused("b: { c: x? }").1.contains("question mark"));
                assert_eq!(refused("b: x\ty\nc: \"zzzzzzzzzzzz\""), (line, "a tab character outside quotes. Use spaces: parsers do not agree on tabs".into()));
                assert_eq!(refused("b:\nc: 1").1, "empty value. Remove the key, or write \"\" for empty text");
                assert_eq!(refused("b: &name 1"), (line, "anchors (&name) are not allowed".into()));
                assert_eq!(refused(&format!("b: &{word} 1")), (line, format!("anchors (&{word}) are not allowed")));
                assert!(load(&format!("{before}b: \"t\tx\"\nc: '{word}\t' # {word}\t\nd: x?\n")).is_ok());
            }
        }
    }

    #[test]
    fn all_kinds_of_line_end() {
        for end in ["\n", "\r\n", "\r"] {
            assert_eq!(error(&format!("a: 1{end}# é{end}b: x\ty{end}")).0, 3, "{end:?}");
            assert_eq!(error(&format!("a: 1{end}# é{end}b: no{end}")).0, 3, "{end:?}");
        }
    }

    #[test]
    fn the_cases_of_the_code_reader() {
        let e = "é".repeat(12);
        assert!(error(&format!("# {e}\nkind: nothing\na: [x?, z]\n")).1.contains("question mark"));
        assert!(error("kind: nothing\nname: éééééééé\nb: x\ty\nc: \"zzzzzzzz\"\n").1.starts_with("a tab character"));
        assert!(load(&format!("# {e}\nkind: nothing\nb: \"t\tx\"\n")).is_ok());
    }

    #[test]
    fn all_lines_come_in_the_order_of_the_file() {
        let (_, lines) = load("z: 1\na:\n  - x\n  - { q: 1,\n      b: 2 }\nm: 3\n").unwrap();
        let shown: Vec<String> = lines.iter().map(|(path, line)| format!("{}={line}", path.iter().map(Step::to_string).collect::<Vec<_>>().join("."))).collect();
        assert_eq!(shown, ["=1", "z=1", "a=2", "a.0=3", "a.1=4", "a.1.q=4", "a.1.b=5", "m=6"]);
    }
}
