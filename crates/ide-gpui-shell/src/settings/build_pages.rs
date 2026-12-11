//! Settings › Build, Execution, Deployment pages with entity bodies:
//! Toolchains (toolchains.tsx), CMake profiles (cmake.tsx) and Run Targets
//! (RunTargetsBody.tsx). Each persists one settings key per commit through
//! the same `settings_set` route the row pages use; the TS pages are
//! project-scope (execution.tsx `projectScope: true`), and `toolchains` is
//! read globally by CMake (cmake.tsx:198) but written at the page scope, so
//! the page commits everything Project scope.

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_core::remote_settings::{RunTarget, RunTargetKind, SshConfiguration};
use ide_core::settings::{CMakeProfile, Settings, Toolchain, ToolchainKind};
use ide_gpui::platform::i18n;

// ---------------------------------------------------------------------------
// Plain data (toolchains.tsx / cmake.tsx / RunTargetsBody.tsx ported).

/// The tool fields a Toolchains detail row edits (toolchains.tsx:12 TOOLS).
pub const TOOLCHAIN_TOOLS: &[(&str, &str)] = &[
    ("cmake", "CMake"),
    ("buildTool", "Build Tool"),
    ("cCompiler", "C Compiler"),
    ("cxxCompiler", "C++ Compiler"),
    ("debugger", "Debugger"),
];

/// The Visual Studio architectures a Toolset arch field offers
/// (toolchains.tsx:27 VS_ARCHITECTURES).
pub const VS_ARCHITECTURES: &[&str] = &["x64", "x86", "arm64", "x64_x86", "x64_arm64", "x86_x64", "arm64_x64"];

/// CLion's default build directory (cmake.tsx:42 defaultBuildDir).
pub fn default_build_dir(build_type: &str) -> String {
    let t = build_type.to_lowercase();
    format!("cmake-build-{}", if t.is_empty() { "default" } else { t.as_str() })
}

/// The profile fields a CMake detail edits (cmake.tsx:253 fields).
pub const CMAKE_FIELDS: &[(&str, &str)] = &[
    ("name", "Name"),
    ("buildType", "Build type"),
    ("generator", "Generator"),
    ("cmakeArgs", "CMake options"),
    ("buildDir", "Build directory"),
    ("buildArgs", "Build options"),
];

/// The default System toolchain (toolchains.tsx DEFAULT_TOOLCHAIN).
pub fn default_toolchain() -> Toolchain {
    Toolchain { name: "System".into(), ..Toolchain::default() }
}

/// The default CMake profile (cmake.tsx DEFAULT_CMAKE_PROFILE).
pub fn default_cmake_profile() -> CMakeProfile {
    CMakeProfile::default()
}

/// A copy of `profile` with the next free `-copy` name (cmake.tsx:176 copyOf).
pub fn copy_of_profile(profile: &CMakeProfile, taken: &[String]) -> CMakeProfile {
    let base = format!("{}-copy", profile.name);
    let mut name = base.clone();
    for n in 2.. {
        if !taken.contains(&name) {
            break;
        }
        name = format!("{base}{n}");
    }
    CMakeProfile {
        name,
        build_type: profile.build_type.clone(),
        generator: profile.generator.clone(),
        cmake_args: profile.cmake_args.clone(),
        build_dir: profile.build_dir.clone(),
        build_args: profile.build_args.clone(),
        env: profile.env.clone(),
        enabled: true,
        toolchain: profile.toolchain.clone(),
        preset: None,
        cmake_program: None,
        debugger: None,
    }
}

/// The first name `base 2`, `base 3`... not taken (toolchains.tsx:90 freeName).
pub fn free_toolchain_name(base: &str, taken: &[String]) -> String {
    let mut name = base.to_string();
    for n in 2.. {
        if !taken.contains(&name) {
            return name;
        }
        name = format!("{base} {n}");
    }
    unreachable!()
}

/// A fresh target id (`newRemoteId("target")`, remoteSettings.ts:283).
pub fn new_target_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    format!("target-{stamp:x}-{n:x}")
}

/// A list edited as one text field: split on spaces (runTargetsPaths.ts splitList).
pub fn split_list(text: &str) -> Vec<String> {
    text.split_whitespace().map(|s| s.to_string()).filter(|s| !s.is_empty()).collect()
}

/// The Compose files a target with none set reads
/// (DEFAULT_COMPOSE_FILES, runTargetsPaths.ts:18).
const DEFAULT_COMPOSE_FILES: [&str; 4] = ["compose.yaml", "compose.yml", "docker-compose.yaml", "docker-compose.yml"];

/// Service names of a Compose file: the keys right under the top-level
/// `services:` mapping (composeServices, runTargetsPaths.ts:24-45). A
/// line scan, not a YAML parser: enough for the block style Compose files
/// are written in.
pub fn compose_services(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut in_services = false;
    let mut indent: Option<usize> = None;
    for line in text.split(['\n', '\r']) {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let lead = line.len() - trimmed.len();
        if lead == 0 {
            // TS `/^services\s*:\s*(#.*)?$/`: `services:` alone, an
            // optional comment tail.
            in_services = trimmed.starts_with("services") && trimmed["services".len()..].trim().starts_with(':') && {
                let tail = trimmed["services".len()..].trim()[1..].trim();
                tail.is_empty() || tail.starts_with('#')
            };
            indent = None;
            continue;
        }
        if !in_services {
            continue;
        }
        if indent.is_none() {
            indent = Some(lead);
        }
        if indent != Some(lead) {
            continue;
        }
        let body = trimmed.trim_end();
        // A quoted key may hold a `:`; the quote pair wins
        // (runTargetsPaths.ts:39 alternation).
        let quote = body.starts_with('"').then_some('"').or_else(|| body.starts_with('\'').then_some('\''));
        let (key, after_colon) = if let Some(quote) = quote
            && let Some(close) = body[1..].find(quote)
        {
            (&body[..1 + close + 1], body[1 + close + 1..].strip_prefix(':'))
        } else {
            let colon = match body.find(':') {
                Some(at) if at > 0 => at,
                _ => continue,
            };
            (&body[..colon], Some(&body[colon + 1..]))
        };
        let Some(after) = after_colon else { continue };
        // TS `(?:\s|$)` after the colon: a value or a comment tail both
        // leave the key a service name; anything else is a mapping value.
        if !after.is_empty() && !after.starts_with(char::is_whitespace) {
            continue;
        }
        let key = key.trim_end();
        let name = key
            .strip_prefix('"')
            .and_then(|k| k.strip_suffix('"'))
            .or_else(|| key.strip_prefix('\'').and_then(|k| k.strip_suffix('\'')))
            .unwrap_or(key)
            .trim();
        if !name.is_empty() && !names.iter().any(|n| n == name) {
            names.push(name.to_string());
        }
    }
    names
}

/// `user@host:port` with what is known (`sshLabel`, remoteSettings.ts:275).
pub fn ssh_label(c: &ide_core::remote_settings::SshConfiguration) -> String {
    let host = c.host.trim();
    if host.is_empty() {
        return c.name.clone();
    }
    let mut label = String::new();
    let user = c.user.trim();
    if !user.is_empty() {
        label.push_str(user);
        label.push('@');
    }
    label.push_str(host);
    if let Some(port) = c.port {
        label.push_str(&format!(":{port}"));
    }
    label
}

/// The label a run target's list row shows next to its name
/// (RunTargetsBody.tsx containerSummary).
pub fn container_summary(t: &RunTarget) -> String {
    match t.kind {
        RunTargetKind::Docker => t.image.clone(),
        RunTargetKind::Compose => {
            if t.service.is_empty() {
                "compose".into()
            } else {
                format!("compose:{}", t.service)
            }
        }
        RunTargetKind::Wsl => {
            if t.distro.is_empty() {
                "wsl".into()
            } else {
                format!("wsl:{}", t.distro)
            }
        }
        _ => String::new(),
    }
}

/// Swaps list entries at `index` and `index + d`, or None when out of bounds.
pub fn moved<T: Clone>(list: &[T], index: usize, d: isize) -> Option<Vec<T>> {
    let j = index as isize + d;
    if index >= list.len() || j < 0 || j as usize >= list.len() {
        return None;
    }
    let mut next = list.to_vec();
    next.swap(index, j as usize);
    Some(next)
}

/// A key event that activates a row (enter or space).
pub(crate) fn key_activates(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_ref(), "enter" | "space")
}

