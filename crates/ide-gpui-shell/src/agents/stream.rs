//! The conversation stream (wave 6b B3): the row model
//! (conversationRows.ts port, GPUI-free, unit-testable) plus the entry
//! fold (store.ts:666-680 `applyEntryEvent` over model.ts:197-237
//! `upsertEntry`/`appendEntry`), work summaries (timeline.ts:23-95
//! `summarizeWork`/`workParts`) and the question-form answer payload
//! (QuestionForm.tsx:425-439), with a thin render over all of it.
//!
//! Host ops (ide-host ops/agent.rs): `agent_entries` :468 (the initial
//! conversation) and `agent_answer_question` :553 (the needsInput form's
//! answer, QuestionForm.tsx:425). Both hop through `ipc::host(cx).runtime`
//! — the B9 lesson (ops/mod.rs:160: awaiting host ops on GPUI's executor
//! panics with "no reactor running"), the agents/list.rs fetch() shape.
//!
//! Ruling 3: rendering gates ride `agent_import_session` (ops/agent.rs:487)
//! with canned fixture sessions; `agent_send_prompt` defers.

use super::composer::{
    self, AgentContext, Completion, ComposerDraft, ContextSourceInputs, SendPath, apply_completion, completion_at,
    context_sources, fenced, match_commands, match_context_sources, mention_of, utf16_to_byte,
};
use super::composer_images;
use super::home::PickerFamily;
use super::model::subagent_key;
use super::pickers::{next_auto_memory_override, next_mcp_overrides, next_skill_overrides};
use super::session::SessionInput;
use crate::theme::IslandsTheme;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{
    AnyElement, ExternalPaths, KeyDownEvent, MouseDownEvent, ScrollHandle, SharedString, prelude::FluentBuilder,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, ImageSource, InteractiveElement,
    IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Task, Window, div, img, px,
};
use ide_agent::{AgentEntry, AgentEvent, AgentImage, AgentMemoryOverrides, AgentSkillMode, AgentTask, AgentToolStatus};
use ide_core::settings::AutoMemoryMode;
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// `isProcessEntry`, conversationRows.ts:24: reasoning and tool calls fold
/// together; direct `!` shell commands keep their own row (`shell-` ids).
pub fn is_process_entry(entry: &AgentEntry) -> bool {
    match entry {
        AgentEntry::Thought { .. } => true,
        AgentEntry::Tool { id, .. } => !id.starts_with("shell-"),
        _ => false,
    }
}

/// `liveTool`, conversationRows.ts:16: a tool call still working.
pub fn live_tool(entry: &AgentEntry) -> bool {
    match entry {
        AgentEntry::Tool { id, status, .. } => {
            matches!(status, AgentToolStatus::Running | AgentToolStatus::Pending) && !id.starts_with("shell-")
        }
        _ => false,
    }
}

/// `IndexedEntry`, conversationRows.ts:6.
#[derive(Clone, Debug)]
pub struct IndexedEntry {
    pub index: usize,
    pub entry: AgentEntry,
}

/// `ConversationRow`, conversationRows.ts:9: an entry, or a run of
/// reasoning/tool calls folded together.
#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum ConversationRow {
    Entry { index: usize, entry: AgentEntry },
    Process { index: usize, entries: Vec<IndexedEntry> },
}

impl ConversationRow {
    /// The row's anchor index, its first entry's (conversationRows.ts:10).
    pub fn index(&self) -> usize {
        match self {
            ConversationRow::Entry { index, .. } | ConversationRow::Process { index, .. } => *index,
        }
    }

    /// `rowEntries`, conversationRows.ts:52: the entries a row paints.
    pub fn entries(&self) -> Vec<&AgentEntry> {
        match self {
            ConversationRow::Entry { entry, .. } => vec![entry],
            ConversationRow::Process { entries, .. } => entries.iter().map(|i| &i.entry).collect(),
        }
    }
}

/// `conversationRows`, conversationRows.ts:31: a run of process entries
/// becomes one folded row (a lone run member stays an entry row).
pub fn conversation_rows(entries: &[AgentEntry], from: usize, group: bool) -> Vec<ConversationRow> {
    if from >= entries.len() {
        return Vec::new();
    }
    if !group {
        return entries[from..]
            .iter()
            .enumerate()
            .map(|(i, entry)| ConversationRow::Entry { index: from + i, entry: entry.clone() })
            .collect();
    }
    let mut rows: Vec<ConversationRow> = Vec::new();
    let mut run: Vec<IndexedEntry> = Vec::new();
    fn flush(run: &mut Vec<IndexedEntry>, rows: &mut Vec<ConversationRow>) {
        match run.len() {
            0 => {}
            1 => {
                let IndexedEntry { index, entry } = run.pop().unwrap();
                rows.push(ConversationRow::Entry { index, entry });
            }
            _ => {
                let index = run[0].index;
                let taken = std::mem::take(run);
                rows.push(ConversationRow::Process { index, entries: taken });
            }
        }
    }
    for (i, entry) in entries[from..].iter().enumerate() {
        if is_process_entry(entry) {
            run.push(IndexedEntry { index: from + i, entry: entry.clone() });
        } else {
            flush(&mut run, &mut rows);
            rows.push(ConversationRow::Entry { index: from + i, entry: entry.clone() });
        }
    }
    flush(&mut run, &mut rows);
    rows
}

/// `ENTRY_BATCH`, Stream.tsx:251: entries painted per batch.
pub const ENTRY_BATCH: usize = 40;

/// `historyStart`, Stream.tsx:295: the first entry index painted for a tail
/// cap, keeping a leading process run intact.
pub fn history_start(entries: &[AgentEntry], shown: usize) -> usize {
    let mut start = entries.len().saturating_sub(shown);
    while start > 0 && is_process_entry(&entries[start]) && is_process_entry(&entries[start - 1]) {
        start -= 1;
    }
    start
}

/// `WorkSummary`, timeline.ts:10, filled by `summarizeWork` (timeline.ts:23).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkSummary {
    pub thoughts: u32,
    pub read: u32,
    pub search: u32,
    pub edited: u32,
    pub run: u32,
    pub fetch: u32,
    pub other: u32,
    pub added: u32,
    pub removed: u32,
    pub subagents: u32,
}

/// `countTool`, timeline.ts:46: the per-tool-kind arm of `summarizeWork`.
/// `edited` dedupes by path (timeline.ts:41 `edited.add`).
fn count_tool(summary: &mut WorkSummary, entry: &AgentEntry, edited: &mut Vec<String>) {
    let AgentEntry::Tool { kind, diffs, locations, .. } = entry else { return };
    for d in diffs {
        let path = d.path.to_string_lossy().to_string();
        if !edited.contains(&path) {
            edited.push(path);
        }
        summary.added += d.added;
        summary.removed += d.removed;
    }
    match kind.as_str() {
        "read" => summary.read += 1,
        "search" => summary.search += 1,
        "execute" => summary.run += 1,
        "fetch" => summary.fetch += 1,
        "edit" | "delete" | "move" => {
            if diffs.is_empty() {
                for l in locations {
                    let path = l.to_string_lossy().to_string();
                    if !edited.contains(&path) {
                        edited.push(path);
                    }
                }
            }
        }
        "think" => {}
        _ => summary.other += 1,
    }
}

/// `summarizeWork`, timeline.ts:23.
pub fn summarize_work<'a>(entries: impl IntoIterator<Item = &'a AgentEntry>) -> WorkSummary {
    let mut s = WorkSummary::default();
    let mut edited: Vec<String> = Vec::new();
    for e in entries {
        match e {
            AgentEntry::Thought { .. } => s.thoughts += 1,
            AgentEntry::Subagent { .. } => s.subagents += 1,
            AgentEntry::Tool { .. } => count_tool(&mut s, e, &mut edited),
            _ => {}
        }
    }
    s.edited = edited.len() as u32;
    s
}

/// `workParts`, timeline.ts:81: the summary line parts, most telling first.
/// The strings are the TS catalog keys; counts ride `{count}`.
pub fn work_parts(s: &WorkSummary) -> Vec<(&'static str, u32)> {
    let all = [
        ("Edited 1 file", "Edited {count} files", s.edited),
        ("Ran 1 command", "Ran {count} commands", s.run),
        ("Read 1 file", "Read {count} files", s.read),
        ("Searched once", "Searched {count} times", s.search),
        ("Fetched 1 page", "Fetched {count} pages", s.fetch),
        ("1 subagent", "{count} subagents", s.subagents),
        ("1 other tool call", "{count} other tool calls", s.other),
    ];
    all.into_iter()
        .filter(|&(_, _, n)| n > 0)
        .map(|(one, many, count)| (if count == 1 { one } else { many }, count))
        .collect()
}

/// `workSummaryText`, ProcessRows.tsx:9-21: the top 2 clauses, capped so
/// the summary stays scannable; the rest folds into the "other actions"
/// clause. The strings are the TS catalog keys; counts ride `{count}`.
pub fn work_summary_keys(s: &WorkSummary) -> Vec<(&'static str, u32)> {
    let all = work_parts(s);
    if all.len() > 2 {
        let rest: u32 = all[2..].iter().map(|&(_, n)| n).sum();
        let mut top: Vec<(&'static str, u32)> = all[..2].to_vec();
        top.push((if rest == 1 { "1 other action" } else { "{count} other actions" }, rest));
        top
    } else {
        all
    }
}

/// `formatDuration`, conversation.ts:173-180: `12ms`, `3s`, `2m 05s`,
/// `1h 05m`.
pub fn format_duration(ms: f64) -> String {
    if ms < 1000.0 {
        return format!("{}ms", ms.max(0.0).round() as i64);
    }
    let s = (ms / 1000.0).floor() as u64;
    if s < 60 {
        return format!("{s}s");
    }
    let m = s / 60;
    if m < 60 {
        return format!("{m}m {:02}s", s % 60);
    }
    format!("{}h {:02}m", m / 60, m % 60)
}

/// `runDuration`, timeline.ts:126-140: earliest tool/thought start to latest
/// tool end, in ms; `None` when the run never finished or has no timestamps.
pub fn run_duration(entries: &[IndexedEntry]) -> Option<f64> {
    let mut min_start: Option<f64> = None;
    let mut max_end: Option<f64> = None;
    for item in entries {
        match &item.entry {
            AgentEntry::Tool { started_ms, ended_ms, .. } => {
                if let Some(start) = started_ms
                    && min_start.is_none_or(|m| *start < m)
                {
                    min_start = Some(*start);
                }
                if let Some(end) = ended_ms
                    && max_end.is_none_or(|m| *end > m)
                {
                    max_end = Some(*end);
                }
            }
            AgentEntry::Thought { started_ms, .. } => {
                if let Some(start) = started_ms
                    && min_start.is_none_or(|m| *start < m)
                {
                    min_start = Some(*start);
                }
            }
            _ => {}
        }
    }
    match (min_start, max_end) {
        (Some(min), Some(max)) if max >= min => Some(max - min),
        _ => None,
    }
}

/// `runPlans`, Stream.tsx:873-897: the latest plan before each process run
/// within one turn, as a `{done, total}` pair (completed items over all).
/// A new user message (not steered) flushes the turn.
pub fn run_plan_steps(rows: &[ConversationRow]) -> Vec<(usize, (u32, u32))> {
    let mut out: Vec<(usize, (u32, u32))> = Vec::new();
    let mut latest: Option<(u32, u32)> = None;
    let mut pending: Vec<usize> = Vec::new();
    fn flush(latest: &mut Option<(u32, u32)>, pending: &mut Vec<usize>, out: &mut Vec<(usize, (u32, u32))>) {
        if let Some(plan) = *latest {
            for &idx in pending.iter() {
                out.push((idx, plan));
            }
        }
        *latest = None;
        pending.clear();
    }
    for row in rows {
        match row {
            ConversationRow::Entry { entry, .. } => match entry {
                AgentEntry::User { steered, .. } if !steered => flush(&mut latest, &mut pending, &mut out),
                AgentEntry::Plan { items } if !items.is_empty() => {
                    let done = items.iter().filter(|i| i.status == "completed").count() as u32;
                    latest = Some((done, items.len() as u32));
                }
                _ => {}
            },
            ConversationRow::Process { index, .. } => pending.push(*index),
        }
    }
    flush(&mut latest, &mut pending, &mut out);
    out
}

/// `grown`, model.ts:210: `shown` with `text` (which follows its first `from`
/// UTF-16 units) added; `None` when `shown` is too short to take it.
fn grown(shown: &str, from: u32, text: &str) -> Option<String> {
    let from = from as usize;
    if shown.len() < from {
        return None;
    }
    if shown.len() >= from + text.len() {
        return Some(shown.to_owned());
    }
    Some(format!("{}{}", shown, &text[shown.len() - from..]))
}

/// `upsertEntry`, model.ts:197: false when the index jumps past the end
/// (the conversation must be loaded again).
pub fn upsert_entry(entries: &mut Vec<AgentEntry>, index: usize, entry: AgentEntry) -> bool {
    if index > entries.len() {
        return false;
    }
    if index == entries.len() {
        entries.push(entry);
    } else {
        entries[index] = entry;
    }
    true
}

/// `applyEntryEvent`, store.ts:666 (over model.ts:216 `appendEntry`):
/// the Entry/Append/ToolOutput fold. Returns false when the copy cannot
/// take the event (a gap) and the conversation must be loaded again.
pub fn apply_entry_event(entries: &mut Vec<AgentEntry>, event: &AgentEvent) -> bool {
    match event {
        AgentEvent::Append { index, from, text, .. } | AgentEvent::ToolOutput { index, from, text, .. } => {
            let index = *index as usize;
            match entries.get_mut(index) {
                Some(AgentEntry::Tool { output, .. }) => {
                    let current = output.clone().unwrap_or_default();
                    match grown(&current, *from, text) {
                        Some(next) if next != current => {
                            *output = Some(next);
                            true
                        }
                        None => false,
                        Some(_) => true,
                    }
                }
                Some(AgentEntry::Agent { text: shown }) => match grown(shown, *from, text) {
                    Some(next) if next != *shown => {
                        *shown = next;
                        true
                    }
                    None => false,
                    Some(_) => true,
                },
                Some(AgentEntry::Thought { text: shown, .. }) => match grown(shown, *from, text) {
                    Some(next) if next != *shown => {
                        *shown = next;
                        true
                    }
                    None => false,
                    Some(_) => true,
                },
                _ => false,
            }
        }
        AgentEvent::Entry { index, entry, .. } => {
            let index = *index as usize;
            // Sent before the loaded copy was read: that copy already holds
            // more of the message (store.ts:672-679).
            if let (Some(AgentEntry::Agent { text: have, .. }), AgentEntry::Agent { text, .. }) =
                (entries.get(index), entry)
                && have.len() > text.len()
                && have.starts_with(text.as_str())
            {
                return true;
            }
            if let (Some(AgentEntry::Thought { text: have, .. }), AgentEntry::Thought { text, .. }) =
                (entries.get(index), entry)
                && have.len() > text.len()
                && have.starts_with(text.as_str())
            {
                return true;
            }
            upsert_entry(entries, index, entry.clone())
        }
        AgentEvent::Truncated { length, .. } => {
            entries.truncate(*length as usize);
            true
        }
        _ => false,
    }
}

/// The answers a question form submits (QuestionForm.tsx:432-439): a JSON
/// object of question (answer_key, else the question text) to its picked
/// options. `None` cannot submit (an empty pick, QuestionForm.tsx:325).
pub fn question_answer(questions: &[ide_agent::AgentQuestion], picked: &[Vec<String>]) -> Option<String> {
    if questions.len() != picked.len() {
        return None;
    }
    let mut map = serde_json::Map::new();
    for (q, chosen) in questions.iter().zip(picked) {
        if chosen.is_empty() {
            return None;
        }
        let key = q.answer_key.clone().unwrap_or_else(|| q.question.clone());
        map.insert(key, serde_json::Value::Array(chosen.iter().map(|c| c.as_str().into()).collect()));
    }
    serde_json::to_string(&serde_json::Value::Object(map)).ok()
}

/// `thoughtPreview`, toolEntries.tsx:29: the first non-blank line without
/// its Markdown emphasis: what a folded thought was about.
pub fn thought_preview(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let trimmed = line.trim();
    let stripped = trimmed.strip_prefix("# ").or_else(|| trimmed.strip_prefix("#"));
    let stripped = stripped.or_else(|| trimmed.strip_prefix("- ")).or_else(|| trimmed.strip_prefix("* "));
    let mut out = String::new();
    for ch in stripped.unwrap_or(trimmed).chars() {
        if matches!(ch, '*' | '_' | '`') {
            continue;
        }
        out.push(ch);
    }
    out.trim().to_owned()
}

/// One inline diff line (`InlineDiffOutput`, toolEntries.tsx:129-166): an
/// add, delete, hunk header or plain context row of a unified diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffLine {
    Context,
    Add,
    Delete,
    Hunk,
}

