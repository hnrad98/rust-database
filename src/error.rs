use thiserror::Error;

use crate::value::DataType;

#[derive(Debug, PartialEq, Error)]
pub enum Error {
    #[error("No command {0:?}. Type help to see them all")]
    UnknownCommand(String),

    #[error("Write it like this: {0}")]
    Usage(&'static str),

    #[error("No type {0:?}. Use int, decimal(10,2), date or text")]
    UnknownType(String),

    #[error("{0:?} can't be a name. Use letters, digits and _, starting with a letter")]
    BadName(String),

    #[error("No table {0:?}")]
    NoTable(String),

    #[error("There is already a table {0:?}")]
    TableExists(String),

    #[error("Column {0:?} is there twice")]
    ColumnTwice(String),

    #[error("Wrong number of values for table {table}: expected {expected}, found {found}")]
    WrongCount {
        table: String,
        expected: usize,
        found: usize,
    },

    #[error("Column {column} in table {table} takes {data_type}, not {value:?}")]
    WrongValue {
        table: String,
        column: String,
        data_type: DataType,
        value: String,
    },
}
