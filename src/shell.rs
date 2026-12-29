//! The prompt where SQL is typed.

use std::time::Instant;

use rustyline::DefaultEditor;
use rustyline::error::ReadlineError;

use crate::database::{Answer, Database};
use crate::error::Error;
use crate::{grid, statement};

const HELP: &str = "\
CREATE TABLE sales (id INT, item TEXT, price DECIMAL(10,2), sold DATE);
INSERT INTO sales VALUES (1, 'apple', 2.50, '2026-12-01');
COPY sales FROM 'sales.csv' (HEADER);
UPDATE sales SET price = 2.75, sold = NULL WHERE id = 1;
DELETE FROM sales WHERE id = 1;
SELECT item, price * 2 AS double FROM sales WHERE price > 2 ORDER BY item LIMIT 10;
SELECT item, count(*), sum(price) FROM sales GROUP BY item;

SQL can take more than one line and ends with a ;
tables  list the tables
quit    leave";

pub fn start(database: &mut Database) -> Result<(), ReadlineError> {
    let mut editor = DefaultEditor::new()?;
    let mut text = String::new();
    loop {
        let prompt = if text.is_empty() { "> " } else { "  " };
        match editor.readline(prompt) {
            Ok(line) => text.push_str(&line),
            Err(ReadlineError::Interrupted) => {
                text.clear();
                continue;
            }
            Err(ReadlineError::Eof) => {
                if !text.is_empty() {
                    eprintln!("The last statement has no ; at the end, so it didn't run");
                }
                return Ok(());
            }
            Err(error) => return Err(error),
        }

        match text.trim().trim_end_matches(';') {
            "" => {
                text.clear();
                continue;
            }
            "quit" => return Ok(()),
            "help" => println!("{HELP}"),
            "tables" => println!("{}", grid::tables(database)),
            _ if statement::is_finished(&text) => {
                if let Err(error) = run(database, &text) {
                    eprintln!("{error}");
                }
            }
            _ => {
                text.push('\n');
                continue;
            }
        }
        editor.add_history_entry(text.trim())?;
        text.clear();
    }
}

/// Runs the statements one by one and stops at the first that fails.
fn run(database: &mut Database, sql: &str) -> Result<(), Error> {
    for statement in statement::read(sql)? {
        let start = Instant::now();
        match database.run(&statement)? {
            Answer::Created(table) => println!("Created table {table}"),
            Answer::Added { table, rows } => {
                println!("Added {} to {table}", grid::count(rows, "row"));
            }
            Answer::Deleted { table, rows } => {
                println!("Deleted {} from {table}", grid::count(rows, "row"));
            }
            Answer::Changed { table, rows } => {
                println!("Changed {} in {table}", grid::count(rows, "row"));
            }
            Answer::Rows { outputs, rows } => {
                println!("{}", grid::answer(&outputs, &rows, start.elapsed()));
            }
        }
    }
    Ok(())
}
