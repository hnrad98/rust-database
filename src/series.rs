//! Many values of one type, for doing the same thing to all of them.

use std::cmp::Ordering;
use std::sync::Arc;

use jiff::Span;
use jiff::civil::{Date, date};

use crate::condition::Comparison;
use crate::decimal::{Decimal, MAX_PRECISION};
use crate::error::Error;
use crate::expression::Operator;
use crate::texts::{Numbering, Texts};
use crate::value::{DataType, Value};

/// Dates are kept as the number of days since this one.
const DAY_ZERO: Date = date(1970, 1, 1);

/// Every type is kept as whole numbers: a decimal as its smallest steps, a date as days,
/// and a text as its number in `texts`.
#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    pub data_type: DataType,
    pub numbers: Vec<i64>,
    /// Which ones are NULL. The numbers of those mean nothing. `None` if there are none.
    pub nulls: Option<Vec<bool>>,
    pub texts: Arc<Texts>,
}

impl Series {
    pub fn from_values<'a>(values: impl Iterator<Item = &'a Value>, data_type: DataType) -> Series {
        let mut numbering = Numbering::default();
        let numbers = values.map(|value| match value {
            Value::Null => None,
            Value::Int(number) => Some(*number),
            Value::Decimal(decimal) => Some(decimal.units),
            Value::Date(date) => Some(days(*date)),
            Value::Text(text) => Some(numbering.number(text)),
        });
        let numbers = numbers.collect();
        Series::new(data_type, numbers, Arc::new(numbering.into_texts()))
    }

    pub fn new(data_type: DataType, numbers: Vec<Option<i64>>, texts: Arc<Texts>) -> Series {
        // A NULL gets a number that is there already, so it never makes the others wider
        // when they are packed.
        let filler = numbers.iter().flatten().copied().min().unwrap_or(0);
        let has_nulls = numbers.contains(&None);
        Series {
            data_type,
            nulls: has_nulls.then(|| numbers.iter().map(Option::is_none).collect()),
            numbers: numbers.iter().map(|n| n.unwrap_or(filler)).collect(),
            texts,
        }
    }

    /// The same value for every row.
    pub fn repeat(value: &Value, count: usize) -> Series {
        let data_type = match value {
            Value::Null | Value::Int(_) => DataType::Int,
            Value::Decimal(decimal) => decimal_type(decimal.scale),
            Value::Date(_) => DataType::Date,
            Value::Text(_) => DataType::Text,
        };
        let one = Series::from_values([value].into_iter(), data_type);
        one.pick(&vec![0; count])
    }

    pub fn is_null(&self, row: usize) -> bool {
        self.nulls.as_ref().is_some_and(|nulls| nulls[row])
    }

    pub fn number(&self, row: usize) -> Option<i64> {
        (!self.is_null(row)).then(|| self.numbers[row])
    }

    pub fn text(&self, row: usize) -> Option<&str> {
        self.number(row).map(|number| self.texts.get(number))
    }

    pub fn value(&self, row: usize) -> Value {
        let Some(number) = self.number(row) else {
            return Value::Null;
        };
        match self.data_type {
            DataType::Int => Value::Int(number),
            DataType::Decimal { scale, .. } => Value::Decimal(Decimal {
                units: number,
                scale,
            }),
            DataType::Date => Value::Date(from_days(number).expect("checked when it was read")),
            DataType::Text => Value::Text(self.texts.get(number).to_string()),
        }
    }

    /// The smallest and the largest value. Both are NULL if there is none, or for text.
    pub fn range(&self) -> (Value, Value) {
        let rows = (0..self.numbers.len()).filter(|row| !self.is_null(*row));
        let smallest = rows.clone().min_by_key(|row| self.numbers[*row]);
        let largest = rows.max_by_key(|row| self.numbers[*row]);
        match (smallest, largest) {
            (Some(smallest), Some(largest)) if self.data_type != DataType::Text => {
                (self.value(smallest), self.value(largest))
            }
            _ => (Value::Null, Value::Null),
        }
    }

    /// Only these rows, in this order.
    pub fn pick(&self, rows: &[usize]) -> Series {
        let nulls = self.nulls.as_ref();
        Series {
            data_type: self.data_type,
            numbers: rows.iter().map(|row| self.numbers[*row]).collect(),
            nulls: nulls.map(|nulls| rows.iter().map(|row| nulls[*row]).collect()),
            texts: Arc::clone(&self.texts),
        }
    }

    /// Which of two values is smaller. They must have the same type, and not be NULL.
    pub fn order(&self, row: usize, other: &Series, other_row: usize) -> Ordering {
        let (left, right) = (self.numbers[row], other.numbers[other_row]);
        if self.data_type == DataType::Text {
            return self.texts.get(left).cmp(other.texts.get(right));
        }
        left.cmp(&right)
    }

    /// Anything calculated with NULL is NULL.
    pub fn calculate(&self, operator: Operator, other: &Series) -> Result<Series, Error> {
        let (left, right) = (self.data_type.scale(), other.data_type.scale());
        let scale = match operator {
            Operator::Add | Operator::Subtract => left.max(right),
            Operator::Multiply => left + right,
        };
        let nulls = either(&self.nulls, &other.nulls);
        let mut result = Series {
            data_type: match (self.data_type, other.data_type) {
                (DataType::Int, DataType::Int) => DataType::Int,
                _ => decimal_type(scale),
            },
            numbers: Vec::with_capacity(self.numbers.len()),
            nulls,
            texts: Arc::default(),
        };

        // 2.5 + 0.25 is 250 + 25 steps of 0.01.
        let left_step = 10_i64.pow((scale - left).into());
        let right_step = 10_i64.pow((scale - right).into());
        let one = |left: i64, right: i64| match operator {
            Operator::Add => left
                .checked_mul(left_step)?
                .checked_add(right.checked_mul(right_step)?),
            Operator::Subtract => left
                .checked_mul(left_step)?
                .checked_sub(right.checked_mul(right_step)?),
            Operator::Multiply => left.checked_mul(right),
        };
        for (row, (left, right)) in self.numbers.iter().zip(&other.numbers).enumerate() {
            let number = match one(*left, *right) {
                Some(number) => number,
                None if result.is_null(row) => 0,
                None => {
                    let (left, right) = (self.value(row), other.value(row));
                    return Err(Error::TooBig(format!("{left} {operator} {right}")));
                }
            };
            result.numbers.push(number);
        }
        Ok(result)
    }

    /// Says for every row if the comparison is true. With NULL on either side it isn't.
    pub fn compare(&self, comparison: Comparison, other: &Series) -> Vec<bool> {
        if self.data_type == DataType::Text || other.data_type == DataType::Text {
            return self.compare_texts(comparison, other);
        }

        let (left, right) = (self.data_type.scale(), other.data_type.scale());
        let mut result = if left == right {
            compare_all(&self.numbers, comparison, &other.numbers, |left, right| {
                left.cmp(right)
            })
        } else {
            // `i128` has room for every case.
            let left_step = 10_i128.pow(right.saturating_sub(left).into());
            let right_step = 10_i128.pow(left.saturating_sub(right).into());
            compare_all(&self.numbers, comparison, &other.numbers, |left, right| {
                (i128::from(*left) * left_step).cmp(&(i128::from(*right) * right_step))
            })
        };
        if let Some(nulls) = either(&self.nulls, &other.nulls) {
            for (is_true, is_null) in result.iter_mut().zip(nulls) {
                *is_true &= !is_null;
            }
        }
        result
    }

    fn compare_texts(&self, comparison: Comparison, other: &Series) -> Vec<bool> {
        let rows = 0..self.numbers.len();
        if other.texts.len() == 1 && self.texts.len() < rows.len() {
            // Usually the other side is a constant, and each different text needs only one look.
            let constant = other.texts.get(0);
            let texts = self.texts.iter();
            let accepted: Vec<bool> = texts
                .map(|text| comparison.accepts(text.cmp(constant)))
                .collect();
            return rows
                .map(|row| match (self.number(row), other.number(row)) {
                    (Some(number), Some(_)) => accepted[number as usize],
                    _ => false,
                })
                .collect();
        }
        rows.map(|row| match (self.text(row), other.text(row)) {
            (Some(left), Some(right)) => comparison.accepts(left.cmp(right)),
            _ => false,
        })
        .collect()
    }
}

