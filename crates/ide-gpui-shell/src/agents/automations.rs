//! Agent automations (wave 6b B6): the automationsModel.ts port as a
//! GPUI-free model, plus the `agent-automations` editor-kind render
//! surface and the AutomationDialog's state shape. React reference:
//! automationsModel.ts (compareAutomationsBySchedule :277,
//! triggersEqual :290, latestAutomatedTaskIds :797,
//! automatedTaskVisible :817, parseIntervalSeconds :840,
//! parseScheduleSlashCommand :858, describeTrigger :889,
//! formatLoopInterval :920, the store :671), AutomationsEditor.tsx
//! (host pill :402-434, tabs :448-467, automation row :535-690, run
//! filters :483-498, empty states :540/:696), AutomationDialog.tsx
//! (dialog request :663-669 of the model, dialog body :664-1130),
//! AutomationsSettingsPage.tsx (autoStartService toggle).
//! The cron previewer is NOT re-ported: ide_agent's `CronSchedule` /
//! `AutomationTrigger::next_run_after` is the same engine the backend
//! uses (TS's browser fallback exists only outside Tauri; the shell
//! always has the host).
//!
//! Host ops (ide-host ops/agent.rs, all present): `agent_automation_snapshot`
//! :2367, `agent_automation_save` :2388, `agent_automation_set_enabled`
//! :2420, `agent_automation_pause_all` :2433, `agent_automation_delete`
//! :2447, `agent_automation_run_now` :2455, `agent_automation_runs`
//! :2466, `agent_automation_mark_read` :2489,
//! `agent_automation_preview_schedule` :2512,
//! `agent_automation_export_markdown` :2523,
//! `agent_automation_import_markdown` :2535,
//! `agent_session_schedule_create` :2561,
//! `agent_session_schedule_set_paused` :2575. All hop through
//! `ipc::host(cx).runtime` (composer.rs fetch()'s shape).

use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::{AnyElement, Role, ScrollHandle, prelude::FluentBuilder};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Render, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_agent::{
    AgentAutomation, AgentTask, AutomationRun, AutomationRunStatus, AutomationSnapshot, AutomationTrigger,
    SaveAutomationInput,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use std::sync::Arc;

/// `AUTOMATIONS_KIND`, model.ts:12.
pub const AUTOMATIONS_KIND: &str = "agent-automations";

/// `AUTOMATIONS_KEY`, model.ts:13.
pub const AUTOMATIONS_KEY: &str = "agent:automations";

/// Row height, the agents list's ROW_HEIGHT.
pub const ROW_HEIGHT: f32 = 24.0;

/// `AutomatedRunFilter`, automationsModel.ts:24.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutomatedRunFilter {
    #[default]
    Attention,
    All,
    Hidden,
}

impl AutomatedRunFilter {
    /// The tool window's filter labels (AgentsView's filter menu); the
    /// catalog keys are TS-exact.
    pub fn label(self) -> &'static str {
        match self {
            AutomatedRunFilter::Attention => "Latest & Active",
            AutomatedRunFilter::All => "Show All",
            AutomatedRunFilter::Hidden => "Hide All",
        }
    }
}

/// `isAutomationActivelyScheduled`, automationsModel.ts:264.
pub fn is_automation_actively_scheduled(a: &AgentAutomation) -> bool {
    if !a.enabled {
        return false;
    }
    match &a.trigger {
        AutomationTrigger::Manual => a.next_run_override_ms.is_some(),
        AutomationTrigger::OneShot { .. } => a.next_run_ms.is_some() || a.next_run_override_ms.is_some(),
        _ => true,
    }
}

/// Snapshot order is the editor's order: AutomationsEditor.tsx:100
/// filters (name / prompt text / provider) but never re-sorts —
/// `compare_automations_by_schedule` is kept for callers that need the
/// "enabled soonest first, then enabled idle, then paused" grouping.
pub fn compare_automations_by_schedule(a: &AgentAutomation, b: &AgentAutomation) -> std::cmp::Ordering {
    fn tier(x: &AgentAutomation) -> i8 {
        if !x.enabled {
            2
        } else if x.next_run_ms.is_some() {
            0
        } else {
            1
        }
    }
    let t = tier(a).cmp(&tier(b));
    if t != std::cmp::Ordering::Equal {
        return t;
    }
    if a.enabled
        && b.enabled
        && let (Some(a_next), Some(b_next)) = (a.next_run_ms, b.next_run_ms)
    {
        let next = a_next.total_cmp(&b_next);
        if next != std::cmp::Ordering::Equal {
            return next;
        }
    }
    let upd = b.updated_ms.total_cmp(&a.updated_ms);
    if upd != std::cmp::Ordering::Equal {
        return upd;
    }
    a.name.cmp(&b.name)
}

/// `triggersEqual`, automationsModel.ts:290.
pub fn triggers_equal(a: &AutomationTrigger, b: &AutomationTrigger) -> bool {
    use AutomationTrigger::*;
    match (a, b) {
        (Manual, Manual) => true,
        (OneShot { run_at_ms: x }, OneShot { run_at_ms: y }) => x == y,
        (Hourly { minute: x, time_zone: tx }, Hourly { minute: y, time_zone: ty }) => x == y && tx == ty,
        (Daily { hour: hx, minute: mx, time_zone: tx }, Daily { hour: hy, minute: my, time_zone: ty })
        | (Daily { hour: hx, minute: mx, time_zone: tx }, Weekdays { hour: hy, minute: my, time_zone: ty })
        | (Weekdays { hour: hx, minute: mx, time_zone: tx }, Daily { hour: hy, minute: my, time_zone: ty })
        | (Weekdays { hour: hx, minute: mx, time_zone: tx }, Weekdays { hour: hy, minute: my, time_zone: ty }) => {
            // Daily and Weekdays compare within their own kind only
            // (automationsModel.ts:300 falls through to `b.kind === a.kind`).
            std::mem::discriminant(a) == std::mem::discriminant(b) && hx == hy && mx == my && tx == ty
        }
        (
            Weekly { days: dx, hour: hx, minute: mx, time_zone: tx },
            Weekly { days: dy, hour: hy, minute: my, time_zone: ty },
        ) => hx == hy && mx == my && tx == ty && dx == dy,
        (Cron { expression: ex, time_zone: tx }, Cron { expression: ey, time_zone: ty }) => ex == ey && tx == ty,
        _ => false,
    }
}

/// `latestAutomatedTaskIds`, automationsModel.ts:797: the newest
/// non-archived task id per automation (by runNumber, then updated).
pub fn latest_automated_task_ids<'a>(tasks: impl IntoIterator<Item = &'a AgentTask>) -> Vec<String> {
    let mut latest: std::collections::BTreeMap<String, &AgentTask> = Default::default();
    for task in tasks {
        let Some(auto) = task.automation.as_deref() else { continue };
        if task.status == ide_agent::AgentStatus::Archived {
            continue;
        }
        let key = auto.automation_id.clone();
        match latest.get(&key) {
            None => {
                latest.insert(key, task);
            }
            Some(prev) => {
                let run_diff =
                    auto.run_number as i64 - prev.automation.as_deref().map(|a| a.run_number as i64).unwrap_or(0);
                let time_diff = task.updated_ms - prev.updated_ms;
                if run_diff > 0 || (run_diff == 0 && time_diff > 0.0) {
                    latest.insert(key, task);
                }
            }
        }
    }
    latest.into_values().map(|t| t.id.clone()).collect()
}

/// `automatedTaskVisible`, automationsModel.ts:817: whether an automated
/// task appears in the Agents tree under `filter`.
pub fn automated_task_visible(
    task: &AgentTask,
    unread: &[String],
    filter: AutomatedRunFilter,
    latest_task_ids: &[String],
) -> bool {
    let Some(_) = task.automation.as_deref() else { return true };
    match filter {
        AutomatedRunFilter::All => true,
        AutomatedRunFilter::Hidden => false,
        AutomatedRunFilter::Attention => {
            super::model::is_busy(task.status)
                || super::model::is_interrupted(task)
                || matches!(task.status, ide_agent::AgentStatus::Failed | ide_agent::AgentStatus::Limited)
                || unread.iter().any(|u| u == &task.id)
                || (task.status != ide_agent::AgentStatus::Archived && latest_task_ids.contains(&task.id))
        }
    }
}

