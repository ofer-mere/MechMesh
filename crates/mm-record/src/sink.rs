use crate::Folder;
use mm_contract::{Record, Sink, SinkError};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

/// The name of the recording inside the folder of a run.
pub const FILE_NAME: &str = "recording.jsonl";

/// Keeps the records as they are. For tests, and for whoever wants them without a file.
#[derive(Debug, Default)]
pub struct MemorySink {
    pub records: Vec<Record>,
}

impl Sink for MemorySink {
    fn put(&mut self, record: &Record) -> Result<(), SinkError> {
        self.records.push(record.clone());
        Ok(())
    }

    fn flush(&mut self) -> Result<(), SinkError> {
        Ok(())
    }
}

/// Writes one line a record.
///
/// **After the first failure it writes nothing more** and every call answers with the same error. Otherwise a half line
/// could be followed by a whole one.
pub struct LineSink<W> {
    to: W,
    broken: Option<SinkError>,
    through: bool,
}

/// A recording in a file.
pub type FileSink = LineSink<BufWriter<File>>;

pub(crate) fn cannot(what: &str, why: &dyn std::fmt::Display) -> SinkError {
    SinkError::CannotWrite(format!("{what}: {why}"))
}

impl FileSink {
    /// As [`Folder::create`], for whoever does not ask at the end where the recording is.
    pub fn create(folder: &Path) -> Result<FileSink, SinkError> {
        Folder::create(folder).map(|(_, sink)| sink)
    }
}

impl<W: Write> LineSink<W> {
    pub fn new(to: W) -> LineSink<W> {
        LineSink { to, broken: None, through: false }
    }

    /// Hands every line on at once, and holds none back until the next [`flush`](Sink::flush). For a run that can be left behind or ended by
    /// force: what it had recorded is in the file then. It costs one call of the system for each record.
    pub fn write_through(mut self) -> LineSink<W> {
        self.through = true;
        self
    }

    /// What it wrote to.
    pub fn into_inner(self) -> W {
        self.to
    }

    fn attempt(&mut self, act: impl FnOnce(&mut W) -> std::io::Result<()>) -> Result<(), SinkError> {
        if let Some(broken) = &self.broken {
            return Err(broken.clone());
        }
        act(&mut self.to).map_err(|e| {
            let error = cannot("writing", &e);
            self.broken = Some(error.clone());
            error
        })
    }
}

impl<W: Write + Send> Sink for LineSink<W> {
    fn put(&mut self, record: &Record) -> Result<(), SinkError> {
        let mut line = serde_json::to_vec(record).map_err(|e| cannot("writing a record", &e))?;
        line.push(b'\n');
        let through = self.through;
        self.attempt(|to| to.write_all(&line).and_then(|()| if through { to.flush() } else { Ok(()) }))
    }

    fn flush(&mut self) -> Result<(), SinkError> {
        self.attempt(Write::flush)
    }
}
