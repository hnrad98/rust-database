use jiff::civil::Date;

use crate::bytes::{Reader, write_count, write_text};
use crate::column_file::{Block, ColumnFile, Piece};
use crate::decimal::Decimal;
use crate::table::Column;
use crate::value::{DataType, Value};

/// Everything that can happen to a database. The log is a list of these.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    CreateTable {
        name: String,
        columns: Vec<Column>,
    },
    AddRows {
        table: String,
        rows: Vec<Vec<Value>>,
    },
    /// The rows are in the file already. This only says that they count.
    AddFile {
        table: String,
        file: ColumnFile,
    },
    /// A place says how many rows were before this one, when the change was made.
    DeleteRows {
        table: String,
        places: Vec<usize>,
    },
    /// These rows go, and the new ones come at the end of the table.
    UpdateRows {
        table: String,
        places: Vec<usize>,
        rows: Vec<Vec<Value>>,
    },
}

impl Change {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        match self {
            Change::CreateTable { name, columns } => {
                bytes.push(1);
                write_text(&mut bytes, name);
                write_count(&mut bytes, columns.len());
                for column in columns {
                    write_text(&mut bytes, &column.name);
                    write_type(&mut bytes, column.data_type);
                }
            }
            Change::AddRows { table, rows } => {
                bytes.push(2);
                write_text(&mut bytes, table);
                write_rows(&mut bytes, rows);
            }
            Change::AddFile { table, file } => {
                bytes.push(3);
                write_text(&mut bytes, table);
                write_file(&mut bytes, file);
            }
            Change::DeleteRows { table, places } => {
                bytes.push(4);
                write_text(&mut bytes, table);
                write_places(&mut bytes, places);
            }
            Change::UpdateRows {
                table,
                places,
                rows,
            } => {
                bytes.push(5);
                write_text(&mut bytes, table);
                write_places(&mut bytes, places);
                write_rows(&mut bytes, rows);
            }
        }
        bytes
    }

    /// Returns `None` if the bytes aren't exactly one change.
    pub fn from_bytes(bytes: &[u8]) -> Option<Change> {
        let mut reader = Reader::new(bytes);
        let change = match reader.u8()? {
            1 => {
                let name = reader.text()?;
                let mut columns = Vec::new();
                for _ in 0..reader.count()? {
                    columns.push(Column {
                        name: reader.text()?,
                        data_type: read_type(&mut reader)?,
                    });
                }
                Change::CreateTable { name, columns }
            }
            2 => Change::AddRows {
                table: reader.text()?,
                rows: read_rows(&mut reader)?,
            },
            3 => Change::AddFile {
                table: reader.text()?,
                file: read_file(&mut reader)?,
            },
            4 => Change::DeleteRows {
                table: reader.text()?,
                places: read_places(&mut reader)?,
            },
            5 => Change::UpdateRows {
                table: reader.text()?,
                places: read_places(&mut reader)?,
                rows: read_rows(&mut reader)?,
            },
            _ => return None,
        };
        if !reader.is_empty() {
            return None;
        }
        Some(change)
    }
}

fn write_type(bytes: &mut Vec<u8>, data_type: DataType) {
    match data_type {
        DataType::Int => bytes.push(1),
        DataType::Decimal { precision, scale } => bytes.extend([2, precision, scale]),
        DataType::Date => bytes.push(3),
        DataType::Text => bytes.push(4),
    }
}

fn read_type(reader: &mut Reader) -> Option<DataType> {
    match reader.u8()? {
        1 => Some(DataType::Int),
        2 => Some(DataType::Decimal {
            precision: reader.u8()?,
            scale: reader.u8()?,
        }),
        3 => Some(DataType::Date),
        4 => Some(DataType::Text),
        _ => None,
    }
}

fn write_rows(bytes: &mut Vec<u8>, rows: &[Vec<Value>]) {
    write_count(bytes, rows.len());
    for row in rows {
        write_count(bytes, row.len());
        for value in row {
            write_value(bytes, value);
        }
    }
}

fn read_rows(reader: &mut Reader) -> Option<Vec<Vec<Value>>> {
    let mut rows = Vec::new();
    for _ in 0..reader.count()? {
        let mut row = Vec::new();
        for _ in 0..reader.count()? {
            row.push(read_value(reader)?);
        }
        rows.push(row);
    }
    Some(rows)
}

fn write_value(bytes: &mut Vec<u8>, value: &Value) {
    match value {
        Value::Null => bytes.push(0),
        Value::Int(number) => {
            bytes.push(1);
            bytes.extend(number.to_le_bytes());
        }
        Value::Decimal(decimal) => {
            bytes.extend([2, decimal.scale]);
            bytes.extend(decimal.units.to_le_bytes());
        }
        Value::Date(date) => {
            bytes.push(3);
            bytes.extend(date.year().to_le_bytes());
            bytes.extend(date.month().to_le_bytes());
            bytes.extend(date.day().to_le_bytes());
        }
        Value::Text(text) => {
            bytes.push(4);
            write_text(bytes, text);
        }
    }
}

