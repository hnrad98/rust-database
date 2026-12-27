use std::collections::BTreeMap;

use crate::change::Change;
use crate::disk::Disk;
use crate::error::Error;
use crate::log::Log;
use crate::table::{Column, Table};

pub struct Database {
    tables: BTreeMap<String, Table>,
    log: Log,
    removed: usize,
}

impl Database {
    /// Reads the log and makes every change in it again.
    pub fn open(disk: Box<dyn Disk>) -> Result<Database, Error> {
        let opened = Log::open(disk)?;
        let mut database = Database {
            tables: BTreeMap::new(),
            log: opened.log,
            removed: opened.removed,
        };
        for change in opened.changes {
            database.check(&change)?;
            database.apply(change)?;
        }
        Ok(database)
    }

    /// How many bytes of an unfinished save were removed when opening.
    pub fn removed(&self) -> usize {
        self.removed
    }

    pub fn create_table(&mut self, name: &str, columns: Vec<Column>) -> Result<(), Error> {
        self.change(Change::CreateTable {
            name: name.to_string(),
            columns,
        })
    }

    pub fn add_row(&mut self, table: &str, fields: &[String]) -> Result<(), Error> {
        let row = self.table(table)?.read_row(fields)?;
        self.change(Change::AddRows {
            table: table.to_string(),
            rows: vec![row],
        })
    }

    pub fn table(&self, name: &str) -> Result<&Table, Error> {
        self.tables
            .get(name)
            .ok_or_else(|| Error::NoTable(name.to_string()))
    }

    /// Every table with its name, in alphabetical order.
    pub fn tables(&self) -> impl Iterator<Item = (&String, &Table)> {
        self.tables.iter()
    }

    /// The order matters: what's refused is never saved, and what isn't saved is never shown.
    fn change(&mut self, change: Change) -> Result<(), Error> {
        self.check(&change)?;
        self.log.save(&change)?;
        self.apply(change)
    }

    fn check(&self, change: &Change) -> Result<(), Error> {
        match change {
            Change::CreateTable { name, columns } => {
                if self.tables.contains_key(name) {
                    return Err(Error::TableExists(name.clone()));
                }
                Table::new(name.clone(), columns.clone())?;
            }
            Change::AddRows { table, rows } => {
                let table = self.table(table)?;
                for row in rows {
                    table.check_row(row)?;
                }
            }
        }
        Ok(())
    }

    fn apply(&mut self, change: Change) -> Result<(), Error> {
        match change {
            Change::CreateTable { name, columns } => {
                let table = Table::new(name.clone(), columns)?;
                self.tables.insert(name, table);
            }
            Change::AddRows { table, rows } => {
                let found = self.tables.get_mut(&table);
                found.ok_or(Error::NoTable(table))?.push_rows(rows);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk::LogFile;
    use crate::value::DataType;
    use std::path::Path;

    fn open(folder: &Path) -> Database {
        let file = LogFile::open(folder).unwrap();
        Database::open(Box::new(file)).unwrap()
    }

    fn one_column() -> Vec<Column> {
        vec![Column {
            name: "id".to_string(),
            data_type: DataType::Int,
        }]
    }

    #[test]
    fn a_second_table_with_the_same_name_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let mut database = open(folder.path());
        database.create_table("sales", one_column()).unwrap();
        database.add_row("sales", &["1".to_string()]).unwrap();

        let error = database.create_table("sales", one_column()).unwrap_err();
        assert_eq!(error, Error::TableExists("sales".to_string()));
        assert_eq!(database.table("sales").unwrap().rows().len(), 1);
    }

    #[test]
    fn a_missing_table_is_an_error() {
        let folder = tempfile::tempdir().unwrap();
        let mut database = open(folder.path());
        let expected = Error::NoTable("sales".to_string());
        assert_eq!(database.table("sales").unwrap_err(), expected);
        let error = database.add_row("sales", &["1".to_string()]).unwrap_err();
        assert_eq!(error, expected);
    }

    #[test]
    fn a_refused_change_is_not_saved() {
        let folder = tempfile::tempdir().unwrap();
        let mut database = open(folder.path());
        database.create_table("sales", one_column()).unwrap();
        assert!(database.create_table("sales", one_column()).is_err());
        assert!(database.add_row("sales", &["one".to_string()]).is_err());
        database.add_row("sales", &["1".to_string()]).unwrap();
        drop(database);

        let database = open(folder.path());
        assert_eq!(database.table("sales").unwrap().rows().len(), 1);
        assert_eq!(database.removed(), 0);
    }
}
