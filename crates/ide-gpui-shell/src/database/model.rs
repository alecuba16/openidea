//! The result grid's data model: row/cell value types over `ide_db`'s
//! `QueryResult` (the type `ops/db.rs` returns), mirroring
//! `src/features/database/model.ts` and `Grid.tsx`'s cell semantics.

use ide_db::{DbDriver, ResultColumn, TruncatedCell};
use std::collections::HashMap;

/// The grid's truncation limit before a cell shows `…` (Grid.tsx
/// cellPreview.ts:1 `CELL_PREVIEW_LIMIT`).
pub const CELL_PREVIEW_LIMIT: usize = 1000;

/// The value a cell shows in place of SQL NULL (Grid.tsx:987 `<null>`).
pub const NULL_TEXT: &str = "<null>";

/// One column of a result: header name plus DB type for the badge (Grid.tsx:42
/// `GridColumn`, simplified: key/nullable/default metadata lands with B8's
/// table editor).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    /// SQL name; aliases can repeat, selection uses positions (Grid.tsx:789).
    pub name: String,
    /// The DB's type name (`""` when unknown), Grid.tsx:44.
    pub type_name: String,
    /// Right-aligned when the type (or every sampled value) is numeric
    /// (Grid.tsx:55-63 `isNumericColumn`).
    pub numeric: bool,
}

impl Column {
    /// The header tooltip, Grid.tsx:793 `${c.name}: ${c.type}`.
    pub fn tooltip(&self) -> String {
        format!("{}: {}", self.name, self.type_name)
    }
}

/// Grid.tsx:55-63: a type is numeric by its name, else when every sampled
/// value parses as a number (`""`/`null`/`unknown` types sample their values).
pub fn is_numeric_column(type_name: &str, sample: &[Option<String>]) -> bool {
    let lowered = type_name.to_ascii_lowercase();
    if !(lowered.is_empty() || lowered == "null" || lowered == "unknown") {
        (matches!(lowered.as_str(), "bit")
            || ["int", "num", "dec", "real", "float", "double", "money", "serial"].iter().any(|k| lowered.contains(k))
            || lowered.starts_with("fixed"))
            && !lowered.contains("point")
            && !lowered.contains("interval")
    } else {
        let values: Vec<&String> = sample.iter().flatten().collect();
        !values.is_empty() && values.iter().all(|v| v.parse::<f64>().map(|f| f.is_finite()).unwrap_or(false))
    }
}

/// model.ts:172 `supportsExplain`: every driver but JDBC, except a
/// DuckDB vendor.
pub fn supports_explain(driver: DbDriver, vendor: Option<&str>) -> bool {
    driver != DbDriver::Jdbc || vendor.is_some_and(|v| v.eq_ignore_ascii_case("duckdb"))
}

/// A whole-value length (UTF-16) of a cell shown cut short, Grid.tsx:73
/// `truncated`; `None` when the value is whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    /// Length of the whole value in UTF-16 code units.
    pub total_utf16: usize,
}

/// One cell's display payload, Grid.tsx:926-996: NULL text, preview-truncated
/// text, whole-value cut marker, numeric dot-zero trimming.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CellValue {
    /// SQL NULL: `<null>` in the muted null style (Grid.tsx:993).
    Null,
    /// A value, possibly cut: shown text plus its whole length when cut.
    Text { text: String, cut: Option<Cut> },
}

impl CellValue {
    /// The row/cell text from a `QueryResult`, with cut info from its
    /// `truncated` list (Grid.tsx:927-928).
    pub fn from_result(value: Option<String>, total_utf16: Option<usize>) -> Self {
        match value {
            None => CellValue::Null,
            Some(text) => CellValue::Text { text, cut: total_utf16.map(|total| Cut { total_utf16: total }) },
        }
    }

    /// NULL is falsy (Grid.test.tsx:274 "preserves null display").
    pub fn is_null(&self) -> bool {
        matches!(self, CellValue::Null)
    }

    /// Display text: the `<null>` marker for NULL, else `displayed()`
    /// (Grid.tsx:151, 989-995).
    pub fn display(&self, numeric: bool) -> String {
        match self {
            CellValue::Null => NULL_TEXT.to_string(),
            CellValue::Text { text, cut } => {
                let _ = cut;
                displayed(text, numeric)
            }
        }
    }

    /// One-line preview text with `…` beyond the limit, never splitting a
    /// surrogate pair (cellPreview.ts:4-10 `cellPreview`).
    pub fn preview(&self) -> String {
        match self {
            CellValue::Null => String::new(),
            CellValue::Text { text, .. } => cell_preview(text),
        }
    }
}

/// Grid.tsx:151: SQLite renders whole REALs as `3108.0`; IDEA shows `3108`.
pub fn displayed(value: &str, numeric: bool) -> String {
    if numeric && value.len() >= 2 {
        let body = &value[..value.len() - 2];
        if !body.is_empty() && body.parse::<i64>().is_ok() && value.ends_with(".0") {
            return body.to_string();
        }
    }
    value.to_string()
}

/// cellPreview.ts:4-10: bound text without splitting a surrogate pair.
pub fn cell_preview(value: &str) -> String {
    let units: Vec<u16> = value.encode_utf16().collect();
    if units.len() <= CELL_PREVIEW_LIMIT {
        return value.to_string();
    }
    let mut end = CELL_PREVIEW_LIMIT;
    // A high surrogate at the boundary is not split.
    if (0xd800..=0xdbff).contains(&units[end - 1]) {
        end -= 1;
    }
    let prefix: Vec<u16> = units[..end].to_vec();
    let mut text = String::from_utf16_lossy(&prefix);
    text.push('\u{2026}');
    text
}

