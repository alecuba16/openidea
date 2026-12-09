//! Pure helpers of the Build tool window, the port of
//! src/features/build/model.ts: console lines from streamed output, the
//! build → file → message tree, and IDEA's finish summaries.

use ide_build::compile::BuildMessage;
use ide_core::Severity;
use std::collections::BTreeMap;

/// model.ts:7 BuildStatus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildStatus {
    Running,
    Success,
    Failed,
    Cancelled,
}

/// model.ts:9 ConsoleLine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleLine {
    pub text: String,
    pub kind: LineKind,
    /// Directory of the step that printed the line (links resolve
    /// against it).
    pub cwd: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Out,
    Err,
    System,
}

/// model.ts:17 MAX_CONSOLE_LINES, IDEA's console cycle buffer.
pub const MAX_CONSOLE_LINES: usize = 20_000;

/// model.ts:20 `outputLines`: the lines of streamed text (one or more
/// `\n`-terminated lines).
pub fn output_lines(text: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = text.split('\n').collect();
    if parts.last() == Some(&"") {
        parts.pop();
    }
    parts
}

/// model.ts:30 `appendOutput`: appends streamed text to `lines`, dropping
/// the oldest beyond MAX_CONSOLE_LINES.
pub fn append_output(lines: &mut Vec<ConsoleLine>, text: &str, kind: LineKind, cwd: Option<&str>) {
    for line in output_lines(text) {
        lines.push(ConsoleLine { text: line.trim_end_matches('\r').to_string(), kind, cwd: cwd.map(str::to_string) });
    }
    if lines.len() > MAX_CONSOLE_LINES {
        lines.drain(..lines.len() - MAX_CONSOLE_LINES);
    }
}

/// model.ts:43 BuildNode, the tree the pane renders.
#[derive(Clone, Debug, PartialEq)]
pub enum BuildNode {
    Root { key: String, title: String, status: BuildStatus, errors: usize, warnings: usize },
    File { key: String, path: String, messages: Vec<BuildMessage> },
    Message { key: String, message: BuildMessage },
}

/// model.ts:48 ROOT_KEY.
pub const ROOT_KEY: &str = "build:root";

fn rank(severity: Severity) -> u8 {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Info => 2,
        Severity::Hint => 3,
    }
}

/// model.ts:55 `rootNode`.
pub fn root_node(title: &str, status: BuildStatus, messages: &[BuildMessage]) -> BuildNode {
    BuildNode::Root {
        key: ROOT_KEY.to_string(),
        title: title.to_string(),
        status,
        errors: messages.iter().filter(|m| m.severity == Severity::Error).count(),
        warnings: messages.iter().filter(|m| m.severity == Severity::Warning).count(),
    }
}

/// model.ts:67 `rootChildren`: files with messages (worst severity first,
/// then by path), then messages about the build itself.
pub fn root_children(messages: &[BuildMessage]) -> Vec<BuildNode> {
    let mut by_file: BTreeMap<String, Vec<BuildMessage>> = BTreeMap::new();
    let mut general: Vec<BuildNode> = Vec::new();
    for (i, message) in messages.iter().enumerate() {
        if let Some(path) = &message.path {
            by_file.entry(path.display().to_string()).or_default().push(message.clone());
        } else {
            general.push(BuildNode::Message { key: format!("build:msg:{i}"), message: message.clone() });
        }
    }
    let mut files: Vec<BuildNode> = by_file
        .into_iter()
        .map(|(path, mut list)| {
            list.sort_by_key(|m| {
                (
                    m.range.as_ref().map(|r| r.start.line).unwrap_or(0),
                    m.range.as_ref().map(|r| r.start.col).unwrap_or(0),
                    rank(m.severity),
                )
            });
            BuildNode::File { key: format!("build:file:{path}"), path, messages: list }
        })
        .collect();
    files.sort_by(|a, b| {
        let worst = |node: &BuildNode| match node {
            BuildNode::File { messages, .. } => messages.iter().map(|m| rank(m.severity)).min().unwrap_or(0),
            _ => 0,
        };
        worst(a).cmp(&worst(b)).then_with(|| match (a, b) {
            (BuildNode::File { path: pa, .. }, BuildNode::File { path: pb, .. }) => pa.cmp(pb),
            _ => std::cmp::Ordering::Equal,
        })
    });
    files.extend(general);
    files
}

