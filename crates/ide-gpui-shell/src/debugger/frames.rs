//! Frames-list selection shape and Smart Step Into's target list.
//! React reference: src/features/debugger/frames.ts (the frame rows the
//! FramesPane paints, `groupFrames`:22) and src/features/debugger/editor/
//! smartStep.ts (`targetsOnLine`:82, `calleeName`:45); the frames view
//! itself is pane.rs's.
//!
//! Grouping rows (`FrameItem`) live in variables.rs, the S3 lane that owns
//! the tree under the frames list; this chunk owns what surrounds it: the
//! visible-frame id list keyboard navigation walks, and the step-in target
//! list shaping the chooser/inline popup renders.

use super::session::{DebugSession, FrameRow};
use ide_dap::StepInTarget;
use std::path::Path;

/// The ids the frames view actually shows after library-frame collapsing
/// (FramesPane's `onKeyDown`, DebugToolWindow.tsx:554-563): hidden runs are
/// not rows, arrow keys never land inside one.
pub fn visible_frame_ids(session: &DebugSession, root: Option<&Path>, show_all: bool) -> Vec<i64> {
    if show_all {
        return session.frames.iter().map(|f| f.id).collect();
    }
    let mut out: Vec<i64> = Vec::new();
    let selected = session.selected_frame_id;
    for (i, frame) in session.frames.iter().enumerate() {
        let pinned = i == 0 || Some(frame.id) == selected;
        if pinned || !frame_library(frame, root) {
            out.push(frame.id);
        }
    }
    out
}

/// Frames.ts `isLibraryFrame`:6 minus the marker roots variables.rs's
/// `is_library_frame` already ports — here only what `FrameRow` keeps: the
/// presentation hint and a path outside the project root. A frame without
/// a path is library (TS collapses it unless pinned).
fn frame_library(frame: &FrameRow, root: Option<&Path>) -> bool {
    if frame.subtle {
        return true;
    }
    let Some(path) = frame.path.as_ref() else { return true };
    match root {
        Some(root) => !path.starts_with(root) && path != root,
        None => false,
    }
}

/// The callee name of a step-in target label, smartStep.ts `calleeName`:45:
/// `a.b.parse(str(i))` → `parse`; `None` when the head is not a plain
/// identifier (operators, `<lambda>`, ...).
pub fn callee_name(label: &str) -> Option<String> {
    let head = label.split('(').next().unwrap_or(label).trim();
    let name = head.split(['.', ':', '#', ' ', '\t']).next_back().unwrap_or("");
    let ident = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let mut chars = name.chars();
    let ok = match chars.next() {
        Some(first) => (first.is_alphabetic() || first == '_' || first == '$') && chars.all(ident),
        None => false,
    };
    ok.then(|| name.to_string())
}

/// The char before `at` in `text` continues an identifier: a match there is
/// part of a longer name, not a call boundary (smartStep.ts
/// `isCallBoundary`:55).
fn call_boundary(text: &str, at: usize) -> bool {
    text[..at].chars().next_back().is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '$'))
}

/// Whether `name(` occurs in `line_text` as a real call (smartStep.ts
/// `callPattern`:58).
fn line_calls(text: &str, name: &str) -> bool {
    let mut rest = text;
    while let Some(at) = rest.find(name) {
        let after = &rest[at + name.len()..];
        let skipped = after.chars().take_while(|c| c.is_whitespace()).map(|c| c.len_utf8()).sum::<usize>();
        if after[skipped..].starts_with('(') && call_boundary(rest, at) {
            return true;
        }
        rest = &rest[at + 1..];
    }
    false
}

/// Targets that belong to the paused line, smartStep.ts `targetsOnLine`:82:
/// positioned targets keep only their line's; unpositioned ones (debugpy
/// lists every call left in the function) only when their callee appears on
/// the line; unchanged when nothing would remain.
pub fn targets_on_line(line_text: &str, line: u32, targets: &[StepInTarget]) -> Vec<StepInTarget> {
    let kept: Vec<StepInTarget> = targets
        .iter()
        .filter(|t| match t.line {
            Some(l) => l == line,
            None if t.column.is_some() => true,
            None => match callee_name(&t.label) {
                Some(name) => line_calls(line_text, &name),
                None => true,
            },
        })
        .cloned()
        .collect();
    if kept.is_empty() { targets.to_vec() } else { kept }
}

