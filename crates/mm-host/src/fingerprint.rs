//! The fingerprint of the code of a behaviour, for the first line of a recording.

use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

/// More code than this in one folder is refused. The number is a choice.
const MOST_BYTES: u64 = 16 * 1024 * 1024;
/// More files and folders than this are refused, because empty ones do not count in the bytes. The number is a choice.
const MOST_NAMES: usize = 10_000;
/// Python's stored translations of source files, `__pycache__/*.pyc`. The Python helper never reads them for code in this folder, so
/// they cannot run and do not count. Every other file in such a folder counts, because Python would run it.
const STORED: &str = "__pycache__";

/// SHA-256 of all files in `folder` and its subfolders, as 64 hexadecimal digits.
///
/// **What is hashed:** the line `mechmesh-code-1` with its line feed; then for each file, in the order of the bytes of its
/// path: the length of the path, the path from `folder` on with `/`, the length of the content, and the content. Each
/// length is a 64-bit number, lowest byte first. Files `__pycache__/*.pyc` are left out. An empty folder does not count.
///
/// A link is refused, because what it leads to could change without a trace. So is everything that is no normal file.
pub(crate) fn fingerprint(folder: &Path) -> Result<String, String> {
    let mut files = vec![];
    let mut names = 0;
    list(folder, "", &mut names, &mut files)?;
    files.sort();
    let mut hash = Sha256::new();
    hash.update(b"mechmesh-code-1\n");
    let mut left = MOST_BYTES;
    for name in &files {
        let mut content = vec![];
        let path = folder.join(name);
        File::open(&path).and_then(|f| f.take(left + 1).read_to_end(&mut content)).map_err(|e| format!("{} cannot be read: {e}", path.display()))?;
        left = left.checked_sub(content.len() as u64).ok_or_else(|| {
            format!(
                "the folder {} holds more than {} MiB, and that is the limit for the code of a behaviour. Put large files into another folder",
                folder.display(),
                MOST_BYTES >> 20
            )
        })?;
        for bytes in [name.as_bytes(), &content] {
            hash.update((bytes.len() as u64).to_le_bytes());
            hash.update(bytes);
        }
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// The files below `folder/inside`, as names from `folder` on.
fn list(folder: &Path, inside: &str, names: &mut usize, files: &mut Vec<String>) -> Result<(), String> {
    let here = folder.join(inside);
    let unreadable = |e| format!("the folder {} cannot be read: {e}", here.display());
    for entry in fs::read_dir(&here).map_err(unreadable)? {
        let entry = entry.map_err(unreadable)?;
        *names += 1;
        if *names > MOST_NAMES {
            return Err(format!("the folder {} holds more than {MOST_NAMES} files, and that is the limit for the code of a behaviour", folder.display()));
        }
        let shown = entry.path();
        let name = entry.file_name().into_string().map_err(|_| format!("the name of {} is not plain text (UTF-8)", shown.display()))?;
        let path = if inside.is_empty() { name.clone() } else { format!("{inside}/{name}") };
        // This kind is that of the entry itself, not of what a link leads to
        let kind = entry.file_type().map_err(|e| format!("{} cannot be read: {e}", shown.display()))?;
        if kind.is_symlink() {
            return Err(format!("{} is a link. The folder of a behaviour's code may hold only normal files, so that every change of the code is seen", shown.display()));
        } else if kind.is_dir() {
            list(folder, &path, names, files)?;
        } else if kind.is_file() {
            let stored = here.file_name().is_some_and(|n| n == STORED) && name.ends_with(".pyc") && !inside.is_empty();
            if !stored {
                files.push(path);
            }
        } else {
            return Err(format!("{} is not a normal file", shown.display()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::folder;

    fn write(folder: &Path, name: &str, content: impl AsRef<[u8]>) {
        let path = folder.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    #[test]
    fn every_change_of_the_code_is_seen() {
        let top = folder("fingerprint");
        write(&top, "reader.py", "import tools.lines");
        write(&top, "tools/lines.py", "a");
        let first = fingerprint(&top).unwrap();
        // Computed with Python's hashlib from the description above
        assert_eq!(first, "eede1ede09257a576e2a84e7f3fb600b9533d4a3deaa4d7432469f672ec5afad");
        write(&top, "__pycache__/reader.pyc", "x");
        write(&top, "tools/__pycache__/lines.pyc", "x");
        assert_eq!(fingerprint(&top).unwrap(), first, "stored translations do not count");

        let mut seen = vec![first.clone()];
        let mut look = |what: &str| {
            let now = fingerprint(&top).unwrap();
            assert!(!seen.contains(&now), "{what}");
            seen.push(now);
        };
        write(&top, "tools/__pycache__/hidden.py", "x");
        assert_ne!(fingerprint(&top).unwrap(), first, "source in such a folder can be imported");
        fs::remove_file(top.join("tools/__pycache__/hidden.py")).unwrap();
        write(&top, "tools/lines.py", "b");
        look("the content of a file that is imported");
        fs::rename(top.join("tools/lines.py"), top.join("tools/line.py")).unwrap();
        look("a name");
        fs::rename(top.join("tools/line.py"), top.join("line.py")).unwrap();
        look("a folder");
        write(&top, "empty", "");
        look("an empty file");
        // The lengths keep these two apart: with the texts alone both would be "empty" + "x"
        write(&top, "empty", "x");
        look("content");
        fs::remove_file(top.join("empty")).unwrap();
        write(&top, "emptyx", "");
        look("a longer name");
        fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn limits() {
        let top = folder("fingerprint-limits");
        write(&top, "a", vec![0; MOST_BYTES as usize - 1]);
        write(&top, "b", "x");
        assert!(fingerprint(&top).is_ok());
        write(&top, "c", "x");
        assert!(fingerprint(&top).unwrap_err().contains("more than 16 MiB"));
        assert!(fingerprint(&top.join("nothing")).is_err());
        fs::remove_dir_all(top).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_refused() {
        let top = folder("fingerprint-link");
        write(&top, "code/a.py", "x");
        write(&top, "other/b.py", "x");
        for (to, name) in [("../other/b.py", "code/b.py"), ("a.py", "code/c.py"), ("../other", "code/__pycache__"), ("nothing", "code/d")] {
            std::os::unix::fs::symlink(to, top.join(name)).unwrap();
            assert!(fingerprint(&top.join("code")).unwrap_err().contains("is a link"), "{name}");
            fs::remove_file(top.join(name)).unwrap();
        }
        // A named pipe: reading it would wait for ever
        assert!(std::process::Command::new("mkfifo").arg(top.join("code/s")).status().unwrap().success());
        assert!(fingerprint(&top.join("code")).unwrap_err().contains("not a normal file"));
        fs::remove_dir_all(top).unwrap();
    }
}
