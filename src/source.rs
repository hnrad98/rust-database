//! Where a question gets the rows of a table from.

use rayon::prelude::*;

use crate::batch::Batch;
use crate::column_file::{Block, ColumnFile};
use crate::condition::Condition;
use crate::error::Error;
use crate::folder::Folder;
use crate::table::{Column, Stored, Table};
use crate::value::Value;

/// Rows that are read together.
pub struct Source<'a> {
    columns: &'a [Column],
    place: Place<'a>,
    /// How many rows there are, with the deleted ones.
    rows: usize,
    /// Which of the rows don't count any more, in order.
    deleted: Vec<usize>,
}

enum Place<'a> {
    Block(&'a ColumnFile, &'a Block),
    /// The rows that are only in the log so far.
    Recent(&'a [Vec<Value>]),
}

impl<'a> Source<'a> {
    pub fn all(table: &'a Table) -> Vec<Source<'a>> {
        let mut sources = Vec::new();
        for stored in table.files() {
            sources.extend(Source::blocks(stored, table.columns()));
        }
        sources.push(Source {
            columns: table.columns(),
            place: Place::Recent(table.recent_rows()),
            rows: table.recent_rows().len(),
            deleted: Vec::new(),
        });
        sources
    }

    fn blocks(stored: &'a Stored, columns: &'a [Column]) -> Vec<Source<'a>> {
        let mut sources = Vec::new();
        let mut first = 0;
        for block in &stored.file.blocks {
            let deleted = stored.deleted.range(first..first + block.rows);
            sources.push(Source {
                columns,
                place: Place::Block(&stored.file, block),
                rows: block.rows,
                deleted: deleted.map(|row| row - first).collect(),
            });
            first += block.rows;
        }
        sources
    }

    /// Whether the condition can be true for any row in it.
    pub fn is_possible(&self, condition: Option<&Condition>) -> bool {
        match (&self.place, condition) {
            (Place::Block(_, block), Some(condition)) => condition.is_possible(block),
            _ => true,
        }
    }

    /// The block, if every row in it still counts.
    pub fn whole_block(&self) -> Option<&Block> {
        match self.place {
            Place::Block(_, block) if self.deleted.is_empty() => Some(block),
            _ => None,
        }
    }

    pub fn read(&self, folder: &dyn Folder, needed: &[bool]) -> Result<Batch, Error> {
        match self.place {
            Place::Block(file, block) => file.read_block(folder, block, self.columns, needed),
            Place::Recent(rows) => Ok(Batch::from_rows(rows, self.columns, needed)),
        }
    }

    /// The rows that aren't deleted and for which the condition is true.
    pub fn wanted_rows(
        &self,
        batch: &Batch,
        condition: Option<&Condition>,
    ) -> Result<Vec<usize>, Error> {
        let mut rows: Vec<usize> = (0..self.rows).collect();
        if !self.deleted.is_empty() {
            // Both are in order, so the next deleted row is the only one to look at.
            let mut deleted = self.deleted.iter().peekable();
            rows.retain(|row| deleted.next_if_eq(&row).is_none());
        }
        match condition {
            Some(condition) => condition.filter(batch, &rows),
            None => Ok(rows),
        }
    }

    /// Complete rows, without the deleted ones.
    fn complete_rows(&self, folder: &dyn Folder) -> Result<Vec<Vec<Value>>, Error> {
        let batch = self.read(folder, &vec![true; self.columns.len()])?;
        let mut rows = Vec::new();
        for row in self.wanted_rows(&batch, None)? {
            let columns = 0..self.columns.len();
            rows.push(columns.map(|c| batch.column(c).value(row)).collect());
        }
        Ok(rows)
    }
}

/// The places of all rows for which the condition is true, in order.
pub fn find(
    table: &Table,
    folder: &dyn Folder,
    condition: Option<&Condition>,
) -> Result<Vec<usize>, Error> {
    let mut needed = vec![false; table.columns().len()];
    if let Some(condition) = condition {
        condition.mark_columns(&mut needed);
    }
    let sources = Source::all(table);
    let results: Vec<_> = sources
        .par_iter()
        .map(|source| {
            if !source.is_possible(condition) {
                return Ok(Vec::new());
            }
            source.wanted_rows(&source.read(folder, &needed)?, condition)
        })
        .collect();

    let mut places = Vec::new();
    let mut first = 0;
    for (source, rows) in sources.iter().zip(results) {
        places.extend(rows?.into_iter().map(|row| first + row));
        first += source.rows;
    }
    Ok(places)
}

/// The rows of one file, without the deleted ones. A block is only read when it's needed.
pub fn rows_of_file<'a>(
    stored: &'a Stored,
    columns: &'a [Column],
    folder: &'a dyn Folder,
) -> impl Iterator<Item = Result<Vec<Value>, Error>> + 'a {
    let sources = Source::blocks(stored, columns).into_iter();
    sources.flat_map(|source| match source.complete_rows(folder) {
        Ok(rows) => rows.into_iter().map(Ok).collect(),
        Err(error) => vec![Err(error)],
    })
}
