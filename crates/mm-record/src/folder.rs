use crate::sink::{FILE_NAME, FileSink, LineSink, cannot};
use mm_contract::SinkError;
use std::fs::{self, File, Metadata};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

/// The folder of one run, held open from the first record to the report.
///
/// A folder can be removed or moved while a run goes on, and on Linux nobody who writes notices it. So whoever says that a recording is
/// stored asks here first: what the user's path names at the end must be the file that was written.
pub struct Folder {
    path: PathBuf,
    recording: File,
    #[cfg(unix)]
    open: File,
}

impl Folder {
    /// Makes [`FILE_NAME`] in this folder. The folder must be new or empty, so that nothing of the user is overwritten
    /// and no file of another run lies beside this one.
    pub fn create(path: &Path) -> Result<(Folder, FileSink), SinkError> {
        let name = path.display().to_string();
        fs::create_dir_all(path).map_err(|e| cannot(&name, &e))?;
        if fs::read_dir(path).map_err(|e| cannot(&name, &e))?.next().is_some() {
            return Err(cannot(&name, &"the folder is not empty. A recording needs a new or an empty folder"));
        }
        #[cfg(unix)]
        let open = File::open(path).map_err(|e| cannot(&name, &e))?;
        let file = File::create_new(path.join(FILE_NAME)).map_err(|e| cannot(&name, &e))?;
        let folder = Folder {
            path: path.to_path_buf(),
            recording: file.try_clone().map_err(|e| cannot(&name, &e))?,
            #[cfg(unix)]
            open,
        };
        Ok((folder, LineSink::new(BufWriter::new(file))))
    }

    /// Whether the recording lies where the user's path says. If not: one sentence.
    pub fn has_the_recording(&self) -> Result<(), String> {
        if self.names(FILE_NAME, &self.recording) { Ok(()) } else { Err("the recording was removed or moved during the run".into()) }
    }

    /// Writes a new file beside the recording: into the folder that was opened at the start, wherever that is now. If it does not lie where the
    /// user's path says afterwards, that is an error too.
    pub fn write_new(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let path = self.inside(name);
        let mut file = File::create_new(&path).map_err(|e| e.to_string())?;
        file.write_all(bytes).and_then(|()| file.flush()).map_err(|e| {
            // Half a file would look like a whole one
            let _ = fs::remove_file(&path);
            e.to_string()
        })?;
        if self.names(name, &file) { Ok(()) } else { Err("the folder was removed or moved during the run".into()) }
    }

    /// Rust's own library cannot make a file in an open folder, but Linux shows every open folder of a process under a path.
    fn inside(&self, name: &str) -> PathBuf {
        #[cfg(target_os = "linux")]
        {
            let open = PathBuf::from(format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(&self.open)));
            if same(fs::metadata(&open), self.open.metadata()) {
                return open.join(name);
            }
        }
        // Elsewhere, and without /proc, by the path. `write_new` looks afterwards where the file is
        self.path.join(name)
    }

    fn names(&self, name: &str, file: &File) -> bool {
        same(fs::metadata(self.path.join(name)), file.metadata())
    }
}

/// Whether both are one file, not only equal ones.
#[cfg(unix)]
fn same(a: std::io::Result<Metadata>, b: std::io::Result<Metadata>) -> bool {
    use std::os::unix::fs::MetadataExt;
    matches!((a, b), (Ok(a), Ok(b)) if (a.dev(), a.ino()) == (b.dev(), b.ino()))
}

/// Rust's own library does not tell the number of a file on Windows. There a file of the same length counts as the same one. A folder with an
/// open file in it cannot be moved on Windows.
#[cfg(not(unix))]
fn same(a: std::io::Result<Metadata>, b: std::io::Result<Metadata>) -> bool {
    matches!((a, b), (Ok(a), Ok(b)) if a.is_file() && a.len() == b.len())
}
