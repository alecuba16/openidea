//! In-session schedules (wave 6b S6): the SessionComposer's
//! SessionScheduleStrip port and the session-schedule host-op surface.
//! React reference: SessionComposer.tsx (taskSchedules :420-423, send's
//! /loop and Send Later creation :511-537, schedule menu :924-960, the
//! strip :1030-1111). Host ops (ide-host ops/agent.rs):
//! `agent_session_schedule_create` :2557, `agent_session_schedule_set_paused`
//! :2572, `agent_session_schedule_run_now` :2583,
//! `agent_session_schedule_delete` :2592.

use crate::agents::automations::{format_loop_interval, format_short_timestamp};
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::{AnyElement, Role, prelude::FluentBuilder};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Render, Styled, Task, Window, div, px,
};
use ide_agent::{AgentPrompt, CreateSessionScheduleInput, SessionSchedule, SessionScheduleKind};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use std::sync::Arc;

/// Row height, the composer strip's compact row.
pub const ROW_HEIGHT: f32 = 24.0;

/// `taskSchedules`, SessionComposer.tsx:420-423: the snapshot's session
/// schedules filtered to one task.
pub fn schedules_for_task<'a>(
    schedules: impl IntoIterator<Item = &'a SessionSchedule>,
    task_id: &str,
) -> Vec<&'a SessionSchedule> {
    schedules.into_iter().filter(|s| s.task_id == task_id).collect()
}

/// The strip's `Every {interval}` / `Send at {time}` headline,
/// SessionComposer.tsx:1040-1047.
pub fn schedule_headline(kind: &SessionScheduleKind, tx: &impl Fn(&str, &[(&str, &str)]) -> String) -> String {
    match kind {
        SessionScheduleKind::Loop { interval_secs } => {
            format!("{} {}", tx("Every", &[]), format_loop_interval(*interval_secs))
        }
        SessionScheduleKind::SendLater { run_at_ms } => {
            format!("{} {}", tx("Send at", &[]), format_short_timestamp(Some(*run_at_ms)))
        }
    }
}

/// What the strip tells the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionSchedulesEvent {
    /// Nothing yet; reserved for the strip's integration points.
    Changed,
}

impl EventEmitter<SessionSchedulesEvent> for SessionScheduleStrip {}

/// The SessionScheduleStrip, SessionComposer.tsx:1030-1111: icon, headline,
/// Paused tag, prompt text, paused reason, Send Now / Pause / Resume /
/// Cancel actions. Ops hop the host runtime then reload the pane's snapshot.
pub struct SessionScheduleStrip {
    theme: IslandsTheme,
    schedules: Vec<SessionSchedule>,
    focus_handle: FocusHandle,
    _op: Option<Task<()>>,
}

pub fn session_schedule_strip(
    window: &mut Window,
    cx: &mut App,
    schedules: Vec<SessionSchedule>,
) -> Entity<SessionScheduleStrip> {
    let _ = window;
    cx.new(|cx| SessionScheduleStrip::new(schedules, cx))
}

