//! Get from VCS (round-2): the Clone overlay (clone.tsx's dialog, the
//! honest minimum): the Repository URL + parent directory form
//! (cloneDirName + joinPath + validateClone), the streaming clone
//! (`vcs_clone` with a Channel whose lines queue and drain into the
//! progress view, the remote.rs drain shape), the request id cancellable
//! (`cancel_request`), and `vcs.createRepository` (`vcs_init` on a picked
//! folder). The clone's depth option (shallow) rides the depth select's
//! shallow default; the SVN checkout is out of this lane (desktop-only
//! `svn_checkout`, not in the shell host). Its Repository Browser
//! prelude, `svn_url_repository_root` (svnCheckout.tsx:826
//! relativePathOf), is a host op with no shell surface here: the shell's
//! browser (vcs/svn) has no Checkout… flow to call it from.

use crate::theme::IslandsTheme;
use gpui_kit::Focusable;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{App, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render, Styled,
    Task, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use std::sync::Arc;

pub const PANEL_WIDTH: f32 = 460.0;
const ROW_HEIGHT: f32 = 28.0;
const DRAIN_INTERVAL: std::time::Duration = std::time::Duration::from_millis(60);
/// clone.tsx:45 MAX_RECENT_URLS.
const MAX_RECENT_URLS: usize = 10;
/// The hosts that serve both SSH and HTTPS (clone.tsx:92 HTTPS_HOSTS).
const HTTPS_HOSTS: &[&str] = &["github.com", "gitlab.com", "bitbucket.org", "codeberg.org"];
/// lucide chevron-down, the URL history affordance (tree/mod.rs's
/// CHEVRON_DOWN_SVG, the port's chevron icon set).
const CHEVRON_DOWN_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;

/// The TS localStorage keys' file twin: one JSON in the config dir, the
/// clone dialog's conveniences (cloneParent + cloneRecentUrls,
/// clone.tsx:43-44).
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct CloneMemory {
    #[serde(default)]
    parent: String,
    #[serde(default)]
    recent_urls: Vec<String>,
}

fn memory_file(config_dir: &std::path::Path) -> std::path::PathBuf {
    config_dir.join("clone-memory.json")
}

fn read_memory(config_dir: &std::path::Path) -> CloneMemory {
    std::fs::read_to_string(memory_file(config_dir))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// writeParent/rememberUrl (clone.tsx:123-149): the remembering is a
/// convenience, failures stay silent like the TS catch arms.
fn write_memory(config_dir: &std::path::Path, memory: &CloneMemory) {
    let _ = std::fs::create_dir_all(config_dir);
    let _ = std::fs::write(memory_file(config_dir), serde_json::to_string(memory).unwrap_or_default());
}

/// parentOf (clone.tsx:151): strip trailing separators then the last
/// segment.
pub fn parent_of(p: &str) -> String {
    let trimmed = p.trim_end_matches(['/', '\\']);
    match trimmed.rfind(['/', '\\']) {
        Some(at) => trimmed[..at].to_string(),
        None => String::new(),
    }
}

/// httpsCloneUrl (clone.tsx:93): the HTTPS address of an SSH URL on a
/// hosting service that serves both, or None.
pub fn https_clone_url(url: &str) -> Option<String> {
    let u = url.trim();
    let m = regex::Regex::new(r"(?i)^ssh://(?:[\w.-]+@)?([\w.-]+)(?::\d+)?/(.+)$")
        .ok()
        .and_then(|re| re.captures(u))
        .or_else(|| regex::Regex::new(r"^[\w.-]+@([\w.-]+):(.+)$").ok().and_then(|re| re.captures(u)))?;
    let host = m.get(1)?.as_str().to_ascii_lowercase();
    let path = m.get(2)?.as_str().trim_start_matches('/');
    if HTTPS_HOSTS.contains(&host.as_str()) && !path.is_empty() { Some(format!("https://{host}/{path}")) } else { None }
}

/// isSshAccessError (clone.tsx:103): git's message says the SSH key was
/// refused or cannot see the repository.
pub fn is_ssh_access_error(message: &str) -> bool {
    message.contains("Repository not found")
        || message.contains("Permission denied (publickey")
        || message.contains("Could not read from remote repository")
}

/// One cloneFinished event as the drain consumes it (the subscribe side
/// of installCloneFinishedEvents, clone.tsx:213-245).
pub struct CloneOutcome {
    pub dest: String,
    pub vcs: String,
    pub error: Option<String>,
    pub cancelled: bool,
}

/// baseName (vcs/model.ts:126): the last path segment.
pub fn base_name(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    match trimmed.rfind(['/', '\\']) {
        Some(at) => trimmed[at + 1..].to_string(),
        None => trimmed.to_string(),
    }
}

/// writeParent after a finished clone (clone.tsx:230-236): remember the
/// destination's parent, keeping the saved recent URLs.
pub fn remember_parent(config_dir: &std::path::Path, dest: &str) {
    let parent = parent_of(dest);
    if parent.is_empty() {
        return;
    }
    let mut memory = read_memory(config_dir);
    memory.parent = parent;
    write_memory(config_dir, &memory);
}

/// What the overlay is showing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloneView {
    /// The URL + directory form.
    Form,
    /// The running clone: the streamed lines and the progress fraction.
    Running,
}

#[derive(Clone, Debug)]
pub enum CloneEvent {
    /// The clone finished: the target folder (the shell opens it).
    Cloned {
        dir: String,
    },
    Note {
        title: String,
        body: Option<String>,
    },
    Failed {
        message: String,
    },
    Closed,
}

impl EventEmitter<CloneEvent> for CloneOverlay {}

pub struct CloneOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    config_dir: std::path::PathBuf,
    view: CloneView,
    url_input: gpui_kit::gpui::Entity<InputState>,
    parent_input: gpui_kit::gpui::Entity<InputState>,
    dir_input: gpui_kit::gpui::Entity<InputState>,
    /// The streamed lines (the dialog's progress view).
    output: Vec<String>,
    /// The last line's `NN%` fraction (progressFraction), None while
    /// indeterminate.
    fraction: Option<f32>,
    /// The queued output of a running clone (the remote.rs OutputQueue
    /// shape): the `vcs_clone` Channel pushes from the host runtime,
    /// the drain task folds on the UI side.
    queue: Arc<CloneOutputQueue>,
    /// The running clone's request id (cancellable via cancel_request).
    request: Option<ide_core::RequestId>,
    /// The init/create-repository task.
    _init: Option<Task<()>>,
    /// The clone task.
    _op: Option<Task<()>>,
    _drain: Option<Task<()>>,
    /// The last error message (the https retry hint reads it).
    error: Option<String>,
    /// The SSH URL's HTTPS twin when the failure was an SSH access error
    /// (clone.tsx:355 httpsRetry).
    https_retry: Option<String>,
    /// The URL history dropdown (showUrlHistory's PopupMenu).
    url_menu: Option<gpui_kit::gpui::Entity<gpui_kit::component::menu::PopupMenu>>,
    url_menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// The remembered URLs (readRecentUrls), read once at open.
    recent_urls: Vec<String>,
    focus_handle: FocusHandle,
}

