use std::collections::BTreeMap;

use crate::error::Error;
use crate::table::{Column, Table};

#[derive(Debug, Default)]
pub struct Database {
    tables: BTreeMap<String, Table>,
}

impl Database {
    pub fn new() -> Database {
        Database::default()
    }

    pub fn create_table(&mut self, name: &str, columns: Vec<Column>) -> Result<(), Error> {
        if self.tables.contains_key(name) {
            return Err(Error::TableExists(name.to_string()));
        }
        let table = Table::new(name.to_string(), columns)?;
        self.tables.insert(name.to_string(), table);
        Ok(())
    }

    pub fn table(&self, name: &str) -> Result<&Table, Error> {
        self.tables
            .get(name)
            .ok_or_else(|| Error::NoTable(name.to_string()))
    }

    pub fn table_mut(&mut self, name: &str) -> Result<&mut Table, Error> {
        self.tables
            .get_mut(name)
            .ok_or_else(|| Error::NoTable(name.to_string()))
    }

    /// Every table with its name, in alphabetical order.
    pub fn tables(&self) -> impl Iterator<Item = (&String, &Table)> {
        self.tables.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::DataType;

    fn one_column() -> Vec<Column> {
        vec![Column {
            name: "id".to_string(),
            data_type: DataType::Int,
        }]
    }

    #[test]
    fn a_second_table_with_the_same_name_is_refused() {
        let mut database = Database::new();
        database.create_table("sales", one_column()).unwrap();
        let sales = database.table_mut("sales").unwrap();
        sales.add_row(&["1".to_string()]).unwrap();

        let error = database.create_table("sales", one_column()).unwrap_err();
        assert_eq!(error, Error::TableExists("sales".to_string()));
        assert_eq!(database.table("sales").unwrap().rows().len(), 1);
    }

    #[test]
    fn a_missing_table_is_an_error() {
        let error = Database::new().table("sales").unwrap_err();
        assert_eq!(error, Error::NoTable("sales".to_string()));
    }
}