/// One toolbar button: + / - / copy / up / down (IconButton rows).
pub(crate) fn toolbar_button(
    cx: &App,
    id: SharedString,
    label: &'static str,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let tx = i18n::text_catalogs(cx);
    let theme = ide_gpui::platform::theme::theme(cx).clone();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(tx.tx(label, &[]))
        .tab_index(0)
        .h(px(20.0))
        .px(px(crate::theme::IslandsTheme::SPACING.two))
        .flex()
        .items_center()
        .rounded(px(crate::theme::IslandsTheme::RADIUS.control))
        .text_color(if disabled { theme.ink_faint() } else { theme.ink_secondary() })
        .when(!disabled, |b| {
            b.hover(|s| s.bg(theme.palette.bg_tree_hover))
                .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
                .on_click(move |e, window, cx| on_click(e, window, cx))
        })
        .child(
            Label::new(tx.tx(label, &[]))
                .font_family(crate::theme::IslandsTheme::TYPOGRAPHY.font_ui)
                .text_size(px(crate::theme::IslandsTheme::TYPOGRAPHY.fs_small)),
        )
}

/// One label + control row (Form.tsx Row): label fixed-width, control flexing.
pub(crate) fn form_row(
    id: SharedString,
    label: &str,
    hint: Option<&str>,
    control: impl IntoElement,
    theme: &crate::theme::IslandsTheme,
    tx: &ide_gpui::platform::i18n::TextCatalogs,
) -> impl IntoElement {
    let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
    let spacing = crate::theme::IslandsTheme::SPACING;
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap(px(spacing.half))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .child(
                    div().w(px(150.0)).child(
                        Label::new(tx.tx(label, &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    ),
                )
                .child(div().flex_1().max_w(px(320.0)).child(control)),
        )
        .when_some(hint, |b, hint| {
            b.child(
                div().ml(px(158.0)).child(
                    Label::new(tx.tx(hint, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                ),
            )
        })
}

/// The small note under a list or form (Workflow.module.css .note).
pub(crate) fn note(
    text: &str,
    theme: &crate::theme::IslandsTheme,
    tx: &ide_gpui::platform::i18n::TextCatalogs,
) -> impl IntoElement {
    let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
    Label::new(tx.tx(text, &[]))
        .font_family(typography.font_ui)
        .text_size(px(typography.fs_small))
        .text_color(theme.ink_faint())
}

pub(crate) const FIELD_HEIGHT: f32 = 28.0;

/// A shared input helper: an InputState seeded with `value`.
pub(crate) fn field_state(value: String, window: &mut Window, cx: &mut App) -> Entity<InputState> {
    cx.new(|cx| {
        let mut state = InputState::new(window, cx);
        state.set_value(value, window, cx);
        state
    })
}

/// The event the three pages emit: one key, one raw JSON value, project scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildPageEvent {
    Commit(String, String),
    /// Run `toolchains_detect` and append what is found (Toolchains' button).
    DetectToolchains,
    /// Refresh the CMake presets list (`cmake_profiles` op).
    RefreshPresets,
}

// ---------------------------------------------------------------------------
// Toolchains (toolchains.tsx).

/// The Toolchains page: the list with its toolbar and the selected toolchain's
/// Name / Kind / tool rows.
pub struct ToolchainsPage {
    theme: crate::theme::IslandsTheme,
    /// The saved list; `None` while the user has none (the implicit default).
    saved: Option<Vec<Toolchain>>,
    /// Detection results keyed by tool field, for the selected toolchain.
    check: Option<std::collections::BTreeMap<String, ide_host::ops::build::ToolCheck>>,
    selected: usize,
    /// Kind and tool field states for the selected toolchain, rebuilt on
    /// selection change and after a commit.
    fields: Vec<Entity<InputState>>,
    kind_select: Option<Entity<SelectState<Vec<String>>>>,
    focus_handle: FocusHandle,
}

impl ToolchainsPage {
    pub fn new(settings: &Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let saved = settings.toolchains.clone();
        let saved = if saved.is_empty() { None } else { Some(saved) };
        let mut this = Self {
            theme,
            saved,
            check: None,
            selected: 0,
            fields: Vec::new(),
            kind_select: None,
            focus_handle: cx.focus_handle(),
        };
        this.rebuild(window, cx);
        this
    }

    pub fn settings_updated(&mut self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        let saved = settings.toolchains.clone();
        self.saved = if saved.is_empty() { None } else { Some(saved) };
        self.selected = self.selected.min(self.list().len().saturating_sub(1));
        self.rebuild(window, cx);
        cx.notify();
    }

    /// The list as shown: the saved one, or the implicit default System entry.
    fn list(&self) -> Vec<Toolchain> {
        match &self.saved {
            Some(list) => list.clone(),
            None => vec![default_toolchain()],
        }
    }

    fn current(&self) -> Option<Toolchain> {
        self.list().get(self.selected).cloned()
    }

    fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(current) = self.current() else {
            self.fields = Vec::new();
            self.kind_select = None;
            return;
        };
        let mut values = vec![current.name.clone()];
        if current.kind != ToolchainKind::System {
            values.push(current.path.clone());
        }
        if current.kind == ToolchainKind::VisualStudio {
            values.push(current.arch.clone());
        }
        values.extend([
            current.cmake.clone(),
            current.build_tool.clone(),
            current.c_compiler.clone(),
            current.cxx_compiler.clone(),
            current.debugger.clone(),
        ]);
        self.fields = values
            .into_iter()
            .map(|value| {
                let input = field_state(value, window, cx);
                cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
                input
            })
            .collect();
        let options = vec!["system".into(), "mingw".into(), "visualStudio".into()];
        let selected_kind = match current.kind {
            ToolchainKind::System => 0,
            ToolchainKind::MinGw => 1,
            ToolchainKind::VisualStudio => 2,
        };
        let select = cx.new(|cx| {
            SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(selected_kind)), window, cx)
        });
        cx.subscribe(&select, |this, _, event: &SelectEvent<Vec<String>>, cx| {
            if let SelectEvent::Confirm(Some(kind)) = event {
                this.set_kind_field(kind.clone(), cx);
            }
        })
        .detach();
        self.kind_select = Some(select);
    }

    /// Sends the next toolchain list (toolchains.tsx setToolchains).
    fn set_toolchains(&mut self, list: Vec<Toolchain>, cx: &mut Context<Self>) {
        let saved = if list.is_empty() { None } else { Some(list) };
        let raw = serde_json::to_string(&saved).unwrap_or_else(|_| "null".into());
        cx.emit(BuildPageEvent::Commit("toolchains".into(), raw));
        self.saved = saved;
    }

    fn update_current(&mut self, patch: impl FnOnce(&mut Toolchain), cx: &mut Context<Self>) {
        let Some(mut current) = self.current() else { return };
        patch(&mut current);
        let mut list = self.list();
        if let Some(slot) = list.get_mut(self.selected) {
            *slot = current;
        }
        self.set_toolchains(list, cx);
    }

    /// Kind change from the select.
    fn set_kind_field(&mut self, kind: String, cx: &mut Context<Self>) {
        self.update_current(
            |t| {
                t.kind = match kind.as_str() {
                    "mingw" => ToolchainKind::MinGw,
                    "visualStudio" => ToolchainKind::VisualStudio,
                    _ => ToolchainKind::System,
                };
            },
            cx,
        );
        // The rebuild needs a Window; the commit refresh rebuilds the fields.
        cx.notify();
    }

    /// Commits one text field by index (Enter). Order mirrors `rebuild`:
    /// name, [toolset/installation], [architecture], then the five tools.
    fn commit_field(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(input) = self.fields.get(idx) else { return };
        let text = input.read(cx).value().to_string();
        let current = self.current();
        let Some(current) = current else { return };
        let has_path = current.kind != ToolchainKind::System;
        let has_arch = current.kind == ToolchainKind::VisualStudio;
        let tool_base = 1 + usize::from(has_path) + usize::from(has_arch);
        if idx == 0 {
            self.update_current(|t| t.name = text, cx);
        } else if has_path && idx == 1 {
            self.update_current(|t| t.path = text, cx);
        } else if has_arch && idx == tool_base - 1 {
            self.update_current(|t| t.arch = text, cx);
        } else {
            let tool = TOOLCHAIN_TOOLS.get(idx - tool_base);
            if let Some((key, _)) = tool {
                match *key {
                    "cmake" => self.update_current(|t| t.cmake = text, cx),
                    "buildTool" => self.update_current(|t| t.build_tool = text, cx),
                    "cCompiler" => self.update_current(|t| t.c_compiler = text, cx),
                    "cxxCompiler" => self.update_current(|t| t.cxx_compiler = text, cx),
                    "debugger" => self.update_current(|t| t.debugger = text, cx),
                    _ => {}
                }
            }
        }
    }

    /// The check results for the selected toolchain arrived.
    pub fn check_updated(
        &mut self,
        check: Option<std::collections::BTreeMap<String, ide_host::ops::build::ToolCheck>>,
        cx: &mut Context<Self>,
    ) {
        self.check = check;
        cx.notify();
    }

    /// Toolchains found by detection arrived: append the fresh ones.
    pub fn detection_updated(&mut self, found: Vec<Toolchain>, cx: &mut Context<Self>) {
        let mut list = self.list();
        let existing = list.clone();
        let fresh: Vec<Toolchain> =
            found.into_iter().filter(|f| !existing.iter().any(|t| t.kind == f.kind && t.path == f.path)).collect();
        if !fresh.is_empty() {
            let selected = list.len();
            list.extend(fresh);
            self.selected = selected;
            self.set_toolchains(list, cx);
        }
        cx.notify();
    }
}

