//! Reads the rows of a CSV file.

use std::path::{Path, PathBuf};

use crate::error::Error;
use crate::table::Table;
use crate::value::Value;

/// `COPY sales FROM 'sales.csv' (HEADER)`
#[derive(Debug, PartialEq)]
pub struct Load {
    pub table: String,
    pub path: PathBuf,
    /// The first line holds the names of the columns.
    pub header: bool,
}

/// Every row is read when it's asked for, so the file may be larger than memory.
pub fn read_csv<'a>(
    load: &'a Load,
    table: &'a Table,
) -> Result<impl Iterator<Item = Result<Vec<Value>, Error>> + 'a, Error> {
    let cant_read = |error: csv::Error| Error::CantRead {
        file: load.path.clone(),
        reason: error.to_string(),
    };
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(load.header)
        // Rows of a wrong length get our own error message.
        .flexible(true)
        .from_path(&load.path)
        .map_err(cant_read)?;
    if load.header {
        check_header(reader.headers().map_err(cant_read)?, &load.path, table)?;
    }

    Ok(reader.into_records().map(move |record| {
        let record = record.map_err(cant_read)?;
        let line = record.position().map_or(0, |position| position.line());
        table.read_row(&record).map_err(|reason| Error::InLine {
            file: load.path.clone(),
            line,
            reason: Box::new(reason),
        })
    }))
}

/// Two columns in another order could be loaded into each other without anyone noticing.
fn check_header(header: &csv::StringRecord, path: &Path, table: &Table) -> Result<(), Error> {
    let names: Vec<&str> = table.columns().iter().map(|column| &*column.name).collect();
    let expected = names.join(",");
    let found = header.iter().map(str::trim).collect::<Vec<_>>().join(",");
    if found.to_lowercase() == expected.to_lowercase() {
        return Ok(());
    }
    Err(Error::WrongHeader {
        file: path.to_path_buf(),
        expected,
        found,
    })
}
