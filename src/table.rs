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

    /// Adds one row. If any field is wrong, the table stays as it was.
    pub fn add_row(&mut self, fields: &[String]) -> Result<(), Error> {
        if fields.len() != self.columns.len() {
            return Err(Error::WrongCount {
                table: self.name.clone(),
                expected: self.columns.len(),
                found: fields.len(),
            });
        }

        let mut row = Vec::with_capacity(fields.len());
        for (column, field) in self.columns.iter().zip(fields) {
            let Some(value) = Value::parse(field, column.data_type) else {
                return Err(Error::WrongValue {
                    table: self.name.clone(),
                    column: column.name.clone(),
                    data_type: column.data_type,
                    value: field.clone(),
                });
            };
            row.push(value);
        }
        self.rows.push(row);
        Ok(())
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
    fn keeps_rows_in_order() {
        let mut table = people();
        table.add_row(&fields(&["Zoe", "36"])).unwrap();
        table.add_row(&fields(&["Ada", ""])).unwrap();

        assert_eq!(table.rows()[0][1], Value::Int(36));
        assert_eq!(table.rows()[1][0], Value::Text("Ada".to_string()));
        assert_eq!(table.rows()[1][1], Value::Null);
    }

    #[test]
    fn a_wrong_row_leaves_nothing_behind() {
        let mut table = people();
        assert!(table.add_row(&fields(&["Ada", "old"])).is_err());
        assert!(table.add_row(&fields(&["Ada"])).is_err());
        assert!(table.add_row(&fields(&["Ada", "36", "x"])).is_err());
        assert!(table.rows().is_empty());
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
