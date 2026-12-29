//! Turns `DELETE` and `UPDATE` statements into something the database can do.

use sqlparser::ast;

use crate::condition::Condition;
use crate::database::Database;
use crate::error::Error;
use crate::expression::Expression;
use crate::select::{Output, Select};
use crate::statement::{check_nothing_is_left, list, only_table, plain_name, position};
use crate::translate::{self, Scope};

/// `DELETE FROM sales WHERE id = 5`
#[derive(Debug)]
pub struct Delete {
    pub table: String,
    pub condition: Option<Condition>,
}

pub fn delete(delete: &ast::Delete, database: &Database) -> Result<Delete, Error> {
    let ast::FromTable::WithFromKeyword(from) = &delete.from else {
        return Err(Error::Unsupported(delete.to_string()));
    };
    let name = only_table(from)?;
    let table = plain_name(name)?;
    let scope = Scope::new(&table, database.table(&table)?.columns());
    let mut understood = format!("DELETE FROM {name}");
    let condition = condition(&delete.selection, scope, &mut understood)?;
    check_nothing_is_left(delete.to_string(), understood)?;
    Ok(Delete { table, condition })
}

/// `UPDATE sales SET price = price * 2 WHERE id = 5` becomes a question that gives the new
/// rows: `SELECT id, item, price * 2, sold FROM sales WHERE id = 5`.
pub fn update(update: &ast::Update, database: &Database) -> Result<Select, Error> {
    let name = only_table(std::slice::from_ref(&update.table))?;
    let table_name = plain_name(name)?;
    let table = database.table(&table_name)?;
    let scope = Scope::new(&table_name, table.columns());

    let mut expressions: Vec<Option<Expression>> = vec![None; table.columns().len()];
    for assignment in &update.assignments {
        let ast::AssignmentTarget::ColumnName(column) = &assignment.target else {
            return Err(Error::Unsupported(assignment.to_string()));
        };
        let column = plain_name(column)?;
        let position = position(&column, &table_name, table)?;
        let expression = translate::expression(&assignment.value, scope)?.expression;
        if expressions[position].replace(expression).is_some() {
            return Err(Error::ColumnTwice(column));
        }
    }
    let mut outputs = Vec::new();
    for (position, column) in table.columns().iter().enumerate() {
        let mut output = Output::column(position, column);
        if let Some(expression) = expressions[position].take() {
            output.expression = expression;
        }
        outputs.push(output);
    }

    let mut understood = format!("UPDATE {name} SET {}", list(&update.assignments));
    let condition = condition(&update.selection, scope, &mut understood)?;
    check_nothing_is_left(update.to_string(), understood)?;
    Ok(Select {
        table: table_name,
        outputs,
        condition,
        grouping: None,
        order: Vec::new(),
        limit: None,
    })
}

/// The part after WHERE. It's also added to what we understood.
fn condition(
    selection: &Option<ast::Expr>,
    scope: Scope,
    understood: &mut String,
) -> Result<Option<Condition>, Error> {
    let Some(expr) = selection else {
        return Ok(None);
    };
    *understood += &format!(" WHERE {expr}");
    Ok(Some(translate::condition(expr, scope)?))
}
