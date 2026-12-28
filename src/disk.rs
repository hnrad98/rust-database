use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use crate::error::Error;

/// What the database needs from its folder. The tests use a pretend one that loses data.
/// `Sync` means that several cores may read from it at once.
pub trait Folder: Sync {
    fn names(&self) -> io::Result<Vec<String>>;

    fn open(&self, name: &str) -> io::Result<Box<dyn DiskFile>>;

    /// Makes an empty file. If there is one with this name, it's emptied.
    fn create(&self, name: &str) -> io::Result<Box<dyn DiskFile>>;

    /// If there is a file called `to`, this one takes its place in a single step.
    fn rename(&self, from: &str, to: &str) -> io::Result<()>;

    fn remove(&self, name: &str) -> io::Result<()>;

    /// Returns only when new and changed names would survive a power cut.
    fn sync(&self) -> io::Result<()>;
}

pub trait DiskFile {
    fn read_all(&mut self) -> io::Result<Vec<u8>>;

    fn read_part(&self, position: u64, length: usize) -> io::Result<Vec<u8>>;

    fn append(&mut self, bytes: &[u8]) -> io::Result<()>;

    /// Returns only when everything written so far would survive a power cut.
    fn sync(&mut self) -> io::Result<()>;

    fn truncate(&mut self, length: usize) -> io::Result<()>;
}

/// A folder on a real disk, locked for as long as this exists.
pub struct RealFolder {
    path: PathBuf,
    folder: File,
}

impl RealFolder {
    /// Makes the folder if it doesn't exist yet.
    pub fn open(path: &Path) -> Result<RealFolder, Error> {
        let cant_open = |error: io::Error| Error::CantOpen {
            folder: path.to_path_buf(),
            reason: error.to_string(),
        };
        if !path.is_dir() {
            fs::create_dir(path).map_err(cant_open)?;
        }
        let folder = File::open(path).map_err(cant_open)?;

        // The lock is gone when the folder is closed, also when the program is killed.
        match folder.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(Error::InUse(path.to_path_buf())),
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }

        // A new folder is only safe once the folder that lists it is on disk too.
        let path = path.canonicalize()?;
        if let Some(parent) = path.parent() {
            File::open(parent)?.sync_all()?;
        }
        Ok(RealFolder { path, folder })
    }
}

impl Folder for RealFolder {
    fn names(&self) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(&self.path)? {
            names.push(entry?.file_name().to_string_lossy().into_owned());
        }
        Ok(names)
    }

    fn open(&self, name: &str) -> io::Result<Box<dyn DiskFile>> {
        let mut options = OpenOptions::new();
        let file = options.read(true).append(true).open(self.path.join(name))?;
        Ok(Box::new(RealFile { file }))
    }

    fn create(&self, name: &str) -> io::Result<Box<dyn DiskFile>> {
        let path = self.path.join(name);
        File::create(&path)?;
        self.open(name)
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        fs::rename(self.path.join(from), self.path.join(to))
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        fs::remove_file(self.path.join(name))
    }

    fn sync(&self) -> io::Result<()> {
        self.folder.sync_all()
    }
}

struct RealFile {
    file: File,
}

impl DiskFile for RealFile {
    fn read_all(&mut self) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.file.read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    fn read_part(&self, position: u64, length: usize) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; length];
        self.file.read_exact_at(&mut bytes, position)?;
        Ok(bytes)
    }

    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.file.write_all(bytes)
    }

    fn sync(&mut self) -> io::Result<()> {
        self.file.sync_all()
    }

    fn truncate(&mut self, length: usize) -> io::Result<()> {
        self.file.set_len(length as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_can_only_be_open_once() {
        let folder = tempfile::tempdir().unwrap();
        let first = RealFolder::open(folder.path()).unwrap();
        let error = RealFolder::open(folder.path()).err();
        assert_eq!(error, Some(Error::InUse(folder.path().to_path_buf())));

        drop(first);
        assert!(RealFolder::open(folder.path()).is_ok());
    }

    #[test]
    fn a_file_is_not_a_folder() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let error = RealFolder::open(file.path()).err();
        assert!(matches!(error, Some(Error::CantOpen { .. })));
    }

    #[test]
    fn only_the_last_folder_is_made() {
        let folder = tempfile::tempdir().unwrap();
        assert!(RealFolder::open(&folder.path().join("shop")).is_ok());
        let error = RealFolder::open(&folder.path().join("typo/shop")).err();
        assert!(matches!(error, Some(Error::CantOpen { .. })));
    }
}
