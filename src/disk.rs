use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::path::Path;

use crate::error::Error;

/// What the log needs from a disk. The tests use a pretend one that loses data.
pub trait Disk {
    fn read_all(&mut self) -> io::Result<Vec<u8>>;

    fn append(&mut self, bytes: &[u8]) -> io::Result<()>;

    /// Returns only when everything written so far would survive a power cut.
    fn sync(&mut self) -> io::Result<()>;

    fn truncate(&mut self, length: usize) -> io::Result<()>;
}

/// The file `changes.log` in the folder of the database.
pub struct LogFile {
    file: File,
}

impl LogFile {
    /// Makes the folder and the file if they don't exist yet.
    pub fn open(folder: &Path) -> Result<LogFile, Error> {
        let cant_open = |error: io::Error| Error::CantOpen {
            folder: folder.to_path_buf(),
            reason: error.to_string(),
        };
        if !folder.is_dir() {
            fs::create_dir(folder).map_err(cant_open)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(folder.join("changes.log"))
            .map_err(cant_open)?;

        // The lock is gone when the file is closed, also when the program is killed.
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(Error::InUse(folder.to_path_buf())),
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }

        // A new file is only safe once the folder that lists it is on disk too.
        let folder = folder.canonicalize()?;
        File::open(&folder)?.sync_all()?;
        if let Some(parent) = folder.parent() {
            File::open(parent)?.sync_all()?;
        }
        Ok(LogFile { file })
    }
}

impl Disk for LogFile {
    fn read_all(&mut self) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.file.read_to_end(&mut bytes)?;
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
        let first = LogFile::open(folder.path()).unwrap();
        let error = LogFile::open(folder.path()).err();
        assert_eq!(error, Some(Error::InUse(folder.path().to_path_buf())));

        drop(first);
        assert!(LogFile::open(folder.path()).is_ok());
    }

    #[test]
    fn a_file_is_not_a_folder() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let error = LogFile::open(file.path()).err();
        assert!(matches!(error, Some(Error::CantOpen { .. })));
    }

    #[test]
    fn only_the_last_folder_is_made() {
        let folder = tempfile::tempdir().unwrap();
        assert!(LogFile::open(&folder.path().join("shop")).is_ok());
        let error = LogFile::open(&folder.path().join("typo/shop")).err();
        assert!(matches!(error, Some(Error::CantOpen { .. })));
    }
}
