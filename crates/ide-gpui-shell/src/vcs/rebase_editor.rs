//! Interactive rebase (rebase_editor host bridge): the plan dialog over
//! `vcs_rebase_with_editor` prompts (RebaseEdit kind Plan) with per-row
//! actions pick/reword/edit/squash/fixup/drop and reorder, the commit
//! message editor for reword steps (kind Message), and the reword drafts
//! riding the reply's `rewords` map. The running-rebase state machine is
//! merge.rs's banner (do not fork it): this overlay only STARTS the
//! operation and answers editor prompts.

use super::ROW_HEIGHT;
use super::clone::CloneOutputQueue;
use super::remote::{dialog_heading, field_label, i18n_catalog};
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, Styled, Task, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

/// Overlay geometry, the merge overlay's card.
pub const PANEL_WIDTH: f32 = 560.0;

// ---- pure plan model (rebasePlan.ts) ----

/// One plan row's editable op (RebaseRow minus the commit display). The
/// fixup flag and the message compare by hand (RebaseFixupMessage has
/// no derives).
#[derive(Clone)]
pub struct RebaseRow {
    pub action: RebaseAction,
    /// Fixup with replace/edit message flag, RebaseTodoRow's fixupMessage.
    pub fixup_message: Option<ide_vcs::RebaseFixupMessage>,
    /// New message, reword only.
    pub message: String,
}

impl PartialEq for RebaseRow {
    fn eq(&self, other: &Self) -> bool {
        self.action == other.action
            && self.message == other.message
            && self.fixup_message.map(kind_of) == other.fixup_message.map(kind_of)
    }
}

impl Eq for RebaseRow {}

impl std::fmt::Debug for RebaseRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RebaseRow")
            .field("action", &self.action)
            .field("fixup_message", &self.fixup_message.map(kind_of))
            .field("message", &self.message)
            .finish()
    }
}

fn kind_of(fixup: ide_vcs::RebaseFixupMessage) -> u8 {
    match fixup {
        ide_vcs::RebaseFixupMessage::Replace => 0,
        ide_vcs::RebaseFixupMessage::Edit => 1,
    }
}

/// One editable plan row: a commit, or an update-ref line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanRow {
    Commit { id: String, short_id: String, author: String, summary: String, message: String, row: RebaseRow },
    UpdateRef { reference: String },
}

impl PlanRow {
    /// rebaseRowKey (rebasePlan.ts:31): update-ref rows key by the ref.
    pub fn key(&self) -> String {
        match self {
            Self::Commit { id, .. } => id.clone(),
            Self::UpdateRef { reference } => format!("update-ref:{reference}"),
        }
    }

    /// The subject the row shows (RebasePlanDialog's subject pick).
    pub fn subject(&self) -> String {
        match self {
            Self::Commit { summary, row, .. } if row.action == RebaseAction::Reword => {
                let first = row.message.split(['\r', '\n']).next().unwrap_or("").trim();
                if first.is_empty() { summary.clone() } else { first.to_string() }
            }
            Self::Commit { summary, .. } => summary.clone(),
            Self::UpdateRef { reference } => {
                reference.strip_prefix("refs/heads/").unwrap_or(reference.as_str()).to_string()
            }
        }
    }
}

use ide_vcs::RebaseAction;

/// nativePlanRows (rebasePlan.ts:373): RebaseTodoRow list → plan rows.
pub fn native_plan_rows(plan: &[ide_vcs::RebaseTodoRow]) -> Vec<PlanRow> {
    plan.iter()
        .map(|row| match row {
            ide_vcs::RebaseTodoRow::UpdateRef { reference, .. } => PlanRow::UpdateRef { reference: reference.clone() },
            ide_vcs::RebaseTodoRow::Commit {
                action, fixup_message, id, revision, author, summary, message, ..
            } => PlanRow::Commit {
                id: id.clone(),
                short_id: revision.clone(),
                author: author.clone(),
                summary: summary.clone(),
                message: message.clone(),
                row: RebaseRow { action: *action, fixup_message: *fixup_message, message: message.clone() },
            },
        })
        .collect()
}

/// rebaseRoots (rebasePlan.ts:212): each row → the id of the commit it
/// would meld into (its group's last kept commit), itself for roots,
/// drops and refs.
pub fn rebase_roots(rows: &[PlanRow]) -> BTreeMap<String, String> {
    let mut roots = BTreeMap::new();
    let mut last_kept: Option<String> = None;
    for row in rows {
        let id = row.key();
        match row {
            PlanRow::UpdateRef { .. } => {
                roots.insert(id.clone(), id.clone());
            }
            PlanRow::Commit { row, .. } if row.action == RebaseAction::Drop => {
                roots.insert(id.clone(), id.clone());
            }
            PlanRow::Commit { row, .. } => {
                if !matches!(row.action, RebaseAction::Squash | RebaseAction::Fixup) {
                    last_kept = Some(id.clone());
                }
                // lastKept ?? id (rebasePlan.ts:221): a leading squash/fixup
                // roots to itself.
                roots.insert(id.clone(), last_kept.clone().unwrap_or(id));
            }
        }
    }
    roots
}

/// nativePlanProblem (rebasePlan.ts:364): the validation shown under the
/// list; None when the plan can run.
pub fn native_plan_problem(rows: &[PlanRow]) -> Option<String> {
    let first = rows.iter().find(|row| !matches!(row, PlanRow::Commit { row, .. } if row.action == RebaseAction::Drop));
    let action = match first {
        Some(PlanRow::Commit { row, .. }) => Some(row.action),
        _ => None,
    };
    match action {
        Some(RebaseAction::Squash) => Some("The first commit cannot be squashed into a previous one".to_string()),
        Some(RebaseAction::Fixup) => Some("The first commit cannot be fixed up into a previous one".to_string()),
        _ => {
            if rows.iter().any(
                |row| matches!(row, PlanRow::Commit { row, .. } if row.action == RebaseAction::Reword && row.message.trim().is_empty()),
            ) {
                Some("A reworded commit needs a message".to_string())
            } else {
                None
            }
        }
    }
}