/// `looksLikeDiff`, toolEntries.tsx:130: hunk or file-header markers.
fn looks_like_diff(output: &str) -> bool {
    output.lines().any(|l| l.starts_with("@@ ") || l.starts_with("+++ ") || l.starts_with("--- "))
}

/// The class of one line of a unified diff (`isAdd`/`isDel`/`isHunk`,
/// toolEntries.tsx:137-139; `+++`/`---` stay context).
fn diff_line_kind(line: &str) -> DiffLine {
    if line.starts_with('+') && !line.starts_with("+++") {
        DiffLine::Add
    } else if line.starts_with('-') && !line.starts_with("---") {
        DiffLine::Delete
    } else if line.starts_with("@@ ") {
        DiffLine::Hunk
    } else {
        DiffLine::Context
    }
}

/// `findAll`, conversation.ts:192: case-insensitive match offsets.
pub fn find_all(text: &str, query: &str) -> Vec<usize> {
    if query.is_empty() {
        return Vec::new();
    }
    let hay = text.to_lowercase();
    let needle = query.to_lowercase();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(found) = hay[at..].find(&needle) {
        out.push(at + found);
        at += found + needle.len();
    }
    out
}

/// Every transcript match of `query`: entry text, tool title or output
/// (`findRanges`, conversation.ts:214, over the row entries instead of the
/// DOM). Each match is the row index carrying the text plus the hit offsets
/// within it.
pub fn transcript_find_matches(rows: &[ConversationRow], query: &str) -> Vec<(usize, Vec<usize>)> {
    if query.trim().is_empty() {
        return Vec::new();
    }
    let query = query.trim();
    let mut out = Vec::new();
    for row in rows {
        let mut hits: Vec<usize> = Vec::new();
        for entry in row.entries() {
            let texts: [&str; 3] = match entry {
                AgentEntry::User { text, .. } => [text.as_str(), "", ""],
                AgentEntry::Agent { text } => [text.as_str(), "", ""],
                AgentEntry::Thought { text, .. } => [text.as_str(), "", ""],
                AgentEntry::Tool { title, output, .. } => [title.as_str(), output.as_deref().unwrap_or(""), ""],
                AgentEntry::Error { message } => [message.as_str(), "", ""],
                _ => ["", "", ""],
            };
            for text in texts {
                if text.is_empty() {
                    continue;
                }
                hits.extend(find_all(text, query));
            }
        }
        if !hits.is_empty() {
            out.push((row.index(), hits));
        }
    }
    out
}

/// `userTurns`, Stream.tsx:916: one marker per non-steered user entry row,
/// numbered from 1 with an 80-char preview (whitespace folded).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnMarker {
    pub row_index: usize,
    pub turn_number: u32,
    pub preview: String,
}

/// The preview fold of `userTurns` (Stream.tsx:922): trim, squeeze runs of
/// whitespace to one space, cap at 80 chars with an ellipsis.
fn turn_preview(text: &str) -> String {
    let clean: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() > 80 {
        let cut: String = clean.chars().take(79).collect();
        format!("{cut}\u{2026}")
    } else {
        clean
    }
}

pub fn user_turns(rows: &[ConversationRow]) -> Vec<TurnMarker> {
    let mut out: Vec<TurnMarker> = Vec::new();
    for row in rows {
        if let ConversationRow::Entry { index, entry } = row
            && let AgentEntry::User { text, steered: false, .. } = entry
        {
            out.push(TurnMarker { row_index: *index, turn_number: out.len() as u32 + 1, preview: turn_preview(text) });
        }
    }
    out
}

/// The canned conversation (three rows: user, agent, thought), plus two
/// turns and an edit-tool output for the rail and find tests.
pub fn canned_session_entries() -> Vec<AgentEntry> {
    vec![
        AgentEntry::User {
            text: "Fix the failing test".to_owned(),
            attachments: Vec::new(),
            images: Vec::new(),
            sent_ms: None,
            done_ms: None,
            steered: false,
            recovery: None,
            retry_attempt: None,
            turn_summary: None,
        },
        AgentEntry::Agent { text: "Looking into it.".to_owned() },
        AgentEntry::Thought { text: "Reading the test file first.".to_owned(), started_ms: None },
    ]
}

/// The conversation store of one task: entries by subagent key
/// (`entriesKey`, model.ts:41 — this is B2's `subagent_key`), the entry
/// fold above, load state.
#[derive(Default)]
pub struct ConversationStore {
    conversations: BTreeMap<String, Vec<AgentEntry>>,
    load_error: BTreeMap<String, String>,
}

impl ConversationStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Seeds from `agent_entries` (loadEntries, store.ts:190).
    pub fn seed(&mut self, task: &str, subagent: Option<&str>, entries: Vec<AgentEntry>) {
        let key = subagent_key(task, subagent);
        self.conversations.insert(key.clone(), entries);
        self.load_error.remove(&key);
    }

    /// A failed `agent_entries` (loadEntries' catch, store.ts:198).
    pub fn seed_error(&mut self, task: &str, subagent: Option<&str>, error: String) {
        self.load_error.insert(subagent_key(task, subagent), error);
    }

    pub fn entries(&self, task: &str, subagent: Option<&str>) -> Option<&[AgentEntry]> {
        self.conversations.get(&subagent_key(task, subagent)).map(|v| v.as_slice())
    }

    pub fn load_error(&self, task: &str, subagent: Option<&str>) -> Option<&str> {
        self.load_error.get(&subagent_key(task, subagent)).map(|s| s.as_str())
    }

    /// The live-event fold (onEntryEvent, store.ts:681): only conversations
    /// already loaded take events; a false fold means reload. Returns
    /// `Some(false)` when the caller must refetch, `None` when nothing is
    /// loaded for that conversation yet (the tab fetches on open).
    pub fn apply(&mut self, task: &str, subagent: Option<&str>, event: &AgentEvent) -> Option<bool> {
        let key = subagent_key(task, subagent);
        let entries = self.conversations.get_mut(&key)?;
        Some(apply_entry_event(entries, event))
    }
}

/// What the stream tells the shell: a row asked for the diff of a changed
/// file (the ChangesTab row click — changes.rs owns the surface, rhino
/// wires the shell diff/ open).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamEvent {
    OpenDiff {
        task: String,
        path: String,
    },
    /// The composer's Changes entry (AgentsView's session toolbar): the
    /// shell opens the task's `agent-changes` tab.
    OpenChanges {
        task: String,
    },
}

impl EventEmitter<StreamEvent> for SessionStream {}

/// The events the host streams to the stream's Channel, queued from the
/// host runtime and drained on the UI side (list.rs's EventQueue shape).
#[derive(Default)]
pub struct EventQueue {
    events: Mutex<Vec<AgentEvent>>,
}

impl EventQueue {
    pub fn push(&self, event: AgentEvent) {
        self.events.lock().unwrap().push(event);
    }

    pub fn take(&self) -> Vec<AgentEvent> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }
}

/// The conversation stream pane: rows over [`ConversationStore`], thin
/// render + host-op hops through the host runtime (the fetch() shape of
/// agents/list.rs).
pub struct SessionStream {
    theme: IslandsTheme,
    input: SessionInput,
    store: ConversationStore,
    /// The composer draft (SessionComposer's `text`, Composer.tsx:360);
    /// pure state, the send decision rides `composer::send_path`.
    draft: ComposerDraft,
    /// The composer input element (the kit's InputState, the reference's
    /// CodeMirror field).
    composer: Entity<InputState>,
    /// The strip's preview (ImageStrip.tsx:13 `open`): the attachment
    /// index shown full-size, `None` closed.
    preview: Option<usize>,
    /// The context-usage chip's snapshot (ContextMeter's report state),
    /// fetched through `agent_context_usage`.
    usage: Option<(u32, u32)>,
    /// The meter's popover (ContextMeter.tsx:137's Popup): the fetched
    /// breakdown report and its anchor; open while `Some`.
    usage_report: Option<ide_agent::AgentContextUsage>,
    usage_popover_at: Option<gpui_kit::Point<gpui_kit::Pixels>>,
    _usage: Option<Task<()>>,
    /// The tail cap (`shown`, Stream.tsx:338).
    shown: usize,
    /// The live `!` command request ids (store.ts:1889 `shellRuns`): Stop
    /// cancels them before the turn (store.ts:1924).
    shell_requests: Vec<ide_core::RequestId>,
    queue: Arc<EventQueue>,
    loading: bool,
    /// A drained fold hit a gap: `fetch` must run again (store.ts:693).
    refetch_needed: bool,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    /// The FindBar's state (FindBar.tsx): open query, the matches over the
    /// painted rows (row index, hit offsets), the stepped-to match.
    find_open: bool,
    find_input: Entity<InputState>,
    find_current: usize,
    /// The TurnRail's active row (Stream.tsx:930 `activeTurnRow`); the
    /// last turn while unset.
    active_turn_row: Option<usize>,
    /// The BackgroundTasks strip's expanded state (SessionComposer.tsx
    /// :1020 `expanded`); grouped rows fold behind the chip.
    background_open: bool,
    _load: Option<Task<()>>,
    _drain: Option<Task<()>>,
    /// The open @/slash completion menu (Composer.tsx's list popup) and
    /// its anchor point.
    completion: Option<Entity<PopupMenu>>,
    completion_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// The open session picker (SessionComposer.tsx:903-937's Mcp /
    /// Skills / Memory pickers): its family, anchor point and the
    /// override write in flight.
    picker: Option<Entity<PopupMenu>>,
    picker_family: Option<PickerFamily>,
    picker_at: gpui_kit::Point<gpui_kit::Pixels>,
    _pickers: Option<Task<()>>,
    /// The Add Context menu (Composer.tsx:2010-2022: the + button's menu
    /// holding the session picker rows).
    add_menu: Option<Entity<PopupMenu>>,
    add_menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// The task record mirror (SessionComposer's `task`): the latest
    /// `agent_set_*_overrides` result.
    task: Option<Box<AgentTask>>,
}

/// Convenience constructor, `agents_pane`'s shape; the editor-kind
/// registration is rhino's main.rs hunk.
pub fn session_stream(input: SessionInput, window: &mut Window, cx: &mut App) -> Entity<SessionStream> {
    cx.new(|cx| SessionStream::new(input, window, cx))
}

async fn load_entries(host: Arc<Host>, task: String) -> ide_core::IdeResult<Vec<AgentEntry>> {
    ide_host::ops::agent::agent_entries(&host, WindowRegistry::MAIN, task, None).await
}

/// The session picker families' catalog (home.rs's PickerCatalog shape):
/// the three lists the pickers resolve against.
struct PickerCatalog {
    mcp_servers: Vec<ide_agent::McpServer>,
    mcp_sources: Vec<ide_agent::McpExternalSource>,
    ide_mcp_enabled: bool,
    skills: Vec<ide_agent::AgentSkillState>,
    memory: ide_agent::AgentMemoryCatalog,
}

/// The catalog load (home.rs load_picker_catalog's host-op hop):
/// `agent_mcp_list`, `agent_skills_list`, `agent_memory_list`, plus the
/// IDE's own MCP switch.
async fn load_picker_catalog(
    host: Arc<Host>,
    _family: PickerFamily,
    _provider: String,
) -> ide_core::IdeResult<PickerCatalog> {
    let servers = ide_host::ops::agent::agent_mcp_list(&host, WindowRegistry::MAIN)?;
    let skills = ide_host::ops::agent::agent_skills_list(&host, WindowRegistry::MAIN).await?;
    let memory = ide_host::ops::agent::agent_memory_list(&host, WindowRegistry::MAIN).await?;
    let ide_mcp_enabled = ide_host::ops::project::settings_get(&host, WindowRegistry::MAIN).mcp_server.enabled;
    Ok(PickerCatalog { mcp_servers: servers, mcp_sources: Vec::new(), ide_mcp_enabled, skills, memory })
}

impl SessionStream {
    /// attachImages, Composer.tsx's images field append: pasted or
    /// dropped images join the draft and the composer keeps its text.
    pub fn attach_images(&mut self, images: Vec<AgentImage>, cx: &mut Context<Self>) {
        if images.is_empty() {
            return;
        }
        self.draft.images.extend(images);
        cx.notify();
    }

    /// The strip's remove (ImageStrip.tsx:43 `onRemove`): drop one
    /// attachment by position, as identical images can repeat and the
    /// position is the identity.
    pub fn remove_image(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.draft.images.len() {
            self.draft.images.remove(index);
            if self.preview == Some(index) {
                self.preview = None;
            }
            cx.notify();
        }
    }

    /// A paste over the composer input (Composer.tsx:4, the browser's
    /// paste event): the clipboard's image entry attaches when the
    /// payload has no text to insert. The vendored input only pastes
    /// text, so an image-carrying clipboard reaches this listener while
    /// the native paste path inserts nothing.
    pub fn handle_paste(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if !event.keystroke.modifiers.platform || event.keystroke.key != "v" {
            return;
        }
        let Some(clipboard) = cx.read_from_clipboard() else { return };
        if clipboard.text().is_some_and(|t| !t.is_empty()) {
            return;
        }
        let tx_image = i18n::text_catalogs(cx).tx("Image", &[]).to_owned();
        if let Some(image) = composer_images::image_from_clipboard(&clipboard, &tx_image) {
            self.attach_images(vec![image], cx);
            cx.stop_propagation();
        }
    }

    /// An OS file drop on the composer (Composer.tsx:1426's drag handler
    /// keeping out-of-project files as attachments): image files attach,
    /// the drop of anything else keeps its default behavior.
    pub fn handle_drop(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let images: Vec<AgentImage> =
            composer_images::image_paths_in(paths).iter().filter_map(|p| composer_images::image_from_path(p)).collect();
        self.attach_images(images, cx);
    }

