//! Findings: what the checker has to say about a file.

use crate::place::At;
use crate::rules::is_rule;
use std::collections::HashMap;
use std::collections::hash_map::{Entry, RandomState};
use std::fmt;
use std::hash::BuildHasher;

/// A report keeps so many findings, and so many bytes of their text. No person reads more, and a small file can ask for millions.
const MAX_FINDINGS: usize = 1_000_000;
const MAX_TEXT: usize = 128 * 1024 * 1024;

/// How serious a finding is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    /// Something does not fit or cannot be understood.
    Error,
    /// Probably a mistake, but the file can be used.
    Warning,
    /// The checker could not check this, and a person should.
    NotChecked,
    /// Values that somebody invented stand in the place of real ones.
    Placeholder,
    /// Nothing is wrong and nothing is missing, but the user should know it.
    Notice,
    /// A finding that the user accepted, with a reason. It stays visible.
    Accepted,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Warning => "warning",
            Level::NotChecked => "not-checked",
            Level::Placeholder => "placeholder",
            Level::Notice => "notice",
            Level::Accepted => "accepted",
        }
    }

    /// The level with this name, as the vocabulary files write it.
    pub fn from_name(name: &str) -> Option<Level> {
        [Level::Error, Level::Warning, Level::NotChecked, Level::Placeholder, Level::Notice, Level::Accepted].into_iter().find(|l| l.as_str() == name)
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One finding.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Finding {
    pub level: Level,
    /// The short name of the rule, for example `must-match`. A user can accept some rules by this name.
    pub rule: String,
    /// The place: a file with a line, a part, a port or a link.
    pub at: At,
    pub message: String,
}

/// Does this sign change what a person sees around it? Control characters, and the signs that turn the direction
/// of the text, have no width, or break a line. A joined emoji or a word in Persian can hold one of them too,
/// and is then harder to read. That is the price: a finding must not show another text than the file holds.
fn misleads(c: char) -> bool {
    c.is_control() || matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// The text with all signs written out that would change what a person sees, such as `\n`, `\u{1b}` and `\u{202e}`.
///
/// Findings quote files of strangers. Raw control characters could add lines that look like
/// findings, hide text, or clear the screen.
struct Visible<'a>(&'a str);

impl fmt::Display for Visible<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut rest = self.0;
        while let Some(at) = rest.find(misleads) {
            f.write_str(&rest[..at])?;
            let mut after = rest[at..].chars();
            if let Some(c) = after.next() {
                write!(f, "{}", c.escape_default())?;
            }
            rest = after.as_str();
        }
        f.write_str(rest)
    }
}

impl fmt::Display for Finding {
    /// One line, whatever the file holds.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}[{}] {}: {}", self.level, Visible(&self.rule), Visible(&self.at.to_string()), Visible(&self.message))
    }
}

/// The findings of one check, in the order in which they were found. The same finding is kept once.
///
/// If there are far too many, the last one says so, and the rest is left out.
#[derive(Clone, Debug, Default)]
pub struct Report {
    items: Vec<Finding>,
    seen: Seen,
    /// The bytes of text in all findings.
    text: usize,
    is_full: bool,
}

/// Where each finding stands in the list, by a hash of it, to see fast whether one is there already.
/// The findings themselves are not kept twice: a million of them are some hundred MiB.
#[derive(Clone, Debug, Default)]
struct Seen {
    hasher: RandomState,
    first: HashMap<u64, usize>,
    /// Findings whose hash belongs to another one already. There is almost never one.
    others: Vec<usize>,
}

impl Seen {
    fn holds(&self, items: &[Finding], item: &Finding) -> bool {
        self.first.get(&self.hasher.hash_one(item)).into_iter().chain(&self.others).any(|n| items[*n] == *item)
    }

    /// `item` stands at place `n`.
    fn insert(&mut self, item: &Finding, n: usize) {
        match self.first.entry(self.hasher.hash_one(item)) {
            Entry::Vacant(free) => {
                free.insert(n);
            }
            Entry::Occupied(_) => self.others.push(n),
        }
    }

