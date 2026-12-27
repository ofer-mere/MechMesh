use crate::FILE_NAME;
use mm_contract::{RECORDING, Record};
use std::fmt;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

/// The longest line that is read: 64 MiB. A file without line feeds must not fill the memory. The number is a choice.
pub const LONGEST_LINE: u64 = 64 * 1024 * 1024;

/// Why a file cannot be read as a recording.
#[derive(Debug, PartialEq, Eq)]
pub enum ReadError {
    /// The file system said no, with its words.
    Io(String),
    /// No complete first line: the file is empty, or was cut off before the first record was whole.
    Empty,
    /// The first line is not a `run` record.
    NoRun,
    /// Made in another form of recording than this program reads.
    OtherForm { found: u64 },
    /// This line, from 1, is no record.
    Damaged { line: u64, why: String },
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::Io(why) => write!(f, "the recording cannot be read: {why}"),
            ReadError::Empty => write!(f, "the recording holds no complete line: the run did not finish"),
            ReadError::NoRun => write!(f, "this is not a recording: its first line is not a `run` line"),
            ReadError::OtherForm { found } => write!(f, "this recording has the form {found}; this program reads the form {RECORDING}"),
            ReadError::Damaged { line, why } => write!(f, "the recording is damaged in line {line}: {why}"),
        }
    }
}
impl std::error::Error for ReadError {}

/// Reads a recording record by record, and holds one line at a time.
///
/// Bytes after the last line feed are a line that was cut off: they are not used, and the recording did not finish.
pub struct Reader<R> {
    from: R,
    line: u64,
    buffer: Vec<u8>,
    ended: bool,
    done: bool,
}

impl Reader<BufReader<File>> {
    /// A recording file, or the folder of a run that holds [`FILE_NAME`].
    pub fn open(path: &Path) -> Result<Reader<BufReader<File>>, ReadError> {
        let file = if path.is_dir() { path.join(FILE_NAME) } else { path.to_path_buf() };
        File::open(file).map(|f| Reader::new(BufReader::new(f))).map_err(|e| ReadError::Io(e.to_string()))
    }
}

impl<R: BufRead> Reader<R> {
    pub fn new(from: R) -> Reader<R> {
        Reader { from, line: 0, buffer: vec![], ended: false, done: false }
    }

    /// Whether the `end` line has been read. Ask after [`next`](Reader::next) has answered `None`: false means that the
    /// run did not finish.
    pub fn finished(&self) -> bool {
        self.ended
    }

    /// The number of the line of the last record, from 1.
    pub fn line(&self) -> u64 {
        self.line
    }

    /// The next record. `None`: there is no further complete line.
    #[allow(clippy::should_implement_trait, reason = "an iterator has no way to ask `finished` while it is borrowed")]
    pub fn next(&mut self) -> Result<Option<Record>, ReadError> {
        if self.done {
            return Ok(None);
        }
        self.buffer.clear();
        let read = (&mut self.from).take(LONGEST_LINE + 1).read_until(b'\n', &mut self.buffer).map_err(|e| ReadError::Io(e.to_string()))?;
        if self.buffer.len() as u64 > LONGEST_LINE {
            return Err(ReadError::Damaged { line: self.line + 1, why: "the line is longer than 64 MiB".into() });
        }
        // A cut line makes a recording unfinished. After `end` it is not a cut: the file is damaged
        if self.ended && read > 0 && self.buffer.last() != Some(&b'\n') {
            return Err(ReadError::Damaged { line: self.line + 1, why: "there is something after the `end` line".into() });
        }
        if read == 0 || self.buffer.last() != Some(&b'\n') {
            self.done = true;
            return if self.line == 0 { Err(ReadError::Empty) } else { Ok(None) };
        }
        self.line += 1;
        let line = self.line;
        if self.ended {
            return Err(ReadError::Damaged { line, why: "there is something after the `end` line".into() });
        }
        if line == 1 {
            // Before the whole line is read: a later form may have fields that this program does not know
            let form = serde_json::from_slice::<serde_json::Value>(&self.buffer).ok().and_then(|v| v["run"]["recording"].as_u64());
            if let Some(found) = form.filter(|f| *f != u64::from(RECORDING)) {
                return Err(ReadError::OtherForm { found });
            }
        }
        let record: Record = serde_json::from_slice(&self.buffer).map_err(|e| ReadError::Damaged { line, why: e.to_string() })?;
        match (&record, line) {
            (Record::Run(_), 1) => {}
            (_, 1) => return Err(ReadError::NoRun),
            (Record::Run(_), _) => return Err(ReadError::Damaged { line, why: "a second `run` line".into() }),
            (Record::End(_), _) => self.ended = true,
            _ => {}
        }
        Ok(Some(record))
    }
}
