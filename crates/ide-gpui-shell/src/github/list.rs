//! GitHub Pull Requests tool window pane (wave 6b B9): the connection gate
//! (GithubConnectionGate.tsx) plus the PR list with its search field
//! (ListPanel.tsx / SearchPanel.tsx / PullRequestRow.tsx). The model lives in
//! model.rs; this file is thin render + host-op hops.
//!
//! Host ops (ide-host ops/github.rs): `gh_availability` :48 on load and Retry,
//! `gh_pr_list` :59 for the list (the model's `PrListQuery` carries the
//! search), `gh_pr_checkout` :92 with a streamed `on_output` channel for the
//! checkout action (`github.checkoutPullRequest`, index.ts:264
//! Github.PullRequest.CheckoutBranch). The `gh_api` :168 GraphQL passthrough
//! (model.rs ISSUE_SEARCH_QUERY) is what the TS api layer rides; the list
//! path starts on `gh_pr_list`, the honest-absence posture never requires a
//! live `gh` (ruling 4).
//!
//! Deferred, honestly: the repository selector (multi-remote projects), the
//! project account row, PR details tabs, quick-filter chips menu, hover
//! balloons, sign-in dialog (B10+ / follow-on slices).

use super::model::{GateState, GithubModel, PrRow, PrSearchValue};
use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::github::{gh_availability, gh_pr_checkout, gh_pr_list};
use std::sync::{Arc, Mutex};

/// Reference row height, --h-row (tokens.css:354) / 22px compact (:1593).
pub const ROW_HEIGHT: f32 = 24.0;

/// Toolbar strip height, the run pane's rhythm.
const TOOLBAR_HEIGHT: f32 = 30.0;

/// The checkout's output lines, drained on the main thread like the run
/// pane's console queue.
type CheckoutQueue = Arc<Mutex<Vec<String>>>;

/// What the pane tells the shell: a checkout finished (VcsChanged follows
/// from the host; the shell may want to refresh git state).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GithubPaneEvent {
    CheckedOut { number: u32 },
    CheckoutFailed { number: u32, message: String },
}

impl EventEmitter<GithubPaneEvent> for GithubPane {}

/// The pane: focus root, connection gate, search input, PR rows. The
/// constructor is `github_pane` (run/pane.rs's `run_pane` shape); the tool
/// window registration lands at the lane checkpoint (rhino owns main.rs).
pub struct GithubPane {
    theme: IslandsTheme,
    pub model: GithubModel,
    /// The search field (find pane's query input pattern).
    search_input: Entity<InputState>,
    /// The selected row (checkout acts on it).
    selected: Option<u32>,
    /// A fetch or checkout is in flight.
    busy: bool,
    focus_handle: FocusHandle,
    refresh_handle: FocusHandle,
    checkout_handle: FocusHandle,
    scroll_handle: gpui_kit::gpui::ScrollHandle,
    /// The streamed checkout output, drained into `checkout_lines`.
    checkout_queue: CheckoutQueue,
    checkout_lines: Arc<Mutex<Vec<String>>>,
    _drain: Option<Task<()>>,
    /// The `VcsChanged` subscription (RAII, dropped with the pane); the
    /// checkout op emits it when it moves HEAD.
    _vcs_watch: ipc::Subscription,
    _event_task: Option<Task<()>>,
}

/// Convenience constructor mirroring run/pane.rs's `run_pane`.
pub fn github_pane(window: &mut Window, cx: &mut App) -> Entity<GithubPane> {
    cx.new(|cx| GithubPane::new(window, cx))
}