fn read_value(reader: &mut Reader) -> Option<Value> {
    match reader.u8()? {
        0 => Some(Value::Null),
        1 => Some(Value::Int(reader.i64()?)),
        2 => {
            let scale = reader.u8()?;
            let units = reader.i64()?;
            Some(Value::Decimal(Decimal { units, scale }))
        }
        3 => {
            let year = i16::from_le_bytes(reader.take(2)?.try_into().ok()?);
            let month = i8::try_from(reader.u8()?).ok()?;
            let day = i8::try_from(reader.u8()?).ok()?;
            Some(Value::Date(Date::new(year, month, day).ok()?))
        }
        4 => Some(Value::Text(reader.text()?)),
        _ => None,
    }
}

fn write_places(bytes: &mut Vec<u8>, places: &[usize]) {
    write_count(bytes, places.len());
    for place in places {
        write_count(bytes, *place);
    }
}

fn read_places(reader: &mut Reader) -> Option<Vec<usize>> {
    let mut places = Vec::new();
    for _ in 0..reader.count()? {
        places.push(reader.count()?);
    }
    Some(places)
}

fn write_file(bytes: &mut Vec<u8>, file: &ColumnFile) {
    write_text(bytes, &file.name);
    write_count(bytes, file.blocks.len());
    for block in &file.blocks {
        write_count(bytes, block.rows);
        write_count(bytes, block.pieces.len());
        for piece in &block.pieces {
            bytes.extend(piece.position.to_le_bytes());
            write_count(bytes, piece.length);
            bytes.extend(piece.checksum.to_le_bytes());
            write_value(bytes, &piece.smallest);
            write_value(bytes, &piece.largest);
        }
    }
}

fn read_file(reader: &mut Reader) -> Option<ColumnFile> {
    let name = reader.text()?;
    let mut blocks = Vec::new();
    for _ in 0..reader.count()? {
        let rows = reader.count()?;
        let mut pieces = Vec::new();
        for _ in 0..reader.count()? {
            pieces.push(Piece {
                position: reader.u64()?,
                length: reader.count()?,
                checksum: reader.u32()?,
                smallest: read_value(reader)?,
                largest: read_value(reader)?,
            });
        }
        blocks.push(Block { rows, pieces });
    }
    Some(ColumnFile { name, blocks })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn examples() -> Vec<Change> {
        let column = |name: &str, data_type| Column {
            name: name.to_string(),
            data_type,
        };
        let price = DataType::Decimal {
            precision: 10,
            scale: 2,
        };
        let row = vec![
            Value::Int(i64::MIN),
            Value::Text("pear, 日本".to_string()),
            Value::Decimal(Decimal {
                units: -1025,
                scale: 2,
            }),
            Value::Date(Date::new(2026, 12, 1).unwrap()),
        ];
        vec![
            Change::CreateTable {
                name: "sales".to_string(),
                columns: vec![
                    column("id", DataType::Int),
                    column("item", DataType::Text),
                    column("price", price),
                    column("sold", DataType::Date),
                ],
            },
            Change::AddRows {
                table: "sales".to_string(),
                rows: vec![row.clone(), vec![Value::Null; 4]],
            },
            Change::AddFile {
                table: "sales".to_string(),
                file: ColumnFile {
                    name: "7.columns".to_string(),
                    blocks: vec![Block {
                        rows: 3,
                        pieces: vec![Piece {
                            position: 0,
                            length: 12,
                            checksum: 34,
                            smallest: Value::Int(-5),
                            largest: Value::Null,
                        }],
                    }],
                },
            },
            Change::DeleteRows {
                table: "sales".to_string(),
                places: vec![0, 7, 70_000],
            },
            Change::UpdateRows {
                table: "sales".to_string(),
                places: vec![3],
                rows: vec![row],
            },
        ]
    }

    #[test]
    fn reads_back_every_kind_of_change() {
        for change in examples() {
            assert_eq!(Change::from_bytes(&change.to_bytes()), Some(change));
        }
    }

    #[test]
    fn refuses_too_few_or_too_many_bytes() {
        for change in examples() {
            let mut bytes = change.to_bytes();
            for length in 0..bytes.len() {
                assert_eq!(Change::from_bytes(&bytes[..length]), None);
            }
            bytes.push(0);
            assert_eq!(Change::from_bytes(&bytes), None);
        }
    }
}
