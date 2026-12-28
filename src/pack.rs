//! Packs the values of one column, and unpacks them again. First come two rows of
//! numbers: which values are NULL (1 or 0), and the values themselves. For text those
//! numbers point into a list of the different texts, which comes last.

use std::collections::HashMap;

use jiff::Span;
use jiff::civil::{Date, date};

use crate::bytes::{Reader, write_count};
use crate::decimal::Decimal;
use crate::numbers::{read_numbers, write_numbers};
use crate::value::{DataType, Value};

/// Dates are kept as the number of days since this one.
const DAY_ZERO: Date = date(1970, 1, 1);

pub fn pack(values: &[&Value], data_type: DataType) -> Vec<u8> {
    let mut texts = Texts::default();
    let mut nulls = Vec::with_capacity(values.len());
    let mut numbers = Vec::with_capacity(values.len());
    for value in values {
        let number = match value {
            Value::Null => None,
            Value::Int(number) => Some(*number),
            Value::Decimal(decimal) => Some(decimal.units),
            Value::Date(date) => Some(days(*date)),
            Value::Text(text) => Some(texts.number(text)),
        };
        nulls.push(i64::from(number.is_none()));
        numbers.push(number);
    }

    // A NULL gets a number that is there already, so it never makes the others wider.
    let filler = numbers.iter().flatten().copied().min().unwrap_or(0);
    let numbers: Vec<i64> = numbers.iter().map(|n| n.unwrap_or(filler)).collect();

    let mut bytes = Vec::new();
    write_numbers(&mut bytes, &nulls);
    write_numbers(&mut bytes, &numbers);
    if data_type == DataType::Text {
        write_texts(&mut bytes, &texts.list);
    }
    bytes
}

/// Returns `None` if the bytes aren't exactly this many values.
pub fn unpack(bytes: &[u8], data_type: DataType, count: usize) -> Option<Vec<Value>> {
    let mut reader = Reader::new(bytes);
    let nulls = read_numbers(&mut reader, count)?;
    let numbers = read_numbers(&mut reader, count)?;
    let texts = match data_type {
        DataType::Text => read_texts(&mut reader)?,
        _ => Vec::new(),
    };
    if !reader.is_empty() {
        return None;
    }

    let mut values = Vec::with_capacity(count);
    for (null, number) in nulls.into_iter().zip(numbers) {
        let value = match data_type {
            _ if null == 1 => Value::Null,
            DataType::Int => Value::Int(number),
            DataType::Decimal { scale, .. } => Value::Decimal(Decimal {
                units: number,
                scale,
            }),
            DataType::Date => Value::Date(from_days(number)?),
            DataType::Text => {
                let text = texts.get(usize::try_from(number).ok()?)?;
                Value::Text(text.to_string())
            }
        };
        values.push(value);
    }
    Some(values)
}

/// Gives every different text a number: 0 for the first one, then 1, 2 and so on.
#[derive(Default)]
struct Texts<'a> {
    list: Vec<&'a str>,
    numbers: HashMap<&'a str, i64>,
}

impl<'a> Texts<'a> {
    fn number(&mut self, text: &'a str) -> i64 {
        *self.numbers.entry(text).or_insert_with(|| {
            self.list.push(text);
            self.list.len() as i64 - 1
        })
    }
}

/// The number of texts, the length of each, and then all of them in one go.
fn write_texts(bytes: &mut Vec<u8>, texts: &[&str]) {
    let lengths: Vec<i64> = texts.iter().map(|text| text.len() as i64).collect();
    write_count(bytes, texts.len());
    write_numbers(bytes, &lengths);
    for text in texts {
        bytes.extend(text.as_bytes());
    }
}

fn read_texts<'a>(reader: &mut Reader<'a>) -> Option<Vec<&'a str>> {
    let count = reader.count()?;
    let lengths = read_numbers(reader, count)?;
    let mut texts = Vec::with_capacity(count);
    for length in lengths {
        let bytes = reader.take(usize::try_from(length).ok()?)?;
        texts.push(str::from_utf8(bytes).ok()?);
    }
    Some(texts)
}

fn days(date: Date) -> i64 {
    let span = DAY_ZERO.until(date).expect("every date is in reach");
    i64::from(span.get_days())
}

fn from_days(days: i64) -> Option<Date> {
    let span = Span::new().try_days(days).ok()?;
    DAY_ZERO.checked_add(span).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRICE: DataType = DataType::Decimal {
        precision: 18,
        scale: 2,
    };

    fn price(units: i64) -> Value {
        Value::Decimal(Decimal { units, scale: 2 })
    }

    fn text(text: &str) -> Value {
        Value::Text(text.to_string())
    }

    fn examples() -> Vec<(DataType, Vec<Value>)> {
        let most = 999_999_999_999_999_999;
        vec![
            (
                DataType::Int,
                vec![Value::Int(i64::MIN), Value::Null, Value::Int(i64::MAX)],
            ),
            (PRICE, vec![price(-most), price(most), Value::Null]),
            (
                DataType::Date,
                vec![Value::Date(Date::MIN), Value::Date(Date::MAX), Value::Null],
            ),
            (
                DataType::Text,
                vec![
                    text("日本"),
                    text(""),
                    Value::Null,
                    text("pear"),
                    text("日本"),
                ],
            ),
            (DataType::Text, vec![Value::Null, Value::Null]),
        ]
    }

    #[test]
    fn values_come_back_the_same() {
        for (data_type, values) in examples() {
            let bytes = pack(&values.iter().collect::<Vec<_>>(), data_type);
            assert_eq!(unpack(&bytes, data_type, values.len()), Some(values));
        }
    }

    #[test]
    fn refuses_too_few_or_too_many_bytes() {
        for (data_type, values) in examples() {
            let mut bytes = pack(&values.iter().collect::<Vec<_>>(), data_type);
            for length in 0..bytes.len() {
                assert_eq!(unpack(&bytes[..length], data_type, values.len()), None);
            }
            bytes.push(0);
            assert_eq!(unpack(&bytes, data_type, values.len()), None);
        }
    }

    #[test]
    fn repeated_text_is_stored_once() {
        let apple = text("a very long name for an apple");
        let bytes = pack(&vec![&apple; 1000], DataType::Text);
        assert!(bytes.len() < 100, "{} bytes", bytes.len());
    }

    #[test]
    fn one_null_does_not_make_the_others_wider() {
        let with_null = [Value::Int(1_000_000), Value::Null, Value::Int(1_000_001)];
        let without = [1_000_000, 1_000_000, 1_000_001].map(Value::Int);
        let size = |values: &[Value]| pack(&values.iter().collect::<Vec<_>>(), DataType::Int).len();
        assert_eq!(size(&with_null), size(&without) + 3);
    }
}