impl SessionScheduleStrip {
    pub fn new(schedules: Vec<SessionSchedule>, cx: &mut Context<Self>) -> Self {
        let strip = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            schedules,
            focus_handle: cx.focus_handle(),
            _op: None,
        };
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|strip, cx| {
            strip.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        strip
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn schedules(&self) -> &[SessionSchedule] {
        &self.schedules
    }

    pub fn set_schedules(&mut self, schedules: Vec<SessionSchedule>, cx: &mut Context<Self>) {
        self.schedules = schedules;
        cx.notify();
    }

    /// `createSessionSchedule`, SessionComposer.tsx:520-524 (send's parsed
    /// /loop or Send Later) and :931/:951 (the schedule menu).
    pub fn create(&mut self, task_id: &str, prompt: &str, kind: SessionScheduleKind, cx: &mut Context<Self>) {
        let input = CreateSessionScheduleInput {
            task_id: task_id.to_owned(),
            prompt: AgentPrompt {
                target_provider: None,
                target_config: Vec::new(),
                text: prompt.to_owned(),
                files: Vec::new(),
                images: Vec::new(),
            },
            kind,
        };
        self.op(cx, move |host| async move {
            ide_host::ops::agent::agent_session_schedule_create(&host, WindowRegistry::MAIN, input).await.map(|_| ())
        });
    }

    /// Pause or resume, SessionComposer.tsx:1086.
    pub fn set_paused(&mut self, id: &str, paused: bool, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.op(cx, move |host| async move {
            ide_host::ops::agent::agent_session_schedule_set_paused(&host, WindowRegistry::MAIN, id, paused)
                .await
                .map(|_| ())
        });
    }

    /// `runSessionScheduleNow`, SessionComposer.tsx:1069.
    pub fn run_now(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.op(cx, move |host| async move {
            ide_host::ops::agent::agent_session_schedule_run_now(&host, WindowRegistry::MAIN, id).await.map(|_| ())
        });
    }

    /// `deleteSessionSchedule`, SessionComposer.tsx:1103.
    pub fn delete(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.op(cx, move |host| async move {
            ide_host::ops::agent::agent_session_schedule_delete(&host, WindowRegistry::MAIN, id).await.map(|_| ())
        });
    }

    /// The shared host-runtime hop: every strip action reloads the snapshot
    /// after the op, exactly the `.then(() => refreshAutomations())` chain
    /// each SessionComposer action runs.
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
            this.update(cx, |strip, cx| {
                strip.reload(cx);
            })
            .ok();
        }));
    }

    /// The reload the strip's actions share: `agent_automation_snapshot`
    /// carries `session_schedules`.
    fn reload(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    ide_host::ops::agent::agent_automation_snapshot(&host, WindowRegistry::MAIN, false).await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |strip, cx| {
                if let Ok(snapshot) = result {
                    strip.schedules = snapshot.session_schedules;
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn action_button(
        &self,
        id: &'static str,
        idx: usize,
        label: String,
        ink: gpui_kit::Hsla,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        div()
            .id((id, idx))
            .role(Role::Button)
            .tab_index(0)
            .rounded(px(IslandsTheme::RADIUS.control))
            .px(px(spacing.one))
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .text_color(ink)
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(on_click)
            .child(Label::new(label).text_size(px(typography.fs_small)).font_family(typography.font_ui))
            .into_any_element()
    }

    fn render_schedule_row(&mut self, schedule: &SessionSchedule, idx: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        // All catalog lookups up front so the row's listeners can borrow cx.
        let (headline, send_now_label, toggle_label, cancel_label, paused_label) = {
            let tx = i18n::text_catalogs(cx);
            (
                schedule_headline(&schedule.kind, &|key, params| tx.tx(key, params)),
                tx.tx("Send Now", &[]),
                tx.tx(if schedule.paused { "Resume" } else { "Pause" }, &[]),
                tx.tx("Cancel Schedule", &[]),
                tx.tx("Paused", &[]),
            )
        };
        let paused_reason = schedule.paused_reason.clone();
        let is_paused = schedule.paused;
        let prompt = schedule.prompt.text.clone();
        let id = schedule.id.clone();
        let id_toggle = schedule.id.clone();
        let id_delete = schedule.id.clone();
        let send_now = cx.listener(move |_strip, _e: &ClickEvent, w, cx| {
            let id = id.clone();
            cx.defer_in(w, move |strip, _w, cx| strip.run_now(&id, cx));
        });
        let toggle = cx.listener(move |_strip, _e: &ClickEvent, w, cx| {
            let id = id_toggle.clone();
            cx.defer_in(w, move |strip, _w, cx| strip.set_paused(&id, !is_paused, cx));
        });
        let cancel = cx.listener(move |_strip, _e: &ClickEvent, w, cx| {
            let id = id_delete.clone();
            cx.defer_in(w, move |strip, _w, cx| strip.delete(&id, cx));
        });
        div()
            .id(("session-schedule-row", idx))
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .flex_none()
            .child(
                Label::new(headline)
                    .id(("session-schedule-headline", idx))
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(theme.ink()),
            )
            .when(schedule.paused, |el| {
                el.child(
                    Label::new(paused_label)
                        .id(("session-schedule-paused", idx))
                        .text_size(px(typography.fs_small))
                        .font_family(typography.font_ui)
                        .text_color(theme.warning()),
                )
            })
            .child(
                Label::new(prompt)
                    .id(("session-schedule-prompt", idx))
                    .text_size(px(typography.fs_small))
                    .font_family(typography.font_ui)
                    .text_color(theme.ink_faint()),
            )
            .when_some(paused_reason, |el, reason| {
                el.child(
                    Label::new(reason)
                        .id(("session-schedule-reason", idx))
                        .text_size(px(typography.fs_small))
                        .font_family(typography.font_ui)
                        .text_color(theme.warning()),
                )
            })
            .child(div().id(("session-schedule-spacer", idx)).flex_1())
            .child(self.action_button(
                "session-schedule-send-now",
                idx,
                send_now_label,
                theme.ink_secondary(),
                send_now,
            ))
            .child(self.action_button("session-schedule-toggle", idx, toggle_label, theme.ink_secondary(), toggle))
            .child(self.action_button("session-schedule-cancel", idx, cancel_label, theme.danger(), cancel))
            .into_any_element()
    }
}

impl Render for SessionScheduleStrip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let mut rows = Vec::with_capacity(self.schedules.len());
        let schedules = std::mem::take(&mut self.schedules);
        for (idx, schedule) in schedules.iter().enumerate() {
            rows.push(self.render_schedule_row(schedule, idx, cx));
        }
        self.schedules = schedules;
        div()
            .id("session-schedule-strip")
            .track_focus(&self.focus_handle)
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .children(rows)
            .when(self.schedules.is_empty(), |el| {
                // The strip is not rendered at all when empty
                // (SessionComposer.tsx:590), so an empty render is a
                // zero-height container.
                let _ = theme;
                el.h(px(0.))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::IpcPath;

    fn schedule(id: &str, task: &str, kind: SessionScheduleKind, paused: bool) -> SessionSchedule {
        SessionSchedule {
            id: id.to_owned(),
            task_id: task.to_owned(),
            project_root: IpcPath(std::path::PathBuf::from("/repo")),
            prompt: AgentPrompt {
                target_provider: None,
                target_config: Vec::new(),
                text: "poll CI".to_owned(),
                files: Vec::new(),
                images: Vec::new(),
            },
            kind,
            paused,
            paused_reason: None,
            claimed_occurrence_id: None,
            claimed_by_instance: None,
            claimed_by_pid: None,
            next_run_ms: 0.0,
            runs: 0,
            created_ms: 0.0,
        }
    }

    #[test]
    fn schedules_filter_to_one_task() {
        // SessionComposer.tsx:420-423.
        let a = schedule("a", "task-1", SessionScheduleKind::Loop { interval_secs: 600 }, false);
        let b = schedule("b", "task-2", SessionScheduleKind::Loop { interval_secs: 600 }, false);
        let out = schedules_for_task([&a, &b], "task-1");
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, "a");
        assert_eq!(schedules_for_task([&a, &b], "task-3").len(), 0);
    }

    #[test]
    fn headline_matches_loop_and_send_later_forms() {
        // SessionComposer.tsx:1040-1047.
        let identity = |s: &str| s.to_owned();
        let tx = |key: &str, _params: &[(&str, &str)]| identity(key);
        assert_eq!(schedule_headline(&SessionScheduleKind::Loop { interval_secs: 900 }, &tx), "Every 15m");
        assert_eq!(
            schedule_headline(&SessionScheduleKind::SendLater { run_at_ms: 1_796_463_000_000.0 }, &tx),
            "Send at Dec 5, 09:30"
        );
    }
}
