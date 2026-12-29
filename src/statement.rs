//! Reads SQL and turns each statement into something the database can do.

use sqlparser::ast::{self, Expr, SetExpr};
use sqlparser::dialect::PostgreSqlDialect;
use sqlparser::parser::{Parser, ParserError};
use sqlparser::tokenizer::{Token, Tokenizer};

use crate::change::Change;
use crate::database::Database;
use crate::decimal::MAX_PRECISION;
use crate::edit::{self, Delete};
use crate::error::Error;
use crate::load::Load;
use crate::question;
use crate::select::Select;
use crate::table::{Column, Table};
use crate::translate::{self, Scope};
use crate::value::{DataType, Value};

#[derive(Debug)]
pub enum Statement {
    Change(Change),
    Load(Load),
    Delete(Delete),
    /// The question gives the new rows.
    Update(Select),
    Select(Select),
}

/// Splits the text into statements. It doesn't look at any table yet.
pub fn read(sql: &str) -> Result<Vec<ast::Statement>, Error> {
    Parser::parse_sql(&PostgreSqlDialect {}, sql).map_err(|error| match error {
        ParserError::RecursionLimitExceeded => Error::TooDeep,
        ParserError::ParserError(message) | ParserError::TokenizerError(message) => {
            let message = message
                .replace("Expected: ", "expected ")
                .replace("found: ", "found ")
                .replace(" at Line: ", " at line ")
                .replace(", Column: ", ", column ");
            Error::Syntax(message)
        }
    })
}

/// True once the text ends with a `;` that isn't inside quotes or a comment.
pub fn is_finished(sql: &str) -> bool {
    let Ok(tokens) = Tokenizer::new(&PostgreSqlDialect {}, sql).tokenize() else {
        return false;
    };
    let last = tokens
        .iter()
        .rfind(|token| !matches!(token, Token::Whitespace(_)));
    last == Some(&Token::SemiColon)
}

/// Checks a statement against the tables there are now.
pub fn check(statement: &ast::Statement, database: &Database) -> Result<Statement, Error> {
    match statement {
        ast::Statement::CreateTable(create) => Ok(Statement::Change(create_table(create)?)),
        ast::Statement::Insert(insert) => Ok(Statement::Change(add_rows(insert, database)?)),
        ast::Statement::Delete(delete) => Ok(Statement::Delete(edit::delete(delete, database)?)),
        ast::Statement::Update(update) => Ok(Statement::Update(edit::update(update, database)?)),
        ast::Statement::Copy { .. } => Ok(Statement::Load(load(statement)?)),
        ast::Statement::Query(query) => Ok(Statement::Select(question::select(query, database)?)),
        _ => Err(Error::Unsupported(statement.to_string())),
    }
}

/// `understood` is the statement again, written with only the parts we handle.
/// If the whole is longer, we would be ignoring something.
pub fn check_nothing_is_left(whole: String, understood: String) -> Result<(), Error> {
    if whole == understood {
        Ok(())
    } else {
        Err(Error::PartlyUnsupported(understood))
    }
}

fn create_table(create: &ast::CreateTable) -> Result<Change, Error> {
    let mut columns = Vec::new();
    let mut understood = Vec::new();
    for column in &create.columns {
        columns.push(Column {
            name: translate::name(&column.name),
            data_type: data_type(&column.data_type)?,
        });
        understood.push(format!("{} {}", column.name, column.data_type));
    }
    check_nothing_is_left(
        create.to_string(),
        format!("CREATE TABLE {} ({})", create.name, understood.join(", ")),
    )?;
    Ok(Change::CreateTable {
        name: plain_name(&create.name)?,
        columns,
    })
}

fn data_type(written: &ast::DataType) -> Result<DataType, Error> {
    use ast::ExactNumberInfo::PrecisionAndScale;
    match written {
        ast::DataType::Int(None) | ast::DataType::Integer(None) | ast::DataType::BigInt(None) => {
            Ok(DataType::Int)
        }
        ast::DataType::Decimal(PrecisionAndScale(precision, scale))
        | ast::DataType::Numeric(PrecisionAndScale(precision, scale)) => {
            let precision = u8::try_from(*precision).unwrap_or(u8::MAX);
            let scale = u8::try_from(*scale).unwrap_or(u8::MAX);
            if precision == 0 || precision > MAX_PRECISION || scale > precision {
                return Err(Error::UnknownType(written.to_string()));
            }
            Ok(DataType::Decimal { precision, scale })
        }
        ast::DataType::Date => Ok(DataType::Date),
        ast::DataType::Text | ast::DataType::Varchar(None) => Ok(DataType::Text),
        _ => Err(Error::UnknownType(written.to_string())),
    }
}

