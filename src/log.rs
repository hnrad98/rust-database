//! The log is a file that only grows. It starts with `HEADER`, and then holds one
//! save after another:
//!
//! | bytes | what                                 |
//! |-------|--------------------------------------|
//! | 4     | `SAVE`                               |
//! | 8     | number of the save: 1, 2, 3, ...     |
//! | 8     | length of the change                 |
//! | 4     | checksum of everything else          |
//! | ...   | the change                           |

use crate::bytes::Reader;
use crate::change::Change;
use crate::column_file;
use crate::error::Error;
use crate::folder::{DiskFile, Folder};

const NAME: &str = "changes.log";
/// The next log, until it's finished and takes the place of the old one.
pub const NEW_NAME: &str = "changes.new";

const HEADER: &[u8] = b"changes2";
const MARK: &[u8] = b"SAVE";

pub struct Log {
    file: Box<dyn DiskFile>,
    next_number: u64,
    size: usize,
    /// The size when it was last started anew. Everything after that may be out of date.
    needed: usize,
    failed: bool,
}

/// What `Log::open` found.
pub struct Opened {
    pub log: Log,
    pub changes: Vec<Change>,
    /// How many bytes of an unfinished last save were removed.
    pub removed: usize,
}

impl Log {
    pub fn open(folder: &dyn Folder) -> Result<Opened, Error> {
        let names = folder.names()?;
        let mut file = if names.iter().any(|name| name == NAME) {
            folder.open(NAME)?
        } else if names.iter().any(|name| column_file::number(name).is_some()) {
            // A new log would make all the rows in those files disappear.
            return Err(Error::MissingFile(NAME.to_string()));
        } else {
            folder.create(NAME)?
        };
        let mut bytes = file.read_all()?;

        // Saves only start after the header is on disk, so a file this short has none.
        if bytes.len() <= HEADER.len() && bytes != HEADER {
            file.truncate(0)?;
            file.append(HEADER)?;
            bytes = HEADER.to_vec();
        }
        let Some(saves) = bytes.strip_prefix(HEADER) else {
            return Err(Error::NotALog);
        };

        let (changes, length) = read_saves(saves)?;
        let removed = saves.len() - length;
        if removed > 0 {
            file.truncate(HEADER.len() + length)?;
        }
        // If the program was killed, its last save may not have reached the disk yet.
        // The same goes for the name, if this log had just taken the place of another.
        file.sync()?;
        folder.sync()?;

        let log = Log {
            file,
            next_number: changes.len() as u64 + 1,
            size: HEADER.len() + length,
            needed: 0,
            failed: false,
        };
        Ok(Opened {
            log,
            changes,
            removed,
        })
    }

    /// Returns only when the change is safely on disk.
    pub fn save(&mut self, change: &Change) -> Result<(), Error> {
        if self.failed {
            return Err(Error::SaveFailedBefore);
        }

        // If a step below fails, half a save may be left in the file. Writing more
        // after it would look like damage, so this stays true until the next opening.
        self.failed = true;
        let save = to_save(self.next_number, change);
        self.file.append(&save)?;
        self.file.sync()?;
        self.failed = false;

        self.next_number += 1;
        self.size += save.len();
        Ok(())
    }

    /// Changing the same row again and again makes the log longer, but not the table. So
    /// this is true when more than half of it may be out of date, and `spare` bytes more.
    pub fn is_too_long(&self, spare: usize) -> bool {
        self.size > 2 * self.needed + spare
    }

    /// Starts a new log with only these changes. The old one stays until the new one is
    /// complete, so it doesn't matter when this is interrupted.
    pub fn replace(&mut self, folder: &dyn Folder, changes: &[Change]) -> Result<(), Error> {
        if self.failed {
            return Err(Error::SaveFailedBefore);
        }

        let mut bytes = HEADER.to_vec();
        for (number, change) in (1..).zip(changes) {
            bytes.extend(to_save(number, change));
        }
        let mut file = folder.create(NEW_NAME)?;
        file.append(&bytes)?;
        file.sync()?;

        // If a step below fails, either of the two logs may be the one we find next time.
        self.failed = true;
        folder.rename(NEW_NAME, NAME)?;
        folder.sync()?;
        self.failed = false;

        self.file = file;
        self.next_number = changes.len() as u64 + 1;
        self.size = bytes.len();
        self.needed = bytes.len();
        Ok(())
    }
}

