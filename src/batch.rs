use crate::series::Series;
use crate::table::Column;
use crate::value::Value;

/// Some rows of a table, column by column.
#[derive(Debug, PartialEq)]
pub struct Batch {
    pub rows: usize,
    /// `None` for a column that the question doesn't need.
    pub columns: Vec<Option<Series>>,
}

impl Batch {
    pub fn from_rows(rows: &[Vec<Value>], columns: &[Column], needed: &[bool]) -> Batch {
        let mut found = Vec::new();
        for (position, column) in columns.iter().enumerate() {
            let values = rows.iter().map(|row| &row[position]);
            found.push(needed[position].then(|| Series::from_values(values, column.data_type)));
        }
        Batch {
            rows: rows.len(),
            columns: found,
        }
    }

    pub fn column(&self, position: usize) -> &Series {
        let column = self.columns[position].as_ref();
        column.expect("needed columns are always read")
    }
}
