//! Turns a `SELECT` statement into a question that's ready to run.

use sqlparser::ast::{self, Expr, SetExpr, TableFactor};

use crate::database::Database;
use crate::error::Error;
use crate::expression::Expression;
use crate::group::Grouping;
use crate::select::{Order, Output, Select};
use crate::statement::{check_nothing_is_left, list, plain_name};
use crate::table::Column;
use crate::translate::{self, Scope};
use crate::value::DataType;

pub fn select(query: &ast::Query, database: &Database) -> Result<Select, Error> {
    let SetExpr::Select(body) = &*query.body else {
        return Err(Error::Unsupported(query.body.to_string()));
    };
    let [from] = body.from.as_slice() else {
        return Err(Error::OneTable);
    };
    let TableFactor::Table { name, .. } = &from.relation else {
        return Err(Error::OneTable);
    };
    let mut understood = format!("SELECT {} FROM {name}", list(&body.projection));

    let table_name = plain_name(name)?;
    let columns = database.table(&table_name)?.columns();
    let scope = Scope::new(&table_name, columns);
    let mut outputs = outputs(&body.projection, columns, scope.with_totals())?;

    let mut condition = None;
    if let Some(expr) = &body.selection {
        understood += &format!(" WHERE {expr}");
        condition = Some(translate::condition(expr, scope)?);
    }

    let mut keys = Vec::new();
    if let ast::GroupByExpr::Expressions(exprs, _) = &body.group_by
        && !exprs.is_empty()
    {
        understood += &format!(" GROUP BY {}", list(exprs));
        for expr in exprs {
            keys.push(key(expr, &outputs, scope)?);
        }
    }

    let mut order = Vec::new();
    if let Some(order_by) = &query.order_by {
        let written;
        (order, written) = read_order(order_by, &outputs, scope.with_totals())?;
        understood += &format!(" ORDER BY {written}");
    }

    let mut limit = None;
    if let Some(ast::LimitClause::LimitOffset {
        limit: Some(expr), ..
    }) = &query.limit_clause
    {
        let Some(rows) = whole_number(expr) else {
            return Err(Error::Unsupported(format!("LIMIT {expr}")));
        };
        understood += &format!(" LIMIT {expr}");
        limit = Some(rows);
    }

    check_nothing_is_left(query.to_string(), understood)?;
    let grouping = group(keys, &mut outputs, &mut order, columns)?;
    Ok(Select {
        table: table_name,
        outputs,
        condition,
        grouping,
        order,
        limit,
    })
}

/// `GROUP BY` takes a column of the answer by position, or any expression without totals.
fn key(expr: &Expr, outputs: &[Output], scope: Scope) -> Result<Expression, Error> {
    let Some(position) = whole_number(expr) else {
        return Ok(translate::expression(expr, scope)?.expression);
    };
    let output = output_at(position, outputs)?;
    if output.expression.has_total() {
        return Err(Error::MisplacedTotal(output.name.clone()));
    }
    Ok(output.expression.clone())
}

/// If the question is about groups, the outputs and the order have to be about them too.
fn group(
    keys: Vec<Expression>,
    outputs: &mut [Output],
    order: &mut [Order],
    columns: &[Column],
) -> Result<Option<Grouping>, Error> {
    let mut expressions: Vec<&mut Expression> = Vec::new();
    expressions.extend(outputs.iter_mut().map(|output| &mut output.expression));
    expressions.extend(order.iter_mut().map(|order| &mut order.expression));
    if keys.is_empty() && !expressions.iter().any(|expression| expression.has_total()) {
        return Ok(None);
    }
    let mut grouping = Grouping {
        keys,
        totals: Vec::new(),
    };
    for expression in expressions {
        *expression = grouping.place(expression.clone(), columns)?;
    }
    Ok(Some(grouping))
}

fn outputs(
    projection: &[ast::SelectItem],
    columns: &[Column],
    scope: Scope,
) -> Result<Vec<Output>, Error> {
    let mut outputs = Vec::new();
    for item in projection {
        let (expr, name) = match item {
            ast::SelectItem::UnnamedExpr(expr) => match expr {
                Expr::Identifier(ident) => (expr, translate::name(ident)),
                _ => (expr, expr.to_string()),
            },
            ast::SelectItem::ExprWithAlias { expr, alias } => (expr, translate::name(alias)),
            ast::SelectItem::Wildcard(_) if item.to_string() == "*" => {
                for (position, column) in columns.iter().enumerate() {
                    outputs.push(Output::column(position, column));
                }
                continue;
            }
            _ => return Err(Error::Unsupported(item.to_string())),
        };
        let typed = translate::expression(expr, scope)?;
        outputs.push(Output {
            name,
            expression: typed.expression,
            is_number: typed.data_type.is_some_and(DataType::is_number),
        });
    }
    Ok(outputs)
}

/// Returns the order, and the same thing as text with only the parts we handle.
fn read_order(
    order_by: &ast::OrderBy,
    outputs: &[Output],
    scope: Scope,
) -> Result<(Vec<Order>, String), Error> {
    let ast::OrderByKind::Expressions(items) = &order_by.kind else {
        return Err(Error::Unsupported(order_by.to_string()));
    };
    let mut order = Vec::new();
    let mut written = Vec::new();
    for item in items {
        let direction = match &item.options.sort {
            None => "",
            Some(ast::OrderBySort::Asc) => " ASC",
            Some(ast::OrderBySort::Desc) => " DESC",
            Some(ast::OrderBySort::Using(_)) => return Err(Error::Unsupported(item.to_string())),
        };
        order.push(Order {
            expression: order_expression(&item.expr, outputs, scope)?,
            descending: direction == " DESC",
        });
        written.push(format!("{}{direction}", item.expr));
    }
    Ok((order, written.join(", ")))
}

/// `ORDER BY` takes a column of the answer, by name or by position, or any expression.
fn order_expression(expr: &Expr, outputs: &[Output], scope: Scope) -> Result<Expression, Error> {
    if let Some(position) = whole_number(expr) {
        return Ok(output_at(position, outputs)?.expression.clone());
    }
    if let Expr::Identifier(ident) = expr {
        let name = translate::name(ident);
        if let Some(output) = outputs.iter().find(|output| output.name == name) {
            return Ok(output.expression.clone());
        }
    }
    Ok(translate::expression(expr, scope)?.expression)
}

/// In SQL the first position is 1.
fn output_at(position: usize, outputs: &[Output]) -> Result<&Output, Error> {
    let output = position.checked_sub(1).and_then(|index| outputs.get(index));
    output.ok_or(Error::NoPosition(position))
}

fn whole_number(expr: &Expr) -> Option<usize> {
    let Expr::Value(value) = expr else {
        return None;
    };
    let ast::Value::Number(digits, false) = &value.value else {
        return None;
    };
    digits.parse().ok()
}