impl GithubPane {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input = cx
            .new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Search pull requests", &[])));
        cx.subscribe(&search_input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let checkout_queue: CheckoutQueue = Arc::default();
        let checkout_lines: Arc<Mutex<Vec<String>>> = Arc::default();
        let _vcs_watch = cx.global::<ipc::EventBus>().subscribe(
            WindowRegistry::MAIN,
            "vcsChanged",
            Arc::new(|_event: &ide_core::IdeEvent| {}),
        );
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            model: GithubModel { search: PrSearchValue::open(), ..Default::default() },
            search_input,
            selected: None,
            busy: false,
            focus_handle: cx.focus_handle(),
            refresh_handle: tabbable(cx),
            checkout_handle: tabbable(cx),
            scroll_handle: gpui_kit::gpui::ScrollHandle::new(),
            checkout_queue,
            checkout_lines,
            _drain: None,
            _vcs_watch,
            _event_task: None,
        }
    }

    /// `refreshConnection` (data/repository.ts:189) + `reloadList`
    /// (data/list.ts): availability first, then the list when the gate is
    /// ready. Runs on the host runtime; only the fold hops back.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self.busy = true;
        cx.notify();
        let search = self.model.search.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    let gate = gh_availability(&host, WindowRegistry::MAIN, None)
                        .await
                        .map(|a| GateState::from_availability(&a))
                        .unwrap_or_else(|e| GateState::Error { message: e.to_string() });
                    let list = if gate.is_ready() {
                        gh_pr_list(&host, WindowRegistry::MAIN, None, search.list_query()).await.ok()
                    } else {
                        None
                    };
                    (gate, list)
                })
                .await;
            let (gate, list) = match result {
                Ok(pair) => pair,
                Err(e) => (GateState::Error { message: e.to_string() }, None),
            };
            let _ = this.update_in(cx, |pane, _window, cx| {
                pane.model.set_availability(gate);
                match list {
                    Some(rows) => pane.model.apply_list(&rows),
                    None if pane.model.gate.is_ready() => pane.model.set_error("Can't load pull requests".to_string()),
                    _ => {}
                }
                pane.busy = false;
                cx.notify();
            });
        });
        self._event_task = Some(task);
    }

    /// Enter in the search field: apply the typed text to the current search
    /// (SearchPanel.tsx onKeyDown -> withQuery), then reload.
    fn apply_search(&mut self, cx: &mut Context<Self>) {
        let text = self.search_input.read(cx).value().to_string();
        let next = self.model.search.with_query(&text);
        self.model.set_search(next);
        self.selected = None;
        self.refresh(cx);
    }

    /// The pane's focus root (DebugPane's accessor shape): the shell focuses
    /// this when the tool window activates, and reads it for contains_focused.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Whether the pane (or a child inside it) holds focus.
    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }

    /// The selected row's PR number, `github.pullRequest.showTimeline`'s
    /// target (index.ts:220-226 resolves the row the pane selected).
    pub fn selected_pr(&self) -> Option<u32> {
        self.selected
    }

    /// Checkout of the selected pull request (`github.checkoutPullRequest`,
    /// index.ts:102 "Checkout Pull Request…"; the streaming op is
    /// ops/github.rs:92). Output streams into the pane's line list.
    fn checkout_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(number) = self.selected else { return };
        let host = ipc::host(cx);
        let request = ipc::next_request_id();
        let stream = ipc::Stream::new(cx, request);
        let queue = self.checkout_queue.clone();
        let subscription = stream.subscribe({
            let queue = queue.clone();
            Arc::new(move |value: &serde_json::Value| {
                if let Some(line) = value.as_str() {
                    queue.lock().unwrap().push(line.to_owned());
                }
            })
        });
        let channel = stream.ops_channel::<String>();
        self.busy = true;
        cx.notify();
        let drain = cx.spawn_in(window, async move |this, cx| {
            let _subscription = subscription;
            let runtime = host.runtime.clone();
            let result = runtime
                .spawn(async move { gh_pr_checkout(&host, WindowRegistry::MAIN, None, request, number, channel).await })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let lines: Vec<String> = std::mem::take(&mut *queue.lock().unwrap());
            let _ = this.update_in(cx, move |pane, _window, cx| {
                pane.busy = false;
                pane.checkout_lines.lock().unwrap().extend(lines);
                match result {
                    Ok(()) => cx.emit(GithubPaneEvent::CheckedOut { number }),
                    Err(e) => cx.emit(GithubPaneEvent::CheckoutFailed { number, message: e.to_string() }),
                }
                cx.notify();
            });
        });
        self._drain = Some(drain);
    }

    /// The gate surface: `GithubConnectionGate.tsx` `Unavailable` cases plus
    /// the loading state, honest absence for a missing `gh` (ruling 4).
    fn render_gate(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let (title, hint) = match &self.model.gate {
            GateState::Checking => {
                return div()
                    .flex_1()
                    .p(px(spacing.two))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Connecting to GitHub…", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted()),
                    )
                    .into_any_element();
            }
            GateState::Ready { .. } => return div().into_any_element(),
            GateState::MissingBinary => (
                "GitHub CLI is not installed",
                // GithubConnectionGate.tsx:146-148: two tx segments around
                // `gh` / `gh auth login` code nodes, joined here in one hint
                // line without the code styling.
                format!(
                    "{} gh {} gh auth login.",
                    tx.tx("Pull requests use the", &[]),
                    tx.tx("command line tool. Install it, then run", &[]),
                ),
            ),
            GateState::Unauthenticated { .. } => {
                ("Not logged in to GitHub", "Sign in with GitHub CLI to view and review pull requests.".to_owned())
            }
            GateState::NotGitHub { message } => ("No GitHub repository", message.clone()),
            GateState::Error { message } => ("Could not reach GitHub", message.clone()),
        };
        let radius = IslandsTheme::RADIUS;
        div()
            .id("github-gate")
            .flex_1()
            .p(px(spacing.three))
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .child(
                Label::new(i18n::text_catalogs(cx).tx(title, &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(i18n::text_catalogs(cx).tx(&hint, &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_muted()),
            )
            .child(
                div()
                    .id("github-retry")
                    .role(Role::Button)
                    .tab_index(0)
                    .track_focus(&self.refresh_handle.clone())
                    .aria_label(i18n::text_catalogs(cx).tx("Retry", &[]))
                    .flex()
                    .items_center()
                    .h(px(24.0))
                    .px(px(spacing.two))
                    .rounded(px(radius.control))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(|pane, _e: &ClickEvent, _window, cx| pane.refresh(cx)))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                        if key_activates(event) {
                            pane.refresh(cx);
                        }
                    }))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Retry", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            .into_any_element()
    }

    /// One PR row (PullRequestRow.tsx:79): state tag, title, the
    /// `#N · created <date>, by <author>` info line (list/model.ts:179
    /// infoLine); click/Enter selects, checkout acts on the selection.
    fn pr_row(&self, row: &PrRow, index: usize, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let selected = self.selected == Some(row.number);
        let number = row.number;
        let state_tag = row.state_tag().unwrap_or("").to_owned();
        let info = info_line(row, cx);
        div()
            .id(("github-pr", index))
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .h(px(row_height(&self.theme)))
            .px(px(spacing.two))
            .justify_center()
            .when(selected, |row| row.bg(theme.palette.bg_tree_selected))
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .on_click(cx.listener(move |pane, _e: &ClickEvent, _window, cx| {
                pane.selected = Some(number);
                cx.notify();
            }))
            .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, _window, cx| {
                if key_activates(event) {
                    pane.selected = Some(number);
                    cx.notify();
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .child(
                        div().flex_1().child(
                            Label::new(row.title.as_str())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                        ),
                    )
                    .when(!state_tag.is_empty(), |line| {
                        line.child(
                            // chips.tsx:23: raw text, stateTagText's value —
                            // no tx in TS.
                            Label::new(state_tag.clone())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted()),
                        )
                    }),
            )
            .child(
                Label::new(info)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            )
            .into_any_element()
    }
}