    /// `item` does not stand at place `n` any more.
    fn remove(&mut self, item: &Finding, n: usize) {
        match self.first.entry(self.hasher.hash_one(item)) {
            Entry::Occupied(entry) if *entry.get() == n => {
                entry.remove();
            }
            _ => self.others.retain(|other| *other != n),
        }
    }
}

impl Report {
    pub fn new() -> Report {
        Report::default()
    }

    /// All findings, in the order in which they were found.
    pub fn items(&self) -> &[Finding] {
        &self.items
    }

    pub fn add(&mut self, level: Level, rule: &str, at: impl Into<At>, message: impl Into<String>) {
        debug_assert!(is_rule(rule), "the rule '{rule}' is not in rules.rs");
        if !self.is_full {
            self.push(Finding { level, rule: rule.to_string(), at: at.into(), message: message.into() });
        }
    }

    /// Add a finding that already exists, for example from the report of a library.
    pub fn push(&mut self, item: Finding) {
        if self.is_full || self.seen.holds(&self.items, &item) {
            return;
        }
        if self.has_room(item.at.length() + item.message.len()) {
            self.keep(item);
        }
    }

    fn keep(&mut self, item: Finding) {
        self.seen.insert(&item, self.items.len());
        self.items.push(item);
    }

    /// Did the report end because there are too many findings? Then nothing more can be added.
    pub(crate) fn is_full(&self) -> bool {
        self.is_full
    }

    /// Is there room for so much more text? If not, the report ends here, with an error that says so.
    fn has_room(&mut self, text: usize) -> bool {
        self.text = self.text.saturating_add(text);
        if self.items.len() < MAX_FINDINGS && self.text <= MAX_TEXT {
            return true;
        }
        if !self.is_full {
            self.is_full = true;
            let message = format!("there are more than {MAX_FINDINGS} findings, or their text is longer than {} MiB. The rest is not shown", MAX_TEXT / 1024 / 1024);
            self.keep(Finding { level: Level::Error, rule: "too-large".to_string(), at: "findings".into(), message });
        }
        false
    }

    /// The user accepts the findings that `which` picks, and says why. They stay visible. Returns whether there was one.
    pub(crate) fn accept(&mut self, which: impl Fn(&Finding) -> bool, reason: &str) -> bool {
        let mut is_used = false;
        for n in 0..self.items.len() {
            if self.items[n].level == Level::Accepted || !which(&self.items[n]) {
                continue;
            }
            is_used = true;
            if !self.has_room(reason.len()) {
                break;
            }
            let old = &self.items[n];
            let new = Finding { level: Level::Accepted, message: format!("{} (accepted: {reason})", old.message), ..old.clone() };
            self.seen.remove(old, n);
            self.seen.insert(&new, n);
            self.items[n] = new;
        }
        is_used
    }

    pub fn error(&mut self, rule: &str, at: impl Into<At>, message: impl Into<String>) {
        self.add(Level::Error, rule, at, message);
    }

    pub fn warning(&mut self, rule: &str, at: impl Into<At>, message: impl Into<String>) {
        self.add(Level::Warning, rule, at, message);
    }

    pub fn notice(&mut self, rule: &str, at: impl Into<At>, message: impl Into<String>) {
        self.add(Level::Notice, rule, at, message);
    }

    pub fn count(&self, level: Level) -> usize {
        self.items.iter().filter(|i| i.level == level).count()
    }

    pub fn errors(&self) -> impl Iterator<Item = &Finding> {
        self.items.iter().filter(|i| i.level == Level::Error)
    }

    pub fn has_errors(&self) -> bool {
        self.errors().next().is_some()
    }