/// model.ts:95 `fileChildren`.
pub fn file_children(node: &BuildNode) -> Vec<BuildNode> {
    match node {
        BuildNode::File { key, messages, .. } => messages
            .iter()
            .enumerate()
            .map(|(i, message)| BuildNode::Message { key: format!("{key}\0{i}"), message: message.clone() })
            .collect(),
        _ => Vec::new(),
    }
}

/// model.ts:100 `formatDuration`: `450 ms`, `3 s 120 ms`, `1 m 5 s`
/// (IDEA's StringUtil.formatDuration).
pub fn format_duration(ms: f64) -> String {
    let total = ms.max(0.0).round() as u64;
    if total < 1000 {
        return format!("{total} ms");
    }
    let minutes = total / 60_000;
    let seconds = (total % 60_000) / 1000;
    let rest = total % 1000;
    if minutes > 0 {
        return if seconds > 0 { format!("{minutes} m {seconds} s") } else { format!("{minutes} m") };
    }
    if rest > 0 { format!("{seconds} s {rest} ms") } else { format!("{seconds} s") }
}

fn plural(n: u32, word: &str) -> String {
    if n == 1 { format!("{n} {word}") } else { format!("{n} {word}s") }
}

/// model.ts:113 `finishSummary`: the notification / root title text when
/// a build finishes.
pub fn finish_summary(success: bool, errors: u32, warnings: u32, duration_ms: f64) -> String {
    let duration = format_duration(duration_ms);
    if success {
        return if warnings > 0 {
            format!("Build completed successfully with {} in {duration}", plural(warnings, "warning"))
        } else {
            format!("Build completed successfully in {duration}")
        };
    }
    if errors == 0 {
        return "Build failed".to_string();
    }
    if warnings > 0 {
        format!("Build failed: {}, {}", plural(errors, "error"), plural(warnings, "warning"))
    } else {
        format!("Build failed: {}", plural(errors, "error"))
    }
}

/// model.ts:127 `messageFiles`: files that received build diagnostics
/// (to clear before the next build).
pub fn message_files(messages: &[BuildMessage]) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    for message in messages {
        if let (Some(path), Some(_)) = (&message.path, &message.range) {
            seen.insert(path.display().to_string());
        }
    }
    seen.into_iter().collect()
}

/// model.ts:132 `findNode`.
#[cfg(test)]
pub fn find_node(messages: &[BuildMessage], key: &str) -> Option<BuildNode> {
    for child in root_children(messages) {
        if child.key_value() == key {
            return Some(child.clone());
        }
        for leaf in file_children(&child) {
            if leaf.key_value() == key {
                return Some(leaf);
            }
        }
    }
    None
}

/// model.ts:144 `firstError`: the first error in tree order, selected
/// (and navigated to) when a build fails.
pub fn first_error(messages: &[BuildMessage]) -> Option<BuildNode> {
    for child in root_children(messages) {
        let leaves = match &child {
            BuildNode::File { .. } => file_children(&child),
            _ => vec![child.clone()],
        };
        for leaf in leaves {
            if let BuildNode::Message { message, .. } = &leaf
                && message.severity == Severity::Error
            {
                return Some(leaf);
            }
        }
    }
    None
}

