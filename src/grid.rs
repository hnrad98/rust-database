//! Prints tables with plain text, numbers on the right.

use std::time::Duration;

use comfy_table::{CellAlignment, LineStyle, Table as Grid, TableStyle};

use crate::database::Database;
use crate::select::Output;
use crate::value::Value;

pub fn answer(outputs: &[Output], rows: &[Vec<Value>], time: Duration) -> String {
    let mut grid = new_grid();
    grid.set_header(outputs.iter().map(|output| &output.name));
    grid.add_rows(rows);
    for (output, printed) in outputs.iter().zip(grid.column_iter_mut()) {
        if output.is_number {
            printed.set_cell_alignment(CellAlignment::Right);
        }
    }
    let count = count(rows.len(), "row");
    format!("{}\n{count}, {}", grid.trim_fmt(), milliseconds(time))
}

pub fn tables(database: &Database) -> String {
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

pub fn count(number: usize, thing: &str) -> String {
    let ending = if number == 1 { "" } else { "s" };
    format!("{number} {thing}{ending}")
}

fn new_grid() -> Grid {
    let mut grid = Grid::new();
    grid.load_style(TableStyle::new().header_separator(LineStyle::none().fill('-')));
    grid
}

fn milliseconds(time: Duration) -> String {
    let milliseconds = time.as_secs_f64() * 1000.0;
    if milliseconds < 10.0 {
        format!("{milliseconds:.1} ms")
    } else {
        format!("{milliseconds:.0} ms")
    }
}
