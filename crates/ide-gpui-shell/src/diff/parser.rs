//! Diff text parsing: git's unified diff (the `vcs_diff_text` op's output)
//! into render rows. React reference: the unified viewer's line model in
//! src/features/vcs/ (diffOptions.ts chunks, unifiedLineNumbers.ts line
//! matching); the row kinds mirror what its gutters and backgrounds show.

/// What one unified-diff line is, the kinds the reference's viewer styles
/// differently (DiffEditor.module.css: cm-insertedLine / cm-deletedLine /
/// cm-diffBand, hunk separators).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// `diff --git`, `index`, `new file mode`, `rename from/to`: the patch's
    /// header block, shown plain like the reference's file header.
    Meta,
    /// `@@ -a,b +c,d @@`: hunk separator (the reference's --diff-separator).
    HunkHeader,
    /// A shared line, no marker.
    Context,
    /// A `+` line (the reference's --diff-inserted band).
    Added,
    /// A `-` line (the reference's --diff-deleted band).
    Removed,
    /// A line with no marker directly after a hunk header: `\ No newline at
    /// end of file` and friends, kept honest rather than dropped.
    Note,
}

/// One rendered row: its kind, the line numbers the reference's unified
/// gutters show (old side for `-`, new side for `+`, both for context), and
/// the text without its marker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffRow {
    pub kind: RowKind,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
    pub text: String,
}

/// Honest truncation cap, the console's line cap policy (run/console.rs
/// MAX_LINES): very large diffs keep the first MAX_ROWS rows and a note,
/// never a silent cut.
pub const MAX_ROWS: usize = 10_000;

/// The parsed diff plus whether it was capped.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedDiff {
    pub rows: Vec<DiffRow>,
    pub truncated: bool,
}

/// Parses git's unified diff text. Accepts the `vcs_diff_text` shapes: the
/// plain `git diff` patch, the untracked whole-file-added form
/// (`diff --no-index /dev/null <rel>`), and rename headers
/// (`rename from`/`rename to`). Line numbers are 1-based like the gutters.
pub fn parse_diff(text: &str) -> ParsedDiff {
    let mut rows = Vec::new();
    let mut truncated = false;
    // The line numbers a hunk's `@@` header starts both sides at.
    let mut old_line: Option<u32> = None;
    let mut new_line: Option<u32> = None;

    for line in text.lines() {
        if rows.len() >= MAX_ROWS {
            truncated = true;
            break;
        }
        if let Some(header) = line.strip_prefix("@@") {
            let (old, new) = parse_hunk_header(header);
            old_line = old;
            new_line = new;
            rows.push(DiffRow { kind: RowKind::HunkHeader, old_line, new_line, text: line.to_owned() });
            continue;
        }
        // The header block ends at the first hunk; before it everything is meta.
        let in_header = old_line.is_none();
        if in_header {
            rows.push(DiffRow { kind: RowKind::Meta, old_line: None, new_line: None, text: line.to_owned() });
            continue;
        }
        if let Some(rest) = line.strip_prefix('+') {
            rows.push(DiffRow { kind: RowKind::Added, old_line: None, new_line, text: rest.to_owned() });
            new_line = new_line.map(|n| n + 1);
        } else if let Some(rest) = line.strip_prefix('-') {
            rows.push(DiffRow { kind: RowKind::Removed, old_line, new_line: None, text: rest.to_owned() });
            old_line = old_line.map(|n| n + 1);
        } else if let Some(rest) = line.strip_prefix(' ') {
            rows.push(DiffRow { kind: RowKind::Context, old_line, new_line, text: rest.to_owned() });
            old_line = old_line.map(|n| n + 1);
            new_line = new_line.map(|n| n + 1);
        } else {
            // `\ No newline at end of file` and any stray markerless line.
            rows.push(DiffRow { kind: RowKind::Note, old_line: None, new_line: None, text: line.to_owned() });
        }
    }
    ParsedDiff { rows, truncated }
}

/// The `@@ -o,l +n,l @@ ...` tail's starting line numbers. Git always prints
/// both sides; a missing side keeps `None` (never a wrong number).
fn parse_hunk_header(header: &str) -> (Option<u32>, Option<u32>) {
    let old =
        header.strip_prefix(" -").and_then(|rest| rest.split(&[',', ' '][..]).next()).and_then(|n| n.parse().ok());
    // The new side starts after the old range: find " +".
    let new = header.find(" +").and_then(|at| header[at + 2..].split(&[',', ' ']).next()).and_then(|n| n.parse().ok());
    (old, new)
}

/// The file name out of a `diff --git a/<old> b/<new>` header, for the view's
/// title (the reference's diffTitle). `None` for anything else.
pub fn file_name_from_header(text: &str) -> Option<String> {
    let rest = text.strip_prefix("diff --git a/")?;
    let name = rest.rsplit_once(" b/").map(|(_, name)| name)?;
    Some(name.to_owned())
}

/// Convenience for tests and the view: the rows' old/new ranges as a check.
#[cfg(test)]
pub(crate) fn line_numbers(rows: &[DiffRow]) -> Vec<(Option<u32>, Option<u32>)> {
    rows.iter().map(|row| (row.old_line, row.new_line)).collect()
}