/// Smart Step Into's decision, `smartStepInto`'s shape (actions.ts:249-265):
/// `Single(target)` steps (or plain-steps) without a chooser; `Choose`
/// needs the picker popup. The adapter-without-supports path is the
/// caller's: it plain-steps before asking.
pub enum SmartStep {
    /// One target: step into it. `None` = plain step into.
    Single(Option<i64>),
    /// More than one target on the line: the chooser picks.
    Choose(Vec<StepInTarget>),
}

pub fn smart_step(targets: &[StepInTarget]) -> SmartStep {
    match targets.len() {
        0 => SmartStep::Single(None),
        1 => SmartStep::Single(Some(targets[0].id)),
        _ => SmartStep::Choose(targets.to_vec()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::debugger::session::{SessionState, frame_row};
    use ide_core::DebugSessionId;
    use ide_dap::StackFrame;

    fn frame(id: i64, path: Option<&str>, subtle: bool) -> FrameRow {
        frame_row(&StackFrame {
            id,
            name: format!("f{id}"),
            path: path.map(|p| ide_core::IpcPath(Path::new(p).to_path_buf())),
            line: 3,
            column: 0,
            presentation_hint: subtle.then(|| "subtle".to_string()),
            instruction_pointer_reference: None,
            source_url: None,
            missing_source: None,
            module: None,
            decompiled: false,
        })
    }

    fn session_with(frames: Vec<FrameRow>, selected: Option<i64>) -> DebugSession {
        DebugSession {
            frames,
            selected_frame_id: selected,
            state: SessionState::Paused { thread: 1, reason: "breakpoint".into() },
            ..DebugSession::starting(DebugSessionId(1))
        }
    }

    #[test]
    fn visible_ids_skip_collapsed_library_runs() {
        let session = session_with(
            vec![
                frame(1, Some("/p/src/a.rs"), false),
                frame(2, Some("/p/.cargo/registry/x.rs"), true),
                frame(3, Some("/p/.cargo/registry/y.rs"), true),
                frame(4, Some("/p/src/b.rs"), false),
                frame(5, None, false),
            ],
            None,
        );
        let ids = visible_frame_ids(&session, Some(Path::new("/p")), false);
        assert_eq!(ids, vec![1, 4], "the hidden run and the path-less frame never land in the walk");
        assert_eq!(
            visible_frame_ids(&session, None, false),
            vec![1, 4],
            "no root: hints and path-less frames still collapse"
        );
        assert_eq!(visible_frame_ids(&session, Some(Path::new("/p")), true), vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn the_selected_frame_stays_visible_inside_a_run() {
        let session = session_with(
            vec![frame(1, Some("/p/src/a.rs"), false), frame(2, Some("/p/.cargo/registry/x.rs"), true)],
            Some(2),
        );
        assert_eq!(visible_frame_ids(&session, Some(Path::new("/p")), false), vec![1, 2]);
    }

    #[test]
    fn callee_names_take_the_last_segment_of_the_head() {
        assert_eq!(callee_name("a.b.parse(str(i))").as_deref(), Some("parse"));
        assert_eq!(callee_name("wrap [closure]"), None, "brackets are not identifier characters");
        assert_eq!(callee_name("<lambda>"), None);
    }

    #[test]
    fn targets_on_line_keeps_the_paused_line_only() {
        let t = |id: i64, line: Option<u32>, column: Option<u32>, label: &str| StepInTarget {
            id,
            label: label.into(),
            line,
            column,
            end_column: None,
        };
        let targets = vec![
            t(1, Some(9), Some(2), "on()"),
            t(2, Some(4), Some(6), "off()"),
            t(3, None, None, "parse(items)"),
            t(4, None, None, "never(x)"),
        ];
        let kept = targets_on_line("let v = parse(items);", 9, &targets);
        assert_eq!(kept.iter().map(|t| t.id).collect::<Vec<_>>(), vec![1, 3]);
        // Unpositioned callees not on the line are dropped, unless nothing remains.
        assert_eq!(targets_on_line("nothing here", 9, &targets[3..4]).len(), 1, "kept unchanged");
    }

    #[test]
    fn smart_step_single_below_two_and_choose_above() {
        assert!(matches!(smart_step(&[]), SmartStep::Single(None)));
        let one = vec![StepInTarget { id: 7, label: "a()".into(), line: Some(1), column: None, end_column: None }];
        assert!(matches!(smart_step(&one), SmartStep::Single(Some(7))));
        assert!(matches!(smart_step(&[one[0].clone(), one[0].clone()]), SmartStep::Choose(_)));
    }
}