impl CloneOverlay {
    pub fn new(host: Arc<ide_host::Host>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config_dir = host.config_dir.clone();
        let memory = read_memory(&config_dir);
        let recent_urls = memory.recent_urls.iter().take(MAX_RECENT_URLS).cloned().collect::<Vec<_>>();
        let default_parent = if memory.parent.is_empty() {
            // defaultParent (clone.tsx:153): the saved parent, else the
            // parent of the most recent project.
            ide_workspace::RecentProjects::load(&config_dir)
                .list()
                .first()
                .map(|p| parent_of(&p.path.to_string_lossy()))
                .unwrap_or_default()
        } else {
            memory.parent.clone()
        };
        let this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            host,
            config_dir,
            view: CloneView::Form,
            url_input: cx.new(|cx| InputState::new(window, cx)),
            parent_input: cx.new(|cx| {
                let mut state = InputState::new(window, cx);
                state.set_value(default_parent, window, cx);
                state
            }),
            dir_input: cx.new(|cx| InputState::new(window, cx)),
            output: Vec::new(),
            fraction: None,
            queue: Arc::new(CloneOutputQueue::default()),
            request: None,
            _init: None,
            _op: None,
            _drain: None,
            error: None,
            https_retry: None,
            url_menu: None,
            url_menu_at: gpui_kit::point(px(0.), px(0.)),
            recent_urls,
            focus_handle: cx.focus_handle(),
        };
        this.url_input.update(cx, |state, cx| state.focus(window, cx));
        this
    }

    /// The form's computed directory (cloneDirName): git's folder name
    /// for the URL, editable in the dir field.
    pub fn derived_dir(&self, cx: &Context<Self>) -> String {
        let url = self.url_input.read(cx).value().trim().to_string();
        let custom = self.dir_input.read(cx).value().trim().to_string();
        if custom.is_empty() { clone_dir_name(&url) } else { custom }
    }

    /// The Clone submit (clone.tsx:400): validate, then the streaming
    /// `vcs_clone` with the request id + Channel; the lines queue and
    /// the drain task folds them into the progress view.
    pub fn submit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.request.is_some() {
            return;
        }
        self.submit_url(None, _window, cx);
    }

    /// The Clone submit; `picked` is the https retry URL when the retry
    /// button re-runs the clone (clone.tsx:513 clone(httpsRetry)).
    fn submit_url(&mut self, picked: Option<String>, _window: &mut Window, cx: &mut Context<Self>) {
        if self.request.is_some() {
            return;
        }
        let url = self.url_input.read(cx).value().trim().to_string();
        let parent = self.parent_input.read(cx).value().trim().to_string();
        let url = picked.unwrap_or(url);
        // clone.tsx:514: the target derives from the URL that runs
        // (cloneDirName(cloneUrl)), the custom dir name keeps its edit.
        let custom = self.dir_input.read(cx).value().trim().to_string();
        let dir = if custom.is_empty() { clone_dir_name(&url) } else { custom };
        let target = join_path(&parent, &dir);
        if let Some(error) = validate_clone(&url, &target) {
            let message = error.text(cx);
            cx.emit(CloneEvent::Failed { message });
            return;
        }
        // rememberUrl (clone.tsx:515) on the URL that ran.
        let mut memory = read_memory(&self.config_dir);
        memory.recent_urls = vec![url.clone()]
            .into_iter()
            .chain(memory.recent_urls.into_iter().filter(|item| item != &url))
            .take(MAX_RECENT_URLS)
            .collect();
        write_memory(&self.config_dir, &memory);
        self.recent_urls = memory.recent_urls.clone();
        let request_id = ipc::next_request_id();
        let stream = ipc::Stream::new(cx, request_id);
        let queue = self.queue.clone();
        let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
            let Ok(line) = serde_json::from_value::<String>(value.clone()) else { return };
            let trimmed = line.trim().to_string();
            if !trimmed.is_empty() {
                queue.push(trimmed);
            }
        }));
        let channel = stream.ops_channel::<String>();
        self.request = Some(request_id);
        self.output.clear();
        self.fraction = None;
        self.view = CloneView::Running;
        // The notify-driven drain (remote.rs:520): park until the first
        // push, one DRAIN_INTERVAL coalesce window, stop when the request
        // is no longer live.
        let drain_queue = self.queue.clone();
        self._drain = Some(cx.spawn(async move |this, cx| {
            loop {
                drain_queue.notified().await;
                cx.background_executor().timer(DRAIN_INTERVAL).await;
                let lines = drain_queue.take();
                let stopped = this.update(cx, |this: &mut Self, cx| {
                    let live = this.request.is_some();
                    if !lines.is_empty() {
                        this.fold_output(&lines);
                        if live {
                            cx.notify();
                        }
                    }
                    !live
                });
                if stopped.unwrap_or(true) {
                    break;
                }
            }
        }));
        let host = self.host.clone();
        let target_for_open = target.clone();
        let url_for_error = url.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = ide_host::ops::vcs::vcs_clone(
                &host,
                request_id,
                url,
                std::path::PathBuf::from(&target_for_open),
                None,
                channel,
            )
            .await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.request = None;
                let tail = this.queue.take();
                this._drain = None;
                drop(subscription);
                if !tail.is_empty() {
                    this.fold_output(&tail);
                }
                this.view = CloneView::Form;
                cx.notify();
                match result {
                    Ok(()) => {
                        // writeParent (clone.tsx:487) on success.
                        let mut memory = read_memory(&this.config_dir);
                        memory.parent = parent_of(&target_for_open);
                        write_memory(&this.config_dir, &memory);
                        this.https_retry = None;
                        this.error = None;
                        cx.emit(CloneEvent::Cloned { dir: target_for_open });
                    }
                    Err(e) => {
                        let cancelled = e.kind == ide_core::error::ErrorKind::Cancelled;
                        let message = if cancelled {
                            i18n::text_catalogs(cx).tx("Clone cancelled", &[]).to_string()
                        } else {
                            e.message.clone()
                        };
                        this.error = (!cancelled).then_some(message.clone());
                        // The https retry hint (clone.tsx:500): only git,
                        // only when the message says the SSH key lost.
                        this.https_retry = if !cancelled && is_ssh_access_error(&e.message) {
                            https_clone_url(&url_for_error)
                        } else {
                            None
                        };
                        cx.emit(CloneEvent::Failed { message });
                    }
                }
            });
        }));
        cx.notify();
    }

    /// Cancel (the dialog's cancel while running): `cancel_request` on
    /// the live request; the op task folds the cancellation.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.request.take() {
            self.host.cancel_request(request);
            let host = self.host.clone();
            self._op = Some(cx.spawn(async move |this, cx| {
                ide_host::ops::project::cancel_request(&host, request);
                let _ = this.update(cx, |this: &mut Self, cx| {
                    this.view = CloneView::Form;
                    cx.notify();
                });
            }));
        } else if self.view == CloneView::Running {
            self.view = CloneView::Form;
        } else {
            cx.emit(CloneEvent::Closed);
        }
        cx.notify();
    }

    /// Run in Background (clone.tsx:415 moveToBackground): the clone keeps
    /// running host-side; the overlay closes without cancelling it.
    pub fn move_to_background(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.request.take() {
            self._drain = None;
            self.view = CloneView::Form;
            ide_host::ops::vcs::vcs_clone_background(&self.host, request);
        }
        cx.emit(CloneEvent::Closed);
        cx.notify();
    }

    /// showUrlHistory (clone.tsx:388): the remembered URLs as a popup at
    /// the field, a row picked into the URL field. The welcome more-menu
    /// pattern (PopupMenu::build + dismiss subscription).
    fn show_url_history(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.recent_urls.is_empty() {
            return;
        }
        let items = self.recent_urls.clone();
        let weak = cx.entity().downgrade();
        let menu = gpui_kit::component::menu::PopupMenu::build(window, cx, move |menu, _window, _cx| {
            let mut menu = menu;
            for item in items {
                let weak = weak.clone();
                menu = menu.item(gpui_kit::component::menu::PopupMenuItem::new(item.clone()).on_click(
                    move |_, window, cx| {
                        weak.update(cx, |this, cx| {
                            this.url_menu = None;
                            this.url_input.update(cx, |state, cx| {
                                state.set_value(item.clone(), window, cx);
                            });
                            cx.notify();
                        })
                        .ok();
                    },
                ));
            }
            menu
        });
        cx.subscribe(&menu, |pane, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            pane.url_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.url_menu = Some(menu);
        self.url_menu_at = position;
        cx.notify();
    }

    /// The Clone with HTTPS button (clone.tsx:722): re-run the clone with
    /// the https twin of the SSH URL that failed.
    pub fn clone_with_https(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(https) = self.https_retry.clone() {
            self.https_retry = None;
            self.error = None;
            self.submit_url(Some(https), window, cx);
        }
    }

    /// `vcs.createRepository` (Get from VCS › Create): the OS folder
    /// picker, then `vcs_init` on it.
    pub fn create_repository(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        let host = self.host.clone();
        self._init = Some(cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else { return };
            let Some(dir) = paths.into_iter().next() else { return };
            let initialized = ide_host::ops::vcs::vcs_init(&host, WindowRegistry::MAIN, dir).await;
            let _ = this.update_in(cx, |_this: &mut Self, _window, cx| match initialized {
                Ok(()) => {
                    let title = i18n::text_catalogs(cx).tx("Repository created", &[]);
                    cx.emit(CloneEvent::Note { title, body: None });
                }
                Err(e) => {
                    cx.emit(CloneEvent::Failed { message: e.message });
                }
            });
        }));
        cx.notify();
    }

    fn fold_output(&mut self, lines: &[String]) {
        for line in lines {
            self.output.push(line.clone());
            // progressFraction: only a line with `NN%` moves the bar.
            if let Some(fraction) = progress_fraction(line) {
                self.fraction = Some(fraction);
            }
        }
        // The dialog keeps the tail visible; keep a bounded tail.
        if self.output.len() > 200 {
            let overflow = self.output.len() - 200;
            self.output.drain(..overflow);
        }
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_ref() {
            "escape" => {
                cx.stop_propagation();
                if self.request.is_some() {
                    self.move_to_background(cx);
                } else {
                    self.cancel(cx);
                }
            }
            "enter" => {
                cx.stop_propagation();
                if self.view == CloneView::Form {
                    self.submit(window, cx);
                }
            }
            _ => {}
        }
    }

    // ---- uitest seams ----

    /// The open view: 1 form, 2 running.
    pub fn view_kind(&self) -> u8 {
        match self.view {
            CloneView::Form => 1,
            CloneView::Running => 2,
        }
    }

    /// The streamed lines so far.
    pub fn visible_output(&self) -> &[String] {
        &self.output
    }

    /// The last `NN%` fraction.
    pub fn progress_fraction(&self) -> Option<f32> {
        self.fraction
    }

    pub fn uitest_set_url(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.url_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
    }

    pub fn uitest_set_parent(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.parent_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
    }

    pub fn uitest_set_dir(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.dir_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
    }

    pub fn uitest_submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit(window, cx);
    }

    pub fn uitest_cancel(&mut self, cx: &mut Context<Self>) {
        self.cancel(cx);
    }

    pub fn uitest_background(&mut self, cx: &mut Context<Self>) {
        self.move_to_background(cx);
    }

    /// Whether the running clone runs host-side only (moved to the
    /// background; the row no longer shows and Esc closes).
    pub fn uitest_is_backgrounded(&self) -> bool {
        self.request.is_none() && self.view == CloneView::Running
    }
}