/// The action label the per-row picker shows (RebasePlanDialog ACTIONS).
pub fn action_label(action: RebaseAction, fixup_message: Option<ide_vcs::RebaseFixupMessage>) -> String {
    match (action, fixup_message) {
        (RebaseAction::Pick, _) => "Pick".to_string(),
        (RebaseAction::Reword, _) => "Reword".to_string(),
        (RebaseAction::Edit, _) => "Stop to Edit".to_string(),
        (RebaseAction::Squash, _) => "Squash".to_string(),
        (RebaseAction::Fixup, Some(ide_vcs::RebaseFixupMessage::Replace)) => "Fixup (Replace)".to_string(),
        (RebaseAction::Fixup, Some(ide_vcs::RebaseFixupMessage::Edit)) => "Fixup (Edit)".to_string(),
        (RebaseAction::Fixup, None) => "Fixup".to_string(),
        (RebaseAction::Drop, _) => "Drop".to_string(),
    }
}

/// The reply verb for one action (git todo verbs, pick stays "pick").
pub fn action_verb(action: RebaseAction) -> &'static str {
    match action {
        RebaseAction::Pick => "pick",
        RebaseAction::Reword => "reword",
        RebaseAction::Edit => "edit",
        RebaseAction::Squash => "squash",
        RebaseAction::Fixup => "fixup",
        RebaseAction::Drop => "drop",
    }
}

/// nativePlanReply (rebasePlan.ts:387): rewrite the command slots of the
/// prompt's todo text (rows keep the prompt's order here — reorder moves
/// whole lines), carry the reword drafts in `rewords`. Only the command
/// slot changes per row; the fixup -C/-c flag rides the verb.
pub fn native_plan_reply(text: &str, plan: &[ide_vcs::RebaseTodoRow], rows: &[PlanRow]) -> ide_vcs::RebaseEditorReply {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let mut rewords = BTreeMap::new();
    for (source, row) in plan.iter().zip(rows) {
        let line_no = match source {
            ide_vcs::RebaseTodoRow::UpdateRef { line, .. } => *line,
            ide_vcs::RebaseTodoRow::Commit { line, .. } => *line,
        };
        if line_no >= lines.len() {
            continue;
        }
        let line = lines[line_no].clone();
        match row {
            PlanRow::UpdateRef { .. } => {
                // Ref lines keep their original text verbatim.
            }
            PlanRow::Commit { id, row, .. } => {
                if row.action == RebaseAction::Reword {
                    rewords.insert(id.clone(), row.message.clone());
                }
                let flag = match row.fixup_message {
                    Some(ide_vcs::RebaseFixupMessage::Replace) => " -C",
                    Some(ide_vcs::RebaseFixupMessage::Edit) => " -c",
                    None => "",
                };
                // [indent][verb][flag?][rest]
                let trimmed = line.trim_start();
                let indent_len = line.len() - trimmed.len();
                let verb_len = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
                let (verb, rest) = trimmed.split_at(verb_len);
                let rest = rest.strip_prefix(" -C").or_else(|| rest.strip_prefix(" -c")).unwrap_or(rest);
                let verb = if verb == action_verb(row.action) {
                    verb.to_string()
                } else {
                    action_verb(row.action).to_string()
                };
                lines[line_no] = format!("{}{}{}{}", &line[..indent_len], verb, flag, rest);
            }
        }
    }
    ide_vcs::RebaseEditorReply { text: lines.join("\n"), rewords }
}

/// rebaseRowsMatch (rebasePlan.ts:197): whether two plan lists differ.
pub fn plan_rows_differ(a: &[PlanRow], b: &[PlanRow]) -> bool {
    a != b
}

/// moveRebaseRows (rebasePlan.ts:154), single-selection block move:
/// the row plus its own squash/fixup children move as one block; a moved
/// squash/fixup child of a group whose root stays behind detaches to
/// pick (rebasePlan.ts:182).
pub fn move_plan_rows(rows: &[PlanRow], key: &str, delta: i8) -> Vec<PlanRow> {
    let Some(at) = rows.iter().position(|row| row.key() == key) else { return rows.to_vec() };
    let to = at as i64 + delta as i64;
    if delta == 0 || to < 0 || to as usize >= rows.len() {
        return rows.to_vec();
    }
    let to = to as usize;
    let roots = rebase_roots(rows);
    let root = roots[&rows[at].key()].clone();
    // The moving block: the row plus its squash/fixup children.
    let mut moving = vec![rows[at].clone()];
    for row in rows.iter().skip(at + 1) {
        let is_child = roots.get(&row.key()) == Some(&root)
            && matches!(row, PlanRow::Commit { row, .. } if matches!(row.action, RebaseAction::Squash | RebaseAction::Fixup));
        if !is_child {
            break;
        }
        moving.push(row.clone());
    }
    let moving_keys: HashSet<String> = moving.iter().map(|row| row.key()).collect();
    let mut out: Vec<PlanRow> = rows.iter().filter(|row| !moving_keys.contains(&row.key())).cloned().collect();
    // A squash/fixup row whose root stays behind detaches to pick.
    if root != rows[at].key()
        && let PlanRow::Commit { row, .. } = &mut moving[0]
        && matches!(row.action, RebaseAction::Squash | RebaseAction::Fixup)
    {
        row.action = RebaseAction::Pick;
        row.fixup_message = None;
    }
    // Insert before (up) / after (down) the TARGET'S GROUP as a whole:
    // a block swap never splits the group it lands next to.
    let target_root = roots[&rows[to].key()].clone();
    let group_start = rows.iter().position(|row| roots[&row.key()] == target_root).unwrap_or(to);
    let group_end = rows.iter().rposition(|row| roots[&row.key()] == target_root).unwrap_or(to);
    let anchor_key = if delta < 0 { rows[group_start].key() } else { rows[group_end].key() };
    let mut insert_at = out.iter().position(|row| row.key() == anchor_key).unwrap_or(out.len());
    if delta > 0 {
        insert_at += 1;
    }
    for (i, row) in moving.into_iter().enumerate() {
        out.insert(insert_at + i, row);
    }
    out
}

