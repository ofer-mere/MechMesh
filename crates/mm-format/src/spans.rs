//! Where each key and each value of a text really begins and ends, in bytes.
//!
//! The strict reader hands on the positions of the parser. Their starts are exact, their ends are not:
//! a quoted text and a closing bracket end after the comment behind them, and a text over several lines ends
//! in the indentation of the next line. Here, and only here, the real ends are found.

use crate::strict::{Below as Places, Lines, Place, Raw, Style};
use indexmap::IndexMap;
use std::ops::Range;

pub(crate) const BOM: &str = "\u{feff}";

/// The key of an entry.
#[derive(Debug)]
pub(crate) struct Key {
    /// With its quotes.
    pub at: Range<usize>,
    pub style: Style,
    /// Written as `? name`.
    pub question: bool,
}

/// One entry of a map, one item of a list, or the whole data.
#[derive(Debug)]
pub(crate) struct Node {
    /// Where the entry begins: at its key, its `?` or its dash. In `[ ]`, where the value begins.
    pub head: usize,
    pub key: Option<Key>,
    /// The first byte behind the colon or the dash.
    pub after_mark: usize,
    pub value: Range<usize>,
    pub style: Style,
    pub below: Below,
}

impl Node {
    /// Can every place in here be used to cut this text? All places are asked for with `get`, so a wrong one
    /// (inside a letter of several bytes, behind the end, or an end before its start) gives `false`, never a panic.
    pub fn fits(&self, text: &str) -> bool {
        self.fits_between(text, 0, text.len())
    }

    fn fits_between(&self, text: &str, from: usize, to: usize) -> bool {
        let value = &self.value;
        let key = self.key.as_ref().is_none_or(|key| self.head <= key.at.start && text.get(key.at.clone()).is_some() && key.at.end <= self.after_mark);
        let in_order = from <= self.head && self.head <= self.after_mark && self.after_mark <= value.start && value.end <= to;
        let cuts = text.is_char_boundary(self.head) && text.is_char_boundary(self.after_mark);
        let Some(words) = text.get(value.clone()) else { return false };
        let brackets = self.style == Style::Brackets;
        if !(key && in_order && cuts) || brackets && !(words.len() >= 2 && words.starts_with(['[', '{']) && words.ends_with([']', '}'])) {
            return false;
        }
        // A list can begin at its first dash, which stands before its value.
        let (mut from, to) = if brackets { (value.start + 1, value.end - 1) } else { (self.after_mark, value.end) };
        (0..self.below.len()).filter_map(|n| self.below.nth(n)).all(|node| {
            let fits = node.fits_between(text, from, to);
            from = node.value.end;
            fits
        })
    }
}

#[derive(Debug)]
pub(crate) enum Below {
    Nothing,
    Items(Vec<Node>),
    Keys(IndexMap<String, Node>),
}

impl Below {
    pub fn len(&self) -> usize {
        match self {
            Below::Nothing => 0,
            Below::Items(items) => items.len(),
            Below::Keys(keys) => keys.len(),
        }
    }

    pub fn nth(&self, n: usize) -> Option<&Node> {
        match self {
            Below::Nothing => None,
            Below::Items(items) => items.get(n),
            Below::Keys(keys) => keys.get_index(n).map(|(_, node)| node),
        }
    }
}

/// The next byte that is no space, line end, comma or comment, seen from the end of a key or value.
/// With `commas` false, it stops at a comma.
pub(crate) fn next_code(text: &str, mut at: usize, commas: bool) -> usize {
    let bytes = text.as_bytes();
    if at == 0 && text.starts_with(BOM) {
        at = BOM.len();
    }
    while let Some(b) = bytes.get(at) {
        match b {
            b' ' | b'\t' | b'\n' | b'\r' => at += 1,
            b',' if commas => at += 1,
            b'#' => at = line_end(text, at),
            _ => break,
        }
    }
    at
}

/// The end of the line that holds this place, before its line end.
pub(crate) fn line_end(text: &str, at: usize) -> usize {
    text.as_bytes()[at..].iter().position(|b| matches!(b, b'\n' | b'\r')).map_or(text.len(), |n| at + n)
}

/// The start of the line that holds this place. The byte order mark belongs to no line.
pub(crate) fn line_start(text: &str, at: usize) -> usize {
    let start = text.as_bytes()[..at].iter().rposition(|b| matches!(b, b'\n' | b'\r')).map_or(0, |n| n + 1);
    if start == 0 && text.starts_with(BOM) { BOM.len() } else { start }
}

/// The line end that stands exactly here, or nothing at the end of the text.
pub(crate) fn line_break(text: &str, at: usize) -> &str {
    let rest = &text[at..];
    let len = if rest.starts_with("\r\n") { 2 } else { usize::from(rest.starts_with(['\n', '\r'])) };
    &rest[..len]
}

