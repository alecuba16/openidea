//! The Java import-conflict resolver (features/vcs/mergeJavaImports.ts):
//! a conflict that lies entirely inside a Java file's import block is
//! replaced by the deduplicated union of both sides' imports, minus the
//! base imports either side removed. The TS runs over the three-pane
//! merge model (`resolveConflictsWith`, mergeModel.ts:300), where the
//! diff3 computation hands it every change's side ranges and the result's
//! import region; the port has only the in-place marker model (merge.rs),
//! so the sides are read off each block's `ours`/`theirs`/`base` sections.
//! A block without a `|||||||` base section gets no removal rule (see the
//! gaps below).
//!
//! Not ported: the lezer syntax tree (the plain-import check is spelled
//! against import-shaped lines instead, `is_plain_import`), the cross-block
//! dedup of additions shared by two conflicts (mergeJavaImports.ts:157-161
//! runs over the three-pane result's import region; the marker model has
//! no block-adjacency guarantee), and base-removal evidence for blocks
//! without a `|||||||` base section (the TS reads the unedited result's
//! diff3 range, mergeJavaImports.ts:114; the marker buffer's text outside
//! the markers is common to both sides, so it can never witness a
//! removal a side made).

use super::merge::ConflictBlock;

/// The plain-import rule, TS `isPlainImport` (mergeJavaImports.ts:28)
/// reduced from the lezer tree to the line shape: a line that is exactly
/// one `import`/`import static` statement and carries no comment.
fn is_plain_import(line: &str) -> bool {
    let t = line.trim();
    if !t.starts_with("import ") {
        return false;
    }
    if !t.ends_with(';') {
        return false;
    }
    if t.contains("//") || t.contains("/*") {
        return false;
    }
    t.split_whitespace().count() >= 2
}

/// TS `normalizeImport` (mergeJavaImports.ts:65, `\s*([.;])\s*` → `$1`):
/// whitespace collapsed away around `.` and `;`, the rest squeezed, so
/// statements that differ only in spacing compare equal.
fn normalize_import(statement: &str) -> String {
    let mut out = String::new();
    let mut in_space = false;
    let mut skip_space = false;
    for c in statement.trim().chars() {
        if c == '.' || c == ';' {
            in_space = false;
            out.push(c);
            // Trailing whitespace of the punctuation must vanish too
            // (`\s*([.;])\s*` → `$1`), so skip the space the next run
            // would squeeze in.
            skip_space = true;
        } else if c.is_whitespace() {
            in_space = true;
        } else {
            if in_space && !out.is_empty() && !skip_space {
                out.push(' ');
            }
            in_space = false;
            skip_space = false;
            out.push(c);
        }
    }
    out
}

/// The statements of a conflict section, TS `extractPureImports`
/// (mergeJavaImports.ts:77): every non-empty line must be a plain import,
/// else the conflict is not an import conflict.
fn pure_imports(section: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for line in section.split('\n') {
        if line.trim().is_empty() {
            continue;
        }
        if !is_plain_import(line) {
            return None;
        }
        out.push(line.trim().to_string());
    }
    Some(out)
}

/// The resolution of one import conflict, TS `conflictImports`
/// (mergeJavaImports.ts:106) + `renderImportConflict` (:125): the union of
/// both sides deduplicated (ours first), minus the base imports of the
/// block's `|||||||` section no side kept. `None` when the conflict is
/// not purely imports or both sides are empty.
pub fn import_conflict_resolution(block: &ConflictBlock) -> Option<String> {
    let ours = pure_imports(&block.ours)?;
    let theirs = pure_imports(&block.theirs)?;
    if ours.is_empty() && theirs.is_empty() {
        return None;
    }
    // A base import either side removed stays removed: deletion wins
    // (mergeJavaImports.ts:118-121, a key survives only when both sides
    // kept it). Without a base section the port has no removal evidence,
    // the gap above.
    let base = block.base.as_deref().map(|b| pure_imports(b).unwrap_or_default()).unwrap_or_default();
    let kept_by_both = |key: &str| {
        ours.iter().any(|s| normalize_import(s) == key) && theirs.iter().any(|s| normalize_import(s) == key)
    };
    let removed: Vec<String> = base.iter().map(|s| normalize_import(s)).filter(|key| !kept_by_both(key)).collect();
    let mut seen = std::collections::HashSet::new();
    let merged: Vec<String> = ours
        .iter()
        .chain(theirs.iter())
        .filter(|stmt| {
            let key = normalize_import(stmt);
            seen.insert(key.clone()) && !removed.contains(&key)
        })
        .cloned()
        .collect();
    if merged.is_empty() {
        return Some(String::new());
    }
    // The section keeps the block's own newline shape (TS takes its
    // leading/trailing blanks from the sides, mergeJavaImports.ts:134-139;
    // the marker sections always end with a newline).
    Some(merged.join("\n") + "\n")
}

