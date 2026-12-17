//! Bounded CSV/TSV parsing and display order for table previews.

use std::{cmp::Ordering, path::Path};

pub(crate) const MAX_BYTES: usize = 4 * 1024 * 1024;
pub(crate) const MAX_RECORDS: usize = 100_000;
pub(crate) const MAX_COLUMNS: usize = 256;

pub(crate) fn delimiter(path: &Path) -> Option<u8> {
    let extension = path.extension()?.to_str()?;
    if extension.eq_ignore_ascii_case("csv") {
        Some(b',')
    } else if extension.eq_ignore_ascii_case("tsv") {
        Some(b'\t')
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Error {
    TooLarge,
    TooManyRecords,
    TooManyColumns,
    Invalid,
    Paged,
    Unsupported,
}

pub(crate) struct Data {
    records: Vec<csv::StringRecord>,
    pub columns: usize,
}

impl Data {
    pub(crate) fn parse(text: &str, delimiter: u8) -> Result<Self, Error> {
        if text.len() > MAX_BYTES {
            return Err(Error::TooLarge);
        }
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(delimiter)
            .has_headers(false)
            .flexible(true)
            .from_reader(text.as_bytes());
        let mut data = Self {
            records: Vec::new(),
            columns: 0,
        };
        for record in reader.records() {
            let record = record.map_err(|_| Error::Invalid)?;
            if data.records.len() == MAX_RECORDS {
                return Err(Error::TooManyRecords);
            }
            if record.len() > MAX_COLUMNS {
                return Err(Error::TooManyColumns);
            }
            data.columns = data.columns.max(record.len());
            data.records.push(record);
        }
        Ok(data)
    }

    pub(crate) fn row_count(&self, header: bool) -> usize {
        self.records.len().saturating_sub(usize::from(header))
    }

    pub(crate) fn cell(&self, row: usize, column: usize) -> &str {
        self.records
            .get(row)
            .and_then(|record| record.get(column))
            .unwrap_or("")
    }

    pub(crate) fn order(
        &self,
        header: bool,
        query: &str,
        sort: Option<(usize, bool)>,
    ) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        let mut rows: Vec<_> = (usize::from(header)..self.records.len())
            .filter(|&row| {
                query.is_empty()
                    || self.records[row]
                        .iter()
                        .any(|cell| cell.to_lowercase().contains(&query))
            })
            .collect();
        if let Some((column, descending)) = sort {
            let number = |row| {
                let cell = self.cell(row, column).trim();
                cell.parse::<f64>().ok().filter(|number| number.is_finite())
            };
            let numeric = (usize::from(header)..self.records.len())
                .all(|row| self.cell(row, column).trim().is_empty() || number(row).is_some());
            if numeric {
                let mut keyed: Vec<_> = rows.iter().map(|&row| (row, number(row))).collect();
                keyed.sort_by(|&(_, left), &(_, right)| match (left, right) {
                    (Some(left), Some(right)) if descending => right.total_cmp(&left),
                    (Some(left), Some(right)) => left.total_cmp(&right),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => Ordering::Equal,
                });
                rows = keyed.into_iter().map(|(row, _)| row).collect();
            } else {
                rows.sort_by(|&left, &right| {
                    let left = self.cell(left, column);
                    let right = self.cell(right, column);
                    match (left.is_empty(), right.is_empty()) {
                        (true, false) => Ordering::Greater,
                        (false, true) => Ordering::Less,
                        _ if descending => right.cmp(left),
                        _ => left.cmp(right),
                    }
                });
            }
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_fields_keep_separators_and_newlines_and_ragged_rows_are_padded() {
        let data = Data::parse("id,note\r\n10,\"a,b\r\nc\"\r\n2\r\n3,\"a\"\"b\"", b',').unwrap();
        assert_eq!(data.cell(1, 1), "a,b\r\nc");
        assert_eq!(data.cell(2, 1), "");
        assert_eq!(data.cell(3, 1), "a\"b");
        let tsv = Data::parse("id\tnote\n1\t\"a\tb\"", b'\t').unwrap();
        assert_eq!(tsv.cell(1, 1), "a\tb");
    }

    #[test]
    fn sort_is_numeric_stable_and_filtering_keeps_original_record_indices() {
        let data = Data::parse("id,name\n10,Alpha\n2,Beta\n2,ALPHA\n,Alpha", b',').unwrap();
        assert_eq!(data.order(true, "", Some((0, false))), [2, 3, 1, 4]);
        assert_eq!(data.order(true, "alpha", Some((0, true))), [1, 3, 4]);
        assert_eq!(data.order(false, "id", None), [0]);
    }

    #[test]
    fn preview_rejects_oversize_input_and_records() {
        assert!(matches!(
            Data::parse(&"a".repeat(MAX_BYTES + 1), b','),
            Err(Error::TooLarge)
        ));
        assert!(matches!(
            Data::parse(&"x\n".repeat(MAX_RECORDS + 1), b','),
            Err(Error::TooManyRecords)
        ));
        assert!(matches!(
            Data::parse(&",".repeat(MAX_COLUMNS), b','),
            Err(Error::TooManyColumns)
        ));
    }
}