/// The row's info line, list/model.ts:179 infoLine: `#N · created <date>,
/// by <author>`, dropping the author half when the data has none. The date
/// is prettyDate's relative form (prettyDate.ts:34-53, `o.pretty`).
fn info_line(row: &PrRow, cx: &App) -> String {
    let tx = i18n::text_catalogs(cx);
    let date = pretty_date(row.created_at.as_str(), tx);
    let id = format!("#{}", row.number);
    if row.author.is_empty() {
        tx.tx("{id} · created {date}", &[("id", id.as_str()), ("date", date.as_str())])
    } else {
        tx.tx(
            "{id} · created {date}, by {author}",
            &[("id", id.as_str()), ("date", date.as_str()), ("author", row.author.as_str())],
        )
    }
}

/// Relative date text, prettyDate.ts:34-53: "just now" under a minute,
/// minutes/hours/days ago, "yesterday", else the ISO day. `gh api
/// graphql` timestamps are `YYYY-MM-DDTHH:MM:SSZ` strings; the manual
/// parse keeps the crate free of a date dep for one format.
fn pretty_date(iso: &str, tx: &i18n::TextCatalogs) -> String {
    let (minutes, day) = match parse_gh_timestamp(iso) {
        Some(parsed) => parsed,
        None => return String::new(),
    };
    if minutes < 1 {
        tx.tx("just now", &[])
    } else if minutes < 60 {
        if minutes == 1 {
            tx.tx("1 minute ago", &[])
        } else {
            tx.tx("{n} minutes ago", &[("n", minutes.to_string().as_str())])
        }
    } else {
        let hours = minutes / 60;
        if hours < 24 {
            if hours == 1 {
                tx.tx("1 hour ago", &[])
            } else {
                tx.tx("{n} hours ago", &[("n", hours.to_string().as_str())])
            }
        } else {
            match hours / 24 {
                1 => tx.tx("yesterday", &[]),
                2..=29 => tx.tx("{n} days ago", &[("n", (hours / 24).to_string().as_str())]),
                _ => day,
            }
        }
    }
}

