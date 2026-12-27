use mm_contract::{Record, Sink, SinkError};
use std::fs::{self, File};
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
}

/// A recording in a file.
pub type FileSink = LineSink<BufWriter<File>>;

fn cannot(what: &str, why: &dyn std::fmt::Display) -> SinkError {
    SinkError::CannotWrite(format!("{what}: {why}"))
}

impl FileSink {
    /// Makes [`FILE_NAME`] in this folder. The folder must be new or empty, so that nothing of the user is overwritten
    /// and no file of another run lies beside this one.
    pub fn create(folder: &Path) -> Result<FileSink, SinkError> {
        let name = folder.display().to_string();
        fs::create_dir_all(folder).map_err(|e| cannot(&name, &e))?;
        if fs::read_dir(folder).map_err(|e| cannot(&name, &e))?.next().is_some() {
            return Err(cannot(&name, &"the folder is not empty. A recording needs a new or an empty folder"));
        }
        let file = File::create_new(folder.join(FILE_NAME)).map_err(|e| cannot(&name, &e))?;
        Ok(LineSink::new(BufWriter::new(file)))
    }
}

impl<W: Write> LineSink<W> {
    pub fn new(to: W) -> LineSink<W> {
        LineSink { to, broken: None }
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
        self.attempt(|to| to.write_all(&line))
    }

    fn flush(&mut self) -> Result<(), SinkError> {
        self.attempt(Write::flush)
    }
}