/// Applies the resolver to every import conflict in `text`, the TS entry
/// `resolveJavaImportConflicts` (mergeJavaImports.ts:146) over the marker
/// model: `None` when no block resolves, else the buffer with every
/// import-only conflict replaced and every other block left untouched
/// (`resolveConflictsWith` resolves only what its callback returned,
/// mergeModel.ts:300).
pub fn resolve_java_import_conflicts(text: &str) -> Option<String> {
    let blocks = super::merge::parse_conflicts(text);
    let resolutions: Vec<Option<String>> = blocks.iter().map(import_conflict_resolution).collect();
    if resolutions.iter().all(|r| r.is_none()) {
        return None;
    }
    // merge.rs resolve_all's shape: resolved blocks are replaced, the
    // rest of the buffer (including unresolved blocks) is kept.
    let mut out = String::new();
    let mut pos = 0usize;
    for (block, resolution) in blocks.iter().zip(resolutions) {
        out.push_str(&text[pos..block.from]);
        match resolution {
            Some(replacement) => out.push_str(&replacement),
            None => out.push_str(&text[block.from..block.to]),
        }
        pos = block.to;
    }
    out.push_str(&text[pos.min(text.len())..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clean (unconflicted) file, for the nothing-resolves case.
    const BASE: &str = "package com.example;\n\nimport java.util.List;\n\nclass App {}\n";

    /// A conflicted buffer with a diff3 base section.
    const UNION_DIFF3: &str = "package com.example;\n\n<<<<<<< HEAD\nimport java.util.List;\nimport java.util.Map;\n||||||| base\nimport java.util.List;\n=======\nimport java.util.List;\nimport java.util.Set;\nimport static java.util.Collections.emptyList;\n>>>>>>> theirs\n\nclass App {}\n";

    #[test]
    fn plain_import_line_shapes() {
        assert!(is_plain_import("import java.util.List;"));
        assert!(is_plain_import("import static java.util.Collections.emptyList;"));
        assert!(is_plain_import("  import a.A;  "));
        // mergeJavaImports.test.ts: the semicolon-less and commented forms
        // make the conflict not an import conflict.
        assert!(!is_plain_import("import a.A"));
        assert!(!is_plain_import("import a /* keep */ .A;"));
        assert!(!is_plain_import("class App {}"));
    }

    #[test]
    fn normalize_import_matches_the_ts() {
        assert_eq!(normalize_import("import a . A ;"), "import a.A;");
        assert_eq!(normalize_import("import  b.  B;"), "import b.B;");
        assert_eq!(normalize_import("import c.C;"), "import c.C;");
    }

    #[test]
    fn union_of_both_sides_deduplicated() {
        let blocks = super::super::merge::parse_conflicts(UNION_DIFF3);
        assert_eq!(blocks.len(), 1);
        let resolution = import_conflict_resolution(&blocks[0]).unwrap();
        assert_eq!(
            resolution,
            "import java.util.List;\nimport java.util.Map;\nimport java.util.Set;\nimport static java.util.Collections.emptyList;\n"
        );
    }

    #[test]
    fn import_added_by_both_sides_emits_once() {
        let text = "package app;\n\n<<<<<<< HEAD\nimport lib.Shared;\n||||||| base\n=======\nimport lib.Shared;\n>>>>>>> T\n\nclass App {}\n";
        let blocks = super::super::merge::parse_conflicts(text);
        let resolution = import_conflict_resolution(&blocks[0]).unwrap();
        assert_eq!(resolution, "import lib.Shared;\n");
    }

    #[test]
    fn base_import_removed_by_a_side_stays_removed() {
        // mergeJavaImports.test.ts "drops a base import that one side
        // removed instead of bringing it back": base a.A, ours b.B,
        // theirs a.A + c.C: ours removed a.A, so deletion wins and a.A
        // stays out (mergeJavaImports.test.ts:144-155).
        let text = "package app;\n\n<<<<<<< H\nimport b.B;\n||||||| base\nimport a.A;\n=======\nimport a.A;\nimport c.C;\n>>>>>>> T\n\nclass App {}\n";
        let blocks = super::super::merge::parse_conflicts(text);
        let resolution = import_conflict_resolution(&blocks[0]).unwrap();
        assert_eq!(resolution, "import b.B;\nimport c.C;\n");
    }

    #[test]
    fn base_import_only_in_base_stays_removed() {
        // The base import neither side kept: dropped from the union
        // (mergeJavaImports.ts:121).
        let text = "package app;\n\n<<<<<<< H\nimport b.B;\n||||||| base\nimport a.A;\nimport b.B;\n=======\nimport b.B;\nimport c.C;\n>>>>>>> T\n\nclass App {}\n";
        let blocks = super::super::merge::parse_conflicts(text);
        let resolution = import_conflict_resolution(&blocks[0]).unwrap();
        assert_eq!(resolution, "import b.B;\nimport c.C;\n");
    }

    #[test]
    fn non_import_conflict_is_not_resolved() {
        // mergeJavaImports.test.ts "leaves conflicts spanning imports and
        // code... untouched": a side line that is not a plain import.
        let text =
            "package app;\n\n<<<<<<< H\nimport a.A;\nclass X {}\n=======\nimport c.C;\n>>>>>>> T\n\nclass App {}\n";
        let blocks = super::super::merge::parse_conflicts(text);
        assert!(import_conflict_resolution(&blocks[0]).is_none());
    }

    #[test]
    fn resolution_replaces_only_the_import_conflict() {
        // mergeJavaImports.test.ts "resolves only the import conflict
        // when a file also has a conflict in the class body".
        let text = "package com.example;\n\n<<<<<<< H\nimport java.util.List;\nimport java.util.Map;\n||||||| base\nimport java.util.List;\n=======\nimport java.util.List;\nimport java.util.Set;\n>>>>>>> T\n\nclass App {\n<<<<<<< H\n  int x = 2;\n=======\n  int x = 3;\n>>>>>>> T\n}\n";
        let out = resolve_java_import_conflicts(text).unwrap();
        assert!(out.contains("import java.util.List;\nimport java.util.Map;\nimport java.util.Set;\n"));
        assert!(out.contains("<<<<<<< H\n  int x = 2;\n"));
        assert!(!out.contains("import java.util.List;\n<<<<<<<"));
    }

    #[test]
    fn no_conflicts_yields_none() {
        assert!(resolve_java_import_conflicts(BASE).is_none());
        // Only code conflicts: nothing resolves.
        let text = "class App {\n<<<<<<< H\n  int x = 2;\n=======\n  int x = 3;\n>>>>>>> T\n}\n";
        assert!(resolve_java_import_conflicts(text).is_none());
    }

    #[test]
    fn full_union_fixture_resolves() {
        // The test.ts "resolves a union" fixture over the marker model:
        // ours = List+Map, base = List, theirs = List+Set+emptyList, one
        // diff3 block, blank line kept around the region.
        let text = "package com.example;\n\n<<<<<<< HEAD\nimport java.util.List;\nimport java.util.Map;\n||||||| base\nimport java.util.List;\n=======\nimport java.util.List;\nimport java.util.Set;\nimport static java.util.Collections.emptyList;\n>>>>>>> T\n\nclass App {}\n";
        let out = resolve_java_import_conflicts(text).unwrap();
        assert_eq!(
            out,
            "package com.example;\n\nimport java.util.List;\nimport java.util.Map;\nimport java.util.Set;\nimport static java.util.Collections.emptyList;\n\nclass App {}\n"
        );
    }
}