impl EventEmitter<BuildPageEvent> for ToolchainsPage {}

impl Render for ToolchainsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let list = self.list();
        let implicit = self.saved.is_none();
        let selected = self.selected.min(list.len().saturating_sub(1));
        let count = list.len();
        // The toolbar over the toolchain list.
        let mut toolbar = div()
            .id("toolchains-toolbar")
            .role(Role::Toolbar)
            .aria_label(tx.tx("Toolchain actions", &[]))
            .flex()
            .gap(px(spacing.half))
            .py(px(spacing.half));
        toolbar = toolbar
            .child(toolbar_button(
                cx,
                "toolchains-add".into(),
                "Add",
                false,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let taken: Vec<String> = this.list().iter().map(|t| t.name.clone()).collect();
                    let name = free_toolchain_name("System", &taken);
                    let next: Vec<Toolchain> = this
                        .list()
                        .iter()
                        .cloned()
                        .chain(std::iter::once(Toolchain { name, ..default_toolchain() }))
                        .collect();
                    this.selected = next.len() - 1;
                    this.set_toolchains(next, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "toolchains-remove".into(),
                "Remove",
                implicit,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let mut next: Vec<Toolchain> = this
                        .list()
                        .into_iter()
                        .enumerate()
                        .filter(|(i, _)| *i != this.selected)
                        .map(|(_, t)| t)
                        .collect();
                    this.selected = this.selected.saturating_sub(1).min(next.len().saturating_sub(1));
                    if next.is_empty() {
                        next = vec![];
                    }
                    this.set_toolchains(next, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "toolchains-copy".into(),
                "Copy",
                false,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let Some(current) = this.current() else { return };
                    let taken: Vec<String> = this.list().iter().map(|t| t.name.clone()).collect();
                    let name = free_toolchain_name(&current.name, &taken);
                    let next: Vec<Toolchain> =
                        this.list().iter().cloned().chain(std::iter::once(Toolchain { name, ..current })).collect();
                    this.selected = next.len() - 1;
                    this.set_toolchains(next, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "toolchains-move-up".into(),
                "Move Up",
                selected == 0,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(next) = moved(&this.list(), this.selected, -1) {
                        this.selected -= 1;
                        this.set_toolchains(next, cx);
                    }
                }),
            ))
            .child(toolbar_button(
                cx,
                "toolchains-move-down".into(),
                "Move Down",
                selected + 1 >= count,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(next) = moved(&this.list(), this.selected, 1) {
                        this.selected += 1;
                        this.set_toolchains(next, cx);
                    }
                }),
            ));
        // The toolchain list.
        let mut tool_list = div()
            .id("toolchains-list")
            .role(Role::ListBox)
            .aria_label(tx.tx("Toolchains", &[]))
            .flex()
            .flex_col()
            .gap(px(spacing.half));
        for (i, t) in list.iter().enumerate() {
            let on = i == selected;
            let mut row = div()
                .id(SharedString::from(format!("toolchain-row-{i}")))
                .role(Role::ListBoxOption)
                .aria_selected(on)
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .px(px(spacing.two))
                .h(px(26.0))
                .rounded(px(crate::theme::IslandsTheme::RADIUS.small))
                .child(
                    Label::new(tx.tx(&t.name, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
                .when(i == 0, |b| {
                    b.child(
                        Label::new(tx.tx("default", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                });
            if on {
                row = row.bg(theme.palette.bg_tree_selected);
            } else {
                row = row.hover(|s| s.bg(theme.palette.bg_tree_hover));
            }
            row = row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected = i;
                cx.notify();
            }));
            tool_list = tool_list.child(row);
        }
        let detect = div()
            .id("toolchains-detect")
            .role(Role::Button)
            .aria_label(tx.tx("Detect toolchains", &[]))
            .tab_index(0)
            .h(px(24.0))
            .px(px(spacing.two))
            .flex()
            .items_center()
            .rounded(px(crate::theme::IslandsTheme::RADIUS.control))
            .text_color(theme.ink_secondary())
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                cx.emit(BuildPageEvent::DetectToolchains);
            }))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if key_activates(event) {
                    cx.emit(BuildPageEvent::DetectToolchains);
                }
            }))
            .child(
                Label::new(tx.tx("Detect toolchains", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui)),
            );
        // The selected toolchain's detail (Section "Toolchain settings").
        let mut detail = div().id("toolchains-detail").flex().flex_col().gap(px(spacing.one));
        if let Some(current) = list.get(selected) {
            let has_path = current.kind != ToolchainKind::System;
            let has_arch = current.kind == ToolchainKind::VisualStudio;
            let tool_base = 1 + usize::from(has_path) + usize::from(has_arch);
            if let Some(input) = self.fields.first() {
                detail = detail.child(form_row(
                    "toolchain-field-name".into(),
                    "Name",
                    None,
                    div()
                        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                            if event.keystroke.key == "enter" {
                                this.commit_field(0, cx);
                            }
                        }))
                        .child(
                            Input::new(input)
                                .h(px(FIELD_HEIGHT))
                                .bordered(true)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui)),
                        ),
                    &theme,
                    tx,
                ));
            }
            if let Some(select) = &self.kind_select {
                detail = detail.child(form_row(
                    "toolchain-field-kind".into(),
                    "Kind",
                    None,
                    Select::new(select).h(px(FIELD_HEIGHT)),
                    &theme,
                    tx,
                ));
            }
            let mut field_idx = 1;
            if has_path {
                let idx = field_idx;
                if let Some(input) = self.fields.get(idx) {
                    detail = detail.child(form_row(
                        "toolchain-field-path".into(),
                        if current.kind == ToolchainKind::MinGw { "Toolset" } else { "Installation" },
                        None,
                        div()
                            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                if event.keystroke.key == "enter" {
                                    this.commit_field(idx, cx);
                                }
                            }))
                            .child(
                                Input::new(input)
                                    .h(px(FIELD_HEIGHT))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            ),
                        &theme,
                        tx,
                    ));
                }
                field_idx += 1;
            }
            if has_arch {
                let idx = field_idx;
                if let Some(input) = self.fields.get(idx) {
                    detail = detail.child(form_row(
                        "toolchain-field-arch".into(),
                        "Architecture",
                        None,
                        div()
                            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                if event.keystroke.key == "enter" {
                                    this.commit_field(idx, cx);
                                }
                            }))
                            .child(
                                Input::new(input)
                                    .h(px(FIELD_HEIGHT))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            ),
                        &theme,
                        tx,
                    ));
                }
            }
            for (tool_i, (key, label)) in TOOLCHAIN_TOOLS.iter().enumerate() {
                let idx = tool_base + tool_i;
                if let Some(input) = self.fields.get(idx) {
                    detail = detail.child(form_row(
                        SharedString::from(format!("toolchain-field-{key}")),
                        label,
                        None,
                        div()
                            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                if event.keystroke.key == "enter" {
                                    this.commit_field(idx, cx);
                                }
                            }))
                            .child(
                                Input::new(input)
                                    .h(px(FIELD_HEIGHT))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            ),
                        &theme,
                        tx,
                    ));
                }
            }
            detail = detail.child(note(
                "For MinGW, empty fields are detected from the toolset, otherwise from PATH. Visual Studio uses vcvarsall for its compiler, headers and libraries. Explicit compilers and build tools are passed to CMake as CMAKE_C_COMPILER, CMAKE_CXX_COMPILER and CMAKE_MAKE_PROGRAM.",
                &theme,
                tx,
            ));
        }
        let mut page = div()
            .id("toolchains-page")
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .child(toolbar)
            .child(tool_list)
            .child(detect)
            .child(note("The first toolchain is the default one; a CMake profile can choose another.", &theme, tx));
        if implicit {
            page = page.child(note(
                "Not saved yet: until a toolchain is edited or added, the tools found on PATH are used.",
                &theme,
                tx,
            ));
        }
        page.child(detail).track_focus(&self.focus_handle)
    }
}