// ---- events ----

/// What the overlay tells the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RebaseEditorEvent {
    /// The op's success notice.
    Done {
        title: String,
    },
    /// The op's failure notice (a stopped rebase lands on the banner,
    /// whose data the shell re-reads on Changed).
    Failed {
        message: String,
    },
    /// VCS surfaces need a refresh.
    Changed,
    Closed,
}

impl EventEmitter<RebaseEditorEvent> for RebaseEditorOverlay {}

// ---- the running session ----

/// One prompt awaiting the UI: index pairs with the host's
/// `RebaseEditors.wait` key (window, request, index).
#[derive(Clone)]
pub struct PendingPrompt {
    pub index: u32,
    pub kind: ide_vcs::RebaseEditKind,
    pub text: String,
    /// kind Plan: the parsed rows (simple_plan), shared (RebaseTodoRow
    /// is not Clone, the Arc keeps the prompt clonable).
    pub plan: Option<Arc<Vec<ide_vcs::RebaseTodoRow>>>,
}

/// The queued prompts of a running editor session: the Channel pushes
/// from the host thread, the drain task updates the overlay.
#[derive(Default)]
pub struct PromptQueue {
    queue: std::sync::Mutex<Vec<PendingPrompt>>,
    notify: tokio::sync::Notify,
}

impl PromptQueue {
    pub fn push(&self, prompt: PendingPrompt) {
        self.queue.lock().unwrap().push(prompt);
        self.notify.notify_one();
    }

    pub fn take(&self) -> Vec<PendingPrompt> {
        std::mem::take(&mut *self.queue.lock().unwrap())
    }

    pub async fn notified(&self) {
        self.notify.notified().await;
    }
}

/// What started the session (RebaseEditorOperation).
#[derive(Clone, Debug)]
pub enum SessionStart {
    /// Interactively Rebase from Here: upstream = parent of the oldest
    /// rewritten commit (None = from the root).
    Start { upstream: Option<String> },
    /// Continue Rebase (stage-and-continue carries stage: true).
    Continue { stage: bool },
    /// Skip Commit.
    Skip,
}

/// The overlay: plan view + message view + running view, one editor
/// session at a time (the shell mounts it while the op runs).
pub struct RebaseEditorOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    /// The running session's request id, for the reply op.
    request: ide_core::RequestId,
    start: SessionStart,
    view: RebaseView,
    /// The running op task (the slot rule: never overwritten live).
    _op: Option<Task<()>>,
    /// The reply send task (own slot).
    _reply: Option<Task<()>>,
    /// The prompt drain task (own slot).
    _drain: Option<Task<()>>,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    /// The prompt the plan/message view edits.
    prompt: Option<PendingPrompt>,
    /// The plan rows being edited (plan view only).
    rows: Vec<PlanRow>,
    /// The original rows, for the dirty check.
    original: Vec<PlanRow>,
    /// The selected row (the list's lead).
    selected: Option<String>,
    /// The message draft (message view + plan reword textarea).
    message: gpui_kit::gpui::Entity<InputState>,
    /// The raw todo text (Edit as Text view).
    raw: gpui_kit::gpui::Entity<InputState>,
    /// The last reply error (replyProblem).
    reply_problem: Option<String>,
    /// Git output lines of the running op (the busy view's tail).
    output: Arc<CloneOutputQueue>,
    /// True while a reply is being sent (sending ref).
    sending: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RebaseView {
    /// The plan dialog (prompt kind Plan).
    Plan,
    /// The message editor (prompt kind Message).
    Message,
    /// The raw todo editor (Edit as Text).
    Raw,
    /// The op runs, no prompt pending.
    Running,
}

/// What the overlay tells the shell to do (the A5-5 plain-enum rule).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RebaseEditorAction {
    /// The plan's Start Rebasing (reply with the built rows).
    Submit,
    /// Cancel / Esc: reply None (declines the edit; the host cancels).
    Cancel,
    /// The message view's Save Commit Message (reply the draft).
    SubmitMessage,
    /// Plan → Edit as Text (the raw todo view).
    EditAsText,
    /// Raw → back to the plan view.
    BackToPlan,
    /// The raw view's Start (reply the raw text).
    SubmitRaw,
}

impl RebaseEditorOverlay {
    /// Starts an interactive rebase session (runRebaseWithEditor):
    /// the editor op runs with a prompt channel; prompts queue and the
    /// overlay edits the newest one.
    pub fn start(host: Arc<ide_host::Host>, start: SessionStart, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let message = cx.new(|cx| InputState::new(window, cx));
        let raw = cx.new(|cx| InputState::new(window, cx));
        let focus_handle = cx.focus_handle();
        let queue = Arc::new(PromptQueue::default());
        let output = Arc::new(CloneOutputQueue::default());
        let request = ipc::next_request_id();
        let mut this = Self {
            theme,
            host,
            request,
            start,
            view: RebaseView::Running,
            _op: None,
            _reply: None,
            _drain: None,
            focus_handle,
            scroll_handle: ScrollHandle::new(),
            prompt: None,
            rows: Vec::new(),
            original: Vec::new(),
            selected: None,
            message,
            raw,
            reply_problem: None,
            output: output.clone(),
            sending: false,
        };
        this.run_session(queue.clone(), output.clone(), window, cx);
        this
    }

