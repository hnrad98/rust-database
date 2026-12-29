use std::io;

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
