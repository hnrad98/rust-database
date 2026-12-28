use std::cmp::Ordering;

use crate::batch::Batch;
use crate::condition::Condition;
use crate::disk::Folder;
use crate::error::Error;
use crate::expression::Expression;
use crate::group::{Grouping, Groups};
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

/// The answer so far.
#[derive(Default)]
struct Found {
    parts: Vec<Part>,
    /// Which part each row is in, and where.
    rows: Vec<(usize, usize)>,
}

/// The rows that one batch gave.
struct Part {
    /// What the rows are sorted by.
    keys: Vec<Series>,
    outputs: Vec<Series>,
}

impl Select {
    pub fn run(&self, table: &Table, folder: &dyn Folder) -> Result<Vec<Vec<Value>>, Error> {
        let needed = self.needed_columns(table);
        let mut groups = self.grouping.as_ref().map(Groups::new);
        let mut found = Found::default();
        for (file, block) in table.blocks() {
            if self.has_enough(&found) {
                break;
            }
            if let Some(condition) = &self.condition
                && !condition.is_possible(block)
            {
                continue;
            }
            let batch = file.read_block(folder, block, table.columns(), &needed)?;
            self.look_at(&batch, &mut groups, &mut found)?;
        }
        if !self.has_enough(&found) {
            let recent = Batch::from_rows(table.recent_rows(), table.columns(), &needed);
            self.look_at(&recent, &mut groups, &mut found)?;
        }
        if let Some(groups) = groups {
            let batch = groups.finish()?;
            self.add_to_answer(&batch, (0..batch.rows).collect(), &mut found)?;
        }

        let Found { parts, mut rows } = found;
        rows.sort_unstable_by(|left, right| {
            let (left_keys, right_keys) = (&parts[left.0].keys, &parts[right.0].keys);
            let order = self.compare_keys(left_keys, left.1, right_keys, right.1);
            order.then(left.cmp(right))
        });
        rows.truncate(self.limit.unwrap_or(usize::MAX));
        let values = |(part, row): (usize, usize)| {
            let outputs = parts[part].outputs.iter();
            outputs.map(|series| series.value(row)).collect()
        };
        Ok(rows.into_iter().map(values).collect())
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
    fn has_enough(&self, found: &Found) -> bool {
        self.order.is_empty() && self.limit.is_some_and(|limit| found.rows.len() >= limit)
    }

    /// Gives the rows that belong in the answer to their groups, or straight to the answer.
    fn look_at(
        &self,
        batch: &Batch,
        groups: &mut Option<Groups>,
        found: &mut Found,
    ) -> Result<(), Error> {
        let mut rows: Vec<usize> = (0..batch.rows).collect();
        if let Some(condition) = &self.condition {
            rows = condition.filter(batch, &rows)?;
        }
        match groups {
            Some(groups) => groups.add(batch, &rows),
            None => self.add_to_answer(batch, rows, found),
        }
    }

    fn add_to_answer(
        &self,
        batch: &Batch,
        mut rows: Vec<usize>,
        found: &mut Found,
    ) -> Result<(), Error> {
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
        let part = found.parts.len();
        found.rows.extend((0..rows.len()).map(|row| (part, row)));
        found.parts.push(Part { keys, outputs });
        Ok(())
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
