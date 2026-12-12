//! Subversion (slice 5, b.md #35 / c.md #28): the svn.* action set —
//! update dialogs, cleanup, lock/unlock, properties, relocate, merge,
//! the repository browser, the working-copies panel and the row ops
//! (export, copy URL, svn:ignore, configure branches, compare with
//! branch, reverse merge, switch). Pure helpers and op wrappers here;
//! overlays in `dialogs.rs`, panels in `panels.rs`.

use crate::theme::IslandsTheme;
use gpui_kit::App;
use ide_host::ops::svn as ops;

/// The depth choices the dialogs share (svnBrowser.tsx SVN_DEPTH_OPTIONS).
pub const DEPTH_KEYS: [&str; 4] = [
    "Infinity (full recursion)",
    "Immediates (direct children)",
    "Files (direct file children)",
    "Empty (target only)",
];

pub fn depth_of(index: usize) -> ops::SvnDepth {
    match index {
        1 => ops::SvnDepth::Immediates,
        2 => ops::SvnDepth::Files,
        3 => ops::SvnDepth::Empty,
        _ => ops::SvnDepth::Infinity,
    }
}

/// The merge dialog's whitespace handling (svnMerge.tsx
/// MERGE_WHITESPACE_OPTIONS; "" compares all whitespaces).
pub const MERGE_WHITESPACE_KEYS: [&str; 4] =
    ["Compare all whitespaces", "Ignore whitespace changes", "Ignore all whitespace", "Ignore end-of-line differences"];

// ---- pure helpers (svnWcOps.tsx / svn.tsx ports) ----

/// Escapes SVN glob metacharacters so a literal name matches only
/// itself (escapeSvnIgnoreLiteral, svnWcOps.tsx:36-38).
pub fn escape_ignore_literal(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '[' => out.push_str("[[]"),
            ']' => out.push_str("[]]"),
            '*' => out.push_str("[*]"),
            '?' => out.push_str("[?]"),
            _ => out.push(c),
        }
    }
    out
}

/// The parent directory and base name of a path, whichever separators
/// the platform uses (splitIgnorePath, svnWcOps.tsx:40-53).
pub fn split_ignore_path(path: &str) -> (String, String, Option<String>) {
    let clean = path.trim_end_matches(['/', '\\']);
    let sep = clean.rfind(['/', '\\']);
    let (parent, raw_name) = match sep {
        Some(i) => (clean[..i].to_string(), clean[i + 1..].to_string()),
        None => (String::new(), clean.to_string()),
    };
    let ext = raw_name
        .rfind('.')
        .and_then(|dot| if dot > 0 && dot < raw_name.len() - 1 { Some(raw_name[dot..].to_string()) } else { None });
    (parent, raw_name, ext)
}

/// The escaped exact name and wildcard extension ignore patterns for
/// `path` (svnIgnorePatternsForPath, svnWcOps.tsx:56-59).
pub fn ignore_patterns_for_path(path: &str) -> (String, Option<String>) {
    let (_, raw, ext) = split_ignore_path(path);
    let name = escape_ignore_literal(&raw);
    let ext_pattern = ext.map(|e| format!("*{}", escape_ignore_literal(&e)));
    (name, ext_pattern)
}

/// Groups paths by parent directory for multi-folder ignores, offering
/// a shared extension pattern only when every item has the same one
/// (groupSvnIgnoreTargets, svnWcOps.tsx:71-104). Each group keeps its
/// items in input order; a pattern appears once per group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IgnoreGroup {
    pub parent: String,
    pub items: Vec<(String, String, String)>,
    pub representative: String,
}

