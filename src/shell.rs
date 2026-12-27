use comfy_table::{CellAlignment, LineStyle, Table as Grid, TableStyle};

use crate::command::Command;
use crate::database::Database;
use crate::error::Error;
use crate::table::Table;

const HELP: &str = "\
create  make a table          create sales id:int item:text price:decimal(10,2) sold:date
add     add one row           add sales 1,apple,2.50,2026-12-01
show    print a table         show sales
tables  list the tables
quit    leave

Types are int, decimal(digits,decimals), date and text. An empty field is NULL.";

/// Runs one line and returns what to print.
pub fn run(database: &mut Database, line: &str) -> Result<String, Error> {
    match Command::parse(line)? {
        Command::Create { table, columns } => {
            database.create_table(&table, columns)?;
            Ok(format!("Created table {table}"))
        }
        Command::Add { table, fields } => {
            database.table_mut(&table)?.add_row(&fields)?;
            Ok(format!("Added 1 row to {table}"))
        }
        Command::Show { table } => Ok(show_table(database.table(&table)?)),
        Command::Tables => Ok(list_tables(database)),
        Command::Help => Ok(HELP.to_string()),
    }
}

fn show_table(table: &Table) -> String {
    let mut grid = new_grid();
    grid.set_header(table.columns().iter().map(|column| &column.name));
    grid.add_rows(table.rows());

    let columns = table.columns().iter().zip(grid.column_iter_mut());
    for (column, printed) in columns {
        if column.data_type.is_number() {
            printed.set_cell_alignment(CellAlignment::Right);
        }
    }
    format!("{}\n{}", grid.trim_fmt(), count(table.rows().len(), "row"))
}

fn list_tables(database: &Database) -> String {
    let mut grid = new_grid();
    grid.set_header(["table", "rows"]);
    for (name, table) in database.tables() {
        grid.add_row([name.clone(), table.rows().len().to_string()]);
    }
    if let Some(rows) = grid.column_mut(1) {
        rows.set_cell_alignment(CellAlignment::Right);
    }
    let total = database.tables().count();
    format!("{}\n{}", grid.trim_fmt(), count(total, "table"))
}

fn new_grid() -> Grid {
    let mut grid = Grid::new();
    grid.load_style(TableStyle::new().header_separator(LineStyle::none().fill('-')));
    grid
}

fn count(number: usize, thing: &str) -> String {
    let ending = if number == 1 { "" } else { "s" };
    format!("{number} {thing}{ending}")
}
