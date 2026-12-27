//! The last check before a change of a text is given out: did each splice take only what it may take?
//!
//! This file knows the text, the change and the splices, and nothing else. It shares no code with `edit.rs`
//! or `spans.rs`, on purpose: a mistake there must not be able to hide here. It reads the marks of a text with
//! a small reader of its own. If that reader is wrong about a strange file, the change is refused. That is the
//! safe side, because every other protection (the data after the change) still holds.
//!
//! The rules are the table in part 2.2 of the design of milestone 2. Each row is one function, and what fits
//! no row is refused.

use crate::edit::{Change, Splice};
use crate::strict::Step;

/// What one byte of a text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Space,
    LineEnd,
    Comment,
    /// Inside a text in quotes, with the quotes.
    Quoted,
    /// Inside a text after `|` or `>`, with this mark.
    BlockText,
    /// A letter of a word without quotes.
    Word,
    /// `: , [ ] { }`, a dash or a `?` that belongs to YAML and not to a word.
    Sign,
}
use Mark::*;

const BOM: &[u8] = b"\xef\xbb\xbf";

/// The mark of every byte.
fn marks(text: &str) -> Vec<Mark> {
    let bytes = text.as_bytes();
    let get = |at: usize| bytes.get(at).copied().unwrap_or(b'\n');
    let blank = |b: u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r');
    let mut out = Vec::with_capacity(bytes.len());
    if bytes.starts_with(BOM) {
        out.extend([Space; 3]);
    }
    let mut line = out.len();
    // How many brackets are open.
    let mut depth = 0usize;
    // Can a new key or value begin here? If not, quotes and brackets are letters.
    let mut fresh = true;
    // Did nothing but spaces and dashes stand on this line so far?
    let mut first = true;
    // The column of the key or dash that a text over several lines belongs to.
    let mut owner = 0;
    while out.len() < bytes.len() {
        let at = out.len();
        let b = bytes[at];
        let next = get(at + 1);
        match b {
            b' ' | b'\t' => out.push(Space),
            b'\n' | b'\r' => {
                // A word that goes on in the next line does not begin anew there.
                let word = out.iter().rev().find(|m| **m != Space) == Some(&Word);
                out.push(LineEnd);
                if b == b'\r' && bytes.get(at + 1) == Some(&b'\n') {
                    out.push(LineEnd);
                }
                line = out.len();
                let column = bytes[line..].iter().take_while(|b| **b == b' ').count();
                fresh = !(word && (depth > 0 || column > owner));
                first = true;
            }
            b'#' if at == 0 || matches!(out[at - 1], Space | LineEnd) => {
                while out.len() < bytes.len() && !matches!(bytes[out.len()], b'\n' | b'\r') {
                    out.push(Comment);
                }
            }
            b'"' | b'\'' if fresh => {
                if first {
                    owner = at - line;
                }
                out.push(Quoted);
                while out.len() < bytes.len() {
                    let at = out.len();
                    out.push(Quoted);
                    if b == b'"' && bytes[at] == b'\\' || b == b'\'' && bytes[at] == b && get(at + 1) == b {
                        out.push(Quoted);
                    } else if bytes[at] == b {
                        break;
                    }
                }
                out.truncate(bytes.len());
                (fresh, first) = (false, false);
            }
            b'|' | b'>' if fresh && depth == 0 => {
                block_text(bytes, &mut out, owner);
                (fresh, first) = (false, false);
            }
            b'-' | b'?' if fresh && blank(next) && (first || b == b'?') => {
                out.push(Sign);
                owner = at - line;
            }
            b':' if blank(next) || depth > 0 && (b",[]{}".contains(&next) || at > 0 && out[at - 1] == Quoted) => {
                out.push(Sign);
                fresh = true;
            }
            b'[' | b'{' if fresh || depth > 0 => {
                out.push(Sign);
                depth += 1;
                (fresh, first) = (true, false);
            }
            b']' | b'}' if depth > 0 => {
                out.push(Sign);
                depth -= 1;
                fresh = false;
            }
            b',' if depth > 0 => {
                out.push(Sign);
                fresh = true;
            }
            _ => {
                if first && depth == 0 && fresh {
                    owner = at - line;
                }
                out.push(Word);
                (fresh, first) = (false, false);
            }
        }
    }
    out
}