pub fn group_ignore_targets(paths: &[String]) -> (Vec<IgnoreGroup>, Option<String>) {
    use std::collections::HashMap;
    let mut by_parent: HashMap<String, IgnoreGroup> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut shared_ext: Option<String> = None;
    let mut mixed_ext = paths.is_empty();
    for path in paths {
        let (parent, raw, _ext) = split_ignore_path(path);
        if raw.is_empty() {
            continue;
        }
        let (name, ext_pattern) = ignore_patterns_for_path(path);
        match ext_pattern {
            None => mixed_ext = true,
            Some(pattern) => match &shared_ext {
                None => shared_ext = Some(pattern),
                Some(existing) if existing != &pattern => mixed_ext = true,
                _ => {}
            },
        }
        let group = by_parent.entry(parent.clone()).or_insert_with(|| {
            order.push(parent.clone());
            IgnoreGroup { parent: parent.clone(), items: Vec::new(), representative: path.clone() }
        });
        if !group.items.iter().any(|(_, pattern, _)| pattern == &name) {
            group.items.push((path.clone(), raw, name));
        }
    }
    let groups = order.into_iter().filter_map(|p| by_parent.remove(&p)).collect();
    (groups, if mixed_ext { None } else { shared_ext })
}

/// Formats merge revision specs (`100:120` -> `-r 100:120`, `105, 108`
/// -> `-c 105,108`; formatSvnMergeRevisionFlags, svnMerge.tsx:60-84).
/// `None` when the input is empty or malformed.
pub fn format_merge_revision_flags(raw: &str) -> Option<String> {
    let mut single: Vec<String> = Vec::new();
    let mut flags: Vec<String> = Vec::new();
    for part in raw.split(',') {
        let part = part.trim().trim_start_matches(|c: char| c.eq_ignore_ascii_case(&'c'));
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let range: Vec<&str> = part.split(['-', ':']).map(|s| s.trim().trim_start_matches(['r', 'R'])).collect();
        let is_range = part.contains(['-', ':']) && range.len() == 2 && range.iter().all(|s| !s.is_empty());
        if is_range && range.iter().all(|s| s.chars().all(|c| c.is_ascii_digit())) {
            if !single.is_empty() {
                flags.push(format!("-c {}", single.join(",")));
                single.clear();
            }
            flags.push(format!("-r {}:{}", range[0], range[1]));
        } else {
            let rev = part.trim_start_matches(['r', 'R']);
            if !rev.is_empty() && rev.chars().all(|c| c.is_ascii_digit()) {
                single.push(rev.to_string());
            } else {
                return None;
            }
        }
    }
    if !single.is_empty() {
        flags.push(format!("-c {}", single.join(",")));
    }
    if flags.is_empty() { None } else { Some(flags.join(" ")) }
}

/// Validates an optional svn revision: HEAD, numeric, or `{YYYY-MM-DD}`
/// (validateSvnRevision, svnBrowser.tsx:84-90).
pub fn revision_error(value: &str) -> Option<&'static str> {
    let rev = value.trim();
    if rev.is_empty() || rev.eq_ignore_ascii_case("HEAD") || rev.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let bytes = rev.as_bytes();
    let date_ok = rev.starts_with('{')
        && rev.ends_with('}')
        && {
            let inner = &rev[1..rev.len() - 1];
            let parts: Vec<&str> = inner.split(['T', ' ']).collect();
            let date: Vec<&str> = parts[0].split('-').collect();
            date.len() == 3
                && date.iter().all(|s| s.len() == 2 || s.len() == 4)
                && date.iter().all(|s| s.chars().all(|c| c.is_ascii_digit()))
        }
        && bytes[1].is_ascii_digit();
    if date_ok { None } else { Some("Enter HEAD, a numeric revision, or {YYYY-MM-DD}") }
}

/// Trims trailing slashes off a repository URL, keeping the scheme and
/// one root slash (normalizeSvnUrl, svnBrowser.tsx:43-58).
pub fn normalize_url(url: &str) -> String {
    let trimmed = url.trim();
    let scheme_end = trimmed.find("://");
    let min = if trimmed.starts_with("file:///") {
        8
    } else if let Some(i) = scheme_end {
        i + 3
    } else if trimmed.starts_with('/') {
        1
    } else {
        0
    };
    let mut end = trimmed.len();
    while end > min && trimmed.as_bytes()[end - 1] == b'/' {
        end -= 1;
    }
    trimmed[..end].to_string()
}

