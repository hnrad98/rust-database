//! A column file holds many rows and never changes. The rows are cut into blocks, and
//! in a block every column is one piece, so a question reads only what it needs. The
//! file is just these pieces. Where each one starts is written in the log.

use std::io::ErrorKind;

use crate::disk::Folder;
use crate::error::Error;
use crate::pack::{pack, unpack};
use crate::table::Column;
use crate::value::Value;

/// How many rows go in a block, and how many new rows the log keeps before they move.
pub const BLOCK_ROWS: usize = 65_536;

/// The files are called `1.columns`, `2.columns` and so on.
pub fn name(number: u64) -> String {
    format!("{number}.columns")
}

/// Returns `None` if this isn't the name of a column file.
pub fn number(name: &str) -> Option<u64> {
    name.strip_suffix(".columns")?.parse().ok()
}

#[derive(Debug, Clone, PartialEq)]
pub struct ColumnFile {
    pub name: String,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub rows: usize,
    /// One for each column of the table.
    pub pieces: Vec<Piece>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub position: u64,
    pub length: usize,
    pub checksum: u32,
}

impl ColumnFile {
    /// Returns only when the file is safely on disk. It doesn't count until it's in the log.
    pub fn write(
        folder: &dyn Folder,
        name: &str,
        columns: &[Column],
        block_rows: usize,
        mut rows: impl Iterator<Item = Result<Vec<Value>, Error>>,
    ) -> Result<ColumnFile, Error> {
        let mut file = folder.create(name)?;
        let mut blocks = Vec::new();
        let mut position = 0;
        loop {
            let next = rows.by_ref().take(block_rows);
            let next = next.collect::<Result<Vec<_>, Error>>()?;
            if next.is_empty() {
                break;
            }

            let mut pieces = Vec::new();
            for (number, column) in columns.iter().enumerate() {
                let values: Vec<&Value> = next.iter().map(|row| &row[number]).collect();
                let bytes = pack(&values, column.data_type);
                file.append(&bytes)?;
                pieces.push(Piece {
                    position,
                    length: bytes.len(),
                    checksum: crc32fast::hash(&bytes),
                });
                position += bytes.len() as u64;
            }
            blocks.push(Block {
                rows: next.len(),
                pieces,
            });
        }
        file.sync()?;
        folder.sync()?;
        Ok(ColumnFile {
            name: name.to_string(),
            blocks,
        })
    }

    pub fn row_count(&self) -> usize {
        self.blocks.iter().map(|block| block.rows).sum()
    }

    /// Reads the needed columns of one block. Each comes with its position in the table.
    pub fn read_block(
        &self,
        folder: &dyn Folder,
        block: &Block,
        columns: &[Column],
        needed: &[bool],
    ) -> Result<Vec<(usize, Vec<Value>)>, Error> {
        let file = folder.open(&self.name)?;
        let mut found = Vec::new();
        for (number, column) in columns.iter().enumerate() {
            if !needed[number] {
                continue;
            }
            let piece = &block.pieces[number];
            let damaged = || Error::DamagedColumn {
                column: column.name.clone(),
                file: self.name.clone(),
            };
            let bytes = match file.read_part(piece.position, piece.length) {
                Err(error) if error.kind() == ErrorKind::UnexpectedEof => return Err(damaged()),
                result => result?,
            };
            if crc32fast::hash(&bytes) != piece.checksum {
                return Err(damaged());
            }
            let values = unpack(&bytes, column.data_type, block.rows).ok_or_else(damaged)?;
            found.push((number, values));
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk::RealFolder;
    use crate::value::DataType;

    #[test]
    fn reads_back_only_the_columns_we_ask_for() {
        let place = tempfile::tempdir().unwrap();
        let folder = RealFolder::open(place.path()).unwrap();
        let columns = ["id", "size"].map(|name| Column {
            name: name.to_string(),
            data_type: DataType::Int,
        });
        let rows = (0..10).map(|id| Ok(vec![Value::Int(id), Value::Int(id * 100)]));
        let file = ColumnFile::write(&folder, "1.columns", &columns, 4, rows).unwrap();
        assert_eq!(file.row_count(), 10);

        let sizes: Vec<usize> = file.blocks.iter().map(|block| block.rows).collect();
        assert_eq!(sizes, [4, 4, 2]);

        let last = file.read_block(&folder, &file.blocks[2], &columns, &[false, true]);
        let expected = vec![(1, vec![Value::Int(800), Value::Int(900)])];
        assert_eq!(last, Ok(expected));
    }
}