    pub fn new(input: SessionInput, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The idle placeholder (SessionComposer.tsx:617's `!busy` arm);
        // the queued/steered variants land with S3's banners.
        let composer =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Reply to the agent", &[])));
        let find_input = cx
            .new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Find in conversation", &[])));
        let stream = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            input,
            store: ConversationStore::new(),
            draft: ComposerDraft::empty(),
            composer: composer.clone(),
            preview: None,
            usage: None,
            usage_report: None,
            usage_popover_at: None,
            _usage: None,
            shown: ENTRY_BATCH,
            shell_requests: Vec::new(),
            queue: Arc::default(),
            loading: true,
            refetch_needed: false,
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            find_open: false,
            find_input,
            find_current: 0,
            active_turn_row: None,
            _load: None,
            _drain: None,
            completion: None,
            completion_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            picker: None,
            picker_family: None,
            picker_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            _pickers: None,
            background_open: false,
            add_menu: None,
            add_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            task: None,
        };
        cx.subscribe_in(&composer, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                this.sync_draft(cx);
                this.sync_completion(window, cx);
            }
        })
        .detach();
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|pane, cx| {
            pane.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        stream
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn input(&self) -> &SessionInput {
        &self.input
    }

    pub fn store(&self) -> &ConversationStore {
        &self.store
    }

    pub fn store_mut(&mut self) -> &mut ConversationStore {
        &mut self.store
    }

    /// The events the host streams into, for the shell's subscribe bridge
    /// (the one Channel the subscription feeds).
    pub fn queue(&self) -> Arc<EventQueue> {
        self.queue.clone()
    }

    /// The rows to paint: conversation_rows over the tail
    /// (historyStart cap, Stream.tsx:339).
    pub fn rows(&self) -> Vec<ConversationRow> {
        match self.store.entries(&self.input.task, None) {
            Some(entries) => {
                let start = history_start(entries, self.shown);
                conversation_rows(entries, start, true)
            }
            None => Vec::new(),
        }
    }

    /// The painted-row count, the `expect_conversation_rows` verb's read.
    pub fn conversation_row_count(&self) -> usize {
        self.rows().len()
    }

    /// The verb path's load-settled marker (ruling 4): the canned seed
    /// stands in for a completed `agent_entries`, so the loading veil
    /// lifts without a host hop.
    pub fn set_loaded(&mut self) {
        self.loading = false;
    }

    /// Grows the tail cap by one batch (`loadEarlier`, Stream.tsx:388):
    /// keeping a process run intact can paint more than `shown`, so step
    /// past what is painted (`nextShownBatch`, Stream.tsx:307).
    pub fn show_earlier(&mut self) {
        if let Some(entries) = self.store.entries(&self.input.task, None) {
            let start = history_start(entries, self.shown);
            self.shown = (entries.len() - start).max(self.shown) + ENTRY_BATCH;
        }
    }

    /// `agents.findInConversation` (index.ts:320, openFind): opens the
    /// find bar and focuses its input.
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_open = true;
        self.find_input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    /// The find bar's current query (its input's value).
    pub fn find_query(&self, cx: &App) -> String {
        self.find_input.read(cx).value().to_string()
    }

    /// The matches of the current query over the painted rows
    /// (`transcript_find_matches`).
    pub fn find_matches(&self, cx: &App) -> Vec<(usize, Vec<usize>)> {
        transcript_find_matches(&self.rows(), &self.find_query(cx))
    }

    /// `step`, FindBar.tsx:86: Enter/Shift-Enter walk the matches, wrapping;
    /// each step reveals the match's row (revealRange's row-level port: the
    /// kit scroll reveals a child by index).
    pub fn find_step(&mut self, back: bool, cx: &mut Context<Self>) {
        let matches = self.find_matches(cx);
        if matches.is_empty() {
            return;
        }
        let next = if back {
            (self.find_current + matches.len() - 1) % matches.len()
        } else {
            (self.find_current + 1) % matches.len()
        };
        self.find_current = next.min(matches.len() - 1);
        self.reveal_row(matches[self.find_current].0, cx);
        cx.notify();
    }

    /// The find bar's close (FindBar.tsx:83 `close`): back to the stream.
    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_open = false;
        self.find_current = 0;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// `jumpToTurn`, Stream.tsx:958: scroll the row into view and mark it
    /// the active turn (the shell's rows are scroll children by order, so
    /// the painted position is the row's rank).
    fn reveal_row(&mut self, row_index: usize, _cx: &mut Context<Self>) {
        let rows = self.rows();
        if let Some(ix) = rows.iter().position(|r| r.index() == row_index) {
            self.scroll.scroll_to_top_of_item(ix);
            self.active_turn_row = Some(row_index);
        }
    }

    /// The find bar is open (the uitest verb's read).
    pub fn find_is_open(&self) -> bool {
        self.find_open
    }

    /// The current match label (`{index}/{count}`, FindBar.tsx:60): the
    /// 1-based current over the total, `0 results` when none.
    pub fn find_count_label(&self, cx: &App) -> String {
        let matches = self.find_matches(cx);
        if matches.is_empty() {
            return i18n::text_catalogs(cx).tx("0 results", &[]);
        }
        let index = self.find_current.min(matches.len() - 1);
        format!("{}/{}", index + 1, matches.len())
    }

    /// `fetch`, the list.rs shape: `agent_entries` on the host runtime, then
    /// the drain loop folding queued events into the store. A false fold
    /// refetches (`loadEntries`, store.ts:693).
    pub fn fetch(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = self.input.task.clone();
        self.loading = true;
        cx.notify();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(load_entries(host, task))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                pane.loading = false;
                match result {
                    Ok(entries) => pane.store.seed(&pane.input.task, None, entries),
                    Err(e) => pane.store.seed_error(&pane.input.task, None, e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
        self._drain = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
                // Drop-exit: a failed update means the pane entity is gone
                // (run/pane.rs:377's precedent), stop ticking instead of
                // polling a dead queue forever.
                let events = this.update(cx, |pane, _cx| pane.queue.take());
                let Ok(events) = events else { break };
                if events.is_empty() {
                    continue;
                }
                this.update(cx, |pane, cx| {
                    pane.apply_events(&events);
                    cx.notify();
                })
                .ok();
            }
        }));
    }

    /// Whether a drained fold hit a gap and `agent_entries` must run
    /// again (store.ts:693).
    pub fn needs_refetch(&self) -> bool {
        self.refetch_needed
    }

    /// Folds streamed events: only this task's conversation arms go to the
    /// store (Task/Attention/Removed are B2's store's); a false fold
    /// flags a refetch.
    fn apply_events(&mut self, events: &[AgentEvent]) {
        let mut refetch = false;
        for event in events {
            let task = match event {
                AgentEvent::Entry { task, .. }
                | AgentEvent::Append { task, .. }
                | AgentEvent::ToolOutput { task, .. }
                | AgentEvent::Truncated { task, .. } => task,
                _ => continue,
            };
            if *task != self.input.task {
                continue;
            }
            if self.store.apply(task, None, event) == Some(false) {
                refetch = true;
            }
        }
        if refetch {
            // A gap in the streamed copy: load the conversation again
            // (store.ts:693's `void loadEntries`).
            self.refetch_needed = true;
        }
    }

    /// Answers an open question through `agent_answer_question`
    /// (QuestionForm.tsx:425: `answerQuestion(task, entry.id, answer)`),
    /// on the host runtime. `answer` is the JSON object the form builds,
    /// or `None` to skip.
    pub fn answer_question(&mut self, question: String, answer: Option<String>, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = self.input.task.clone();
        runtime.spawn(async move {
            let _ =
                ide_host::ops::agent::agent_answer_question(&host, WindowRegistry::MAIN, task, question, answer).await;
        });
    }

    /// Sends a queued message now, interrupting the turn (store.ts:2264
    /// `sendQueuedNow`: SessionComposer.tsx:884's Send-now button).
    pub fn send_queued_now(&mut self, queued: String, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = self.input.task.clone();
        runtime.spawn(async move {
            let _ = ide_host::ops::agent::agent_send_queued_now(&host, WindowRegistry::MAIN, task, queued).await;
        });
    }

    /// Removes a queued message without sending it (store.ts:2263
    /// `removeQueued`: SessionComposer.tsx:886's Remove button).
    pub fn unqueue(&mut self, queued: String, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = self.input.task.clone();
        runtime.spawn(async move {
            let _ = ide_host::ops::agent::agent_unqueue(&host, WindowRegistry::MAIN, task, queued);
        });
    }

    /// `cancelTask`, store.ts:2442: `agent_cancel`, the Stop button of a
    /// running turn; `subagent` narrows it to that subagent's card
    /// (SessionEditor.tsx:227).
    pub fn cancel(&mut self, subagent: Option<String>, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = self.input.task.clone();
        runtime.spawn(async move {
            let _ = ide_host::ops::agent::agent_cancel(&host, WindowRegistry::MAIN, task, subagent);
        });
    }

    /// `stopTask`, store.ts:1922-1925: the task's live `!` command requests
    /// end (store.ts:1889's `shellRuns`, fed by `send_message`'s Shell arm)
    /// and then the turn cancels while busy.
    pub fn stop_task(&mut self, busy: bool, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = self.input.task.clone();
        let requests = std::mem::take(&mut self.shell_requests);
        runtime.spawn(async move {
            super::session::stop_task(host, task, busy, requests).await;
        });
    }

    /// `stopBackgroundTask`, store.ts:2443: `agent_stop_background` on one
    /// of the task's background tasks.
    pub fn stop_background(&mut self, background: String, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = self.input.task.clone();
        runtime.spawn(async move {
            let _ = ide_host::ops::agent::agent_stop_background(&host, WindowRegistry::MAIN, task, background).await;
        });
    }

    /// `resumeTask`, store.ts:1930: `agent_resume_task` (also wakes a
    /// network-waiting task).
    pub fn resume_task(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = self.input.task.clone();
        runtime.spawn(async move {
            let _ = ide_host::ops::agent::agent_resume_task(&host, WindowRegistry::MAIN, task).await;
        });
    }

    /// `dismissInterruptedTask`, store.ts:1940: clears the interrupted
    /// notice without a continuation turn.
    pub fn dismiss_interrupted(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = self.input.task.clone();
        runtime.spawn(async move {
            let _ = ide_host::ops::agent::agent_dismiss_interrupted(&host, WindowRegistry::MAIN, task).await;
        });
    }

    /// The composer draft (Composer.tsx's controlled `text`).
    pub fn draft(&self) -> &ComposerDraft {
        &self.draft
    }

    pub fn set_draft(&mut self, draft: ComposerDraft) {
        self.draft = draft;
    }

    /// The attach surface (Composer.tsx:990 attachOutside): a file sent
    /// without an `@` mention rides the draft as a chip.
    pub fn attach_file(&mut self, path: &str, rel: &str, cx: &mut Context<Self>) {
        if self.draft.files.iter().any(|f| f.path == path) {
            return;
        }
        self.draft.files.push(composer::FileRef { path: path.to_owned(), rel: rel.to_owned(), attached: true });
        cx.notify();
    }

    /// The chip's remove button (Composer.tsx:2002).
    pub fn remove_attachment(&mut self, path: &str, cx: &mut Context<Self>) {
        self.draft.files.retain(|f| f.path != path);
        cx.notify();
    }

    /// The composer input element (the kit's InputState).
    pub fn composer(&self) -> &Entity<InputState> {
        &self.composer
    }

    /// `agents.focusInput` (index.ts:386): focuses the message input.
    pub fn focus_composer(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |state, cx| state.focus(window, cx));
    }

    /// `sendMessage`, store.ts:2062: the send decision over the draft — a
    /// `!` line runs `agent_shell` in the task's folder, a message goes to
    /// `agent_prompt` (queued while the agent works, `now` interrupts the
    /// turn). Clears the composer on send (clearSubmittedComposer).
    pub fn send_message(&mut self, now: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = composer::send_path(&self.draft) else { return };
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = self.input.task.clone();
        match path {
            SendPath::Shell(command) => {
                let request = ide_gpui::platform::ipc::next_request_id();
                self.shell_requests.push(request);
                runtime.spawn(async move {
                    let _ =
                        ide_host::ops::agent::agent_shell(&host, WindowRegistry::MAIN, task, command, request).await;
                });
            }
            SendPath::Prompt(prompt) => {
                runtime.spawn(async move {
                    let _ = ide_host::ops::agent::agent_prompt(&host, WindowRegistry::MAIN, task, prompt, now).await;
                });
            }
        }
        self.draft = ComposerDraft::empty();
        self.composer.update(cx, |state, cx| state.set_value("", window, cx));
        cx.notify();
    }

    /// `respond`, store.ts:2446 (`agentRespond`): answers a permission
    /// request; `option: None` cancels it.
    pub fn respond(&mut self, permission: u32, option: Option<String>, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = self.input.task.clone();
        runtime.spawn(async move {
            let _ = ide_host::ops::agent::agent_respond(&host, WindowRegistry::MAIN, task, permission, option);
        });
    }

    /// `agent_set_config` (ConfigPickers' onChange): a session setting —
    /// model, mode, effort. The Task event that follows updates the task's
    /// config (agentEffortAvailable rides it).
    pub fn set_config(&mut self, option: String, value: String, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = self.input.task.clone();
        runtime.spawn(async move {
            let _ = ide_host::ops::agent::agent_set_config(&host, WindowRegistry::MAIN, task, option, value).await;
        });
    }

    /// `agents.cycleEffort` (index.ts:397, effortFocus.ts:9): the effort
    /// option's next value, applied through `agent_set_config`. The task's
    /// config arrives through Task events; the shell hands it in here
    /// (`SessionStream` carries no task map, the pane does).
    pub fn cycle_effort(&mut self, config: &[ide_agent::AgentConfigOption], cx: &mut Context<Self>) {
        let Some(option) = composer::effort_option(config) else { return };
        let Some(next) = composer::next_value(option, option.current.as_deref()) else { return };
        self.set_config(option.id.clone(), next, cx);
    }

    /// The context-usage chip (SessionComposer.tsx:896 ComposerContextMeter
    /// over ContextMeter): `agent_context_usage` when the task reports the
    /// capability, else the usage snapshot; the label rides
    /// `composer::context_meter`.
    pub fn refresh_context_usage(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = self.input.task.clone();
        self.usage = None;
        self._usage = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(
                    async move { ide_host::ops::agent::agent_context_usage(&host, WindowRegistry::MAIN, task).await },
                )
                .await
                .ok()
                .and_then(|r| r.ok());
            this.update(cx, |pane, cx| {
                pane.usage = result.as_ref().map(|r| (r.total_tokens, r.max_tokens));
                if pane.usage_popover_at.is_some() {
                    pane.usage_report = result;
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// The meter's popover (ContextMeter.tsx:87: click opens, click closes):
    /// the report loads behind it, the breakdown rides the fetched
    /// `agent_context_usage` (SessionInfoDetails' effect, :190).
    pub fn toggle_context_popover(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.usage_popover_at.is_some() {
            self.usage_popover_at = None;
            self.usage_report = None;
            cx.notify();
            return;
        }
        self.usage_popover_at = Some(position);
        self.usage_report = None;
        self.refresh_context_usage(cx);
        let _ = window;
        cx.notify();
    }

    /// The open question form of a needsInput task: the last unanswered
    /// Question entry (QuestionForm's trigger, messages.tsx:221-230).
    pub fn open_question(&self) -> Option<(&str, &str, &[ide_agent::AgentQuestion])> {
        let entries = self.store.entries(&self.input.task, None)?;
        entries.iter().rev().find_map(|e| match e {
            AgentEntry::Question { id, title, questions, chosen: None } if !questions.is_empty() => {
                Some((id.as_str(), title.as_str(), questions.as_slice()))
            }
            _ => None,
        })
    }

    /// The process summary line: `workSummaryText` (ProcessRows.tsx:9)
    /// over `work_summary_keys`, with the finished run's `Worked {duration}`
    /// clause first (ProcessRows.tsx:86) when the run's timestamps close.
    fn process_summary_text(
        &self,
        work: &WorkSummary,
        tool_calls: usize,
        entries: &[IndexedEntry],
        cx: &Context<Self>,
    ) -> String {
        let tx = i18n::text_catalogs(cx);
        let mut parts: Vec<String> =
            work_summary_keys(work).iter().map(|(key, count)| tx.tx(key, &[("count", &count.to_string())])).collect();
        if parts.is_empty() && tool_calls > 0 {
            parts.push(format!(
                "{tool_calls} {}",
                if tool_calls == 1 { tx.tx("tool call", &[]) } else { tx.tx("tool calls", &[]) }
            ));
        }
        if parts.is_empty() && work.thoughts > 0 {
            parts.push(tx.tx("Reasoning", &[]));
        }
        if let Some(ms) = run_duration(entries)
            && ms >= 1000.0
            && !entries.iter().any(|i| live_tool(&i.entry))
        {
            let worked = tx.tx("Worked {duration}", &[("duration", &format_duration(ms))]);
            parts.insert(0, worked);
        }
        parts.join(" · ")
    }

    /// One folded process run, ProcessRun (ProcessRows.tsx:37): the summary
    /// line with its plan-steps pill, then its tool and thought entries
    /// (ProcessRows.tsx:73-87).
    fn render_process(
        &self,
        entries: &[IndexedEntry],
        plan_steps: Option<(u32, u32)>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let work = summarize_work(entries.iter().map(|i| &i.entry));
        let tool_calls = entries.iter().filter(|i| matches!(i.entry, AgentEntry::Tool { .. })).count();
        let summary = self.process_summary_text(&work, tool_calls, entries, cx);
        let tx = i18n::text_catalogs(cx);
        let mut children: Vec<AnyElement> = Vec::new();
        for item in entries {
            let el = match &item.entry {
                AgentEntry::Tool { title, output, status, .. } => {
                    let running = matches!(status, AgentToolStatus::Running | AgentToolStatus::Pending);
                    let first_line = output.as_deref().unwrap_or("").lines().next().unwrap_or("").to_owned();
                    div()
                        .id(("process-tool", item.index))
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .child(
                            Label::new(tx.tx(title, &[]))
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink_muted())
                                .font_family(typography.font_ui),
                        )
                        .when(!first_line.is_empty(), |el| {
                            el.child(
                                Label::new(first_line)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint())
                                    .font_family(typography.font_ui),
                            )
                        })
                        .when(running, |el| {
                            el.child(
                                Label::new(tx.tx("Running", &[]))
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.accent())
                                    .font_family(typography.font_ui),
                            )
                        })
                        .into_any_element()
                }
                AgentEntry::Thought { text, .. } => div()
                    .id(("process-thought", item.index))
                    .child(
                        Label::new(text.lines().take(2).collect::<Vec<_>>().join("\n"))
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint())
                            .font_family(typography.font_ui),
                    )
                    .into_any_element(),
                _ => continue,
            };
            children.push(el);
        }
        let body =
            div().id("process-body").flex().flex_col().gap(px(spacing.one)).pl(px(spacing.three)).children(children);
        // The plan-steps pill (ProcessRows.tsx:99-104): `{done}/{total}
        // steps` beside the summary when a plan covers this run.
        let steps_label = plan_steps.filter(|&(_, total)| total > 0).map(|(done, total)| {
            tx.tx("{done}/{total} steps", &[("done", &done.to_string()), ("total", &total.to_string())])
        });
        div()
            .id(("process-run", entries.first().map(|e| e.index).unwrap_or(0)))
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .child(
                div()
                    .id("process-summary-row")
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(
                        Label::new(summary)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted())
                            .font_family(typography.font_ui),
                    )
                    .when_some(steps_label, |row, steps| {
                        row.child(
                            Label::new(steps)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint())
                                .font_family(typography.font_ui),
                        )
                    }),
            )
            .child(body)
            .into_any_element()
    }

    /// messages.tsx EntryView (:140) per entry type.
    fn render_entry(&self, entry: &AgentEntry, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        match entry {
            AgentEntry::User { text, images, .. } => div()
                .id("entry-user")
                .flex()
                .flex_col()
                .gap(px(spacing.half))
                .child(
                    Label::new(tx.tx("You", &[]))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint())
                        .font_family(typography.font_ui),
                )
                .child(
                    div()
                        .id("entry-user-bubble")
                        .rounded(px(IslandsTheme::RADIUS.control))
                        .bg(theme.palette.bg_tree_hover)
                        .p(px(spacing.two))
                        .child(
                            Label::new(text.clone())
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink())
                                .font_family(typography.font_ui),
                        ),
                )
                // The image strip (ImageStrip.tsx): one chip per attached
                // image, name and type; the pixels stay on the host side.
                .when(!images.is_empty(), |row| {
                    let mut strip = div().id("entry-user-images").flex().flex_wrap().gap(px(spacing.one));
                    for (i, image) in images.iter().enumerate() {
                        let label = image
                            .name
                            .clone()
                            .unwrap_or_else(|| format!("Image #{}", image.inline_number.unwrap_or(i as u32 + 1)));
                        strip = strip.child(
                            div()
                                .id(("entry-user-image", i as u64))
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .h(px(22.0))
                                .px(px(spacing.one))
                                .rounded(px(IslandsTheme::RADIUS.control))
                                .bg(theme.palette.bg_tab_hover)
                                // ImageStrip.tsx:37: the alt text falls back
                                // to "Image" when no name rides the entry.
                                .aria_label(if image.name.is_some() { label.clone() } else { tx.tx("Image", &[]) })
                                .child(
                                    Label::new(format!("{} · {}", label, image.mime_type))
                                        .text_size(px(typography.fs_tiny))
                                        .text_color(theme.ink_secondary())
                                        .font_family(typography.font_ui),
                                ),
                        );
                    }
                    row.child(strip)
                })
                .into_any_element(),
            AgentEntry::Agent { text } => div()
                .id("entry-agent")
                .flex()
                .flex_col()
                .child(
                    Label::new(text.clone())
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink())
                        .font_family(typography.font_ui),
                )
                .into_any_element(),
            AgentEntry::Error { message } => div()
                .id("entry-error")
                .flex()
                .items_center()
                .gap(px(spacing.one))
                .child(
                    Label::new(message.clone())
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.danger())
                        .font_family(typography.font_ui),
                )
                .into_any_element(),
            AgentEntry::Question { id, title, questions, chosen: None } if !questions.is_empty() => {
                self.render_question_form(id, title, questions, cx)
            }
            AgentEntry::Question { title, chosen, .. } => div()
                .id("entry-question-record")
                .flex()
                .flex_col()
                .gap(px(spacing.half))
                .child(
                    Label::new(title.clone())
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink())
                        .font_family(typography.font_ui),
                )
                .child(
                    Label::new(chosen.as_deref().unwrap_or(""))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint())
                        .font_family(typography.font_ui),
                )
                .into_any_element(),
            AgentEntry::Subagent { title, status, .. } => div()
                .id("entry-subagent")
                .flex()
                .items_center()
                .gap(px(spacing.one))
                .child(
                    Label::new(title.clone().unwrap_or_default())
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted())
                        .font_family(typography.font_ui),
                )
                .child(
                    Label::new(format!("{status:?}"))
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint())
                        .font_family(typography.font_ui),
                )
                .into_any_element(),
            AgentEntry::Tool { title, output, status, diffs, kind, command, .. } => {
                // The edit card (ToolEntry's `isEditCard`, toolEntries.tsx:234):
                // title, per-diff diffstat chips, then the inline unified
                // diff lines when the output is one (InlineDiffOutput,
                // toolEntries.tsx:129).
                let is_edit_card = !diffs.is_empty();
                // Commands lose the `cd <dir> &&` agents start them with;
                // another folder shows as a tag (toolEntries.tsx:242-248,
                // commandTitle in shared.ts:73).
                let task_cwd = self.task().map(|t| t.cwd.to_string_lossy().into_owned());
                let (head_title, dir_tag) = if kind == "execute" {
                    let command_text = command.as_deref().map(str::trim).filter(|c| !c.is_empty());
                    let (title, dir) = super::shell_summary::command_title(
                        task_cwd.as_deref(),
                        command_text.or(Some(title)),
                        title,
                        &tx,
                    );
                    (title, dir)
                } else {
                    (super::shell_summary::short_title(task_cwd.as_deref(), title), None)
                };
                let mut card = div().id("entry-tool").flex().flex_col().gap(px(spacing.half)).child(
                    div()
                        .id("entry-tool-head")
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .when_some(dir_tag, |el, dir| {
                            el.child(
                                div().id("entry-tool-dir").flex().items_center().gap(px(2.0)).child(
                                    Label::new(basename(&dir))
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_faint())
                                        .font_family(typography.font_ui),
                                ),
                            )
                        })
                        .child(
                            Label::new(head_title)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink_muted())
                                .font_family(typography.font_ui),
                        )
                        .children(diffs.iter().map(|d| {
                            div()
                                .id(SharedString::from(format!("entry-tool-diff:{}", d.path.to_string_lossy())))
                                .flex()
                                .items_center()
                                .gap(px(2.0))
                                .when(d.added > 0, |el| {
                                    el.child(
                                        Label::new(format!("+{}", d.added))
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.palette.vcs_added)
                                            .font_family(typography.font_ui),
                                    )
                                })
                                .when(d.removed > 0, |el| {
                                    el.child(
                                        Label::new(format!("\u{2212}{}", d.removed))
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.danger())
                                            .font_family(typography.font_ui),
                                    )
                                })
                        }))
                        .when(!matches!(status, AgentToolStatus::Completed), |el| {
                            el.child(
                                Label::new(tx.tx("Running", &[]))
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.accent())
                                    .font_family(typography.font_ui),
                            )
                        }),
                );
                if let Some(out) = output.as_deref()
                    && !out.is_empty()
                {
                    if is_edit_card && looks_like_diff(out) {
                        card = card.child(self.render_inline_diff(out, cx));
                    } else {
                        card = card.child(
                            Label::new(out.to_owned())
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint())
                                .font_family(typography.font_ui),
                        );
                    }
                }
                card.into_any_element()
            }
            AgentEntry::Thought { text, .. } => {
                // ThoughtEntry (toolEntries.tsx:47): the preview line in
                // italics, the full text below (the TS Fold's open state
                // rides the thinking setting; the shell keeps it open).
                div()
                    .id("entry-thought")
                    .flex()
                    .flex_col()
                    .gap(px(spacing.half))
                    .child(
                        Label::new(thought_preview(text))
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint())
                            .font_family(typography.font_ui)
                            .italic(),
                    )
                    .child(
                        Label::new(text.clone())
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint())
                            .font_family(typography.font_ui),
                    )
                    .into_any_element()
            }
            AgentEntry::Plan { items } => div()
                .id("entry-plan")
                .flex()
                .flex_col()
                .gap(px(spacing.half))
                .children(items.iter().map(|item| {
                    Label::new(item.content.clone())
                        .text_size(px(typography.fs_ui))
                        .text_color(if item.status == "completed" { theme.ink_faint() } else { theme.ink_muted() })
                        .font_family(typography.font_ui)
                }))
                .into_any_element(),
            // Permission requests and subagent messages ride later chunks;
            // an answered question record renders above.
            _ => div().id("entry-other").into_any_element(),
        }
    }

    /// BackgroundTasks (SessionComposer.tsx:1016): the task's running
    /// shells and monitors (not subagents, they show as their own chips,
    /// model.ts:114), each with its elapsed time and a Stop button when
    /// the agent supports stopping them; several fold behind a chip.
    fn render_background_tasks(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let task = self.task()?;
        // `backgroundTasks`, model.ts:114: work that outlives the turn.
        let running: Vec<ide_agent::AgentBackgroundTask> =
            task.background.iter().filter(|b| b.kind != "local_agent").cloned().collect();
        if running.is_empty() {
            return None;
        }
        let can_stop = task.capabilities.background_tasks;
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let now_ms = now_ms();
        let grouped = running.len() > 1;
        let expanded = !grouped || self.background_open;
        let rows: Vec<AnyElement> = (if expanded { running.iter().collect() } else { Vec::new() })
            .into_iter()
            .map(|background| {
                div()
                    .id(SharedString::from(format!("stream-background:{}", background.id)))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(
                        Label::new(if background.description.is_empty() {
                            background.kind.clone()
                        } else {
                            background.description.clone()
                        })
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted())
                        .font_family(typography.font_ui),
                    )
                    .child(
                        Label::new(super::shell_summary::format_duration((now_ms - background.started_ms).max(0.0)))
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint())
                            .font_family(typography.font_ui),
                    )
                    .when(can_stop, |el| {
                        el.child(
                            div()
                                .id(SharedString::from(format!("stream-background-stop:{}", background.id)))
                                .role(Role::Button)
                                .tab_index(0)
                                .aria_label(tx.tx("Stop", &[]))
                                .flex()
                                .items_center()
                                .h(px(20.0))
                                .px(px(spacing.half))
                                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                                .text_color(theme.ink_muted())
                                .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                .child(Icon::default().data(STOP_SVG).size(px(11.0)).text_color(theme.ink_muted()))
                                .on_click(cx.listener({
                                    let id = background.id.clone();
                                    move |pane, _e: &ClickEvent, _w, cx| pane.stop_background(id.clone(), cx)
                                })),
                        )
                    })
                    .into_any_element()
            })
            .collect();
        if !grouped {
            return Some(
                div()
                    .id("stream-background")
                    .aria_label(tx.tx("Running in the background", &[]))
                    .flex()
                    .flex_col()
                    .gap(px(spacing.half))
                    .px(px(spacing.two))
                    .children(rows)
                    .into_any_element(),
            );
        }
        let label = tx.tx("Background tasks · {count} running", &[]).replace("{count}", &running.len().to_string());
        Some(
            div()
                .id("stream-background")
                .flex()
                .flex_col()
                .gap(px(spacing.half))
                .px(px(spacing.two))
                .child(
                    div()
                        .id("stream-background-chip")
                        .role(Role::Button)
                        .tab_index(0)
                        .aria_expanded(self.background_open)
                        .flex()
                        .items_center()
                        .gap(px(spacing.half))
                        .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                        .px(px(spacing.one))
                        .h(px(24.0))
                        .text_color(theme.ink_muted())
                        .hover(|s| s.bg(theme.palette.bg_tree_hover))
                        .child(Icon::default().data(CHEVRON_RIGHT_SVG).size(px(11.0)).text_color(theme.ink_faint()))
                        .child(
                            Label::new(label)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted())
                                .font_family(typography.font_ui),
                        )
                        .on_click(cx.listener(|pane, _e: &ClickEvent, _w, cx| {
                            pane.background_open = !pane.background_open;
                            cx.notify();
                        })),
                )
                .when(self.background_open, |el| el.children(rows))
                .into_any_element(),
        )
    }

    /// QuestionForm (QuestionForm.tsx:387-690), single-question shape: the
    /// options as answer buttons, Skip; picking answers through
    /// `answer_question` with the JSON payload (QuestionForm.tsx:425-439).
    fn render_question_form(
        &self,
        question_id: &str,
        title: &str,
        questions: &[ide_agent::AgentQuestion],
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let radius = IslandsTheme::RADIUS;
        let tx = i18n::text_catalogs(cx);
        let question = &questions[0];
        let _answers_key = question.answer_key.clone().unwrap_or_else(|| question.question.clone());
        let mut answers = div().id("question-answers").flex().flex_col().gap(px(spacing.half));
        for option in &question.options {
            let picked = option.label.clone();
            let owned_id = question_id.to_owned();
            let answer_payload = question_answer(std::slice::from_ref(question), &[vec![option.label.clone()]]);
            answers = answers.child(
                div()
                    .id(format!("question-option:{picked}"))
                    .role(Role::Button)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .h(px(24.0))
                    .px(px(spacing.two))
                    .rounded(px(radius.control))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                    .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| {
                        if let Some(json) = answer_payload.as_ref() {
                            pane.answer_question(owned_id.clone(), Some(json.clone()), cx);
                        }
                    }))
                    .child(
                        Label::new(tx.tx(&option.label, &[]))
                            .text_size(px(typography.fs_ui))
                            .font_family(typography.font_ui),
                    ),
            );
        }
        let skip_id = question_id.to_owned();
        div()
            .id("question-form")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.two))
            .rounded(px(radius.control))
            .bg(theme.palette.bg_tree_hover)
            .child(
                Label::new(tx.tx(title, &[]))
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink())
                    .font_family(typography.font_ui),
            )
            .child(
                Label::new(tx.tx(&question.question, &[]))
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_muted())
                    .font_family(typography.font_ui),
            )
            .child(answers)
            .child(
                div()
                    .id("question-skip")
                    .role(Role::Button)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .h(px(24.0))
                    .px(px(spacing.two))
                    .rounded(px(radius.control))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                    .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| {
                        pane.answer_question(skip_id.clone(), None, cx);
                    }))
                    .child(
                        Label::new(tx.tx("Skip", &[])).text_size(px(typography.fs_ui)).font_family(typography.font_ui),
                    ),
            )
            .into_any_element()
    }

    /// The inline unified diff body (`InlineDiffOutput`,
    /// toolEntries.tsx:129-166): one row per line, adds over the theme's
    /// diff-inserted fill, deletes over diff-deleted, hunk headers muted.
    /// The TS hunk rows are clickable jumps; the shell keeps them inert
    /// (openPathLink needs the editor hop).
    fn render_inline_diff(&self, output: &str, _cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let mut lines = div().id("entry-tool-diff-body").flex().flex_col().max_h(px(240.0));
        for (i, line) in output.lines().enumerate() {
            let (bg, ink) = match diff_line_kind(line) {
                DiffLine::Add => (theme.palette.diff_inserted, theme.ink()),
                DiffLine::Delete => (theme.palette.diff_deleted, theme.ink()),
                DiffLine::Hunk => (theme.palette.bg_elev, theme.ink_faint()),
                DiffLine::Context => (gpui_kit::gpui::transparent_black(), theme.ink_secondary()),
            };
            lines = lines.child(
                div().id(("entry-tool-diff-line", i)).px(px(spacing.three)).bg(bg).child(
                    Label::new(if line.is_empty() { " ".to_owned() } else { line.to_owned() })
                        .text_size(px(typography.fs_small))
                        .text_color(ink)
                        .font_family(typography.font_ui),
                ),
            );
        }
        lines.into_any_element()
    }

    fn render_row(&self, row: &ConversationRow, plan_steps: Option<(u32, u32)>, cx: &Context<Self>) -> AnyElement {
        let spacing = IslandsTheme::SPACING;
        div()
            .id(("stream-row", row.index()))
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .px(px(spacing.two))
            .py(px(spacing.one))
            .child(match row {
                ConversationRow::Entry { entry, .. } => self.render_entry(entry, cx),
                ConversationRow::Process { entries, .. } => self.render_process(entries, plan_steps, cx),
            })
            .into_any_element()
    }
}

