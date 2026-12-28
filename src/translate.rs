//! Turns the expressions of the SQL library into ours, and checks names and types.

use sqlparser::ast::{self, BinaryOperator, Expr, Ident, InTarget, UnaryOperator};

use crate::condition::{Comparison, Condition};
use crate::decimal::{Decimal, MAX_PRECISION};
use crate::error::Error;
use crate::expression::{Expression, Operator};
use crate::table::Column;
use crate::total::{Function, Total};
use crate::value::{DataType, Value};

/// Deeper than this and the program could run out of stack, which can't be caught.
const MAX_DEPTH: usize = 100;

/// The table that names in an expression refer to.
#[derive(Clone, Copy)]
pub struct Scope<'a> {
    table: &'a str,
    columns: &'a [Column],
    totals_allowed: bool,
    depth: usize,
}

impl<'a> Scope<'a> {
    pub fn new(table: &'a str, columns: &'a [Column]) -> Scope<'a> {
        Scope {
            table,
            columns,
            totals_allowed: false,
            depth: 0,
        }
    }

    pub fn with_totals(self) -> Scope<'a> {
        Scope {
            totals_allowed: true,
            ..self
        }
    }

    /// For the parts inside an expression.
    fn deeper(self) -> Result<Scope<'a>, Error> {
        if self.depth == MAX_DEPTH {
            return Err(Error::TooDeep);
        }
        Ok(Scope {
            depth: self.depth + 1,
            ..self
        })
    }
}

/// An expression and what it gives. The type is `None` for a plain NULL.
#[derive(Debug, Clone)]
pub struct Typed {
    pub expression: Expression,
    pub data_type: Option<DataType>,
}

/// Names are the same in capitals and small letters, so we keep them all small.
pub fn name(ident: &Ident) -> String {
    ident.value.to_lowercase()
}

pub fn expression(expr: &Expr, scope: Scope) -> Result<Typed, Error> {
    let scope = scope.deeper()?;
    match expr {
        Expr::Nested(inside) => expression(inside, scope),
        Expr::Identifier(ident) => column(&name(ident), scope),
        Expr::Value(value) => constant(&value.value),
        Expr::TypedString(typed) if typed.data_type == ast::DataType::Date => {
            let text = constant(&typed.value.value)?;
            to_date(text)
        }
        Expr::UnaryOp {
            op: UnaryOperator::Minus,
            expr,
        } => {
            let zero = typed(Value::Int(0), DataType::Int);
            math(zero, Operator::Subtract, expression(expr, scope)?)
        }
        Expr::BinaryOp { left, op, right } => {
            let operator = match op {
                BinaryOperator::Plus => Operator::Add,
                BinaryOperator::Minus => Operator::Subtract,
                BinaryOperator::Multiply => Operator::Multiply,
                _ => return Err(unsupported(expr)),
            };
            math(
                expression(left, scope)?,
                operator,
                expression(right, scope)?,
            )
        }
        Expr::Function(function) => total(function, scope),
        _ => Err(unsupported(expr)),
    }
}

pub fn condition(expr: &Expr, scope: Scope) -> Result<Condition, Error> {
    let scope = scope.deeper()?;
    match expr {
        Expr::Nested(inside) => condition(inside, scope),
        Expr::UnaryOp {
            op: UnaryOperator::Not,
            expr,
        } => Ok(condition(expr, scope)?.opposite()),
        Expr::IsNull(inside) => Ok(Condition::IsNull(expression(inside, scope)?.expression)),
        Expr::IsNotNull(inside) => Ok(Condition::IsNotNull(expression(inside, scope)?.expression)),
        Expr::BinaryOp { left, op, right } => {
            let comparison = match op {
                BinaryOperator::And => {
                    let parts = vec![condition(left, scope)?, condition(right, scope)?];
                    return Ok(Condition::And(parts));
                }
                BinaryOperator::Or => {
                    let parts = vec![condition(left, scope)?, condition(right, scope)?];
                    return Ok(Condition::Or(parts));
                }
                BinaryOperator::Eq => Comparison::Equal,
                BinaryOperator::NotEq => Comparison::NotEqual,
                BinaryOperator::Lt => Comparison::Less,
                BinaryOperator::LtEq => Comparison::LessOrEqual,
                BinaryOperator::Gt => Comparison::Greater,
                BinaryOperator::GtEq => Comparison::GreaterOrEqual,
                _ => return Err(unsupported(expr)),
            };
            compare(
                expression(left, scope)?,
                comparison,
                expression(right, scope)?,
            )
        }
        Expr::Between {
            expr,
            negated,
            low,
            high,
        } => {
            let value = expression(expr, scope)?;
            let low = expression(low, scope)?;
            let high = expression(high, scope)?;
            let between = Condition::And(vec![
                compare(value.clone(), Comparison::GreaterOrEqual, low)?,
                compare(value, Comparison::LessOrEqual, high)?,
            ]);
            Ok(if *negated {
                between.opposite()
            } else {
                between
            })
        }
        Expr::In {
            expr,
            target: InTarget::List(list),
            negated,
            global: false,
        } => {
            let value = expression(expr, scope)?;
            let mut equals = Vec::new();
            for item in list {
                let item = expression(item, scope)?;
                equals.push(compare(value.clone(), Comparison::Equal, item)?);
            }
            let found = Condition::Or(equals);
            Ok(if *negated { found.opposite() } else { found })
        }
        _ => Err(unsupported(expr)),
    }
}

fn column(name: &str, scope: Scope) -> Result<Typed, Error> {
    let position = scope.columns.iter().position(|column| column.name == name);
    let Some(position) = position else {
        return Err(Error::NoColumn {
            column: name.to_string(),
            table: scope.table.to_string(),
        });
    };
    Ok(Typed {
        expression: Expression::Column(position),
        data_type: Some(scope.columns[position].data_type),
    })
}

