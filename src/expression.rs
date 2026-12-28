use std::cmp::Ordering;
use std::fmt;

use crate::error::Error;
use crate::value::Value;

/// Something that has a value for every row, such as `price * 2`.
#[derive(Debug, Clone, PartialEq)]
pub enum Expression {
    Constant(Value),
    /// The position of a column in the row.
    Column(usize),
    Math {
        left: Box<Expression>,
        operator: Operator,
        right: Box<Expression>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Operator {
    Add,
    Subtract,
    Multiply,
}

impl fmt::Display for Operator {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Operator::Add => write!(f, "+"),
            Operator::Subtract => write!(f, "-"),
            Operator::Multiply => write!(f, "*"),
        }
    }
}

/// Something that is true or false for every row, such as `price > 2`.
#[derive(Debug, Clone, PartialEq)]
pub enum Condition {
    Compare {
        left: Expression,
        comparison: Comparison,
        right: Expression,
    },
    IsNull(Expression),
    Not(Box<Condition>),
    And(Vec<Condition>),
    Or(Vec<Condition>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Comparison {
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

impl Expression {
    /// Marks the columns that this expression reads.
    pub fn mark_columns(&self, needed: &mut [bool]) {
        match self {
            Expression::Constant(_) => {}
            Expression::Column(position) => needed[*position] = true,
            Expression::Math { left, right, .. } => {
                left.mark_columns(needed);
                right.mark_columns(needed);
            }
        }
    }

    pub fn value(&self, row: &[Value]) -> Result<Value, Error> {
        match self {
            Expression::Constant(value) => Ok(value.clone()),
            Expression::Column(position) => Ok(row[*position].clone()),
            Expression::Math {
                left,
                operator,
                right,
            } => calculate(&left.value(row)?, *operator, &right.value(row)?),
        }
    }
}

/// Anything calculated with NULL is NULL.
fn calculate(left: &Value, operator: Operator, right: &Value) -> Result<Value, Error> {
    let too_big = || Error::TooBig(format!("{left} {operator} {right}"));
    if let (Value::Int(left), Value::Int(right)) = (left, right) {
        let result = match operator {
            Operator::Add => left.checked_add(*right),
            Operator::Subtract => left.checked_sub(*right),
            Operator::Multiply => left.checked_mul(*right),
        };
        return result.map(Value::Int).ok_or_else(too_big);
    }

    let (Some(left), Some(right)) = (left.as_decimal(), right.as_decimal()) else {
        return Ok(Value::Null);
    };
    let result = match operator {
        Operator::Add => left.checked_add(right),
        Operator::Subtract => left.checked_sub(right),
        Operator::Multiply => left.checked_mul(right),
    };
    result.map(Value::Decimal).ok_or_else(too_big)
}

impl Condition {
    pub fn mark_columns(&self, needed: &mut [bool]) {
        match self {
            Condition::Compare { left, right, .. } => {
                left.mark_columns(needed);
                right.mark_columns(needed);
            }
            Condition::IsNull(expression) => expression.mark_columns(needed),
            Condition::Not(condition) => condition.mark_columns(needed),
            Condition::And(parts) | Condition::Or(parts) => {
                for part in parts {
                    part.mark_columns(needed);
                }
            }
        }
    }

    /// `None` means unknown, which is what a comparison with NULL gives.
    pub fn check(&self, row: &[Value]) -> Result<Option<bool>, Error> {
        match self {
            Condition::Compare {
                left,
                comparison,
                right,
            } => {
                let order = left.value(row)?.compare(&right.value(row)?);
                Ok(order.map(|order| comparison.accepts(order)))
            }
            Condition::IsNull(expression) => Ok(Some(expression.value(row)? == Value::Null)),
            Condition::Not(condition) => Ok(condition.check(row)?.map(|known| !known)),
            // One false settles it. Without one, a single unknown leaves it open.
            Condition::And(parts) => {
                let mut result = Some(true);
                for part in parts {
                    match part.check(row)? {
                        Some(true) => {}
                        Some(false) => return Ok(Some(false)),
                        None => result = None,
                    }
                }
                Ok(result)
            }
            // The other way round: one true settles it.
            Condition::Or(parts) => {
                let mut result = Some(false);
                for part in parts {
                    match part.check(row)? {
                        Some(true) => return Ok(Some(true)),
                        Some(false) => {}
                        None => result = None,
                    }
                }
                Ok(result)
            }
        }
    }
}

impl Comparison {
    fn accepts(self, order: Ordering) -> bool {
        match self {
            Comparison::Equal => order.is_eq(),
            Comparison::NotEqual => order.is_ne(),
            Comparison::Less => order.is_lt(),
            Comparison::LessOrEqual => order.is_le(),
            Comparison::Greater => order.is_gt(),
            Comparison::GreaterOrEqual => order.is_ge(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compare(left: Value, comparison: Comparison, right: Value) -> Condition {
        Condition::Compare {
            left: Expression::Constant(left),
            comparison,
            right: Expression::Constant(right),
        }
    }

    /// One condition for each of true, false and unknown.
    fn three() -> [(Option<bool>, Condition); 3] {
        let one_is = |other| compare(Value::Int(1), Comparison::Equal, other);
        [
            (Some(true), one_is(Value::Int(1))),
            (Some(false), one_is(Value::Int(2))),
            (None, one_is(Value::Null)),
        ]
    }

    #[test]
    fn unknown_wins_only_when_the_other_side_leaves_it_open() {
        for (left, left_condition) in three() {
            for (right, right_condition) in three() {
                let and = Condition::And(vec![left_condition.clone(), right_condition.clone()]);
                let expected = match (left, right) {
                    (Some(left), Some(right)) => Some(left && right),
                    (Some(false), None) | (None, Some(false)) => Some(false),
                    _ => None,
                };
                assert_eq!(and.check(&[]), Ok(expected), "{left:?} and {right:?}");

                let or = Condition::Or(vec![left_condition.clone(), right_condition]);
                let expected = match (left, right) {
                    (Some(left), Some(right)) => Some(left || right),
                    (Some(true), None) | (None, Some(true)) => Some(true),
                    _ => None,
                };
                assert_eq!(or.check(&[]), Ok(expected), "{left:?} or {right:?}");
            }
            let not = Condition::Not(Box::new(left_condition));
            assert_eq!(not.check(&[]), Ok(left.map(|left| !left)));
        }
    }

    #[test]
    fn a_result_that_does_not_fit_is_an_error() {
        let largest = Value::Int(i64::MAX);
        let one = Value::Int(1);
        let error = calculate(&largest, Operator::Add, &one).unwrap_err();
        let expected = "The result of 9223372036854775807 + 1 is too big";
        assert_eq!(error.to_string(), expected);
        assert!(calculate(&largest, Operator::Multiply, &largest).is_err());
        assert_eq!(
            calculate(&largest, Operator::Add, &Value::Null),
            Ok(Value::Null)
        );
    }
}
