use std::cmp::Ordering;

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

impl Select {
    pub fn run(&self, table: &Table) -> Result<Vec<Vec<Value>>, Error> {
        let mut found = Vec::new();
        for row in table.rows() {
            if self.wants(row)? {
                found.push(row);
            }
        }
        if !self.order.is_empty() {
            found = self.sort(found)?;
        }
        found.truncate(self.limit.unwrap_or(usize::MAX));

        let mut answer = Vec::new();
        for row in found {
            let mut values = Vec::new();
            for output in &self.outputs {
                values.push(output.expression.value(row)?);
            }
            answer.push(values);
        }
        Ok(answer)
    }

    /// A row counts only if the condition is true. Unknown isn't enough.
    fn wants(&self, row: &[Value]) -> Result<bool, Error> {
        match &self.condition {
            Some(condition) => Ok(condition.check(row)? == Some(true)),
            None => Ok(true),
        }
    }

    fn sort<'a>(&self, rows: Vec<&'a Vec<Value>>) -> Result<Vec<&'a Vec<Value>>, Error> {
        let mut keyed = Vec::new();
        for row in rows {
            let mut key = Vec::new();
            for order in &self.order {
                key.push(order.expression.value(row)?);
            }
            keyed.push((key, row));
        }
        keyed.sort_by(|(left, _), (right, _)| self.compare_keys(left, right));
        Ok(keyed.into_iter().map(|(_, row)| row).collect())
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
