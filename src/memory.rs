//! A folder that's only in memory, for places without a disk. When it's dropped, the
//! data is gone.

use std::collections::BTreeMap;
use std::io::{self, ErrorKind};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::folder::{DiskFile, Folder};

type Bytes = Arc<Mutex<Vec<u8>>>;

#[derive(Default)]
pub struct MemoryFolder {
    files: Mutex<BTreeMap<String, Bytes>>,
}

impl MemoryFolder {
    /// Puts a file in the folder, for example one that was made by a database on a disk.
    pub fn add(&self, name: &str, bytes: Vec<u8>) {
        let bytes = Arc::new(Mutex::new(bytes));
        self.files().insert(name.to_string(), bytes);
    }

    fn files(&self) -> MutexGuard<'_, BTreeMap<String, Bytes>> {
        self.files.lock().unwrap()
    }
}

impl Folder for MemoryFolder {
    fn names(&self) -> io::Result<Vec<String>> {
        Ok(self.files().keys().cloned().collect())
    }

    fn open(&self, name: &str) -> io::Result<Box<dyn DiskFile>> {
        let bytes = self.files().get(name).cloned();
        let bytes = bytes.ok_or(ErrorKind::NotFound)?;
        Ok(Box::new(MemoryFile { bytes }))
    }

    fn create(&self, name: &str) -> io::Result<Box<dyn DiskFile>> {
        self.add(name, Vec::new());
        self.open(name)
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        let mut files = self.files();
        let bytes = files.remove(from).ok_or(ErrorKind::NotFound)?;
        files.insert(to.to_string(), bytes);
        Ok(())
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        let removed = self.files().remove(name);
        removed.map(|_| ()).ok_or(ErrorKind::NotFound.into())
    }

    /// There's no disk to wait for.
    fn sync(&self) -> io::Result<()> {
        Ok(())
    }
}

struct MemoryFile {
    bytes: Bytes,
}

impl DiskFile for MemoryFile {
    fn read_all(&mut self) -> io::Result<Vec<u8>> {
        Ok(self.bytes.lock().unwrap().clone())
    }

    fn read_part(&self, position: u64, length: usize) -> io::Result<Vec<u8>> {
        let bytes = self.bytes.lock().unwrap();
        let rest = bytes.get(position as usize..);
        let part = rest.and_then(|rest| rest.get(..length));
        Ok(part.ok_or(ErrorKind::UnexpectedEof)?.to_vec())
    }

    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.bytes.lock().unwrap().extend_from_slice(bytes);
        Ok(())
    }

    fn sync(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn truncate(&mut self, length: usize) -> io::Result<()> {
        self.bytes.lock().unwrap().truncate(length);
        Ok(())
    }
}