fn to_save(number: u64, change: &Change) -> Vec<u8> {
    let change = change.to_bytes();
    let number = number.to_le_bytes();
    let length = (change.len() as u64).to_le_bytes();
    let checksum = checksum(&number, &length, &change).to_le_bytes();
    [MARK, &number, &length, &checksum, &change].concat()
}

fn checksum(number: &[u8], length: &[u8], change: &[u8]) -> u32 {
    let mut hasher = crc32fast::Hasher::new();
    hasher.update(number);
    hasher.update(length);
    hasher.update(change);
    hasher.finalize()
}

/// Reads saves from the start until one is missing or broken.
/// Returns the changes and how many bytes they took.
fn read_saves(bytes: &[u8]) -> Result<(Vec<Change>, usize), Error> {
    let mut changes = Vec::new();
    let mut position = 0;
    while let Some(save) = read_save(&bytes[position..]) {
        let expected = changes.len() as u64 + 1;
        let change = Change::from_bytes(save.change);
        match change {
            Some(change) if save.number == expected => changes.push(change),
            _ => return Err(Error::Damaged(expected)),
        }
        position += save.length;
    }

    // Each save waits for the one before it, so only the last can be unfinished.
    // A good save further on means that this one was damaged later.
    let rest = &bytes[position..];
    if (1..rest.len()).any(|start| read_save(&rest[start..]).is_some()) {
        return Err(Error::Damaged(changes.len() as u64 + 1));
    }
    Ok((changes, position))
}

struct Save<'a> {
    number: u64,
    change: &'a [u8],
    length: usize,
}

/// Returns `None` unless the bytes start with a whole save and its checksum is right.
fn read_save(bytes: &[u8]) -> Option<Save<'_>> {
    let mut reader = Reader::new(bytes);
    if reader.take(MARK.len())? != MARK {
        return None;
    }
    let number = reader.u64()?;
    let count = reader.count()?;
    let expected = reader.u32()?;
    let change = reader.take(count)?;

    let found = checksum(&number.to_le_bytes(), &(count as u64).to_le_bytes(), change);
    if found != expected {
        return None;
    }
    Some(Save {
        number,
        change,
        length: MARK.len() + 8 + 8 + 4 + count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::Value;

    fn change(number: i64) -> Change {
        Change::AddRows {
            table: "sales".to_string(),
            rows: vec![vec![Value::Int(number)]],
        }
    }

    fn three_saves() -> Vec<u8> {
        (1..=3)
            .flat_map(|number| to_save(number, &change(number as i64)))
            .collect()
    }

    #[test]
    fn reads_back_every_save() {
        let bytes = three_saves();
        let (changes, length) = read_saves(&bytes).unwrap();
        assert_eq!(changes, [change(1), change(2), change(3)]);
        assert_eq!(length, bytes.len());
    }

    #[test]
    fn an_unfinished_last_save_is_left_out() {
        let bytes = three_saves();
        let one = bytes.len() / 3;
        for length in 2 * one..bytes.len() {
            let (changes, end) = read_saves(&bytes[..length]).unwrap();
            assert_eq!(changes, [change(1), change(2)]);
            assert_eq!(end, 2 * one);
        }
    }

    #[test]
    fn one_wrong_bit_in_an_older_save_is_reported() {
        let bytes = three_saves();
        let one = bytes.len() / 3;
        for position in 0..2 * one {
            for bit in 0..8 {
                let mut damaged = bytes.clone();
                damaged[position] ^= 1 << bit;
                let save = (position / one) as u64 + 1;
                assert_eq!(read_saves(&damaged), Err(Error::Damaged(save)));
            }
        }
    }

    #[test]
    fn a_missing_or_repeated_save_is_reported() {
        let bytes = three_saves();
        let one = bytes.len() / 3;
        let missing = [&bytes[..one], &bytes[2 * one..]].concat();
        assert_eq!(read_saves(&missing), Err(Error::Damaged(2)));

        let repeated = [&bytes[..one], &bytes].concat();
        assert_eq!(read_saves(&repeated), Err(Error::Damaged(2)));
    }
}