impl Render for CloneOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let vw = window.bounds().size.width.as_f32();
        let left = ((vw - PANEL_WIDTH) / 2.0).max(0.0);
        let tx = i18n::text_catalogs(cx);
        let url = self.url_input.clone();
        let parent = self.parent_input.clone();
        let dir = self.dir_input.clone();
        let running = self.view == CloneView::Running;
        let height = if running { 300.0 } else { 320.0 };
        let fraction = self.fraction;
        let output: Vec<SharedString> = self.output.iter().rev().take(6).rev().map(SharedString::from).collect();
        let title = tx.tx("Get from Version Control", &[]);
        let has_recent_urls = !self.recent_urls.is_empty();
        let https_retry = self.https_retry.clone();
        div()
            .id("clone-overlay")
            .aria_label(title.clone())
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|this, _: &gpui_kit::MouseDownEvent, _, cx| {
                    if this.view == CloneView::Form {
                        cx.stop_propagation();
                        cx.emit(CloneEvent::Closed);
                    }
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div().id("clone-anchor").absolute().left(px(left)).top(px(140.0)).child(
                    div()
                        .id("clone-panel")
                        .w(px(PANEL_WIDTH))
                        .h(px(height))
                        .flex()
                        .flex_col()
                        .bg(theme.palette.bg_popup)
                        .border_1()
                        .border_color(theme.hairline())
                        .rounded(px(IslandsTheme::RADIUS.popup))
                        .overflow_hidden()
                        .shadow_lg()
                        .child(
                            div()
                                .id("clone-header")
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_between()
                                .px(px(spacing.two))
                                .h(px(32.0))
                                .border_b_1()
                                .border_color(theme.hairline())
                                .child(
                                    Label::new(title)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_ui))
                                        .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme.ink()),
                                ),
                        )
                        .child(
                            div()
                                .id("clone-body")
                                .flex_1()
                                .min_h_0()
                                .flex()
                                .flex_col()
                                .gap(px(spacing.one))
                                .p(px(spacing.one_half))
                                .child(
                                    Label::new(tx.tx("Repository URL:", &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_secondary()),
                                )
                                .child(
                                    div().id("clone-url-row").flex().w_full().gap(px(spacing.one)).child(
                                        div()
                                            .id("clone-url-input")
                                            .flex_1()
                                            .child(Input::new(&url).h(px(28.)).w_full().aria_label(tx.tx("Repository URL:", &[]))),
                                    )
                                    // The URL history dropdown (clone.tsx:646
                                    // showUrlHistory's chevron): the remembered
                                    // URLs as a popup at the field.
                                    .child(
                                        div()
                                            .id("clone-url-history")
                                            .role(Role::Button)
                                            .tab_index(0)
                                            .aria_label(if has_recent_urls {
                                                tx.tx("Recent repository URLs", &[]).to_string()
                                            } else {
                                                tx.tx("No recent repository URLs", &[]).to_string()
                                            })
                                            .h(px(28.))
                                            .flex()
                                            .items_center()
                                            .px(px(spacing.one))
                                            .rounded(px(IslandsTheme::RADIUS.small))
                                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                                            .on_mouse_down(
                                                gpui_kit::MouseButton::Left,
                                                cx.listener(move |this, event: &gpui_kit::MouseDownEvent, window, cx| {
                                                    cx.stop_propagation();
                                                    this.show_url_history(event.position, window, cx);
                                                }),
                                            )
                                                .child(
                                                    Icon::default()
                                                        .data(CHEVRON_DOWN_SVG)
                                                        .with_size(px(12.))
                                                        .text_color(theme.ink_muted()),
                                                ),
                                    ),
                                )
                                .when(!running, |body| {
                                    body.child(
                                        Label::new(tx.tx("Directory:", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_secondary()),
                                    )
                                    .child(Input::new(&parent).h(px(28.)).w_full().aria_label(tx.tx("Directory:", &[])))
                                    .child(
                                        Label::new(tx.tx("Name:", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_secondary()),
                                    )
                                    .child(
                                        div().id("clone-dir-wrap").w_full().child(
                                            Input::new(&dir).h(px(28.)).w_full().aria_label(tx.tx("Name:", &[])),
                                        ),
                                    )
                                    // The form's feedback row (clone.tsx:707):
                                    // the failure message above the https hint.
                                    .when_some(self.error.clone(), |body, error| {
                                        body.child(
                                            Label::new(error)
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_small))
                                                .text_color(theme.danger()),
                                        )
                                    })
                                    // The https retry hint (clone.tsx:714-723):
                                    // the SSH key may belong to another account,
                                    // Clone with HTTPS re-runs on the https twin.
                                    .when_some(https_retry, |body, _https| {
                                        body.child(
                                            div()
                                                .id("clone-https-retry")
                                                .flex()
                                                .flex_col()
                                                .gap(px(spacing.one))
                                                .p(px(spacing.one))
                                                .border_1()
                                                .border_color(theme.hairline())
                                                .rounded(px(IslandsTheme::RADIUS.small))
                                                .child(
                                                    Label::new(
                                                        tx.tx(
                                                            "The SSH key may belong to another account. HTTPS uses the credentials of your Git credential helper, such as GitHub CLI.",
                                                            &[],
                                                        ),
                                                    )
                                                    .font_family(typography.font_ui)
                                                    .text_size(px(typography.fs_small))
                                                    .text_color(theme.ink_secondary()),
                                                )
                                                .child(
                                                    div()
                                                        .id("clone-https-button")
                                                        .role(Role::Button)
                                                        .tab_index(0)
                                                        .aria_label(tx.tx("Clone with HTTPS", &[]).to_string())
                                                        .h(px(ROW_HEIGHT))
                                                        .flex()
                                                        .w_auto()
                                                        .items_center()
                                                        .px(px(spacing.one))
                                                        .rounded(px(IslandsTheme::RADIUS.small))
                                                        .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                                                        .focus_visible(|s| {
                                                            s.border_1().border_color(theme.focus_ring())
                                                        })
                                                        .on_click(cx.listener(
                                                            move |this, _: &ClickEvent, window, cx| {
                                                                this.clone_with_https(window, cx);
                                                            },
                                                        ))
                                                        .child(
                                                            Label::new(tx.tx("Clone with HTTPS", &[]))
                                                                .font_family(typography.font_ui)
                                                                .text_size(px(typography.fs_small))
                                                                .text_color(theme.accent()),
                                                        ),
                                                ),
                                        )
                                    })
                                })
                                .when(running, |body| {
                                    body.child(
                                        div().id("clone-progress-line").child(
                                            Label::new(output.last().cloned().unwrap_or_default())
                                                .font_family(typography.font_mono)
                                                .text_size(px(typography.fs_small))
                                                .text_color(theme.ink_secondary()),
                                        ),
                                    )
                                    .when_some(fraction, |body, fraction| {
                                        body.child(
                                            div()
                                                .id("clone-progress-bar")
                                                .h(px(4.0))
                                                .w_full()
                                                .rounded(px(2.0))
                                                .bg(theme.palette.bg_stripe_hover)
                                                .child(
                                                    div()
                                                        .id("clone-progress-fill")
                                                        .h(px(4.0))
                                                        .w(px((PANEL_WIDTH - 24.0) * fraction))
                                                        .rounded(px(2.0))
                                                        .bg(theme.accent()),
                                                ),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id("clone-output")
                                            .flex_1()
                                            .min_h_0()
                                            .overflow_hidden()
                                            .flex()
                                            .flex_col()
                                            .children(output.into_iter().map(|line| {
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "clone-output-line-{}",
                                                        line.as_ref()
                                                    )))
                                                    .child(
                                                        Label::new(line)
                                                            .font_family(typography.font_mono)
                                                            .text_size(px(typography.fs_small))
                                                            .text_color(theme.ink_faint()),
                                                    )
                                            })),
                                    )
                                })
                                .child(
                                    div()
                                        .id("clone-footer")
                                        .flex()
                                        .flex_none()
                                        .justify_end()
                                        .gap(px(spacing.one))
                                        .when(running, |footer| {
                                            footer.child(
                                                div()
                                                    .id("clone-background")
                                                    .role(Role::Button)
                                                    .tab_index(0)
                                                    .aria_label(tx.tx("Run in Background", &[]))
                                                    .h(px(ROW_HEIGHT))
                                                    .flex()
                                                    .items_center()
                                                    .px(px(spacing.one))
                                                    .rounded(px(IslandsTheme::RADIUS.small))
                                                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                                                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                                        this.move_to_background(cx);
                                                    }))
                                                    .child(
                                                        Label::new(tx.tx("Run in Background", &[]))
                                                            .font_family(typography.font_ui)
                                                            .text_size(px(typography.fs_small))
                                                            .text_color(theme.ink_secondary()),
                                                    ),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id("clone-submit")
                                                .role(Role::Button)
                                                .tab_index(0)
                                                .aria_label(if running {
                                                    tx.tx("Cancel", &[])
                                                } else {
                                                    tx.tx("Clone", &[])
                                                })
                                                .h(px(ROW_HEIGHT))
                                                .flex()
                                                .items_center()
                                                .px(px(spacing.one))
                                                .rounded(px(IslandsTheme::RADIUS.small))
                                                .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                                    if this.view == CloneView::Form {
                                                        this.submit(window, cx);
                                                    } else {
                                                        this.cancel(cx);
                                                    }
                                                }))
                                                .child(
                                                    Label::new(if running {
                                                        tx.tx("Cancel", &[])
                                                    } else {
                                                        tx.tx("Clone", &[])
                                                    })
                                                    .font_family(typography.font_ui)
                                                    .text_size(px(typography.fs_small))
                                                    .text_color(theme.ink()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id("clone-close")
                                                .role(Role::Button)
                                                .tab_index(0)
                                                .aria_label(tx.tx("Cancel", &[]))
                                                .h(px(ROW_HEIGHT))
                                                .flex()
                                                .items_center()
                                                .px(px(spacing.one))
                                                .rounded(px(IslandsTheme::RADIUS.small))
                                                .when(running, |s| s.opacity(0.4))
                                                .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                                    if this.view == CloneView::Running {
                                                        this.cancel(cx);
                                                    } else {
                                                        this.create_repository(window, cx);
                                                    }
                                                }))
                                                .child(
                                                    Label::new(tx.tx("Create Repository…", &[]))
                                                        .font_family(typography.font_ui)
                                                        .text_size(px(typography.fs_small))
                                                        .text_color(theme.ink_secondary()),
                                                ),
                                        ),
                                ),
                        ),
                ),
            )
            // The URL history popup (the welcome more-menu rendering).
            .children(self.url_menu.clone().map(|menu| {
                let at = self.url_menu_at;
                div().id("clone-url-menu").absolute().top(at.y).left(at.x).child(menu)
            }))
    }
}

