use std::collections::BTreeMap;

use sqlparser::ast;

use crate::change::Change;
use crate::column_file::{self, BLOCK_ROWS, ColumnFile};
use crate::error::Error;
use crate::folder::Folder;
use crate::load::{self, Load};
use crate::log::{self, Log};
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
    folder: Box<dyn Folder>,
    tables: BTreeMap<String, Table>,
    log: Log,
    removed: usize,
    next_file: u64,
    block_rows: usize,
}

impl Database {
    /// Reads the log and makes every change in it again.
    pub fn open(folder: Box<dyn Folder>) -> Result<Database, Error> {
        Database::with_blocks(folder, BLOCK_ROWS)
    }

    /// The tests use small blocks, so that rows move often.
    pub fn with_blocks(folder: Box<dyn Folder>, block_rows: usize) -> Result<Database, Error> {
        let opened = Log::open(&*folder)?;
        let mut database = Database {
            folder,
            tables: BTreeMap::new(),
            log: opened.log,
            removed: opened.removed,
            next_file: 1,
            block_rows,
        };
        for change in opened.changes {
            database.check(&change)?;
            database.apply(change)?;
        }
        database.check_files()?;
        Ok(database)
    }

    /// Makes sure every column file in the log is there, and removes the ones that never
    /// got into it, because the program stopped before their rows counted.
    fn check_files(&mut self) -> Result<(), Error> {
        let names = self.folder.names()?;
        let mut in_log = Vec::new();
        for file in self.tables.values().flat_map(Table::files) {
            if !names.contains(&file.name) {
                return Err(Error::MissingFile(file.name.clone()));
            }
            in_log.push(&file.name);
        }
        for name in &names {
            let number = column_file::number(name);
            if in_log.contains(&name) {
                self.next_file = self.next_file.max(number.unwrap_or(0) + 1);
            } else if number.is_some() || name == log::NEW_NAME {
                self.folder.remove(name)?;
            }
        }
        Ok(())
    }

    /// How many bytes of an unfinished save were removed when opening.
    pub fn removed(&self) -> usize {
        self.removed
    }

    pub fn run(&mut self, statement: &ast::Statement) -> Result<Answer, Error> {
        let change = match statement::check(statement, self)? {
            Statement::Change(change) => change,
            Statement::Load(load) => self.load(&load)?,
            Statement::Select(select) => {
                let rows = select.run(self.table(&select.table)?, &*self.folder)?;
                return Ok(Answer::Rows {
                    outputs: select.outputs,
                    rows,
                });
            }
        };

        let answer = match &change {
            Change::CreateTable { name, .. } => Answer::Created(name.clone()),
            Change::AddRows { table, rows } => Answer::Added {
                table: table.clone(),
                rows: rows.len(),
            },
            Change::AddFile { table, file } => Answer::Added {
                table: table.clone(),
                rows: file.row_count(),
            },
        };
        self.change(change)?;
        Ok(answer)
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
        self.move_rows()?;
        self.log.save(&change)?;
        self.apply(change)
    }

    /// Writes the rows of a CSV file to a column file. They count once the change is saved.
    fn load(&mut self, load: &Load) -> Result<Change, Error> {
        let name = column_file::name(self.next_file);
        self.next_file += 1;
        let table = self.table(&load.table)?;
        let rows = load::read_csv(load, table)?;
        let result =
            ColumnFile::write(&*self.folder, &name, table.columns(), self.block_rows, rows);
        if result.is_err() {
            // If this fails too, the next opening removes what's left.
            let _ = self.folder.remove(&name);
        }
        Ok(Change::AddFile {
            table: load.table.clone(),
            file: result?,
        })
    }

    /// When a table has a full block of recent rows, they move from the log to a column
    /// file. This happens before a change, so if it fails, the change isn't made either.
    fn move_rows(&mut self) -> Result<(), Error> {
        let mut tables = self.tables.values_mut();
        let Some(table) = tables.find(|table| table.recent_rows().len() >= self.block_rows) else {
            return Ok(());
        };
        let name = column_file::name(self.next_file);
        self.next_file += 1;
        let rows = table.recent_rows().iter().cloned().map(Ok);
        let file = ColumnFile::write(&*self.folder, &name, table.columns(), self.block_rows, rows)?;
        table.move_rows_to(file);
        self.log.replace(&*self.folder, &self.all_changes())
    }

    /// The shortest list of changes that makes this database.
    fn all_changes(&self) -> Vec<Change> {
        let mut changes = Vec::new();
        for (name, table) in &self.tables {
            changes.push(Change::CreateTable {
                name: name.clone(),
                columns: table.columns().to_vec(),
            });
            for file in table.files() {
                changes.push(Change::AddFile {
                    table: name.clone(),
                    file: file.clone(),
                });
            }
            if !table.recent_rows().is_empty() {
                changes.push(Change::AddRows {
                    table: name.clone(),
                    rows: table.recent_rows().to_vec(),
                });
            }
        }
        changes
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
            Change::AddFile { table, .. } => {
                self.table(table)?;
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
            Change::AddRows { table, rows } => self.table_mut(table)?.push_rows(rows),
            Change::AddFile { table, file } => self.table_mut(table)?.push_file(file),
        }
        Ok(())
    }

    fn table_mut(&mut self, name: String) -> Result<&mut Table, Error> {
        self.tables.get_mut(&name).ok_or(Error::NoTable(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk::RealFolder;
    use std::path::Path;

    fn open(folder: &Path) -> Database {
        let folder = RealFolder::open(folder).unwrap();
        Database::open(Box::new(folder)).unwrap()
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
        assert_eq!(
            database.table("sales").unwrap().recent_rows(),
            [[Value::Int(1)]]
        );
        assert_eq!(database.removed(), 0);
    }

    #[test]
    fn a_file_that_is_refused_leaves_nothing_behind() {
        let folder = tempfile::tempdir().unwrap();
        let mut database = open(folder.path());
        run(
            &mut database,
            "CREATE TABLE sales (id INT, item TEXT, price DECIMAL(10,2), sold DATE)",
        )
        .unwrap();
        let sql = "COPY sales FROM 'tests/data/wrong_price.csv' (HEADER)";
        assert!(run(&mut database, sql).is_err());
        assert_eq!(database.folder.names().unwrap(), ["changes.log"]);
    }
}