/// Mark a text after `|` or `>` up to the end of its last line. `owner` is the column of its key or dash.
fn block_text(bytes: &[u8], out: &mut Vec<Mark>, owner: usize) {
    let line_end = |mut at: usize| {
        while at < bytes.len() && !matches!(bytes[at], b'\n' | b'\r') {
            at += 1;
        }
        at
    };
    let mark = out.len();
    let header = line_end(mark);
    let keeps_empty_lines = bytes[mark..header].iter().take_while(|b| **b != b' ').any(|b| *b == b'+');
    let mut column = bytes[mark..header].iter().take_while(|b| **b != b' ').any(u8::is_ascii_digit).then_some(owner + 1);
    let mut end = mark + bytes[mark..header].iter().take_while(|b| **b != b' ').count();
    out.resize(end, BlockText);
    for b in &bytes[end..header] {
        let comment = *b == b'#' || out.last() == Some(&Comment);
        out.push(if comment { Comment } else { Space });
    }
    let mut at = header;
    while at < bytes.len() {
        let start = at + if bytes[at..].starts_with(b"\r\n") { 2 } else { 1 };
        let stop = line_end(start);
        let spaces = bytes[start..stop].iter().take_while(|b| **b == b' ').count();
        if start + spaces == stop {
            if keeps_empty_lines && start < bytes.len() {
                end = stop;
            }
        } else if spaces >= *column.get_or_insert(spaces) && spaces > owner {
            end = stop;
        } else {
            break;
        }
        at = stop;
    }
    // The line end after the last line belongs to no text.
    if end > header {
        out.resize(end, BlockText);
    }
}

/// The text before one splice, with its marks.
struct Text<'a> {
    text: &'a str,
    marks: Vec<Mark>,
}

impl<'a> Text<'a> {
    fn new(text: &'a str) -> Text<'a> {
        Text { text, marks: marks(text) }
    }

    /// All comments: where each begins, and its words.
    fn comments(&self) -> Vec<(usize, &'a str)> {
        let mut out = Vec::new();
        let mut at = 0;
        while let Some(n) = self.marks[at..].iter().position(|m| *m == Comment) {
            let from = at + n;
            at = from + self.marks[from..].iter().take_while(|m| **m == Comment).count();
            out.push((from, &self.text[from..at]));
        }
        out
    }

    /// The nearest byte before `at` that is no space, line end or comment.
    fn before(&self, at: usize) -> Option<usize> {
        self.marks[..at].iter().rposition(|m| !matches!(m, Space | LineEnd | Comment))
    }

    fn after(&self, at: usize) -> Option<usize> {
        self.marks[at..].iter().position(|m| !matches!(m, Space | LineEnd | Comment)).map(|n| at + n)
    }

    fn is_sign(&self, at: Option<usize>, signs: &[u8]) -> bool {
        at.is_some_and(|at| self.marks[at] == Sign && signs.contains(&self.text.as_bytes()[at]))
    }
}

/// What one splice takes, with the text around it.
struct Taken<'a> {
    all: &'a Text<'a>,
    from: usize,
    to: usize,
    new: &'a str,
}