/// The queued output of a running clone (remote.rs's OutputQueue):
/// the Channel pushes from the host runtime, the drain task folds on
/// the UI side.
#[derive(Default)]
pub struct CloneOutputQueue {
    lines: std::sync::Mutex<Vec<String>>,
    notify: tokio::sync::Notify,
}

impl CloneOutputQueue {
    pub fn push(&self, line: String) {
        self.lines.lock().unwrap().push(line);
        self.notify.notify_one();
    }

    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.lines.lock().unwrap())
    }

    pub async fn notified(&self) {
        self.notify.notified().await;
    }
}

/// cloneDirName (clone.tsx:43): the folder name git would pick.
pub fn clone_dir_name(url: &str) -> String {
    let mut u = url.trim();
    if let Some(cut) = u.find(['?', '#']) {
        u = &u[..cut];
    }
    let trimmed = u.trim_end_matches(['/', '\\']);
    let trimmed = trimmed.strip_suffix(".git").unwrap_or(trimmed);
    let trimmed = trimmed.trim_end_matches(['/', '\\']);
    let name = trimmed.split(['/', '\\', ':']).rev().find(|part| !part.is_empty()).unwrap_or("");
    let mut cleaned: String =
        name.chars().map(|c| if c.is_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '-' }).collect();
    while cleaned.starts_with('.') || cleaned.starts_with('-') {
        cleaned.remove(0);
    }
    cleaned
}

