//! The CSV editor's text model, the port of `src/features/database/csv.ts`:
//! the delimiter and header guesses of a `.csv` / `.tsv` file, the table
//! `parseCsv` reads, the record/field scanners `csvCellAt` /
//! `csvFieldRange` / `csvRecords` run over the raw text, and the row and
//! column transforms (`csvAddRow`, `csvDeleteRows`, `csvAddColumn`,
//! `csvDeleteColumns`, `csvMoveColumns`) that produce change lists the
//! caller applies back to front (`applyCsvChange`). Offsets are UTF-8
//! byte offsets into the file's text, the same address space the shell's
//! editor state takes (`set_selected_range` documents byte offsets),
//! while the TS side rides CodeMirror's UTF-16 columns; both count
//! characters within a record the same way, so the transforms are 1:1.
//!
//! The delimited reader (`parseDelimited`) is csv.ts's import from
//! model.ts:48, ported here as [`parse_delimited`] so the module owns its
//! whole read path.

/// csv.ts:7 `isCsvPath`: `.csv` / `.tsv`, case-insensitive.
pub fn is_csv_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".csv") || lower.ends_with(".tsv")
}

/// model.ts:48 `parseDelimited`: RFC 4180 fields, quotes doubled inside a
/// quoted field, CRLF and LF both end a record, a BOM skipped, a trailing
/// field without a line break still a record; a blank line adds no row
/// when `skip_blank_lines` is set (208939927: a record of only a quoted
/// empty field is content, never blank).
pub fn parse_delimited(text: &str, sep: char, skip_blank_lines: bool) -> Vec<Vec<String>> {
    let chars: Vec<char> = text.chars().collect();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut i = bom_of(&chars);
    let mut record_start = i;
    while i < chars.len() {
        let ch = chars[i];
        if quoted {
            if ch != '"' {
                field.push(ch);
            } else if i + 1 < chars.len() && chars[i + 1] == '"' {
                field.push('"');
                i += 1;
            } else {
                quoted = false;
            }
        } else if ch == '"' && field.is_empty() {
            quoted = true;
        } else if ch == sep {
            row.push(std::mem::take(&mut field));
        } else if ch == '\n' || ch == '\r' {
            if !skip_blank_lines || i > record_start {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            if ch == '\r' && i + 1 < chars.len() && chars[i + 1] == '\n' {
                i += 1;
            }
            record_start = i + 1;
        } else {
            field.push(ch);
        }
        i += 1;
    }
    if i > record_start {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// csv.ts:13 `DELIMITERS`, the candidates delimiter detection scores.
const DELIMITERS: [char; 4] = [',', ';', '\t', '|'];

/// csv.ts:14 `SAMPLE`, enough lines to judge by, cut where a quoted field
/// may run on.
const SAMPLE: usize = 64 * 1024;

/// csv.ts:19 `NUMBER` (`^[-+]?(\d+\.?\d*|\.\d+)(e[-+]?\d+)?%?$`,
/// case-insensitive): the header test's number pattern.
fn is_number(cell: &str) -> bool {
    let c = cell.trim();
    if c.is_empty() {
        return false;
    }
    let c = c.strip_suffix('%').unwrap_or(c);
    let c = c.strip_prefix(['-', '+']).unwrap_or(c);
    let lower = c.to_ascii_lowercase();
    let (mantissa, exponent) = match lower.find('e') {
        Some(i) => (&lower[..i], Some(&lower[i + 1..])),
        None => (lower.as_str(), None),
    };
    let mantissa = match exponent {
        // (e[-+]?\d+) requires at least one exponent digit.
        Some(exp)
            if exp.strip_prefix(['-', '+']).unwrap_or(exp).chars().all(|ch| ch.is_ascii_digit()) && !exp.is_empty() =>
        {
            mantissa
        }
        Some(_) => return false,
        None => mantissa,
    };
    // \d+\.?\d* or \.\d+
    if let Some(rest) = mantissa.strip_prefix('.') {
        !rest.is_empty() && rest.chars().all(|ch| ch.is_ascii_digit())
    } else {
        let digits_end = mantissa.find(|ch: char| !ch.is_ascii_digit());
        let (int_part, tail) = match digits_end {
            Some(i) => (&mantissa[..i], &mantissa[i..]),
            None => (mantissa, ""),
        };
        !int_part.is_empty()
            && (tail.is_empty() || tail.strip_prefix('.').is_some_and(|f| f.chars().all(|ch| ch.is_ascii_digit())))
    }
}

/// csv.ts:15 `detectDelimiter`: tab for `.tsv`; for `.csv` the candidate
/// that splits the first lines into the most equal, widest rows.
pub fn detect_delimiter(text: &str, path: &str) -> char {
    if path.to_ascii_lowercase().ends_with(".tsv") {
        return '\t';
    }
    // SAMPLE is bytes in the TS (`text.length`); the port keeps the same
    // cap over the byte string, cut at the last newline within it.
    let bytes = text.as_bytes();
    let cut: &str = if bytes.len() > SAMPLE {
        let upto =
            bytes[..SAMPLE].iter().rposition(|&b| b == b'\n').map(|i| i + 1).filter(|i| *i > 0).unwrap_or(SAMPLE);
        &text[..upto.min(text.len())]
    } else {
        text
    };
    let mut best = (',', 0usize);
    for delimiter in DELIMITERS {
        let parsed = parse_delimited(cut, delimiter, false);
        let rows: Vec<&Vec<String>> = parsed.iter().filter(|r| r.len() > 1 || !r[0].is_empty()).collect();
        if rows.is_empty() {
            continue;
        }
        let mut counts: std::collections::BTreeMap<usize, usize> = std::collections::BTreeMap::new();
        for r in &rows {
            *counts.entry(r.len()).or_default() += 1;
        }
        // The most common width; ties to the wider one (the reduce's
        // `b[0] > a[0]` arm).
        let (width, same) = counts
            .iter()
            .fold(None::<(usize, usize)>, |acc, (w, s)| match acc {
                None => Some((*w, *s)),
                Some((bw, bs)) if s > &bs || (s == &bs && w > &bw) => Some((*w, *s)),
                _ => acc,
            })
            .unwrap();
        if width < 2 {
            continue;
        }
        // Share of rows with the common width first, then the width.
        let score = (same * 1000) / rows.len() + width;
        if score > best.1 {
            best = (delimiter, score);
        }
    }
    best.0
}

/// csv.ts:34 `looksLikeHeader`: the first row names the columns when none
/// of its cells is empty or a number and more rows follow.
pub fn looks_like_header(rows: &[Vec<String>]) -> bool {
    let Some(first) = rows.first() else { return false };
    rows.len() > 1 && first.iter().all(|c| !c.trim().is_empty() && !is_number(c))
}

/// csv.ts:44 `CsvTable`: the file's parsed table.
#[derive(Clone, Debug, PartialEq)]
pub struct CsvTable {
    pub delimiter: char,
    pub header: bool,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// csv.ts:51 `parseCsv`: blank lines skipped (208939927: quoted empty
/// records kept as rows), short rows padded so every row has every
/// column; `header` overrides the guess; columns without a header name
/// are numbered, repeated names get a suffix.
pub fn parse_csv(text: &str, path: &str, header: Option<bool>) -> CsvTable {
    let delimiter = detect_delimiter(text, path);
    let mut rows: Vec<Vec<String>> = parse_delimited(text, delimiter, true);
    let named = header.unwrap_or_else(|| looks_like_header(&rows));
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let names = if named { rows.remove(0) } else { Vec::new() };
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let columns = (0..width)
        .map(|i| {
            let base = names
                .get(i)
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| format!("C{}", i + 1));
            let mut name = base.clone();
            let mut n = 2;
            while seen.contains(&name) {
                name = format!("{base}_{n}");
                n += 1;
            }
            seen.insert(name.clone());
            name
        })
        .collect();
    for r in &mut rows {
        while r.len() < width {
            r.push(String::new());
        }
    }
    CsvTable { delimiter, header: named, columns, rows }
}

/// csv.ts:73 `csvCellAt`: the record and field the byte offset `at` falls
/// in, counted the way `parseCsv` reads the file (blank lines skipped, the
/// header row included); `None` on a blank line.
pub fn csv_cell_at(text: &str, delimiter: char, at: usize) -> Option<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let bytes_at_char: Vec<usize> = (0..=chars.len()).map(|i| char_index_to_byte(text, i)).collect();
    let mut record = 0;
    let mut col = 0;
    let mut length = 0;
    let mut quoted = false;
    let mut record_start = bom_of(&chars);
    let mut i = record_start;
    while i < chars.len() && bytes_at_char[i] < at {
        let ch = chars[i];
        if quoted {
            if ch != '"' {
                length += 1;
            } else if i + 1 < chars.len() && chars[i + 1] == '"' {
                length += 1;
                i += 1;
            } else {
                quoted = false;
            }
        } else if ch == '"' && length == 0 {
            quoted = true;
        } else if ch == delimiter {
            col += 1;
            length = 0;
        } else if ch == '\n' || ch == '\r' {
            // 208939927: a record counts once its line has any content,
            // a quoted empty record included; a blank line does not.
            if i > record_start {
                record += 1;
            }
            if ch == '\r' && i + 1 < chars.len() && chars[i + 1] == '\n' {
                i += 1;
            }
            record_start = i + 1;
            col = 0;
            length = 0;
        } else {
            length += 1;
        }
        i += 1;
    }
    let at_char = byte_to_char_index(text, at);
    let blank = i == record_start && (at_char >= chars.len() || chars[at_char] == '\n' || chars[at_char] == '\r');
    if blank { None } else { Some((record, col)) }
}

/// csv.ts:108 `csvFieldRange`: the byte range of field `col` of record
/// `record`, counted as `csvCellAt` counts (blank lines skipped, the
/// header row included), quotes included; for a field past the end of a
/// short record, the empty range at its end with the delimiters still
/// `missing` before it. `None` when the record doesn't exist.
pub fn csv_field_range(text: &str, delimiter: char, record: usize, col: usize) -> Option<(usize, usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let bytes_at_char: Vec<usize> = (0..=chars.len()).map(|i| char_index_to_byte(text, i)).collect();
    let mut rec = 0;
    let mut c = 0;
    let mut start = bom_of(&chars);
    let mut length = 0;
    let mut quoted = false;
    let mut i = start;
    loop {
        if i > chars.len() {
            return None;
        }
        let ch = chars.get(i).copied();
        if quoted {
            match ch {
                None => {
                    return if rec == record && c == col {
                        Some((bytes_at_char[start], bytes_at_char[i], 0))
                    } else {
                        None
                    };
                }
                Some('"') if i + 1 < chars.len() && chars[i + 1] == '"' => {
                    length += 1;
                    i += 1;
                }
                Some('"') => quoted = false,
                _ => length += 1,
            }
            i += 1;
            continue;
        }
        let end = matches!(ch, None | Some('\n') | Some('\r'));
        if ch == Some('"') && length == 0 && i == start {
            quoted = true;
            i += 1;
            continue;
        }
        if ch == Some(delimiter) || end {
            if rec == record && c == col {
                return Some((bytes_at_char[start], bytes_at_char[i], 0));
            }
            if end {
                let blank = c == 0 && i == start;
                if !blank && rec == record {
                    return Some((bytes_at_char[i], bytes_at_char[i], col - c));
                }
                if !blank {
                    rec += 1;
                }
                match ch {
                    None => return None,
                    Some('\r') if i + 1 < chars.len() && chars[i + 1] == '\n' => i += 1,
                    _ => {}
                }
                c = 0;
            } else {
                c += 1;
            }
            i += 1;
            start = i;
            length = 0;
            continue;
        }
        length += 1;
        i += 1;
    }
}

/// csv.ts:155 `csvField`: `value` as one field of a `delimiter`-separated
/// line: quoted when it holds the delimiter, a quote or a line break, and
/// an empty value quoted when it is the record's whole field (208939927:
/// keeps a cleared single-column cell a record).
pub fn csv_field(value: &str, delimiter: char, only_field: bool) -> String {
    if (only_field && value.is_empty()) || value.contains(delimiter) || value.contains(['"', '\r', '\n']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// csv.ts:167 `CsvRecord`: one record's field byte ranges (quotes
/// included) and where its line break ends.
#[derive(Clone, Debug, PartialEq)]
pub struct CsvRecord {
    pub fields: Vec<(usize, usize)>,
    pub end: usize,
}

/// csv.ts:167 `csvRecords`: the file's records with the byte range of each
/// field, counted as `parseCsv` reads them (blank lines skipped).
pub fn csv_records(text: &str, delimiter: char) -> Vec<CsvRecord> {
    let chars: Vec<char> = text.chars().collect();
    let bytes_at_char: Vec<usize> = (0..=chars.len()).map(|i| char_index_to_byte(text, i)).collect();
    let mut records: Vec<CsvRecord> = Vec::new();
    let mut fields: Vec<(usize, usize)> = Vec::new();
    let mut start = bom_of(&chars);
    let mut quoted = false;
    let mut i = start;
    while i <= chars.len() {
        let ch = chars.get(i).copied();
        if quoted && ch.is_some() {
            match ch {
                Some('"') if i + 1 < chars.len() && chars[i + 1] == '"' => i += 1,
                Some('"') => quoted = false,
                _ => {}
            }
            i += 1;
            continue;
        }
        if ch == Some('"') && i == start {
            quoted = true;
            i += 1;
            continue;
        }
        let end = matches!(ch, None | Some('\n') | Some('\r'));
        if ch != Some(delimiter) && !end {
            i += 1;
            continue;
        }
        fields.push((bytes_at_char[start], bytes_at_char[i]));
        if end {
            if ch == Some('\r') && i + 1 < chars.len() && chars[i + 1] == '\n' {
                i += 1;
            }
            let blank = fields.len() == 1 && fields[0].0 == fields[0].1;
            if !blank {
                records.push(CsvRecord {
                    fields: fields.clone(),
                    end: bytes_at_char[(i + 1).min(chars.len())].min(text.len()),
                });
            }
            fields.clear();
        }
        i += 1;
        start = i;
    }
    records
}

/// csv.ts:198 `Change`: one text change; `to` defaults to `from`.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub from: usize,
    pub to: Option<usize>,
    pub insert: Option<String>,
}

/// csv.ts:202 `applyCsvChange`: applies a list of changes the way the
/// editor applies transactions, back to front.
pub fn apply_csv_change(text: &str, changes: &[Change]) -> String {
    let mut all = changes.to_vec();
    all.sort_by_key(|c| std::cmp::Reverse(c.from));
    let mut t = text.to_string();
    for c in all {
        let to = c.to.unwrap_or(c.from);
        t.replace_range(c.from..to, c.insert.as_deref().unwrap_or(""));
    }
    t
}

/// csv.ts:213 `lineBreak`: the text's own line break.
fn line_break(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// csv.ts:216 `bomOf`: the text's leading byte-order mark, skipped while
/// scanning records and fields.
fn bom_of(chars: &[char]) -> usize {
    if chars.first() == Some(&'\u{feff}') { 1 } else { 0 }
}

/// The char index of byte offset `at` (a char boundary by construction of
/// the callers: every offset the record/field scanners return or take).
fn byte_to_char_index(text: &str, at: usize) -> usize {
    text.char_indices().take_while(|(b, _)| *b < at).count()
}

/// The byte offset of char index `i`.
fn char_index_to_byte(text: &str, i: usize) -> usize {
    text.char_indices().nth(i).map(|(b, _)| b).unwrap_or(text.len())
}

/// csv.ts:215 `csvAddRow`: an empty record of `width` fields after record
/// `after` (`None`: at the end; -1 stands for "before the first" as the
/// TS's `at < 0` arm, modeled as `Some(usize::MAX)` sentinels by the
/// caller mapping).
pub fn csv_add_row(text: &str, delimiter: char, width: usize, after: Option<isize>) -> Change {
    let records = csv_records(text, delimiter);
    let eol = line_break(text);
    // A record of one empty field would read as a blank line, so it is quoted.
    let row: String = if width > 1 { delimiter.to_string().repeat(width - 1) } else { "\"\"".to_string() };
    let at = match after {
        None => None,
        Some(a) if a < 0 => Some(0usize),
        Some(a) if (a as usize) >= records.len().saturating_sub(1) && !records.is_empty() => None,
        Some(a) => Some(a as usize),
    };
    match at {
        None => {
            let tail = if !text.is_empty() && !text.ends_with(['\r', '\n']) { eol } else { "" };
            Change { from: text.len(), to: None, insert: Some(format!("{tail}{row}{eol}")) }
        }
        Some(0) if after.is_some_and(|a| a < 0) => {
            let from = records.first().and_then(|r| r.fields.first()).map(|f| f.0).unwrap_or(0);
            Change { from, to: None, insert: Some(format!("{row}{eol}")) }
        }
        Some(idx) => {
            let from = records.get(idx).map(|r| r.end).unwrap_or(text.len());
            Change { from, to: None, insert: Some(format!("{row}{eol}")) }
        }
    }
}

/// csv.ts:230 `csvDeleteRows`: the records `indexes` removed with their
/// line breaks.
pub fn csv_delete_rows(text: &str, delimiter: char, indexes: &[usize]) -> Vec<Change> {
    let records = csv_records(text, delimiter);
    let mut set: Vec<usize> = indexes.to_vec();
    set.sort();
    set.dedup();
    set.retain(|r| *r < records.len());
    set.into_iter()
        .map(|r| Change {
            from: records[r].fields[0].0,
            to: Some(records.get(r + 1).and_then(|rec| rec.fields.first()).map(|f| f.0).unwrap_or(text.len())),
            insert: None,
        })
        .collect()
}

/// csv.ts:239 `csvAddColumn`: a column after column `after` in every
/// record long enough to have it, `name` in the header record (the TS
/// passes `name: null` when there is no header).
pub fn csv_add_column(text: &str, delimiter: char, after: usize, name: Option<&str>) -> Vec<Change> {
    csv_records(text, delimiter)
        .iter()
        .enumerate()
        .filter_map(|(i, record)| {
            let field = record.fields.get(after)?;
            let value =
                if i == 0 { name.map(|n| csv_field(n, delimiter, false)).unwrap_or_default() } else { String::new() };
            Some(Change { from: field.1, to: None, insert: Some(format!("{delimiter}{value}")) })
        })
        .collect()
}

/// csv.ts:249 `csvDeleteColumns`: columns `cols` removed from every
/// record, each with one delimiter next to it.
pub fn csv_delete_columns(text: &str, delimiter: char, cols: &[usize]) -> Vec<Change> {
    let mut set: Vec<usize> = cols.to_vec();
    set.sort();
    set.dedup();
    csv_records(text, delimiter)
        .iter()
        .filter_map(|record| {
            let fields = &record.fields;
            let kept: Vec<usize> = (0..fields.len()).filter(|c| !set.contains(c)).collect();
            if kept.len() == fields.len() {
                return None;
            }
            // 208939927: a record left with nothing but an empty field
            // keeps a quoted empty field, so it stays a record.
            if kept.is_empty() || (kept.len() == 1 && fields[kept[0]].0 == fields[kept[0]].1) {
                return Some(vec![Change {
                    from: fields[0].0,
                    to: Some(fields[fields.len() - 1].1),
                    insert: Some("\"\"".to_string()),
                }]);
            }
            // The leading removed fields go up to the first kept one; any
            // other takes the delimiter before it.
            let first = kept[0];
            let mut changes: Vec<Change> = if first > 0 {
                vec![Change { from: fields[0].0, to: Some(fields[first].0), insert: None }]
            } else {
                Vec::new()
            };
            for &c in &set {
                if c > first && c < fields.len() {
                    changes.push(Change { from: fields[c - 1].1, to: Some(fields[c].1), insert: None });
                }
            }
            Some(changes)
        })
        .flatten()
        .collect()
}

/// csv.ts:268 `csvMoveColumns`: columns `order` (old column indexes in
/// their new sequence): each record's fields rewritten in the new order,
/// quoted fields kept intact; blank lines, line breaks and a BOM stay.
pub fn csv_move_columns(text: &str, delimiter: char, order: &[usize]) -> Vec<Change> {
    csv_records(text, delimiter)
        .iter()
        .map(|record| {
            let joined = order
                .iter()
                .map(|&c| record.fields.get(c).map(|f| &text[f.0..f.1]).unwrap_or(""))
                .collect::<Vec<_>>()
                .join(&delimiter.to_string());
            Change {
                from: record.fields[0].0,
                to: Some(record.fields[record.fields.len() - 1].1),
                insert: Some(joined),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOM: &str = "\u{feff}";

    // csv.test.ts "detects the delimiter that splits rows evenly".
    #[test]
    fn detects_the_delimiter() {
        assert_eq!(detect_delimiter("a,b,c\n1,2,3\n", "x.csv"), ',');
        assert_eq!(detect_delimiter("name;price\n\"a,b\";1,5\nc;2,0\n", "x.csv"), ';');
        assert_eq!(detect_delimiter("a\tb\n1\t2\n", "x.csv"), '\t');
        assert_eq!(detect_delimiter("a|b|c\n1|2|3\n", "x.csv"), '|');
        // .tsv is always tab-separated, even when commas split more.
        assert_eq!(detect_delimiter("a,b,c\td\n", "x.tsv"), '\t');
        assert_eq!(detect_delimiter("one column\nvalue\n", "x.csv"), ',');
    }

    // csv.test.ts "takes the first row as the header only when it looks like one".
    #[test]
    fn header_detect() {
        assert!(looks_like_header(&[vec!["id".into(), "name".into()], vec!["1".into(), "a".into()]]));
        assert!(!looks_like_header(&[vec!["1".into(), "a".into()], vec!["2".into(), "b".into()]]));
        assert!(!looks_like_header(&[vec!["id".into(), String::new()], vec!["1".into(), "a".into()]]));
        assert!(!looks_like_header(&[vec!["id".into(), "name".into()]]));
    }

    // csv.test.ts "parses quoted fields with line breaks, a BOM and ragged rows".
    #[test]
    fn parses_quoted_fields_bom_ragged() {
        let t = parse_csv(&format!("{BOM}id,note\n1,\"two\nlines, \"\"quoted\"\"\"\n\n2\n"), "x.csv", None);
        assert_eq!(t.delimiter, ',');
        assert!(t.header);
        assert_eq!(t.columns, vec!["id", "note"]);
        assert_eq!(t.rows, vec![vec!["1".into(), "two\nlines, \"quoted\"".into()], vec!["2".into(), String::new()]]);
    }

    // csv.test.ts "names columns without a header and keeps repeated names apart".
    #[test]
    fn column_names() {
        assert_eq!(parse_csv("1,2\n3,4\n", "x.csv", None).columns, vec!["C1", "C2"]);
        assert_eq!(parse_csv("a,a,\n1,2,3\n", "x.csv", Some(true)).columns, vec!["a", "a_2", "C3"]);
        let forced = parse_csv("id,name\n1,a\n", "x.csv", Some(false));
        assert!((!forced.header) && forced.rows.len() == 2);
    }

    // csv.test.ts describe(csvCellAt).
    const CELL_TEXT: &str =
        "name,age,city\nAlice,20,London\n\nBob,25,\"Tokyo, \"\"JP\"\"\"\r\nCharlie,30,\"Paris\nFR\"\n";

    #[test]
    fn cell_at_maps_offsets_to_record_and_field() {
        let at = |needle: &str| {
            let off = CELL_TEXT.find(needle).unwrap();
            csv_cell_at(CELL_TEXT, ',', off)
        };
        assert_eq!(at("city"), Some((0, 2)));
        assert_eq!(at("London"), Some((1, 2)));
        // The blank line is skipped; quoted delimiters, doubled quotes and CRLF stay inside one field.
        assert_eq!(at("Bob"), Some((2, 0)));
        assert_eq!(at("JP"), Some((2, 2)));
        // A line break inside quotes doesn't end the record.
        assert_eq!(at("FR"), Some((3, 2)));
    }

    #[test]
    fn cell_at_null_on_blank_line() {
        let at = CELL_TEXT.find("\n\n").unwrap() + 1;
        assert_eq!(csv_cell_at(CELL_TEXT, ',', at), None);
    }

    // csv.test.ts describe(csvFieldRange).
    const RANGE_TEXT: &str = "id,name,note\r\n1,\"a, b\",x\n\n2,\"say \"\"hi\"\"\nthere\"\n3";

    #[test]
    fn field_range_finds_quoted_multiline_and_missing() {
        let field = |record: usize, col: usize| {
            csv_field_range(RANGE_TEXT, ',', record, col)
                .map(|(from, to, missing)| (RANGE_TEXT[from..to].to_string(), missing))
        };
        assert_eq!(field(0, 2), Some(("note".into(), 0)));
        assert_eq!(field(1, 1), Some(("\"a, b\"".into(), 0)));
        assert_eq!(field(1, 2), Some(("x".into(), 0)));
        assert_eq!(field(2, 1), Some(("\"say \"\"hi\"\"\nthere\"".into(), 0)));
        // A short record: the end of its line, with the delimiters still to add.
        assert_eq!(field(2, 2), Some((String::new(), 1)));
        assert_eq!(field(3, 0), Some(("3".into(), 0)));
        assert_eq!(field(3, 2), Some((String::new(), 2)));
        assert_eq!(field(4, 0), None);
    }

    // csv.test.ts "quotes a value only when it needs to".
    #[test]
    fn field_quoting() {
        assert_eq!(csv_field("plain", ',', false), "plain");
        assert_eq!(csv_field("a,b", ',', false), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\"", ';', false), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("two\nlines", '\t', false), "\"two\nlines\"");
        assert_eq!(csv_field("a,b", ';', false), "a,b");
        // 208939927: an empty value quotes when it is the record's only field.
        assert_eq!(csv_field("", ',', false), "");
        assert_eq!(csv_field("", ',', true), "\"\"");
    }

    // csv.test.ts "keeps quoted empty records aligned with cells" (both
    // line breaks).
    #[test]
    fn keeps_quoted_empty_records_aligned_with_cells() {
        for eol in ["\n", "\r\n"] {
            let text = ["name", "", "\"\"", "Bob", "\"\""].join(eol);
            let table = parse_csv(&text, "people.csv", None);
            assert_eq!(table.rows, vec![vec![String::new()], vec!["Bob".to_string()], vec![String::new()]]);
            let offset = text.find("Bob").unwrap();
            assert_eq!(csv_cell_at(&text, table.delimiter, offset), Some((2, 0)));
            assert_eq!(csv_cell_at(&text, table.delimiter, text.len()), Some((3, 0)));
            let bob = table.rows.iter().position(|r| r[0] == "Bob").unwrap() + 1;
            let (from, to, missing) = csv_field_range(&text, table.delimiter, bob, 0).unwrap();
            assert_eq!(missing, 0);
            assert_eq!(
                apply_csv_change(&text, &[Change { from, to: Some(to), insert: Some("Bobby".into()) }]),
                text.replace("Bob", "Bobby")
            );
            let added = apply_csv_change(&text, &[csv_add_row(&text, table.delimiter, 1, None)]);
            assert_eq!(
                parse_csv(&added, "people.csv", None).rows,
                vec![vec![String::new()], vec!["Bob".to_string()], vec![String::new()], vec![String::new()]]
            );
        }
    }

    // csv.test.ts "detects the delimiter even when most records are quoted empty fields".
    #[test]
    fn detects_delimiter_with_mostly_quoted_empty_fields() {
        let table = parse_csv("id;name\n1;Alice\n\"\"\n\"\"\n\"\"\n", "people.csv", None);
        assert_eq!(table.delimiter, ';');
        assert_eq!(
            table.rows,
            vec![
                vec!["1".to_string(), "Alice".to_string()],
                vec![String::new(), String::new()],
                vec![String::new(), String::new()],
                vec![String::new(), String::new()],
            ]
        );
    }

    // csv.test.ts "round-trips single-field CSV records with trailing CRLF"
    // (the parse half; the port's grid copy path in data.rs is a different
    // shape, so the toCsv half rides the literal text).
    #[test]
    fn parses_single_field_records_from_crlf_text() {
        let rows = vec![vec![String::new()], vec!["line one\r\nline two, \"quoted\"".to_string()], vec![String::new()]];
        let text = "name\r\n\"\"\r\n\"line one\r\nline two, \"\"quoted\"\"\"\r\n\"\"";
        for trailing in [false, true] {
            let full = format!("{text}{}", if trailing { "\r\n" } else { "" });
            assert_eq!(parse_csv(&full, "x.csv", None).rows, rows);
        }
    }

    // csv.test.ts describe(row and column edits).
    const EDIT_TEXT: &str = "a,b,c\n1,\"x,y\",3\n\n4,5\n";

    #[test]
    fn records_skip_blank_lines() {
        let records = csv_records(EDIT_TEXT, ',');
        let fields: Vec<Vec<String>> =
            records.iter().map(|r| r.fields.iter().map(|f| EDIT_TEXT[f.0..f.1].to_string()).collect()).collect();
        assert_eq!(
            fields,
            vec![
                vec!["a".to_string(), "b".to_string(), "c".to_string()],
                vec!["1".to_string(), "\"x,y\"".to_string(), "3".to_string()],
                vec!["4".to_string(), "5".to_string()],
            ]
        );
    }

    #[test]
    fn add_row_after_record_or_at_end() {
        assert_eq!(
            apply_csv_change(EDIT_TEXT, &[csv_add_row(EDIT_TEXT, ',', 3, Some(0))]),
            "a,b,c\n,,\n1,\"x,y\",3\n\n4,5\n"
        );
        assert_eq!(apply_csv_change(EDIT_TEXT, &[csv_add_row(EDIT_TEXT, ',', 3, None)]), format!("{EDIT_TEXT},,\n"));
        let crlf = "a,b\r\n1,2";
        assert_eq!(apply_csv_change(crlf, &[csv_add_row(crlf, ',', 2, None)]), "a,b\r\n1,2\r\n,\r\n");
        let one = "a\n";
        assert_eq!(apply_csv_change(one, &[csv_add_row(one, ',', 1, None)]), "a\n\"\"\n");
    }

    #[test]
    fn delete_rows_with_line_breaks() {
        assert_eq!(apply_csv_change(EDIT_TEXT, &csv_delete_rows(EDIT_TEXT, ',', &[1])), "a,b,c\n4,5\n");
        assert_eq!(apply_csv_change(EDIT_TEXT, &csv_delete_rows(EDIT_TEXT, ',', &[2, 0])), "1,\"x,y\",3\n\n");
    }

    // csv.test.ts "inserts and deletes records around a quoted empty row"
    // (both widths).
    #[test]
    fn inserts_and_deletes_around_a_quoted_empty_row() {
        for width in [1usize, 2] {
            let header = if width == 1 { "name" } else { "name,note" };
            let multiline = if width == 1 { "\"two\r\nlines\"" } else { "\"two\r\nlines\",note" };
            let last = if width == 1 { "last" } else { "last," };
            let source = [header, "\"\"", "", multiline, last, ""].join("\r\n");
            let table = parse_csv(&source, "x.csv", None);
            assert_eq!(table.columns.len(), width);
            assert_eq!(table.rows.len(), 3);
            let inserted = apply_csv_change(&source, &[csv_add_row(&source, table.delimiter, width, Some(1))]);
            let expected_insert = if width == 1 {
                vec![table.rows[0].clone(), vec![String::new()], table.rows[1].clone(), table.rows[2].clone()]
            } else {
                vec![
                    table.rows[0].clone(),
                    vec![String::new(), String::new()],
                    table.rows[1].clone(),
                    table.rows[2].clone(),
                ]
            };
            assert_eq!(parse_csv(&inserted, "x.csv", None).rows, expected_insert);
            let removed = apply_csv_change(&inserted, &csv_delete_rows(&inserted, table.delimiter, &[2]));
            assert_eq!(parse_csv(&removed, "x.csv", None).rows, table.rows);
            assert_eq!(
                apply_csv_change(&source, &csv_delete_rows(&source, table.delimiter, &[2])),
                [header, "\"\"", "", last, ""].join("\r\n")
            );
            let (from, to, missing) = csv_field_range(&source, table.delimiter, 3, 0).unwrap();
            assert_eq!(missing, 0);
            assert_eq!(
                apply_csv_change(&source, &[Change { from, to: Some(to), insert: Some("edited".into()) }]),
                source.replace("last", "edited")
            );
        }
    }

    #[test]
    fn add_column_after_another() {
        assert_eq!(
            apply_csv_change(EDIT_TEXT, &csv_add_column(EDIT_TEXT, ',', 1, Some("new"))),
            "a,b,new,c\n1,\"x,y\",,3\n\n4,5,\n"
        );
        // Past the end of a short record the column is already implied.
        assert_eq!(
            apply_csv_change(EDIT_TEXT, &csv_add_column(EDIT_TEXT, ',', 2, None)),
            "a,b,c,\n1,\"x,y\",3,\n\n4,5\n"
        );
    }

    #[test]
    fn delete_columns_one_delimiter_each() {
        assert_eq!(apply_csv_change(EDIT_TEXT, &csv_delete_columns(EDIT_TEXT, ',', &[1])), "a,c\n1,3\n\n4\n");
        assert_eq!(apply_csv_change(EDIT_TEXT, &csv_delete_columns(EDIT_TEXT, ',', &[0, 1])), "c\n3\n\n\"\"\n");
        assert_eq!(apply_csv_change(EDIT_TEXT, &csv_delete_columns(EDIT_TEXT, ',', &[0, 2])), "b\n\"x,y\"\n\n5\n");
    }

    // csv.test.ts "preserves a record when deleting columns leaves it with
    // a single empty field" (208939927).
    #[test]
    fn delete_columns_preserves_single_empty_field_records() {
        let text = "id,note\r\n1,\r\n2,Bob\r\n";
        let edited = apply_csv_change(text, &csv_delete_columns(text, ',', &[0]));
        assert_eq!(edited, "note\r\n\"\"\r\nBob\r\n");
        assert_eq!(parse_csv(&edited, "x.csv", None).rows, vec![vec![String::new()], vec!["Bob".to_string()]]);
    }

    #[test]
    fn move_columns_reorder_records() {
        assert_eq!(
            apply_csv_change(EDIT_TEXT, &csv_move_columns(EDIT_TEXT, ',', &[2, 0, 1])),
            "c,a,b\n3,1,\"x,y\"\n\n,4,5\n"
        );
        // A byte-order mark and a missing final line break stay as they were.
        let bom = "\u{feff}a,b\n1,2";
        assert_eq!(apply_csv_change(bom, &csv_move_columns(bom, ',', &[1, 0])), "\u{feff}b,a\n2,1");
        let first_line = apply_csv_change(EDIT_TEXT, &csv_move_columns(EDIT_TEXT, ',', &[1, 2, 0]));
        assert_eq!(first_line.split('\n').next().unwrap(), "b,c,a");
        let crlf = "a,b\r\n1,2\r\n";
        assert_eq!(apply_csv_change(crlf, &csv_move_columns(crlf, ',', &[1, 0])), "b,a\r\n2,1\r\n");
        let tabs = "\"x,y\"\t\"q\"\"z\"\n";
        assert_eq!(apply_csv_change(tabs, &csv_move_columns(tabs, '\t', &[1, 0])), "\"q\"\"z\"\t\"x,y\"\n");
    }

    #[test]
    fn is_csv_path_matches_csv_and_tsv() {
        assert!(is_csv_path("/a/data.CSV"));
        assert!(is_csv_path("/a/data.tsv"));
        assert!(!is_csv_path("/a/data.csv.bak"));
        assert!(!is_csv_path("/a/data.txt"));
    }

    // The header test's number arm: numbers in the first row reject it
    // (csv.test.ts looksLikeHeader "1","a" case).
    #[test]
    fn header_rejects_numbers() {
        assert!(!looks_like_header(&[vec!["1".into(), "a".into()], vec!["2".into(), "b".into()]]));
        assert!(!looks_like_header(&[vec!["1.5".into(), "a".into()], vec!["2".into(), "b".into()]]));
        assert!(!looks_like_header(&[vec!["-3".into(), "a".into()], vec!["2".into(), "b".into()]]));
        assert!(!looks_like_header(&[vec![".5".into(), "a".into()], vec!["2".into(), "b".into()]]));
        assert!(!looks_like_header(&[vec!["1e3".into(), "a".into()], vec!["2".into(), "b".into()]]));
        assert!(!looks_like_header(&[vec!["12%".into(), "a".into()], vec!["2".into(), "b".into()]]));
        assert!(looks_like_header(&[vec!["id".into(), "name".into()], vec!["1".into(), "a".into()]]));
    }
}