impl<'a> Taken<'a> {
    fn marks(&self) -> &'a [Mark] {
        &self.all.marks[self.from..self.to]
    }

    /// The text begins and ends with something, not with a space, a line end or a comment.
    fn tight(&self) -> bool {
        let loose = |m: Option<&Mark>| m.is_none_or(|m| matches!(m, Space | LineEnd | Comment));
        !loose(self.marks().first()) && !loose(self.marks().last())
    }

    /// The commas outside inner brackets, or nothing if the brackets do not pair up.
    fn commas(&self) -> Option<Vec<usize>> {
        let (mut depth, mut commas) = (0usize, Vec::new());
        for at in (self.from..self.to).filter(|at| self.all.marks[*at] == Sign) {
            match self.all.text.as_bytes()[at] {
                b'[' | b'{' => depth += 1,
                b']' | b'}' => depth = depth.checked_sub(1)?,
                b',' if depth == 0 => commas.push(at),
                _ => {}
            }
        }
        (depth == 0).then_some(commas)
    }

    /// No comment outside inner brackets.
    fn no_loose_comment(&self) -> bool {
        let mut depth = 0i32;
        (self.from..self.to).all(|at| {
            if self.all.marks[at] == Sign {
                match self.all.text.as_bytes()[at] {
                    b'[' | b'{' => depth += 1,
                    b']' | b'}' => depth -= 1,
                    _ => {}
                }
            }
            depth > 0 || self.all.marks[at] != Comment
        })
    }

    /// Does the taken text end where a line ends, or where only spaces and a comment follow?
    fn line_ends_behind(&self) -> bool {
        self.all.marks[self.to..].iter().find(|m| !matches!(m, Space | Comment)).is_none_or(|m| *m == LineEnd)
    }

    // One function for each row of the table.

    /// Put, over a value: exactly the value.
    fn is_a_value(&self) -> bool {
        let begins = self.all.is_sign(self.all.before(self.from), b":-?,[{");
        let ends = self.line_ends_behind() || self.all.is_sign(self.all.after(self.to), b",]}");
        let block = self.marks().contains(&BlockText);
        begins && ends && self.tight() && !block && !self.marks().contains(&Comment) && self.commas().is_some_and(|commas| commas.is_empty())
    }

    /// The first entry of an empty map or list that becomes a block: `{}` or `[]` and the spaces before it.
    fn is_an_empty_pair(&self) -> bool {
        let words: String = self.all.text[self.from..self.to].chars().filter(|c| *c != ' ').collect();
        let marks = self.marks().iter().all(|m| matches!(m, Space | Sign));
        let behind_colon = self.from > 0 && self.all.is_sign(Some(self.from - 1), b":");
        self.new.is_empty() && marks && behind_colon && self.line_ends_behind() && matches!(words.as_str(), "{}" | "[]")
    }

    /// Rename: the key with its quotes, not the colon.
    fn is_a_key(&self) -> bool {
        let one_kind = self.marks().iter().all(|m| *m == Quoted) || self.marks().iter().all(|m| matches!(m, Word | Space));
        let start = self.all.before(self.from);
        let begins = start.is_none() || self.all.is_sign(start, b"-,[{") || self.all.marks[start.unwrap_or(0)..self.from].contains(&LineEnd);
        one_kind && begins && self.tight() && self.all.is_sign(self.all.after(self.to), b":")
    }

    /// Whole lines, with their line ends. No empty line or comment line at the edges.
    fn is_whole_lines(&self) -> bool {
        let all = &self.all.marks;
        let text = self.all.text.as_bytes();
        let at_start = |at: usize| at == 0 || at == 3 && text.starts_with(BOM) || all[at - 1] == LineEnd && !(text[at - 1] == b'\r' && text.get(at) == Some(&b'\n'));
        let ends_line = self.marks().last() == Some(&LineEnd) && at_start(self.to);
        let whole = at_start(self.from) && ends_line;
        // At the end of a file without a last line end, the line end before the entry goes.
        let last = self.to == all.len() && self.marks().first() == Some(&LineEnd) && !ends_line;
        let line_end_first = 1 + usize::from(text[self.from..].starts_with(b"\r\n"));
        let line_end_last = 1 + usize::from(text[..self.to].ends_with(b"\r\n"));
        let lines = match self.marks() {
            marks if whole => &marks[..marks.len() - line_end_last],
            marks if last => &marks[line_end_first..],
            _ => return false,
        };
        let filled = |line: Option<&[Mark]>| line.is_some_and(|line| line.iter().any(|m| !matches!(m, Space | Comment)));
        // An empty line has no marks, so it is not filled either.
        let edges = filled(lines.split(|m| *m == LineEnd).next()) && filled(lines.rsplit(|m| *m == LineEnd).next());
        self.new.is_empty() && edges && self.commas().is_some_and(|commas| commas.len() <= 1)
    }

    /// Inside `{ }` or `[ ]`: one entry and one comma, or the only entry.
    fn is_in_brackets(&self) -> bool {
        let Some(commas) = self.commas() else { return false };
        if !self.new.is_empty() || !self.no_loose_comment() || !self.marks().iter().any(|m| !matches!(m, Space | LineEnd)) {
            return false;
        }
        let (start, end) = (self.all.before(self.from), self.all.after(self.to));
        let opens = self.all.is_sign(start, b"[{");
        let closes = self.all.is_sign(end, b"]}");
        let begins = !matches!(self.marks().first(), Some(Space | LineEnd));
        let last = self.marks().iter().rposition(|m| !matches!(m, Space | LineEnd)).map(|n| self.from + n);
        match commas[..] {
            // The comma behind it.
            [comma] if Some(comma) == last => (opens || self.all.is_sign(start, b",")) && (begins || opens && closes),
            // The comma before it.
            [comma] => comma == self.from && closes,
            // The only entry; or the last one, whose comma stands on a line before and stays.
            [] => closes && (opens || begins && self.all.is_sign(start, b",") && start.is_some_and(|at| self.all.marks[at..self.from].contains(&LineEnd))),
            _ => false,
        }
    }

    /// An entry behind a dash: up to the next entry of the item, or up to the first comment line below it.
    /// If it is the only entry, `{}` or `[]` takes its place, and a comment on its line goes with it.
    fn is_behind_a_dash(&self) -> bool {
        let dash = self.all.before(self.from);
        let behind_dash = self.all.is_sign(dash, b"-") && !self.all.marks[dash.unwrap_or(0)..self.from].contains(&LineEnd);
        let Some(code_end) = self.marks().iter().rposition(|m| !matches!(m, Space | LineEnd | Comment)) else { return false };
        let rest = &self.marks()[code_end + 1..];
        let begins = !matches!(self.marks().first(), Some(Space | LineEnd | Comment));
        if !behind_dash || !begins {
            return false;
        }
        if matches!(self.new, "{}" | "[]") {
            return !rest.contains(&LineEnd) && self.line_ends_behind();
        }
        let line = rest.iter().position(|m| *m == LineEnd);
        self.new.is_empty() && line.is_some_and(|n| !rest[n..].contains(&Comment)) && self.all.marks.get(self.to).is_some_and(|m| !matches!(m, Space | LineEnd))
    }

    /// Something new, where nothing is taken. Not inside a word, a text or a comment.
    fn is_between(&self) -> bool {
        let (Some(a), Some(b)) = (self.from.checked_sub(1).map(|n| self.all.marks[n]), self.all.marks.get(self.from)) else { return true };
        a != *b || matches!(a, Space | LineEnd | Sign)
    }

    /// ` {}` or ` []` directly behind the colon or dash whose last entry went.
    fn closes_an_empty_block(&self) -> bool {
        matches!(self.new, " {}" | " []") && self.from > 0 && self.all.is_sign(Some(self.from - 1), b":-")
    }
}