// ---------------------------------------------------------------------------
// CMake profiles (cmake.tsx).

/// One entry of the profiles list: a saved profile or a read-only preset.
#[derive(Clone, Debug, PartialEq)]
pub struct ListedProfile {
    pub profile: CMakeProfile,
    /// A profile made from `CMakePresets.json`, read-only until copied.
    pub preset: bool,
    /// Whether the list shows it enabled.
    pub enabled: bool,
}

/// The CMake page: profiles (saved plus presets) with the toolbar, and the
/// selected one's fields.
pub struct CMakePage {
    theme: crate::theme::IslandsTheme,
    /// `cmake.profiles`: None while the user has none (implicit default).
    saved: Option<Vec<CMakeProfile>>,
    /// `cmake.enabledPresets`, `cmake.ignorePresets`, `cmake.activeProfile`.
    enabled_presets: Vec<String>,
    ignore_presets: bool,
    /// The presets `cmake_profiles` returned (already merged into `list`).
    presets: Vec<CMakeProfile>,
    presets_error: Option<String>,
    selected: usize,
    fields: Vec<Entity<InputState>>,
    toolchain_select: Option<Entity<SelectState<Vec<String>>>>,
    focus_handle: FocusHandle,
}

impl CMakePage {
    pub fn new(settings: &Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let saved = settings.cmake.profiles.clone();
        let saved = if saved.as_ref().is_some_and(|l| l.is_empty()) { None } else { saved };
        let mut this = Self {
            theme,
            saved,
            enabled_presets: settings.cmake.enabled_presets.clone(),
            ignore_presets: settings.cmake.ignore_presets,
            presets: Vec::new(),
            presets_error: None,
            selected: 0,
            fields: Vec::new(),
            toolchain_select: None,
            focus_handle: cx.focus_handle(),
        };
        this.rebuild(window, cx);
        cx.emit(BuildPageEvent::RefreshPresets);
        this
    }

    pub fn settings_updated(&mut self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        let saved = settings.cmake.profiles.clone();
        self.saved = if saved.as_ref().is_some_and(|l| l.is_empty()) { None } else { saved };
        self.enabled_presets = settings.cmake.enabled_presets.clone();
        self.ignore_presets = settings.cmake.ignore_presets;
        self.selected = self.selected.min(self.list().len().saturating_sub(1));
        self.rebuild(window, cx);
        cx.notify();
    }

    /// Presets from `cmake_profiles` arrived (the page fetches on mount).
    pub fn presets_updated(
        &mut self,
        presets: Vec<CMakeProfile>,
        error: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.presets = presets;
        self.presets_error = error;
        self.selected = self.selected.min(self.list().len().saturating_sub(1));
        self.rebuild(window, cx);
        cx.notify();
    }

    /// The profiles + presets list, with each one's enabled state.
    fn list(&self) -> Vec<ListedProfile> {
        let profiles = self.saved.clone().unwrap_or_else(|| vec![default_cmake_profile()]);
        let mut out: Vec<ListedProfile> =
            profiles.iter().map(|p| ListedProfile { profile: p.clone(), preset: false, enabled: p.enabled }).collect();
        if !self.ignore_presets {
            for preset in &self.presets {
                let name = preset.preset.as_ref().map(|p| p.configure.clone()).unwrap_or_default();
                out.push(ListedProfile {
                    profile: preset.clone(),
                    preset: true,
                    enabled: self.enabled_presets.contains(&name),
                });
            }
        }
        out
    }

    fn current(&self) -> Option<ListedProfile> {
        self.list().get(self.selected).cloned()
    }

    fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(current) = self.current() else {
            self.fields = Vec::new();
            self.toolchain_select = None;
            return;
        };
        let p = &current.profile;
        let values = [
            p.name.clone(),
            p.build_type.clone(),
            p.generator.clone(),
            p.cmake_args.join(" "),
            if p.build_dir.is_empty() { default_build_dir(&p.build_type) } else { p.build_dir.clone() },
            p.build_args.join(" "),
        ];
        self.fields = values
            .into_iter()
            .map(|value| {
                let input = field_state(value, window, cx);
                cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
                input
            })
            .collect();
        // Toolchain options: the global list's names, plus "Use Default".
        let settings = settings_of(cx);
        let mut options = vec![String::new()];
        options.extend(settings.toolchains.iter().map(|t| t.name.clone()));
        if !p.toolchain.is_empty() && !options.contains(&p.toolchain) {
            options.push(p.toolchain.clone());
        }
        let selected_toolchain = options.iter().position(|n| *n == p.toolchain).unwrap_or(0);
        let select = cx.new(|cx| {
            SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(selected_toolchain)), window, cx)
        });
        cx.subscribe(&select, |this, _, event: &SelectEvent<Vec<String>>, cx| {
            if let SelectEvent::Confirm(Some(name)) = event {
                this.update_current(|p| p.toolchain = name.clone(), cx);
            }
        })
        .detach();
        self.toolchain_select = Some(select);
    }

    /// Sends the next profile list (cmake.tsx setProfiles).
    fn set_profiles(&mut self, list: Vec<CMakeProfile>, cx: &mut Context<Self>) {
        let saved = if list.is_empty() { None } else { Some(list) };
        let raw = serde_json::to_string(&saved).unwrap_or_else(|_| "null".into());
        cx.emit(BuildPageEvent::Commit("cmake.profiles".into(), raw));
        self.saved = saved;
    }

    fn update_current(&mut self, patch: impl FnOnce(&mut CMakeProfile), cx: &mut Context<Self>) {
        let Some(current) = self.current() else { return };
        if current.preset {
            return;
        }
        let mut profile = current.profile;
        patch(&mut profile);
        let mut profiles = self.saved.clone().unwrap_or_else(|| vec![default_cmake_profile()]);
        if let Some(slot) = profiles.get_mut(self.selected) {
            *slot = profile;
        }
        self.set_profiles(profiles, cx);
    }

    /// Toggle of the selected profile's Enable profile checkbox.
    fn toggle_enabled(&mut self, cx: &mut Context<Self>) {
        let Some(current) = self.current() else { return };
        let name = current.profile.preset.as_ref().map(|p| p.configure.clone());
        if let Some(name) = name {
            // Preset: `cmake.enabledPresets` carries the flag.
            let enabled = self.enabled_presets.contains(&name);
            let next = if enabled {
                self.enabled_presets.iter().filter(|n| **n != name).cloned().collect()
            } else {
                let mut next = self.enabled_presets.clone();
                next.push(name.clone());
                next
            };
            self.enabled_presets = next.clone();
            let raw = serde_json::to_string(&next).unwrap_or_else(|_| "[]".into());
            cx.emit(BuildPageEvent::Commit("cmake.enabledPresets".into(), raw));
        } else {
            let enabled = !current.profile.enabled;
            self.update_current(|p| p.enabled = enabled, cx);
        }
    }

    /// Commits one text field by index (Enter), CMAKE_FIELDS order.
    fn commit_field(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(input) = self.fields.get(idx) else { return };
        let text = input.read(cx).value().to_string();
        match idx {
            0 => self.update_current(|p| p.name = text, cx),
            1 => self.update_current(|p| p.build_type = text, cx),
            2 => self.update_current(|p| p.generator = text, cx),
            3 => self.update_current(|p| p.cmake_args = split_list(&text), cx),
            4 => self.update_current(|p| p.build_dir = text, cx),
            5 => self.update_current(|p| p.build_args = split_list(&text), cx),
            _ => {}
        }
    }

    /// The Use CMakePresets.json toggle (cmake.tsx:438).
    fn toggle_presets(&mut self, use_presets: bool, cx: &mut Context<Self>) {
        self.ignore_presets = !use_presets;
        let raw = serde_json::Value::from(self.ignore_presets).to_string();
        cx.emit(BuildPageEvent::Commit("cmake.ignorePresets".into(), raw));
        cx.notify();
    }
}

impl EventEmitter<BuildPageEvent> for CMakePage {}