fn compare_all(
    left: &[i64],
    comparison: Comparison,
    right: &[i64],
    order: impl Fn(&i64, &i64) -> Ordering,
) -> Vec<bool> {
    let pairs = left.iter().zip(right);
    pairs
        .map(|(left, right)| comparison.accepts(order(left, right)))
        .collect()
}

/// NULL on the left or on the right.
fn either(left: &Option<Vec<bool>>, right: &Option<Vec<bool>>) -> Option<Vec<bool>> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.iter().zip(right).map(|(l, r)| l | r).collect()),
        (Some(nulls), None) | (None, Some(nulls)) => Some(nulls.clone()),
        (None, None) => None,
    }
}

fn decimal_type(scale: u8) -> DataType {
    DataType::Decimal {
        precision: MAX_PRECISION,
        scale,
    }
}

fn days(date: Date) -> i64 {
    let span = DAY_ZERO.until(date).expect("every date is in reach");
    i64::from(span.get_days())
}

pub fn from_days(days: i64) -> Option<Date> {
    let span = Span::new().try_days(days).ok()?;
    DAY_ZERO.checked_add(span).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads numbers such as `2.50`. The text "NULL" is NULL.
    fn numbers(scale: u8, texts: &[&str]) -> Series {
        let data_type = decimal_type(scale);
        let values: Vec<Value> = texts
            .iter()
            .map(|text| match *text {
                "NULL" => Value::Null,
                text => Value::parse(text, data_type).unwrap(),
            })
            .collect();
        Series::from_values(values.iter(), data_type)
    }

    fn calculate(left: &Series, operator: Operator, right: &Series) -> Vec<String> {
        let result = left.calculate(operator, right).unwrap();
        let rows = 0..left.numbers.len();
        rows.map(|row| result.value(row).to_string()).collect()
    }

    fn texts(texts: &[Option<&str>]) -> Series {
        let mut numbering = Numbering::default();
        let numbers = texts
            .iter()
            .map(|text| text.map(|text| numbering.number(text)));
        let numbers = numbers.collect();
        Series::new(DataType::Text, numbers, Arc::new(numbering.into_texts()))
    }

    #[test]
    fn values_come_back_the_same() {
        let date = |text| Value::parse(text, DataType::Date).unwrap();
        let text = |text: &str| Value::Text(text.to_string());
        for (data_type, values) in [
            (
                DataType::Int,
                vec![Value::Int(i64::MIN), Value::Null, Value::Int(7)],
            ),
            (
                DataType::Date,
                vec![date("0001-01-01"), date("9999-12-31"), Value::Null],
            ),
            (
                DataType::Text,
                vec![text("pear"), Value::Null, text(""), text("pear")],
            ),
        ] {
            let series = Series::from_values(values.iter(), data_type);
            let back: Vec<Value> = (0..values.len()).map(|row| series.value(row)).collect();
            assert_eq!(back, values);
        }
    }

    #[test]
    fn knows_its_smallest_and_largest_value() {
        let value = |text| Value::parse(text, decimal_type(1)).unwrap();
        let some = numbers(1, &["2.5", "NULL", "-1", "2"]);
        assert_eq!(some.range(), (value("-1"), value("2.5")));
        assert_eq!(numbers(1, &["NULL"]).range(), (Value::Null, Value::Null));
        assert_eq!(texts(&[Some("pear")]).range(), (Value::Null, Value::Null));
    }

    #[test]
    fn calculates_exactly() {
        let left = numbers(1, &["0.1", "-1.5", "NULL", "7"]);
        let right = numbers(2, &["0.2", "0.25", "1", "NULL"]);
        let sum = calculate(&left, Operator::Add, &right);
        assert_eq!(sum, ["0.30", "-1.25", "NULL", "NULL"]);
        let difference = calculate(&left, Operator::Subtract, &right);
        assert_eq!(difference, ["-0.10", "-1.75", "NULL", "NULL"]);
        let product = calculate(&left, Operator::Multiply, &right);
        assert_eq!(product, ["0.020", "-0.375", "NULL", "NULL"]);
    }

    #[test]
    fn a_result_that_does_not_fit_is_an_error() {
        let largest = "9".repeat(18);
        let left = numbers(0, &["1", &largest]);
        let error = left.calculate(Operator::Multiply, &left).unwrap_err();
        let expected = format!("The result of {largest} * {largest} is too big");
        assert_eq!(error.to_string(), expected);
        // The sum fits, but not with two decimals.
        let cents = numbers(2, &["0.01", "0.01"]);
        assert!(left.calculate(Operator::Add, &cents).is_err());
        assert!(cents.calculate(Operator::Subtract, &left).is_err());
    }

    #[test]
    fn compares_numbers_with_different_scales() {
        let largest = "9".repeat(18);
        let left = numbers(1, &["-10", "2.5", "NULL", "3"]);
        let right = numbers(2, &["-9.99", "2.50", "1", "NULL"]);
        let less = left.compare(Comparison::Less, &right);
        assert_eq!(less, [true, false, false, false]);
        let equal = left.compare(Comparison::Equal, &right);
        assert_eq!(equal, [false, true, false, false]);
        let different = right.compare(Comparison::NotEqual, &left);
        assert_eq!(different, [true, false, false, false]);

        let large = numbers(0, &[&largest]);
        let tiny = numbers(18, &["0.000000000000000001"]);
        assert_eq!(large.compare(Comparison::Greater, &tiny), [true]);
        assert_eq!(tiny.compare(Comparison::Greater, &large), [false]);
    }

    #[test]
    fn compares_texts() {
        let left = texts(&[Some("pear"), None, Some("apple"), Some("pear"), Some("fig")]);
        let constant = Series::repeat(&Value::Text("fig".to_string()), 5);
        let less = left.compare(Comparison::Less, &constant);
        assert_eq!(less, [false, false, true, false, false]);
        let different = left.compare(Comparison::NotEqual, &constant);
        assert_eq!(different, [true, false, true, true, false]);

        let right = texts(&[Some("pear"), Some("fig"), Some("pear"), None, Some("apple")]);
        let less = left.compare(Comparison::Less, &right);
        assert_eq!(less, [false, false, true, false, false]);
        let nothing = left.compare(Comparison::Equal, &Series::repeat(&Value::Null, 5));
        assert_eq!(nothing, [false; 5]);
    }
}