/// joinPath (clone.tsx:73).
pub fn join_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        return name.to_string();
    }
    if name.is_empty() {
        return parent.to_string();
    }
    format!("{}/{}", parent.trim_end_matches(['/', '\\']), name)
}

/// progressFraction (model.ts:162).
pub fn progress_fraction(line: &str) -> Option<f32> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let start = (0..i).rev().find(|&j| !bytes[j].is_ascii_digit()).map_or(0, |j| j + 1);
            if start < i
                && let Some(n) = line[start..i].parse::<u32>().ok().filter(|&n| n <= 100)
            {
                return Some(n as f32 / 100.0);
            }
        }
        i += 1;
    }
    None
}

/// validateClone (clone.tsx:85).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloneValidationError {
    EmptyUrl,
    UrlSpaces,
    InvalidUrl,
    NoDir,
    RelativeDir,
}

impl CloneValidationError {
    pub fn key(self) -> &'static str {
        match self {
            CloneValidationError::EmptyUrl => "Enter a repository URL",
            CloneValidationError::UrlSpaces => "The URL must not contain spaces",
            CloneValidationError::InvalidUrl => "Invalid repository URL",
            CloneValidationError::NoDir => "Choose a directory",
            CloneValidationError::RelativeDir => "The directory must be an absolute path",
        }
    }

    pub fn text(&self, cx: &App) -> String {
        i18n::text_catalogs(cx).tx(self.key(), &[])
    }
}