/// A child URL joined onto a base (joinSvnUrl, svnBrowser.tsx:60-70).
pub fn join_url(base: &str, child: &str) -> String {
    let clean = normalize_url(base);
    let segments: Vec<String> = child.trim().split('/').filter(|s| !s.is_empty()).map(url_segment_encode).collect();
    if segments.is_empty() {
        return clean;
    }
    let joined = segments.join("/");
    if clean.ends_with('/') { format!("{clean}{joined}") } else { format!("{clean}/{joined}") }
}

fn url_segment_encode(segment: &str) -> String {
    /// encodeURIComponent minus the unreserved set (letters, digits,
    /// -_.!~*'()) is percent-encoded; `/` never reaches here.
    fn unreserved(b: u8) -> bool {
        b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')')
    }
    let mut out = String::with_capacity(segment.len());
    for &b in segment.as_bytes() {
        if unreserved(b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The parent URL of a repository path (parentUrl, svnBrowser.tsx:76-81).
pub fn parent_url(url: &str) -> String {
    let clean = normalize_url(url);
    match clean.rfind('/') {
        Some(idx) if idx > clean.find("://").map_or(0, |i| i + 2) => clean[..idx].to_string(),
        _ => clean,
    }
}

/// The repository URL itself for a branch-layout choice (trunk or
/// `branch: name` / `tag: name`, branchChoiceOptions svnPanels.tsx:107-118).
pub fn branch_choices(layout: &ops::SvnBranchLayout) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(trunk) = &layout.trunk_url {
        out.push((trunk.clone(), format!("trunk ({trunk})")));
    }
    for branch in &layout.branches {
        let prefix = if branch.kind == "tag" { "tag" } else { "branch" };
        out.push((branch.url.clone(), format!("{prefix}: {}", branch.name)));
    }
    out
}

/// The Format row's release name for a format number (`31` -> `1.8`;
/// formatVersion, svnWorkingCopies.tsx:54-57).
pub fn format_version(format: Option<&str>) -> Option<String> {
    let format = format?;
    if format.contains('.') {
        return Some(format.to_string());
    }
    match format {
        "4" => Some("1.3".into()),
        "8" => Some("1.4".into()),
        "9" => Some("1.5".into()),
        "10" => Some("1.6".into()),
        "29" => Some("1.7".into()),
        "31" => Some("1.8".into()),
        "32" => Some("1.15".into()),
        _ => None,
    }
}

/// `a` is an older format than `b` (`1.8` < `1.15`; olderFormat,
/// svnWorkingCopies.tsx:36-40).
pub fn older_format(a: &str, b: &str) -> bool {
    let parse = |s: &str| -> (i64, i64) {
        let mut parts = s.split('.');
        let major = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
        let minor = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
        (major, minor)
    };
    let (am, an) = parse(a);
    let (bm, bn) = parse(b);
    am < bm || (am == bm && an < bn)
}

/// The formats the configured svn offers that are newer than the
/// copy's (newerFormats, svnWorkingCopies.tsx:60-63).
pub fn newer_formats(info: &ops::SvnWorkingCopyInfo) -> Vec<String> {
    match format_version(info.format.as_deref()) {
        Some(current) => info.formats.iter().filter(|f| older_format(&current, f)).cloned().collect(),
        None => Vec::new(),
    }
}

/// What to set (a value) and delete (`None`) to turn `before` into
/// `after` (svnPropertyChanges, svn.tsx:114-123). Deletes first, then
/// sets, in input order.
pub fn property_changes(
    before: &[(String, String)],
    after: &[(String, Option<String>)],
) -> Vec<(String, Option<String>)> {
    use std::collections::HashMap;
    let had: HashMap<&str, &str> = before.iter().map(|(n, v)| (n.trim(), v.as_str())).collect();
    let mut deleted: Vec<(String, Option<String>)> = before
        .iter()
        .filter(|(n, _)| !after.iter().any(|(an, _)| an.trim() == n.trim()))
        .map(|(n, _)| (n.clone(), None))
        .collect();
    let mut set: Vec<(String, Option<String>)> = after
        .iter()
        .filter(|(n, v)| had.get(n.trim()) != Some(&v.as_deref().unwrap_or("")))
        .map(|(n, v)| (n.trim().to_string(), v.clone()))
        .collect();
    deleted.append(&mut set);
    deleted
}

// ---- availability (svnVersion's gate, svn.rs:374) ----

/// Subversion is available when a version came back with no error
/// (TS's SUBVERSION context key: svn_version's outcome).
pub fn svn_available(version: &Option<ops::SvnVersion>) -> bool {
    match version {
        Some(v) => v.error.is_none(),
        None => false,
    }
}

/// The overlay's centred card geometry (remote.rs PANEL_WIDTH).
pub const PANEL_WIDTH: f32 = 540.0;

/// The browser's flattened expanded tree (svnBrowser.tsx renders the
/// visited set depth-first): each row is (url, depth, meta) where meta
/// carries the revision/size annotation shown next to the label.
pub fn walk_tree(
    url: &str,
    overlay: &crate::vcs::svn::dialogs::SvnOverlay,
    out: &mut Vec<(String, usize, String)>,
    depth: usize,
) {
    for (parent, entries) in overlay.children() {
        if parent != url {
            continue;
        }
        for entry in entries {
            let child = join_url(url, &entry.name);
            let meta = if entry.kind == "file" {
                entry.size.map(format_size).unwrap_or_default()
            } else {
                entry.revision.map(|r| format!("r{r}")).unwrap_or_default()
            };
            out.push((child.clone(), depth, meta));
            if overlay.expanded().contains(&child) {
                walk_tree(&child, overlay, out, depth + 1);
            }
        }
    }
}

/// The (path, pattern) propset list for the shell's ignore actions
/// (svnWcOps.tsx:117 svnIgnoreNames / :138 svnIgnoreSharedExtension):
/// names when `by_extension` is false, the shared extension pattern
/// written once per parent group when true (null sharedExt = mixed
/// extensions, no ops).
pub fn group_ignore_ops(paths: &[String], by_extension: bool) -> Vec<(String, String)> {
    let (groups, shared_ext) = group_ignore_targets(paths);
    if by_extension {
        let Some(pattern) = shared_ext else { return Vec::new() };
        return groups.into_iter().map(|group| (group.representative, pattern.clone())).collect();
    }
    groups.into_iter().flat_map(|group| group.items.into_iter().map(|(path, _raw, pattern)| (path, pattern))).collect()
}

/// A byte count the way the browser's Size column shows it
/// (svnBrowser.tsx formatSize).
fn format_size(size: f64) -> String {
    if size >= 1024.0 { format!("{:.1} KB", size / 1024.0) } else { format!("{size:.0} B") }
}

/// The theme the overlays share.
pub fn theme(cx: &App) -> IslandsTheme {
    ide_gpui::platform::theme::theme(cx).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignore_literals_escape_globs() {
        assert_eq!(escape_ignore_literal("report[1].log"), "report[[]1[]].log");
        assert_eq!(escape_ignore_literal("a*b?c"), "a[*]b[?]c");
    }

    #[test]
    fn ignore_patterns_split_name_and_extension() {
        let (name, ext) = ignore_patterns_for_path("/wc/report[1].log");
        assert_eq!(name, "report[[]1[]].log");
        assert_eq!(ext.as_deref(), Some("*.log"));
        let (name, ext) = ignore_patterns_for_path("C:\\wc\\.gitignore");
        assert_eq!(name, ".gitignore");
        assert_eq!(ext, None);
    }

    #[test]
    fn ignore_groups_share_extension_only_when_uniform() {
        let paths = vec!["/wc/a.log".into(), "/wc/b.log".into(), "/wc2/c.txt".into()];
        let (groups, shared) = group_ignore_targets(&paths);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].parent, "/wc");
        assert_eq!(groups[0].items.len(), 2);
        assert_eq!(groups[0].representative, "/wc/a.log");
        assert_eq!(shared, None);
        let (groups, shared) = group_ignore_targets(&["/wc/a.log".to_string(), "/wc/b.log".to_string()]);
        assert_eq!(groups.len(), 1);
        assert_eq!(shared.as_deref(), Some("*.log"));
    }

    #[test]
    fn merge_revision_flags_format_ranges_and_lists() {
        assert_eq!(format_merge_revision_flags("100:120").as_deref(), Some("-r 100:120"));
        assert_eq!(format_merge_revision_flags("105, 108").as_deref(), Some("-c 105,108"));
        assert_eq!(format_merge_revision_flags("r5-9, 12").as_deref(), Some("-r 5:9 -c 12"));
        assert_eq!(format_merge_revision_flags("  "), None);
        assert_eq!(format_merge_revision_flags("abc"), None);
    }

    #[test]
    fn revision_validation_takes_head_numbers_and_dates() {
        assert_eq!(revision_error(""), None);
        assert_eq!(revision_error("HEAD"), None);
        assert_eq!(revision_error("head"), None);
        assert_eq!(revision_error(" 123 "), None);
        assert_eq!(revision_error("{2026-12-07}"), None);
        assert_eq!(revision_error("{2026-12-07T10:30}"), None);
        assert_eq!(revision_error("abc"), Some("Enter HEAD, a numeric revision, or {YYYY-MM-DD}"));
    }

    #[test]
    fn urls_normalize_join_and_parent() {
        assert_eq!(normalize_url("https://x.com///"), "https://x.com");
        assert_eq!(normalize_url("file:///a//"), "file:///a");
        assert_eq!(normalize_url("/a/b/"), "/a/b");
        assert_eq!(join_url("https://x.com/", "a b/c"), "https://x.com/a%20b/c");
        assert_eq!(join_url("https://x.com", ""), "https://x.com");
        assert_eq!(parent_url("https://x.com/repos/trunk"), "https://x.com/repos");
        assert_eq!(parent_url("https://x.com"), "https://x.com");
    }

    #[test]
    fn branch_choices_name_trunk_tags_and_branches() {
        let layout = ops::SvnBranchLayout {
            current_url: "https://x.com/trunk".into(),
            repository_root: "https://x.com".into(),
            trunk_url: Some("https://x.com/trunk".into()),
            branch_locations: vec!["https://x.com/branches".into()],
            branches: vec![
                ops::SvnBranchEntry {
                    name: "feature".into(),
                    url: "https://x.com/branches/feature".into(),
                    kind: "branch".into(),
                    revision: Some(5),
                    time_ms: 0.0,
                },
                ops::SvnBranchEntry {
                    name: "v1".into(),
                    url: "https://x.com/tags/v1".into(),
                    kind: "tag".into(),
                    revision: Some(4),
                    time_ms: 0.0,
                },
            ],
        };
        let choices = branch_choices(&layout);
        assert_eq!(choices[0].1, "trunk (https://x.com/trunk)");
        assert_eq!(choices[1].1, "branch: feature");
        assert_eq!(choices[2].1, "tag: v1");
    }

    #[test]
    fn working_copy_formats_map_and_compare() {
        assert_eq!(format_version(Some("31")).as_deref(), Some("1.8"));
        assert_eq!(format_version(Some("1.9")).as_deref(), Some("1.9"));
        assert_eq!(format_version(Some("7")), None);
        assert!(older_format("1.8", "1.15"));
        assert!(!older_format("1.15", "1.8"));
        assert!(!older_format("1.8", "1.8"));
    }

    #[test]
    fn property_changes_delete_then_set() {
        let before = vec![("svn:ignore".to_string(), "old".to_string()), ("gone".to_string(), "x".to_string())];
        let after =
            vec![("svn:ignore".to_string(), Some("new".to_string())), ("added".to_string(), Some("1".to_string()))];
        let changes = property_changes(&before, &after);
        assert_eq!(changes[0], ("gone".to_string(), None));
        assert_eq!(changes[1], ("svn:ignore".to_string(), Some("new".to_string())));
        assert_eq!(changes[2], ("added".to_string(), Some("1".to_string())));
    }
}