/// `parseIntervalSeconds`, automationsModel.ts:840: `10m`, `2h`, `1d`;
/// clamped to a 10s minimum.
pub fn parse_interval_seconds(raw: &str) -> Option<u64> {
    let trimmed = raw.trim().to_lowercase();
    let split = trimmed.find(|c: char| !c.is_ascii_digit()).unwrap_or(trimmed.len());
    let (digits, unit) = trimmed.split_at(split);
    let val: u64 = digits.parse().ok()?;
    if val == 0 {
        return None;
    }
    let mult = match unit.trim() {
        "" | "m" | "min" | "mins" | "minute" | "minutes" => 60,
        "s" | "sec" | "secs" | "second" | "seconds" => 1,
        "h" | "hr" | "hrs" | "hour" | "hours" => 3600,
        "d" | "day" | "days" => 86_400,
        _ => return None,
    };
    Some((val * mult).max(10))
}

/// `ParsedScheduleCommand`, automationsModel.ts:853.
#[derive(Clone, Debug, PartialEq)]
pub enum ParsedScheduleCommand {
    Loop { interval_secs: u64, prompt: String },
    SendLater { delay_secs: u64, prompt: String },
    Automate { prompt: String },
}

/// `parseScheduleSlashCommand`, automationsModel.ts:858: `/loop`,
/// `/every`, `/after`, `/in`, `/automate`.
pub fn parse_schedule_slash_command(raw: &str) -> Option<ParsedScheduleCommand> {
    let trimmed = raw.trim();
    let lower = trimmed.to_lowercase();
    let after_command = |name: &str| -> Option<&str> {
        lower
            .strip_prefix('/')
            .and_then(|rest| rest.strip_prefix(name).map(|tail| &trimmed[1 + name.len()..1 + name.len() + tail.len()]))
            .filter(|tail| tail.starts_with(' ') || tail.is_empty())
    };
    for name in ["loop", "every"] {
        if let Some(tail) = after_command(name)
            && let Some((interval, prompt)) = tail.trim().split_once(char::is_whitespace)
            && let Some(secs) = parse_interval_seconds(interval)
            && !prompt.trim().is_empty()
        {
            return Some(ParsedScheduleCommand::Loop { interval_secs: secs, prompt: prompt.trim().to_owned() });
        }
    }
    for name in ["after", "in"] {
        if let Some(tail) = after_command(name)
            && let Some((delay, prompt)) = tail.trim().split_once(char::is_whitespace)
            && let Some(secs) = parse_interval_seconds(delay)
            && !prompt.trim().is_empty()
        {
            return Some(ParsedScheduleCommand::SendLater { delay_secs: secs, prompt: prompt.trim().to_owned() });
        }
    }
    if let Some(tail) = after_command("automate") {
        return Some(ParsedScheduleCommand::Automate { prompt: tail.trim().to_owned() });
    }
    None
}

/// SHORT_DAYS, automationsModel.ts:883.
const SHORT_DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

fn pad2(n: u8) -> String {
    format!("{n:02}")
}

/// `describeTrigger`, automationsModel.ts:889. `tx` localizes the word
/// parts, exactly the TS split.
pub fn describe_trigger(trigger: &AutomationTrigger, tx: impl Fn(&str) -> String) -> String {
    match trigger {
        AutomationTrigger::Manual => tx("Manual only"),
        AutomationTrigger::Hourly { minute, .. } => format!(":{} {}", pad2(*minute), tx("every hour")),
        AutomationTrigger::Daily { hour, minute, .. } => format!("{} · {}:{}", tx("Daily"), pad2(*hour), pad2(*minute)),
        AutomationTrigger::Weekdays { hour, minute, .. } => {
            format!("{} · {}:{}", tx("Weekdays"), pad2(*hour), pad2(*minute))
        }
        AutomationTrigger::Weekly { days, hour, minute, .. } => {
            let days = days.iter().map(|d| SHORT_DAYS[(*d as usize).min(6)]).collect::<Vec<_>>().join(", ");
            format!("{} · {}:{}", days, pad2(*hour), pad2(*minute))
        }
        AutomationTrigger::Cron { expression, time_zone } => {
            format!("{expression} ({})", if time_zone.is_empty() { "local" } else { time_zone.as_str() })
        }
        AutomationTrigger::OneShot { run_at_ms } => {
            if *run_at_ms > 0.0 {
                format!("{} · {}", tx("Once"), format_short_timestamp(Some(*run_at_ms)))
            } else {
                tx("Once")
            }
        }
    }
}

/// `formatShortTimestamp`, automationsModel.ts:910: hand-rolled
/// month/day hh:mm (the zh.ts catalogs carry no locale format here; TS
/// defers to Intl with an undefined locale). "—" without a timestamp.
pub fn format_short_timestamp(ms: Option<f64>) -> String {
    let Some(ms) = ms.filter(|m| m.is_finite() && *m > 0.0) else { return "—".to_owned() };
    let (year, month, day, hour, minute) = civil_from_ms(ms);
    let _ = year;
    format!("{} {}, {:02}:{:02}", MONTH_ABBR[(month - 1) as usize], day, hour, minute)
}

const MONTH_ABBR: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Days since the 1970 epoch -> civil date (the prettyDate.ts:34-53 hand
/// parse, same as B9's github model).
fn civil_from_ms(ms: f64) -> (i64, u32, u32, u32, u32) {
    let days = (ms / 86_400_000.0).floor() as i64;
    let secs_of_day = ((ms / 1000.0).floor() as i64).rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    (year, month, day, (secs_of_day / 3600) as u32, ((secs_of_day % 3600) / 60) as u32)
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `formatLoopInterval`, automationsModel.ts:920: "10m", "2h", "1d".
pub fn format_loop_interval(secs: u64) -> String {
    if secs.is_multiple_of(86_400) {
        format!("{}d", secs / 86_400)
    } else if secs.is_multiple_of(3600) {
        format!("{}h", secs / 3600)
    } else if secs.is_multiple_of(60) {
        format!("{}m", secs / 60)
    } else {
        format!("{secs}s")
    }
}

/// The runs-tab filter, AutomationsEditor.tsx:93 + :488-495.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunFilter {
    #[default]
    All,
    Unread,
    NeedsInput,
}

impl RunFilter {
    /// The Select options' labels, AutomationsEditor.tsx:489-493.
    pub fn label(self) -> &'static str {
        match self {
            RunFilter::All => "All runs",
            RunFilter::Unread => "Unread only",
            RunFilter::NeedsInput => "Waiting for input",
        }
    }

    /// Cycle order for the keyboard/button group, AutomationsEditor.tsx:488-495.
    pub const ALL: [RunFilter; 3] = [RunFilter::All, RunFilter::Unread, RunFilter::NeedsInput];
}

/// `filteredRuns`, AutomationsEditor.tsx:120-127.
pub fn filter_runs<'a>(
    runs: impl IntoIterator<Item = &'a AutomationRun>,
    filter: RunFilter,
    query: &str,
) -> Vec<&'a AutomationRun> {
    let q = query.trim().to_lowercase();
    runs.into_iter()
        .filter(|r| match filter {
            RunFilter::Unread => r.unread,
            RunFilter::NeedsInput => r.status == AutomationRunStatus::NeedsInput,
            RunFilter::All => true,
        })
        .filter(|r| {
            q.is_empty() || r.automation_name.to_lowercase().contains(&q) || r.provider.to_lowercase().contains(&q)
        })
        .collect()
}

/// `filteredAutomations`, AutomationsEditor.tsx:104-115: query over name,
/// prompt text and provider, then the schedule order.
pub fn filter_automations<'a>(
    automations: impl IntoIterator<Item = &'a AgentAutomation>,
    query: &str,
) -> Vec<&'a AgentAutomation> {
    let q = query.trim().to_lowercase();
    automations
        .into_iter()
        .filter(|a| {
            q.is_empty()
                || a.name.to_lowercase().contains(&q)
                || a.prompt.text.to_lowercase().contains(&q)
                || a.provider.to_lowercase().contains(&q)
        })
        .collect()
}

/// `AutomationDialogRequest`, automationsModel.ts:663: the dialog's state
/// (the overlay itself is rhino's registration; the model owns open /
/// prefill).
#[derive(Clone, Debug, Default)]
pub struct AutomationDialogRequest {
    pub open: bool,
    /// The automation being edited.
    pub editing: Option<AgentAutomation>,
    pub prefill_prompt: String,
    pub prefill_name: String,
}

/// The editor's tabs, `activeTab`, automationsModel.ts:675.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutomationsTab {
    #[default]
    Schedules,
    Runs,
}

impl AutomationsTab {
    pub fn label(self) -> &'static str {
        match self {
            AutomationsTab::Schedules => "Schedules",
            AutomationsTab::Runs => "Run History",
        }
    }
}