/// `(minutes ago, "YYYY-MM-DD")` of a `YYYY-MM-DDTHH:MM:SSZ` stamp,
/// against the current UTC time (JS `Number(value)` parses this form;
/// Rust does not, so the fields read out by hand).
fn parse_gh_timestamp(iso: &str) -> Option<(i64, String)> {
    let bytes = iso.as_bytes();
    if bytes.len() < 19
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let year: i64 = iso.get(0..4)?.parse().ok()?;
    let month: i64 = iso.get(5..7)?.parse().ok()?;
    let day: i64 = iso.get(8..10)?.parse().ok()?;
    let hour: i64 = iso.get(11..13)?.parse().ok()?;
    let minute: i64 = iso.get(14..16)?.parse().ok()?;
    let second: i64 = iso.get(17..19)?.parse().ok()?;
    // Days since epoch (Hinnant's days_from_civil), then minutes.
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let stamp_minutes = days * 1440 + hour * 60 + minute + second / 60;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?;
    let now_minutes = now.as_secs() / 60;
    let minutes = now_minutes as i64 - stamp_minutes;
    let (y, m, d) = civil_from_days(days);
    Some((minutes.max(0), format!("{y:04}-{m:02}-{d:02}")))
}

/// Days since epoch → civil date (Hinnant's `civil_from_days`).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

/// Row height the pane renders with, density-aware (problems pane pattern).
pub fn row_height(theme: &IslandsTheme) -> f32 {
    theme.density_tokens().h_row
}

/// Enter or space activates a control, the run pane's key rule.
fn key_activates(event: &KeyDownEvent) -> bool {
    event.keystroke.key == "enter" || event.keystroke.key == "space"
}

