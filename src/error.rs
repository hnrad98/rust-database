use std::io;
use std::path::PathBuf;

use thiserror::Error;

use crate::value::DataType;

#[derive(Debug, PartialEq, Error)]
pub enum Error {
    #[error("Can't read this SQL: {0}")]
    Syntax(String),

    #[error("This SQL is too complicated. Use fewer AND, OR and brackets")]
    TooDeep,

    #[error("Not supported: {0}")]
    Unsupported(String),

    #[error("Part of this isn't supported. Without that part it would be: {0}")]
    PartlyUnsupported(String),

    #[error("Name one table after FROM")]
    OneTable,

    #[error("No type {0:?}. Use int, decimal(10,2), date or text")]
    UnknownType(String),

    #[error("{0:?} can't be a name. Use letters, digits and _, starting with a letter")]
    BadName(String),

    #[error("No table {0:?}")]
    NoTable(String),

    #[error("No column {column:?} in table {table}")]
    NoColumn { column: String, table: String },

    #[error("The answer has no column number {0}")]
    NoPosition(usize),

    #[error("There is already a table {0:?}")]
    TableExists(String),

    #[error("Table {0} needs at least one column")]
    NoColumns(String),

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

    #[error("Can't use the number {0}. Write it with at most 18 digits, like 1250 or 0.05")]
    WrongNumber(String),

    #[error("{0:?} isn't a date. Write it like 2026-12-01")]
    NotADate(String),

    #[error("Can't calculate with {0}")]
    NotANumber(DataType),

    #[error("{0} can't go here. Totals only work after SELECT and in ORDER BY")]
    MisplacedTotal(String),

    #[error("Column {0} must be in GROUP BY, or inside a total such as count({0})")]
    NotGrouped(String),

    #[error("Can't compare {0} with {1}")]
    CantCompare(DataType, DataType),

    #[error("The result of {0} is too big")]
    TooBig(String),

    #[error("The result would have more than 18 decimals")]
    TooManyDecimals,

    #[error("Can't open the folder {}: {reason}", .folder.display())]
    CantOpen { folder: PathBuf, reason: String },

    #[error("Can't read {}: {reason}", .file.display())]
    CantRead { file: PathBuf, reason: String },

    #[error("Line {line} of {}: {reason}", .file.display())]
    InLine {
        file: PathBuf,
        line: u64,
        reason: Box<Error>,
    },

    #[error("The first line of {} should be {expected}, not {found}", .file.display())]
    WrongHeader {
        file: PathBuf,
        expected: String,
        found: String,
    },

    #[error("Another program has {} open", .0.display())]
    InUse(PathBuf),

    #[error(
        "changes.log in this folder wasn't made by this version of the program, so it was left alone"
    )]
    NotALog,

    #[error("The log is damaged at save {0}. Nothing was changed")]
    Damaged(u64),

    #[error("Column {column} in the file {file} is damaged")]
    DamagedColumn { column: String, file: String },

    #[error("The file {0} is missing")]
    MissingFile(String),

    #[error("An earlier save failed, so nothing more can be saved. Quit and open it again")]
    SaveFailedBefore,

    #[error("The disk gave an error: {0}")]
    Disk(String),
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Error {
        Error::Disk(error.to_string())
    }
}
