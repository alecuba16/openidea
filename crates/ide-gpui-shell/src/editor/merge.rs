//! The merge editor's model, shell-side simplification of the TS
//! three-pane MergeEditor (features/vcs/mergeModel.ts, 344 LOC + the
//! conflicts.ts marker parser). The port edits the conflicted file in place
//! in the normal editor pane: the conflict blocks `<<<<<<< / ||||||| /
//! ======= / >>>>>>>` are parsed from the buffer text, a toolbar rides the
//! pane while any remain (merge_toolbar.rs), and the accept actions rewrite
//! one block at a time through the pane's DocSync ChangeSet path.
//!
//! All logic lives here as plain data + pure functions; the pane wiring
//! (detect on load, re-detect on edits, mount/unmount the toolbar) is a
//! mod.rs hookpoint spec rhino applies.

use ide_core::{ChangeSet, TextChange};

const START: &str = "<<<<<<<";
const BASE: &str = "|||||||";
const SEP: &str = "=======";
const END: &str = ">>>>>>>";

/// A choice in user terms: "ours" is the `<<<<<<<` section ("Accept Yours"),
/// conflicts.ts's `Resolution`. No `base` variant ships in the toolbar (TS's
/// base choice lives in the parked three-way visual merge).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    Ours,
    Theirs,
    Both,
}

/// One well-formed conflict block: the marker-line sandwich plus its
/// sections. Offsets are byte offsets into the buffer text, the same
/// coordinates the kit's `InputEdit` carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConflictBlock {
    /// Offset of the `<<<<<<<` line start.
    pub from: usize,
    /// Offset just past the `>>>>>>>` line (including its terminator).
    pub to: usize,
    pub ours: String,
    /// The diff3 base section, when the block carries one.
    pub base: Option<String>,
    pub theirs: String,
}

/// Whether `line` is `marker` and not a longer token (conflicts.ts's
/// `isMarker`: the next character after seven marker chars must be a space,
/// end of line or `\r`).
fn is_marker(line: &str, marker: &str) -> bool {
    line.starts_with(marker)
        && (line.len() == 7 || matches!(line.as_bytes().get(7), Some(b' ') | Some(b'\r') | Some(b'\n')))
}

/// Finds every well-formed conflict block in `text`, in document order
/// (conflicts.ts's `parseConflicts`, 1:1 port; incomplete sandwiches are
/// skipped, `<<<` lines inside a block do not restart it).
pub fn parse_conflicts(text: &str) -> Vec<ConflictBlock> {
    let mut out = Vec::new();
    // Line table once: (start offset, line including terminator, terminator length).
    let mut lines: Vec<(usize, &str, usize)> = Vec::new();
    let mut pos = 0;
    for line in text.split_inclusive('\n') {
        let len = line.len();
        lines.push((pos, line, len));
        pos += len;
    }
    let mut i = 0;
    while i < lines.len() {
        let (start_from, start_text, _) = lines[i];
        if !is_marker(start_text, START) {
            i += 1;
            continue;
        }
        let mut base_at: Option<usize> = None;
        let mut sep_at: Option<usize> = None;
        let mut end_at: Option<usize> = None;
        let mut j = i + 1;
        while j < lines.len() {
            let (_, t, _) = lines[j];
            if is_marker(t, START) {
                break;
            }
            if sep_at.is_none() && base_at.is_none() && is_marker(t, BASE) {
                base_at = Some(j);
            } else if sep_at.is_none() && is_marker(t, SEP) {
                sep_at = Some(j);
            } else if sep_at.is_some() && is_marker(t, END) {
                end_at = Some(j);
                break;
            }
            j += 1;
        }
        let (Some(sep), Some(end)) = (sep_at, end_at) else {
            i += 1;
            continue;
        };
        // Slice the section spanning lines `a..b` (exclusive of `b`): from
        // line `a`'s start to line `b`'s start, keeping each line's own
        // terminator inside the slice.
        let section = |a: usize, b: usize| -> String {
            if a >= b { String::new() } else { text[lines[a].0..lines[b].0].to_string() }
        };
        let ours_end = base_at.unwrap_or(sep);
        out.push(ConflictBlock {
            from: start_from,
            to: lines[end].0 + lines[end].2,
            ours: section(i + 1, ours_end),
            base: base_at.map(|b| section(b + 1, sep)),
            theirs: section(sep + 1, end),
        });
        i = end + 1;
    }
    out
}