/// The editor-kind model, `AutomationsState` (automationsModel.ts:671)
/// minus the dialog (kept above) — GPUI-free.
#[derive(Clone, Debug, Default)]
pub struct AutomationsModel {
    pub loaded: bool,
    pub error: Option<String>,
    pub snapshot: Option<AutomationSnapshot>,
    pub tab: AutomationsTab,
    pub run_filter: AutomatedRunFilter,
    /// The runs tab's local filter, AutomationsEditor.tsx:93
    /// (`useState<"all" | "unread" | "needsInput">("all")`).
    pub editor_run_filter: RunFilter,
    pub query: String,
    pub dialog: AutomationDialogRequest,
    /// `exportState`, AutomationsEditor.tsx:101: the exported automation's
    /// name and markdown, shown by the export overlay.
    pub export: Option<(String, String)>,
    /// The import overlay's pasted markdown and error, AutomationsEditor.tsx:96-99.
    pub import_open: bool,
    pub import_error: Option<String>,
    /// `previewState`, AutomationDialog.tsx:386-395: the trigger's next
    /// firings and the preview error.
    pub preview: Vec<f64>,
    pub preview_error: Option<String>,
}

impl AutomationsModel {
    /// The host pill's schedule count line, AutomationsEditor.tsx:413.
    pub fn active_schedules_label(&self, tx: &impl Fn(&str, &[(&str, String)]) -> String) -> Option<String> {
        let host = self.snapshot.as_ref()?.host.clone();
        let label = if host.active_schedules == 1 {
            tx("1 active schedule", &[])
        } else {
            tx("{activeSchedules} active schedules", &[("activeSchedules", host.active_schedules.to_string())])
        };
        Some(label)
    }

    /// `seed` from a snapshot: corpus tests inject canned snapshots.
    pub fn seed(&mut self, snapshot: AutomationSnapshot) {
        self.loaded = true;
        self.error = None;
        self.snapshot = Some(snapshot);
    }

    pub fn seed_error(&mut self, error: String) {
        self.loaded = true;
        self.error = Some(error);
    }
}

/// What the pane tells the shell: a run's session should open
/// (AutomationsEditor.tsx:751 `Open Session`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutomationsEvent {
    OpenSession {
        task: String,
    },
    /// The New Automation button (AutomationsEditor.tsx:434).
    NewAutomation,
}

impl EventEmitter<AutomationsEvent> for AutomationsPane {}

/// The Automations editor-kind pane. Model-first: render reads
/// [`AutomationsModel`]; ops hop the host runtime.
pub struct AutomationsPane {
    theme: IslandsTheme,
    model: AutomationsModel,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    /// The filter search input, AutomationsEditor.tsx:483-487.
    query_input: Entity<InputState>,
    /// The import dialog's pasted markdown, AutomationsEditor.tsx:847.
    import_text: Entity<TextareaState>,
    _load: Option<Task<()>>,
    _op: Option<Task<()>>,
}

/// Convenience constructor; the editor-kind registration
/// (AUTOMATIONS_KIND / AUTOMATIONS_KEY) is rhino's main.rs hunk.
pub fn automations_pane(window: &mut Window, cx: &mut App) -> Entity<AutomationsPane> {
    cx.new(|cx| AutomationsPane::new(window, cx))
}

