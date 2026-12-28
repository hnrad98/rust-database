//! Puts rows into groups. In the end every group is a row again: first the values it's
//! grouped by, then its totals.

use std::hash::BuildHasher;
use std::sync::Arc;

use foldhash::HashMap;
use foldhash::fast::FixedState;
use rayon::prelude::*;

use crate::batch::Batch;
use crate::column_file::Block;
use crate::error::Error;
use crate::expression::Expression;
use crate::series::Series;
use crate::table::Column;
use crate::texts::{Numbering, Texts};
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

    /// Puts the groups of all sources together. Each share gives a batch.
    pub fn combine(&self, all: &[SourceGroups]) -> Result<Vec<GroupBatch>, Error> {
        let shares: Vec<_> = (0..SHARES)
            .into_par_iter()
            .map(|share| {
                let mut groups = CombinedGroups::new(self);
                for (source, other) in all.iter().enumerate() {
                    groups.add(source, other, &other.shares[share]);
                }
                groups.finish()
            })
            .collect();
        shares.into_iter().collect()
    }
}

/// Groups are shared out by the hash of their keys. A core puts one share together, and
/// never needs a group from another one.
const SHARES: usize = 32;

/// A batch in which every row is a group.
pub struct GroupBatch {
    pub batch: Batch,
    /// Where each group was first seen: the source, and its number there.
    pub places: Vec<(usize, usize)>,
}

/// The groups in the rows of one source.
pub struct SourceGroups {
    /// Every group is a row in these.
    keys: Vec<Series>,
    running: Vec<Running>,
    /// Which groups go to which share.
    shares: Vec<Vec<usize>>,
}

impl SourceGroups {
    /// Without GROUP BY, all rows of a block are one group. If the log knows every total of
    /// it, there's no need to read the block.
    pub fn from_log(grouping: &Grouping, block: &Block) -> Option<SourceGroups> {
        if !grouping.keys.is_empty() {
            return None;
        }
        let totals = grouping.totals.iter();
        let running: Option<Vec<Running>> = totals.map(|total| total.from_log(block)).collect();
        Some(SourceGroups {
            keys: Vec::new(),
            running: running?,
            shares: share_out(&[], 1),
        })
    }

    pub fn new(grouping: &Grouping, batch: &Batch, rows: &[usize]) -> Result<SourceGroups, Error> {
        let mut groups = vec![0; rows.len()];
        // Without GROUP BY there is always one group, even if there are no rows.
        let mut count = 1;
        let mut splits = Vec::new();
        let mut kinds = Vec::new();
        for key in &grouping.keys {
            let series = key.series(batch, rows)?;
            let mut split = Split::default();
            split.split(&mut groups, (0..rows.len()).map(|row| series.number(row)));
            count = split.origins.len();
            splits.push(split);
            kinds.push((series.data_type, series.texts));
        }
        let mut running = Vec::new();
        for total in &grouping.totals {
            let mut new = Running::new(total);
            let values = total.expression.series(batch, rows)?;
            new.add(total, &values, &groups, count);
            running.push(new);
        }
        let keys = keys(splits, kinds, count);
        let shares = share_out(&keys, count);
        Ok(SourceGroups {
            keys,
            running,
            shares,
        })
    }
}

/// The groups of one share, from all sources.
struct CombinedGroups<'a> {
    grouping: &'a Grouping,
    /// One for each key.
    splits: Vec<Split>,
    /// Every source has its own numbers for texts, and here a text gets one for all of them.
    texts: Vec<Numbering>,
    types: Vec<DataType>,
    /// One for each total.
    running: Vec<Running>,
    places: Vec<(usize, usize)>,
}

impl<'a> CombinedGroups<'a> {
    fn new(grouping: &'a Grouping) -> CombinedGroups<'a> {
        CombinedGroups {
            grouping,
            splits: grouping.keys.iter().map(|_| Split::default()).collect(),
            texts: grouping.keys.iter().map(|_| Numbering::default()).collect(),
            types: Vec::new(),
            running: grouping.totals.iter().map(Running::new).collect(),
            places: Vec::new(),
        }
    }

    /// Adds these groups of a source. Each of them is like a row here.
    fn add(&mut self, source: usize, other: &SourceGroups, rows: &[usize]) {
        self.types = other.keys.iter().map(|key| key.data_type).collect();
        let mut groups = vec![0; rows.len()];
        for (position, key) in other.keys.iter().enumerate() {
            let texts = &mut self.texts[position];
            let values = rows.iter().map(|row| match key.data_type {
                DataType::Text => key.text(*row).map(|text| texts.number(text)),
                _ => key.number(*row),
            });
            self.splits[position].split(&mut groups, values);
        }
        for (group, row) in groups.iter().zip(rows) {
            if *group == self.places.len() {
                self.places.push((source, *row));
            }
        }
        let count = self.places.len();
        for (position, total) in self.grouping.totals.iter().enumerate() {
            let other = &other.running[position];
            self.running[position].merge(total, other, rows, &groups, count);
        }
    }

    /// Every group becomes a row with its keys and then its totals.
    fn finish(self) -> Result<GroupBatch, Error> {
        let rows = self.places.len();
        let texts = self
            .texts
            .into_iter()
            .map(|texts| Arc::new(texts.into_texts()));
        let kinds = self.types.into_iter().zip(texts).collect();
        let keys = keys(self.splits, kinds, rows);
        let mut columns: Vec<_> = keys.into_iter().map(Some).collect();
        for (total, running) in self.grouping.totals.iter().zip(self.running) {
            columns.push(Some(running.finish(total)?));
        }
        Ok(GroupBatch {
            batch: Batch { rows, columns },
            places: self.places,
        })
    }
}

fn share_out(keys: &[Series], count: usize) -> Vec<Vec<usize>> {
    // The same in every source, and every time the program runs.
    let state = FixedState::default();
    let mut shares = vec![Vec::new(); SHARES];
    for group in 0..count {
        let mut hash = 0;
        for key in keys {
            hash = match key.data_type {
                DataType::Text => state.hash_one((hash, key.text(group))),
                _ => state.hash_one((hash, key.number(group))),
            };
        }
        shares[hash as usize % SHARES].push(group);
    }
    shares
}

/// Splits groups into smaller ones by the values of one key. `GROUP BY sold, item` first
/// splits one group of all rows by `sold`, and then each of the new groups by `item`.
#[derive(Default)]
struct Split {
    /// Which group a row goes to, by the group it was in and its value.
    groups: HashMap<(usize, Option<i64>), usize>,
    /// The same the other way round, by the number of the new group.
    origins: Vec<(usize, Option<i64>)>,
}

impl Split {
    /// `groups` says in which group each row is, and gets the new answer.
    fn split(&mut self, groups: &mut [usize], values: impl Iterator<Item = Option<i64>>) {
        for (group, value) in groups.iter_mut().zip(values) {
            let origin = (*group, value);
            *group = *self.groups.entry(origin).or_insert_with(|| {
                self.origins.push(origin);
                self.origins.len() - 1
            });
        }
    }
}

/// The values of every key, with one row for each group.
fn keys(splits: Vec<Split>, kinds: Vec<(DataType, Arc<Texts>)>, count: usize) -> Vec<Series> {
    let mut keys = Vec::new();
    let mut groups: Vec<usize> = (0..count).collect();
    for (split, (data_type, texts)) in splits.iter().zip(kinds).rev() {
        let values = groups.iter().map(|group| split.origins[*group].1).collect();
        groups = groups.iter().map(|group| split.origins[*group].0).collect();
        keys.push(Series::new(data_type, values, texts));
    }
    keys.reverse();
    keys
}