impl Render for CMakePage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let list = self.list();
        let implicit = self.saved.is_none();
        let selected = self.selected.min(list.len().saturating_sub(1));
        let profiles_len = self.saved.clone().unwrap_or_else(|| vec![default_cmake_profile()]).len();
        let count = list.len();
        let read_only = list.get(selected).is_some_and(|p| p.preset);
        // The toolbar over the profiles list.
        let mut toolbar = div()
            .id("cmake-toolbar")
            .role(Role::Toolbar)
            .aria_label(tx.tx("CMake profile actions", &[]))
            .flex()
            .gap(px(spacing.half))
            .py(px(spacing.half));
        toolbar = toolbar
            .child(toolbar_button(
                cx,
                "cmake-add".into(),
                "Add",
                false,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let next_index = this.saved.clone().unwrap_or_else(|| vec![default_cmake_profile()]).len() + 1;
                    let name = format!("CMake profile {next_index}");
                    let mut profiles = this.saved.clone().unwrap_or_else(|| vec![default_cmake_profile()]);
                    profiles.push(CMakeProfile { name, ..default_cmake_profile() });
                    this.selected = profiles.len() - 1;
                    this.set_profiles(profiles, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "cmake-remove".into(),
                "Remove",
                count == 0 || read_only,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let mut profiles = this.saved.clone().unwrap_or_else(|| vec![default_cmake_profile()]);
                    if this.selected < profiles.len() {
                        profiles.remove(this.selected);
                        this.selected = this.selected.saturating_sub(1).min(profiles.len().saturating_sub(1));
                        this.set_profiles(profiles, cx);
                    }
                }),
            ))
            .child(toolbar_button(
                cx,
                "cmake-copy".into(),
                "Copy",
                count == 0,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let Some(current) = this.current() else { return };
                    let taken: Vec<String> = this.list().iter().map(|p| p.profile.name.clone()).collect();
                    let copy = copy_of_profile(&current.profile, &taken);
                    let mut profiles = this.saved.clone().unwrap_or_else(|| vec![default_cmake_profile()]);
                    profiles.push(copy);
                    this.selected = profiles.len() - 1;
                    this.set_profiles(profiles, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "cmake-move-up".into(),
                "Move Up",
                read_only || selected == 0,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(next) =
                        moved(&this.saved.clone().unwrap_or_else(|| vec![default_cmake_profile()]), this.selected, -1)
                    {
                        this.selected -= 1;
                        this.set_profiles(next, cx);
                    }
                }),
            ))
            .child(toolbar_button(
                cx,
                "cmake-move-down".into(),
                "Move Down",
                read_only || selected + 1 >= profiles_len,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(next) =
                        moved(&this.saved.clone().unwrap_or_else(|| vec![default_cmake_profile()]), this.selected, 1)
                    {
                        this.selected += 1;
                        this.set_profiles(next, cx);
                    }
                }),
            ));
        // The profiles + presets list.
        let mut profile_list = div()
            .id("cmake-list")
            .role(Role::ListBox)
            .aria_label(tx.tx("CMake profiles", &[]))
            .flex()
            .flex_col()
            .gap(px(spacing.half));
        if count == 0 {
            profile_list = profile_list.child(
                Label::new(tx.tx("No CMake profiles. Click + to add one.", &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        for (i, listed) in list.iter().enumerate() {
            let on = i == selected;
            let mut row = div()
                .id(SharedString::from(format!("cmake-row-{i}")))
                .role(Role::ListBoxOption)
                .aria_selected(on)
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .px(px(spacing.two))
                .h(px(26.0))
                .rounded(px(crate::theme::IslandsTheme::RADIUS.small))
                .child(
                    Label::new(tx.tx(&listed.profile.name, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(if listed.enabled { theme.ink() } else { theme.ink_faint() }),
                )
                .when(listed.preset, |b| {
                    b.child(
                        Label::new(tx.tx("preset", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                });
            if on {
                row = row.bg(theme.palette.bg_tree_selected);
            } else {
                row = row.hover(|s| s.bg(theme.palette.bg_tree_hover));
            }
            row = row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected = i;
                cx.notify();
            }));
            profile_list = profile_list.child(row);
        }
        // The selected profile's detail (Section "Profile settings").
        let mut detail = div().id("cmake-detail").flex().flex_col().gap(px(spacing.one));
        if list.get(selected).is_some() {
            let current = &list[selected];
            let enabled = current.enabled;
            detail = detail.child(
                Checkbox::new(SharedString::from("cmake-enable"))
                    .label(tx.tx("Enable profile", &[]))
                    .checked(enabled)
                    .on_click(cx.listener(|this, _: &bool, _, cx| this.toggle_enabled(cx))),
            );
            if current.preset {
                detail = detail.child(note(
                    "From CMakePresets.json: read-only. Copy it to edit a profile of your own.",
                    &theme,
                    tx,
                ));
            }
            for (idx, (key, label)) in CMAKE_FIELDS.iter().enumerate() {
                if let Some(input) = self.fields.get(idx) {
                    let label_value = *label;
                    detail = detail.child(form_row(
                        SharedString::from(format!("cmake-field-{key}")),
                        label_value,
                        None,
                        div()
                            .when(!current.preset, |b| {
                                b.on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                    if event.keystroke.key == "enter" {
                                        this.commit_field(idx, cx);
                                    }
                                }))
                            })
                            .child(
                                Input::new(input)
                                    .h(px(FIELD_HEIGHT))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            ),
                        &theme,
                        tx,
                    ));
                }
            }
            if let Some(select) = &self.toolchain_select {
                detail = detail.child(form_row(
                    "cmake-field-toolchain".into(),
                    "Toolchain",
                    None,
                    Select::new(select).h(px(FIELD_HEIGHT)),
                    &theme,
                    tx,
                ));
            }
            detail = detail.child(note(
                "Quote arguments containing spaces. Build options go to cmake --build; use -- before native build tool options.",
                &theme,
                tx,
            ));
        }
        let mut page = div().id("cmake-page").flex().flex_col().gap(px(spacing.two)).child(toolbar).child(profile_list);
        if implicit {
            page = page.child(note(
                "Not saved yet: until a profile is edited or added, the build directories already configured in the project (else build/) are used.",
                &theme,
                tx,
            ));
        }
        page = page.child(detail);
        // The presets section: the toggle, when presets exist or failed to load.
        if !self.presets.is_empty() || self.presets_error.is_some() {
            let use_presets = !self.ignore_presets;
            page = page.child(
                div()
                    .id("cmake-presets")
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .child(
                        Checkbox::new(SharedString::from("cmake-use-presets"))
                            .label(tx.tx("Use CMakePresets.json", &[]))
                            .checked(use_presets)
                            .on_click(
                                cx.listener(|this, _: &bool, _, cx| this.toggle_presets(!this.ignore_presets, cx)),
                            ),
                    )
                    .when_some(self.presets_error.clone(), |b, error| b.child(note(&error, &theme, tx)))
                    .child(note("Presets are listed with the profiles, disabled until enabled.", &theme, tx)),
            );
        }
        page.track_focus(&self.focus_handle)
    }
}

/// Effective settings straight from the host (the page reads toolchains
/// globally, cmake.tsx:198).
fn settings_of(cx: &App) -> Settings {
    ide_host::ops::project::settings_get(
        &ide_gpui::platform::ipc::host(cx),
        ide_gpui::platform::window::WindowRegistry::MAIN,
    )
}

// ---------------------------------------------------------------------------
// Run Targets (RunTargetsBody.tsx).

/// The kind labels the Type select shows (RunTargetsBody.tsx KIND_OPTIONS).
pub const RUN_TARGET_KINDS: &[(&str, &str)] =
    &[("ssh", "SSH"), ("docker", "Docker"), ("compose", "Docker Compose"), ("wsl", "WSL")];

/// The Run Targets page: the targets list with its toolbar, the Default run
/// target select and the selected target's fields.
pub struct RunTargetsPage {
    theme: crate::theme::IslandsTheme,
    targets: Vec<RunTarget>,
    ssh_configs: Vec<SshConfiguration>,
    default_target: String,
    selected: Option<String>,
    fields: Vec<Entity<InputState>>,
    kind_select: Option<Entity<SelectState<Vec<String>>>>,
    default_select: Option<Entity<SelectState<Vec<String>>>>,
    ssh_select: Option<Entity<SelectState<Vec<String>>>>,
    /// The Compose target's Service select (ServiceField,
    /// RunTargetsBody.tsx:325-344), set once its files' services have
    /// loaded; `None` keeps the Service text field.
    service_select: Option<Entity<SelectState<Vec<String>>>>,
    /// The services load task (useComposeServices, RunTargetsBody.tsx:303-323).
    _services: Option<gpui_kit::Task<()>>,
    /// The Compose files list field (ListField, RunTargetsBody.tsx:466-473).
    compose_files_input: Option<Entity<InputState>>,
    focus_handle: FocusHandle,
}

impl RunTargetsPage {
    pub fn new(settings: &Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let targets = settings.run_targets.clone();
        let ssh_configs = settings.ssh.configs.clone();
        let default_target = settings.run.default_target.clone();
        let selected = targets.first().map(|t| t.id.clone());
        let mut this = Self {
            theme,
            targets,
            ssh_configs,
            default_target,
            selected,
            fields: Vec::new(),
            kind_select: None,
            default_select: None,
            ssh_select: None,
            service_select: None,
            _services: None,
            compose_files_input: None,
            focus_handle: cx.focus_handle(),
        };
        this.rebuild(window, cx);
        this
    }

    pub fn settings_updated(&mut self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        self.targets = settings.run_targets.clone();
        self.ssh_configs = settings.ssh.configs.clone();
        self.default_target = settings.run.default_target.clone();
        if self.selected.as_ref().is_none_or(|id| !self.targets.iter().any(|t| &t.id == id)) {
            self.selected = self.targets.first().map(|t| t.id.clone());
        }
        self.rebuild(window, cx);
        cx.notify();
    }

    fn current_index(&self) -> Option<usize> {
        let id = self.selected.as_ref()?;
        self.targets.iter().position(|t| &t.id == id)
    }

    fn current(&self) -> Option<&RunTarget> {
        self.current_index().map(|i| &self.targets[i])
    }

    fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.current().cloned() else {
            self.fields = Vec::new();
            self.kind_select = None;
            self.ssh_select = None;
            self.rebuild_default_select(window, cx);
            return;
        };
        let mut values = vec![target.name.clone()];
        match target.kind {
            RunTargetKind::Ssh => {
                values.push(target.project_root.clone());
                values.extend([target.python.clone(), target.node.clone(), target.java.clone(), target.php.clone()]);
            }
            RunTargetKind::Wsl => {
                values.push(target.project_root.clone());
                values.extend([target.python.clone(), target.node.clone(), target.java.clone(), target.php.clone()]);
            }
            _ => {
                values.extend([
                    if target.kind == RunTargetKind::Compose { target.service.clone() } else { target.image.clone() },
                    target.container_root.clone(),
                    target.ports.join(" "),
                    target.run_options.clone(),
                    target.python.clone(),
                    target.node.clone(),
                    target.java.clone(),
                    target.php.clone(),
                ]);
            }
        }
        self.fields = values
            .into_iter()
            .map(|value| {
                let input = field_state(value, window, cx);
                cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
                input
            })
            .collect();
        // Type select.
        let kind_options = RUN_TARGET_KINDS.iter().map(|(v, _)| v.to_string()).collect::<Vec<_>>();
        let kind_value = kind_label_of(target.kind);
        let kind_row = kind_options.iter().position(|v| *v == kind_value).unwrap_or(0);
        let select = cx.new(|cx| {
            SelectState::new(kind_options, Some(gpui_kit::base::IndexPath::default().row(kind_row)), window, cx)
        });
        cx.subscribe(&select, |this, _, event: &SelectEvent<Vec<String>>, cx| {
            if let SelectEvent::Confirm(Some(kind)) = event {
                this.set_kind(kind.clone(), cx);
            }
        })
        .detach();
        self.kind_select = Some(select);
        // SSH configuration select (SSH only).
        if target.kind == RunTargetKind::Ssh {
            let mut options = vec![String::new()];
            options.extend(self.ssh_configs.iter().map(|c| c.id.clone()));
            if !target.ssh_config.is_empty() && !options.contains(&target.ssh_config) {
                options.push(target.ssh_config.clone());
            }
            let row = options.iter().position(|id| *id == target.ssh_config).unwrap_or(0);
            let select =
                cx.new(|cx| SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(row)), window, cx));
            cx.subscribe(&select, |this, _, event: &SelectEvent<Vec<String>>, cx| {
                if let SelectEvent::Confirm(Some(id)) = event {
                    this.update_current(|t| t.ssh_config = id.clone(), cx);
                }
            })
            .detach();
            self.ssh_select = Some(select);
        } else {
            self.ssh_select = None;
        }
        // The Compose target's services (useComposeServices,
        // RunTargetsBody.tsx:303-323): read the files, then the Service
        // select replaces the text field once the names are in.
        self.service_select = None;
        self._services = None;
        self.compose_files_input = if target.kind == RunTargetKind::Compose {
            let input = field_state(target.compose_files.join(" "), window, cx);
            cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
            Some(input)
        } else {
            None
        };
        if target.kind == RunTargetKind::Compose {
            let host = ide_gpui::platform::ipc::host(cx);
            let files = target.compose_files.clone();
            let service = target.service.clone();
            let selected_id = target.id.clone();
            let root =
                host.project(ide_gpui::platform::window::WindowRegistry::MAIN).ok().map(|p| p.root.to_path_buf());
            self._services = Some(cx.spawn_in(window, async move |this, cx| {
                let Some(root) = root else { return };
                // The target's files, else the defaults
                // (DEFAULT_COMPOSE_FILES, runTargetsPaths.ts:18); without
                // files only the first default that exists is read.
                let defaults = DEFAULT_COMPOSE_FILES.iter().map(|f| f.to_string()).collect::<Vec<_>>();
                let (list, first_only) = if files.is_empty() { (defaults, true) } else { (files.clone(), false) };
                let paths = list
                    .iter()
                    .map(|f| {
                        if f.starts_with('/') || f.starts_with('\\') || (f.len() > 1 && f.as_bytes()[1] == b':') {
                            std::path::PathBuf::from(f)
                        } else {
                            root.join(f)
                        }
                    })
                    .collect::<Vec<_>>();
                let Ok(texts) =
                    ide_host::ops::fs::fs_read_texts(&host, ide_gpui::platform::window::WindowRegistry::MAIN, paths)
                        .await
                else {
                    return;
                };
                let texts: Vec<&String> = if first_only {
                    texts.iter().flatten().take(1).collect()
                } else {
                    texts.iter().flatten().collect()
                };
                let mut names: Vec<String> = Vec::new();
                for text in texts {
                    for name in compose_services(text) {
                        if !names.contains(&name) {
                            names.push(name);
                        }
                    }
                }
                if names.is_empty() {
                    return;
                }
                let _ = this.update_in(cx, |this: &mut Self, window, cx| {
                    if this.current().is_none_or(|t| t.id != selected_id) {
                        return;
                    }
                    this.set_service_select(names, service.clone(), window, cx);
                    cx.notify();
                });
            }));
        }
        self.rebuild_default_select(window, cx);
    }

    /// ServiceField's select (RunTargetsBody.tsx:327-341): the services
    /// in order, the empty "Choose a service" first when nothing is set,
    /// a service outside the list kept as its own option.
    fn set_service_select(&mut self, names: Vec<String>, service: String, window: &mut Window, cx: &mut Context<Self>) {
        let mut options = Vec::new();
        if service.is_empty() {
            options.push(i18n::text_catalogs(cx).tx("Choose a service", &[]).to_string());
        } else if !names.contains(&service) {
            options.push(service.clone());
        }
        options.extend(names.into_iter().filter(|n| *n != service));
        let row = if service.is_empty() { 0 } else { options.iter().position(|n| *n == service).unwrap_or(0) };
        let select =
            cx.new(|cx| SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(row)), window, cx));
        cx.subscribe(&select, |this, _, event: &SelectEvent<Vec<String>>, cx| {
            if let SelectEvent::Confirm(Some(name)) = event {
                let name = name.clone();
                this.update_current(|t| t.service = name, cx);
            }
        })
        .detach();
        self.service_select = Some(select);
    }

    /// The Compose files field's Enter commit (ListField's onChange,
    /// RunTargetsBody.tsx:466-470).
    fn commit_compose_files(&mut self, cx: &mut Context<Self>) {
        let Some(input) = self.compose_files_input.clone() else { return };
        let text = input.read(cx).value().to_string();
        self.update_current(|t| t.compose_files = split_list(&text), cx);
    }

    /// ListField's `…` browse (RunTargetsBody.tsx:471-473): pick a file,
    /// keep it project-relative (relativeToRoot, runTargetsPaths.ts:47-51).
    fn browse_compose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = i18n::text_catalogs(cx).tx("Select Compose File", &[]);
        let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        let root = ide_gpui::platform::ipc::host(cx)
            .project(ide_gpui::platform::window::WindowRegistry::MAIN)
            .ok()
            .map(|p| p.root.to_string_lossy().replace('\\', "/"));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let value = path.to_string_lossy().replace('\\', "/");
            let relative = match root.as_deref() {
                Some(root) if !root.is_empty() => {
                    let root = root.trim_end_matches('/');
                    if value.starts_with(&format!("{root}/")) {
                        value[root.len() + 1..].to_string()
                    } else {
                        value.clone()
                    }
                }
                _ => value.clone(),
            };
            let _ = this.update_in(cx, |this: &mut Self, window, cx| {
                if let Some(input) = this.compose_files_input.clone() {
                    input.update(cx, |state, cx| state.set_value(relative, window, cx));
                }
                this.commit_compose_files(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn rebuild_default_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut options = vec![String::new()];
        options.extend(self.targets.iter().map(|t| t.id.clone()));
        if !self.default_target.is_empty() && !options.contains(&self.default_target) {
            options.push(self.default_target.clone());
        }
        let row = options.iter().position(|id| *id == self.default_target).unwrap_or(0);
        let select =
            cx.new(|cx| SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(row)), window, cx));
        cx.subscribe(&select, |this, _, event: &SelectEvent<Vec<String>>, cx| {
            if let SelectEvent::Confirm(Some(id)) = event {
                this.set_default_target(id.clone(), cx);
            }
        })
        .detach();
        self.default_select = Some(select);
    }

    /// Sends the next target list (RunTargetsBody.tsx setTargets).
    fn set_targets(&mut self, list: Vec<RunTarget>, cx: &mut Context<Self>) {
        let raw = serde_json::to_string(&list).unwrap_or_else(|_| "[]".into());
        cx.emit(BuildPageEvent::Commit("runTargets".into(), raw));
        self.targets = list;
    }

    fn update_current(&mut self, patch: impl FnOnce(&mut RunTarget), cx: &mut Context<Self>) {
        let Some(mut target) = self.current().cloned() else { return };
        patch(&mut target);
        let mut list = self.targets.clone();
        if let Some(index) = self.current_index() {
            list[index] = target;
        }
        self.set_targets(list, cx);
    }

    fn set_kind(&mut self, kind: String, cx: &mut Context<Self>) {
        self.update_current(
            |t| {
                t.kind = match kind.as_str() {
                    "docker" => RunTargetKind::Docker,
                    "compose" => RunTargetKind::Compose,
                    "wsl" => RunTargetKind::Wsl,
                    _ => RunTargetKind::Ssh,
                };
            },
            cx,
        );
        cx.notify();
    }

    fn set_default_target(&mut self, id: String, cx: &mut Context<Self>) {
        self.default_target = id.clone();
        let raw = serde_json::Value::from(id).to_string();
        cx.emit(BuildPageEvent::Commit("run.defaultTarget".into(), raw));
        cx.notify();
    }

    /// Commits one text field by index (Enter). Order mirrors `rebuild`.
    fn commit_field(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(input) = self.fields.get(idx) else { return };
        let text = input.read(cx).value().to_string();
        let Some(target) = self.current().cloned() else { return };
        match target.kind {
            RunTargetKind::Ssh | RunTargetKind::Wsl => match idx {
                0 => self.update_current(|t| t.name = text, cx),
                1 => self.update_current(|t| t.project_root = text, cx),
                2 => self.update_current(|t| t.python = text, cx),
                3 => self.update_current(|t| t.node = text, cx),
                4 => self.update_current(|t| t.java = text, cx),
                5 => self.update_current(|t| t.php = text, cx),
                _ => {}
            },
            _ => match idx {
                0 => self.update_current(|t| t.name = text, cx),
                1 => {
                    if target.kind == RunTargetKind::Compose {
                        self.update_current(|t| t.service = text, cx)
                    } else {
                        self.update_current(|t| t.image = text, cx)
                    }
                }
                2 => self.update_current(|t| t.container_root = text, cx),
                3 => self.update_current(|t| t.ports = split_list(&text), cx),
                4 => self.update_current(|t| t.run_options = text, cx),
                5 => self.update_current(|t| t.python = text, cx),
                6 => self.update_current(|t| t.node = text, cx),
                7 => self.update_current(|t| t.java = text, cx),
                8 => self.update_current(|t| t.php = text, cx),
                _ => {}
            },
        }
    }

    /// The sync-before-run checkbox (SSH).
    fn toggle_sync(&mut self, cx: &mut Context<Self>) {
        self.update_current(|t| t.sync_before_run = !t.sync_before_run, cx);
    }

    /// The image-user checkbox (Docker / Compose).
    fn toggle_image_user(&mut self, cx: &mut Context<Self>) {
        self.update_current(|t| t.image_user = !t.image_user, cx);
    }
}