    /// The editor session (rebaseEditor.tsx runWithEditor): the op streams
    /// output and prompts; the overlay answers through
    /// `vcs_rebase_editor_reply`. A None answer (Cancel) makes the host
    /// cancel the rebase.
    fn run_session(
        &mut self,
        queue: Arc<PromptQueue>,
        output: Arc<CloneOutputQueue>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = self.host.clone();
        let request = self.request;
        let operation = match &self.start {
            SessionStart::Start { upstream } => ide_vcs::RebaseEditorOperation::Start {
                upstream: upstream.clone(),
                options: ide_vcs::RebaseOptions {
                    onto: None,
                    branch: None,
                    rebase_merges: false,
                    keep_empty: false,
                    update_refs: false,
                    autosquash: None,
                },
            },
            SessionStart::Continue { stage } => ide_vcs::RebaseEditorOperation::Continue { stage: *stage },
            SessionStart::Skip => ide_vcs::RebaseEditorOperation::Skip,
        };
        self.view = RebaseView::Running;
        cx.notify();
        // Prompt drain: one task folds the queued prompts into the views.
        let drain_queue = queue.clone();
        self._drain = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                drain_queue.notified().await;
                let prompts = drain_queue.take();
                let Some(prompt) = prompts.into_iter().next_back() else { continue };
                let _ = this.update_in(cx, |this: &mut Self, window, cx| {
                    this.open_prompt(prompt, window, cx);
                });
            }
        }));
        self._op = Some(cx.spawn(async move |this, cx| {
            // The prompt type is private to ide-host; building the channel
            // inline in the call lets the parameter type drive inference.
            let prompt_channel = ide_host::ops::Channel::new(move |prompt: ide_host::ops::vcs::RebaseEditorPrompt| {
                queue.push(PendingPrompt {
                    index: prompt.index,
                    kind: prompt.edit.kind,
                    text: prompt.edit.text,
                    plan: prompt.edit.plan.map(Arc::new),
                });
            });
            let output_channel = ide_host::ops::Channel::new(move |line: String| {
                output.push(line);
            });
            let result = ide_host::ops::vcs::vcs_rebase_with_editor(
                &host,
                WindowRegistry::MAIN,
                None,
                operation,
                request,
                output_channel,
                prompt_channel,
                None,
            )
            .await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this._op = None;
                this.prompt = None;
                let t = i18n::text_catalogs(cx);
                match result {
                    Ok(_) => {
                        cx.emit(RebaseEditorEvent::Done { title: t.tx("Rebase finished", &[]).clone() });
                    }
                    Err(e) if e.kind == ide_core::error::ErrorKind::Cancelled => {
                        cx.emit(RebaseEditorEvent::Closed);
                    }
                    Err(e) => {
                        // A stopped rebase fails through the host error;
                        // the banner is the honest surface for it.
                        cx.emit(RebaseEditorEvent::Failed { message: e.message.clone() });
                    }
                }
                cx.emit(RebaseEditorEvent::Changed);
                cx.notify();
            });
        }));
    }

    /// Mounts a prompt: plan rows for a Plan prompt, the message draft
    /// for a Message prompt (RebaseEditor's two shapes).
    fn open_prompt(&mut self, prompt: PendingPrompt, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt = Some(prompt.clone());
        self.reply_problem = None;
        self.sending = false;
        match (prompt.kind, prompt.plan) {
            (ide_vcs::RebaseEditKind::Plan, Some(plan)) => {
                self.rows = native_plan_rows(&plan);
                self.original = self.rows.clone();
                self.selected = self.rows.first().map(|row| row.key());
                self.view = RebaseView::Plan;
                let text = prompt.text.clone();
                self.raw.update(cx, |state, cx| state.set_value(text, window, cx));
                self.message.update(cx, |state, cx| state.focus(window, cx));
            }
            (ide_vcs::RebaseEditKind::Message, _) => {
                let text = message_body(&prompt.text);
                self.view = RebaseView::Message;
                self.message.update(cx, |state, cx| {
                    state.set_value(text, window, cx);
                    state.focus(window, cx);
                });
            }
            _ => {
                // Plan without a parsed todo (complex plan): the raw view.
                self.view = RebaseView::Raw;
                let text = prompt.text.clone();
                self.raw.update(cx, |state, cx| state.set_value(text, window, cx));
            }
        }
        cx.notify();
    }

    /// The reword textarea / message view's draft.
    pub fn set_draft(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.message.update(cx, |state, cx| state.set_value(text, window, cx));
        cx.notify();
    }

    /// The reword textarea / message view's draft, typed input (the
    /// uitest seam and the message input share this entry).
    pub fn type_draft(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.set_draft(text, window, cx);
    }

    /// One row's action change (setRebaseRowAction, single-selection arm).
    pub fn set_row_action(
        &mut self,
        key: &str,
        action: RebaseAction,
        fixup: Option<ide_vcs::RebaseFixupMessage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.rows.iter_mut().find(|row| row.key() == key) else { return };
        if let PlanRow::Commit { row, .. } = row {
            row.action = action;
            row.fixup_message = (action == RebaseAction::Fixup).then_some(fixup).flatten();
            if action == RebaseAction::Reword {
                let message = row.message.clone();
                self.set_draft(message, window, cx);
            }
        }
        cx.notify();
    }

    /// Move Up / Move Down on the selected row.
    pub fn move_row(&mut self, delta: i8, cx: &mut Context<Self>) {
        let Some(selected) = self.selected.clone() else { return };
        self.rows = move_plan_rows(&self.rows, &selected, delta);
        cx.notify();
    }

    /// Selects a row (click / keyboard lead).
    pub fn select_row(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(key.to_string());
        if let Some(PlanRow::Commit { row, .. }) = self.rows.iter().find(|row| row.key() == key) {
            let message = row.message.clone();
            self.set_draft(message, window, cx);
        }
        cx.notify();
    }

    /// The per-row action dispatcher (the A5-5 rule).
    pub fn run_action(&mut self, action: RebaseEditorAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            RebaseEditorAction::Submit => {
                if self.sending {
                    return;
                }
                let Some(prompt) = self.prompt.clone() else { return };
                let Some(plan) = prompt.plan.clone() else { return };
                if native_plan_problem(&self.rows).is_some() {
                    return;
                }
                let reply = native_plan_reply(&prompt.text, plan.as_ref(), &self.rows);
                self.send_reply(Some(reply), window, cx);
            }
            RebaseEditorAction::SubmitMessage => {
                if self.sending {
                    return;
                }
                let text = self.message.read(cx).value().to_string();
                let reply = ide_vcs::RebaseEditorReply { text, rewords: BTreeMap::new() };
                self.send_reply(Some(reply), window, cx);
            }
            RebaseEditorAction::EditAsText => {
                if let Some(prompt) = self.prompt.clone() {
                    let empty: Vec<ide_vcs::RebaseTodoRow> = Vec::new();
                    let plan: &[ide_vcs::RebaseTodoRow] = prompt.plan.as_deref().unwrap_or(&empty);
                    let text = native_plan_reply(&prompt.text, plan, &self.rows).text;
                    self.raw.update(cx, |state, cx| state.set_value(text, window, cx));
                }
                self.view = RebaseView::Raw;
                cx.notify();
            }
            RebaseEditorAction::BackToPlan => {
                self.view = RebaseView::Plan;
                cx.notify();
            }
            RebaseEditorAction::SubmitRaw => {
                if self.sending {
                    return;
                }
                let text = self.raw.read(cx).value().to_string();
                let reply = ide_vcs::RebaseEditorReply { text, rewords: BTreeMap::new() };
                self.send_reply(Some(reply), window, cx);
            }
            RebaseEditorAction::Cancel => {
                if self.sending || self._op.is_some() && self.prompt.is_none() {
                    // No prompt pending: nothing to decline.
                    return;
                }
                self.send_reply(None, window, cx);
            }
        }
    }

    /// vcs_rebase_editor_reply (rebaseEditor.tsx reply): the answer to the
    /// pending prompt; an error keeps the view open with the problem.
    fn send_reply(&mut self, reply: Option<ide_vcs::RebaseEditorReply>, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self.prompt.clone() else { return };
        self.sending = true;
        let host = self.host.clone();
        let request = self.request;
        let index = prompt.index;
        cx.notify();
        self._reply = Some(cx.spawn(async move |this, cx| {
            let result =
                ide_host::ops::vcs::vcs_rebase_editor_reply(&host, WindowRegistry::MAIN, request, index, reply);
            let _ = this.update(cx, |this: &mut Self, cx| {
                this._reply = None;
                match result {
                    Ok(()) => {
                        this.sending = false;
                        this.prompt = None;
                        this.view = RebaseView::Running;
                        cx.notify();
                    }
                    Err(e) => {
                        this.sending = false;
                        this.reply_problem = Some(e.message.clone());
                        cx.notify();
                    }
                }
            });
        }));
    }

    /// vcs.log.interactiveRebase's precheck port lives in main.rs; the
    /// overlay only reports its state for uitest.
    pub fn uitest_state(&self) -> &'static str {
        match self.view {
            RebaseView::Plan => "plan",
            RebaseView::Message => "message",
            RebaseView::Raw => "raw",
            RebaseView::Running => "running",
        }
    }

    pub fn uitest_rows(&self) -> usize {
        self.rows.len()
    }

    pub fn uitest_selected(&self) -> Option<String> {
        self.selected.clone()
    }

    pub fn uitest_row_summary(&self, key: &str) -> Option<String> {
        self.rows.iter().find(|row| row.key() == key).map(|row| row.subject())
    }

    pub fn uitest_row_action(&self, key: &str) -> Option<String> {
        self.rows.iter().find(|row| row.key() == key).map(|row| match row {
            PlanRow::UpdateRef { .. } => "updateRef".to_string(),
            PlanRow::Commit { row, .. } => action_label(row.action, row.fixup_message),
        })
    }

    pub fn uitest_problem(&self) -> Option<String> {
        native_plan_problem(&self.rows)
    }

    pub fn uitest_output_tail(&self) -> Vec<String> {
        self.output.take()
    }

    pub fn uitest_prompt_kind(&self) -> Option<&'static str> {
        self.prompt.as_ref().map(|prompt| match prompt.kind {
            ide_vcs::RebaseEditKind::Plan => "plan",
            ide_vcs::RebaseEditKind::Message => "message",
        })
    }

    pub fn uitest_set_row_action(&mut self, key: &str, action: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (action, fixup) = match action {
            "pick" => (RebaseAction::Pick, None),
            "reword" => (RebaseAction::Reword, None),
            "edit" => (RebaseAction::Edit, None),
            "squash" => (RebaseAction::Squash, None),
            "fixup" => (RebaseAction::Fixup, None),
            "fixupReplace" => (RebaseAction::Fixup, Some(ide_vcs::RebaseFixupMessage::Replace)),
            "fixupEdit" => (RebaseAction::Fixup, Some(ide_vcs::RebaseFixupMessage::Edit)),
            _ => (RebaseAction::Drop, None),
        };
        self.set_row_action(key, action, fixup, window, cx);
    }

    pub fn uitest_move_row(&mut self, delta: i8, cx: &mut Context<Self>) {
        self.move_row(delta, cx);
    }

    pub fn uitest_select(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.select_row(key, window, cx);
    }

    pub fn uitest_run(&mut self, action: RebaseEditorAction, window: &mut Window, cx: &mut Context<Self>) {
        self.run_action(action, window, cx);
    }

    pub fn uitest_pending(&self) -> bool {
        self.prompt.is_some()
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            window.prevent_default();
            self.run_action(RebaseEditorAction::Cancel, window, cx);
        }
    }
}