/// Is every splice of this change allowed by the table, and are exactly the comments in `gone` taken?
pub(crate) fn check(text: &str, change: &Change, splices: &[Splice], gone: &[&str]) -> Result<(), String> {
    let mut now = text.to_string();
    let mut taken_comments: Vec<String> = Vec::new();
    let mut whole_lines = false;
    for (n, splice) in splices.iter().enumerate() {
        let Splice { at, old, new } = splice;
        if now.get(*at..at.saturating_add(old.len())) != Some(old.as_str()) {
            return Err("a splice names a text that is not there".into());
        }
        if now.as_bytes().starts_with(BOM) && *at < BOM.len() {
            return Err("the byte order mark must stay the first bytes".into());
        }
        let all = Text::new(&now);
        let taken = Taken { all: &all, from: *at, to: at + old.len(), new };
        let adds = matches!(change, Change::Put { .. } | Change::Append { .. });
        let allowed = match (change, n, old.is_empty()) {
            (Change::Put { .. }, 0, false) if splices.len() == 1 => taken.is_a_value(),
            (_, 0, false) if adds && splices.len() == 2 => taken.is_an_empty_pair(),
            // One place for a new entry, or two when the entry before it needs a comma.
            (_, 0, true) if adds => (splices.len() == 1 || new == ",") && taken.is_between(),
            (_, 1, true) if adds => taken.is_between(),
            (Change::RenameKey { .. }, 0, false) if splices.len() == 1 => taken.is_a_key(),
            (Change::Remove { .. }, 0, false) => {
                whole_lines = taken.is_whole_lines();
                whole_lines || splices.len() == 1 && (taken.is_in_brackets() || taken.is_behind_a_dash())
            }
            (Change::Remove { .. }, 1, true) => whole_lines && taken.closes_an_empty_block(),
            _ => false,
        };
        if !allowed {
            let what = change.path().last().map(Step::to_string).unwrap_or_default();
            return Err(format!("more than {what} would be touched"));
        }
        let inside = |from: &usize| (*at..at + old.len()).contains(from);
        let (went, stay): (Vec<_>, Vec<_>) = all.comments().into_iter().partition(|(from, _)| inside(from));
        if !went.is_empty() && !matches!(change, Change::Remove { .. }) {
            return Err("a comment would get lost".into());
        }
        taken_comments.extend(went.iter().map(|(_, words)| words.to_string()));
        let mut after = now.clone();
        after.replace_range(*at..at + old.len(), new);
        let same = Text::new(&after).comments().iter().map(|(_, words)| *words).eq(stay.iter().map(|(_, words)| *words));
        if !same {
            return Err("a comment would change".into());
        }
        now = after;
    }
    if taken_comments != gone { Err("a comment would go without being named".into()) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One letter for each byte.
    fn picture(text: &str) -> String {
        marks(text)
            .iter()
            .map(|m| match m {
                Space => ' ',
                LineEnd => '/',
                Comment => '#',
                Quoted => 'q',
                BlockText => 'b',
                Word => 'w',
                Sign => '.',
            })
            .collect()
    }

    #[test]
    fn the_marks_of_a_text() {
        for (text, want) in [
            ("a: 1 # c\n", "w. w ###/"),
            ("a#b: c'd \"e\" # f\r\n", "www. www www ###//"),
            ("'a': \"b # \\\" c\"  # d", "qqq. qqqqqqqqqq  ###"),
            ("a: { b: [c, 'd,'], \"e\":1 } # }", "w. . w. .w. qqqq.. qqq.w . ###"),
            ("- - a\n  - ? b\n", ". . w/  . . w/"),
            ("a: |  # c\n  x # y\n\n  z  \n\n# d\nb: >-\n  q", "w. b  ###bbbbbbbbbbbbbbb//###/w. bbbbbb"),
            ("a: |+\n  x\n\n\nb: x\n", "w. bbbbbbbb/w. w/"),
            ("- a: |\n    x\n    \n  b: 'c'\n", ". w. bbbbbbb/    /  w. qqq/"),
            ("a: b\n  'c # d\ne: [f\n  'g, h]\n", "w. w/  ww ###/w. .w/  ww. w./"),
            ("a: b, [c] d {\n", "w. ww www w w/"),
        ] {
            assert_eq!(picture(text), want, "{text:?}");
        }
    }

    fn at(path: &[&str]) -> Vec<Step> {
        path.iter().map(|s| Step::from(*s)).collect()
    }

    /// A splice that takes `old`, the first one behind `ahead`.
    fn splice(text: &str, ahead: &str, old: &str, new: &str) -> Splice {
        let at = text.find(&format!("{ahead}{old}")).expect("the text is there") + ahead.len();
        Splice { at, old: old.into(), new: new.into() }
    }

    #[test]
    fn each_row_takes_exactly_its_own() {
        let put = Change::Put { at: at(&["a"]), value: true.into() };
        let remove = Change::Remove { at: at(&["a"]) };
        let rename = Change::RenameKey { at: at(&["a"]), name: "z".into() };
        // The change, the text, what stands before the splice, what it takes, what it puts, and whether it may.
        let cases: &[(&Change, &str, &str, &str, &str, bool)] = &[
            (&put, "a: \"q\"  # c\n", "a: ", "\"q\"", "1", true),
            (&put, "a: \"q\"  # c\n", "a: ", "\"q\"  ", "1  ", false),
            (&put, "a: \"q\"  # c\n", "a: ", "\"q\"  # c", "1", false),
            (&put, "a: \"q\"  # c\n", "a:", " \"q\"", " 1", false),
            (&put, "a: one two\n", "a: ", "one", "1", false),
            (&put, "a: one two\n", "a: one ", "two", "1", false),
            (&put, "a: { b: 1, c: 2 }\n", "b: ", "1", "3", true),
            (&put, "a: { b: 1, c: 2 }\n", "b: ", "1, c: 2", "3", false),
            (&put, "a: { b: 1, c: 2 }\n", "", "a: { b: 1, c: 2 }\n", "a: { b: 3, c: 2 }\n", false),
            (&put, "a: { b: 1 } # t\n", "a: ", "{ b: 1 }", "3", true),
            (&put, "a: |\n  x\nb: 1\n", "a: ", "|\n  x", "3", false),
            (&rename, "a: 1\n", "", "a", "z", true),
            (&rename, "a: 1\n", "", "a:", "z:", false),
            (&rename, "\"a\" : 1\n", "", "\"a\"", "z", true),
            (&rename, "\"a\" : 1\n", "", "\"a\" ", "z", false),
            (&rename, "k: { a: 1 }\n", "{", " a", "z", false),
            (&rename, "k: a\n", "k: ", "a", "z", false),
            (&remove, "# x\na: 1 # c\n\nb: 2\n", "", "a: 1 # c\n", "", true),
            (&remove, "# x\na: 1 # c\n\nb: 2\n", "", "a: 1 # c\n\n", "", false),
            (&remove, "# x\na: 1 # c\n\nb: 2\n", "", "# x\na: 1 # c\n", "", false),
            (&remove, "# x\na: 1 # c\n\nb: 2\n", "", "a: 1 ", "", false),
            (&remove, "b: 1\r\na: 2\r\n", "", "a: 2\r\n", "", true),
            (&remove, "b: 1\r\na: 2\r\n", "", "a: 2\r", "", false),
            (&remove, "b: 1\r\na: 2\r\n", "1\r", "\na: 2\r", "", false),
            (&remove, "b: 1\r\na: 2", "1", "\r\na: 2", "", true),
            (&remove, "b: 1\n\na: 2", "1", "\n\na: 2", "", false),
            (&remove, "k: { a: 1, b: 2 }\n", "{ ", "a: 1, ", "", true),
            (&remove, "k: { a: 1, b: 2 }\n", "{", " a: 1, ", "", false),
            (&remove, "k: { a: 1, b: 2 }\n", "1", ", b: 2", "", true),
            (&remove, "k: { a: 1, b: 2 }\n", "{ ", "a: 1, b: 2", "", false),
            (&remove, "k: { a: 1 }\n", "{", " a: 1 ", "", true),
            (&remove, "k: { a: 1 }\n", "k: ", "{ a: 1 }", "", false),
            (&remove, "k: [a, b,\n  c # x\n  , d]\n", "  ", "c # x\n  , ", "", false),
            (&remove, "k: [a, b,\n  c ]\n", "  ", "c ", "", true),
            (&remove, "- a: 1 # c\n  b: 2\n", "- ", "a: 1 # c\n  ", "", true),
            (&remove, "- a: 1\n  # c\n  b: 2\n", "- ", "a: 1\n  # c\n  ", "", false),
            (&remove, "- a: 1\n  # c\n  b: 2\n", "- ", "a: 1\n  ", "", true),
            (&remove, "- a: 1\n  b: 2\n", "", "- a: 1\n  ", "", false),
            (&remove, "- a: 1 # c\n", "- ", "a: 1 # c", "{}", true),
            (&remove, "- a: 1\n", "- ", "a: 1", "{ b: 1 }", false),
        ];
        for (change, text, ahead, old, new, allowed) in cases {
            let splice = splice(text, ahead, old, new);
            let gone: Vec<&str> = if old.contains("# c") { vec!["# c"] } else { Vec::new() };
            let answer = check(text, change, &[splice], &gone);
            assert_eq!(answer.is_ok(), *allowed, "{text:?} takes {old:?}: {answer:?}");
        }
    }

    #[test]
    fn a_comment_that_goes_is_named() {
        let text = "b: 1\na: 1 # c\n";
        let remove = Change::Remove { at: at(&["a"]) };
        let splices = [splice(text, "", "a: 1 # c\n", "")];
        assert!(check(text, &remove, &splices, &["# c"]).is_ok());
        assert!(check(text, &remove, &splices, &[]).is_err());
        assert!(check(text, &remove, &splices, &["# d"]).is_err());
    }

    #[test]
    fn a_splice_at_any_place_gets_an_answer() {
        let path = at(&["a"]);
        let changes = [
            Change::Put { at: path.clone(), value: true.into() },
            Change::Append { at: path.clone(), value: true.into() },
            Change::Remove { at: path.clone() },
            Change::RenameKey { at: path, name: "z".into() },
        ];
        let far = [usize::MAX - 1, usize::MAX];
        for text in ["", "中", "a: { é: 中, b: [] } # 中\n", "\u{feff}a: é\r\nb: |\n  中\r\n", "- a: 'é' # c\n- 中\r"] {
            for change in &changes {
                for from in (0..text.len() + 3).chain(far) {
                    for len in 0..text.len() + 3 {
                        let there = text.get(from..from.saturating_add(len));
                        // The bytes that stand there, or others of the same length if a letter would be cut.
                        let old = there.map_or("x".repeat(len), str::to_string);
                        for new in ["", ",", "中"] {
                            let one = Splice { at: from, old: old.clone(), new: new.into() };
                            let two = Splice { at: from, old: String::new(), new: new.into() };
                            for splices in [vec![one.clone()], vec![one, two]] {
                                let answer = check(text, change, &splices, &[]);
                                assert!(there.is_some() || answer.is_err(), "{text:?} at {from}, {len} bytes");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn two_splices_only_where_the_table_has_two() {
        let put = Change::Put { at: at(&["a", "x"]), value: true.into() };
        let remove = Change::Remove { at: at(&["a", "x"]) };
        let empty = "a: {} # c\nb: 1\n";
        let line = |at: usize| Splice { at, old: String::new(), new: "  x: true\n".into() };
        assert!(check(empty, &put, &[splice(empty, "a:", " {}", ""), line(7)], &[]).is_ok());
        assert!(check(empty, &put, &[splice(empty, "a:", " {}", "")], &[]).is_err());
        assert!(check(empty, &put, &[splice(empty, "b:", " 1", ""), line(7)], &[]).is_err());
        let full = "a: # c\n  x: 1\nb: 1\n";
        let close = |at: usize| Splice { at, old: String::new(), new: " {}".into() };
        assert!(check(full, &remove, &[splice(full, "", "  x: 1\n", ""), close(2)], &[]).is_ok());
        assert!(check(full, &remove, &[splice(full, "", "  x: 1\n", ""), close(6)], &[]).is_err());
        assert!(check(full, &remove, &[splice(full, "", "  x: 1\n", ""), close(2), close(2)], &[]).is_err());
        // Nothing new inside a word or a comment.
        assert!(check(full, &put, &[line(5)], &[]).is_err());
        assert!(check("ab: 1\n", &put, &[line(1)], &[]).is_err());
    }
}
