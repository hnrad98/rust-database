use std::cmp::Ordering;

use rayon::prelude::*;

use crate::batch::Batch;
use crate::column_file::{Block, ColumnFile};
use crate::condition::Condition;
use crate::error::Error;
use crate::expression::Expression;
use crate::folder::Folder;
use crate::group::{Grouping, SourceGroups};
use crate::series::Series;
use crate::table::{Column, Table};
use crate::value::Value;

/// A question that has been checked against its table and is ready to run.
#[derive(Debug, PartialEq)]
pub struct Select {
    pub table: String,
    pub outputs: Vec<Output>,
    pub condition: Option<Condition>,
    /// With this, the outputs and the order are about groups and not about rows.
    pub grouping: Option<Grouping>,
    pub order: Vec<Order>,
    pub limit: Option<usize>,
}

/// One column of the answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub name: String,
    pub expression: Expression,
    pub is_number: bool,
}

impl Output {
    pub fn column(position: usize, column: &Column) -> Output {
        Output {
            name: column.name.clone(),
            expression: Expression::Column(position),
            is_number: column.data_type.is_number(),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Order {
    pub expression: Expression,
    pub descending: bool,
}

/// Something that gives a batch of rows.
enum Source<'a> {
    Block(&'a ColumnFile, &'a Block),
    /// The rows that are only in the log so far.
    Recent,
}

/// A part of the answer, from one batch.
struct Part {
    /// Where each row was found: the source, and the row or group there.
    places: Vec<(usize, usize)>,
    /// What the rows are sorted by.
    keys: Vec<Series>,
    outputs: Vec<Series>,
}

impl Select {
    pub fn run(&self, table: &Table, folder: &dyn Folder) -> Result<Vec<Vec<Value>>, Error> {
        let needed = self.needed_columns(table);
        let mut sources = Vec::new();
        for (file, block) in table.blocks() {
            if self.condition.as_ref().is_none_or(|c| c.is_possible(block)) {
                sources.push(Source::Block(file, block));
            }
        }
        sources.push(Source::Recent);
        let read = |source: &Source| match source {
            Source::Block(file, block) => file.read_block(folder, block, table.columns(), &needed),
            Source::Recent => {
                let rows = table.recent_rows();
                Ok(Batch::from_rows(rows, table.columns(), &needed))
            }
        };

        let parts = match &self.grouping {
            Some(grouping) => self.look_at_groups(grouping, &sources, read)?,
            None => self.look_at_rows(&sources, read)?,
        };
        Ok(self.answer(&parts))
    }

    /// Every core takes a source, makes a part of the answer, and takes the next one. The
    /// parts come in the order of the sources, whichever is ready first.
    fn look_at_rows(
        &self,
        sources: &[Source],
        read: impl Fn(&Source) -> Result<Batch, Error> + Sync,
    ) -> Result<Vec<Part>, Error> {
        let mut parts: Vec<Part> = Vec::new();
        let mut open = sources;
        // Without ORDER BY, the first few rows may be enough. So start with one source, and
        // take twice as many each time.
        let mut count = match (self.order.is_empty(), self.limit) {
            (true, Some(_)) => 1,
            _ => sources.len(),
        };
        while !open.is_empty() && !self.has_enough(&parts) {
            let (next, rest) = open.split_at(count.min(open.len()));
            let results: Vec<_> = next
                .par_iter()
                .enumerate()
                .map(|(number, source)| {
                    let batch = read(source)?;
                    let place = |row| (parts.len() + number, row);
                    self.part(&batch, self.wanted_rows(&batch)?, place)
                })
                .collect();
            for result in results {
                // An error after the last row we need doesn't matter.
                if !self.has_enough(&parts) {
                    parts.push(result?);
                }
            }
            open = rest;
            count *= 2;
        }
        Ok(parts)
    }

    fn look_at_groups(
        &self,
        grouping: &Grouping,
        sources: &[Source],
        read: impl Fn(&Source) -> Result<Batch, Error> + Sync,
    ) -> Result<Vec<Part>, Error> {
        let results: Vec<_> = sources
            .par_iter()
            .map(|source| {
                if let Source::Block(_, block) = source
                    && self.condition.is_none()
                    && let Some(groups) = SourceGroups::from_log(grouping, block)
                {
                    return Ok(groups);
                }
                let batch = read(source)?;
                SourceGroups::new(grouping, &batch, &self.wanted_rows(&batch)?)
            })
            .collect();
        let all: Vec<SourceGroups> = results.into_iter().collect::<Result<_, Error>>()?;

        let batches = grouping.combine(&all)?;
        let results: Vec<_> = batches
            .par_iter()
            .map(|groups| {
                let rows = (0..groups.batch.rows).collect();
                self.part(&groups.batch, rows, |row| groups.places[row])
            })
            .collect();
        results.into_iter().collect()
    }

    /// Sorts the rows of all parts.
    fn answer(&self, parts: &[Part]) -> Vec<Vec<Value>> {
        let mut rows = Vec::new();
        for (number, part) in parts.iter().enumerate() {
            rows.extend((0..part.places.len()).map(|row| (number, row)));
        }
        rows.par_sort_unstable_by(|left, right| {
            let (left_keys, right_keys) = (&parts[left.0].keys, &parts[right.0].keys);
            let order = self.compare_keys(left_keys, left.1, right_keys, right.1);
            // Equal rows stay in the order in which they were found.
            let place = |(part, row): &(usize, usize)| parts[*part].places[*row];
            order.then_with(|| place(left).cmp(&place(right)))
        });
        rows.truncate(self.limit.unwrap_or(usize::MAX));
        let values = |(part, row): (usize, usize)| {
            let outputs = parts[part].outputs.iter();
            outputs.map(|series| series.value(row)).collect()
        };
        rows.into_iter().map(values).collect()
    }

    fn needed_columns(&self, table: &Table) -> Vec<bool> {
        let mut needed = vec![false; table.columns().len()];
        if let Some(grouping) = &self.grouping {
            grouping.mark_columns(&mut needed);
        } else {
            for output in &self.outputs {
                output.expression.mark_columns(&mut needed);
            }
            for order in &self.order {
                order.expression.mark_columns(&mut needed);
            }
        }
        if let Some(condition) = &self.condition {
            condition.mark_columns(&mut needed);
        }
        needed
    }

    /// With ORDER BY, the row that goes first may be the last one we read.
    fn has_enough(&self, parts: &[Part]) -> bool {
        let rows: usize = parts.iter().map(|part| part.places.len()).sum();
        self.order.is_empty() && self.limit.is_some_and(|limit| rows >= limit)
    }

    /// The rows of the batch for which the condition is true.
    fn wanted_rows(&self, batch: &Batch) -> Result<Vec<usize>, Error> {
        let rows: Vec<usize> = (0..batch.rows).collect();
        match &self.condition {
            Some(condition) => condition.filter(batch, &rows),
            None => Ok(rows),
        }
    }

    fn part(
        &self,
        batch: &Batch,
        mut rows: Vec<usize>,
        place: impl Fn(usize) -> (usize, usize),
    ) -> Result<Part, Error> {
        let mut keys = Vec::new();
        for order in &self.order {
            keys.push(order.expression.series(batch, &rows)?);
        }
        if let Some(limit) = self.limit
            && limit < rows.len()
        {
            // Rows that aren't among the first of this batch can't be in the answer.
            let mut first: Vec<usize> = (0..rows.len()).collect();
            first.select_nth_unstable_by(limit, |left, right| {
                let order = self.compare_keys(&keys, *left, &keys, *right);
                order.then(left.cmp(right))
            });
            first.truncate(limit);
            first.sort_unstable();
            keys = keys.iter().map(|series| series.pick(&first)).collect();
            rows = first.iter().map(|row| rows[*row]).collect();
        }

        let mut outputs = Vec::new();
        for output in &self.outputs {
            outputs.push(output.expression.series(batch, &rows)?);
        }
        Ok(Part {
            places: rows.into_iter().map(place).collect(),
            keys,
            outputs,
        })
    }

    /// Which of two rows goes first.
    fn compare_keys(
        &self,
        left: &[Series],
        left_row: usize,
        right: &[Series],
        right_row: usize,
    ) -> Ordering {
        for ((left, right), order) in left.iter().zip(right).zip(&self.order) {
            let result = match (left.is_null(left_row), right.is_null(right_row)) {
                (true, true) => Ordering::Equal,
                // NULL goes last, in both directions.
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    let result = left.order(left_row, right, right_row);
                    if order.descending {
                        result.reverse()
                    } else {
                        result
                    }
                }
            };
            if result.is_ne() {
                return result;
            }
        }
        Ordering::Equal
    }
}