impl BuildNode {
    /// The node's `key` field, whatever its kind.
    pub fn key_value(&self) -> &str {
        match self {
            BuildNode::Root { key, .. } => key,
            BuildNode::File { key, .. } => key,
            BuildNode::Message { key, .. } => key,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::IpcPath;

    fn message(path: Option<&str>, line: u32, severity: Severity) -> BuildMessage {
        BuildMessage {
            severity,
            text: "boom".into(),
            path: path.map(IpcPath::from),
            range: Some(ide_core::Range { start: ide_core::Pos { line, col: 0 }, end: ide_core::Pos { line, col: 3 } }),
            code: None,
        }
    }

    #[test]
    fn find_node_walks_files_and_leaves() {
        let messages = vec![message(Some("/a.rs"), 3, Severity::Error), message(None, 0, Severity::Warning)];
        assert!(matches!(find_node(&messages, "build:file:/a.rs"), Some(BuildNode::File { .. })));
        assert!(matches!(find_node(&messages, "build:msg:1"), Some(BuildNode::Message { .. })));
        assert!(find_node(&messages, "build:nope").is_none());
    }

    #[test]
    fn output_lines_drop_the_trailing_newline() {
        assert_eq!(output_lines("a\nb\n"), vec!["a", "b"]);
        assert_eq!(output_lines("a"), vec!["a"]);
        assert_eq!(output_lines(""), Vec::<&str>::new());
    }

    #[test]
    fn append_output_strips_carriage_returns_and_caps() {
        let mut lines = Vec::new();
        append_output(&mut lines, "a\r\n", LineKind::Out, None);
        assert_eq!(lines, vec![ConsoleLine { text: "a".into(), kind: LineKind::Out, cwd: None }]);
        for i in 0..MAX_CONSOLE_LINES + 5 {
            append_output(&mut lines, &format!("{i}\n"), LineKind::Out, Some("/proj"));
        }
        assert_eq!(lines.len(), MAX_CONSOLE_LINES);
        assert_eq!(lines[0].text, "5");
        assert_eq!(lines[0].cwd.as_deref(), Some("/proj"));
    }

    #[test]
    fn root_counts_errors_and_warnings() {
        let messages = vec![
            message(None, 0, Severity::Error),
            message(None, 0, Severity::Warning),
            message(None, 0, Severity::Warning),
        ];
        let BuildNode::Root { errors, warnings, .. } = root_node("Build", BuildStatus::Failed, &messages) else {
            panic!()
        };
        assert_eq!(errors, 1);
        assert_eq!(warnings, 2);
    }

    #[test]
    fn children_group_files_worst_first_then_general() {
        let messages = vec![
            message(Some("/b.rs"), 2, Severity::Error),
            message(Some("/b.rs"), 1, Severity::Warning),
            message(Some("/a.rs"), 0, Severity::Hint),
            message(None, 0, Severity::Error),
        ];
        let children = root_children(&messages);
        assert_eq!(children.len(), 3);
        assert!(
            matches!(&children[0], BuildNode::File { path, messages, .. } if path == "/b.rs" && messages.len() == 2)
        );
        assert!(matches!(&children[1], BuildNode::File { path, .. } if path == "/a.rs"));
        assert!(matches!(&children[2], BuildNode::Message { .. }));
        // The file's messages sort by line.
        let BuildNode::File { messages, .. } = &children[0] else { panic!() };
        assert_eq!(messages[0].range.as_ref().unwrap().start.line, 1);
    }

    #[test]
    fn file_children_keys_carry_the_index() {
        let messages = vec![message(Some("/a.rs"), 0, Severity::Error)];
        let node = BuildNode::File { key: "build:file:/a.rs".into(), path: "/a.rs".into(), messages };
        let children = file_children(&node);
        assert_eq!(children.len(), 1);
        assert_eq!(children[0].key_value(), "build:file:/a.rs\u{0}0");
    }

    #[test]
    fn durations_match_idea() {
        assert_eq!(format_duration(450.4), "450 ms");
        assert_eq!(format_duration(999.6), "1 s");
        assert_eq!(format_duration(3120.0), "3 s 120 ms");
        assert_eq!(format_duration(65_000.0), "1 m 5 s");
        assert_eq!(format_duration(120_000.0), "2 m");
    }

    #[test]
    fn finish_summaries_are_sentenced() {
        assert_eq!(finish_summary(true, 0, 0, 1200.0), "Build completed successfully in 1 s 200 ms");
        assert_eq!(finish_summary(true, 0, 2, 50.0), "Build completed successfully with 2 warnings in 50 ms");
        assert_eq!(finish_summary(false, 0, 3, 0.0), "Build failed");
        assert_eq!(finish_summary(false, 2, 1, 0.0), "Build failed: 2 errors, 1 warning");
        assert_eq!(finish_summary(false, 1, 0, 0.0), "Build failed: 1 error");
    }

    #[test]
    fn files_with_ranges_only_are_cleared_next_time() {
        let messages = vec![
            message(Some("/a.rs"), 0, Severity::Error),
            BuildMessage {
                severity: Severity::Error,
                text: "no range".into(),
                path: Some(IpcPath::from("/b.rs")),
                range: None,
                code: None,
            },
        ];
        assert_eq!(message_files(&messages), vec!["/a.rs".to_string()]);
    }

    #[test]
    fn first_error_is_in_tree_order() {
        let messages = vec![message(Some("/b.rs"), 0, Severity::Warning), message(Some("/a.rs"), 0, Severity::Error)];
        let Some(BuildNode::Message { key, .. }) = first_error(&messages) else { panic!() };
        assert!(key.starts_with("build:file:/a.rs"), "the error wins over the warning");
    }
}
