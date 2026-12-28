use std::cmp::Ordering;

use crate::batch::Batch;
use crate::column_file::Block;
use crate::error::Error;
use crate::expression::Expression;

/// Something that is true or false for every row, such as `price > 2`.
#[derive(Debug, Clone, PartialEq)]
pub enum Condition {
    Compare {
        left: Expression,
        comparison: Comparison,
        right: Expression,
    },
    IsNull(Expression),
    IsNotNull(Expression),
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

impl Condition {
    pub fn mark_columns(&self, needed: &mut [bool]) {
        match self {
            Condition::Compare { left, right, .. } => {
                left.mark_columns(needed);
                right.mark_columns(needed);
            }
            Condition::IsNull(expression) | Condition::IsNotNull(expression) => {
                expression.mark_columns(needed);
            }
            Condition::And(parts) | Condition::Or(parts) => {
                for part in parts {
                    part.mark_columns(needed);
                }
            }
        }
    }

    /// Whether this can be true for any row in the block, going by the smallest and the
    /// largest values. Only a comparison between a column and a constant can tell.
    pub fn is_possible(&self, block: &Block) -> bool {
        match self {
            Condition::Compare {
                left: Expression::Column(position),
                comparison,
                right: Expression::Constant(value),
            } => {
                let piece = &block.pieces[*position];
                let smallest = piece.smallest.compare(value);
                let largest = piece.largest.compare(value);
                match (smallest, largest) {
                    (Some(smallest), Some(largest)) => comparison.is_possible(smallest, largest),
                    _ => true,
                }
            }
            Condition::And(parts) => parts.iter().all(|part| part.is_possible(block)),
            Condition::Or(parts) => parts.iter().any(|part| part.is_possible(block)),
            _ => true,
        }
    }

    /// The rows for which this is true. A row for which it's unknown isn't one of them.
    pub fn filter(&self, batch: &Batch, rows: &[usize]) -> Result<Vec<usize>, Error> {
        let is_true = match self {
            Condition::Compare {
                left,
                comparison,
                right,
            } => {
                let left = left.series(batch, rows)?;
                left.compare(*comparison, &right.series(batch, rows)?)
            }
            Condition::IsNull(expression) => {
                let series = expression.series(batch, rows)?;
                (0..rows.len()).map(|row| series.is_null(row)).collect()
            }
            Condition::IsNotNull(expression) => {
                let series = expression.series(batch, rows)?;
                (0..rows.len()).map(|row| !series.is_null(row)).collect()
            }
            // Each part only looks at the rows that the ones before it left over.
            Condition::And(parts) => {
                let mut rows = rows.to_vec();
                for part in parts {
                    rows = part.filter(batch, &rows)?;
                }
                return Ok(rows);
            }
            // Here it's the other way round: a row that's in needs no second look.
            Condition::Or(parts) => {
                let mut found = vec![false; batch.rows];
                let mut open = rows.to_vec();
                for part in parts {
                    for row in part.filter(batch, &open)? {
                        found[row] = true;
                    }
                    open.retain(|row| !found[*row]);
                }
                rows.iter().map(|row| found[*row]).collect()
            }
        };
        let pairs = rows.iter().zip(is_true);
        Ok(pairs.filter(|(_, yes)| *yes).map(|(row, _)| *row).collect())
    }

    /// The condition that's true where this one is false. Where this one is unknown,
    /// because of a NULL, the other is too.
    pub fn opposite(self) -> Condition {
        let opposites = |parts: Vec<Condition>| parts.into_iter().map(Condition::opposite);
        match self {
            Condition::Compare {
                left,
                comparison,
                right,
            } => Condition::Compare {
                left,
                comparison: comparison.opposite(),
                right,
            },
            Condition::IsNull(expression) => Condition::IsNotNull(expression),
            Condition::IsNotNull(expression) => Condition::IsNull(expression),
            Condition::And(parts) => Condition::Or(opposites(parts).collect()),
            Condition::Or(parts) => Condition::And(opposites(parts).collect()),
        }
    }
}

impl Comparison {
    pub fn accepts(self, order: Ordering) -> bool {
        match self {
            Comparison::Equal => order.is_eq(),
            Comparison::NotEqual => order.is_ne(),
            Comparison::Less => order.is_lt(),
            Comparison::LessOrEqual => order.is_le(),
            Comparison::Greater => order.is_gt(),
            Comparison::GreaterOrEqual => order.is_ge(),
        }
    }