pub fn validate_clone(url: &str, dir: &str) -> Option<CloneValidationError> {
    let u = url.trim();
    if u.is_empty() {
        return Some(CloneValidationError::EmptyUrl);
    }
    if u.chars().any(char::is_whitespace) {
        return Some(CloneValidationError::UrlSpaces);
    }
    if u.starts_with('-') {
        return Some(CloneValidationError::InvalidUrl);
    }
    let d = dir.trim();
    if d.is_empty() {
        return Some(CloneValidationError::NoDir);
    }
    let absolute = d.starts_with('/')
        || (d.len() > 2 && d.as_bytes()[1] == b':' && (d.as_bytes()[2] == b'/' || d.as_bytes()[2] == b'\\'));
    if !absolute {
        return Some(CloneValidationError::RelativeDir);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clone_dir_name_matches_the_ts_rules() {
        assert_eq!(clone_dir_name("https://host/org/repo.git"), "repo");
        assert_eq!(clone_dir_name("git@host:org/repo.git"), "repo");
        assert_eq!(clone_dir_name("https://host/o/r.git?x=1"), "r");
        assert_eq!(clone_dir_name("  "), "");
        assert_eq!(clone_dir_name("https://host/weird name"), "weird-name");
    }

    #[test]
    fn join_path_joins_with_one_separator() {
        assert_eq!(join_path("/tmp", "repo"), "/tmp/repo");
        assert_eq!(join_path("/tmp/", "repo"), "/tmp/repo");
        assert_eq!(join_path("", "repo"), "repo");
        assert_eq!(join_path("/tmp", ""), "/tmp");
    }

    #[test]
    fn progress_fraction_reads_the_percent() {
        assert_eq!(progress_fraction("Receiving objects: 45% (10/22)"), Some(0.45));
        assert_eq!(progress_fraction("done"), None);
        assert_eq!(progress_fraction("100%"), Some(1.0));
    }

    #[test]
    fn validate_clone_follows_the_ts_rules() {
        assert_eq!(validate_clone("", "/tmp/x"), Some(CloneValidationError::EmptyUrl));
        assert_eq!(validate_clone("a b", "/tmp/x"), Some(CloneValidationError::UrlSpaces));
        assert_eq!(validate_clone("-x", "/tmp/x"), Some(CloneValidationError::InvalidUrl));
        assert_eq!(validate_clone("https://h/o/r", ""), Some(CloneValidationError::NoDir));
        assert_eq!(validate_clone("https://h/o/r", "tmp/x"), Some(CloneValidationError::RelativeDir));
        assert_eq!(validate_clone("https://h/o/r", "/tmp/x"), None);
        assert_eq!(validate_clone("https://h/o/r", "C:\\tmp"), None);
    }

    /// The streaming clone against a real local repository: `vcs_clone`
    /// creates the checkout. The Channel wiring itself is the same
    /// Stream+queue shape as remote.rs's running test, which covers
    /// the push path; the queue's fold is unit-tested below.
    #[test]
    fn clone_creates_the_checkout_through_the_host() {
        let (_source, source_root) = crate::vcs::tests::temp_repo();
        let host = crate::vcs::tests::open_host(&source_root);
        let base = tempfile::tempdir().unwrap();
        let dest = base.path().join("clone-checkout");
        let source_url = source_root.to_string_lossy().into_owned();
        let dest_check = dest.clone();
        let inner = host.host().clone();
        let runtime = host.runtime().clone();
        runtime
            .block_on(async move {
                ide_host::ops::vcs::vcs_clone(
                    &inner,
                    ipc::next_request_id(),
                    source_url,
                    dest.clone(),
                    None,
                    ide_host::ops::Channel::new(|_| {}),
                )
                .await
            })
            .unwrap();
        assert!(dest_check.join(".git").exists());
    }

    #[test]
    fn the_output_queue_takes_what_was_pushed() {
        let queue = CloneOutputQueue::default();
        queue.push("a".to_string());
        queue.push("b".to_string());
        assert_eq!(queue.take(), vec!["a".to_string(), "b".to_string()]);
        assert!(queue.take().is_empty());
    }
}