/// The text replacing `block` (conflicts.ts's `resolutionText`). With
/// `reversed` (a rebase, where git writes the upstream as `<<<<<<<` and the
/// user's commit as `>>>>>>>`) the sides swap, as IDEA does. `Both` keeps
/// each side on its own line when the sections lack trailing newlines.
pub fn resolution_text(block: &ConflictBlock, how: Resolution, reversed: bool) -> String {
    let (yours, theirs) = if reversed {
        (block.theirs.as_str(), block.ours.as_str())
    } else {
        (block.ours.as_str(), block.theirs.as_str())
    };
    match how {
        Resolution::Ours => yours.to_string(),
        Resolution::Theirs => theirs.to_string(),
        Resolution::Both => {
            if yours.is_empty() || yours.ends_with('\n') {
                format!("{yours}{theirs}")
            } else {
                format!("{yours}\n{theirs}")
            }
        }
    }
}

/// Resolves every block in `text` the same way; `editor_type`-style edits
/// resolve one block at a time, this is the `resolveAll` batch shape the
/// unit tests exercise.
pub fn resolve_all(text: &str, how: Resolution, reversed: bool) -> String {
    let blocks = parse_conflicts(text);
    let mut out = String::new();
    let mut pos = 0;
    for b in &blocks {
        out.push_str(&text[pos..b.from]);
        out.push_str(&resolution_text(b, how, reversed));
        pos = b.to;
    }
    out.push_str(&text[pos..]);
    out
}

/// The number of UTF-16 code units of `prefix`, `ChangeSet`'s coordinate
/// (`utf16_len`, mod.rs's existing helper spelled here so the module stands
/// alone for tests).
fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// One accept decision as a DocSync-ready `ChangeSet`: the byte range of the
/// block in the CURRENT buffer text, translated to UTF-16 offsets against the
/// same text. The caller (mod.rs hookpoint) applies it through the pane's
/// DocSync exactly like a typed edit batch; the resulting text is returned so
/// the pane can re-parse for the next toolbar state without waiting for the
/// kit's change event.
pub fn accept_change(
    text: &str,
    block: &ConflictBlock,
    how: Resolution,
    reversed: bool,
) -> Option<(ChangeSet, String)> {
    if block.from > block.to || block.to > text.len() {
        return None;
    }
    let insert = resolution_text(block, how, reversed);
    let from = utf16_len(&text[..block.from]) as u32;
    let to = utf16_len(&text[..block.to]) as u32;
    let changes = ChangeSet { changes: vec![TextChange { from, to, insert }] };
    // changes_text applies the ChangeSet against the full text (UTF-16
    // offsets are text-absolute), so its result IS the resolved buffer;
    // wrapping it with the prefix/suffix again would duplicate them.
    let resulting = changes_text(&changes, text);
    Some((changes, resulting))
}

/// Applies a `ChangeSet` to its base text (ordered non-overlapping changes,
/// CodeMirror semantics; offsets UTF-16).
fn changes_text(changes: &ChangeSet, base: &str) -> String {
    let units: Vec<u16> = base.encode_utf16().collect();
    let mut out = String::new();
    let mut cursor = 0usize;
    for c in &changes.changes {
        let from = c.from as usize;
        let to = (c.to as usize).min(units.len()).max(from);
        if from > cursor
            && let Ok(s) = String::from_utf16(&units[cursor..from])
        {
            out.push_str(&s);
        }
        out.push_str(&c.insert);
        cursor = to;
    }
    if cursor < units.len()
        && let Ok(s) = String::from_utf16(&units[cursor..])
    {
        out.push_str(&s);
    }
    out
}

/// What the toolbar needs to know about a buffer (mergeModel.ts's
/// `MergeSummary`, reduced to the marker model: everything still open is a
/// conflict).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MergeSummary {
    /// Blocks left to resolve.
    pub pending: usize,
}

impl MergeSummary {
    /// `summarize`'s marker-model reduction: every unresolved block counts,
    /// the port has no auto-resolvable change classes.
    pub fn of(blocks: &[ConflictBlock]) -> Self {
        Self { pending: blocks.len() }
    }

    /// The status line under the toolbar (MergeToolbar.tsx's `statusText`):
    /// nothing when every block is resolved, else IDEA's pluralized
    /// "changes left" count. Single keys through the catalog at the call
    /// site (merge_toolbar.rs owns the tx()).
    pub fn status_keys(&self) -> StatusText {
        if self.pending == 0 {
            StatusText::AllChangesProcessed
        } else if self.pending == 1 {
            StatusText::OneChangeLeft
        } else {
            StatusText::ChangesLeft(self.pending)
        }
    }
}

/// The status line's catalog-key shapes (single keys, no splicing; the
/// plural counts ride `{pending}` templates like the TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusText {
    AllChangesProcessed,
    OneChangeLeft,
    ChangesLeft(usize),
}

