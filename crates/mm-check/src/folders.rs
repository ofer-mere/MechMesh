//! Files on this PC: where a name in a file may lead, and how much is read.
//!
//! Libraries and projects come from strangers. A name in one of their files must not make the
//! checker read other files of this PC, wait for ever, or fill its memory. So every name goes
//! through [`contained`] or [`inside`], and every file is read with [`read_file`].

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};

const MIB: u64 = 1024 * 1024;
/// The largest YAML file that is read.
pub(crate) const MAX_YAML: u64 = 8 * MIB;
/// The largest stored copy of a source, and the largest file with a list of messages.
pub(crate) const MAX_STORED: u64 = 64 * MIB;

/// Why a name in a file leads to nothing that can be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NoPath {
    /// It leaves the folder: with `..`, as an absolute path, or through a symbolic link.
    Outside,
    /// There is nothing with this name.
    Missing,
    /// The system does not let the checker look.
    Unreadable(String),
}

/// What `name` means in `folder`. It must stay in this folder, also when all symbolic links are followed.
///
/// A name that leaves the folder is refused before anything on the disk is touched, so the answer
/// never tells whether a file outside exists.
pub(crate) fn contained(folder: &Path, name: impl AsRef<Path>) -> Result<PathBuf, NoPath> {
    let mut plain = PathBuf::new();
    for part in name.as_ref().components() {
        match part {
            Component::Normal(part) => plain.push(part),
            Component::CurDir => {}
            Component::ParentDir if plain.pop() => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return Err(NoPath::Outside),
        }
    }
    let real = |path: &Path| match path.canonicalize() {
        Ok(real) => Ok(real),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Err(NoPath::Missing),
        Err(e) => Err(NoPath::Unreadable(e.to_string())),
    };
    let path = real(&folder.join(plain))?;
    if path.starts_with(real(folder)?) { Ok(path) } else { Err(NoPath::Outside) }
}

/// A file that a definition names. The name counts from the folder of `library.yaml`, and the file must stay in it.
pub(crate) fn inside(folder: &Path, name: &str) -> Result<PathBuf, String> {
    let missing = || format!("there is no file '{name}' in the folder of the library");
    match contained(folder, name) {
        Ok(path) if path.is_file() => Ok(path),
        Ok(_) | Err(NoPath::Missing) => Err(missing()),
        Err(NoPath::Outside) => Err(outside_library(name)),
        Err(NoPath::Unreadable(why)) => Err(format!("'{name}' cannot be read: {why}")),
    }
}

/// The message for a name that leaves the folder of a library.
pub(crate) fn outside_library(name: &str) -> String {
    format!("'{name}' is outside the folder of the library. A shared library would not work on another PC")
}

/// Why a file was not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NotRead {
    /// It is larger than the limit. The text says how large a file may be.
    TooLarge(String),
    /// Anything else, as the system says it.
    Unreadable(String),
}

/// The bytes of a normal file. Never more than `limit`, and never from a device or a pipe, which may have no end.
pub(crate) fn read_file(path: &Path, limit: u64) -> Result<Vec<u8>, NotRead> {
    let no = |e: std::io::Error| NotRead::Unreadable(e.to_string());
    // To open a pipe can already wait for ever, so look first.
    if !std::fs::metadata(path).map_err(no)?.is_file() {
        return Err(NotRead::Unreadable("it is not a normal file".to_string()));
    }
    let mut bytes = Vec::new();
    // The size on the disk is only a promise. What is read is what counts.
    File::open(path).map_err(no)?.take(limit + 1).read_to_end(&mut bytes).map_err(no)?;
    if bytes.len() as u64 > limit {
        return Err(NotRead::TooLarge(format!("the file is larger than {} MiB, and that is the limit for a file of this kind", limit / MIB)));
    }
    Ok(bytes)
}