fn total(written: &ast::Function, scope: Scope) -> Result<Typed, Error> {
    let text = written.to_string();
    let unsupported = || Error::Unsupported(text.clone());
    let name = written.name.to_string();
    let function = Function::named(&name.to_lowercase()).ok_or_else(unsupported)?;
    let ast::FunctionArguments::List(arguments) = &written.args else {
        return Err(unsupported());
    };
    let [ast::FunctionArg::Unnamed(argument)] = arguments.args.as_slice() else {
        return Err(unsupported());
    };
    // There may be more to it, such as count(DISTINCT item).
    if text != format!("{name}({argument})") {
        return Err(unsupported());
    }
    if !scope.totals_allowed {
        return Err(Error::MisplacedTotal(text));
    }

    let inside = match argument {
        ast::FunctionArgExpr::Expr(expr) => {
            let scope = Scope {
                totals_allowed: false,
                ..scope
            };
            expression(expr, scope)?
        }
        // count(*) counts rows, so it gets something that's never NULL.
        ast::FunctionArgExpr::Wildcard if function == Function::Count => {
            typed(Value::Int(1), DataType::Int)
        }
        _ => return Err(unsupported()),
    };
    let data_type = inside.data_type.unwrap_or(DataType::Int);
    Ok(Typed {
        data_type: Some(function.result(data_type)?),
        expression: Expression::Total(Box::new(Total {
            text,
            function,
            expression: inside.expression,
            data_type,
        })),
    })
}

fn constant(value: &ast::Value) -> Result<Typed, Error> {
    match value {
        ast::Value::Null => Ok(Typed {
            expression: Expression::Constant(Value::Null),
            data_type: None,
        }),
        ast::Value::SingleQuotedString(text) => {
            Ok(typed(Value::Text(text.clone()), DataType::Text))
        }
        ast::Value::Number(text, _) => number(text),
        _ => Err(Error::Unsupported(value.to_string())),
    }
}

fn number(text: &str) -> Result<Typed, Error> {
    let Some((_, fraction)) = text.split_once('.') else {
        let number = text
            .parse()
            .map_err(|_| Error::WrongNumber(text.to_string()))?;
        return Ok(typed(Value::Int(number), DataType::Int));
    };
    let scale = fraction.len().min(MAX_PRECISION as usize) as u8;
    let decimal = Decimal::parse(text, MAX_PRECISION, scale);
    let decimal = decimal.ok_or_else(|| Error::WrongNumber(text.to_string()))?;
    Ok(typed(Value::Decimal(decimal), decimal_type(scale)))
}

fn math(left: Typed, operator: Operator, right: Typed) -> Result<Typed, Error> {
    let data_type = match (scale(&left)?, scale(&right)?) {
        (Some(left), Some(right)) => {
            let scale = match operator {
                Operator::Add | Operator::Subtract => left.max(right),
                Operator::Multiply => left + right,
            };
            if scale > MAX_PRECISION {
                return Err(Error::TooManyDecimals);
            }
            Some(decimal_type(scale))
        }
        _ => None,
    };
    let only_whole =
        left.data_type == Some(DataType::Int) && right.data_type == Some(DataType::Int);
    Ok(Typed {
        expression: Expression::Math {
            left: Box::new(left.expression),
            operator,
            right: Box::new(right.expression),
        },
        data_type: if only_whole {
            Some(DataType::Int)
        } else {
            data_type
        },
    })
}

/// The number of decimals, or `None` for a plain NULL.
fn scale(side: &Typed) -> Result<Option<u8>, Error> {
    match side.data_type {
        None => Ok(None),
        Some(DataType::Int) => Ok(Some(0)),
        Some(DataType::Decimal { scale, .. }) => Ok(Some(scale)),
        Some(other) => Err(Error::NotANumber(other)),
    }
}

fn compare(left: Typed, comparison: Comparison, right: Typed) -> Result<Condition, Error> {
    // A date may be written as plain text: sold > '2026-12-01'
    let (left, right) = match (left.data_type, right.data_type) {
        (Some(DataType::Date), Some(DataType::Text)) => (left, to_date(right)?),
        (Some(DataType::Text), Some(DataType::Date)) => (to_date(left)?, right),
        _ => (left, right),
    };
    if let (Some(left), Some(right)) = (left.data_type, right.data_type) {
        let both_numbers = left.is_number() && right.is_number();
        if left != right && !both_numbers {
            return Err(Error::CantCompare(left, right));
        }
    }
    // A constant goes on the right, so 5 < id becomes id > 5.
    if let Expression::Constant(_) = left.expression {
        return Ok(Condition::Compare {
            left: right.expression,
            comparison: comparison.mirrored(),
            right: left.expression,
        });
    }
    Ok(Condition::Compare {
        left: left.expression,
        comparison,
        right: right.expression,
    })
}

fn to_date(text: Typed) -> Result<Typed, Error> {
    let Expression::Constant(value) = &text.expression else {
        return Err(Error::CantCompare(DataType::Date, DataType::Text));
    };
    let date = value.clone().convert(DataType::Date);
    let date = date.ok_or_else(|| Error::NotADate(value.to_string()))?;
    Ok(typed(date, DataType::Date))
}

fn typed(value: Value, data_type: DataType) -> Typed {
    Typed {
        expression: Expression::Constant(value),
        data_type: Some(data_type),
    }
}

fn decimal_type(scale: u8) -> DataType {
    DataType::Decimal {
        precision: MAX_PRECISION,
        scale,
    }
}

fn unsupported(expr: &Expr) -> Error {
    Error::Unsupported(expr.to_string())
}
