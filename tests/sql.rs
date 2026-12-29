//! Runs the questions in tests/sql and compares the answers with the ones written there.

use std::fs;
use std::path::PathBuf;

use rust_database::database::{Answer, Database};
use rust_database::disk::RealFolder;
use rust_database::error::Error;
use rust_database::statement;
use rust_database::value::Value;
use sqllogictest::{DB, DBOutput, DefaultColumnType, Runner};

/// Opens the database again for every statement, so these files also check the saving.
struct Folder(PathBuf);

impl DB for Folder {
    type Error = Error;
    type ColumnType = DefaultColumnType;

    fn run(&mut self, sql: &str) -> Result<DBOutput<DefaultColumnType>, Error> {
        let mut database = Database::open(Box::new(RealFolder::open(&self.0)?))?;
        let statements = statement::read(sql)?;
        match database.run(&statements[0])? {
            Answer::Created(_) => Ok(DBOutput::StatementComplete(0)),
            Answer::Added { rows, .. }
            | Answer::Deleted { rows, .. }
            | Answer::Changed { rows, .. } => Ok(DBOutput::StatementComplete(rows as u64)),
            Answer::Rows { outputs, rows } => Ok(DBOutput::Rows {
                types: vec![DefaultColumnType::Any; outputs.len()],
                rows: rows.iter().map(|row| print(row)).collect(),
            }),
        }
    }
}

fn print(row: &[Value]) -> Vec<String> {
    row.iter().map(Value::to_string).collect()
}

#[test]
fn every_file_gives_the_expected_answers() {
    for entry in fs::read_dir("tests/sql").unwrap() {
        let folder = tempfile::tempdir().unwrap();
        let mut runner = Runner::new(|| async { Ok(Folder(folder.path().to_path_buf())) });
        runner.run_file(entry.unwrap().path()).unwrap();
    }
}
