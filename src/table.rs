use std::collections::BTreeSet;

use crate::column_file::ColumnFile;
use crate::error::Error;
use crate::value::{DataType, Value};

#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub name: String,
    pub data_type: DataType,
}

/// A column file, and which of its rows don't count any more.
#[derive(Debug, Clone)]
pub struct Stored {
    pub file: ColumnFile,
    pub deleted: BTreeSet<usize>,
}

impl Stored {
    pub fn new(file: ColumnFile) -> Stored {
        Stored {
            file,
            deleted: BTreeSet::new(),
        }
    }

    pub fn row_count(&self) -> usize {
        self.file.row_count() - self.deleted.len()
    }

    /// Once more than half of the rows are deleted, it's worth writing the others anew.
    pub fn is_mostly_deleted(&self) -> bool {
        self.deleted.len() > self.row_count()
    }
}

#[derive(Debug, Clone)]
pub struct Table {
    name: String,
    columns: Vec<Column>,
    files: Vec<Stored>,
    /// The newest rows, which are only in the log so far.
    recent_rows: Vec<Vec<Value>>,
}

impl Table {
    pub fn new(name: String, columns: Vec<Column>) -> Result<Table, Error> {
        check_name(&name)?;
        if columns.is_empty() {
            return Err(Error::NoColumns(name));
        }
        for (position, column) in columns.iter().enumerate() {
            check_name(&column.name)?;
            if columns[..position]
                .iter()
                .any(|earlier| earlier.name == column.name)
            {
                return Err(Error::ColumnTwice(column.name.clone()));
            }
        }
        Ok(Table {
            name,
            columns,
            files: Vec::new(),
            recent_rows: Vec::new(),
        })
    }

    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    pub fn files(&self) -> &[Stored] {
        &self.files
    }

    /// The places of the rows that are deleted but still in a file, in order.
    pub fn deleted(&self) -> Vec<usize> {
        let mut places = Vec::new();
        let mut first = 0;
        for stored in &self.files {
            places.extend(stored.deleted.iter().map(|row| first + row));
            first += stored.file.row_count();
        }
        places
    }

    pub fn recent_rows(&self) -> &[Vec<Value>] {
        &self.recent_rows
    }

    pub fn row_count(&self) -> usize {
        let in_files: usize = self.files.iter().map(Stored::row_count).sum();
        in_files + self.recent_rows.len()
    }

    /// Turns the fields of one row into values, without adding it yet.
    pub fn read_row(&self, fields: &csv::StringRecord) -> Result<Vec<Value>, Error> {
        self.check_count(fields.len())?;
        let mut row = Vec::with_capacity(fields.len());
        for (column, field) in self.columns.iter().zip(fields) {
            let Some(value) = Value::parse(field, column.data_type) else {
                return Err(self.wrong_value(column, field));
            };
            row.push(value);
        }
        Ok(row)
    }

    pub fn check_row(&self, row: &[Value]) -> Result<(), Error> {
        self.check_count(row.len())?;
        for (column, value) in self.columns.iter().zip(row) {
            if !value.fits(column.data_type) {
                return Err(self.wrong_value(column, &value.to_string()));
            }
        }
        Ok(())
    }

    /// The rows must have passed `check_row`.
    pub fn push_rows(&mut self, rows: Vec<Vec<Value>>) {
        self.recent_rows.extend(rows);
    }

    pub fn push_file(&mut self, file: ColumnFile) {
        self.files.push(Stored::new(file));
    }

    /// A place says how many rows are before this one, with the deleted ones in the files.
    /// The places must be in order.
    pub fn delete_rows(&mut self, places: &[usize]) {
        let mut places = places.iter().peekable();
        let mut first = 0;
        for stored in &mut self.files {
            let end = first + stored.file.row_count();
            while let Some(place) = places.next_if(|place| **place < end) {
                stored.deleted.insert(place - first);
            }
            first = end;
        }
        // Files never change, but a recent row is really gone.
        self.recent_rows.retain(|_| {
            let is_deleted = places.next_if_eq(&&first).is_some();
            first += 1;
            !is_deleted
        });
    }

    /// The new file must hold the rows of the old one that aren't deleted. If there are
    /// none, there's no new file.
    pub fn replace_file(&mut self, number: usize, new: Option<ColumnFile>) {
        self.files.splice(number..=number, new.map(Stored::new));
    }

    /// The file must hold exactly the recent rows.
    pub fn move_rows_to(&mut self, file: ColumnFile) {
        self.recent_rows.clear();
        self.files.push(Stored::new(file));
    }

    fn check_count(&self, found: usize) -> Result<(), Error> {
        let expected = self.columns.len();
        if found == expected {
            return Ok(());
        }
        Err(Error::WrongCount {
            table: self.name.clone(),
            expected,
            found,
        })
    }

    /// Makes a value fit in a column, such as a 2 that becomes 2.00.
    pub fn convert(&self, value: Value, position: usize) -> Result<Value, Error> {
        let column = &self.columns[position];
        let converted = value.clone().convert(column.data_type);
        converted.ok_or_else(|| self.wrong_value(column, &value.to_string()))
    }

    fn wrong_value(&self, column: &Column, value: &str) -> Error {
        Error::WrongValue {
            table: self.name.clone(),
            column: column.name.clone(),
            data_type: column.data_type,
            value: value.to_string(),
        }
    }
}

fn check_name(name: &str) -> Result<(), Error> {
    let starts_well = name.starts_with(|c: char| c.is_ascii_alphabetic());
    let rest_is_fine = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if starts_well && rest_is_fine {
        Ok(())
    } else {
        Err(Error::BadName(name.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(name: &str, data_type: DataType) -> Column {
        Column {
            name: name.to_string(),
            data_type,
        }
    }

    fn people() -> Table {
        let columns = vec![column("name", DataType::Text), column("age", DataType::Int)];
        Table::new("people".to_string(), columns).unwrap()
    }

    #[test]
    fn refuses_a_wrong_row() {
        let table = people();
        let ada = Value::Text("Ada".to_string());
        assert!(table.check_row(&[ada.clone(), Value::Int(36)]).is_ok());
        assert!(table.check_row(&[ada.clone(), Value::Null]).is_ok());
        assert!(table.check_row(&[Value::Int(36), ada.clone()]).is_err());
        assert!(table.check_row(&[ada]).is_err());
    }

    #[test]
    fn refuses_bad_or_repeated_names() {
        for name in ["", "1st", "first name", "naïve", "_id"] {
            let columns = vec![column(name, DataType::Int)];
            let error = Table::new("t".to_string(), columns).unwrap_err();
            assert_eq!(error, Error::BadName(name.to_string()));
        }

        let twice = vec![column("id", DataType::Int), column("id", DataType::Text)];
        let error = Table::new("t".to_string(), twice).unwrap_err();
        assert_eq!(error, Error::ColumnTwice("id".to_string()));
    }
}