/// messageBody (rebaseEditor.rs host, same shape): up to the scissors line,
/// without the private comment lines.
fn message_body(text: &str) -> String {
    const SCISSORS: &str = "------------------------ >8 ------------------------";
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        if line.strip_prefix('\u{1}').is_some_and(|note| note.trim() == SCISSORS) {
            break;
        }
        if line.starts_with('\u{1}') {
            continue;
        }
        out.push_str(line);
    }
    out
}

// ---- render ----

impl RebaseEditorOverlay {
    /// A dialog button, the merge overlay's stripe button shape.
    fn button_row(
        &self,
        id: &str,
        label: String,
        enabled: bool,
        cx: &mut Context<Self>,
        action: RebaseEditorAction,
    ) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let label = gpui_kit::gpui::SharedString::from(label);
        let sending = self.sending;
        div()
            .id(gpui_kit::gpui::SharedString::from(id))
            .role(Role::Button)
            .tab_index(0)
            .aria_label(label.clone())
            .h(px(ROW_HEIGHT))
            .flex()
            .flex_none()
            .items_center()
            .px(px(IslandsTheme::SPACING.two))
            .rounded(px(IslandsTheme::RADIUS.small))
            .when(enabled, |s| s.hover(|s| s.bg(theme.palette.bg_stripe_hover)).text_color(theme.ink()))
            .when(!enabled, |s| s.text_color(theme.ink_faint()))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                if !sending {
                    this.run_action(action, window, cx);
                }
            }))
            .child(
                Label::new(label)
                    .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                    .text_color(theme.ink()),
            )
    }

    /// The plan list (RebasePlanDialog's rows, minimal): subject + hash +
    /// action picker, Move Up / Move Down, Start / Cancel.
    fn plan_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let selected = self.selected.clone();
        let problem = native_plan_problem(&self.rows);
        let problem_view = problem.clone();
        let dirty = plan_rows_differ(&self.rows, &self.original);
        let mut list = div()
            .id("rebase-plan-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll_handle)
            .flex()
            .flex_col();
        for row in self.rows.clone() {
            let key = row.key();
            let is_selected = selected.as_deref() == Some(key.as_str());
            let subject = row.subject();
            let hash = match &row {
                PlanRow::Commit { short_id, .. } => short_id.clone(),
                PlanRow::UpdateRef { reference } => reference.clone(),
            };
            let action_text = match &row {
                PlanRow::UpdateRef { .. } => i18n_catalog(cx, "Update Ref"),
                PlanRow::Commit { row, .. } => {
                    let label = action_label(row.action, row.fixup_message);
                    i18n::text_catalogs(cx).tx(&label, &[]).clone()
                }
            };
            let click_key = key.clone();
            let key_key = key.clone();
            list = list.child(
                div()
                    .id(gpui_kit::gpui::SharedString::from(format!("rebase-row-{}", key)))
                    .h(px(ROW_HEIGHT))
                    .pl(px(IslandsTheme::SPACING.two))
                    .pr(px(IslandsTheme::SPACING.two))
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one_half))
                    .overflow_hidden()
                    .when(is_selected, |s| s.bg(theme.palette.bg_stripe_hover))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.select_row(&click_key, window, cx);
                    }))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                            this.select_row(&key_key, window, cx);
                        }
                    }))
                    .child(
                        Label::new(subject)
                            .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(hash)
                            .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_tiny))
                            .text_color(theme.ink_faint()),
                    )
                    .child(
                        Label::new(action_text)
                            .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.ink_muted()),
                    ),
            );
        }
        let message = self.message.clone();
        let selected_row = self.rows.iter().find(|row| Some(row.key()) == selected).cloned();
        let rewording = selected_row
            .as_ref()
            .is_some_and(|row| matches!(row, PlanRow::Commit { row, .. } if row.action == RebaseAction::Reword));
        div()
            .id("rebase-plan")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(
                div().id("rebase-plan-toolbar").flex().gap(px(IslandsTheme::SPACING.one)).items_center().child(
                    Label::new(i18n_catalog(cx, "Commits are applied from top to bottom."))
                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_tiny))
                        .text_color(theme.ink_faint()),
                ),
            )
            .when(rewording, |this| {
                this.child(field_label(&theme, i18n_catalog(cx, "New message")))
                    .child(Input::new(&message).h(px(64.)).w_full().aria_label(i18n_catalog(cx, "Commit message")))
            })
            .child(
                div().id("rebase-plan-scroll-wrap").relative().flex_1().min_h_0().flex().flex_col().child(list).child(
                    div().id("rebase-plan-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                        Scrollbar::vertical(&self.scroll_handle)
                            .id("rebase-scrollbar-thumb")
                            .styles(|styles| {
                                styles
                                    .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                                    .thumb(|thumb| thumb.inset(px(2.)).radius(px(6.)).bg(theme.palette.scrollbar_thumb))
                                    .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                            })
                            .viewport_from_layout(),
                    ),
                ),
            )
            .when_some(problem_view, |this, problem| {
                this.child(
                    div().id("rebase-plan-problem").role(Role::Status).child(
                        Label::new(i18n::text_catalogs(cx).tx(&problem, &[]).clone())
                            .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.danger()),
                    ),
                )
            })
            .child(
                div()
                    .id("rebase-plan-buttons")
                    .flex()
                    .gap(px(IslandsTheme::SPACING.one))
                    .pt(px(IslandsTheme::SPACING.half))
                    .child(self.button_row(
                        "rebase-start",
                        i18n_catalog(cx, "Start Rebasing"),
                        problem.is_none() && !self.sending,
                        cx,
                        RebaseEditorAction::Submit,
                    ))
                    .child(self.button_row(
                        "rebase-edit-text",
                        i18n_catalog(cx, "Edit as Text"),
                        true,
                        cx,
                        RebaseEditorAction::EditAsText,
                    ))
                    .child(self.button_row(
                        "rebase-cancel",
                        i18n_catalog(cx, "Cancel"),
                        true,
                        cx,
                        RebaseEditorAction::Cancel,
                    ))
                    .when(dirty, |this| {
                        this.child(
                            Label::new(i18n_catalog(cx, "Unsaved changes"))
                                .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_tiny))
                                .text_color(theme.ink_faint()),
                        )
                    }),
            )
            .into_any_element()
    }

    /// The message editor view (Edit Commit Message dialog).
    fn message_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let message = self.message.clone();
        div()
            .id("rebase-message")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(field_label(&theme, i18n_catalog(cx, "Commit message")))
            .child(Input::new(&message).h(px(120.)).w_full().aria_label(i18n_catalog(cx, "Commit message")))
            .when_some(self.reply_problem.clone(), |this, problem| {
                this.child(
                    div().id("rebase-message-problem").role(Role::Status).child(
                        Label::new(problem)
                            .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.danger()),
                    ),
                )
            })
            .child(
                div()
                    .id("rebase-message-buttons")
                    .flex()
                    .gap(px(IslandsTheme::SPACING.one))
                    .pt(px(IslandsTheme::SPACING.half))
                    .child(self.button_row(
                        "rebase-save-message",
                        i18n_catalog(cx, "Save Commit Message"),
                        !self.sending,
                        cx,
                        RebaseEditorAction::SubmitMessage,
                    ))
                    .child(self.button_row(
                        "rebase-message-cancel",
                        i18n_catalog(cx, "Cancel"),
                        true,
                        cx,
                        RebaseEditorAction::Cancel,
                    )),
            )
    }

    /// The raw todo view (Edit as Text / unparsed plan).
    fn raw_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let raw = self.raw.clone();
        let back = matches!(self.view_before_raw(), Some(RebaseView::Plan));
        div()
            .id("rebase-raw")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(field_label(&theme, i18n_catalog(cx, "Git rebase plan")))
            .child(Input::new(&raw).h(px(200.)).w_full().aria_label(i18n_catalog(cx, "Git rebase plan")))
            .when_some(self.reply_problem.clone(), |this, problem| {
                this.child(
                    div().id("rebase-raw-problem").role(Role::Status).child(
                        Label::new(problem)
                            .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.danger()),
                    ),
                )
            })
            .child(
                div()
                    .id("rebase-raw-buttons")
                    .flex()
                    .gap(px(IslandsTheme::SPACING.one))
                    .pt(px(IslandsTheme::SPACING.half))
                    .child(self.button_row(
                        "rebase-raw-start",
                        i18n_catalog(cx, "Start Rebasing"),
                        !self.sending,
                        cx,
                        RebaseEditorAction::SubmitRaw,
                    ))
                    .when(back, |this| {
                        this.child(self.button_row(
                            "rebase-raw-back",
                            i18n_catalog(cx, "Back"),
                            true,
                            cx,
                            RebaseEditorAction::BackToPlan,
                        ))
                    })
                    .child(self.button_row(
                        "rebase-raw-cancel",
                        i18n_catalog(cx, "Cancel"),
                        true,
                        cx,
                        RebaseEditorAction::Cancel,
                    )),
            )
    }

    /// The view the raw editor was entered from (plan view re-enters).
    fn view_before_raw(&self) -> Option<RebaseView> {
        (!self.rows.is_empty()).then_some(RebaseView::Plan)
    }

    /// The running view: the op runs, git output tail (the honest busy
    /// surface, remote.rs's output view).
    fn running_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let lines = self.output.take();
        let mut tail = div().id("rebase-running-tail").flex().flex_col();
        for line in lines.iter().rev().take(12).rev() {
            tail = tail.child(
                Label::new(line.clone())
                    .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_tiny))
                    .text_color(theme.ink_faint()),
            );
        }
        div()
            .id("rebase-running")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(
                Label::new(i18n_catalog(cx, "Rebasing"))
                    .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                    .text_color(theme.ink_muted()),
            )
            .child(tail)
            .into_any_element()
    }
}

