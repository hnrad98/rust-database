//! The database for a web page. SQL goes in, and a table with text comes out.

use rust_database::database::{self, Database};
use rust_database::grid::count;
use rust_database::memory::MemoryFolder;
use rust_database::statement;
use wasm_bindgen::prelude::*;

/// A page can't show more than this, and handing over every row would take long.
const MOST_ROWS: usize = 100;

/// SQL that's longer than this could need more memory for itself than a browser gives us.
const LONGEST_SQL: usize = 2_000;

/// The files of a database, before it's opened.
#[wasm_bindgen]
#[derive(Default)]
pub struct Files(MemoryFolder);

#[wasm_bindgen]
impl Files {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Files {
        Files::default()
    }

    pub fn add(&self, name: &str, bytes: Vec<u8>) {
        self.0.add(name, bytes);
    }

    pub fn open(self) -> Result<Engine, JsError> {
        let database = Database::open(Box::new(self.0))?;
        Ok(Engine { database })
    }
}

#[wasm_bindgen]
pub struct Engine {
    database: Database,
}

#[wasm_bindgen]
impl Engine {
    /// Runs the statements one by one, and gives back what the last one answered.
    pub fn run(&mut self, sql: &str) -> Result<Answer, JsError> {
        if sql.len() > LONGEST_SQL {
            let error = format!("This is too long, {LONGEST_SQL} characters are the limit");
            return Err(JsError::new(&error));
        }
        let mut last = Answer::default();
        for statement in statement::read(sql)? {
            last = Answer::from(self.database.run(&statement)?);
        }
        Ok(last)
    }

    pub fn tables(&self) -> Vec<Table> {
        let mut tables = Vec::new();
        for (name, table) in self.database.tables() {
            let columns = table.columns().iter();
            tables.push(Table {
                name: name.clone(),
                rows: table.row_count(),
                columns: columns.clone().map(|column| column.name.clone()).collect(),
                types: columns.map(|column| column.data_type.to_string()).collect(),
            });
        }
        tables
    }
}

#[wasm_bindgen(getter_with_clone)]
pub struct Table {
    pub name: String,
    pub rows: usize,
    pub columns: Vec<String>,
    pub types: Vec<String>,
}

/// Either a message or a table. The cells are given row by row.
#[wasm_bindgen(getter_with_clone)]
#[derive(Default)]
pub struct Answer {
    pub message: Option<String>,
    pub names: Vec<String>,
    pub numbers: Vec<u8>,
    pub cells: Vec<String>,
    pub rows: usize,
}

impl From<database::Answer> for Answer {
    fn from(answer: database::Answer) -> Answer {
        let mut found = Answer::default();
        match answer {
            database::Answer::Created(table) => {
                found.message = Some(format!("Created table {table}"));
            }
            database::Answer::Added { table, rows } => {
                found.message = Some(format!("Added {} to {table}", count(rows, "row")));
            }
            database::Answer::Deleted { table, rows } => {
                found.message = Some(format!("Deleted {} from {table}", count(rows, "row")));
            }
            database::Answer::Changed { table, rows } => {
                found.message = Some(format!("Changed {} in {table}", count(rows, "row")));
            }
            database::Answer::Rows { outputs, rows } => {
                found.rows = rows.len();
                for output in outputs {
                    found.numbers.push(output.is_number.into());
                    found.names.push(output.name);
                }
                let shown = rows.iter().take(MOST_ROWS).flatten();
                found.cells = shown.map(ToString::to_string).collect();
            }
        }
        found
    }
}
