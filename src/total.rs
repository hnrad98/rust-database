//! Totals: functions that turn many values into one, such as `sum(price)`.

use std::sync::Arc;

use crate::column_file::Block;
use crate::decimal::MAX_PRECISION;
use crate::error::Error;
use crate::expression::Expression;
use crate::series::Series;
use crate::texts::Numbering;
use crate::value::{DataType, Value};

/// An average gets this many decimals more than the numbers that go in.
const EXTRA_DECIMALS: u8 = 4;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Function {
    Count,
    Sum,
    Average,
    Smallest,
    Largest,
}

impl Function {
    pub fn named(name: &str) -> Option<Function> {
        match name {
            "count" => Some(Function::Count),
            "sum" => Some(Function::Sum),
            "avg" => Some(Function::Average),
            "min" => Some(Function::Smallest),
            "max" => Some(Function::Largest),
            _ => None,
        }
    }

    /// The type of the result, for values of this type.
    pub fn result(self, data_type: DataType) -> Result<DataType, Error> {
        match (self, data_type) {
            (Function::Count, _) => Ok(DataType::Int),
            (Function::Smallest | Function::Largest, _) => Ok(data_type),
            (_, DataType::Date | DataType::Text) => Err(Error::NotANumber(data_type)),
            (Function::Sum, _) => Ok(data_type),
            (Function::Average, _) => Ok(DataType::Decimal {
                precision: MAX_PRECISION,
                scale: (data_type.scale() + EXTRA_DECIMALS).min(MAX_PRECISION),
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Total {
    /// The way it was written, for error messages.
    pub text: String,
    pub function: Function,
    pub expression: Expression,
    /// The type of the values that go in.
    pub data_type: DataType,
}

/// A total while the values come in, for every group at once.
pub enum Running {
    Count(Vec<i64>),
    /// Also for averages.
    Sum {
        sums: Vec<i128>,
        counts: Vec<i64>,
    },
    /// The smallest or the largest so far.
    Best(Vec<Option<i64>>),
    BestText(Vec<Option<String>>),
}

impl Running {
    pub fn new(total: &Total) -> Running {
        match total.function {
            Function::Count => Running::Count(Vec::new()),
            Function::Sum | Function::Average => Running::Sum {
                sums: Vec::new(),
                counts: Vec::new(),
            },
            _ if total.data_type == DataType::Text => Running::BestText(Vec::new()),
            _ => Running::Best(Vec::new()),
        }
    }

    /// Adds what another one has for the groups in `rows`. Those can have other numbers
    /// here: `groups` says for each of them which one it is.
    pub fn merge(
        &mut self,
        total: &Total,
        other: &Running,
        rows: &[usize],
        groups: &[usize],
        count: usize,
    ) {
        let pairs = rows.iter().zip(groups);
        match (self, other) {
            (Running::Count(counts), Running::Count(others)) => {
                counts.resize(count, 0);
                for (row, group) in pairs {
                    counts[*group] += others[*row];
                }
            }
            (
                Running::Sum { sums, counts },
                Running::Sum {
                    sums: other_sums,
                    counts: other_counts,
                },
            ) => {
                sums.resize(count, 0);
                counts.resize(count, 0);
                for (row, group) in pairs {
                    sums[*group] += other_sums[*row];
                    counts[*group] += other_counts[*row];
                }
            }
            (Running::Best(best), Running::Best(others)) => {
                best.resize(count, None);
                for (row, group) in pairs {
                    total.keep_best(&mut best[*group], &others[*row]);
                }
            }
            (Running::BestText(best), Running::BestText(others)) => {
                best.resize(count, None);
                for (row, group) in pairs {
                    total.keep_best(&mut best[*group], &others[*row]);
                }
            }
            _ => unreachable!("both are for the same total"),
        }
    }

    /// `groups` says for each value which group it's for, and `count` how many there are.
    pub fn add(&mut self, total: &Total, series: &Series, groups: &[usize], count: usize) {
        let rows = groups.iter().copied().enumerate();
        match self {
            Running::Count(counts) => {
                counts.resize(count, 0);
                for (row, group) in rows {
                    counts[group] += i64::from(!series.is_null(row));
                }
            }
            Running::Sum { sums, counts } => {
                sums.resize(count, 0);
                counts.resize(count, 0);
                for (row, group) in rows {
                    if let Some(number) = series.number(row) {
                        sums[group] += i128::from(number);
                        counts[group] += 1;
                    }
                }
            }
            Running::Best(best) => {
                best.resize(count, None);
                for (row, group) in rows {
                    total.keep_best(&mut best[group], &series.number(row));
                }
            }
            Running::BestText(best) => {
                best.resize(count, None);
                for (row, group) in rows {
                    if let Some(new) = series.text(row)
                        && best[group]
                            .as_deref()
                            .is_none_or(|best| total.is_better(new, best))
                    {
                        best[group] = Some(new.to_string());
                    }
                }
            }
        }
    }

    /// Only a count can say something about no values at all. The others give NULL.
    pub fn finish(self, total: &Total) -> Result<Series, Error> {
        let data_type = total.function.result(total.data_type)?;
        let mut numbering = Numbering::default();
        let numbers = match self {
            Running::Count(counts) => counts.into_iter().map(Some).collect(),
            Running::Sum { sums, counts } => {
                let mut results = Vec::with_capacity(sums.len());
                for (sum, count) in sums.into_iter().zip(counts) {
                    results.push(total.sum_or_average(sum, count)?);
                }
                results
            }
            Running::Best(best) => best,
            Running::BestText(best) => {
                let texts = best.into_iter();
                texts
                    .map(|text| text.map(|text| numbering.number(&text)))
                    .collect()
            }
        };
        let texts = Arc::new(numbering.into_texts());
        Ok(Series::new(data_type, numbers, texts))
    }
}

impl Total {
    /// The total of a whole block, if the log knows it already.
    pub fn from_log(&self, block: &Block) -> Option<Running> {
        match (self.function, &self.expression) {
            (Function::Count, Expression::Constant(value)) if *value != Value::Null => {
                Some(Running::Count(vec![block.rows as i64]))
            }
            (Function::Smallest | Function::Largest, Expression::Column(position))
                if self.data_type != DataType::Text =>
            {
                let piece = &block.pieces[*position];
                let best = match self.function {
                    Function::Smallest => &piece.smallest,
                    _ => &piece.largest,
                };
                let series = Series::from_values([best].into_iter(), self.data_type);
                Some(Running::Best(vec![series.number(0)]))
            }
            _ => None,
        }
    }

    fn is_better<T: Ord + ?Sized>(&self, new: &T, best: &T) -> bool {
        match self.function {
            Function::Smallest => new < best,
            _ => new > best,
        }
    }

    fn keep_best<T: Ord + Clone>(&self, best: &mut Option<T>, new: &Option<T>) {
        if let Some(new) = new
            && best.as_ref().is_none_or(|best| self.is_better(new, best))
        {
            *best = Some(new.clone());
        }
    }

    fn sum_or_average(&self, sum: i128, count: i64) -> Result<Option<i64>, Error> {
        if count == 0 {
            return Ok(None);
        }
        let result = match self.function {
            Function::Average => {
                let result = self.function.result(self.data_type)?;
                let added = result.scale() - self.data_type.scale();
                divide(sum * 10_i128.pow(added.into()), count.into())
            }
            _ => sum,
        };
        let too_big = |_| Error::TooBig(self.text.clone());
        i64::try_from(result).map(Some).map_err(too_big)
    }
}

/// Rounds to the nearest, and a half away from zero.
fn divide(sum: i128, count: i128) -> i128 {
    let size = (sum.abs() + count / 2) / count;
    size * sum.signum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_average_is_rounded_to_the_nearest() {
        assert_eq!(divide(10, 4), 3);
        assert_eq!(divide(-10, 4), -3);
        assert_eq!(divide(9, 4), 2);
        assert_eq!(divide(-9, 4), -2);
        assert_eq!(divide(10, 3), 3);
        assert_eq!(divide(11, 3), 4);
        assert_eq!(divide(0, 3), 0);
    }
}