impl Render for GithubPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let radius = IslandsTheme::RADIUS;

        let body = if self.model.gate.is_ready() {
            if let Some(error) = self.model.error.clone() {
                div()
                    .flex_1()
                    .p(px(spacing.two))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx(&error, &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted()),
                    )
                    .into_any_element()
            } else {
                let rows = self.model.filtered_rows();
                if rows.is_empty() {
                    // ListPanel.tsx:121: raw title, no tx in TS either.
                    let note_key = if self.model.loaded { "No pull requests matching filters" } else { "Loading…" };
                    div()
                        .flex_1()
                        .p(px(spacing.two))
                        .child(
                            Label::new(i18n::text_catalogs(cx).tx(note_key, &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink_muted()),
                        )
                        .into_any_element()
                } else {
                    let mut list = div()
                        .id("github-pr-list")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll_handle)
                        .flex()
                        .flex_col();
                    for (index, row) in self.model.filtered_rows().into_iter().enumerate() {
                        list = list.child(self.pr_row(row, index, cx));
                    }
                    div()
                        .id("github-pr-list-wrap")
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(list)
                        .child(
                            div().id("github-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                                Scrollbar::vertical(&self.scroll_handle)
                                    .id("github-scrollbar-thumb")
                                    .styles(|styles| {
                                        styles
                                            .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                                            .thumb(|thumb| {
                                                thumb.inset(px(2.)).radius(px(6.)).bg(theme.palette.scrollbar_thumb)
                                            })
                                            .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                            .thumb_active(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                    })
                                    .viewport_from_layout(),
                            ),
                        )
                        .into_any_element()
                }
            }
        } else {
            self.render_gate(cx)
        };

        // The toolbar: search field, Refresh, Checkout.
        let can_checkout = self.selected.is_some() && !self.busy;
        let toolbar = div()
            .id("github-toolbar")
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .h(px(TOOLBAR_HEIGHT))
            .px(px(spacing.two))
            .flex_none()
            .child(div().flex_1().child(self.search_input.clone()))
            .child(
                div()
                    .id("github-refresh")
                    .role(Role::Button)
                    .tab_index(0)
                    .track_focus(&self.refresh_handle.clone())
                    .aria_label(i18n::text_catalogs(cx).tx("Refresh List", &[]))
                    .flex()
                    .items_center()
                    .h(px(24.0))
                    .px(px(spacing.two))
                    .rounded(px(radius.control))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(|pane, _e: &ClickEvent, _window, cx| pane.refresh(cx)))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                        if key_activates(event) {
                            pane.refresh(cx);
                        }
                    }))
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Refresh List", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            .when(self.model.gate.is_ready(), |bar| {
                bar.child(
                    div()
                        .id("github-checkout")
                        .role(Role::Button)
                        .tab_index(0)
                        .track_focus(&self.checkout_handle.clone())
                        .aria_label(i18n::text_catalogs(cx).tx("Checkout Pull Request…", &[]))
                        .flex()
                        .items_center()
                        .h(px(24.0))
                        .px(px(spacing.two))
                        .rounded(px(radius.control))
                        .text_color(if can_checkout { theme.ink_secondary() } else { theme.ink_muted() })
                        .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
                        .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                        .on_click(cx.listener(move |pane, _e: &ClickEvent, window, cx| {
                            if pane.selected.is_some() {
                                pane.checkout_selected(window, cx);
                            }
                        }))
                        .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, window, cx| {
                            if key_activates(event) && pane.selected.is_some() {
                                pane.checkout_selected(window, cx);
                            }
                        }))
                        .child(
                            Label::new(i18n::text_catalogs(cx).tx("Checkout Pull Request…", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small)),
                        ),
                )
            });

        // Enter in the search field applies the query (SearchPanel.tsx's
        // onKeyDown Enter -> withQuery). The pane is the focus root: clicking
        // it focuses (run pane's pattern).
        let pane_focus = self.focus_handle.clone();
        div()
            .id("github-pane")
            .track_focus(&self.focus_handle.clone())
            .key_context("githubToolWindow")
            .on_click(cx.listener(move |_pane, _e: &ClickEvent, window, cx| {
                window.focus(&pane_focus.clone(), cx);
            }))
            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "enter" {
                    pane.apply_search(cx);
                    cx.stop_propagation();
                }
            }))
            .flex()
            .flex_col()
            .h_full()
            .child(toolbar)
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gh_timestamp_parses_to_minutes_and_day() {
        let (minutes, day) = parse_gh_timestamp("1970-01-01T00:00:00Z").unwrap();
        // The epoch is decades back: minutes huge, day "1970-01-01".
        assert!(minutes > 20_000_000);
        assert_eq!(day, "1970-01-01");

        // Future stamps clamp to zero (Math.max(0, delta) in TS).
        let (minutes, _) = parse_gh_timestamp("2999-01-01T00:00:00Z").unwrap();
        assert_eq!(minutes, 0);

        assert!(parse_gh_timestamp("not a date").is_none());
        assert!(parse_gh_timestamp("2026-01-01").is_none());
    }

    #[test]
    fn civil_from_days_round_trips_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(20_663), (2026, 7, 29));
    }
}