impl Render for RebaseEditorOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let vw = window.bounds().size.width.as_f32();
        let left = ((vw - PANEL_WIDTH) / 2.0).max(0.0);
        let (height, body, title) = match self.view {
            RebaseView::Plan => {
                (380.0, self.plan_view(cx).into_any_element(), i18n_catalog(cx, "Edit Git Rebase Plan"))
            }
            RebaseView::Message => {
                (260.0, self.message_view(cx).into_any_element(), i18n_catalog(cx, "Edit Commit Message"))
            }
            RebaseView::Raw => (320.0, self.raw_view(cx).into_any_element(), i18n_catalog(cx, "Edit Git Rebase Plan")),
            RebaseView::Running => (200.0, self.running_view(cx).into_any_element(), String::new()),
        };
        div()
            .id("rebase-editor-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div().id("rebase-editor-anchor").absolute().left(px(left)).top(px(140.0)).child(
                    div()
                        .id("rebase-editor-panel")
                        .w(px(PANEL_WIDTH))
                        .h(px(height))
                        .flex()
                        .flex_col()
                        .rounded(px(IslandsTheme::RADIUS.popup))
                        .bg(theme.island())
                        .border_1()
                        .border_color(theme.hairline())
                        .shadow_sm()
                        .overflow_hidden()
                        .when(!title.is_empty(), |this| {
                            this.child(
                                div()
                                    .id("rebase-editor-panel-title")
                                    .flex()
                                    .items_center()
                                    .px(px(IslandsTheme::SPACING.one_half))
                                    .h(px(36.))
                                    .border_b_1()
                                    .border_color(theme.hairline())
                                    .child(dialog_heading(&theme, title)),
                            )
                        })
                        .child(body),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit_row(id: &str, action: RebaseAction) -> PlanRow {
        PlanRow::Commit {
            id: id.into(),
            short_id: id[..4.min(id.len())].into(),
            author: "A".into(),
            summary: format!("s-{id}"),
            message: format!("m-{id}"),
            row: RebaseRow { action, fixup_message: None, message: format!("m-{id}") },
        }
    }

    fn todo(id: &str, action: RebaseAction, line: usize) -> ide_vcs::RebaseTodoRow {
        ide_vcs::RebaseTodoRow::Commit {
            line,
            action,
            fixup_message: None,
            id: id.into(),
            revision: id[..4.min(id.len())].into(),
            author: "A".into(),
            summary: format!("s-{id}"),
            message: format!("m-{id}"),
        }
    }

    #[test]
    fn native_plan_rows_keep_the_todo_order() {
        let rows = native_plan_rows(&[
            todo("aa11", RebaseAction::Pick, 0),
            ide_vcs::RebaseTodoRow::UpdateRef { line: 1, reference: "refs/heads/topic".into() },
            todo("bb22", RebaseAction::Fixup, 2),
        ]);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].key(), "aa11");
        assert_eq!(rows[1].key(), "update-ref:refs/heads/topic");
        assert_eq!(rows[2].key(), "bb22");
    }

    #[test]
    fn reword_rows_key_by_commit_and_show_the_draft_subject() {
        let mut row = commit_row("aa11", RebaseAction::Reword);
        if let PlanRow::Commit { row, .. } = &mut row {
            row.message = "new subject\nbody".into();
        }
        assert_eq!(row.subject(), "new subject");
    }

    #[test]
    fn plan_problem_flags_first_squash_and_empty_reword() {
        let rows = vec![commit_row("aa11", RebaseAction::Squash), commit_row("bb22", RebaseAction::Pick)];
        assert_eq!(
            native_plan_problem(&rows).as_deref(),
            Some("The first commit cannot be squashed into a previous one")
        );
        // Only the first kept commit being squash/fixup is a problem (nativePlanProblem).
        let rows = vec![commit_row("aa11", RebaseAction::Pick), commit_row("bb22", RebaseAction::Fixup)];
        assert_eq!(native_plan_problem(&rows), None);
        let mut rows = vec![commit_row("aa11", RebaseAction::Pick), commit_row("bb22", RebaseAction::Reword)];
        if let PlanRow::Commit { row, .. } = &mut rows[1] {
            row.message = "  ".into();
        }
        assert_eq!(native_plan_problem(&rows).as_deref(), Some("A reworded commit needs a message"));
        let rows = vec![commit_row("aa11", RebaseAction::Pick), commit_row("bb22", RebaseAction::Drop)];
        assert_eq!(native_plan_problem(&rows), None);
    }

    #[test]
    fn roots_group_squash_children_under_their_kept_commit() {
        let rows = vec![
            commit_row("aa11", RebaseAction::Pick),
            commit_row("bb22", RebaseAction::Squash),
            commit_row("cc33", RebaseAction::Pick),
            commit_row("dd44", RebaseAction::Drop),
        ];
        let roots = rebase_roots(&rows);
        assert_eq!(roots[&"aa11".to_string()], "aa11");
        assert_eq!(roots[&"bb22".to_string()], "aa11");
        assert_eq!(roots[&"cc33".to_string()], "cc33");
        assert_eq!(roots[&"dd44".to_string()], "dd44");
    }

    #[test]
    fn plan_reply_rewrites_verbs_and_carries_rewords() {
        let plan = vec![todo("aa11", RebaseAction::Pick, 0), todo("bb22", RebaseAction::Pick, 1)];
        let mut rows = native_plan_rows(&plan);
        if let PlanRow::Commit { row, .. } = &mut rows[1] {
            row.action = RebaseAction::Reword;
            row.message = "fresh".into();
        }
        if let PlanRow::Commit { row, .. } = &mut rows[0] {
            row.action = RebaseAction::Squash;
        }
        let reply = native_plan_reply("pick aa11 s1\npick bb22 s2\n", &plan, &rows);
        assert_eq!(reply.text, "squash aa11 s1\nreword bb22 s2\n");
        assert_eq!(reply.rewords.get("bb22").map(String::as_str), Some("fresh"));
    }

    #[test]
    fn plan_reply_keeps_the_fixup_flag_and_updates_refs_untouched() {
        let plan = vec![
            todo("aa11", RebaseAction::Pick, 0),
            ide_vcs::RebaseTodoRow::UpdateRef { line: 1, reference: "refs/heads/t".into() },
            todo("bb22", RebaseAction::Fixup, 2),
        ];
        let mut rows = native_plan_rows(&plan);
        if let PlanRow::Commit { row, .. } = &mut rows[2] {
            row.fixup_message = Some(ide_vcs::RebaseFixupMessage::Replace);
        }
        let reply = native_plan_reply("pick aa11 s1\nupdate-ref refs/heads/t\nfixup bb22 s2\n", &plan, &rows);
        assert_eq!(reply.text, "pick aa11 s1\nupdate-ref refs/heads/t\nfixup -C bb22 s2\n");
    }

    #[test]
    fn move_rows_swaps_with_the_neighbour_and_detaches_children() {
        let rows = vec![commit_row("aa11", RebaseAction::Pick), commit_row("bb22", RebaseAction::Pick)];
        let moved = move_plan_rows(&rows, "bb22", -1);
        let keys: Vec<String> = moved.iter().map(|row| row.key()).collect();
        assert_eq!(keys, ["bb22".to_string(), "aa11".to_string()]);
        // Moving past the edge is a no-op.
        let moved = move_plan_rows(&rows, "aa11", -1);
        assert_eq!(moved, rows);
        // A standalone row moving up swaps with the whole group above, no detach.
        let rows = vec![
            commit_row("aa11", RebaseAction::Pick),
            commit_row("bb22", RebaseAction::Squash),
            commit_row("cc33", RebaseAction::Pick),
        ];
        let moved = move_plan_rows(&rows, "cc33", -1);
        let keys: Vec<String> = moved.iter().map(|row| row.key()).collect();
        assert_eq!(keys, ["cc33".to_string(), "aa11".to_string(), "bb22".to_string()]);
        assert!(matches!(
            &moved[2],
            PlanRow::Commit { row, .. } if row.action == RebaseAction::Squash
        ));
        // A squash child moving out of its group detaches to pick.
        let moved = move_plan_rows(&rows, "bb22", -1);
        let keys: Vec<String> = moved.iter().map(|row| row.key()).collect();
        assert_eq!(keys, ["bb22".to_string(), "aa11".to_string(), "cc33".to_string()]);
        assert!(matches!(
            &moved[0],
            PlanRow::Commit { row, .. } if row.action == RebaseAction::Pick
        ));
    }

    #[test]
    fn message_body_cuts_at_the_scissors() {
        let text = "subject\n\nbody\n\u{1}------------------------ >8 ------------------------\ncomment\n";
        assert_eq!(message_body(text), "subject\n\nbody\n");
    }

    #[test]
    fn action_labels_match_the_dialog() {
        assert_eq!(action_label(RebaseAction::Pick, None), "Pick");
        assert_eq!(action_label(RebaseAction::Edit, None), "Stop to Edit");
        assert_eq!(action_label(RebaseAction::Fixup, Some(ide_vcs::RebaseFixupMessage::Replace)), "Fixup (Replace)");
        assert_eq!(action_label(RebaseAction::Fixup, Some(ide_vcs::RebaseFixupMessage::Edit)), "Fixup (Edit)");
    }
}