    /// The same for values between a smallest and a largest one, each of which was
    /// compared with the value on the right.
    fn is_possible(self, smallest: Ordering, largest: Ordering) -> bool {
        match self {
            Comparison::Equal => smallest.is_le() && largest.is_ge(),
            Comparison::NotEqual => smallest.is_ne() || largest.is_ne(),
            Comparison::Less | Comparison::LessOrEqual => self.accepts(smallest),
            Comparison::Greater | Comparison::GreaterOrEqual => self.accepts(largest),
        }
    }

    /// The comparison that says the same with left and right swapped.
    pub fn mirrored(self) -> Comparison {
        match self {
            Comparison::Equal | Comparison::NotEqual => self,
            Comparison::Less => Comparison::Greater,
            Comparison::Greater => Comparison::Less,
            Comparison::LessOrEqual => Comparison::GreaterOrEqual,
            Comparison::GreaterOrEqual => Comparison::LessOrEqual,
        }
    }

    fn opposite(self) -> Comparison {
        match self {
            Comparison::Equal => Comparison::NotEqual,
            Comparison::NotEqual => Comparison::Equal,
            Comparison::Less => Comparison::GreaterOrEqual,
            Comparison::GreaterOrEqual => Comparison::Less,
            Comparison::Greater => Comparison::LessOrEqual,
            Comparison::LessOrEqual => Comparison::Greater,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::Value;

    fn is_true(condition: &Condition) -> bool {
        let one_row = Batch {
            rows: 1,
            columns: Vec::new(),
        };
        condition.filter(&one_row, &[0]) == Ok(vec![0])
    }

    /// One condition for each of true, false and unknown.
    fn three() -> [(Option<bool>, Condition); 3] {
        let one_is = |other| Condition::Compare {
            left: Expression::Constant(Value::Int(1)),
            comparison: Comparison::Equal,
            right: Expression::Constant(other),
        };
        [
            (Some(true), one_is(Value::Int(1))),
            (Some(false), one_is(Value::Int(2))),
            (None, one_is(Value::Null)),
        ]
    }

    const COMPARISONS: [Comparison; 6] = [
        Comparison::Equal,
        Comparison::NotEqual,
        Comparison::Less,
        Comparison::LessOrEqual,
        Comparison::Greater,
        Comparison::GreaterOrEqual,
    ];

    #[test]
    fn every_comparison_has_an_opposite_and_a_mirror_image() {
        for comparison in COMPARISONS {
            for order in [Ordering::Less, Ordering::Equal, Ordering::Greater] {
                let accepted = comparison.accepts(order);
                assert_eq!(comparison.opposite().accepts(order), !accepted);
                assert_eq!(comparison.mirrored().accepts(order.reverse()), accepted);
            }
        }
    }

    #[test]
    fn a_block_is_skipped_only_if_nothing_in_it_can_match() {
        for comparison in COMPARISONS {
            for (smallest, largest) in [(2, 2), (2, 3), (2, 5)] {
                for value in 1..=6 {
                    let possible =
                        comparison.is_possible(smallest.cmp(&value), largest.cmp(&value));
                    let mut all = smallest..=largest;
                    let expected = all.any(|number| comparison.accepts(number.cmp(&value)));
                    assert_eq!(possible, expected, "{smallest} to {largest}, {value}");
                }
            }
        }
    }

    #[test]
    fn unknown_wins_only_when_the_other_side_leaves_it_open() {
        for (left, left_condition) in three() {
            for (right, right_condition) in three() {
                let parts = vec![left_condition.clone(), right_condition];
                let and = match (left, right) {
                    (Some(left), Some(right)) => Some(left && right),
                    (Some(false), None) | (None, Some(false)) => Some(false),
                    _ => None,
                };
                let condition = Condition::And(parts.clone());
                assert_eq!(is_true(&condition), and == Some(true));
                assert_eq!(is_true(&condition.opposite()), and == Some(false));

                let or = match (left, right) {
                    (Some(left), Some(right)) => Some(left || right),
                    (Some(true), None) | (None, Some(true)) => Some(true),
                    _ => None,
                };
                let condition = Condition::Or(parts);
                assert_eq!(is_true(&condition), or == Some(true));
                assert_eq!(is_true(&condition.opposite()), or == Some(false));
            }
        }
    }
}