impl AutomationsPane {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Filter automations and runs", &[]))
        });
        let import_text = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_auto_grow(3, 8, cx);
            state
        });
        cx.subscribe(&query_input, |pane, input, _: &InputEvent, cx| {
            pane.model.query = input.read(cx).value().to_string();
            cx.notify();
        })
        .detach();
        cx.subscribe(&import_text, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        let pane = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            model: AutomationsModel::default(),
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            query_input,
            import_text,
            _load: None,
            _op: None,
        };
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|pane, cx| {
            pane.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        pane
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }

    pub fn model(&self) -> &AutomationsModel {
        &self.model
    }

    pub fn model_mut(&mut self) -> &mut AutomationsModel {
        &mut self.model
    }

    /// `refreshAutomations`, automationsModel.ts:752: the snapshot load
    /// (`agent_automation_snapshot`), host-runtime hop.
    pub fn fetch(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(load_snapshot(host, false))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                match result {
                    Ok(snapshot) => pane.model.seed(snapshot),
                    Err(e) => pane.model.seed_error(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// `setEnabled`, AutomationsEditor.tsx:624's toggle.
    pub fn set_enabled(&mut self, id: &str, enabled: bool, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.op(cx, move |host| async move {
            ide_host::ops::agent::agent_automation_set_enabled(&host, WindowRegistry::MAIN, id.to_owned(), enabled)
                .await
                .map(|_| ())
        });
    }

    /// `runNow`, AutomationsEditor.tsx:620.
    pub fn run_now(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.op(cx, move |host| async move {
            ide_host::ops::agent::agent_automation_run_now(&host, WindowRegistry::MAIN, id.to_owned()).await.map(|_| ())
        });
    }

    /// `pauseAll`, AutomationsSettingsPage's pause-all.
    pub fn pause_all(&mut self, cx: &mut Context<Self>) {
        self.op(cx, move |host| async move {
            ide_host::ops::agent::agent_automation_pause_all(&host, WindowRegistry::MAIN, true).await.map(|_| ())
        });
    }

    /// `markRead`, AutomationsEditor.tsx:498's Mark All as Read.
    pub fn mark_all_read(&mut self, cx: &mut Context<Self>) {
        self.op(cx, move |host| async move {
            ide_host::ops::agent::agent_automation_mark_read(&host, WindowRegistry::MAIN, None, None).await.map(|_| ())
        });
    }

    /// The run row's Mark as Read, AutomationsEditor.tsx:735.
    pub fn mark_run_read(&mut self, run_id: &str, cx: &mut Context<Self>) {
        let run_id = run_id.to_owned();
        self.op(cx, move |host| async move {
            ide_host::ops::agent::agent_automation_mark_read(&host, WindowRegistry::MAIN, Some(run_id), None)
                .await
                .map(|_| ())
        });
    }

    /// `handleDelete`, AutomationsEditor.tsx:210.
    pub fn delete(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.op(cx, move |host| async move {
            ide_host::ops::agent::agent_automation_delete(&host, WindowRegistry::MAIN, id).await.map(|_| ())
        });
    }

    /// `loadMoreRuns`, automationsModel.ts:765: appends the next runs page
    /// (50 per fetch, AutomationsEditor.tsx:796's backend.runs page size).
    pub fn load_more_runs(&mut self, cx: &mut Context<Self>) {
        let cursor = self.model.snapshot.as_ref().and_then(|s| s.runs_next_cursor);
        let Some(cursor) = cursor else { return };
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    ide_host::ops::agent::agent_automation_runs(
                        &host,
                        WindowRegistry::MAIN,
                        None,
                        Some(cursor),
                        Some(50),
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                if let (Ok(page), Some(snapshot)) = (result, pane.model.snapshot.as_mut()) {
                    // Dedup by run id, automationsModel.ts:771-776.
                    let seen: std::collections::HashSet<String> = snapshot.runs.iter().map(|r| r.id.clone()).collect();
                    snapshot.runs.extend(page.runs.into_iter().filter(|r| !seen.contains(&r.id)));
                    snapshot.runs_next_cursor = page.next_cursor;
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// `handleExport`, AutomationsEditor.tsx:232-244: fetch the markdown and
    /// show the export overlay.
    pub fn export_markdown(&mut self, id: &str, name: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        let name = name.to_owned();
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    ide_host::ops::agent::agent_automation_export_markdown(&host, WindowRegistry::MAIN, id).await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                match result {
                    Ok(markdown) => pane.model.export = Some((name, markdown)),
                    Err(e) => pane.model.error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// `handleImport`, AutomationsEditor.tsx:246-261: `provider` falls back
    /// to "claude" when the registry is empty (TS `providers[0]?.id ??
    /// "claude"`, AutomationsEditor.tsx:253).
    pub fn import_markdown(&mut self, markdown: String, chat_only: bool, provider: String, cx: &mut Context<Self>) {
        if markdown.trim().is_empty() {
            // "Paste a .automation.md template first."
            self.model.import_error = Some("Paste a .automation.md template first.".to_owned());
            cx.notify();
            return;
        }
        self.model.import_error = None;
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    ide_host::ops::agent::agent_automation_import_markdown(
                        &host,
                        WindowRegistry::MAIN,
                        markdown,
                        chat_only,
                        provider,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| match result {
                Ok(_) => {
                    pane.model.import_open = false;
                    pane.fetch(cx);
                }
                Err(e) => {
                    pane.model.import_error = Some(e.to_string());
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// `save`, AutomationDialog.tsx:573-655: creates or updates. The
    /// caller seeds name/prompt validation first
    /// ("Enter a name for the automation." / "Enter instructions for the
    /// agent.", AutomationDialog.tsx:575-581).
    pub fn save(&mut self, input: SaveAutomationInput, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result =
                runtime
                    .spawn(async move {
                        ide_host::ops::agent::agent_automation_save(&host, WindowRegistry::MAIN, input).await
                    })
                    .await
                    .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                if result.is_ok() {
                    pane.model.dialog = AutomationDialogRequest::default();
                }
                pane.fetch(cx);
            })
            .ok();
        }));
    }

    /// `duplicate_input`, AutomationsEditor.tsx:177-197: the duplicate menu
    /// item's save payload (name + " (Copy)", enabled = false, id dropped).
    pub fn duplicate_input(auto: &AgentAutomation) -> SaveAutomationInput {
        SaveAutomationInput {
            id: None,
            name: format!("{} (Copy)", auto.name),
            enabled: false,
            prompt: auto.prompt.clone(),
            workspace: auto.workspace.clone(),
            continuity: auto.continuity,
            provider: auto.provider.clone(),
            config: auto.config.clone(),
            permissions: auto.permissions,
            mcp_overrides: auto.mcp_overrides.clone(),
            skill_overrides: auto.skill_overrides.clone(),
            memory_overrides: auto.memory_overrides.clone(),
            trigger: auto.trigger.clone(),
            allow_agent_schedule: auto.allow_agent_schedule,
            clear_override: false,
            misfire_policy: auto.misfire_policy,
            disable_after_ms: auto.disable_after_ms,
            max_runs: auto.max_runs,
        }
    }

    pub fn duplicate(&mut self, auto: &AgentAutomation, cx: &mut Context<Self>) {
        self.save(Self::duplicate_input(auto), cx);
    }

    /// `previewSchedule`, AutomationDialog.tsx:391-401: the trigger's next
    /// 3 firings, skipped for Manual (the useEffect's early return,
    /// AutomationDialog.tsx:388).
    pub fn preview_schedule(&mut self, trigger: AutomationTrigger, cx: &mut Context<Self>) {
        if matches!(trigger, AutomationTrigger::Manual) {
            self.model.preview.clear();
            self.model.preview_error = None;
            cx.notify();
            return;
        }
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result =
                runtime
                    .spawn(async move {
                        ide_host::ops::agent::agent_automation_preview_schedule(&host, trigger, Some(3)).await
                    })
                    .await
                    .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                match result {
                    Ok(runs) => {
                        pane.model.preview = runs;
                        pane.model.preview_error = None;
                    }
                    Err(e) => {
                        pane.model.preview = Vec::new();
                        pane.model.preview_error = Some(e.to_string());
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// The shared host-runtime hop for fire-and-refresh ops: run the op,
    /// then reload the snapshot (the `automationsChanged` event the TS
    /// side listens for carries the same reload).
    fn op<F, Fut>(&mut self, cx: &mut Context<Self>, op: F)
    where
        F: FnOnce(Arc<Host>) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ide_core::IdeResult<()>> + Send + 'static,
    {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result =
                runtime.spawn(op(host)).await.unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            let _ = result;
            this.update(cx, |pane, cx| {
                pane.fetch(cx);
            })
            .ok();
        }));
    }

    /// One schedule row, AutomationsEditor.tsx:544-690: status dot state
    /// label (Active/Idle/Paused, :585-587), name, trigger description,
    /// unread badge (:603-609), Run Now (:618-621), pause/resume toggle
    /// (:622-627), Edit (:628-631), Duplicate (:375-377), Export
    /// (:379-383), Delete (:385-393).
    fn render_automation_row(&self, auto: &AgentAutomation, idx: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let describe = |key: &str| tx.tx(key, &[]);
        let schedule = describe_trigger(&auto.trigger, describe);
        let id = auto.id.clone();
        let toggle_id = auto.id.clone();
        let edit_id = auto.id.clone();
        let dup = auto.clone();
        let export_id = auto.id.clone();
        let export_name = auto.name.clone();
        let delete_id = auto.id.clone();
        // AutomationsEditor.tsx:587: Active when actively scheduled, Idle
        // when enabled without a pending run, Paused otherwise.
        let state = if is_automation_actively_scheduled(auto) {
            "Active"
        } else if auto.enabled {
            "Idle"
        } else {
            "Paused"
        };
        div()
            .id(("automation-row", idx))
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .flex_none()
            .child(
                div()
                    .id(("automation-state", idx))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .px(px(spacing.one))
                    .child(
                        Label::new(tx.tx(state, &[]))
                            .text_size(px(typography.fs_small))
                            .font_family(typography.font_ui)
                            .text_color(if auto.enabled { theme.ink_secondary() } else { theme.ink_faint() }),
                    ),
            )
            .child(
                Label::new(auto.name.clone())
                    .id(("automation-name", idx))
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(schedule)
                    .id(("automation-schedule", idx))
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(theme.ink_faint()),
            )
            .when(auto.unread_runs > 0, |el| {
                let unread = if auto.unread_runs == 1 {
                    tx.tx("1 unread", &[])
                } else {
                    tx.tx("{unreadRuns} unread", &[("unreadRuns", &auto.unread_runs.to_string())])
                };
                el.child(
                    Label::new(unread)
                        .id(("automation-unread", idx))
                        .text_size(px(typography.fs_small))
                        .font_family(typography.font_ui)
                        .text_color(theme.accent()),
                )
            })
            .child(div().id(("automation-spacer", idx)).flex_1())
            .child(
                div()
                    .id(("automation-run-now", idx))
                    .role(Role::Button)
                    .tab_index(0)
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .px(px(spacing.one))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| pane.run_now(&id, cx)))
                    .child(
                        Label::new(tx.tx("Run Now", &[]))
                            .text_size(px(typography.fs_small))
                            .font_family(typography.font_ui),
                    ),
            )
            .child(
                div()
                    .id(("automation-toggle", idx))
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(tx.tx(if auto.enabled { "Pause Schedule" } else { "Resume Schedule" }, &[]))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .px(px(spacing.one))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| {
                        pane.set_enabled(
                            &toggle_id,
                            !pane
                                .model
                                .snapshot
                                .as_ref()
                                .is_some_and(|s| s.automations.iter().any(|a| a.id == toggle_id && a.enabled)),
                            cx,
                        );
                    }))
                    .child(
                        Label::new(tx.tx(if auto.enabled { "Pause Schedule" } else { "Resume Schedule" }, &[]))
                            .text_size(px(typography.fs_small))
                            .font_family(typography.font_ui),
                    ),
            )
            .child(
                div()
                    .id(("automation-edit", idx))
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(tx.tx("Edit Automation", &[]))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .px(px(spacing.one))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| {
                        // openAutomationDialog({ editing: auto }),
                        // AutomationsEditor.tsx:628-631.
                        if let Some(editing) = pane
                            .model
                            .snapshot
                            .as_ref()
                            .and_then(|snapshot| snapshot.automations.iter().find(|a| a.id == edit_id).cloned())
                        {
                            pane.model.dialog =
                                AutomationDialogRequest { open: true, editing: Some(editing), ..Default::default() };
                            cx.notify();
                        }
                    }))
                    .child(
                        Label::new(tx.tx("Edit Automation", &[]))
                            .text_size(px(typography.fs_small))
                            .font_family(typography.font_ui),
                    ),
            )
            .child(
                div()
                    .id(("automation-duplicate", idx))
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(tx.tx("Duplicate", &[]))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .px(px(spacing.one))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| pane.duplicate(&dup, cx)))
                    .child(
                        Label::new(tx.tx("Duplicate", &[]))
                            .text_size(px(typography.fs_small))
                            .font_family(typography.font_ui),
                    ),
            )
            .child(
                div()
                    .id(("automation-export", idx))
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(tx.tx("Export .automation.md…", &[]))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .px(px(spacing.one))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| {
                        pane.export_markdown(&export_id, &export_name, cx);
                    }))
                    .child(
                        Label::new(tx.tx("Export .automation.md…", &[]))
                            .text_size(px(typography.fs_small))
                            .font_family(typography.font_ui),
                    ),
            )
            .child(
                div()
                    .id(("automation-delete", idx))
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(tx.tx("Delete…", &[]))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .px(px(spacing.one))
                    .text_color(theme.danger())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| pane.delete(&delete_id, cx)))
                    .child(
                        Label::new(tx.tx("Delete…", &[]))
                            .text_size(px(typography.fs_small))
                            .font_family(typography.font_ui),
                    ),
            )
            .into_any_element()
    }

    /// One run row, AutomationsEditor.tsx:696-790: status, automation name
    /// `#runNumber` (:718), Needs approval / Unread / Catch-up tags
    /// (:722-736), Mark as Read (:734-737), Open Session (:738-741), error
    /// (:743-746), started timestamp / origin / branch / diff / worktree
    /// meta (:747-774).
    fn render_run_row(&self, run: &AutomationRun, idx: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        // The status text, RunStatusGlyph's aria labels
        // (AutomationsEditor.tsx:903-910).
        let status = tx.tx(
            match run.status {
                AutomationRunStatus::Running => "Running",
                AutomationRunStatus::NeedsInput => "Needs approval",
                AutomationRunStatus::Completed => "Completed",
                AutomationRunStatus::Failed => "Failed",
                AutomationRunStatus::Cancelled => "Cancelled",
            },
            &[],
        );
        let task = run.task_id.clone();
        let run_read_id = run.id.clone();
        // Manual run / Scheduled run, AutomationsEditor.tsx:757.
        let origin = match run.origin {
            ide_agent::AutomationRunOrigin::Manual => "Manual run",
            ide_agent::AutomationRunOrigin::Scheduled { .. } => "Scheduled run",
        };
        let ink = match run.status {
            AutomationRunStatus::Failed => theme.danger(),
            AutomationRunStatus::NeedsInput => theme.warning(),
            AutomationRunStatus::Running => theme.ink_muted(),
            _ => theme.ink_faint(),
        };
        div()
            .id(("run-row", idx))
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .flex_none()
            .child(
                Label::new(format!("{} #{}", run.automation_name, run.run_number))
                    .id(("run-name", idx))
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(status)
                    .id(("run-status", idx))
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(ink),
            )
            .when(run.unread, |el| {
                el.child(
                    Label::new(tx.tx("Unread", &[]))
                        .id(("run-unread", idx))
                        .text_size(px(typography.fs_small))
                        .font_family(typography.font_ui)
                        .text_color(theme.accent()),
                )
            })
            .child(
                Label::new(format!("{} · {}", format_short_timestamp(Some(run.started_ms)), tx.tx(origin, &[])))
                    .id(("run-origin", idx))
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(theme.ink_faint()),
            )
            .when_some(run.branch.clone(), |el, branch| {
                el.child(
                    Label::new(branch)
                        .id(("run-branch", idx))
                        .text_size(px(typography.fs_small))
                        .font_family(typography.font_ui)
                        .text_color(theme.ink_faint()),
                )
            })
            .when(run.added > 0 || run.removed > 0, |el| {
                // +n −m, AutomationsEditor.tsx:767-771.
                el.child(
                    Label::new(format!("+{} −{}", run.added, run.removed))
                        .id(("run-diff", idx))
                        .text_size(px(typography.fs_small))
                        .font_family(typography.font_ui)
                        .text_color(theme.ink_faint()),
                )
            })
            .when(run.worktree_cleaned, |el| {
                el.child(
                    Label::new(tx.tx("Zero-diff worktree cleaned", &[]))
                        .id(("run-cleaned", idx))
                        .text_size(px(typography.fs_small))
                        .font_family(typography.font_ui)
                        .text_color(theme.ink_faint()),
                )
            })
            .child(div().id(("run-spacer", idx)).flex_1())
            .when(run.unread, |el| {
                el.child(
                    div()
                        .id(("run-mark-read", idx))
                        .role(Role::Button)
                        .tab_index(0)
                        .aria_label(tx.tx("Mark as Read", &[]))
                        .rounded(px(IslandsTheme::RADIUS.control))
                        .px(px(spacing.one))
                        .text_color(theme.ink_secondary())
                        .hover(|s| s.bg(theme.palette.bg_tree_hover))
                        .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                        .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| {
                            pane.mark_run_read(&run_read_id, cx);
                        }))
                        .child(
                            Label::new(tx.tx("Mark as Read", &[]))
                                .text_size(px(typography.fs_small))
                                .font_family(typography.font_ui),
                        ),
                )
            })
            .when(run.task_id.as_deref().is_some(), |el| {
                el.child(
                    div()
                        .id(("run-open-session", idx))
                        .role(Role::Button)
                        .tab_index(0)
                        .rounded(px(IslandsTheme::RADIUS.control))
                        .px(px(spacing.one))
                        .text_color(theme.ink_secondary())
                        .hover(|s| s.bg(theme.palette.bg_tree_hover))
                        .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                        .on_click(cx.listener(move |_pane, _e: &ClickEvent, _w, cx| {
                            if let Some(task) = task.as_deref() {
                                cx.emit(AutomationsEvent::OpenSession { task: task.to_owned() });
                            }
                        }))
                        .child(
                            Label::new(tx.tx("Open Session", &[]))
                                .text_size(px(typography.fs_small))
                                .font_family(typography.font_ui),
                        ),
                )
            })
            .into_any_element()
    }
    /// The import dialog, AutomationsEditor.tsx:810-865: hint, paste area,
    /// error, Cancel + "Import Disabled" (the run() action, :833-838).
    fn render_import_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let error = self.model.import_error.clone();
        let markdown = self.import_text.read(cx).value().to_string();
        let import_text = self.import_text.clone();
        div()
            .id("automations-import-overlay")
            .absolute()
            .size_full()
            .top_0()
            .left_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(spacing.four))
            .bg(gpui_kit::gpui::black().alpha(0.5))
            .child(
                div()
                    .id("automations-import-panel")
                    .w(px(460.0))
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .rounded(px(IslandsTheme::RADIUS.island))
                    .p(px(spacing.two))
                    .child(
                        Label::new(tx.tx("Import .automation.md", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .when_some(error, |el, error| {
                        el.child(
                            Label::new(error)
                                .id("automations-import-error")
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.danger()),
                        )
                    })
                    .child(
                        Label::new(
                            tx.tx(
                                "Paste a portable .automation.md template (YAML frontmatter + prompt). Imported schedules start paused so you can review them before enabling.",
                                &[],
                            ),
                        )
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                    )
                    .child(Textarea::new(&import_text))
                    .child(
                        div()
                            .id("automations-import-buttons")
                            .flex()
                            .gap(px(spacing.one))
                            .child(
                                div()
                                    .id("automations-import-cancel")
                                    .role(Role::Button)
                                    .tab_index(0)
                                    .aria_label(tx.tx("Cancel", &[]))
                                    .rounded(px(IslandsTheme::RADIUS.control))
                                    .px(px(spacing.one))
                                    .text_color(theme.ink_secondary())
                                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                                    .on_click(cx.listener(|pane, _e: &ClickEvent, _w, cx| {
                                        pane.model.import_open = false;
                                        cx.notify();
                                    }))
                                    .child(
                                        Label::new(tx.tx("Cancel", &[]))
                                            .text_size(px(typography.fs_small))
                                            .font_family(typography.font_ui),
                                    ),
                            )
                            .child(
                                div()
                                    .id("automations-import-confirm")
                                    .role(Role::Button)
                                    .tab_index(0)
                                    .aria_label(tx.tx("Import Disabled", &[]))
                                    .rounded(px(IslandsTheme::RADIUS.control))
                                    .px(px(spacing.one))
                                    .text_color(theme.ink_secondary())
                                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                                    .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| {
                                        // The provider fallback, AutomationsEditor.tsx:253.
                                        pane.import_markdown(markdown.clone(), false, "claude".to_owned(), cx);
                                    }))
                                    .child(
                                        Label::new(tx.tx("Import Disabled", &[]))
                                            .text_size(px(typography.fs_small))
                                            .font_family(typography.font_ui),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The export dialog, AutomationsEditor.tsx:866-885: the read-only
    /// markdown, Close and "Copy Markdown" (:875-881).
    fn render_export_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let Some((_name, markdown)) = self.model.export.clone() else {
            return div().into_any_element();
        };
        div()
            .id("automations-export-overlay")
            .absolute()
            .size_full()
            .top_0()
            .left_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(spacing.four))
            .bg(gpui_kit::gpui::black().alpha(0.5))
            .child(
                div()
                    .id("automations-export-panel")
                    .w(px(460.0))
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .rounded(px(IslandsTheme::RADIUS.island))
                    .p(px(spacing.two))
                    .child(
                        Label::new(tx.tx("Export .automation.md", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(markdown)
                            .id("automations-export-markdown")
                            .line_height(px(typography.fs_small * 1.4))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    )
                    .child(
                        div()
                            .id("automations-export-buttons")
                            .flex()
                            .gap(px(spacing.one))
                            .child(
                                div()
                                    .id("automations-export-close")
                                    .role(Role::Button)
                                    .tab_index(0)
                                    .aria_label(tx.tx("Close", &[]))
                                    .rounded(px(IslandsTheme::RADIUS.control))
                                    .px(px(spacing.one))
                                    .text_color(theme.ink_secondary())
                                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                                    .on_click(cx.listener(|pane, _e: &ClickEvent, _w, cx| {
                                        pane.model.export = None;
                                        cx.notify();
                                    }))
                                    .child(
                                        Label::new(tx.tx("Close", &[]))
                                            .text_size(px(typography.fs_small))
                                            .font_family(typography.font_ui),
                                    ),
                            )
                            .child(
                                div()
                                    .id("automations-export-copy")
                                    .role(Role::Button)
                                    .tab_index(0)
                                    .aria_label(tx.tx("Copy Markdown", &[]))
                                    .rounded(px(IslandsTheme::RADIUS.control))
                                    .px(px(spacing.one))
                                    .text_color(theme.ink_secondary())
                                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                                    .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| {
                                        pane.model.export = None;
                                        cx.notify();
                                    }))
                                    .child(
                                        Label::new(tx.tx("Copy Markdown", &[]))
                                            .text_size(px(typography.fs_small))
                                            .font_family(typography.font_ui),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The render's body rows, AutomationsEditor.tsx:535-796: tab-switched
    /// list with per-tab empty state and the runs' Show more footer.
    fn body_rows(&mut self, cx: &mut Context<Self>) -> (bool, Vec<AnyElement>) {
        let Some(snapshot) = self.model.snapshot.clone() else { return (false, Vec::new()) };
        let query = self.model.query.clone();
        let tab = self.model.tab;
        match tab {
            AutomationsTab::Schedules => {
                let autos = filter_automations(snapshot.automations.iter(), &query);
                if autos.is_empty() {
                    // AutomationsEditor.tsx:538-541: the query variant names
                    // the mismatch instead of the marketing line.
                    let empty = if query.trim().is_empty() {
                        "Automate recurring agent workflows"
                    } else {
                        "No matching automations"
                    };
                    (false, vec![self.empty_body(empty, cx)])
                } else {
                    let mut out = Vec::new();
                    for (idx, auto) in autos.into_iter().enumerate() {
                        out.push(self.render_automation_row(auto, idx, cx));
                    }
                    (false, out)
                }
            }
            AutomationsTab::Runs => {
                let runs = filter_runs(snapshot.runs.iter(), self.model.editor_run_filter, &query);
                if runs.is_empty() {
                    // AutomationsEditor.tsx:694-709.
                    (false, vec![self.empty_body("No automation runs yet", cx)])
                } else {
                    let mut out = Vec::new();
                    for (idx, run) in runs.into_iter().enumerate() {
                        out.push(self.render_run_row(run, idx, cx));
                    }
                    // Show more, AutomationsEditor.tsx:790-796.
                    if snapshot.runs_next_cursor.is_some() {
                        out.push(self.show_more_row(cx));
                    }
                    (true, out)
                }
            }
        }
    }

    fn empty_body(&self, text: &str, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let _ = cx;
        div()
            .id("automations-empty")
            .flex_1()
            .p(px(spacing.two))
            .child(
                Label::new(i18n::text_catalogs(cx).tx(text, &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_faint()),
            )
            .into_any_element()
    }

    fn show_more_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        div()
            .id("automations-show-more")
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .child(
                div()
                    .id("automations-show-more-button")
                    .role(Role::Button)
                    .tab_index(0)
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .px(px(spacing.one))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(|pane, _e: &ClickEvent, _w, cx| pane.load_more_runs(cx)))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Show more", &[]))
                            .text_size(px(typography.fs_small))
                            .font_family(typography.font_ui),
                    ),
            )
            .into_any_element()
    }
}

async fn load_snapshot(host: Arc<Host>, remote: bool) -> ide_core::IdeResult<AutomationSnapshot> {
    ide_host::ops::agent::agent_automation_snapshot(&host, WindowRegistry::MAIN, remote).await
}

impl Render for AutomationsPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let loading = i18n::text_catalogs(cx).tx("Loading…", &[]);
        let snapshot = self.model.snapshot.clone();
        let body: AnyElement = if !self.model.loaded {
            div()
                .flex_1()
                .p(px(spacing.two))
                .child(
                    Label::new(loading)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                )
                .into_any_element()
        } else if let Some(error) = self.model.error.clone() {
            div()
                .flex_1()
                .p(px(spacing.two))
                .child(
                    Label::new(error)
                        .id("automations-error")
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.danger()),
                )
                .into_any_element()
        } else if snapshot.is_some() {
            let (_, rows) = self.body_rows(cx);
            div()
                .id("automations-list")
                .track_scroll(&self.scroll)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .py(px(spacing.half))
                .px(px(6.0))
                .children(rows)
                .into_any_element()
        } else {
            div().flex_1().into_any_element()
        };

        let import_overlay = self.render_import_overlay(cx);
        let export_overlay = self.render_export_overlay(cx);
        let tx = i18n::text_catalogs(cx);
        let title = tx.tx("Agent Automations", &[]);
        let new_automation = tx.tx("New Automation", &[]);
        let host_pill = self.model.active_schedules_label(&|key, params| {
            let n = params.iter().find(|(k, _)| *k == "activeSchedules").map(|(_, v)| v.clone()).unwrap_or_default();
            if key == "1 active schedule" { key.to_owned() } else { tx.tx(key, &[("activeSchedules", n.as_str())]) }
        });

        // Tab badges, AutomationsEditor.tsx:455-473: automations count on
        // Schedules, unread runs count (or run count) on Run History.
        let schedules_badge = snapshot.as_ref().map(|s| s.automations.len().to_string()).unwrap_or_default();
        let runs_badge = snapshot
            .as_ref()
            .map(|s| if s.host.unread_runs > 0 { s.host.unread_runs.to_string() } else { s.runs.len().to_string() })
            .unwrap_or_default();
        let unread_runs = snapshot.as_ref().map(|s| s.host.unread_runs).unwrap_or(0);

        div()
            .id("automations-pane")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("automations-header")
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .h(px(30.0))
                    .flex_none()
                    .child(
                        Label::new(title)
                            .text_size(px(typography.fs_small))
                            .font_family(typography.font_ui)
                            .text_color(theme.ink_muted()),
                    )
                    .when_some(host_pill, |el, label| {
                        el.child(
                            Label::new(label)
                                .id("automations-host-pill")
                                .text_size(px(typography.fs_small))
                                .font_family(typography.font_ui)
                                .text_color(theme.ink_faint()),
                        )
                    })
                    .child(div().id("automations-header-spacer").flex_1())
                    .child(
                        div()
                            .id("automations-import")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(tx.tx("Import .automation.md", &[]))
                            .rounded(px(IslandsTheme::RADIUS.control))
                            .px(px(spacing.one))
                            .text_color(theme.ink_secondary())
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click(cx.listener(|pane, _e: &ClickEvent, _w, cx| {
                                // headerMoreMenu's import item, AutomationsEditor.tsx:329-334.
                                pane.model.import_open = true;
                                pane.model.import_error = None;
                                cx.notify();
                            }))
                            .child(
                                Label::new(tx.tx("Import .automation.md", &[]))
                                    .text_size(px(typography.fs_small))
                                    .font_family(typography.font_ui),
                            ),
                    )
                    .when(
                        snapshot.as_ref().is_some_and(|s| s.automations.iter().any(is_automation_actively_scheduled)),
                        |el| {
                            // Pause All, AutomationsEditor.tsx:335-346.
                            el.child(
                                div()
                                    .id("automations-pause-all")
                                    .role(Role::Button)
                                    .tab_index(0)
                                    .aria_label(tx.tx("Pause All", &[]))
                                    .rounded(px(IslandsTheme::RADIUS.control))
                                    .px(px(spacing.one))
                                    .text_color(theme.ink_secondary())
                                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                                    .on_click(cx.listener(|pane, _e: &ClickEvent, _w, cx| pane.pause_all(cx)))
                                    .child(
                                        Label::new(tx.tx("Pause All", &[]))
                                            .text_size(px(typography.fs_small))
                                            .font_family(typography.font_ui),
                                    ),
                            )
                        },
                    )
                    .child(
                        div()
                            .id("automations-new")
                            .role(Role::Button)
                            .tab_index(0)
                            .rounded(px(IslandsTheme::RADIUS.control))
                            .px(px(spacing.one))
                            .text_color(theme.ink_secondary())
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click(cx.listener(|pane, _e: &ClickEvent, _w, cx| {
                                pane.model.dialog = AutomationDialogRequest {
                                    open: true,
                                    editing: None,
                                    prefill_prompt: String::new(),
                                    prefill_name: String::new(),
                                };
                                cx.emit(AutomationsEvent::NewAutomation);
                                cx.notify();
                            }))
                            .child(
                                Label::new(new_automation)
                                    .text_size(px(typography.fs_small))
                                    .font_family(typography.font_ui),
                            ),
                    ),
            )
            // The nav row: tabs, search field, run filter, Mark All as Read,
            // AutomationsEditor.tsx:448-503.
            .child(
                div()
                    .id("automations-nav")
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .h(px(30.0))
                    .flex_none()
                    .child(
                        div()
                            .id("automations-tab-schedules")
                            .role(Role::Button)
                            .tab_index(0)
                            .rounded(px(IslandsTheme::RADIUS.control))
                            .px(px(spacing.one))
                            .text_color(if self.model.tab == AutomationsTab::Schedules {
                                theme.ink()
                            } else {
                                theme.ink_faint()
                            })
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click(cx.listener(|pane, _e: &ClickEvent, _w, cx| {
                                pane.model.tab = AutomationsTab::Schedules;
                                cx.notify();
                            }))
                            .child(
                                Label::new(format!("{} ({})", tx.tx("Schedules", &[]), schedules_badge))
                                    .text_size(px(typography.fs_small))
                                    .font_family(typography.font_ui),
                            ),
                    )
                    .child(
                        div()
                            .id("automations-tab-runs")
                            .role(Role::Button)
                            .tab_index(0)
                            .rounded(px(IslandsTheme::RADIUS.control))
                            .px(px(spacing.one))
                            .text_color(if self.model.tab == AutomationsTab::Runs {
                                theme.ink()
                            } else {
                                theme.ink_faint()
                            })
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click(cx.listener(|pane, _e: &ClickEvent, _w, cx| {
                                pane.model.tab = AutomationsTab::Runs;
                                cx.notify();
                            }))
                            .child(
                                Label::new(format!("{} ({})", tx.tx("Run History", &[]), runs_badge))
                                    .text_size(px(typography.fs_small))
                                    .font_family(typography.font_ui),
                            ),
                    )
                    .child(div().id("automations-search").w(px(180.0)).child(Input::new(&self.query_input).h(px(24.0))))
                    .when(self.model.tab == AutomationsTab::Runs, |el| {
                        el.children(
                            // The run filter Select, AutomationsEditor.tsx:488-495, as a
                            // button group so it stays keyboard-operable.
                            RunFilter::ALL.map(|filter| {
                                let selected = self.model.editor_run_filter == filter;
                                div()
                                    .id(("automations-run-filter", filter as u8 as usize))
                                    .role(Role::Button)
                                    .tab_index(0)
                                    .aria_label(tx.tx(filter.label(), &[]))
                                    .rounded(px(IslandsTheme::RADIUS.control))
                                    .px(px(spacing.one))
                                    .text_color(if selected { theme.ink() } else { theme.ink_faint() })
                                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                                    .on_click(cx.listener(move |pane, _e: &ClickEvent, _w, cx| {
                                        pane.model.editor_run_filter = filter;
                                        cx.notify();
                                    }))
                                    .child(
                                        Label::new(tx.tx(filter.label(), &[]))
                                            .text_size(px(typography.fs_small))
                                            .font_family(typography.font_ui),
                                    )
                            }),
                        )
                        .when(unread_runs > 0, |el| {
                            // Mark All as Read, AutomationsEditor.tsx:496-499.
                            el.child(
                                div()
                                    .id("automations-mark-all-read")
                                    .role(Role::Button)
                                    .tab_index(0)
                                    .aria_label(tx.tx("Mark All as Read", &[]))
                                    .rounded(px(IslandsTheme::RADIUS.control))
                                    .px(px(spacing.one))
                                    .text_color(theme.ink_secondary())
                                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                                    .on_click(cx.listener(|pane, _e: &ClickEvent, _w, cx| pane.mark_all_read(cx)))
                                    .child(
                                        Label::new(tx.tx("Mark All as Read", &[]))
                                            .text_size(px(typography.fs_small))
                                            .font_family(typography.font_ui),
                                    ),
                            )
                        })
                    }),
            )
            .child(body)
            .when(self.model.import_open, |el| el.child(import_overlay))
            .when(self.model.export.is_some(), |el| el.child(export_overlay))
            .child(Scrollbar::vertical(&self.scroll).id("automations-scrollbar-thumb").styles(|styles| {
                styles
                    .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                    .thumb(|thumb| thumb.inset(px(2.)).radius(px(5.)).bg(theme.palette.scrollbar_thumb))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_agent::{AgentAutomation, AgentPrompt, AutomationWorkspace};

    fn automation(id: &str, name: &str, enabled: bool, next_run_ms: Option<f64>, updated_ms: f64) -> AgentAutomation {
        AgentAutomation {
            id: id.to_owned(),
            name: name.to_owned(),
            enabled,
            prompt: AgentPrompt::default(),
            workspace: AutomationWorkspace::Project {
                root: ide_core::IpcPath(std::path::PathBuf::from("/repo")),
                isolation: ide_agent::Isolation::Worktree,
                base: None,
                auto_clean_worktree: true,
            },
            continuity: Default::default(),
            last_task_id: None,
            provider: "test".to_owned(),
            config: Vec::new(),
            permissions: Default::default(),
            mcp_overrides: Default::default(),
            skill_overrides: Default::default(),
            memory_overrides: None,
            trigger: AutomationTrigger::Manual,
            allow_agent_schedule: false,
            misfire_policy: None,
            disable_after_ms: None,
            max_runs: None,
            next_run_ms,
            next_run_override_ms: None,
            next_prompt_override: None,
            paused_reason: None,
            run_count: 0,
            unread_runs: 0,
            created_ms: 0.0,
            updated_ms,
        }
    }

    fn run(id: &str, auto: &str, number: u32, status: AutomationRunStatus, unread: bool) -> AutomationRun {
        AutomationRun {
            id: id.to_owned(),
            automation_id: auto.to_owned(),
            automation_name: auto.to_owned(),
            run_number: number,
            task_id: Some(format!("task-{id}")),
            project_root: None,
            provider: "test".to_owned(),
            origin: ide_agent::AutomationRunOrigin::Manual,
            occurrence_id: None,
            owner_instance_id: None,
            owner_pid: None,
            status,
            started_ms: 0.0,
            finished_ms: None,
            error: None,
            unread,
            added: 0,
            removed: 0,
            branch: None,
            worktree_cleaned: false,
        }
    }

    #[test]
    fn interval_units_clamp_to_ten_seconds() {
        // automations.test.tsx:236-240.
        assert_eq!(parse_interval_seconds("5s"), Some(10));
        assert_eq!(parse_interval_seconds("10m"), Some(600));
        assert_eq!(parse_interval_seconds("2h"), Some(7200));
        assert_eq!(parse_interval_seconds("1d"), Some(86_400));
        assert_eq!(parse_interval_seconds("invalid"), None);
        assert_eq!(format_loop_interval(600), "10m");
        assert_eq!(format_loop_interval(7200), "2h");
        assert_eq!(format_loop_interval(86_400), "1d");
        assert_eq!(format_loop_interval(45), "45s");
    }

    #[test]
    fn slash_commands_parse() {
        // automations.test.tsx:244-258.
        assert_eq!(
            parse_schedule_slash_command("/loop 15m check CI status"),
            Some(ParsedScheduleCommand::Loop { interval_secs: 900, prompt: "check CI status".to_owned() })
        );
        assert_eq!(
            parse_schedule_slash_command("/after 2h run nightly suite"),
            Some(ParsedScheduleCommand::SendLater { delay_secs: 7200, prompt: "run nightly suite".to_owned() })
        );
        assert_eq!(
            parse_schedule_slash_command("/automate summarize PRs"),
            Some(ParsedScheduleCommand::Automate { prompt: "summarize PRs".to_owned() })
        );
        assert_eq!(parse_schedule_slash_command("/help"), None);
        assert_eq!(
            parse_schedule_slash_command("/every 30m poll"),
            Some(ParsedScheduleCommand::Loop { interval_secs: 1800, prompt: "poll".to_owned() })
        );
        assert_eq!(parse_schedule_slash_command("/loop 15m"), None);
    }

    #[test]
    fn describe_trigger_matches_ts_forms() {
        // automations.test.tsx:296.
        let identity = |s: &str| s.to_owned();
        assert_eq!(
            describe_trigger(
                &AutomationTrigger::Weekdays { hour: 9, minute: 30, time_zone: "local".to_owned() },
                identity
            ),
            "Weekdays · 09:30"
        );
        assert_eq!(describe_trigger(&AutomationTrigger::Manual, identity), "Manual only");
        assert_eq!(
            describe_trigger(&AutomationTrigger::Hourly { minute: 5, time_zone: "local".to_owned() }, identity),
            ":05 every hour"
        );
        assert_eq!(
            describe_trigger(
                &AutomationTrigger::Cron { expression: "0 9 * * *".to_owned(), time_zone: String::new() },
                identity
            ),
            "0 9 * * * (local)"
        );
    }

    #[test]
    fn triggers_equal_by_kind_and_fields() {
        use AutomationTrigger::*;
        assert!(triggers_equal(&Manual, &Manual));
        assert!(!triggers_equal(&Manual, &Hourly { minute: 0, time_zone: "local".into() }));
        let daily = Daily { hour: 9, minute: 0, time_zone: "local".into() };
        let weekdays = Weekdays { hour: 9, minute: 0, time_zone: "local".into() };
        assert!(triggers_equal(&daily.clone(), &daily));
        assert!(!triggers_equal(&daily, &weekdays));
        assert!(triggers_equal(
            &Weekly { days: vec![1, 3], hour: 9, minute: 0, time_zone: "local".into() },
            &Weekly { days: vec![1, 3], hour: 9, minute: 0, time_zone: "local".into() }
        ));
        assert!(triggers_equal(
            &Cron { expression: "0 9 * * *".into(), time_zone: "UTC".into() },
            &Cron { expression: "0 9 * * *".into(), time_zone: "UTC".into() }
        ));
    }

    #[test]
    fn schedule_order_enabled_soonest_first_then_paused() {
        let paused = automation("p", "Paused", false, None, 5.0);
        let mut soon = automation("s", "Soon", true, Some(1_000.0), 1.0);
        soon.trigger = AutomationTrigger::Daily { hour: 9, minute: 0, time_zone: "local".to_owned() };
        let mut later = automation("l", "Later", true, Some(2_000.0), 2.0);
        later.trigger = AutomationTrigger::Daily { hour: 9, minute: 0, time_zone: "local".to_owned() };
        let manual = automation("m", "Manual", true, None, 3.0);
        let mut autos = [paused.clone(), later.clone(), manual, soon.clone()];
        autos.sort_by(compare_automations_by_schedule);
        assert_eq!(autos.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), vec!["s", "l", "m", "p"]);
        assert!(is_automation_actively_scheduled(&soon));
        assert!(!is_automation_actively_scheduled(&paused));
    }

    #[test]
    fn filter_automations_matches_name_prompt_provider() {
        let mut a = automation("a", "Lint Sweep", true, None, 1.0);
        a.prompt.text = "run the linter".to_owned();
        let b = automation("b", "Nightly", true, None, 2.0);
        let out = filter_automations([&a, &b], "linter");
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, "a");
        assert_eq!(filter_automations([&a, &b], "").len(), 2);
    }

    #[test]
    fn runs_filter_by_unread_and_needs_input() {
        let ok = run("r1", "auto", 1, AutomationRunStatus::Completed, false);
        let unread = run("r2", "auto", 2, AutomationRunStatus::Completed, true);
        let waiting = run("r3", "auto", 3, AutomationRunStatus::NeedsInput, false);
        let runs = [ok, unread, waiting];
        assert_eq!(filter_runs(runs.iter(), RunFilter::All, "").len(), 3);
        assert_eq!(filter_runs(runs.iter(), RunFilter::Unread, "").len(), 1);
        assert_eq!(filter_runs(runs.iter(), RunFilter::NeedsInput, "").len(), 1);
        assert_eq!(filter_runs(runs.iter(), RunFilter::All, "auto").len(), 3);
        assert_eq!(filter_runs(runs.iter(), RunFilter::All, "nope").len(), 0);
        assert_eq!(filter_runs(runs.iter(), RunFilter::All, "TEST").len(), 3);
    }

    #[test]
    fn active_schedules_label_singular_and_plural() {
        let mut model = AutomationsModel::default();
        let mut snapshot = AutomationSnapshot {
            automations: Vec::new(),
            runs: Vec::new(),
            runs_next_cursor: None,
            session_schedules: Vec::new(),
            host: ide_agent::SchedulerHostStatus {
                remote: false,
                host_label: "Local Host".to_owned(),
                active_schedules: 1,
                running_runs: 0,
                needs_input_runs: 0,
                unread_runs: 0,
                next_run_ms: None,
                boot_service_kind: "LaunchAgent".to_owned(),
                boot_service_registered: false,
                boot_service_path: None,
                boot_service_error: None,
                linux_linger_enabled: None,
            },
        };
        model.seed(snapshot.clone());
        let tx = |key: &str, params: &[(&str, String)]| {
            let n = params.iter().find(|(k, _)| *k == "activeSchedules").map(|(_, v)| v.clone()).unwrap_or_default();
            match key {
                "1 active schedule" => "1 active schedule".to_owned(),
                _ => format!("{n} active schedules"),
            }
        };
        assert_eq!(model.active_schedules_label(&tx).as_deref(), Some("1 active schedule"));
        snapshot.host.active_schedules = 3;
        model.seed(snapshot);
        assert_eq!(model.active_schedules_label(&tx).as_deref(), Some("3 active schedules"));
    }

    #[test]
    fn short_timestamp_formats_month_day_time() {
        // 2026-12-05 09:30 UTC.
        let ms = 1_796_463_000_000.0;
        assert_eq!(format_short_timestamp(Some(ms)), "Dec 5, 09:30");
        assert_eq!(format_short_timestamp(None), "—");
        assert_eq!(format_short_timestamp(Some(0.0)), "—");
    }

    #[test]
    fn automations_keys_match_ts() {
        assert_eq!(AUTOMATIONS_KIND, "agent-automations");
        assert_eq!(AUTOMATIONS_KEY, "agent:automations");
    }

    #[test]
    fn automated_visibility_carries_the_automations_test_shapes() {
        // automations.test.tsx:283-376, same task set.
        use ide_agent::{AgentStatus, Isolation};
        use std::collections::BTreeMap;
        fn make(id: &str, status: AgentStatus, automation: Option<(&str, u32, f64)>) -> AgentTask {
            let mut task = super::super::model::test_task(id, status);
            task.updated_ms = automation.as_ref().map(|a| a.2).unwrap_or(0.0);
            task.automation = automation.map(|(auto_id, run, _)| {
                Box::new(ide_agent::AgentTaskAutomation {
                    automation_id: auto_id.to_owned(),
                    automation_name: auto_id.to_owned(),
                    run_id: format!("r-{run}"),
                    run_number: run,
                    trigger_summary: "Hourly".to_owned(),
                    permissions: None,
                    scheduled_for_ms: None,
                    catch_up: false,
                })
            });
            task
        }
        let manual = make("manual-1", AgentStatus::Ready, None);
        let same_task = make("same-task-read", AgentStatus::Ready, Some(("auto-rolling", 4, 1.0)));
        let sweep1 = make("sweep-1", AgentStatus::Ready, Some(("auto-sweep", 1, 1_000.0)));
        let sweep2 = make("sweep-2", AgentStatus::Ready, Some(("auto-sweep", 2, 2_000.0)));
        let sweep3 = make("sweep-3", AgentStatus::Ready, Some(("auto-sweep", 3, 3_000.0)));
        let needs_input = make("auto-input", AgentStatus::NeedsInput, Some(("auto-urgent", 1, 0.0)));
        let archived = make("auto-archived", AgentStatus::Archived, Some(("auto-old", 1, 0.0)));
        let all = [
            manual.clone(),
            same_task.clone(),
            sweep1.clone(),
            sweep2.clone(),
            sweep3.clone(),
            needs_input.clone(),
            archived.clone(),
        ];
        let latest = latest_automated_task_ids(all.iter());
        let unread = vec!["sweep-2".to_owned()];

        assert!(latest.contains(&"same-task-read".to_owned()));
        assert!(latest.contains(&"sweep-3".to_owned()));
        assert!(!latest.contains(&"sweep-1".to_owned()));
        assert!(!latest.contains(&"sweep-2".to_owned()));
        assert!(!latest.contains(&"auto-archived".to_owned()));

        assert!(automated_task_visible(&manual, &unread, AutomatedRunFilter::Hidden, &latest));
        assert!(automated_task_visible(&same_task, &unread, AutomatedRunFilter::Attention, &latest));
        assert!(automated_task_visible(&sweep3, &unread, AutomatedRunFilter::Attention, &latest));
        assert!(automated_task_visible(&sweep2, &unread, AutomatedRunFilter::Attention, &latest));
        assert!(!automated_task_visible(&sweep1, &unread, AutomatedRunFilter::Attention, &latest));
        assert!(automated_task_visible(&needs_input, &unread, AutomatedRunFilter::Attention, &latest));
        assert!(!automated_task_visible(&archived, &unread, AutomatedRunFilter::Attention, &latest));

        assert!(automated_task_visible(&sweep1, &unread, AutomatedRunFilter::All, &latest));
        assert!(automated_task_visible(&archived, &unread, AutomatedRunFilter::All, &latest));
        assert!(!automated_task_visible(&needs_input, &unread, AutomatedRunFilter::Hidden, &latest));
        assert!(!automated_task_visible(&same_task, &unread, AutomatedRunFilter::Hidden, &latest));
        let _ = (Isolation::Local, BTreeMap::<String, String>::new());
    }
}
