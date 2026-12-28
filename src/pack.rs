//! Packs the values of one column, and unpacks them again. First come two rows of
//! numbers: which values are NULL (1 or 0), and the values themselves. For text those
//! numbers point into a list of the different texts, which comes last.

use std::sync::Arc;

use crate::bytes::{Reader, write_count};
use crate::numbers::{read_numbers, write_numbers};
use crate::series::{Series, from_days};
use crate::texts::Texts;
use crate::value::DataType;

pub fn pack(series: &Series) -> Vec<u8> {
    let nulls: Vec<i64> = match &series.nulls {
        Some(nulls) => nulls.iter().map(|null| i64::from(*null)).collect(),
        None => vec![0; series.numbers.len()],
    };
    let mut bytes = Vec::new();
    write_numbers(&mut bytes, &nulls);
    write_numbers(&mut bytes, &series.numbers);
    if series.data_type == DataType::Text {
        write_texts(&mut bytes, &series.texts);
    }
    bytes
}

/// Returns `None` if the bytes aren't exactly this many values.
pub fn unpack(bytes: &[u8], data_type: DataType, count: usize) -> Option<Series> {
    let mut reader = Reader::new(bytes);
    let nulls = read_numbers(&mut reader, count)?;
    let numbers = read_numbers(&mut reader, count)?;
    let texts = match data_type {
        DataType::Text => read_texts(&mut reader)?,
        _ => Texts::default(),
    };

    // Every number has to stand for a real date or text.
    let smallest = numbers.iter().copied().min().unwrap_or(0);
    let largest = numbers.iter().copied().max().unwrap_or(0);
    let all_null = !nulls.contains(&0);
    let makes_sense = match data_type {
        DataType::Int | DataType::Decimal { .. } => true,
        DataType::Date => from_days(smallest).is_some() && from_days(largest).is_some(),
        DataType::Text => all_null || (smallest >= 0 && largest < texts.len() as i64),
    };
    if !reader.is_empty() || !makes_sense {
        return None;
    }
    let has_nulls = nulls.contains(&1);
    Some(Series {
        data_type,
        numbers,
        nulls: has_nulls.then(|| nulls.iter().map(|null| *null == 1).collect()),
        texts: Arc::new(texts),
    })
}

/// The number of texts, the length of each, and then all of them in one go.
fn write_texts(bytes: &mut Vec<u8>, texts: &Texts) {
    let lengths: Vec<i64> = texts.iter().map(|text| text.len() as i64).collect();
    write_count(bytes, texts.len());
    write_numbers(bytes, &lengths);
    bytes.extend(texts.all().as_bytes());
}

fn read_texts(reader: &mut Reader) -> Option<Texts> {
    let count = reader.count()?;
    let lengths = read_numbers(reader, count)?;
    let total = lengths
        .iter()
        .try_fold(0_i64, |sum, length| sum.checked_add(*length))?;
    let bytes = reader.take(usize::try_from(total).ok()?)?;
    Texts::new(String::from_utf8(bytes.to_vec()).ok()?, &lengths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decimal::Decimal;
    use crate::value::Value;
    use jiff::civil::Date;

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
            let series = Series::from_values(values.iter(), data_type);
            let bytes = pack(&series);
            assert_eq!(unpack(&bytes, data_type, values.len()), Some(series));
        }
    }

    #[test]
    fn refuses_too_few_or_too_many_bytes() {
        for (data_type, values) in examples() {
            let mut bytes = pack(&Series::from_values(values.iter(), data_type));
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
        let bytes = pack(&Series::repeat(&apple, 1000));
        assert!(bytes.len() < 100, "{} bytes", bytes.len());
    }

    #[test]
    fn one_null_does_not_make_the_others_wider() {
        let with_null = [Value::Int(1_000_000), Value::Null, Value::Int(1_000_001)];
        let without = [1_000_000, 1_000_000, 1_000_001].map(Value::Int);
        let size =
            |values: &[Value]| pack(&Series::from_values(values.iter(), DataType::Int)).len();
        assert_eq!(size(&with_null), size(&without) + 3);
    }
}
