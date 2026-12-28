//! Puts rows into groups. In the end every group is a row again: first the values it's
//! grouped by, then its totals.

use foldhash::{HashMap, HashMapExt};

use crate::batch::Batch;
use crate::error::Error;
use crate::expression::Expression;
use crate::series::Series;
use crate::table::Column;
use crate::texts::Numbering;
use crate::total::{Running, Total};
use crate::value::DataType;

#[derive(Debug, PartialEq)]
pub struct Grouping {
    pub keys: Vec<Expression>,
    pub totals: Vec<Total>,
}

impl Grouping {
    /// Turns an expression about the rows of a table into one about groups.
    pub fn place(&mut self, expression: Expression, table: &[Column]) -> Result<Expression, Error> {
        if let Some(position) = self.keys.iter().position(|key| *key == expression) {
            return Ok(Expression::Column(position));
        }
        match expression {
            Expression::Constant(_) => Ok(expression),
            Expression::Column(position) => Err(Error::NotGrouped(table[position].name.clone())),
            Expression::Math {
                left,
                operator,
                right,
            } => Ok(Expression::Math {
                left: Box::new(self.place(*left, table)?),
                operator,
                right: Box::new(self.place(*right, table)?),
            }),
            Expression::Total(total) => {
                let known = self.totals.iter().position(|known| {
                    known.function == total.function && known.expression == total.expression
                });
                let position = known.unwrap_or(self.totals.len());
                if known.is_none() {
                    self.totals.push(*total);
                }
                Ok(Expression::Column(self.keys.len() + position))
            }
        }
    }

    pub fn mark_columns(&self, needed: &mut [bool]) {
        for key in &self.keys {
            key.mark_columns(needed);
        }
        for total in &self.totals {
            total.expression.mark_columns(needed);
        }
    }
}

pub struct Groups<'a> {
    grouping: &'a Grouping,
    /// One for each key.
    splits: Vec<Split>,
    /// One for each total.
    running: Vec<Running>,
}

/// Splits groups into smaller ones by the values of one key. `GROUP BY sold, item` first
/// splits one group of all rows by `sold`, and then each of the new groups by `item`.
struct Split {
    data_type: DataType,
    /// A block has its own numbers for texts, and here a text gets one for all blocks.
    texts: Numbering,
    /// Which group a row goes to, by the group it was in and its value.
    groups: HashMap<(usize, Option<i64>), usize>,
    /// The same the other way round, by the number of the new group.
    origins: Vec<(usize, Option<i64>)>,
}

impl<'a> Groups<'a> {
    pub fn new(grouping: &'a Grouping) -> Groups<'a> {
        Groups {
            grouping,
            splits: grouping.keys.iter().map(|_| Split::new()).collect(),
            running: grouping.totals.iter().map(Running::new).collect(),
        }
    }

    /// Without GROUP BY there is always one group, even if there are no rows.
    fn count(&self) -> usize {
        self.splits.last().map_or(1, |split| split.origins.len())
    }

    pub fn add(&mut self, batch: &Batch, rows: &[usize]) -> Result<(), Error> {
        let mut groups = vec![0; rows.len()];
        for (key, split) in self.grouping.keys.iter().zip(&mut self.splits) {
            split.split(&mut groups, &key.series(batch, rows)?);
        }
        let count = self.count();
        for (total, running) in self.grouping.totals.iter().zip(&mut self.running) {
            running.add(
                total,
                &total.expression.series(batch, rows)?,
                &groups,
                count,
            );
        }
        Ok(())
    }

    /// Every group becomes a row with its keys and then its totals.
    pub fn finish(self) -> Result<Batch, Error> {
        let rows = self.count();
        let mut columns = Vec::new();
        let mut groups: Vec<usize> = (0..rows).collect();
        for split in self.splits.into_iter().rev() {
            let values = groups.iter().map(|group| split.origins[*group].1).collect();
            groups = groups.iter().map(|group| split.origins[*group].0).collect();
            let texts = split.texts.into_texts();
            columns.push(Some(Series::new(split.data_type, values, texts)));
        }
        columns.reverse();
        for (total, running) in self.grouping.totals.iter().zip(self.running) {
            columns.push(Some(running.finish(total)?));
        }
        Ok(Batch { rows, columns })
    }
}

impl Split {
    fn new() -> Split {
        Split {
            data_type: DataType::Int,
            texts: Numbering::default(),
            groups: HashMap::new(),
            origins: Vec::new(),
        }
    }

    /// `groups` says in which group each row is, and gets the new answer.
    fn split(&mut self, groups: &mut [usize], series: &Series) {
        self.data_type = series.data_type;
        let texts = series.texts.iter();
        let numbers: Vec<i64> = texts.map(|text| self.texts.number(text)).collect();
        for (row, group) in groups.iter_mut().enumerate() {
            let mut value = series.number(row);
            if series.data_type == DataType::Text {
                value = value.map(|number| numbers[number as usize]);
            }
            let origin = (*group, value);
            *group = *self.groups.entry(origin).or_insert_with(|| {
                self.origins.push(origin);
                self.origins.len() - 1
            });
        }
    }
}