/// The stored kind string of a target kind.
fn kind_label_of(kind: RunTargetKind) -> &'static str {
    match kind {
        RunTargetKind::Docker => "docker",
        RunTargetKind::Compose => "compose",
        RunTargetKind::Wsl => "wsl",
        RunTargetKind::Ssh => "ssh",
    }
}

impl EventEmitter<BuildPageEvent> for RunTargetsPage {}

impl Render for RunTargetsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let targets = self.targets.clone();
        let index = self.current_index();
        let count = targets.len();
        // The toolbar over the targets list.
        let mut toolbar = div()
            .id("run-targets-toolbar")
            .role(Role::Toolbar)
            .aria_label(tx.tx("Run targets actions", &[]))
            .flex()
            .gap(px(spacing.half))
            .py(px(spacing.half));
        toolbar = toolbar
            .child(toolbar_button(
                cx,
                "run-targets-add".into(),
                "Add",
                false,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let target = RunTarget {
                        id: new_target_id(),
                        name: format!("Target {}", this.targets.len() + 1),
                        ssh_config: this.ssh_configs.first().map(|c| c.id.clone()).unwrap_or_default(),
                        ..RunTarget::default()
                    };
                    let mut next = this.targets.clone();
                    let id = target.id.clone();
                    next.push(target);
                    this.selected = Some(id);
                    this.set_targets(next, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "run-targets-remove".into(),
                "Remove",
                index.is_none(),
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let Some(index) = this.current_index() else { return };
                    let mut next = this.targets.clone();
                    next.remove(index);
                    this.selected = next.get(index.min(next.len().saturating_sub(1))).map(|t| t.id.clone());
                    this.set_targets(next, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "run-targets-copy".into(),
                "Copy",
                index.is_none(),
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let Some(current) = this.current().cloned() else { return };
                    let mut copy = current.clone();
                    copy.id = new_target_id();
                    copy.name = format!("{} (copy)", current.name);
                    let mut next = this.targets.clone();
                    let id = copy.id.clone();
                    next.push(copy);
                    this.selected = Some(id);
                    this.set_targets(next, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "run-targets-move-up".into(),
                "Move Up",
                index.is_none_or(|i| i == 0),
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(index) = this.current_index()
                        && let Some(next) = moved(&this.targets, index, -1)
                    {
                        this.set_targets(next, cx);
                    }
                }),
            ))
            .child(toolbar_button(
                cx,
                "run-targets-move-down".into(),
                "Move Down",
                index.is_none_or(|i| i + 1 >= count),
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(index) = this.current_index()
                        && let Some(next) = moved(&this.targets, index, 1)
                    {
                        this.set_targets(next, cx);
                    }
                }),
            ));
        // The targets list.
        let mut target_list = div()
            .id("run-targets-list")
            .role(Role::ListBox)
            .aria_label(tx.tx("Run targets", &[]))
            .flex()
            .flex_col()
            .gap(px(spacing.half));
        if count == 0 {
            target_list = target_list.child(
                Label::new(tx.tx("No run targets. Click + to add one.", &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        for (i, t) in targets.iter().enumerate() {
            let on = self.selected.as_ref() == Some(&t.id);
            let detail = if t.kind == RunTargetKind::Ssh {
                self.ssh_configs
                    .iter()
                    .find(|c| c.id == t.ssh_config)
                    .map(ssh_label)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_default()
            } else {
                container_summary(t)
            };
            let mut row = div()
                .id(SharedString::from(format!("run-target-row-{i}")))
                .role(Role::ListBoxOption)
                .aria_selected(on)
                .flex()
                .items_center()
                .justify_between()
                .px(px(spacing.two))
                .h(px(26.0))
                .rounded(px(crate::theme::IslandsTheme::RADIUS.small))
                .child(
                    Label::new(tx.tx(if t.name.is_empty() { &t.id } else { &t.name }, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
                .child(
                    Label::new(detail)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            if on {
                row = row.bg(theme.palette.bg_tree_selected);
            } else {
                row = row.hover(|s| s.bg(theme.palette.bg_tree_hover));
            }
            let id = t.id.clone();
            row = row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected = Some(id.clone());
                cx.notify();
            }));
            target_list = target_list.child(row);
        }
        // Default run target select.
        let mut defaults = div().id("run-targets-default").flex().flex_col().gap(px(spacing.one));
        if let Some(select) = &self.default_select {
            defaults = defaults.child(form_row(
                "run-targets-default-select".into(),
                "Default run target",
                None,
                Select::new(select).h(px(FIELD_HEIGHT)),
                &theme,
                tx,
            ));
        }
        // The selected target's detail (Section "Target Settings").
        let mut detail = div().id("run-targets-detail").flex().flex_col().gap(px(spacing.one));
        if let Some(target) = self.current().cloned() {
            let is_ssh = target.kind == RunTargetKind::Ssh;
            let is_wsl = target.kind == RunTargetKind::Wsl;
            let is_compose = target.kind == RunTargetKind::Compose;
            if let Some(select) = &self.kind_select {
                detail = detail.child(form_row(
                    "run-targets-field-kind".into(),
                    "Type",
                    None,
                    Select::new(select).h(px(FIELD_HEIGHT)),
                    &theme,
                    tx,
                ));
            }
            if is_ssh && let Some(select) = &self.ssh_select {
                detail = detail.child(form_row(
                    "run-targets-field-ssh".into(),
                    "SSH configuration",
                    None,
                    Select::new(select).h(px(FIELD_HEIGHT)),
                    &theme,
                    tx,
                ));
            }
            // The text fields, in `rebuild` order.
            let labels: Vec<&str> = if is_ssh || is_wsl {
                let folder_label = if is_wsl { "Project folder in WSL" } else { "Project folder on target" };
                vec![
                    "Name",
                    folder_label,
                    "Python interpreter",
                    "Node.js interpreter",
                    "Java executable",
                    "PHP interpreter",
                ]
            } else {
                vec![
                    "Name",
                    if is_compose { "Service" } else { "Image" },
                    "Container folder",
                    "Published ports",
                    "Run options",
                    "Python interpreter",
                    "Node.js interpreter",
                    "Java executable",
                    "PHP interpreter",
                ]
            };
            // The Service select, once the Compose files' services have
            // loaded (ServiceField, RunTargetsBody.tsx:325-344); the text
            // field stays the fallback while they load or when none read.
            let service_select = is_compose.then(|| self.service_select.clone()).flatten();
            for (idx, label) in labels.iter().enumerate() {
                if idx == 1
                    && let Some(select) = &service_select
                {
                    detail = detail.child(form_row(
                        "run-targets-field-service".into(),
                        "Service",
                        None,
                        Select::new(select).h(px(FIELD_HEIGHT)),
                        &theme,
                        tx,
                    ));
                    continue;
                }
                if let Some(input) = self.fields.get(idx) {
                    let idx_for_commit = idx;
                    detail = detail.child(form_row(
                        SharedString::from(format!("run-targets-field-{idx}")),
                        label,
                        None,
                        div()
                            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                if event.keystroke.key == "enter" {
                                    this.commit_field(idx_for_commit, cx);
                                }
                            }))
                            .child(
                                Input::new(input)
                                    .h(px(FIELD_HEIGHT))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            ),
                        &theme,
                        tx,
                    ));
                }
            }
            if let Some(input) = self.compose_files_input.clone() {
                detail = detail.child(form_row(
                    "run-targets-field-compose-files".into(),
                    "Compose files",
                    Some("Relative to the project; empty uses the project's default file."),
                    div()
                        .flex()
                        .gap(px(crate::theme::IslandsTheme::SPACING.one))
                        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                            if event.keystroke.key == "enter" {
                                this.commit_compose_files(cx);
                            }
                        }))
                        .child(
                            Input::new(&input)
                                .h(px(FIELD_HEIGHT))
                                .bordered(true)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui)),
                        )
                        .child(toolbar_button(
                            cx,
                            "run-targets-browse-compose".into(),
                            "Browse",
                            false,
                            cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.browse_compose_file(window, cx);
                            }),
                        )),
                    &theme,
                    tx,
                ));
            }
            if is_ssh {
                detail = detail.child(
                    Checkbox::new(SharedString::from("run-targets-sync"))
                        .label(tx.tx("Upload changed project files before each run", &[]))
                        .checked(target.sync_before_run)
                        .on_click(cx.listener(|this, _: &bool, _, cx| this.toggle_sync(cx))),
                );
            }
            if !is_ssh && !is_wsl {
                detail = detail.child(
                    Checkbox::new(SharedString::from("run-targets-image-user"))
                        .label(tx.tx("Run as the image's user, not the project folder's owner (Linux)", &[]))
                        .checked(target.image_user)
                        .on_click(cx.listener(|this, _: &bool, _, cx| this.toggle_image_user(cx))),
                );
            }
            detail = detail.child(note(
                "Choose a target under Run on in a run configuration. Interpreters left empty are looked up on the target's PATH. SSH configurations are managed in Tools, SSH Configurations.",
                &theme,
                tx,
            ));
        }
        div()
            .id("run-targets-page")
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .child(toolbar)
            .child(target_list)
            .child(defaults)
            .child(detail)
            .track_focus(&self.focus_handle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_build_dir_follows_the_reference() {
        assert_eq!(default_build_dir("Debug"), "cmake-build-debug");
        assert_eq!(default_build_dir(""), "cmake-build-default");
    }

    #[test]
    fn compose_services_reads_the_services_block() {
        // composeServices (runTargetsPaths.ts:24-45).
        let text = "version: \"3\"\nservices:\n  web:\n    image: nginx\n  \"db:1\":\n    image: postgres\n  worker: # comment\n    build: .\nvolumes:\n  data:\n";
        assert_eq!(compose_services(text), vec!["web".to_string(), "db:1".to_string(), "worker".to_string()]);
        // A mapping value is not a service name (`ports: 8080:80`).
        assert!(compose_services("services:\n  web:\n    ports: 8080:80\n").iter().all(|n| n != "8080"));
        assert!(compose_services("not_services:\n  web:\n").is_empty());
    }

    #[test]
    fn free_toolchain_name_counts_up() {
        assert_eq!(free_toolchain_name("System", &[]), "System");
        assert_eq!(free_toolchain_name("System", &["System".into()]), "System 2");
        assert_eq!(free_toolchain_name("System", &["System".into(), "System 2".into()]), "System 3");
    }

    #[test]
    fn copy_of_profile_takes_the_next_copy_name() {
        let p = default_cmake_profile();
        let copy = copy_of_profile(&p, &[]);
        assert_eq!(copy.name, "Debug-copy");
        assert!(copy.enabled);
        let copy2 = copy_of_profile(&p, &["Debug-copy".into()]);
        assert_eq!(copy2.name, "Debug-copy2");
    }

    #[test]
    fn split_list_drops_empty_parts() {
        assert_eq!(split_list("a  b c"), vec!["a", "b", "c"]);
        assert_eq!(split_list(""), Vec::<String>::new());
        assert_eq!(split_list("   "), Vec::<String>::new());
    }

    #[test]
    fn container_summary_matches_the_reference() {
        let t = RunTarget { kind: RunTargetKind::Docker, image: "python:3.12".into(), ..RunTarget::default() };
        assert_eq!(container_summary(&t), "python:3.12");
        let t = RunTarget { kind: RunTargetKind::Compose, service: "web".into(), ..RunTarget::default() };
        assert_eq!(container_summary(&t), "compose:web");
        let t = RunTarget { kind: RunTargetKind::Compose, ..RunTarget::default() };
        assert_eq!(container_summary(&t), "compose");
        let t = RunTarget { kind: RunTargetKind::Wsl, ..RunTarget::default() };
        assert_eq!(container_summary(&t), "wsl");
        let t = RunTarget { kind: RunTargetKind::Wsl, distro: "Ubuntu".into(), ..RunTarget::default() };
        assert_eq!(container_summary(&t), "wsl:Ubuntu");
        let t = RunTarget { kind: RunTargetKind::Ssh, ..RunTarget::default() };
        assert_eq!(container_summary(&t), "");
    }

    #[test]
    fn new_target_ids_are_fresh() {
        let a = new_target_id();
        let b = new_target_id();
        assert_ne!(a, b);
        assert!(a.starts_with("target-"));
    }
}