impl StatusText {
    /// The catalog key and its sole `{pending}` parameter value.
    pub fn key_and_param(self) -> (&'static str, Option<String>) {
        match self {
            StatusText::AllChangesProcessed => ("All changes processed", None),
            StatusText::OneChangeLeft => ("{pending} change left", Some("1".to_string())),
            StatusText::ChangesLeft(n) => ("{pending} changes left", Some(n.to_string())),
        }
    }
}

/// The caret position `merge_step` moves to: the line after the block's
/// `<<<<<<<` marker (mergeActions.ts gotoConflict lands on the block start,
/// the first ours line). Kit `Position` is lsp_types' UTF-16 line/col.
pub fn block_caret_position(text: &str, block: &ConflictBlock) -> lsp_types::Position {
    let prefix = &text[..block.from];
    let line = prefix.chars().filter(|c| *c == '\n').count() as u32;
    // The marker line itself: +1 lands the caret on the first ours line.
    lsp_types::Position::new(line + 1, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMPLE: &str = "fn a() {\n<<<<<<< HEAD\nours line\n=======\ntheirs line\n>>>>>>> branch\n}\n";
    const DIFF3: &str = "<<<<<<< H\nx\n||||||| base\ny\n=======\nz\n>>>>>>> T\n";
    const TWO: &str = "<<<<<<< A\none\n=======\n1\n>>>>>>> B\nmiddle\n<<<<<<< C\ntwo\n=======\n2\n>>>>>>> D\n";
    const NO_NL: &str = "head\n<<<<<<< H\nours\n=======\ntheirs\n>>>>>>> T\ntail";

    #[test]
    fn parses_a_simple_block() {
        let blocks = parse_conflicts(SIMPLE);
        assert_eq!(blocks.len(), 1);
        let b = &blocks[0];
        assert_eq!(&SIMPLE[b.from..b.to], "<<<<<<< HEAD\nours line\n=======\ntheirs line\n>>>>>>> branch\n");
        assert_eq!(b.ours, "ours line\n");
        assert_eq!(b.theirs, "theirs line\n");
        assert_eq!(b.base, None);
    }

    #[test]
    fn parses_a_diff3_block_with_base() {
        let blocks = parse_conflicts(DIFF3);
        assert_eq!(blocks.len(), 1);
        let b = &blocks[0];
        assert_eq!(b.ours, "x\n");
        assert_eq!(b.base.as_deref(), Some("y\n"));
        assert_eq!(b.theirs, "z\n");
    }

    #[test]
    fn parses_two_blocks_and_skips_incomplete_sandwiches() {
        let blocks = parse_conflicts(TWO);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].ours, "one\n");
        assert_eq!(blocks[1].ours, "two\n");
        // A start without a matching end/sep pair yields nothing.
        assert!(parse_conflicts("<<<<<<< H\nonly ours\n").is_empty());
        assert!(parse_conflicts("<<<<<<< H\nours\n=======\ntheirs\n").is_empty());
    }

    #[test]
    fn marker_prefix_of_longer_token_is_not_a_marker() {
        // 8 '<' chars: conflicts.ts's isMarker refuses it.
        assert!(!is_marker("<<<<<<<< x\n", START));
        assert_eq!(parse_conflicts("<<<<<<<< x\n=======\n>>>>>>> y\n").len(), 0);
        // A space after the marker is fine.
        assert!(is_marker("<<<<<<< HEAD\n", START));
        // CRLF terminator is fine.
        assert!(is_marker("<<<<<<< H\r\n", START));
    }

    #[test]
    fn nested_start_line_breaks_the_block_not_the_scan() {
        // A second `<<<<<<<` inside a block ends that block's search (no
        // `>>>>>>>` before it); the scan resumes from it as a potential
        // new start, so the surviving block is the inner one (TS
        // conflicts.ts keeps scanning after the break, same rule).
        let text = "<<<<<<< A\nfirst\n=======\n<<<<<<< B\nsecond\n=======\n2\n>>>>>>> C\n";
        let blocks = parse_conflicts(text);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].ours, "second\n");
    }

    #[test]
    fn block_at_caret_finds_the_enclosing_block() {
        // blockAt, conflictsUi.ts: the caret's block for accept-at-caret.
        let blocks = parse_conflicts(TWO);
        let block_at = |offset: usize| blocks.iter().find(|b| offset >= b.from && offset < b.to);
        let first = block_at(TWO.find("one").unwrap());
        assert!(first.is_some());
        assert_eq!(first.unwrap().ours, "one\n");
        assert!(block_at(TWO.find("middle").unwrap()).is_none());
        assert!(block_at(TWO.len()).is_none(), "the offset past the last block is not inside one");
    }

    #[test]
    fn resolution_texts_match_the_ts() {
        let b = &parse_conflicts(SIMPLE)[0];
        assert_eq!(resolution_text(b, Resolution::Ours, false), "ours line\n");
        assert_eq!(resolution_text(b, Resolution::Theirs, false), "theirs line\n");
        // Both: sides on their own lines when neither ends with a newline;
        // a section keeps its own trailing terminator (TS conflicts.ts
        // resolutionText: `yours + theirs` when yours ends with `\n`).
        let nl = &parse_conflicts(NO_NL)[0];
        assert_eq!(resolution_text(nl, Resolution::Both, false), "ours\ntheirs\n");
        // Reversed: sides swap (a rebase's `<<<<<<<` is the upstream).
        assert_eq!(resolution_text(b, Resolution::Ours, true), "theirs line\n");
    }

    #[test]
    fn resolve_all_rewrites_every_block() {
        assert_eq!(resolve_all(TWO, Resolution::Theirs, false), "1\nmiddle\n2\n");
        assert_eq!(resolve_all(TWO, Resolution::Ours, false), "one\nmiddle\ntwo\n");
        // No blocks: identity.
        assert_eq!(resolve_all("plain\n", Resolution::Ours, false), "plain\n");
    }

    #[test]
    fn accept_change_builds_a_utf16_change_set_against_the_current_text() {
        let b = &parse_conflicts(SIMPLE)[0];
        let (changes, resulting) = accept_change(SIMPLE, b, Resolution::Ours, false).unwrap();
        assert_eq!(changes.changes.len(), 1);
        let c = &changes.changes[0];
        // ASCII here, so UTF-16 == bytes; the multibyte case below proves the
        // translation is real.
        assert_eq!(c.from as usize, b.from);
        assert_eq!(c.to as usize, b.to);
        assert_eq!(c.insert, "ours line\n");
        assert_eq!(resulting, "fn a() {\nours line\n}\n");
    }

    #[test]
    fn accept_change_counts_utf16_units_not_bytes() {
        // Two 3-byte chars (6 bytes) before the block: UTF-16 counts 2.
        let text = "中文\n<<<<<<< H\nours\n=======\ntheirs\n>>>>>>> T\n";
        let b = &parse_conflicts(text)[0];
        let (changes, _) = accept_change(text, b, Resolution::Theirs, false).unwrap();
        assert_eq!(changes.changes[0].from, 3, "two chars + newline in UTF-16 units");
        assert_eq!(changes.changes[0].insert, "theirs\n");
    }

    #[test]
    fn accept_change_rejects_stale_blocks() {
        let b = &parse_conflicts(SIMPLE)[0];
        // A block whose range no longer fits the text it is applied against.
        assert!(accept_change("short", b, Resolution::Ours, false).is_none());
    }

    #[test]
    fn summary_counts_pending_blocks() {
        let blocks = parse_conflicts(TWO);
        assert_eq!(MergeSummary::of(&blocks).pending, 2);
        assert_eq!(MergeSummary::of(&[]).pending, 0);
    }

    #[test]
    fn status_keys_follow_the_ts_pluralization() {
        // MergeToolbar.tsx statusText: 0 = all processed, 1 = singular,
        // n = plural, both through the {pending} templates.
        assert_eq!(MergeSummary::of(&[]).status_keys(), StatusText::AllChangesProcessed);
        let one = parse_conflicts(SIMPLE);
        assert_eq!(MergeSummary::of(&one).status_keys(), StatusText::OneChangeLeft);
        let (key, param) = MergeSummary::of(&one).status_keys().key_and_param();
        assert_eq!(key, "{pending} change left");
        assert_eq!(param.as_deref(), Some("1"));
        let two = parse_conflicts(TWO);
        let (key, param) = MergeSummary::of(&two).status_keys().key_and_param();
        assert_eq!(key, "{pending} changes left");
        assert_eq!(param.as_deref(), Some("2"));
        assert_eq!(StatusText::AllChangesProcessed.key_and_param(), ("All changes processed", None));
    }

    #[test]
    fn changes_text_applies_ordered_changes() {
        let base = "hello world";
        let changes = ChangeSet {
            changes: vec![
                TextChange { from: 0, to: 5, insert: "HELLO".into() },
                TextChange { from: 6, to: 11, insert: "WORLD".into() },
            ],
        };
        assert_eq!(changes_text(&changes, base), "HELLO WORLD");
    }
}