/// The end of a text in quotes that starts here: behind the closing quote.
fn quoted_end(text: &str, from: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let quote = *bytes.get(from)?;
    let mut at = from + 1;
    loop {
        match *bytes.get(at)? {
            b'\\' if quote == b'"' => at += 2,
            b'\'' if quote == b'\'' && bytes.get(at + 1) == Some(&b'\'') => at += 2,
            b if b == quote => return Some(at + 1),
            _ => at += 1,
        }
    }
}

/// The end of a text after `|` or `>`: behind the last character of its last line. Empty lines behind it
/// belong to it only with `|+`.
fn block_text_end(text: &str, from: usize, to: usize) -> Option<usize> {
    let body = text.get(from..to)?;
    let mark = from + body.bytes().take_while(|b| b"|>+-0123456789".contains(b)).count();
    let filled = |cut: &str| from + cut.len();
    let end = if text[from..mark].contains('+') {
        let cut = body.trim_end_matches(' ');
        filled(cut.strip_suffix("\r\n").or_else(|| cut.strip_suffix(['\n', '\r'])).unwrap_or(cut))
    } else {
        // Spaces at the end of the last line belong to the text.
        line_end(text, filled(body.trim_end_matches([' ', '\n', '\r']))).min(to)
    };
    // Without any text, only the mark is left; a comment behind it is not a part of the value.
    Some(if end <= line_end(text, from) { mark } else { end })
}

/// The real end of a key or of a value that has no others in it.
fn real_end(text: &str, raw: &Raw) -> Option<usize> {
    match raw.style {
        Style::SingleQuoted | Style::DoubleQuoted => quoted_end(text, raw.from),
        Style::BlockText => block_text_end(text, raw.from, raw.to),
        _ => Some(raw.to),
    }
}

struct Finder<'a> {
    text: &'a str,
    /// Off only in the control that shows why the repair is needed.
    repair: bool,
}

impl Finder<'_> {
    fn end(&self, raw: &Raw) -> Option<usize> {
        if self.repair { real_end(self.text, raw) } else { Some(raw.to) }
    }

    fn is(&self, at: usize, mark: u8) -> bool {
        self.text.as_bytes().get(at) == Some(&mark)
    }

    /// The value of `place`. The mark before it (colon, dash) ends at `after_mark`.
    /// The depth is limited by the strict reader, so this cannot overflow the stack.
    fn node(&self, place: Place, head: usize, key: Option<Key>, after_mark: usize) -> Option<Node> {
        let raw = place.value;
        let brackets = raw.style == Style::Brackets;
        let mut behind = if brackets { raw.from + 1 } else { after_mark };
        // The parser begins a list that is not indented at its first item, not at the dash.
        let mut from = raw.from;
        let below = match place.below {
            Places::Nothing => Below::Nothing,
            Places::Items(places) => {
                let mut items = Vec::with_capacity(places.len());
                for place in places {
                    let mut head = place.value.from;
                    let mut after = head;
                    if raw.style == Style::Block {
                        head = next_code(self.text, behind, false);
                        after = head + 1;
                        if !self.is(head, b'-') {
                            return None;
                        }
                        from = from.min(head);
                    }
                    let node = self.node(place, head, None, after)?;
                    behind = node.value.end;
                    items.push(node);
                }
                Below::Items(items)
            }
            Places::Keys(places) => {
                let mut keys = IndexMap::with_capacity(places.len());
                for (name, place) in places {
                    let raw_key = place.key?;
                    let head = next_code(self.text, behind, brackets);
                    let question = head != raw_key.from;
                    if question && !self.is(head, b'?') {
                        return None;
                    }
                    let key = Key { at: raw_key.from..self.end(&raw_key)?, style: raw_key.style, question };
                    let colon = next_code(self.text, real_end(self.text, &raw_key)?, false);
                    if !self.is(colon, b':') {
                        return None;
                    }
                    let node = self.node(place, head, Some(key), colon + 1)?;
                    behind = node.value.end;
                    keys.insert(name, node);
                }
                Below::Keys(keys)
            }
        };
        let end = match raw.style {
            Style::Block | Style::Pair => behind,
            Style::Brackets if self.repair => {
                let close = next_code(self.text, behind, true);
                if !self.is(close, b']') && !self.is(close, b'}') {
                    return None;
                }
                close + 1
            }
            _ => self.end(&raw)?,
        };
        self.text.get(from..end)?;
        Some(Node { head, key, after_mark, value: from..end, style: raw.style, below })
    }
}