fn add_rows(insert: &ast::Insert, database: &Database) -> Result<Change, Error> {
    let ast::TableObject::TableName(name) = &insert.table else {
        return Err(Error::Unsupported(insert.table.to_string()));
    };
    let source = insert.source.as_ref().map(|query| &*query.body);
    let Some(SetExpr::Values(values)) = source else {
        return Err(Error::Unsupported("INSERT without VALUES".to_string()));
    };

    let mut understood = format!("INSERT INTO {name} ");
    if !insert.columns.is_empty() {
        understood += &format!("({}) ", list(&insert.columns));
    }
    let written = values.rows.iter().map(|row| list(&row.content));
    let written: Vec<String> = written.map(|row| format!("({row})")).collect();
    understood += &format!("VALUES {}", written.join(", "));
    check_nothing_is_left(insert.to_string(), understood)?;

    let table_name = plain_name(name)?;
    let table = database.table(&table_name)?;
    let positions = positions(&insert.columns, &table_name, table)?;
    let mut rows = Vec::new();
    for written in &values.rows {
        rows.push(read_row(&written.content, &positions, &table_name, table)?);
    }
    Ok(Change::AddRows {
        table: table_name,
        rows,
    })
}

/// Where each value goes. Without a list of columns that's simply 0, 1, 2 and so on.
fn positions(
    columns: &[ast::ObjectName],
    table_name: &str,
    table: &Table,
) -> Result<Vec<usize>, Error> {
    if columns.is_empty() {
        return Ok((0..table.columns().len()).collect());
    }
    let mut positions = Vec::new();
    for column in columns {
        let name = plain_name(column)?;
        let position = position(&name, table_name, table)?;
        if positions.contains(&position) {
            return Err(Error::ColumnTwice(name));
        }
        positions.push(position);
    }
    Ok(positions)
}

pub fn position(column: &str, table_name: &str, table: &Table) -> Result<usize, Error> {
    let position = table
        .columns()
        .iter()
        .position(|known| known.name == column);
    position.ok_or_else(|| Error::NoColumn {
        column: column.to_string(),
        table: table_name.to_string(),
    })
}

/// Columns that aren't mentioned stay NULL.
fn read_row(
    written: &[Expr],
    positions: &[usize],
    table_name: &str,
    table: &Table,
) -> Result<Vec<Value>, Error> {
    if written.len() != positions.len() {
        return Err(Error::WrongCount {
            table: table_name.to_string(),
            expected: positions.len(),
            found: written.len(),
        });
    }
    // The values of a new row can't refer to columns, so there are none to find.
    let scope = Scope::new(table_name, &[]);
    let mut row = vec![Value::Null; table.columns().len()];
    for (expr, position) in written.iter().zip(positions) {
        let value = translate::expression(expr, scope)?.expression.value()?;
        row[*position] = table.convert(value, *position)?;
    }
    Ok(row)
}

fn load(statement: &ast::Statement) -> Result<Load, Error> {
    let unsupported = || Error::Unsupported(statement.to_string());
    let ast::Statement::Copy {
        source: ast::CopySource::Table { table_name, .. },
        to: false,
        target,
        options,
        ..
    } = statement
    else {
        return Err(unsupported());
    };
    let ast::CopyTarget::File { filename } = target else {
        return Err(unsupported());
    };

    let mut header = false;
    for option in options {
        match option {
            ast::CopyOption::Format(name) if translate::name(name) == "csv" => {}
            ast::CopyOption::Header(yes) => header = *yes,
            _ => return Err(Error::Unsupported(option.to_string())),
        }
    }

    let mut understood = format!("COPY {table_name} FROM {target}");
    if !options.is_empty() {
        understood += &format!(" ({})", list(options));
    }
    check_nothing_is_left(statement.to_string(), understood)?;
    Ok(Load {
        table: plain_name(table_name)?,
        path: filename.into(),
        header,
    })
}

/// The name after FROM. Two tables, or something else than a table, are refused.
pub fn only_table(from: &[ast::TableWithJoins]) -> Result<&ast::ObjectName, Error> {
    match from {
        [from] => match &from.relation {
            ast::TableFactor::Table { name, .. } => Ok(name),
            _ => Err(Error::OneTable),
        },
        _ => Err(Error::OneTable),
    }
}

/// Only plain names. `shop.sales` is refused.
pub fn plain_name(name: &ast::ObjectName) -> Result<String, Error> {
    match name.0.as_slice() {
        [ast::ObjectNamePart::Identifier(ident)] => Ok(translate::name(ident)),
        _ => Err(Error::BadName(name.to_string())),
    }
}

pub fn list<T: ToString>(items: &[T]) -> String {
    let items: Vec<String> = items.iter().map(T::to_string).collect();
    items.join(", ")
}
