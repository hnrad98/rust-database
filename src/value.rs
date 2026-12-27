use std::fmt;

use jiff::civil::Date;

use crate::decimal::{Decimal, MAX_PRECISION};
use crate::error::Error;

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
    pub fn parse(text: &str) -> Result<DataType, Error> {
        match text {
            "int" => Ok(DataType::Int),
            "date" => Ok(DataType::Date),
            "text" => Ok(DataType::Text),
            _ => parse_decimal_type(text).ok_or_else(|| Error::UnknownType(text.to_string())),
        }
    }

    pub fn is_number(self) -> bool {
        matches!(self, DataType::Int | DataType::Decimal { .. })
    }
}

fn parse_decimal_type(text: &str) -> Option<DataType> {
    let inside = text.strip_prefix("decimal(")?.strip_suffix(')')?;
    let (precision, scale) = inside.split_once(',')?;
    let precision: u8 = precision.trim().parse().ok()?;
    let scale: u8 = scale.trim().parse().ok()?;

    if precision == 0 || precision > MAX_PRECISION || scale > precision {
        return None;
    }
    Some(DataType::Decimal { precision, scale })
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
    /// Reads one field. An empty field is NULL.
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
    fn reads_types() {
        for text in ["int", "date", "text", "decimal(10,2)", "decimal(18,18)"] {
            assert_eq!(DataType::parse(text).unwrap().to_string(), text);
        }
    }

    #[test]
    fn refuses_unknown_types() {
        for text in [
            "",
            "float",
            "decimal",
            "decimal(2)",
            "decimal(19,2)",
            "decimal(2,3)",
        ] {
            assert!(DataType::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn empty_field_is_null_for_every_type() {
        let decimal = DataType::Decimal {
            precision: 10,
            scale: 2,
        };
        for data_type in [DataType::Int, decimal, DataType::Date, DataType::Text] {
            assert_eq!(Value::parse("", data_type), Some(Value::Null));
        }
    }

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
    fn whole_numbers_stop_at_64_bits() {
        let largest = i64::MAX.to_string();
        assert_eq!(
            Value::parse(&largest, DataType::Int),
            Some(Value::Int(i64::MAX))
        );
        assert_eq!(Value::parse("9223372036854775808", DataType::Int), None);
        assert_eq!(Value::parse("1.5", DataType::Int), None);
    }

    #[test]
    fn dates_must_be_real_and_written_in_full() {
        assert!(Value::parse("2024-02-29", DataType::Date).is_some());
        let refused = [
            "2025-02-29",
            "2026-13-01",
            "01-12-2026",
            "26-12-01",
            "2026-1-5",
            "2026-12-01T10:30:00",
        ];
        for text in refused {
            assert_eq!(Value::parse(text, DataType::Date), None, "{text}");
        }
    }
}
