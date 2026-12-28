use std::cmp::Ordering;
use std::mem;

use crate::disk::Folder;
use crate::error::Error;
use crate::expression::{Condition, Expression};
use crate::table::{Column, Table};
use crate::value::Value;

/// A question that has been checked against its table and is ready to run.
#[derive(Debug, PartialEq)]
pub struct Select {
    pub table: String,
    pub outputs: Vec<Output>,
    pub condition: Option<Condition>,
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

/// A row that belongs in the answer.
struct Found {
    /// The values it's sorted by.
    key: Vec<Value>,
    values: Vec<Value>,
}

impl Select {
    pub fn run(&self, table: &Table, folder: &dyn Folder) -> Result<Vec<Vec<Value>>, Error> {
        let needed = self.needed_columns(table);
        // One row that we fill again and again. Columns that aren't needed stay NULL.
        let mut row = vec![Value::Null; table.columns().len()];
        let mut found = Vec::new();
        for (file, block) in table.blocks() {
            if self.has_enough(&found) {
                break;
            }
            let mut columns = file.read_block(folder, block, table.columns(), &needed)?;
            for position in 0..block.rows {
                for (number, values) in &mut columns {
                    row[*number] = mem::replace(&mut values[position], Value::Null);
                }
                self.look_at(&row, &mut found)?;
            }
        }
        for row in table.recent_rows() {
            self.look_at(row, &mut found)?;
        }

        found.sort_by(|left, right| self.compare_keys(&left.key, &right.key));
        found.truncate(self.limit.unwrap_or(usize::MAX));
        Ok(found.into_iter().map(|found| found.values).collect())
    }

    fn needed_columns(&self, table: &Table) -> Vec<bool> {
        let mut needed = vec![false; table.columns().len()];
        for output in &self.outputs {
            output.expression.mark_columns(&mut needed);
        }
        for order in &self.order {
            order.expression.mark_columns(&mut needed);
        }
        if let Some(condition) = &self.condition {
            condition.mark_columns(&mut needed);
        }
        needed
    }

    /// With ORDER BY, the row that goes first may be the last one we read.
    fn has_enough(&self, found: &[Found]) -> bool {
        self.order.is_empty() && self.limit.is_some_and(|limit| found.len() >= limit)
    }

    /// Adds the row to `found` if it belongs in the answer.
    fn look_at(&self, row: &[Value], found: &mut Vec<Found>) -> Result<(), Error> {
        if self.has_enough(found) || !self.wants(row)? {
            return Ok(());
        }
        let mut key = Vec::new();
        for order in &self.order {
            key.push(order.expression.value(row)?);
        }
        let mut values = Vec::new();
        for output in &self.outputs {
            values.push(output.expression.value(row)?);
        }
        found.push(Found { key, values });
        Ok(())
    }

    /// A row counts only if the condition is true. Unknown isn't enough.
    fn wants(&self, row: &[Value]) -> Result<bool, Error> {
        match &self.condition {
            Some(condition) => Ok(condition.check(row)? == Some(true)),
            None => Ok(true),
        }
    }

    fn compare_keys(&self, left: &[Value], right: &[Value]) -> Ordering {
        for ((left, right), order) in left.iter().zip(right).zip(&self.order) {
            let result = match (left, right) {
                (Value::Null, Value::Null) => Ordering::Equal,
                // NULL goes last, in both directions.
                (Value::Null, _) => Ordering::Greater,
                (_, Value::Null) => Ordering::Less,
                _ => {
                    let result = left.compare(right).unwrap_or(Ordering::Equal);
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