/// The places of all keys and values of a text that the strict reader has read.
/// Nothing if the text has a form that this code does not know. Then it must not be edited.
pub(crate) fn find(text: &str, lines: Lines, repair: bool) -> Option<Node> {
    let place = lines.place()?;
    let from = place.value.from;
    Finder { text, repair }.node(place, from, None, from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strict::load;

    /// Every key and value with the text of its place.
    fn shown(text: &str) -> Vec<String> {
        fn walk(text: &str, node: &Node, out: &mut Vec<String>) {
            for n in 0..node.below.len() {
                let node = node.below.nth(n).unwrap();
                if let Some(key) = &node.key {
                    out.push(text[key.at.clone()].to_string());
                }
                out.push(text[node.value.clone()].to_string());
                walk(text, node, out);
            }
        }
        let (_, lines) = load(text).unwrap();
        let mut out = Vec::new();
        walk(text, &find(text, lines, true).unwrap(), &mut out);
        out
    }

    #[test]
    fn a_comment_behind_a_value_does_not_belong_to_it() {
        assert_eq!(shown("a: \"q\"  # c\nb: 'it''s # x' # c\n'c' : { x: \"\\\"\" }  # t\n"), ["a", "\"q\"", "b", "'it''s # x'", "'c'", "{ x: \"\\\"\" }", "x", "\"\\\"\""]);
        assert_eq!(shown("é: \"é\" # é\r\nb: [é, \"é\"  ]  # é\r\n"), ["é", "\"é\"", "b", "[é, \"é\"  ]", "é", "\"é\""]);
    }

    #[test]
    fn block_text_ends_with_its_last_line() {
        assert_eq!(
            shown("a:\n  r: |\n    two  \n    lines \n\n  # tail\n  b: 1\n"),
            ["a", "r: |\n    two  \n    lines \n\n  # tail\n  b: 1", "r", "|\n    two  \n    lines ", "b", "1"]
        );
        assert_eq!(shown("k: |+  # c\n  a\n\n\nm: |  # c\np: >-\n  z"), ["k", "|+  # c\n  a\n\n", "m", "|", "p", ">-\n  z"]);
    }

    #[test]
    fn a_bracket_is_found_behind_a_last_comma() {
        assert_eq!(shown("g: { a: x, }\nh: [\n  a: 1 ,  # ]\n  ]  # }\ni: { }\n"), ["g", "{ a: x, }", "a", "x", "h", "[\n  a: 1 ,  # ]\n  ]", "a: 1", "a", "1", "i", "{ }"]);
    }

    #[test]
    fn blocks_end_with_their_last_value() {
        assert_eq!(shown("l:\n- x\n- - w  # c\n  - \"z\"  # d\n\n# e\nm: 1\n"), ["l", "- x\n- - w  # c\n  - \"z\"", "x", "- w  # c\n  - \"z\"", "w", "\"z\"", "m", "1"]);
    }

    #[test]
    fn a_question_mark_key_is_known() {
        let text = "a: 1\n? b\n: c\n";
        let (_, lines) = load(text).unwrap();
        let root = find(text, lines, true).unwrap();
        assert!(!root.below.nth(0).unwrap().key.as_ref().unwrap().question);
        let entry = root.below.nth(1).unwrap();
        assert!(entry.key.as_ref().unwrap().question);
        assert_eq!((entry.head, &text[entry.value.clone()]), (5, "c"));
    }

    /// Damaged copies of the examples. Whatever the reader accepts, the places are found, and they fit the text.
    #[test]
    fn places_fit_damaged_texts() {
        fn walk(text: &str, node: &Node, count: &mut usize) {
            for n in 0..node.below.len() {
                let below = node.below.nth(n).unwrap();
                let key = below.key.as_ref().map_or(below.head..below.head, |key| key.at.clone());
                assert!(text.get(key.clone()).is_some() && text.get(below.value.clone()).is_some(), "{text}");
                assert!(node.value.start <= below.head && below.head <= key.start && key.end <= below.value.start && below.value.end <= node.value.end, "{below:?} in\n{text}");
                *count += 1;
                walk(text, below, count);
            }
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let texts = ["ground-robot/project.yaml", "team/project.yaml", "arm/project.yaml", "draft4/project.yaml"].map(|name| std::fs::read_to_string(folder.join(name)).unwrap());
        let pieces = ["\"", "'", " #", "#", ": ", "- ", "? ", "[", "]", "{", "}", ",", " |", " >-", "\n", "\r", "é", "  ", "a: |+\n  x\n\n", "\n"];
        // A generator of random numbers (SplitMix64) with a fixed start.
        let mut state = 7u64;
        let mut random = |n: usize| {
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) % n as u64) as usize
        };
        let (mut readable, mut count) = (0, 0);
        for round in 0..4000 {
            let mut letters: Vec<char> = texts[round % 4].chars().collect();
            for _ in 0..1 + random(3) {
                let at = random(letters.len());
                let cut = random(3).min(letters.len() - at);
                letters.splice(at..at + cut, pieces[random(pieces.len())].chars());
            }
            let text: String = letters.into_iter().collect();
            if let Ok((_, lines)) = load(&text) {
                readable += 1;
                walk(&text, &find(&text, lines, true).unwrap_or_else(|| panic!("no places in\n{text}")), &mut count);
            }
        }
        assert!(readable > 400 && count > 40_000, "{readable} readable texts with {count} places");
    }
}
