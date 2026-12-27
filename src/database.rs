use std::collections::BTreeMap;

use sqlparser::ast;

use crate::change::Change;
use crate::disk::Disk;
use crate::error::Error;
use crate::log::Log;
use crate::select::Output;
use crate::statement::{self, Statement};
use crate::table::Table;
use crate::value::Value;

/// What a statement gives back when it worked.
#[derive(Debug)]
pub enum Answer {
    Created(String),
    Added {
        table: String,
        rows: usize,
    },
    Rows {
        outputs: Vec<Output>,
        rows: Vec<Vec<Value>>,
    },
}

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

    pub fn run(&mut self, statement: &ast::Statement) -> Result<Answer, Error> {
        match statement::check(statement, self)? {
            Statement::Change(change) => {
                let answer = match &change {
                    Change::CreateTable { name, .. } => Answer::Created(name.clone()),
                    Change::AddRows { table, rows } => Answer::Added {
                        table: table.clone(),
                        rows: rows.len(),
                    },
                };
                self.change(change)?;
                Ok(answer)
            }
            Statement::Select(select) => {
                let rows = select.run(self.table(&select.table)?)?;
                Ok(Answer::Rows {
                    outputs: select.outputs,
                    rows,
                })
            }
        }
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
    use std::path::Path;

    fn open(folder: &Path) -> Database {
        let file = LogFile::open(folder).unwrap();
        Database::open(Box::new(file)).unwrap()
    }

    fn run(database: &mut Database, sql: &str) -> Result<Answer, Error> {
        database.run(&statement::read(sql)?[0])
    }

    #[test]
    fn a_refused_change_is_not_saved() {
        let folder = tempfile::tempdir().unwrap();
        let mut database = open(folder.path());
        run(&mut database, "CREATE TABLE sales (id INT)").unwrap();
        run(&mut database, "INSERT INTO sales VALUES (1)").unwrap();

        let error = run(&mut database, "CREATE TABLE sales (id INT)").unwrap_err();
        assert_eq!(error, Error::TableExists("sales".to_string()));
        // The first row is fine, but it's all or nothing.
        assert!(run(&mut database, "INSERT INTO sales VALUES (2), ('three')").is_err());
        drop(database);

        let database = open(folder.path());
        assert_eq!(database.table("sales").unwrap().rows(), [[Value::Int(1)]]);
        assert_eq!(database.removed(), 0);
    }
}
