use crate::error::Error;
use crate::value::{DataType, Value};

#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub name: String,
    pub data_type: DataType,
}

#[derive(Debug)]
pub struct Table {
    name: String,
    columns: Vec<Column>,
    rows: Vec<Vec<Value>>,
}

impl Table {
    pub fn new(name: String, columns: Vec<Column>) -> Result<Table, Error> {
        check_name(&name)?;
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
            rows: Vec::new(),
        })
    }

    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    pub fn rows(&self) -> &[Vec<Value>] {
        &self.rows
    }

    /// Turns the fields of one row into values, without adding it yet.
    pub fn read_row(&self, fields: &[String]) -> Result<Vec<Value>, Error> {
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
        self.rows.extend(rows);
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

    fn fields(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|text| text.to_string()).collect()
    }

    fn people() -> Table {
        let columns = vec![column("name", DataType::Text), column("age", DataType::Int)];
        Table::new("people".to_string(), columns).unwrap()
    }

    #[test]
    fn reads_a_row() {
        let ada = Value::Text("Ada".to_string());
        let row = people().read_row(&fields(&["Ada", "36"])).unwrap();
        assert_eq!(row, [ada.clone(), Value::Int(36)]);
        let row = people().read_row(&fields(&["Ada", ""])).unwrap();
        assert_eq!(row, [ada, Value::Null]);
    }

    #[test]
    fn refuses_a_wrong_row() {
        let table = people();
        assert!(table.read_row(&fields(&["Ada", "old"])).is_err());
        assert!(table.read_row(&fields(&["Ada"])).is_err());
        assert!(table.read_row(&fields(&["Ada", "36", "x"])).is_err());

        let ada = Value::Text("Ada".to_string());
        assert!(table.check_row(&[ada.clone(), Value::Int(36)]).is_ok());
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