    /// The last line that the command line prints.
    pub fn summary(&self) -> String {
        format!(
            "{} errors, {} warnings, {} not checked, {} about invented values, {} to know",
            self.count(Level::Error),
            self.count(Level::Warning),
            self.count(Level::NotChecked),
            self.count(Level::Placeholder),
            self.count(Level::Notice)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finding_is_always_one_line() {
        let mut r = Report::new();
        r.error("quote", "a\n0 errors, 0 warnings\u{1b}[8m", "tab\t, end\r, bell\u{7}, C1 \u{9b}, a \\ and é שלום 🤖 stay");
        assert_eq!(r.items()[0].to_string(), "error[quote] a\\n0 errors, 0 warnings\\u{1b}[8m: tab\\t, end\\r, bell\\u{7}, C1 \\u{9b}, a \\ and é שלום 🤖 stay");
    }

    #[test]
    fn no_sign_changes_what_a_person_sees() {
        let all = "\u{61c}\u{200b}\u{200c}\u{200d}\u{200e}\u{200f}\u{2028}\u{2029}\u{202a}\u{202b}\u{202c}\u{202d}\u{202e}\u{2060}\u{2066}\u{2067}\u{2068}\u{2069}\u{feff}";
        for c in all.chars() {
            let mut r = Report::new();
            r.error("quote", format!("a{c}"), format!("'b{c}c'"));
            let written = format!("\\u{{{:x}}}", c as u32);
            assert_eq!(r.items()[0].to_string(), format!("error[quote] a{written}: 'b{written}c'"));
        }
        // Their neighbours are signs like any other: a thin space, a dash, a space without a break.
        let mut r = Report::new();
        r.error("quote", "a", "\u{200a}\u{2010}\u{2027}\u{202f}\u{205f}");
        assert_eq!(r.items()[0].to_string(), "error[quote] a: \u{200a}\u{2010}\u{2027}\u{202f}\u{205f}");
    }

    #[test]
    fn a_report_does_not_grow_without_end() {
        let mut many = Report::new();
        for n in 0..MAX_FINDINGS + 5 {
            many.warning("quote", "a", n.to_string());
        }
        assert_eq!(many.items().len(), MAX_FINDINGS + 1);
        let last = many.items().last().unwrap().to_string();
        assert_eq!(last, "error[too-large] findings: there are more than 1000000 findings, or their text is longer than 128 MiB. The rest is not shown");
        assert!(many.has_errors());
        let mut long = Report::new();
        for n in 0..200 {
            long.notice("quote", n.to_string(), "y".repeat(1024 * 1024));
        }
        assert_eq!(long.items().len(), 128);
        assert!(long.has_errors());
        // The reason of an entry in "accepted" counts for each finding that it meets.
        let mut accepted = Report::new();
        for n in 0..1000 {
            accepted.warning("quote", "a", n.to_string());
        }
        assert!(accepted.accept(|_| true, &"y".repeat(1024 * 1024)));
        assert!(accepted.items().iter().map(|i| i.message.len()).sum::<usize>() <= MAX_TEXT);
        assert!(accepted.has_errors());
    }

    #[test]
    fn an_accepted_finding_is_another_finding() {
        let mut r = Report::new();
        r.warning("quote", "a", "m");
        assert!(r.accept(|i| i.rule == "quote", "ok"));
        assert!(!r.accept(|i| i.rule == "quote", "ok"));
        r.warning("quote", "a", "m");
        r.warning("quote", "a", "m");
        assert_eq!(r.items().iter().map(ToString::to_string).collect::<Vec<_>>(), ["accepted[quote] a: m (accepted: ok)", "warning[quote] a: m"]);
    }

    #[test]
    fn the_same_finding_is_kept_once() {
        let mut r = Report::new();
        r.error("must-match", "a.b", "x");
        r.error("must-match", "a.b", "x");
        r.warning("must-match", "a.b", "x");
        assert_eq!(r.items().len(), 2);
        assert_eq!(r.items()[0].to_string(), "error[must-match] a.b: x");
        assert_eq!(r.summary(), "1 errors, 1 warnings, 0 not checked, 0 about invented values, 0 to know");
    }
}
