use std::cmp::Ordering;
use std::fmt;

use jiff::civil::Date;

use crate::decimal::Decimal;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataType {
    Int,
    /// `precision` counts all the digits, `scale` the ones after the point.
    Decimal {
        precision: u8,
        scale: u8,
    },
    Date,
    Text,
}

impl DataType {
    pub fn is_number(self) -> bool {
        matches!(self, DataType::Int | DataType::Decimal { .. })
    }

    /// The number of decimals, which is 0 for everything that has none.
    pub fn scale(self) -> u8 {
        match self {
            DataType::Decimal { scale, .. } => scale,
            _ => 0,
        }
    }
}

impl fmt::Display for DataType {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            DataType::Int => write!(f, "int"),
            DataType::Decimal { precision, scale } => write!(f, "decimal({precision},{scale})"),
            DataType::Date => write!(f, "date"),
            DataType::Text => write!(f, "text"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Int(i64),
    Decimal(Decimal),
    Date(Date),
    Text(String),
}

impl Value {
    /// Reads one field of a CSV file. An empty field is NULL.
    /// Returns `None` if the text doesn't fit the type.
    pub fn parse(text: &str, data_type: DataType) -> Option<Value> {
        if text.is_empty() {
            return Some(Value::Null);
        }
        let value = match data_type {
            DataType::Int => Value::Int(text.parse().ok()?),
            DataType::Decimal { precision, scale } => {
                Value::Decimal(Decimal::parse(text, precision, scale)?)
            }
            DataType::Date => Value::Date(parse_date(text)?),
            DataType::Text => Value::Text(text.to_string()),
        };
        Some(value)
    }

    /// Turns the value into another type, but only if nothing gets lost on the way.
    pub fn convert(self, data_type: DataType) -> Option<Value> {
        let converted = match (self, data_type) {
            (Value::Text(text), DataType::Date) => Value::Date(parse_date(&text)?),
            (Value::Int(units), DataType::Decimal { scale, .. }) => {
                Value::Decimal(Decimal { units, scale: 0 }.with_scale(scale)?)
            }
            (Value::Decimal(decimal), DataType::Decimal { scale, .. }) => {
                Value::Decimal(decimal.with_scale(scale)?)
            }
            (value, _) => value,
        };
        if converted.fits(data_type) {
            Some(converted)
        } else {
            None
        }
    }

    /// Compares the way SQL does. With NULL on either side there is no answer.
    pub fn compare(&self, other: &Value) -> Option<Ordering> {
        match (self, other) {
            (Value::Int(left), Value::Int(right)) => Some(left.cmp(right)),
            (Value::Date(left), Value::Date(right)) => Some(left.cmp(right)),
            (Value::Text(left), Value::Text(right)) => Some(left.cmp(right)),
            _ => Some(self.as_decimal()?.compare(other.as_decimal()?)),
        }
    }

    /// Whole numbers and decimals as a decimal, and `None` for everything else.
    pub fn as_decimal(&self) -> Option<Decimal> {
        match self {
            Value::Int(units) => Some(Decimal {
                units: *units,
                scale: 0,
            }),
            Value::Decimal(decimal) => Some(*decimal),
            _ => None,
        }
    }

    pub fn fits(&self, data_type: DataType) -> bool {
        match (self, data_type) {
            (Value::Null, _) => true,
            (Value::Int(_), DataType::Int) => true,
            (Value::Decimal(decimal), DataType::Decimal { precision, scale }) => {
                decimal.fits(precision, scale)
            }
            (Value::Date(_), DataType::Date) => true,
            (Value::Text(_), DataType::Text) => true,
            _ => false,
        }
    }
}

/// Takes 2026-12-01 and nothing else. jiff alone would read 26-12-01 as the year 26.
fn parse_date(text: &str) -> Option<Date> {
    let date = Date::strptime("%Y-%m-%d", text).ok()?;
    if date.to_string() != text {
        return None;
    }
    Some(date)
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Value::Null => write!(f, "NULL"),
            Value::Int(number) => write!(f, "{number}"),
            Value::Decimal(decimal) => write!(f, "{decimal}"),
            Value::Date(date) => write!(f, "{date}"),
            Value::Text(text) => write!(f, "{text}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_only_fits_its_own_type() {
        let two_decimals = DataType::Decimal {
            precision: 4,
            scale: 2,
        };
        let price = |units, scale| Value::Decimal(Decimal { units, scale });
        assert!(Value::Null.fits(two_decimals));
        assert!(price(9999, 2).fits(two_decimals));
        assert!(!price(-10000, 2).fits(two_decimals));
        assert!(!price(25, 1).fits(two_decimals));
        assert!(!Value::Int(5).fits(two_decimals));
        assert!(!Value::Int(5).fits(DataType::Text));
    }

    #[test]
    fn converts_only_without_loss() {
        let two_decimals = DataType::Decimal {
            precision: 4,
            scale: 2,
        };
        let price = |units, scale| Value::Decimal(Decimal { units, scale });
        assert_eq!(Value::Int(3).convert(two_decimals), Some(price(300, 2)));
        assert_eq!(price(25, 1).convert(two_decimals), Some(price(250, 2)));
        assert_eq!(price(2500, 3).convert(two_decimals), Some(price(250, 2)));
        assert_eq!(price(2505, 3).convert(two_decimals), None);
        assert_eq!(Value::Int(100).convert(two_decimals), None);
        assert_eq!(Value::Int(3).convert(DataType::Text), None);
        assert_eq!(Value::Null.convert(two_decimals), Some(Value::Null));
    }

    #[test]
    fn numbers_compare_by_size_and_null_never_does() {
        let half = Value::Decimal(Decimal { units: 5, scale: 1 });
        let also_half = Value::Decimal(Decimal {
            units: 500,
            scale: 3,
        });
        assert_eq!(half.compare(&also_half), Some(Ordering::Equal));
        assert_eq!(half.compare(&Value::Int(1)), Some(Ordering::Less));
        assert_eq!(
            Value::Int(i64::MAX).compare(&also_half),
            Some(Ordering::Greater)
        );
        assert_eq!(half.compare(&Value::Null), None);
        assert_eq!(Value::Null.compare(&Value::Null), None);
    }

    #[test]
    fn dates_must_be_real_and_written_in_full() {
        let date = |text: &str| Value::Text(text.to_string()).convert(DataType::Date);
        assert!(date("2024-02-29").is_some());
        let refused = [
            "",
            "2025-02-29",
            "2026-13-01",
            "01-12-2026",
            "26-12-01",
            "2026-1-5",
            "2026-12-01T10:30:00",
        ];
        for text in refused {
            assert_eq!(date(text), None, "{text}");
        }
    }
}