/// The names of the `*.yaml` files in `part`, a folder of the library in `folder`, sorted. None if there is no such folder.
pub(crate) fn yaml_files(folder: &Path, part: &str) -> Result<Vec<PathBuf>, String> {
    let path = match contained(folder, part) {
        Ok(path) => path,
        Err(NoPath::Missing) => return Ok(Vec::new()),
        Err(NoPath::Outside) => return Err(outside_library(part)),
        Err(NoPath::Unreadable(why)) => return Err(format!("the folder cannot be read: {why}")),
    };
    let entries = std::fs::read_dir(path).and_then(Iterator::collect::<Result<Vec<_>, _>>).map_err(|e| format!("the folder cannot be read: {e}"))?;
    let mut files: Vec<PathBuf> = entries.iter().map(|entry| Path::new(part).join(entry.file_name())).filter(|name| name.to_string_lossy().ends_with(".yaml")).collect();
    files.sort();
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::folder;
    use std::fs;

    #[test]
    fn a_name_must_stay_in_its_folder() {
        let top = folder("contained");
        fs::create_dir_all(top.join("lib/files")).unwrap();
        fs::create_dir_all(top.join("lib2")).unwrap();
        for file in ["lib/files/a.txt", "secret", "lib2/b.txt"] {
            fs::write(top.join(file), "x").unwrap();
        }
        let lib = top.join("lib");
        assert_eq!(contained(&lib, "files/a.txt"), Ok(lib.join("files/a.txt")));
        assert_eq!(contained(&lib, "./files/../files/a.txt"), Ok(lib.join("files/a.txt")));
        assert_eq!(contained(&lib, "files/b.txt"), Err(NoPath::Missing));
        assert_eq!(contained(&lib, "files/a.txt/b"), Err(NoPath::Missing));
        // The answer is the same for a file that is there and one that is not.
        for name in ["../secret", "../nothing", "files/../../secret", "/etc/passwd", "/nothing", "..", "nothing/../../secret", "../lib2/b.txt"] {
            assert_eq!(contained(&lib, name), Err(NoPath::Outside), "{name}");
            assert_eq!(inside(&lib, name).unwrap_err(), outside_library(name));
        }
        assert!(matches!(contained(&lib, "a\0b"), Err(NoPath::Unreadable(_))));
        assert_eq!(inside(&lib, "files/b.txt").unwrap_err(), "there is no file 'files/b.txt' in the folder of the library");
        assert_eq!(inside(&lib, "files").unwrap_err(), "there is no file 'files' in the folder of the library");
        fs::remove_dir_all(top).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_symbolic_link_must_not_lead_out() {
        use std::os::unix::fs::symlink;
        let top = folder("links");
        fs::create_dir_all(top.join("lib/files")).unwrap();
        fs::create_dir_all(top.join("other")).unwrap();
        fs::write(top.join("other/a.yaml"), "x").unwrap();
        fs::write(top.join("lib/files/own.txt"), "x").unwrap();
        let lib = top.join("lib");
        symlink(top.join("other/a.yaml"), lib.join("a.yaml")).unwrap();
        symlink(top.join("other"), lib.join("components")).unwrap();
        symlink("files/own.txt", lib.join("own.txt")).unwrap();
        assert_eq!(contained(&lib, "a.yaml"), Err(NoPath::Outside));
        assert_eq!(contained(&lib, "components/a.yaml"), Err(NoPath::Outside));
        assert_eq!(contained(&lib, "own.txt"), Ok(lib.join("files/own.txt")));
        assert_eq!(yaml_files(&lib, "components"), Err(outside_library("components")));
        // The library itself may be reached through a link.
        symlink(&lib, top.join("same")).unwrap();
        assert_eq!(contained(&top.join("same"), "files/own.txt"), Ok(lib.join("files/own.txt")));
        fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn only_normal_files_up_to_the_limit() {
        let top = folder("limit");
        fs::write(top.join("a"), vec![b'x'; 2 * MIB as usize]).unwrap();
        assert_eq!(read_file(&top.join("a"), 2 * MIB).map(|b| b.len() as u64), Ok(2 * MIB));
        assert_eq!(read_file(&top.join("a"), MIB), Err(NotRead::TooLarge("the file is larger than 1 MiB, and that is the limit for a file of this kind".to_string())));
        assert_eq!(read_file(&top, MIB), Err(NotRead::Unreadable("it is not a normal file".to_string())));
        assert!(matches!(read_file(&top.join("b"), MIB), Err(NotRead::Unreadable(_))));
        if Path::new("/dev/zero").exists() {
            assert_eq!(read_file(Path::new("/dev/zero"), MIB), Err(NotRead::Unreadable("it is not a normal file".to_string())));
        }
        fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn the_files_of_a_folder() {
        let top = folder("yaml-files");
        fs::create_dir_all(top.join("components")).unwrap();
        for name in ["b.yaml", "a.yaml", "c.txt"] {
            fs::write(top.join("components").join(name), "x").unwrap();
        }
        fs::write(top.join("links"), "x").unwrap();
        assert_eq!(yaml_files(&top, "components"), Ok(vec![PathBuf::from("components/a.yaml"), PathBuf::from("components/b.yaml")]));
        assert_eq!(yaml_files(&top, "assemblies"), Ok(vec![]));
        assert!(yaml_files(&top, "links").unwrap_err().starts_with("the folder cannot be read: "));
        fs::remove_dir_all(top).unwrap();
    }
}
