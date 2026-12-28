use std::fmt;

use crate::batch::Batch;
use crate::error::Error;
use crate::series::Series;
use crate::total::Total;
use crate::value::Value;

/// Something that has a value for every row, such as `price * 2`.
#[derive(Debug, Clone, PartialEq)]
pub enum Expression {
    Constant(Value),
    /// The position of a column in the row.
    Column(usize),
    Math {
        left: Box<Expression>,
        operator: Operator,
        right: Box<Expression>,
    },
    /// Only while a question is being read. By the time it runs, this is a column.
    Total(Box<Total>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Operator {
    Add,
    Subtract,
    Multiply,
}

impl fmt::Display for Operator {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Operator::Add => write!(f, "+"),
            Operator::Subtract => write!(f, "-"),
            Operator::Multiply => write!(f, "*"),
        }
    }
}

impl Expression {
    /// Marks the columns that this expression reads.
    pub fn mark_columns(&self, needed: &mut [bool]) {
        match self {
            Expression::Constant(_) => {}
            Expression::Column(position) => needed[*position] = true,
            Expression::Math { left, right, .. } => {
                left.mark_columns(needed);
                right.mark_columns(needed);
            }
            Expression::Total(total) => total.expression.mark_columns(needed),
        }
    }

    pub fn has_total(&self) -> bool {
        match self {
            Expression::Constant(_) | Expression::Column(_) => false,
            Expression::Math { left, right, .. } => left.has_total() || right.has_total(),
            Expression::Total(_) => true,
        }
    }

    /// The value for each of these rows.
    pub fn series(&self, batch: &Batch, rows: &[usize]) -> Result<Series, Error> {
        match self {
            Expression::Constant(value) => Ok(Series::repeat(value, rows.len())),
            Expression::Column(position) => Ok(batch.column(*position).pick(rows)),
            Expression::Math {
                left,
                operator,
                right,
            } => {
                let left = left.series(batch, rows)?;
                left.calculate(*operator, &right.series(batch, rows)?)
            }
            Expression::Total(_) => unreachable!("totals become columns before a question runs"),
        }
    }

    /// The value of something without columns, such as `1 + 2`.
    pub fn value(&self) -> Result<Value, Error> {
        let one_row = Batch {
            rows: 1,
            columns: Vec::new(),
        };
        Ok(self.series(&one_row, &[0])?.value(0))
    }
}
