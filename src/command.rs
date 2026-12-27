use crate::error::Error;
use crate::table::Column;
use crate::value::DataType;

const CREATE_USAGE: &str = "create sales id:int item:text price:decimal(10,2) sold:date";
const ADD_USAGE: &str = "add sales 1,apple,2.50,2026-12-01";
const SHOW_USAGE: &str = "show sales";

#[derive(Debug, PartialEq)]
pub enum Command {
    Create { table: String, columns: Vec<Column> },
    Add { table: String, fields: Vec<String> },
    Show { table: String },
    Tables,
    Help,
}

impl Command {
    pub fn parse(line: &str) -> Result<Command, Error> {
        let (word, rest) = split_word(line);
        match word {
            "create" => parse_create(rest),
            "add" => parse_add(rest),
            "show" => parse_show(rest),
            "tables" => Ok(Command::Tables),
            "help" => Ok(Command::Help),
            _ => Err(Error::UnknownCommand(word.to_string())),
        }
    }
}

fn split_word(text: &str) -> (&str, &str) {
    let text = text.trim();
    match text.split_once(char::is_whitespace) {
        Some((word, rest)) => (word, rest.trim_start()),
        None => (text, ""),
    }
}

fn parse_create(rest: &str) -> Result<Command, Error> {
    let (table, rest) = split_word(rest);
    if rest.is_empty() {
        return Err(Error::Usage(CREATE_USAGE));
    }

    let mut columns = Vec::new();
    for word in rest.split_whitespace() {
        columns.push(parse_column(word)?);
    }
    Ok(Command::Create {
        table: table.to_string(),
        columns,
    })
}

fn parse_column(text: &str) -> Result<Column, Error> {
    let (name, data_type) = text.split_once(':').ok_or(Error::Usage(CREATE_USAGE))?;
    Ok(Column {
        name: name.to_string(),
        data_type: DataType::parse(data_type)?,
    })
}

fn parse_add(rest: &str) -> Result<Command, Error> {
    let (table, row) = split_word(rest);
    if row.is_empty() {
        return Err(Error::Usage(ADD_USAGE));
    }
    Ok(Command::Add {
        table: table.to_string(),
        fields: split_fields(row)?,
    })
}

/// Splits a row the way a CSV file does, so "a, b" in quotes stays one field.
fn split_fields(row: &str) -> Result<Vec<String>, Error> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(row.as_bytes());
    match reader.records().next() {
        Some(Ok(record)) => Ok(record.iter().map(String::from).collect()),
        _ => Err(Error::Usage(ADD_USAGE)),
    }
}

fn parse_show(rest: &str) -> Result<Command, Error> {
    let (table, extra) = split_word(rest);
    if table.is_empty() || !extra.is_empty() {
        return Err(Error::Usage(SHOW_USAGE));
    }
    Ok(Command::Show {
        table: table.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(line: &str) -> Vec<String> {
        match Command::parse(line).unwrap() {
            Command::Add { fields, .. } => fields,
            other => panic!("expected a row, got {other:?}"),
        }
    }

    #[test]
    fn reads_a_new_table() {
        let command = Command::parse("  create  sales id:int   price:decimal(10,2) ").unwrap();
        let id = Column {
            name: "id".to_string(),
            data_type: DataType::Int,
        };
        let price = Column {
            name: "price".to_string(),
            data_type: DataType::Decimal {
                precision: 10,
                scale: 2,
            },
        };
        assert_eq!(
            command,
            Command::Create {
                table: "sales".to_string(),
                columns: vec![id, price],
            }
        );
    }

    #[test]
    fn splits_a_row_into_fields() {
        assert_eq!(fields("add sales 1,apple,,"), ["1", "apple", "", ""]);
        assert_eq!(fields(r#"add sales 1,"red, ripe""#), ["1", "red, ripe"]);
        assert_eq!(fields("add sales 1,green pear"), ["1", "green pear"]);
    }

    #[test]
    fn unfinished_commands_show_how_to_write_them() {
        assert_eq!(
            Command::parse("create sales"),
            Err(Error::Usage(CREATE_USAGE))
        );
        assert_eq!(
            Command::parse("create sales id"),
            Err(Error::Usage(CREATE_USAGE))
        );
        assert_eq!(Command::parse("add sales"), Err(Error::Usage(ADD_USAGE)));
        assert_eq!(Command::parse("show"), Err(Error::Usage(SHOW_USAGE)));
        assert_eq!(Command::parse("show a b"), Err(Error::Usage(SHOW_USAGE)));
    }
}