impl Render for SessionStream {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let rows = self.rows();

        let body: AnyElement = if let Some(error) = self.store.load_error(&self.input.task, None) {
            let typography = IslandsTheme::TYPOGRAPHY;
            div()
                .id("stream-error")
                .flex_1()
                .p(px(spacing.two))
                .child(
                    Label::new(i18n::text_catalogs(cx).tx("Couldn't load the conversation: {0}", &[("0", error)]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.danger()),
                )
                .into_any_element()
        } else if self.loading {
            div()
                .id("stream-loading")
                .flex_1()
                .p(px(spacing.two))
                .child(
                    Label::new(i18n::text_catalogs(cx).tx("Loading…", &[]))
                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                        .text_color(theme.ink_muted()),
                )
                .into_any_element()
        } else {
            let plan_steps: std::collections::HashMap<usize, (u32, u32)> = run_plan_steps(&rows).into_iter().collect();
            let row_els: Vec<AnyElement> =
                rows.iter().map(|row| self.render_row(row, plan_steps.get(&row.index()).copied(), cx)).collect();
            div()
                .id("stream-body")
                .track_scroll(&self.scroll)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .py(px(spacing.two))
                .children(row_els)
                // WorkingRow, Stream.tsx:1293: the status line at the
                // conversation's end while the agent works.
                .when_some(self.render_working_row(cx), |el, working| el.child(working))
                .into_any_element()
        };

        // TurnRail (Stream.tsx:1167): the right-edge ticks over the user
        // turns, 3 or more (`userTurns.length >= 3`, Stream.tsx:1152),
        // the active tick the last turn unless a jump marked another.
        let turns = user_turns(&rows);
        let rail: Vec<AnyElement> = if turns.len() >= 3 {
            let active = self
                .active_turn_row
                .filter(|row| turns.iter().any(|t| t.row_index == *row))
                .or_else(|| turns.last().map(|t| t.row_index));
            self.render_turn_rail(&turns, active, cx)
        } else {
            Vec::new()
        };

        div()
            .id("session-stream")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            // SwarmReplyLink, Stream.tsx:1367-1379: the coordinator's
            // session carries a "View Swarm" button. The TS pins it to
            // the brief's reply row (:1121); the shell pins it to the
            // stream head (the same executeAction("agents.openSwarm")
            // hop, the row-anchor interaction not ported).
            .when_some(self.swarm_link(cx), |el, link| el.child(link))
            .when(self.find_open, |el| el.child(self.render_find_bar(cx)))
            .child(div().id("stream-body-wrap").flex_1().min_h_0().flex().child(body).children(rail))
            .when_some(self.render_attachments(cx), |el, chips| el.child(chips))
            .when_some(self.render_image_strip(cx), |el, strip| el.child(strip))
            .when_some(self.render_background_tasks(cx), |el, strip| el.child(strip))
            .child(self.render_composer(cx))
            .when_some(self.render_context_popover(cx), |el, popover| el.child(popover))
            .when_some(self.completion.clone(), |el, menu| {
                let at = self.completion_at;
                el.child(div().id("session-completion-menu").absolute().top(at.y).left(at.x).child(menu))
            })
            .when_some(self.picker.clone(), |el, menu| {
                let at = self.picker_at;
                el.child(div().id("session-picker-menu").absolute().top(at.y).left(at.x).child(menu))
            })
            .when_some(self.add_menu.clone(), |el, menu| {
                let at = self.add_menu_at;
                el.child(div().id("session-add-menu").absolute().top(at.y).left(at.x).child(menu))
            })
            .when_some(self.render_image_preview(cx), |el, overlay| el.child(overlay))
            .child(Scrollbar::vertical(&self.scroll).id("stream-scrollbar-thumb").styles(|styles| {
                styles
                    .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                    .thumb(|thumb| thumb.inset(px(2.)).radius(px(5.)).bg(theme.palette.scrollbar_thumb))
            }))
    }
}