/// The rows and columns a grid shows: one page of a result, columns keyed by
/// position (Grid.tsx:68-72 `columns`/`rowCount`/`value` props).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridData {
    pub columns: Vec<Column>,
    /// Cell text; `None` per cell is SQL NULL (QueryResult::rows).
    pub rows: Vec<Vec<Option<String>>>,
    /// Whole-value lengths in UTF-16 per cut cell (QueryResult::truncated).
    pub truncated: HashMap<(usize, usize), usize>,
}

impl GridData {
    /// Build a page from a `QueryResult`: column numericness samples the first
    /// 50 rows (Grid.tsx:245-250).
    pub fn from_query_result(result: &ide_db::QueryResult) -> Self {
        let columns: Vec<Column> = result
            .columns
            .iter()
            .enumerate()
            .map(|(col, ResultColumn { name, type_name })| {
                let sample: Vec<Option<String>> =
                    result.rows.iter().take(50).map(|row| row.get(col).cloned().flatten()).collect();
                Column {
                    name: name.clone(),
                    type_name: type_name.clone(),
                    numeric: is_numeric_column(type_name, &sample),
                }
            })
            .collect();
        let truncated = result
            .truncated
            .iter()
            .map(|TruncatedCell { row, column, length, .. }| ((*row as usize, *column as usize), *length as usize))
            .collect();
        Self { columns, rows: result.rows.clone(), truncated }
    }

    /// Grid.tsx:72: `None` past the table's bounds.
    pub fn cell(&self, row: usize, col: usize) -> Option<CellValue> {
        let value = self.rows.get(row)?.get(col).cloned().flatten();
        Some(CellValue::from_result(value, self.truncated.get(&(row, col)).copied()))
    }

    /// Grid.tsx:95: a cut cell's whole-length marker for its tooltip
    /// ("Only the first {shown} of {total}…").
    pub fn cut_len(&self, row: usize, col: usize) -> Option<usize> {
        self.truncated.get(&(row, col)).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_db::{QueryResult, ResultColumn};

    fn result(columns: &[(&str, &str)], rows: Vec<Vec<Option<String>>>) -> QueryResult {
        QueryResult {
            statement: String::new(),
            columns: columns.iter().map(|(n, t)| ResultColumn { name: (*n).into(), type_name: (*t).into() }).collect(),
            rows,
            affected: None,
            has_more: false,
            elapsed_ms: 0.0,
            execution_ms: 0.0,
            truncated: Vec::new(),
        }
    }

    /// Grid.test.tsx:45: aliases repeat, cells stay positional.
    #[test]
    fn duplicate_aliases_keep_positional_cells() {
        let data = GridData::from_query_result(&result(
            &[("a", "INTEGER"), ("a", "TEXT")],
            vec![vec![Some("1".into()), Some("x".into())], vec![Some("2".into()), Some("y".into())]],
        ));
        assert_eq!(data.columns.len(), 2);
        assert_eq!(data.cell(1, 0).unwrap().display(false), "2");
        assert_eq!(data.cell(1, 1).unwrap().display(false), "y");
    }

    #[test]
    fn null_renders_marker_and_preview_empty() {
        let data = GridData::from_query_result(&result(&[("a", "")], vec![vec![None]]));
        let cell = data.cell(0, 0).unwrap();
        assert!(cell.is_null());
        assert_eq!(cell.display(false), "<null>");
        assert_eq!(cell.preview(), "");
    }

    #[test]
    fn numeric_dot_zero_trimmed_only_for_numeric_columns() {
        assert_eq!(displayed("3108.0", true), "3108");
        assert_eq!(displayed("3108.5", true), "3108.5");
        assert_eq!(displayed("3108.0", false), "3108.0");
        assert_eq!(displayed("1.5.0", true), "1.5.0");
    }

    /// cellPreview: surrogate pairs survive the cut (cellPreview.ts:8-9).
    #[test]
    fn preview_limits_and_keeps_surrogate_pairs() {
        assert_eq!(cell_preview("short"), "short");
        let long = "é".repeat(1200); // 1200 UTF-16 units (each BMP)
        let preview = cell_preview(&long);
        assert!(preview.ends_with('\u{2026}'));
        assert_eq!(preview.chars().count(), CELL_PREVIEW_LIMIT + 1);
        // A 1000-unit string ending on a high surrogate steps back one unit.
        let mut with_pair = "x".repeat(999);
        with_pair.push('\u{1F600}'); // surrogate pair straddles the limit
        let preview = cell_preview(&with_pair);
        let units: Vec<u16> = preview.encode_utf16().collect();
        assert!(preview.ends_with('\u{2026}'));
        // The cut fell before the pair: no lone high surrogate before the ellipsis.
        assert!(!matches!(units[units.len() - 2], 0xd800..=0xdbff));
    }

    #[test]
    fn numeric_column_by_type_and_by_sample() {
        assert!(is_numeric_column("INTEGER", &[]));
        assert!(is_numeric_column("NUMERIC(10,2)", &[]));
        assert!(!is_numeric_column("POINT", &[]));
        assert!(!is_numeric_column("INTERVAL", &[]));
        assert!(!is_numeric_column("", &[Some("abc".into())]));
        // TS Grid.tsx:61: null samples are filtered out before the check.
        assert!(is_numeric_column("", &[Some("1".into()), Some("2.5".into())]));
        assert!(is_numeric_column("", &[Some("1".into()), None]));
        assert!(!is_numeric_column("", &[None]));
        assert!(!is_numeric_column("", &[Some("1".into()), Some("x".into())]));
    }
}
