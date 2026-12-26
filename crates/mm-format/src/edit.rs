//! Changing a few places of a text, and nothing else.
//!
//! This is the interface of the text layer (design of milestone 2, part 2). It is the seam between
//! the layer of meaning (`mm-check`), which decides what must change in the data, and the text, of
//! which it knows nothing. The bodies are not written yet; the cases in `tests/data/edit` say what
//! they must do.

use crate::strict::Step;
use mm_types::Value;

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
pub fn edit(_text: &str, _order: &[&str], _changes: &[Change]) -> Result<Edited, Refused> {
    todo!("written by work package M2-W1b")
}

/// Undo the splices, from the last to the first.
pub fn take_back(_text: &str, _splices: &[Splice]) -> Result<String, Refused> {
    todo!("written by work package M2-W1b")
}

/// `sha256:` and 64 hex digits.
pub fn fingerprint(_bytes: &[u8]) -> String {
    todo!("written by work package M2-W1b")
}