impl SessionStream {
    /// The composer row (SessionComposer.tsx:719-733): the context-usage
    /// chip and the message input; Enter sends (Composer.tsx:1556
    /// sendKeyAction's plain-Enter arm).
    /// SwarmReplyLink, Stream.tsx:1367-1379: the "View Swarm" button on
    /// a coordinator's session. The member count is the roster's live
    /// workers (Stream.tsx:935); the click executes agents.openSwarm with
    /// the swarm id (Stream.tsx:1374's executeAction arg).
    fn swarm_link(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let swarm = self.task().and_then(|t| t.swarm.as_ref())?;
        if swarm.member != "coordinator" {
            return None;
        }
        let members = super::swarm::shared_store()
            .lock()
            .unwrap()
            .swarms
            .get(&swarm.swarm_id)
            .map(|s| s.members.iter().filter(|m| m.name != "coordinator" && !m.removed).count())
            .unwrap_or(0);
        let tx = i18n::text_catalogs(cx);
        let label = if members == 1 {
            tx.tx("View Swarm · 1 member", &[])
        } else {
            tx.tx("View Swarm · {count} members", &[("count", &members.to_string())])
        };
        let id = swarm.swarm_id.clone();
        let mut keys_raw = ide_gpui::platform::context::ContextKeys::new();
        keys_raw.insert("swarmId".to_owned(), ide_gpui::platform::context::ContextValue::Str(id));
        let keys = std::sync::Arc::new(keys_raw);
        Some(
            div()
                .id("stream-swarm-link")
                .flex()
                .flex_none()
                .px(px(IslandsTheme::SPACING.two))
                .pt(px(IslandsTheme::SPACING.one))
                .child(Button::new("stream-swarm-link-button").label(label).small().on_click({
                    move |_: &ClickEvent, window, cx| {
                        let keys = keys.clone();
                        window.spawn(cx, async move |cx| {
                            let _ = cx.update(|_, cx| {
                                ide_gpui::platform::actions::execute_action(cx, "agents.openSwarm", &*keys)
                            });
                        });
                    }
                }))
                .into_any_element(),
        )
    }

    fn render_composer(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut row = div()
            .id("session-composer")
            .flex_none()
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.one));
        // The context-usage chip (ContextMeter.tsx:60): the label rides
        // `composer::context_meter` over the usage snapshot; the click opens
        // the breakdown popover (ContextMeter.tsx:87).
        if let Some((label, _percent)) = composer::context_meter(self.usage, None) {
            row = row.child(
                div()
                    .id("context-usage-chip")
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(tx.tx("Session Info", &[]))
                    .flex_none()
                    .h(px(20.0))
                    .px(px(spacing.one))
                    .flex()
                    .items_center()
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .bg(theme.palette.bg_tree_hover)
                    .hover(|s| s.bg(theme.palette.bg_tab_hover))
                    .on_click(cx.listener(|pane, e: &ClickEvent, window, cx| {
                        pane.toggle_context_popover(
                            gpui_kit::Point { x: e.position().x, y: e.position().y },
                            window,
                            cx,
                        );
                    }))
                    .child(
                        Label::new(tx.tx("Context window", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    )
                    .child(
                        Label::new(label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
            );
        }
        row.child(
            div()
                .id("composer-changes")
                .role(Role::Button)
                .flex_none()
                .h(px(24.0))
                .px(px(spacing.one))
                .flex()
                .items_center()
                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                .text_color(theme.ink_muted())
                .hover(|s| s.bg(theme.palette.bg_tree_hover))
                .on_click(cx.listener(|pane, _e: &ClickEvent, _window, cx| {
                    cx.emit(StreamEvent::OpenChanges { task: pane.input.task.clone() });
                }))
                .child(
                    Label::new(tx.tx("Changes", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                ),
        )
        // The + button (Composer.tsx:1993-2001): opens the Add Context
        // menu holding the session picker rows.
        .child(
            div()
                .id("composer-add")
                .role(Role::Button)
                .tab_index(0)
                .aria_label(tx.tx("Add Context", &[]))
                .flex_none()
                .h(px(24.0))
                .px(px(spacing.one))
                .flex()
                .items_center()
                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                .hover(|s| s.bg(theme.palette.bg_tree_hover))
                .on_click(cx.listener(move |pane, e: &ClickEvent, window, cx| {
                    pane.open_add_menu(gpui_kit::Point { x: e.position().x, y: e.position().y }, window, cx);
                }))
                .child(
                    Label::new("+")
                        .text_size(px(typography.fs_small))
                        .font_family(typography.font_ui)
                        .text_color(theme.ink_muted()),
                ),
        )
        .child(
            div()
                .id("composer-input-wrap")
                .flex_1()
                .min_w_0()
                .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| pane.handle_paste(event, cx)))
                .on_drop(cx.listener(|pane, paths: &ExternalPaths, _window, cx| pane.handle_drop(paths, cx)))
                .child(Input::new(&self.composer).h(px(28.0)).cleanable(false)),
        )
        .child(
            div()
                .id("composer-send")
                .role(Role::Button)
                .tab_index(0)
                .flex_none()
                .h(px(24.0))
                .px(px(spacing.two))
                .flex()
                .items_center()
                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                .text_color(theme.island())
                .bg(theme.accent())
                .hover(|s| s.opacity(0.9))
                .on_click(cx.listener(move |pane, _e: &ClickEvent, window, cx| {
                    pane.sync_draft(cx);
                    pane.send_message(false, window, cx);
                }))
                .child(
                    Label::new(tx.tx("Send", &[])).font_family(typography.font_ui).text_size(px(typography.fs_small)),
                )
                // The attachment count (ImageStrip's badge over the send
                // affordance): how many images ride the next prompt.
                .when(!self.draft.images.is_empty(), |el| {
                    el.child(
                        div()
                            .id("composer-image-count")
                            .flex()
                            .items_center()
                            .h(px(16.0))
                            .px(px(spacing.half))
                            .rounded(px(IslandsTheme::RADIUS.selection))
                            .bg(gpui_kit::gpui::black().opacity(0.25))
                            .child(
                                Label::new(self.draft.images.len().to_string())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_tiny))
                                    .text_color(theme.island()),
                            ),
                    )
                }),
        )
        .into_any_element()
    }

    /// The image strip (ImageStrip.tsx:11): one thumbnail per attachment,
    /// the click opens the preview and the hover remove button drops it.
    /// Undecodable attachments keep a labeled chip (the alt text slot).
    fn render_image_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.draft.images.is_empty() {
            return None;
        }
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let thumbs = composer_images::thumbnails(&self.draft.images);
        let mut row = div()
            .id("session-image-strip")
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.half));
        for (idx, (image, pixels)) in self.draft.images.iter().zip(thumbs).enumerate() {
            let name = image.name.clone().unwrap_or_else(|| tx.tx("Image", &[]).to_string());
            let thumb = match pixels {
                Some(pixels) => img(ImageSource::Render(composer_images::render_of(&pixels)))
                    .id(("session-image-thumb", idx as u64))
                    .w(px(48.0))
                    .h(px(48.0))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .into_any_element(),
                None => div()
                    .id(("session-image-placeholder", idx as u64))
                    .w(px(48.0))
                    .h(px(48.0))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .bg(theme.palette.bg_tree_hover)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Label::new(name.clone())
                            .text_size(px(typography.fs_tiny))
                            .font_family(typography.font_ui)
                            .text_color(theme.ink_faint()),
                    )
                    .into_any_element(),
            };
            row = row.child(
                div()
                    .id(("session-image-item", idx as u64))
                    .relative()
                    .group("session-image-item")
                    .child(
                        div()
                            .id(("session-image-button", idx as u64))
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(name.clone())
                            .overflow_hidden()
                            .rounded(px(IslandsTheme::RADIUS.control))
                            .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| {
                                pane.preview = Some(idx);
                                cx.notify();
                            }))
                            .child(thumb),
                    )
                    .child(
                        div()
                            .id(("session-image-remove", idx as u64))
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Remove Image", &[]))
                            .absolute()
                            .top(px(0.0))
                            .right(px(0.0))
                            .w(px(14.0))
                            .h(px(14.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(IslandsTheme::RADIUS.selection))
                            .bg(theme.palette.bg_popup)
                            .opacity(0.0)
                            .group_hover("session-image-item", |s| s.opacity(1.0))
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| {
                                pane.remove_image(idx, cx);
                            }))
                            .child(Icon::default().data(CLOSE_SVG).size(px(10.0)).text_color(theme.ink_muted())),
                    ),
            );
        }
        Some(row.into_any_element())
    }

    /// The preview overlay (ImagePreview.tsx:10): the attachment full-size
    /// in a centered card, the backdrop click and Escape close it.
    fn render_image_preview(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let idx = self.preview?;
        let image = self.draft.images.get(idx)?;
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let title = image.name.clone().unwrap_or_else(|| tx.tx("Image", &[]).to_string());
        let pixels = composer_images::pixels_of(image);
        let full = match pixels {
            Some(pixels) => img(ImageSource::Render(composer_images::render_of(&pixels)))
                .id("session-image-preview-full")
                .max_w(px(900.0))
                .max_h(px(560.0))
                .into_any_element(),
            None => div()
                .id("session-image-preview-placeholder")
                .child(
                    Label::new(tx.tx("Couldn't copy the image", &[]))
                        .text_size(px(typography.fs_small))
                        .font_family(typography.font_ui)
                        .text_color(theme.ink_muted()),
                )
                .into_any_element(),
        };
        Some(
            div()
                .id("session-image-preview-backdrop")
                .absolute()
                .size_full()
                .top_0()
                .left_0()
                .bg(gpui_kit::gpui::black().opacity(0.5))
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(
                    gpui_kit::MouseButton::Left,
                    cx.listener(|pane, _e: &MouseDownEvent, _w, cx| {
                        pane.preview = None;
                        cx.notify();
                    }),
                )
                .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _w, cx| {
                    if event.keystroke.key == "escape" {
                        pane.preview = None;
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .id("session-image-preview-card")
                        .max_w(px(900.0))
                        .flex()
                        .flex_col()
                        .gap(px(spacing.one))
                        .p(px(spacing.two))
                        .rounded(px(IslandsTheme::RADIUS.popup))
                        .bg(theme.palette.bg_popup)
                        .child(
                            Label::new(title)
                                .text_size(px(typography.fs_small))
                                .font_family(typography.font_ui)
                                .text_color(theme.ink()),
                        )
                        .child(full),
                )
                .into_any_element(),
        )
    }

    fn render_attachments(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let attached: Vec<&composer::FileRef> = self.draft.files.iter().filter(|f| f.attached).collect();
        if attached.is_empty() {
            return None;
        }
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut row = div()
            .id("session-attachments")
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.half));
        for (idx, file) in attached.iter().enumerate() {
            let path = file.path.clone();
            row = row.child(
                div()
                    .id(("session-attachment", idx as u64))
                    .flex()
                    .items_center()
                    .gap(px(spacing.half))
                    .h(px(22.0))
                    .px(px(spacing.one))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .bg(theme.palette.bg_tree_hover)
                    .child(
                        Label::new(file.rel.clone())
                            .text_size(px(typography.fs_tiny))
                            .font_family(typography.font_ui)
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        div()
                            .id(("session-attachment-remove", idx as u64))
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Remove File", &[]))
                            .flex()
                            .items_center()
                            .text_color(theme.ink_faint())
                            .hover(|s| s.text_color(theme.ink()))
                            .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| {
                                pane.remove_attachment(&path, cx);
                            }))
                            .child(Label::new("✕").text_size(px(typography.fs_tiny)).font_family(typography.font_ui)),
                    ),
            );
        }
        Some(row.into_any_element())
    }

    /// The meter's popover (ContextMeter.tsx:137-158 + SessionInfoDetails
    /// :232): the model line, the usage share, the System / User Context
    /// breakdown rows with their shares, and the auto-compact state.
    fn render_context_popover(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let at = self.usage_popover_at?;
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let small = |text: String| {
            Label::new(text)
                .text_size(px(typography.fs_small))
                .font_family(typography.font_ui)
                .text_color(theme.ink_secondary())
        };
        let mut panel = div()
            .id("context-popover")
            .absolute()
            .top(at.y - px(8.0))
            .right(px(spacing.two))
            .w(px(280.0))
            .rounded(px(IslandsTheme::RADIUS.control))
            .bg(theme.palette.bg_island)
            .border(px(1.0))
            .border_color(theme.palette.border)
            .p(px(spacing.two))
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .on_mouse_down_out(cx.listener(|pane, _e: &MouseDownEvent, _w, cx| {
                pane.usage_popover_at = None;
                pane.usage_report = None;
                cx.notify();
            }))
            .child(
                div()
                    .id("context-popover-header")
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(small(tx.tx("Session Info", &[])))
                    .child(
                        div()
                            .id("context-popover-close")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Close", &[]))
                            .on_click(cx.listener(|pane, _e: &ClickEvent, _w, cx| {
                                pane.usage_popover_at = None;
                                pane.usage_report = None;
                                cx.notify();
                            }))
                            .child(
                                Label::new("✕")
                                    .text_size(px(typography.fs_small))
                                    .font_family(typography.font_ui)
                                    .text_color(theme.ink_faint()),
                            ),
                    ),
            );
        match (&self.usage_report, self.usage) {
            (Some(report), _) => {
                if !report.model.is_empty() {
                    panel = panel.child(small(report.model.clone()));
                }
                if let Some((label, _)) = composer::context_meter(Some((report.total_tokens, report.max_tokens)), None)
                {
                    panel = panel.child(small(tx.tx("Context window", &[]) + " " + &label));
                }
                let grouped = composer::group_context_categories(&report.categories);
                for (title, items) in [("System", &grouped.system), ("User Context", &grouped.user_context)] {
                    if items.is_empty() {
                        continue;
                    }
                    panel = panel.child(small(tx.tx(title, &[])));
                    for category in items.iter() {
                        panel = panel.child(
                            div()
                                .id(SharedString::from(format!("context-popover-row-{}", category.name)))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(small(tx.tx(&category.name, &[])))
                                .child(
                                    Label::new(format!(
                                        "{} · {}",
                                        composer::tokens(category.tokens),
                                        composer::context_share_label(category.tokens, report.max_tokens)
                                    ))
                                    .text_size(px(typography.fs_small))
                                    .font_family(typography.font_ui)
                                    .text_color(theme.ink_faint()),
                                ),
                        );
                    }
                }
                // ContextMeter.tsx:317-326: the auto-compact state.
                match (report.is_auto_compact_enabled, report.auto_compact_threshold) {
                    (Some(true), Some(threshold)) => {
                        panel = panel
                            .child(small(tx.tx("Auto-compact at {count} tokens", &[("count", &threshold.to_string())])))
                    }
                    (Some(false), _) => panel = panel.child(small(tx.tx("Auto-compact is off", &[]))),
                    _ => {}
                }
                if let Some(reserved) = report.reserved_tokens.filter(|t| *t > 0) {
                    // ContextMeter.tsx:273-287: the legend label plus the
                    // "{tokens} tokens" tooltip as its count.
                    panel = panel.child(small(
                        tx.tx("Reserved for response", &[])
                            + " · "
                            + &tx.tx("{tokens} tokens", &[("tokens", &reserved.to_string())]),
                    ));
                }
            }
            (None, Some(_)) => panel = panel.child(small(tx.tx("Loading context details…", &[]))),
            (None, None) => panel = panel.child(small(tx.tx("Context details unavailable", &[]))),
        }
        Some(panel.into_any_element())
    }

    /// The find bar (FindBar.tsx:98): the query input with its match count,
    /// previous/next step buttons and Close; Enter steps, Shift-Enter steps
    /// back, Escape closes.
    fn render_find_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let count = self.find_count_label(cx);
        let icon_button = |id: &'static str, label: String, icon: &'static [u8]| {
            div()
                .id(id)
                .role(Role::Button)
                .tab_index(0)
                .aria_label(label)
                .flex()
                .items_center()
                .h(px(24.0))
                .px(px(spacing.one))
                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                .text_color(theme.ink_muted())
                .hover(|s| s.bg(theme.palette.bg_tree_hover))
                .child(Icon::default().data(icon).size(px(12.0)).text_color(theme.ink_muted()))
        };
        div()
            .id("stream-find-bar")
            .flex_none()
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.half))
            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    pane.close_find(window, cx);
                }
            }))
            .child(
                div()
                    .id("stream-find-input-wrap")
                    .flex_1()
                    .min_w_0()
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "enter" {
                            pane.find_step(event.keystroke.modifiers.shift, cx);
                        } else if event.keystroke.key == "escape" {
                            pane.close_find(window, cx);
                        }
                    }))
                    .child(Input::new(&self.find_input).h(px(24.0)).cleanable(false)),
            )
            .child(
                Label::new(count)
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_faint())
                    .font_family(typography.font_ui),
            )
            .child(
                icon_button("stream-find-prev", tx.tx("Previous Occurrence", &[]), CHEVRON_UP_SVG)
                    .on_click(cx.listener(|pane, _e: &ClickEvent, _w, cx| pane.find_step(true, cx))),
            )
            .child(
                icon_button("stream-find-next", tx.tx("Next Occurrence", &[]), CHEVRON_DOWN_SVG)
                    .on_click(cx.listener(|pane, _e: &ClickEvent, _w, cx| pane.find_step(false, cx))),
            )
            .child(
                icon_button("stream-find-close", tx.tx("Close", &[]), CLOSE_SVG)
                    .on_click(cx.listener(|pane, _e: &ClickEvent, window, cx| pane.close_find(window, cx))),
            )
            .into_any_element()
    }

    /// TurnRail (Stream.tsx:1167): one tick per user turn down the right
    /// edge; the active tick carries the accent, a click jumps to its row
    /// (jumpToTurn). The hover preview label rides later with tooltips.
    fn render_turn_rail(&self, turns: &[TurnMarker], active: Option<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = self.theme.clone();
        let tx = i18n::text_catalogs(cx);
        vec![
            div()
                .id("stream-turn-rail")
                .flex_none()
                .flex()
                .flex_col()
                .justify_end()
                .gap(px(2.0))
                .pr(px(2.0))
                .py(px(8.0))
                .aria_label(tx.tx("Conversation turns", &[]))
                .children(turns.iter().map(|turn| {
                    let active_tick = active == Some(turn.row_index);
                    let row_index = turn.row_index;
                    div()
                        .id(("stream-turn-tick", turn.row_index))
                        .role(Role::Button)
                        .tab_index(0)
                        .aria_label(if turn.preview.is_empty() {
                            tx.tx("Turn {turnNumber}", &[("turnNumber", &turn.turn_number.to_string())])
                        } else {
                            format!("#{} {}", turn.turn_number, turn.preview)
                        })
                        .w(px(10.0))
                        .h(px(10.0))
                        .rounded(px(2.0))
                        .bg(if active_tick { theme.accent() } else { theme.palette.fg_muted })
                        .hover(|s| s.bg(theme.accent().opacity(0.6)))
                        .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| {
                            pane.reveal_row(row_index, cx);
                            cx.notify();
                        }))
                }))
                .into_any_element(),
        ]
    }

    /// The composer's completion at the caret (Composer.tsx's `completionAt`):
    /// `None` closes the menu.
    fn completion_at_caret(&self, cx: &App) -> Option<Completion> {
        let text = self.composer.read(cx).value().to_string();
        completion_at(&text, text.len())
    }

    /// The task record the pickers and commands read (SessionComposer's
    /// `task`): the mirror `write_task_overrides` keeps from each
    /// `agent_set_*_overrides` result. The conversation store holds
    /// entries only, so a task never written here stays `None` and the
    /// pickers fall back to their catalog defaults (honest: the shell
    /// session pane has no task-store subscription of its own yet).
    fn task(&self) -> Option<&AgentTask> {
        self.task.as_deref()
    }

    /// `WorkingRow` (WorkingRow.tsx:52-89): the status line at the
    /// conversation's end while the task runs, `None` otherwise.
    /// `isWaitingForNetwork`/`Retrying` are honest-out (the port task
    /// carries no retry bookkeeping yet); the permission gate hides
    /// the row only for card-less asks, which the port renders as
    /// rows that say so themselves.
    fn render_working_row(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let task = self.task()?;
        if !matches!(task.status, ide_agent::AgentStatus::Running | ide_agent::AgentStatus::Starting) {
            return None;
        }
        let entries = self.store.entries(&self.input.task, None)?;
        let user_at = entries.iter().rposition(|e| matches!(e, AgentEntry::User { .. }));
        let turn = &entries[user_at.map_or(0, |i| i + 1)..];
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        // Starting the agent… (WorkingRow.tsx:76)
        let label = if matches!(task.status, ide_agent::AgentStatus::Starting) {
            tx.tx("Starting the agent…", &[])
        } else {
            working_label(turn, &tx)
        };
        // Elapsed since the turn's user message (WorkingRow.tsx:79).
        let elapsed = user_at.and_then(|i| match &entries[i] {
            AgentEntry::User { sent_ms: Some(sent), done_ms: None, .. } => Some(sent),
            _ => None,
        });
        let working = div()
            .id("stream-working-row")
            .role(gpui_kit::gpui::accesskit::Role::Status)
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.half))
            .child(
                Label::new(label)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint())
                    .font_family(typography.font_ui),
            );
        let working = match elapsed {
            Some(since) => working.child(
                Label::new(super::shell_summary::format_duration(now_ms() - since))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint())
                    .font_family(typography.font_ui),
            ),
            None => working,
        };
        Some(working.into_any_element())
    }

    /// The composer's available commands (SessionComposer.tsx:833's
    /// `agentCommands` plus the openPickerCommands of Composer.tsx:758-787,
    /// the three session commands always riding along).
    fn available_commands(&self, tx: &ide_gpui::platform::i18n::TextCatalogs) -> Vec<ide_agent::AgentCommand> {
        let mut out = self.task().map(|t| t.commands.clone()).unwrap_or_default();
        let session = |name: &str, description: String| ide_agent::AgentCommand {
            name: name.to_owned(),
            description,
            hint: None,
            source: ide_agent::AgentCommandSource::Command,
            choices: Vec::new(),
        };
        for extra in [
            session("mcp", tx.tx("Configure MCP servers for this session", &[])),
            session("skills", tx.tx("Configure skills for this session", &[])),
            session("memory", tx.tx("Configure memory and instructions for this session", &[])),
        ] {
            if !out.iter().any(|c| c.name == extra.name) {
                out.push(extra);
            }
        }
        out
    }

    /// Keeps the completion menu in step with the draft
    /// (Composer.tsx:617-637's completion effect).
    fn sync_completion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tx = i18n::text_catalogs(cx);
        let Some(at) = self.completion_at_caret(cx) else {
            self.close_completion(cx);
            return;
        };
        let anchor = self
            .composer
            .read(cx)
            .cursor_layout()
            .map(|(bounds, _)| gpui_kit::Point { x: bounds.origin.x, y: bounds.origin.y + bounds.size.height })
            .unwrap_or(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)));
        self.completion_at = anchor;
        let commands = self.available_commands(&tx);
        let sources = context_sources();
        let weak = std::rc::Rc::new(cx.entity().downgrade());
        let rows = self.completion_menu_rows(&at, &commands, &sources, &tx, &weak);
        if rows.is_empty() {
            self.close_completion(cx);
            return;
        }
        let label = match at {
            Completion::File { .. } => tx.tx("Files", &[]),
            _ => tx.tx("Commands", &[]),
        };
        let menu = PopupMenu::build(window, cx, move |mut menu, _window, _cx| {
            for row in rows {
                menu = menu.item(row);
            }
            menu.accessibility_label(label)
        });
        cx.subscribe(&menu, |pane, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            pane.close_completion(cx);
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.completion = Some(menu);
    }

    /// The completion menu's rows, the Context group over the matched
    /// commands (Composer.tsx:716-745, section headers Commands/Skills).
    fn completion_menu_rows(
        &self,
        at: &Completion,
        commands: &[ide_agent::AgentCommand],
        sources: &[composer::ContextSource],
        tx: &ide_gpui::platform::i18n::TextCatalogs,
        weak: &std::rc::Rc<gpui_kit::WeakEntity<SessionStream>>,
    ) -> Vec<PopupMenuItem> {
        let mut rows = Vec::new();
        match at {
            Completion::File { query, from, to, .. } => {
                let matched = match_context_sources(sources, query);
                if matched.is_empty() {
                    return rows;
                }
                rows.push(PopupMenuItem::label(tx.tx("Context", &[])));
                let from = *from;
                let to = *to;
                for source in matched {
                    let label = format!("@{} - {}", source.id, tx.tx(source.description, &[]));
                    let resolver = source.resolve;
                    let title = source.title;
                    let weak_row = weak.clone();
                    rows.push(PopupMenuItem::new(label).on_click(move |_, window, cx: &mut App| {
                        weak_row.update(cx, |pane, cx| pane.accept_context(title, resolver, from, to, window, cx)).ok();
                    }));
                }
            }
            Completion::Command { query, .. } => {
                let mut source = None;
                for command in match_commands(commands, query) {
                    let next =
                        if command.source == ide_agent::AgentCommandSource::Skill { "Skills" } else { "Commands" };
                    if source != Some(next) {
                        source = Some(next);
                        rows.push(PopupMenuItem::label(tx.tx(next, &[])));
                    }
                    let name = command.name.clone();
                    let description = command.description.clone();
                    let label = if description.is_empty() {
                        format!("/{name}")
                    } else {
                        format!("/{name} - {}", tx.tx(&description, &[]))
                    };
                    let weak_row = weak.clone();
                    rows.push(PopupMenuItem::new(label).on_click(move |_, window, cx: &mut App| {
                        weak_row.update(cx, |pane, cx| pane.accept_command(&name, window, cx)).ok();
                    }));
                }
            }
            _ => {}
        }
        rows
    }

    /// Closes the open completion menu.
    fn close_completion(&mut self, cx: &mut Context<Self>) {
        self.completion = None;
        cx.notify();
    }

    /// A context row's accept (Composer.tsx:886-914): resolve now, replace
    /// the `@query` token, insert the fenced block or the file mentions;
    /// nothing to add keeps the token removed (the TS also posts a
    /// notification with the source title; the shell's toast surface is
    /// main.rs's, out of this pane's reach).
    fn accept_context(
        &mut self,
        title: &'static str,
        resolver: fn(&ContextSourceInputs) -> Option<AgentContext>,
        from: usize,
        to: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_completion(cx);
        let inputs = self.context_inputs(cx);
        let text = self.composer.read(cx).value().to_string();
        let (byte_from, byte_to) = (utf16_to_byte(&text, from), utf16_to_byte(&text, to));
        let replacement = match resolver(&inputs) {
            Some(AgentContext::Block { info, text }) => Some(fenced(&text, &info)),
            Some(AgentContext::Files { paths }) => {
                let mut known: std::collections::BTreeSet<String> =
                    self.draft.files.iter().map(|f| f.rel.clone()).collect();
                let mut mentions = Vec::new();
                for path in paths {
                    let rel = path.to_string_lossy().to_string();
                    if rel != "." && !rel.contains(char::is_whitespace) && known.insert(rel.clone()) {
                        self.draft.files.push(composer::FileRef {
                            path: path.to_string_lossy().to_string(),
                            rel: rel.clone(),
                            attached: true,
                        });
                        mentions.push(mention_of(&rel, None));
                    }
                }
                (!mentions.is_empty()).then(|| format!("{} ", mentions.join(" ")))
            }
            None => None,
        };
        let insert = replacement.unwrap_or_default();
        let mut next = String::new();
        next.push_str(&text[..byte_from]);
        next.push_str(&insert);
        next.push_str(&text[byte_to..]);
        let caret = byte_from + insert.len();
        self.draft.text = next.clone();
        self.composer.update(cx, |state, cx| {
            state.set_value(next, window, cx);
            state.set_selected_range(caret..caret, cx);
        });
        let _ = title;
        cx.notify();
    }

    /// A command row's accept (Composer.tsx:969-993): the three session
    /// commands clear the token and open their picker; anything else
    /// completes as `/name ` (applyCompletion).
    fn accept_command(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.completion_at_caret(cx) else {
            self.close_completion(cx);
            return;
        };
        let family = match name {
            "mcp" => Some(PickerFamily::Mcp),
            "skills" => Some(PickerFamily::Skills),
            "memory" => Some(PickerFamily::Memory),
            _ => None,
        };
        if let Some(family) = family {
            self.replace_completion_span(&at, "", window, cx);
            self.close_completion(cx);
            let anchor = self.completion_at;
            self.open_picker(family, anchor, window, cx);
            return;
        }
        let insert = format!("/{name} ");
        let (next, caret) = {
            let text = self.composer.read(cx).value().to_string();
            apply_completion(&text, &at, &insert)
        };
        self.close_completion(cx);
        self.draft.text = next.clone();
        self.composer.update(cx, |state, cx| {
            state.set_value(next, window, cx);
            state.set_selected_range(caret..caret, cx);
        });
        cx.notify();
    }

    /// Replaces the completion's UTF-16 span with `insert`.
    fn replace_completion_span(&mut self, at: &Completion, insert: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value().to_string();
        let (from, to) = at.range();
        let (byte_from, byte_to) = (utf16_to_byte(&text, from), utf16_to_byte(&text, to));
        let mut next = String::new();
        next.push_str(&text[..byte_from]);
        next.push_str(insert);
        next.push_str(&text[byte_to..]);
        let caret = byte_from + insert.len();
        self.draft.text = next.clone();
        self.composer.update(cx, |state, cx| {
            state.set_value(next, window, cx);
            state.set_selected_range(caret..caret, cx);
        });
        cx.notify();
    }

    /// What the context sources read. The stream pane owns none of the
    /// Problems or Terminal state, so `@problems` and `@terminal` resolve
    /// to Nothing to add honestly until those panes grow a shared store;
    /// `@changes` reads the host `vcsStatus` (agents/index.ts:124) live
    /// and env-gated like review.rs: the fetch runs on the host runtime,
    /// a failure leaves the source empty.
    fn context_inputs(&self, _cx: &App) -> ContextSourceInputs {
        ContextSourceInputs::default()
    }

    /// Opens the family's session picker (SessionComposer.tsx:903-937's
    /// Mcp/Skills/Memory pickers): fetches the family's catalog on the
    /// host runtime, builds the toggle rows over the task's overrides.
    fn open_picker(
        &mut self,
        family: PickerFamily,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.picker.is_some() {
            self.close_picker(cx);
            return;
        }
        self.add_menu = None;
        self.picker_at = position;
        self.picker_family = Some(family);
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let provider = self.task().map(|t| t.provider.clone()).unwrap_or_default();
        cx.notify();
        self._pickers = Some(cx.spawn_in(window, async move |this, cx| {
            let result = runtime
                .spawn(load_picker_catalog(host, family, provider))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update_in(cx, |pane, window, cx| {
                pane.build_picker(family, result, window, cx);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Builds the family's picker PopupMenu: one toggle row per item over
    /// the task's current overrides; a toggle writes the task's override
    /// set through `agent_set_*_overrides` (SessionComposer.tsx:908-939's
    /// setTaskMcpOverrides family).
    fn build_picker(
        &mut self,
        family: PickerFamily,
        catalog: ide_core::IdeResult<PickerCatalog>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tx = i18n::text_catalogs(cx);
        let weak = std::rc::Rc::new(cx.entity().downgrade());
        let mut rows = Vec::new();
        let catalog = match catalog {
            Ok(catalog) => Some(catalog),
            Err(_) => {
                rows.push(PopupMenuItem::label(tx.tx("Context details unavailable", &[])));
                None
            }
        };
        if let Some(catalog) = &catalog {
            let task = self.input.task.clone();
            let provider = self.task().map(|t| t.provider.clone()).unwrap_or_default();
            match family {
                PickerFamily::Mcp => {
                    rows.push(PopupMenuItem::label(tx.tx("Session MCP Servers", &[])));
                    let overrides = self.task().map(|t| t.mcp_overrides.clone()).unwrap_or_default();
                    let resolved = super::pickers::resolve_session_mcp(
                        &catalog.mcp_servers,
                        &catalog.mcp_sources,
                        catalog.ide_mcp_enabled,
                        &provider,
                        &overrides,
                    );
                    for item in resolved.rows {
                        if item.locked {
                            rows.push(PopupMenuItem::new(item.name.clone()).disabled(true));
                            continue;
                        }
                        let name = item.name.clone();
                        let default_enabled = item.default_enabled;
                        let weak_row = weak.clone();
                        let task_row = task.clone();
                        rows.push(PopupMenuItem::new(item.name.clone()).checked(item.enabled).on_click(
                            move |_, _window, cx: &mut App| {
                                weak_row
                                    .update(cx, |pane, cx| {
                                        let current = pane.task().map(|t| t.mcp_overrides.clone()).unwrap_or_default();
                                        let enabled = current.get(&name).copied().unwrap_or(default_enabled);
                                        let next = next_mcp_overrides(&current, &name, default_enabled, !enabled);
                                        pane.write_task_mcp_overrides(&task_row, next, cx);
                                        pane.close_picker(cx);
                                    })
                                    .ok();
                            },
                        ));
                    }
                }
                PickerFamily::Skills => {
                    rows.push(PopupMenuItem::label(tx.tx("Session Skills", &[])));
                    let overrides = self.task().map(|t| t.skill_overrides.clone()).unwrap_or_default();
                    for item in super::pickers::resolve_session_skills(&catalog.skills, &overrides) {
                        if item.locked {
                            rows.push(PopupMenuItem::new(item.name.clone()).disabled(true));
                            continue;
                        }
                        let name = item.name.clone();
                        let default_mode = item.default_mode;
                        let enabled = item.mode != AgentSkillMode::Off;
                        let weak_row = weak.clone();
                        let task_row = task.clone();
                        rows.push(PopupMenuItem::new(item.name.clone()).checked(enabled).on_click(
                            move |_, _window, cx: &mut App| {
                                weak_row
                                    .update(cx, |pane, cx| {
                                        let current =
                                            pane.task().map(|t| t.skill_overrides.clone()).unwrap_or_default();
                                        let next = next_skill_overrides(&current, &name, default_mode, !enabled);
                                        pane.write_task_skill_overrides(&task_row, next, cx);
                                        pane.close_picker(cx);
                                    })
                                    .ok();
                            },
                        ));
                    }
                }
                PickerFamily::Memory => {
                    rows.push(PopupMenuItem::label(tx.tx("Session Memory", &[])));
                    let resolved = super::pickers::resolve_session_memory(
                        &catalog.memory,
                        &provider,
                        self.task().and_then(|t| t.memory_overrides.as_deref()),
                    );
                    if resolved.supports_session_auto_control {
                        for mode in [
                            AutoMemoryMode::Inherit,
                            AutoMemoryMode::ReadWrite,
                            AutoMemoryMode::ReadOnly,
                            AutoMemoryMode::Off,
                        ]
                        .into_iter()
                        .filter(|m| resolved.supported_modes.contains(m) || *m == AutoMemoryMode::Inherit)
                        {
                            let next = mode;
                            let default = resolved.default_auto_memory;
                            let weak_row = weak.clone();
                            let task_row = task.clone();
                            rows.push(
                                PopupMenuItem::new(
                                    tx.tx(super::memory::auto_memory_mode_label(next, &resolved.supported_modes), &[]),
                                )
                                .checked(resolved.auto_memory == next)
                                .on_click(move |_, _window, cx: &mut App| {
                                    weak_row
                                        .update(cx, |pane, cx| {
                                            let overrides = next_auto_memory_override(default, next);
                                            pane.write_task_memory_overrides(&task_row, overrides, cx);
                                            pane.close_picker(cx);
                                        })
                                        .ok();
                                }),
                            );
                        }
                    } else {
                        rows.push(PopupMenuItem::label(
                            tx.tx("Instruction files are loaded directly by this agent.", &[]),
                        ));
                    }
                }
            }
        }
        let menu = PopupMenu::build(window, cx, move |mut menu, _window, _cx| {
            for row in rows {
                menu = menu.item(row);
            }
            menu
        });
        cx.subscribe(&menu, |pane, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            pane.close_picker(cx);
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.picker = Some(menu);
        self.picker_family = Some(family);
        cx.notify();
    }

    /// Closes the open picker.
    fn close_picker(&mut self, cx: &mut Context<Self>) {
        self.picker = None;
        self.picker_family = None;
        cx.notify();
    }

    /// `agent_set_mcp_overrides` (SessionComposer.tsx:908's onChange), on
    /// the host runtime; the returned task folds into the store.
    fn write_task_mcp_overrides(&mut self, task: &str, overrides: BTreeMap<String, bool>, cx: &mut Context<Self>) {
        self.write_task_overrides(task, cx, move |host, task| {
            ide_host::ops::agent::agent_set_mcp_overrides(host, WindowRegistry::MAIN, task, overrides)
                .map(|task| Box::new(task))
        });
    }

    /// `agent_set_skill_overrides`.
    fn write_task_skill_overrides(
        &mut self,
        task: &str,
        overrides: BTreeMap<String, AgentSkillMode>,
        cx: &mut Context<Self>,
    ) {
        self.write_task_overrides(task, cx, move |host, task| {
            ide_host::ops::agent::agent_set_skill_overrides(host, WindowRegistry::MAIN, task, overrides)
                .map(|task| Box::new(task))
        });
    }

    /// `agent_set_memory_overrides`.
    fn write_task_memory_overrides(&mut self, task: &str, overrides: AgentMemoryOverrides, cx: &mut Context<Self>) {
        self.write_task_overrides(task, cx, move |host, task| {
            ide_host::ops::agent::agent_set_memory_overrides(host, WindowRegistry::MAIN, task, overrides)
                .map(|task| Box::new(task))
        });
    }

    /// The three `agent_set_*_overrides` calls share one shape: run on the
    /// host runtime, fold the returned task into the store, keep the
    /// spawn in `Option<Task<()>>`.
    fn write_task_overrides(
        &mut self,
        task: &str,
        cx: &mut Context<Self>,
        write: impl FnOnce(&Arc<Host>, String) -> ide_core::IdeResult<Box<AgentTask>> + Send + 'static,
    ) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = task.to_owned();
        cx.notify();
        self._pickers = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { write(&host, task) })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                if let Ok(task) = result {
                    pane.task = Some(task);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// The + button's Add Context menu (Composer.tsx:2010-2022 with
    /// SessionComposer.tsx:839-841's addMenu rows): the three session
    /// picker entries. Reference a File / Attach Image / Stash Draft stay
    /// out (no file picker, image slice or stash surface on this pane
    /// yet, honest gap).
    fn open_add_menu(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.add_menu.is_some() {
            self.add_menu = None;
            cx.notify();
            return;
        }
        let tx = i18n::text_catalogs(cx);
        let add_labels = [
            (tx.tx("MCP Servers…", &[]).to_string(), PickerFamily::Mcp),
            (tx.tx("Skills…", &[]).to_string(), PickerFamily::Skills),
            (tx.tx("Memory…", &[]).to_string(), PickerFamily::Memory),
        ];
        let add_label = tx.tx("Add Context", &[]).to_string();
        self.add_menu_at = position;
        let weak = std::rc::Rc::new(cx.entity().downgrade());
        let menu = PopupMenu::build(window, cx, move |mut menu, _window, _cx| {
            for (label, family) in add_labels {
                let weak_row = weak.clone();
                menu = menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx: &mut App| {
                    weak_row
                        .update(cx, |pane, cx| {
                            pane.add_menu = None;
                            let at = pane.add_menu_at;
                            pane.open_picker(family, at, window, cx);
                        })
                        .ok();
                }));
            }
            menu.accessibility_label(add_label)
        });
        cx.subscribe(&menu, |pane, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            pane.add_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.add_menu = Some(menu);
        cx.notify();
    }

    /// Folds the kit input's text into the draft (Composer.tsx's controlled
    /// `text` state).
    fn sync_draft(&mut self, cx: &App) {
        self.draft.text = self.composer.read(cx).value().to_string();
    }
}

/// The file name of a path (the TS `basename` helper used by the tool
/// head's folder tag).
fn basename(path: &str) -> &str {
    let normalized = path.trim_end_matches(['/', '\\']);
    match normalized.rsplit_once(['/', '\\']) {
        Some((_, base)) => base,
        None => normalized,
    }
}

/// `WorkingLabel` (WorkingRow.tsx:95-102): what the turn's latest
/// output says the agent is doing, `activityOf` (workingStatus.ts:44-59)
/// mapped through `ACTIVITY_STATUS`; a running `execute` names its
/// program instead (shellCommand.ts:24-34).
fn working_label(turn: &[AgentEntry], tx: &ide_gpui::platform::i18n::TextCatalogs) -> String {
    let Some(last) = turn.last() else { return tx.tx("Working…", &[]) };
    match last {
        AgentEntry::Thought { .. } => tx.tx("Thinking…", &[]),
        AgentEntry::Agent { .. } => tx.tx("Writing…", &[]),
        AgentEntry::Subagent { status, .. }
            if matches!(
                status,
                ide_agent::AgentSubagentStatus::Running | ide_agent::AgentSubagentStatus::NeedsInput
            ) =>
        {
            tx.tx("Running a subagent…", &[])
        }
        AgentEntry::Tool { kind, status, command, .. }
            if matches!(status, AgentToolStatus::Pending | AgentToolStatus::Running) =>
        {
            if kind == "execute" {
                if let Some(program) = command.as_deref().and_then(super::shell_summary::command_program) {
                    return tx.tx("Running {program}…", &[("program", &program)]);
                }
            }
            match kind.as_str() {
                "read" => tx.tx("Reading…", &[]),
                "edit" => tx.tx("Editing…", &[]),
                "delete" => tx.tx("Deleting…", &[]),
                "move" => tx.tx("Moving files…", &[]),
                "search" => tx.tx("Searching…", &[]),
                "fetch" => tx.tx("Fetching…", &[]),
                "think" => tx.tx("Thinking…", &[]),
                _ => tx.tx("Working…", &[]),
            }
        }
        _ => tx.tx("Working…", &[]),
    }
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or_default()
}

/// FindBar step buttons (FindBar.tsx's lucide chevron-up/down and close).
const CHEVRON_UP_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 15 6-6 6 6"/></svg>"#;
const CHEVRON_DOWN_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;
const CLOSE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"#;
/// The BackgroundTasks strip's chevron and stop (SessionComposer.tsx:1038,
/// :1043's lucide icons).
const CHEVRON_RIGHT_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;
const STOP_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="6" y="6" width="12" height="12" rx="2"/></svg>"#;

#[cfg(test)]
mod tests {
    use super::*;
    use ide_agent::{AgentQuestion, AgentQuestionOption, AgentToolDiff};
    use ide_core::IpcPath;
    use std::path::PathBuf;

    fn user(text: &str) -> AgentEntry {
        AgentEntry::User {
            text: text.to_owned(),
            attachments: Vec::new(),
            images: Vec::new(),
            sent_ms: None,
            done_ms: None,
            steered: false,
            recovery: None,
            retry_attempt: None,
            turn_summary: None,
        }
    }

    fn agent(text: &str) -> AgentEntry {
        AgentEntry::Agent { text: text.to_owned() }
    }

    fn thought(text: &str) -> AgentEntry {
        AgentEntry::Thought { text: text.to_owned(), started_ms: None }
    }

    fn tool(id: &str, kind: &str, diffs: Vec<AgentToolDiff>) -> AgentEntry {
        AgentEntry::Tool {
            id: id.to_owned(),
            title: format!("{kind} something"),
            kind: kind.to_owned(),
            status: AgentToolStatus::Completed,
            locations: Vec::new(),
            images: Vec::new(),
            output: None,
            diffs,
            started_ms: None,
            ended_ms: None,
            command: None,
        }
    }

    fn diff(path: &str, added: u32, removed: u32) -> AgentToolDiff {
        AgentToolDiff { path: IpcPath(PathBuf::from(path)), added, removed }
    }

    fn shell_tool() -> AgentEntry {
        tool("shell-1", "execute", Vec::new())
    }

    fn entry_event(task: &str, index: u32, entry: AgentEntry) -> AgentEvent {
        AgentEvent::Entry { task: task.to_owned(), subagent: None, index, entry }
    }

    fn append_event(task: &str, index: u32, from: u32, text: &str) -> AgentEvent {
        AgentEvent::Append { task: task.to_owned(), subagent: None, index, from, text: text.to_owned() }
    }

    fn tool_output_event(task: &str, index: u32, from: u32, text: &str) -> AgentEvent {
        AgentEvent::ToolOutput { task: task.to_owned(), subagent: None, index, from, text: text.to_owned() }
    }

    #[test]
    fn process_entries_are_thoughts_and_non_shell_tools() {
        assert!(is_process_entry(&thought("hmm")));
        assert!(is_process_entry(&tool("t1", "read", Vec::new())));
        assert!(!is_process_entry(&shell_tool()));
        assert!(!is_process_entry(&user("hi")));
        assert!(!is_process_entry(&agent("hi")));
    }

    #[test]
    fn live_tool_flags_running_non_shell_calls() {
        let mut running = tool("t1", "read", Vec::new());
        if let AgentEntry::Tool { status, .. } = &mut running {
            *status = AgentToolStatus::Running;
        }
        assert!(live_tool(&running));
        assert!(!live_tool(&tool("t1", "read", Vec::new())));
        let mut shell_running = shell_tool();
        if let AgentEntry::Tool { status, .. } = &mut shell_running {
            *status = AgentToolStatus::Running;
        }
        assert!(!live_tool(&shell_running));
    }

    #[test]
    fn rows_fold_process_runs_and_keep_messages() {
        let entries = vec![
            user("fix it"),
            thought("plan"),
            tool("t1", "read", Vec::new()),
            tool("t2", "edit", vec![diff("a.rs", 2, 1)]),
            agent("done"),
        ];
        let rows = conversation_rows(&entries, 0, true);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].index(), 0);
        assert!(matches!(rows[0], ConversationRow::Entry { .. }));
        assert!(matches!(rows[1], ConversationRow::Process { ref entries, .. } if entries.len() == 3));
        assert!(matches!(rows[2], ConversationRow::Entry { index: 4, .. }));
    }

    #[test]
    fn lone_process_entry_stays_an_entry_row() {
        let entries = vec![user("hi"), thought("hmm")];
        let rows = conversation_rows(&entries, 0, true);
        assert_eq!(rows.len(), 2);
        assert!(matches!(rows[1], ConversationRow::Entry { index: 1, .. }));
    }

    #[test]
    fn ungrouped_rows_are_plain_entries() {
        let entries = vec![thought("a"), thought("b")];
        let rows = conversation_rows(&entries, 0, false);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| matches!(r, ConversationRow::Entry { .. })));
    }

    #[test]
    fn row_entries_flatten_process_runs() {
        let entries = vec![thought("a"), tool("t1", "read", Vec::new())];
        let rows = conversation_rows(&entries, 0, true);
        assert_eq!(rows[0].entries().len(), 2);
    }

    #[test]
    fn from_slice_shifts_indexes() {
        let entries = vec![user("1"), user("2"), thought("3"), thought("4"), agent("5")];
        let rows = conversation_rows(&entries, 2, true);
        assert!(matches!(rows[0], ConversationRow::Process { index: 2, .. }));
        assert_eq!(rows[1].index(), 4);
    }

    #[test]
    fn empty_and_out_of_range_slices_render_nothing() {
        assert!(conversation_rows(&[], 0, true).is_empty());
        assert!(conversation_rows(&[user("a")], 5, true).is_empty());
    }

    #[test]
    fn history_start_keeps_leading_run_intact() {
        // 5 messages then 3 thoughts; a cap of 3 lands at the first thought
        // and walks back while both sides are process entries.
        let entries: Vec<AgentEntry> =
            (0..8).map(|i| if i < 5 { user(&i.to_string()) } else { thought(&i.to_string()) }).collect();
        assert_eq!(history_start(&entries, 3), 5);
        // A cap covering everything stays at 0.
        assert_eq!(history_start(&entries, 10), 0);
    }

    #[test]
    fn summarize_work_counts_kinds_and_unique_edits() {
        let entries = [
            thought("a"),
            tool("t1", "read", Vec::new()),
            tool("t2", "edit", vec![diff("a.rs", 3, 1)]),
            tool("t3", "edit", vec![diff("a.rs", 2, 2), diff("b.rs", 1, 0)]),
            tool("t4", "execute", Vec::new()),
            AgentEntry::Subagent {
                id: "s1".to_owned(),
                title: None,
                description: None,
                status: ide_agent::AgentSubagentStatus::Done,
                error: None,
                prompt: None,
                reply: None,
                tools: 0,
                activity: None,
                started_ms: 0.0,
                ended_ms: None,
                cancellable: false,
            },
        ];
        let s = summarize_work(entries.iter());
        assert_eq!(s.thoughts, 1);
        assert_eq!(s.read, 1);
        assert_eq!(s.edited, 2);
        assert_eq!(s.run, 1);
        assert_eq!(s.subagents, 1);
        assert_eq!(s.added, 6);
        assert_eq!(s.removed, 3);
    }

    #[test]
    fn edit_without_diffs_falls_back_to_locations() {
        let mut located = tool("t1", "edit", Vec::new());
        if let AgentEntry::Tool { locations, .. } = &mut located {
            locations.push(IpcPath(PathBuf::from("c.rs")));
        }
        let s = summarize_work(std::iter::once(&located));
        assert_eq!(s.edited, 1);
    }

    #[test]
    fn work_parts_singular_and_plural_keys() {
        let one = WorkSummary { edited: 1, ..Default::default() };
        assert_eq!(work_parts(&one), vec![("Edited 1 file", 1)]);
        let many = WorkSummary { edited: 3, run: 2, ..Default::default() };
        assert_eq!(work_parts(&many), vec![("Edited {count} files", 3), ("Ran {count} commands", 2)]);
    }

    #[test]
    fn work_summary_keys_caps_at_two_and_folds_the_rest() {
        // workSummaryText (ProcessRows.tsx:9-21): top 2 clauses, the rest
        // as one "other actions" clause.
        let few = WorkSummary { edited: 1, run: 1, ..Default::default() };
        assert_eq!(work_summary_keys(&few), vec![("Edited 1 file", 1), ("Ran 1 command", 1)]);
        let many = WorkSummary { edited: 2, run: 1, read: 3, ..Default::default() };
        assert_eq!(
            work_summary_keys(&many),
            vec![("Edited {count} files", 2), ("Ran 1 command", 1), ("{count} other actions", 3)]
        );
        let rest_one = WorkSummary { edited: 2, run: 3, read: 1, ..Default::default() };
        assert_eq!(
            work_summary_keys(&rest_one),
            vec![("Edited {count} files", 2), ("Ran {count} commands", 3), ("1 other action", 1)]
        );
    }

    #[test]
    fn format_duration_matches_the_ts_shape() {
        assert_eq!(format_duration(12.0), "12ms");
        assert_eq!(format_duration(0.0), "0ms");
        assert_eq!(format_duration(3_400.0), "3s");
        assert_eq!(format_duration(125_000.0), "2m 05s");
        assert_eq!(format_duration(3_900_000.0), "1h 05m");
    }

    #[test]
    fn run_duration_spans_first_start_to_last_end() {
        // timeline.ts runDuration: earliest start to latest end.
        let mut a = tool("t1", "read", Vec::new());
        let mut b = tool("t2", "execute", Vec::new());
        if let AgentEntry::Tool { started_ms, ended_ms, .. } = &mut a {
            *started_ms = Some(1_000.0);
            *ended_ms = Some(2_000.0);
        }
        if let AgentEntry::Tool { started_ms, ended_ms, .. } = &mut b {
            *started_ms = Some(2_500.0);
            *ended_ms = Some(4_500.0);
        }
        let entries = [IndexedEntry { index: 0, entry: a }, IndexedEntry { index: 1, entry: b }];
        assert_eq!(run_duration(&entries), Some(3_500.0));
        assert!(!live_tool(&tool("t3", "read", Vec::new())));
        let unfinished = [IndexedEntry { index: 0, entry: tool("t4", "read", Vec::new()) }];
        assert_eq!(run_duration(&unfinished), None, "no end timestamp yet");
    }

    #[test]
    fn run_plan_steps_tracks_latest_plan_per_turn() {
        // runPlans (Stream.tsx:873-897): a plan labels every later process
        // run of its turn; a new user message flushes.
        let plan = |statuses: &[&str]| AgentEntry::Plan {
            items: statuses
                .iter()
                .map(|s| ide_agent::AgentPlanItem { content: s.to_string(), status: s.to_string() })
                .collect(),
        };
        let run = |i: usize, e: AgentEntry| ConversationRow::Process {
            index: i,
            entries: vec![IndexedEntry { index: i, entry: e }],
        };
        let tool_a = tool("t1", "read", Vec::new());
        let entries = [user("hi"), plan(&["completed", "pending"]), tool_a.clone(), user("again"), tool_a];
        let rows = vec![
            ConversationRow::Entry { index: 0, entry: entries[0].clone() },
            ConversationRow::Entry { index: 1, entry: entries[1].clone() },
            run(2, entries[2].clone()),
            ConversationRow::Entry { index: 3, entry: entries[3].clone() },
            run(4, entries[4].clone()),
        ];
        assert_eq!(run_plan_steps(&rows), vec![(2, (1, 2))]);
    }

    #[test]
    fn upsert_entry_replaces_and_appends() {
        let mut entries = vec![user("a")];
        assert!(upsert_entry(&mut entries, 0, user("b")));
        assert!(matches!(&entries[0], AgentEntry::User { text, .. } if text == "b"));
        assert!(upsert_entry(&mut entries, 1, agent("reply")));
        assert_eq!(entries.len(), 2);
        assert!(!upsert_entry(&mut entries, 3, user("gap")));
        assert_eq!(entries.len(), 2);
    }

    #[test]
    fn append_event_grows_agent_text() {
        let mut store = ConversationStore::new();
        store.seed("t1", None, vec![agent("Hel")]);
        assert_eq!(store.apply("t1", None, &append_event("t1", 0, 3, "lo")), Some(true));
        assert!(matches!(store.entries("t1", None).unwrap()[0], AgentEntry::Agent { ref text, .. } if text == "Hello"));
    }

    #[test]
    fn append_with_gap_fails_and_asks_reload() {
        let mut store = ConversationStore::new();
        store.seed("t1", None, vec![agent("Hi")]);
        assert_eq!(store.apply("t1", None, &append_event("t1", 0, 10, "x")), Some(false));
    }

    #[test]
    fn tool_output_append_targets_output() {
        let mut store = ConversationStore::new();
        store.seed("t1", None, vec![tool("t1", "execute", Vec::new())]);
        assert_eq!(store.apply("t1", None, &tool_output_event("t1", 0, 0, "$ ls")), Some(true));
        assert!(matches!(
            store.entries("t1", None).unwrap()[0],
            AgentEntry::Tool { ref output, .. } if output.as_deref() == Some("$ ls")
        ));
    }

    #[test]
    fn stale_shorter_entry_event_is_ignored() {
        let mut store = ConversationStore::new();
        store.seed("t1", None, vec![agent("Hello world")]);
        // The loaded copy already holds more: keep it (store.ts:672).
        assert_eq!(store.apply("t1", None, &entry_event("t1", 0, agent("Hello"))), Some(true));
        assert!(
            matches!(store.entries("t1", None).unwrap()[0], AgentEntry::Agent { ref text, .. } if text == "Hello world")
        );
    }

    #[test]
    fn truncated_cuts_the_conversation() {
        let mut store = ConversationStore::new();
        store.seed("t1", None, vec![user("a"), agent("b"), user("c")]);
        let event = AgentEvent::Truncated { task: "t1".to_owned(), length: 2 };
        assert_eq!(store.apply("t1", None, &event), Some(true));
        assert_eq!(store.entries("t1", None).unwrap().len(), 2);
    }

    #[test]
    fn unloaded_conversation_ignores_events() {
        let mut store = ConversationStore::new();
        assert_eq!(store.apply("t1", None, &entry_event("t1", 0, user("hi"))), None);
        assert!(store.entries("t1", None).is_none());
    }

    #[test]
    fn subagent_conversations_key_apart() {
        let mut store = ConversationStore::new();
        store.seed("t1", None, vec![agent("main")]);
        store.seed("t1", Some("sub"), vec![agent("sub")]);
        assert!(matches!(store.entries("t1", None).unwrap()[0], AgentEntry::Agent { ref text, .. } if text == "main"));
        assert!(
            matches!(store.entries("t1", Some("sub")).unwrap()[0], AgentEntry::Agent { ref text, .. } if text == "sub")
        );
        // A subagent event does not touch the main conversation.
        let event = AgentEvent::Append {
            task: "t1".to_owned(),
            subagent: Some("sub".to_owned()),
            index: 0,
            from: 3,
            text: " it".to_owned(),
        };
        assert_eq!(store.apply("t1", Some("sub"), &event), Some(true));
        assert!(
            matches!(store.entries("t1", Some("sub")).unwrap()[0], AgentEntry::Agent { ref text, .. } if text == "sub it")
        );
    }

    #[test]
    fn question_answer_builds_json_object() {
        let questions = vec![
            AgentQuestion {
                answer_key: Some("q1".to_owned()),
                header: "Pick".to_owned(),
                question: "Which one?".to_owned(),
                multi_select: false,
                options: vec![
                    AgentQuestionOption { label: "A".to_owned(), description: String::new(), preview: None },
                    AgentQuestionOption { label: "B".to_owned(), description: String::new(), preview: None },
                ],
            },
            AgentQuestion {
                answer_key: None,
                header: "Free".to_owned(),
                question: "Why?".to_owned(),
                multi_select: true,
                options: vec![AgentQuestionOption { label: "C".to_owned(), description: String::new(), preview: None }],
            },
        ];
        let json = question_answer(&questions, &[vec!["A".to_owned()], vec!["C".to_owned()]]).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["q1"], serde_json::json!(["A"]));
        assert_eq!(value["Why?"], serde_json::json!(["C"]));
        // An empty pick cannot submit.
        assert_eq!(question_answer(&questions, &[vec!["A".to_owned()], Vec::new()]), None);
        // A mismatched answer count cannot submit.
        assert_eq!(question_answer(&questions, &[vec!["A".to_owned()]]), None);
    }

    #[test]
    fn grown_follows_utf16_anchored_text() {
        assert_eq!(grown("Hel", 3, "lo").unwrap(), "Hello");
        assert_eq!(grown("Hello", 3, "lo").unwrap(), "Hello");
        assert_eq!(grown("Hi", 5, "x"), None);
        // The copy already holds part of it.
        assert_eq!(grown("Hello", 3, "lo world").unwrap(), "Hello world");
    }

    #[test]
    fn thought_preview_strips_markdown_emphasis() {
        // thoughtPreview (toolEntries.tsx:29): first non-blank line, no
        // heading/bullet markers, no emphasis characters.
        assert_eq!(thought_preview("# Plan\nnext"), "Plan");
        assert_eq!(thought_preview("- check *the* file"), "check the file");
        assert_eq!(thought_preview("  \n`code` _here_"), "code here");
        assert_eq!(thought_preview(""), "");
    }

    #[test]
    fn diff_line_kind_and_looks_like_diff() {
        assert!(looks_like_diff("@@ -1 +1 @@\n+a"));
        assert!(looks_like_diff("+++ b/a.rs"));
        assert!(!looks_like_diff("plain output"));
        assert_eq!(diff_line_kind("+a"), DiffLine::Add);
        assert_eq!(diff_line_kind("-b"), DiffLine::Delete);
        assert_eq!(diff_line_kind("@@ -1 +1 @@"), DiffLine::Hunk);
        assert_eq!(diff_line_kind("+++ b/a.rs"), DiffLine::Context);
        assert_eq!(diff_line_kind("--- a/a.rs"), DiffLine::Context);
        assert_eq!(diff_line_kind(" context"), DiffLine::Context);
    }

    #[test]
    fn find_all_is_case_insensitive_with_all_offsets() {
        // findAll, conversation.ts:192.
        assert_eq!(find_all("aA bA", "a"), vec![0, 1, 4]);
        assert_eq!(find_all("hello", ""), Vec::<usize>::new());
        assert_eq!(find_all("abab", "abab"), vec![0]);
    }

    #[test]
    fn transcript_find_matches_cover_rows_and_tool_output() {
        let mut entries = vec![
            user("fix the test"),
            thought("the plan mentions the test"),
            tool("t1", "edit", vec![diff("a.rs", 1, 0)]),
            agent("fixed the test"),
        ];
        if let AgentEntry::Tool { output, .. } = &mut entries[2] {
            *output = Some("the test output".to_owned());
        }
        let rows = conversation_rows(&entries, 0, true);
        let matches = transcript_find_matches(&rows, "the test");
        let row_indexes: Vec<usize> = matches.iter().map(|(row, _)| *row).collect();
        // The folded run (thought + tool) is row 1; the plain rows 0 and 3.
        assert!(row_indexes.contains(&0) && row_indexes.contains(&1) && row_indexes.contains(&3));
        assert!(matches.iter().any(|(_, hits)| hits.len() == 1));
        assert!(transcript_find_matches(&rows, "").is_empty());
    }

    #[test]
    fn user_turns_number_non_steered_user_rows_with_previews() {
        // userTurns, Stream.tsx:916: steered messages are not turn starts.
        let mut steered = user("first");
        if let AgentEntry::User { steered: s, .. } = &mut steered {
            *s = true;
        }
        let long = "x".repeat(90);
        let entries = vec![user("one"), agent("mid"), steered, user(&long)];
        let rows = conversation_rows(&entries, 0, true);
        let turns = user_turns(&rows);
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0], TurnMarker { row_index: 0, turn_number: 1, preview: "one".to_owned() });
        assert_eq!(turns[1].row_index, 3);
        assert_eq!(turns[1].turn_number, 2);
        assert_eq!(turns[1].preview.chars().count(), 80);
    }
}
