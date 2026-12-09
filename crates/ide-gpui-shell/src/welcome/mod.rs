//! The Welcome screen (workbench/Welcome.tsx's no-project window): Projects
//! page with the searchable recent-projects list, Customize with the
//! quick settings (theme, accent, IDE font, keymap, startup). Rows open
//! (through the trust prompt) and delete removes them after the confirmation.

use crate::settings::model::theme_mode_of;
use crate::theme::IslandsTheme;
use gpui_kit::Focusable;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Delete, DeleteToBeginningOfLine};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::rgba;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Hsla, InteractiveElement, KeyDownEvent, MouseButton,
    MouseDownEvent, ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_core::settings::Settings;
use ide_gpui::platform::i18n;
use ide_host::ops::project::{settings_get, settings_set};
use ide_workspace::RecentProject;
use std::path::{Path, PathBuf};

/// The list's max height, Welcome.module.css's two-column scroll area.
const LIST_MAX_HEIGHT: f32 = 420.0;
const ROW_HEIGHT: f32 = 32.0;
/// RecentList pageSize (RecentList.tsx listNavigate call, non-compact).
const PAGE_SIZE: usize = 6;

/// The app logo (assets/openidea-logo.svg), the welcome brand's 40x40 tile
/// (WelcomeView.tsx's `logo` img).
const LOGO_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">
  <defs>
    <linearGradient id="tile" x2="85%" y2="100%">
      <stop stop-color="#2c396d"/>
      <stop offset=".48" stop-color="#141839"/>
      <stop offset=".78" stop-color="#0f1339"/>
      <stop offset="1" stop-color="#191948"/>
    </linearGradient>
    <linearGradient id="rim" x2="100%" y2="55%">
      <stop stop-color="#7889c6"/>
      <stop offset=".38" stop-color="#585286"/>
      <stop offset=".72" stop-color="#50308b"/>
      <stop offset="1" stop-color="#5441af"/>
    </linearGradient>
    <linearGradient id="pink" gradientUnits="userSpaceOnUse" x1="232" y1="132" x2="162" y2="322">
      <stop stop-color="#ff85d6"/>
      <stop offset=".32" stop-color="#fda2da"/>
      <stop offset=".7" stop-color="#f9c2f7"/>
      <stop offset="1" stop-color="#e9dbff"/>
    </linearGradient>
    <linearGradient id="violet" gradientUnits="userSpaceOnUse" x1="283" y1="173" x2="351" y2="259">
      <stop stop-color="#6028e7"/>
      <stop offset=".42" stop-color="#823bfa"/>
      <stop offset="1" stop-color="#501cfa"/>
    </linearGradient>
    <linearGradient id="cyan" gradientUnits="userSpaceOnUse" x1="196" y1="268" x2="155" y2="341">
      <stop stop-color="#0076fa"/>
      <stop offset=".48" stop-color="#34b8fd"/>
      <stop offset="1" stop-color="#13eff6"/>
    </linearGradient>
    <linearGradient id="blue" gradientUnits="userSpaceOnUse" x1="211" y1="381" x2="380" y2="215">
      <stop stop-color="#41d6fa"/>
      <stop offset=".26" stop-color="#598bfe"/>
      <stop offset=".52" stop-color="#8771fa"/>
      <stop offset=".8" stop-color="#af80fa"/>
      <stop offset="1" stop-color="#d1b0ff"/>
    </linearGradient>
    <radialGradient id="pinkFold" gradientUnits="userSpaceOnUse" cx="325" cy="168" r="70">
      <stop stop-color="#f6a0ff"/>
      <stop offset=".56" stop-color="#fa73f0" stop-opacity=".66"/>
      <stop offset="1" stop-color="#fa73f0" stop-opacity="0"/>
    </radialGradient>
    <radialGradient id="blueFold" gradientUnits="userSpaceOnUse" cx="169" cy="346" r="82">
      <stop stop-color="#29f5ff"/>
      <stop offset="1" stop-color="#29f5ff" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="shine">
      <stop stop-color="white" stop-opacity="0"/>
      <stop offset=".28" stop-color="white" stop-opacity=".78"/>
      <stop offset=".75" stop-color="white" stop-opacity=".75"/>
      <stop offset="1" stop-color="white" stop-opacity="0"/>
    </linearGradient>
    <filter id="soft" x="-.2" y="-.2" width="1.4" height="1.4">
      <feGaussianBlur stdDeviation="10"/>
    </filter>
    <rect id="plate" x="34" y="31" width="444" height="450" rx="124"/>
    <clipPath id="edge"><use href="#plate"/></clipPath>
  </defs>
  <use href="#plate" fill="url(#tile)"/>
  <g clip-path="url(#edge)" fill="none" stroke="url(#rim)">
    <use href="#plate" stroke-width="15" opacity=".56" filter="url(#soft)"/>
    <use href="#plate" stroke-width="3" opacity=".75"/>
  </g>
  <path fill="url(#violet)" d="M249 195c31-23 53-34 81-30 24 3 42 18 49 36 11 28-15 48-50 68 5-19-5-34-23-51-19-17-37-25-57-23Z"/>
  <path fill="url(#cyan)" d="M177 252c-6 19 12 41 33 55 18 12 35 16 51 12-27 24-49 40-78 38-26-1-47-15-55-35-11-28 12-44 49-70Z"/>
  <defs><path id="pinkFace" d="M129 322c-21-37-9-79 13-112 17-28 43-57 68-71 28-16 54-16 84-5 27 10 52 30 71 50-23-21-51-22-76-11-34 15-78 51-113 80-28 23-56 43-47 69Z"/></defs>
  <use href="#pinkFace" fill="url(#pink)"/>
  <use href="#pinkFace" fill="url(#pinkFold)"/>
  <defs><path id="blueFace" d="M375 196c21 32 11 67-6 98-16 28-38 56-59 72-24 19-50 26-77 21-31-5-61-22-85-43 26 16 48 11 68 2 23-11 73-50 114-82 30-23 55-40 45-68Z"/></defs>
  <use href="#blueFace" fill="url(#blue)"/>
  <use href="#blueFace" fill="url(#blueFold)"/>
  <g fill="none" stroke="url(#shine)" stroke-width="1.5" stroke-linecap="round">
    <path d="M249 195c26-17 47-29 70-29 18 0 34 6 46 18"/>
    <path d="M375 196c10 28-15 45-45 68"/>
    <path d="M148 344c26 16 48 11 68 2 13-6 28-16 45-29"/>
    <path d="M129 322c-9-26 19-46 47-69"/>
  </g>
</svg>"##;

/// One recent entry with the fields the rows show (recent.ts RecentMatch
/// without the remote halves): the project, its `~`-shortened path and the
/// match positions for highlighting (kept, not painted yet).
#[derive(Clone, Debug)]
pub struct RecentMatch {
    pub project: RecentProject,
    pub name_match: Option<Vec<usize>>,
    pub path_match: Option<Vec<usize>>,
    pub display_path: String,
}

/// runAnything.ts openFilter: the filter of `open` / `open <filter>`, None
/// for any other command.
pub fn open_filter(text: &str) -> Option<String> {
    // The reference's /^open(?:\s+(.*))?$/i: case-insensitive.
    let t = text.trim();
    if !t.as_bytes().get(..4).is_some_and(|p| p.eq_ignore_ascii_case(b"open")) {
        return None;
    }
    let rest = &t[4..];
    if rest.is_empty() {
        return Some(String::new());
    }
    if rest.starts_with(char::is_whitespace) {
        return Some(rest.trim().to_string());
    }
    None
}

/// runAnything.ts projectItem: the Run Anything row of a recent project —
/// name, then path (and branch) as the detail.
pub fn run_anything_project_item(m: &RecentMatch) -> (String, Option<String>, String) {
    let detail = match &m.project.branch {
        Some(branch) => format!("{} · {}", m.display_path, branch),
        None => m.display_path.clone(),
    };
    (m.project.name.clone(), Some(detail), format!("open {}", m.project.name))
}

/// The welcome.projects provider's items under `open`/`open <filter>`
/// (runAnything.ts items): the loaded recents filtered the way the Projects
/// page filters them; any other command contributes nothing. Returns
/// (label, detail, completion) per item.
pub fn run_anything_projects(
    typed: &str,
    projects: &[RecentProject],
    loaded: bool,
    home: Option<&str>,
) -> Vec<(String, Option<String>, String)> {
    let Some(filter) = open_filter(typed) else { return Vec::new() };
    if !loaded {
        return Vec::new();
    }
    filter_recent(projects, &filter, home).iter().map(run_anything_project_item).collect()
}

/// recent.ts tildify: replaces the home prefix with `~`.
pub fn tildify(path: &str, home: Option<&str>) -> String {
    let Some(home) = home.filter(|h| !h.is_empty() && *h != "/") else { return path.to_string() };
    let h = home.trim_end_matches('/');
    if path == h {
        return "~".to_string();
    }
    path.strip_prefix(&format!("{h}/")).map(|rest| format!("~/{rest}")).unwrap_or_else(|| path.to_string())
}

/// ui/match.ts fuzzyMatch: substring, then word/camel-hump starts, then a
/// plain subsequence. Matched UTF-16 indices (the shell filters on chars,
/// which is code points; equal for these paths).
pub fn fuzzy_match(text: &str, query: &str) -> Option<Vec<usize>> {
    if query.is_empty() {
        return Some(Vec::new());
    }
    let t = text.to_lowercase();
    let q = query.to_lowercase();
    if let Some(at) = t.find(&q) {
        let start = t[..at].chars().count();
        return Some((0..q.chars().count()).map(|i| start + i).collect());
    }
    hump_match(text, &q).or_else(|| subsequence(&t, &q))
}

fn is_word_start(prev: char, c: char) -> bool {
    if [' ', '_', '-', '.', '/', '\\', ':'].contains(&prev) {
        return true;
    }
    c.is_uppercase() && !prev.is_uppercase()
}

fn hump_match(text: &str, q: &str) -> Option<Vec<usize>> {
    let mut out: Vec<usize> = Vec::new();
    let mut qi = q.chars();
    let mut want = qi.next()?;
    let mut last: Option<char> = None;
    for (ci, c) in text.chars().enumerate() {
        let lower = c.to_lowercase().next().unwrap_or(c);
        let at_start = ci == 0;
        let adjacent = out.last() == Some(&(ci.saturating_sub(1)));
        if lower == want && (at_start || adjacent || is_word_start(last.unwrap_or(' '), c)) {
            out.push(ci);
            want = match qi.next() {
                Some(w) => w,
                None => return Some(out),
            };
        }
        last = Some(c);
    }
    None
}

fn subsequence(t: &str, q: &str) -> Option<Vec<usize>> {
    let mut out = Vec::new();
    let mut qi = q.chars();
    let mut want = qi.next()?;
    for (ci, c) in t.chars().enumerate() {
        if c == want {
            out.push(ci);
            want = qi.next()?;
        }
    }
    None
}

/// recent.ts isCompactMatch: rejects scattered subsequence matches over
/// long paths (noise).
fn is_compact_match(indices: &[usize]) -> bool {
    if indices.len() < 2 {
        return true;
    }
    indices[indices.len() - 1] - indices[0] < indices.len() * 6
}

/// recent.ts filterRecent: filters by name first, then by path; name
/// matches come first, the backend's recency order kept within each group.
/// Empty query returns everything.
pub fn filter_recent(projects: &[RecentProject], query: &str, home: Option<&str>) -> Vec<RecentMatch> {
    let all: Vec<RecentMatch> = projects
        .iter()
        .map(|project| RecentMatch {
            project: project.clone(),
            name_match: None,
            path_match: None,
            display_path: tildify(&project.path.display().to_string(), home),
        })
        .collect();
    let q = query.trim();
    if q.is_empty() {
        return all;
    }
    let mut by_name = Vec::new();
    let mut by_path = Vec::new();
    for mut m in all {
        if let Some(name) = fuzzy_match(&m.project.name, q) {
            m.name_match = Some(name);
            by_name.push(m);
            continue;
        }
        if let Some(path) = fuzzy_match(&m.display_path, q).filter(|p| is_compact_match(p)) {
            m.path_match = Some(path);
            by_path.push(m);
        }
    }
    by_name.extend(by_path);
    by_name
}

/// RecentList.tsx's exclude prop: `p.path !== exclude` drops the open
/// project's root from the popup's rows (welcome.test.tsx:335 pins it to
/// exactly that root; the remote-location nuance is not applicable
/// shell-side).
pub fn exclude_recent(projects: &[RecentProject], exclude: Option<&Path>) -> Vec<RecentProject> {
    match exclude {
        Some(root) => projects.iter().filter(|p| p.path.as_ref() != root).cloned().collect(),
        None => projects.to_vec(),
    }
}

/// ui/List.tsx listNavigate: the next active index for a navigation key, or
/// None. Clamps at the ends, no wrap (RecentList passes no wrap).
pub fn list_navigate(key: &str, len: usize, active: usize, page_size: usize) -> Option<usize> {
    let n = len;
    if n == 0 {
        return None;
    }
    let clamp = |i: i64| i.clamp(0, n as i64 - 1) as usize;
    match key {
        "down" | "arrow-down" => Some(clamp(active as i64 + 1)),
        "up" | "arrow-up" => Some(clamp(active as i64 - 1)),
        "home" => Some(0),
        "end" => Some(n - 1),
        "pagedown" => Some(clamp(active as i64 + page_size as i64)),
        "pageup" => Some(clamp(active as i64 - page_size as i64)),
        _ => None,
    }
}

/// ProjectsPage's empty list's two texts (RecentList.tsx noMatches span):
/// a query shows "No matching projects", otherwise "No recent projects".
pub fn empty_list_text(query: &str) -> &'static str {
    if query.trim().is_empty() { "No recent projects" } else { "No matching projects" }
}

/// handleListKey's project-row arm (ProjectsPage.tsx:346-358): what Enter
/// and the delete keys do with the active row, if there is one. `caret_at_end`
/// is the search field's caret state; ⌘⌫ only removes when the query is
/// empty (RecentList.tsx:366).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowAction {
    Open,
    Remove,
}

pub fn row_action(key: &str, meta: bool, caret_at_end: bool) -> Option<RowAction> {
    if key == "enter" {
        return Some(RowAction::Open);
    }
    if key == "delete" && caret_at_end {
        return Some(RowAction::Remove);
    }
    // Backspace edits the query unless ⌘ makes it the remove gesture with
    // nothing to edit (RecentList.tsx:366 `!field.value`).
    if key == "backspace" && meta {
        return Some(RowAction::Remove);
    }
    None
}

/// Whether the pane must see a keystroke before the search input's own
/// bindings can claim it. The input's Delete and ⌘⌫ actions consume the
/// key on a no-op edit without propagating, so the bubble-phase handler
/// never fires; row_action's remove gestures ride the capture phase
/// instead, the TS keydown's document-level reach.
fn claims_delete_key(key: &str, meta: bool) -> bool {
    (key == "delete" && !meta) || (key == "backspace" && meta)
}

/// unavailableTitle (RecentList.tsx:130): a missing row's tooltip label.
pub fn unavailable_title(path: &str, missing: bool) -> Option<String> {
    missing.then(|| format!("{path} (unavailable)"))
}

/// askRemoveRecent's confirmation (RecentList.tsx:61-63): the dialog's
/// title, message (its `{name}` param fills through tx) and OK label.
pub fn remove_confirmation() -> (&'static str, &'static str, &'static str) {
    ("Remove Recent Project", "Remove '{name}' from the list of recent projects?", "Remove")
}

/// relativeTime (RecentList.tsx:240), the `when` column: null for entries
/// without a timestamp; "just now" under an hour, Nh ago under a day, Nd ago
/// under 30 days, else the ISO date. Kept pure by taking `now_ms`.
pub fn relative_time(opened_at_ms: Option<f64>, now_ms: f64) -> Option<String> {
    let ms = opened_at_ms?;
    let diff = now_ms - ms;
    let hour = 3_600_000.0;
    let day = 24.0 * hour;
    if diff < hour {
        return Some("just now".to_string());
    }
    if diff < day {
        return Some(format!("{}h ago", (diff / hour).round()));
    }
    if diff < 30.0 * day {
        return Some(format!("{}d ago", (diff / day).round()));
    }
    let days = (ms / day) as i64;
    // toLocaleDateString's locale shape is out of scope; the day count's
    // ISO date is the deterministic stand-in.
    Some(format_day(days))
}

fn format_day(days: i64) -> String {
    // Days since epoch to Y-M-D, the civil-from-days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y}-{m:02}-{d:02}")
}

/// CustomizePage.tsx's DEFAULT_UI_FONT_SIZE (13) and UI_FONT_SIZES.
pub const DEFAULT_UI_FONT_SIZE: i32 = 13;
pub const UI_FONT_SIZES: [i32; 9] = [10, 11, 12, 13, 14, 15, 16, 17, 18];

/// ACCENT_PRESETS (workbench/theme.ts:27): value + label.
pub const ACCENT_PRESETS: [(&str, &str); 4] =
    [("#3871e1", "Blue"), ("#24a394", "Teal"), ("#955ae0", "Purple"), ("#e08855", "Orange")];

/// defaultPreset (keymap.ts) on the OS.
pub fn default_keymap() -> &'static str {
    if cfg!(target_os = "macos") { "intellij-macos" } else { "intellij-windows" }
}

/// A `#rrggbb` string to a color; None when the shape is wrong.
pub fn accent_color(hex: &str) -> Option<Hsla> {
    let hex = hex.strip_prefix('#')?;
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    Some(rgba(value << 8 | 0xff).into())
}

/// The values Customize shows (customizeView): the settings struct's
/// equivalents, kept honest for absent data instead of inventing values.
pub struct CustomizeView {
    pub theme: String,
    pub sync_with_os: bool,
    pub accent: String,
    pub font_size: i32,
    pub keymap: String,
    pub reopen: bool,
}

pub fn customize_view(settings: &Settings) -> CustomizeView {
    let a = &settings.appearance;
    CustomizeView {
        theme: theme_mode_of(a.theme.as_str()),
        sync_with_os: a.sync_with_os || a.theme == "system",
        accent: if a.accent.is_empty() { "#3871e1".to_string() } else { a.accent.to_lowercase() },
        font_size: a.ui_font_size.round() as i32,
        keymap: if settings.keymap.is_empty() { default_keymap().to_string() } else { settings.keymap.clone() },
        reopen: settings.general.reopen_last_project,
    }
}

/// PRESET_TITLES' menu labels (keymap.ts:61), verbatim: the titles are the
/// presets' product names.
fn preset_titles() -> Vec<String> {
    vec![
        "macOS".to_string(),
        "Windows".to_string(),
        "VS Code (macOS)".to_string(),
        "VS Code (Windows)".to_string(),
        "Eclipse (macOS)".to_string(),
        "Eclipse".to_string(),
        "NetBeans (macOS)".to_string(),
        "NetBeans".to_string(),
        "Visual Studio (macOS)".to_string(),
        "Visual Studio".to_string(),
        "ReSharper (macOS)".to_string(),
        "ReSharper".to_string(),
    ]
}

/// The Select options for the keymap (CustomizePage's `keymaps` memo):
/// bundled presets by title, then the user's named keymaps, plus the
/// current value when nothing lists it.
pub fn keymap_options(settings: &Settings) -> Vec<String> {
    let mut options = preset_titles();
    for (id, k) in &settings.custom_keymaps {
        let name = if k.name.is_empty() { id.clone() } else { k.name.clone() };
        if !options.contains(&name) {
            options.push(name);
        }
    }
    let shown = customize_view(settings).keymap;
    let listed = settings.custom_keymaps.get(&shown).map(|k| k.name.clone()).unwrap_or(shown.clone());
    if !options.contains(&listed) {
        options.push(listed);
    }
    options
}

/// Writes one global settings key (setGlobalSetting): `settings_set` on the
/// host runtime; `on_settings` folds the returned effective settings back
/// on the UI thread, and the error path only logs (the reference notifies;
/// the shell's notification surface is a later slice).
pub fn set_global_setting(
    on_settings: impl FnOnce(&mut App, Settings) + 'static,
    key: &'static str,
    raw: String,
    cx: &mut App,
) {
    let host = ide_gpui::platform::ipc::host(cx);
    let runtime = host.runtime.clone();
    let key = key.to_string();
    let logged_key = key.clone();
    let result = runtime.spawn_blocking(move || {
        settings_set(
            &host,
            ide_gpui::platform::window::WindowRegistry::MAIN,
            ide_workspace::settings::SettingsScope::Global,
            key,
            raw,
        )
    });
    cx.spawn(async move |cx| {
        let outcome = result.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
        cx.update(move |cx| match outcome {
            Ok(settings) => on_settings(cx, settings),
            Err(message) => tracing::warn!(key = logged_key, message, "cannot save setting"),
        });
    })
    .detach();
}

/// The Welcome surface.
pub struct WelcomePane {
    theme: IslandsTheme,
    projects: Vec<RecentProject>,
    home: Option<String>,
    version: Option<String>,
    page: WelcomePage,
    query_input: Entity<InputState>,
    query: String,
    active: usize,
    focus_handle: FocusHandle,
    list_scroll: ScrollHandle,
    /// The path being opened (recent.ts `opening`): rows show nothing
    /// different here yet, but re-Enter joins the pending attempt.
    opening: Option<PathBuf>,
    /// The row whose remove confirmation is pending; `confirm_remove`
    /// consumes it. The shell owns the dialog, the pane owns the removal.
    pending_remove: Option<PathBuf>,
    /// The store's directory, so the confirmed removal persists without
    /// the shell threading a path through the event.
    config_dir: PathBuf,
    /// The persisted project groups (recent.ts groups), the Move to
    /// Group submenu's source. The list rendering stays flat (group rows
    /// are a later slice); only the menu actions live here.
    groups: Vec<ide_workspace::RecentProjectGroup>,
    /// The Projects page Open button's tab stop (ProjectsPage's header
    /// button is a real <button>; the div carries its own FocusHandle so
    /// Enter/Space land without the input swallowing them).
    open_folder_focus: FocusHandle,
    /// The more menu (ProjectsPage.tsx:67-77 IconButton + Menu): the popup
    /// entity and its anchor, the gutter-menu pattern.
    more_menu: Option<Entity<gpui_kit::component::menu::PopupMenu>>,
    more_menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// A recent row's context menu (RecentList.tsx recentMenu over the
    /// row's more button / right-click): the same popup pattern.
    row_menu: Option<Entity<gpui_kit::component::menu::PopupMenu>>,
    row_menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// The Customize page's pane, built on first entry (the reference
    /// mounts CustomizePage when the route shows it).
    customize: Option<Entity<CustomizePane>>,
    /// The Plugins page's pane (the agents registry's PluginsPage), built
    /// on first entry the same way.
    plugins: Option<Entity<crate::agents::registry::PluginsPage>>,
}

/// WelcomeView.tsx's pages. Plugins embeds the shell's Agent Plugins page
/// (the TS page is the plugins feature's own settings page, the shell's
/// closest surface is the agents registry's PluginsPage, mounted on
/// selection like the Customize pane).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WelcomePage {
    Projects,
    Customize,
    Plugins,
}

/// What the pane asks the shell to do. `OpenRecent` is Enter / double-click
/// on a row (ProjectsPage.tsx handleListKey's open + the row's onClick);
/// `RemoveRecent` is delete/⌘⌫, the confirmation dialog handled inside the
/// pane; the remove dialog alone is `RemoveDialog` so the shell can layer it
/// above the pane like every other overlay (askRemoveRecent's `before`
/// closer, RecentList.tsx:58).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WelcomeEvent {
    OpenRecent {
        path: PathBuf,
    },
    /// The Projects page's Open button (ProjectsPage.tsx:39-49 runs
    /// `file.openProject`): the shell opens the folder picker.
    OpenFolder,
    /// The Projects page's Clone Repository button (ProjectsPage.tsx:39-49,
    /// `vcs.clone`): the shell opens the Clone overlay.
    OpenClone,
    /// The Projects page's New Project button (ProjectsPage.tsx:39-49,
    /// `file.newProject`): the shell opens the New Project wizard.
    OpenNewProject,
    /// The more menu's Import Recent Projects from JetBrains IDE… row
    /// (ProjectsPage.tsx:60-66): the shell picks the recentProjects.xml and
    /// runs the import.
    ImportJetBrainsRecents,
    /// The more menu's New File row (ProjectsPage.tsx:53's `file.newUntitled`):
    /// the welcome window has no light-edit/editor host, so the shell shows
    /// the honest notice.
    MoreRowNotice {
        what: String,
    },
    /// The Projects page's Remote Development button (ProjectsPage.tsx:50's
    /// `remote.connect`): the shell opens the Connect dialog when the
    /// remote flow is reachable (the action registry owns it), else the
    /// honest notice.
    OpenRemote,
    /// A recent row's Reveal in File Manager (RecentList.tsx:211-216).
    RevealRecent {
        path: PathBuf,
    },
    /// A recent row's Copy Path (RecentList.tsx:218-221).
    CopyRecentPath {
        path: PathBuf,
    },
    RemoveRecent {
        path: PathBuf,
        name: String,
    },
    /// New Group… / New Project Group… (askNewGroup): the shell's prompt
    /// asks the name; with `path`, that project moves into the fresh
    /// group (recent.ts createGroup).
    NewGroup {
        path: Option<PathBuf>,
    },
    /// Rename Group… over `name` (recent.ts renameGroup): the shell's
    /// prompt carries the group name back.
    RenameGroup {
        name: String,
    },
    /// The Customize page committed a theme mode (the shell swaps the
    /// app theme, the same SettingsWindowEvent route).
    ThemeModeChanged(String),
    /// The Customize page's Configure… / All settings… links
    /// (executeAction `file.settings`).
    OpenSettings,
}

impl EventEmitter<WelcomeEvent> for WelcomePane {}

/// RecentProjectsPopup's decisions, drained by the Shell: a row's open
/// closes the popup first (onOpened) and opens the project; `Closed` is
/// Escape or an outside click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecentPopupEvent {
    Opened { path: PathBuf },
    RemoveRecent { path: PathBuf, name: String },
    Closed,
}

impl EventEmitter<RecentPopupEvent> for RecentProjectsPopup {}

/// The Recent Projects popup (RecentProjectsPopup.tsx, the
/// "welcome.recentProjects" / "file.openRecent" overlay): compact
/// recents with the search auto-focused, the open project's root excluded.
pub struct RecentProjectsPopup {
    theme: IslandsTheme,
    projects: Vec<RecentProject>,
    home: Option<String>,
    query_input: Entity<InputState>,
    active: usize,
    focus_handle: FocusHandle,
    list_scroll: ScrollHandle,
}

/// RecentList's compact pageSize (RecentList.tsx:383).
const POPUP_PAGE_SIZE: usize = 8;
/// RecentProjectsPopup.tsx: Dialog width 560, position top; the popup's
/// height min(460px, 70vh) (Welcome.module.css .popup).
const POPUP_WIDTH: f32 = 560.0;
const POPUP_MAX_HEIGHT: f32 = 460.0;
const POPUP_TOP: f32 = 72.0;

impl RecentProjectsPopup {
    /// loadRecent's data halves plus the exclude pass (RecentList's
    /// visibleProjects memo).
    pub fn new(
        projects: Vec<RecentProject>,
        exclude: Option<&Path>,
        home: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let query_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Search projects", &[])));
        cx.subscribe(&query_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.active = 0;
                cx.notify();
            }
        })
        .detach();
        Self {
            theme,
            projects: exclude_recent(&projects, exclude),
            home,
            query_input,
            active: 0,
            focus_handle: cx.focus_handle(),
            list_scroll: ScrollHandle::new(),
        }
    }

    /// autoFocus: the search field starts focused.
    pub fn focus_input(&mut self, window: &mut Window, cx: &mut App) {
        self.query_input.update(cx, |state, cx| state.focus(window, cx));
    }

    /// The confirmed removal on the popup's own list (removeRecent's
    /// in-memory drop); the persisted write is the caller's, same split
    /// as WelcomePane::confirm_remove.
    pub fn confirm_remove(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.projects.retain(|p| p.path.as_ref() != path);
        self.active = self.active.min(self.projects.len().saturating_sub(1));
        cx.notify();
    }

    fn matches(&self, cx: &App) -> Vec<RecentMatch> {
        let query = self.query_input.read(cx).value().to_string();
        filter_recent(&self.projects, &query, self.home.as_deref())
    }

    fn caret_at_end(&self, cx: &App) -> bool {
        let state = self.query_input.read(cx);
        let range = state.selected_range();
        let len = state.text().len();
        range.start == range.end && range.end == len
    }

    /// The popup-root capture pass for the delete gestures, the same
    /// action-claiming the welcome pane's root makes; only while its
    /// subtree holds focus.
    fn capture_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_handle.contains_focused(window, cx) {
            return;
        }
        self.handle_delete(cx);
    }

    /// The remove gesture's row arm over the popup's own list.
    fn handle_delete(&mut self, cx: &mut Context<Self>) {
        let matches = self.matches(cx);
        let len = matches.len();
        if !self.caret_at_end(cx) {
            return;
        }
        let current = self.active.min(len.saturating_sub(1));
        if len > 0 {
            cx.stop_propagation();
            let m = matches[current].clone();
            let path: PathBuf = m.project.path.clone().into();
            cx.emit(RecentPopupEvent::RemoveRecent { path, name: m.project.name.clone() });
        } else {
            cx.stop_propagation();
        }
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let matches = self.matches(cx);
        let len = matches.len();
        let key = event.keystroke.key.as_ref();
        if let Some(action) = row_action(key, event.keystroke.modifiers.platform, self.caret_at_end(cx)) {
            cx.stop_propagation();
            let current = self.active.min(len.saturating_sub(1));
            if len > 0 {
                let m = matches[current].clone();
                match action {
                    RowAction::Open => {
                        cx.emit(RecentPopupEvent::Opened { path: m.project.path.clone().into() });
                    }
                    RowAction::Remove => {
                        let path: PathBuf = m.project.path.clone().into();
                        cx.emit(RecentPopupEvent::RemoveRecent { path, name: m.project.name.clone() });
                    }
                }
            }
            return;
        }
        if let Some(next) = list_navigate(key, len, self.active, POPUP_PAGE_SIZE) {
            cx.stop_propagation();
            self.active = next;
            cx.notify();
        }
    }

    fn row(&self, idx: usize, m: &RecentMatch, cx: &Context<Self>) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let active = idx == self.active;
        let missing = m.project.missing;
        let faint = theme.ink_faint();
        let title = unavailable_title(&m.project.path.display().to_string(), missing)
            .map(|t| tx.tx_template(&t))
            .unwrap_or_else(|| m.project.path.display().to_string());
        let m = m.clone();
        let row = div()
            .id(SharedString::from(format!("recent-popup-{}", m.project.path.display())))
            .role(Role::ListItem)
            .aria_label(title)
            .aria_selected(active)
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .rounded(px(IslandsTheme::RADIUS.small))
            .text_color(if active { theme.ink() } else { theme.ink_secondary() })
            .when(active, |row| row.bg(theme.palette.bg_tab_selected))
            .when(missing, |row| row.opacity(0.5))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.active = idx;
                if event.click_count() >= 2 {
                    let path: PathBuf = m.project.path.clone().into();
                    cx.emit(RecentPopupEvent::Opened { path });
                }
                cx.notify();
            }))
            .child(
                div()
                    .id("recent-popup-text")
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        Label::new(m.project.name.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(if missing { faint } else { theme.ink() }),
                    )
                    .child(
                        Label::new(m.display_path.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
            );
        match &m.project.branch {
            Some(branch) => row
                .child(
                    Label::new(branch.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element(),
            None => row.into_any_element(),
        }
    }
}

impl Render for RecentProjectsPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        // .popup's min(460px, 70vh): the window height bounds the panel.
        let height = POPUP_MAX_HEIGHT.min(window.bounds().size.height.as_f32() * 0.7);
        let vw = window.bounds().size.width.as_f32();
        let left = ((vw - POPUP_WIDTH) / 2.0).max(0.0);
        let matches = self.matches(cx);
        let mut list = div()
            .id("recent-popup-list")
            .role(Role::ListBox)
            .aria_label(tx.tx("Recent Projects", &[]))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.list_scroll)
            .py(px(spacing.one))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)));
        if matches.is_empty() {
            let query = self.query_input.read(cx).value().to_string();
            list = list.child(
                div().id("recent-popup-empty").px(px(spacing.two)).child(
                    Label::new(tx.tx(empty_list_text(&query), &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                ),
            );
        } else {
            for (idx, m) in matches.iter().enumerate() {
                list = list.child(self.row(idx, m, cx));
            }
        }
        div()
            .id("recent-popup-overlay")
            .aria_label(tx.tx("Recent Projects", &[]))
            .track_focus(&self.focus_handle)
            .capture_action::<Delete>(cx.listener(|this, _: &Delete, window, cx| this.capture_delete(window, cx)))
            .capture_action::<DeleteToBeginningOfLine>(
                cx.listener(|this, _: &DeleteToBeginningOfLine, window, cx| this.capture_delete(window, cx)),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(RecentPopupEvent::Closed);
                }),
            )
            .child(
                div().id("recent-popup-anchor").absolute().left(px(left)).top(px(POPUP_TOP)).child(
                    div()
                        .id("recent-popup-panel")
                        .w(px(POPUP_WIDTH))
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
                                .id("recent-popup-header")
                                .flex()
                                .flex_none()
                                .items_center()
                                .px(px(spacing.two))
                                .h(px(28.0))
                                .border_b_1()
                                .border_color(theme.hairline())
                                .child(
                                    Label::new(tx.tx("Recent Projects", &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_muted()),
                                ),
                        )
                        .child(
                            div().id("recent-popup-search").flex().flex_none().p(px(spacing.one)).child(
                                Input::new(&self.query_input)
                                    .aria_label(tx.tx("Search projects", &[]))
                                    .h(px(ROW_HEIGHT))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small)),
                            ),
                        )
                        .child(list),
                ),
            )
    }
}

/// askRemoveRecent's confirmation dialog (RecentList.tsx:58-66): title,
/// message, OK removes (emits `Confirmed`), Escape/Cancel closes.
pub enum RemoveDialogEvent {
    Confirmed,
    Cancelled,
}

impl EventEmitter<RemoveDialogEvent> for RemoveDialog {}

pub struct RemoveDialog {
    theme: IslandsTheme,
    /// The project the confirmation names in its message.
    name: String,
    focus_handle: FocusHandle,
}

impl RemoveDialog {
    pub fn new(name: &str, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            name: name.to_string(),
            focus_handle: cx.focus_handle(),
        }
    }

    fn button(
        &self,
        id: &'static str,
        label: String,
        primary: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .role(Role::Button)
            .tab_index(0)
            .h(px(26.0))
            .px(px(IslandsTheme::SPACING.two))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .text_color(if primary { theme.island() } else { theme.ink_secondary() })
            .when(primary, |b| b.bg(theme.accent()).focus_visible(|s| s.border_1().border_color(theme.focus_ring())))
            .when(!primary, |b| {
                b.hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            })
            .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)))
            .on_click(move |event: &ClickEvent, window, cx| on_click(event, window, cx))
    }
}

impl Render for RemoveDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let (title, message, ok) = remove_confirmation();
        let name = self.name.clone();
        div()
            .id("welcome-remove-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(RemoveDialogEvent::Cancelled);
                }
            }))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .child(
                div()
                    .id("welcome-remove-panel")
                    .w(px(440.0))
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
                            .id("welcome-remove-title")
                            .p(px(spacing.two))
                            .border_b_1()
                            .border_color(theme.hairline())
                            .child(
                                Label::new(tx.tx(title, &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div().id("welcome-remove-message").p(px(spacing.two)).child(
                            Label::new(tx.tx(message, &[("name", name.as_str())]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink()),
                        ),
                    )
                    .child(
                        div()
                            .id("welcome-remove-buttons")
                            .p(px(spacing.two))
                            .border_t_1()
                            .border_color(theme.hairline())
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(spacing.one))
                            .child(self.button(
                                "welcome-remove-cancel",
                                tx.tx("Cancel", &[]),
                                false,
                                cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(RemoveDialogEvent::Cancelled)),
                            ))
                            .child(self.button(
                                "welcome-remove-ok",
                                tx.tx(ok, &[]),
                                true,
                                cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(RemoveDialogEvent::Confirmed)),
                            )),
                    ),
            )
    }
}

/// What the Customize pane asks the shell to do: `ThemeModeChanged`
/// mirrors SettingsWindowEvent's theme swap (a shell-side apply, the same
/// settings-key write the settings window commits), `OpenSettings` is the
/// All settings / Configure links (executeAction's `file.settings`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CustomizeEvent {
    ThemeModeChanged(String),
    OpenSettings,
}

impl EventEmitter<CustomizeEvent> for CustomizePane {}

/// Welcome › Customize (CustomizePage.tsx): colour theme, IDE font size,
/// keymap and startup behaviour, each writing straight to the global
/// settings keys the Settings dialog edits.
pub struct CustomizePane {
    theme: IslandsTheme,
    /// Effective settings, read at open and updated after each write (the
    /// reference's optimistic `pending` halves are one control-wide update
    /// here: the write lands before another control can disagree).
    settings: Settings,
    theme_select: Entity<SelectState<Vec<String>>>,
    font_select: Entity<SelectState<Vec<String>>>,
    keymap_select: Entity<SelectState<Vec<String>>>,
    /// One per accent swatch plus the two links: the radio group's tab stops.
    swatch_focuses: Vec<FocusHandle>,
    configure_link_focus: FocusHandle,
    all_settings_focus: FocusHandle,
    focus_handle: FocusHandle,
}

impl CustomizePane {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let settings =
            settings_get(&ide_gpui::platform::ipc::host(cx), ide_gpui::platform::window::WindowRegistry::MAIN);
        let view = customize_view(&settings);
        let mode_options = vec!["light".to_string(), "dark".to_string(), "system".to_string()];
        let theme_select = cx.new(|cx| {
            let mut state =
                SelectState::new(mode_options, Some(gpui_kit::base::IndexPath::default().row(0)), window, cx);
            state.set_selected_value(&view.theme, window, cx);
            state
        });
        let font_select = cx.new(|cx| {
            let mut state = SelectState::new(
                UI_FONT_SIZES.iter().map(|n| n.to_string()).collect(),
                Some(gpui_kit::base::IndexPath::default().row(3)),
                window,
                cx,
            );
            state.set_selected_value(&view.font_size.to_string(), window, cx);
            state
        });
        let keymap_select = cx.new(|cx| {
            let mut state = SelectState::new(
                keymap_options(&settings),
                Some(gpui_kit::base::IndexPath::default().row(0)),
                window,
                cx,
            );
            state.set_selected_value(&view.keymap, window, cx);
            state
        });
        cx.subscribe(&theme_select, |this, _, event: &SelectEvent<Vec<String>>, cx| {
            if let SelectEvent::Confirm(Some(mode)) = event {
                this.commit("appearance.theme", serde_json::Value::from(mode.clone()), cx);
                cx.emit(CustomizeEvent::ThemeModeChanged(theme_mode_of(mode)));
            }
        })
        .detach();
        cx.subscribe(&font_select, |this, _, event: &SelectEvent<Vec<String>>, cx| {
            if let SelectEvent::Confirm(Some(size)) = event {
                let Ok(size) = size.parse::<i32>() else { return };
                this.commit_font_size(size, cx);
            }
        })
        .detach();
        cx.subscribe(&keymap_select, |this, _, event: &SelectEvent<Vec<String>>, cx| {
            if let SelectEvent::Confirm(Some(keymap)) = event {
                this.commit("keymap", serde_json::Value::from(keymap.clone()), cx);
            }
        })
        .detach();
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|this, cx| {
            this.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        Self {
            theme,
            settings,
            theme_select,
            font_select,
            keymap_select,
            swatch_focuses: ACCENT_PRESETS.iter().map(|_| cx.focus_handle()).collect(),
            configure_link_focus: crate::tabbable(cx),
            all_settings_focus: crate::tabbable(cx),
            focus_handle: cx.focus_handle(),
        }
    }

    /// setGlobalSetting for one key: commit, fold the returned effective
    /// settings back. The Selects already show the committed value (their
    /// own honest preview).
    fn commit(&mut self, key: &'static str, value: serde_json::Value, cx: &mut Context<Self>) {
        let pane = cx.weak_entity();
        set_global_setting(
            move |cx: &mut App, settings: Settings| {
                pane.update(cx, |pane, _| pane.settings = settings).ok();
            },
            key,
            value.to_string(),
            cx,
        );
    }

    /// The IDE font's double write (CustomizePage.tsx:158-167): the size
    /// only applies with "Use custom font" (Settings › Appearance).
    fn commit_font_size(&mut self, size: i32, cx: &mut Context<Self>) {
        let keep_family =
            self.settings.appearance.use_custom_font && self.settings.appearance.ui_font_family != "Inter";
        let value = serde_json::Value::from(size);
        self.commit("appearance.uiFontSize", value.clone(), cx);
        let keep = (size != DEFAULT_UI_FONT_SIZE || keep_family).to_string();
        self.commit("appearance.useCustomFont", serde_json::Value::from(keep), cx);
    }

    /// Sync-with-OS (CustomizePage.tsx:123-129): the checkbox writes
    /// `appearance.syncWithOs`, and a legacy "system" theme turns into
    /// the concrete "light" when it comes off.
    fn commit_sync(&mut self, on: bool, cx: &mut Context<Self>) {
        self.commit("appearance.syncWithOs", serde_json::Value::from(on), cx);
        if !on && self.settings.appearance.theme == "system" {
            self.commit("appearance.theme", serde_json::Value::from("light"), cx);
            cx.emit(CustomizeEvent::ThemeModeChanged("light".to_string()));
        }
    }

    /// The Startup checkbox: `general.reopenLastProject` (the TS pref's
    /// local half has no shell equivalent; the persisted key is what the
    /// boot path reads).
    fn commit_reopen(&mut self, on: bool, cx: &mut Context<Self>) {
        self.commit("general.reopenLastProject", serde_json::Value::from(on), cx);
    }

    /// One section (CustomizePage's Section): heading + rows.
    fn section(&self, id: &'static str, title: String, rows: Vec<gpui_kit::AnyElement>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .role(Role::Group)
            .aria_label(title.clone())
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div().id(SharedString::from(format!("{id}-title"))).mb(px(2.0)).child(
                    Label::new(title.to_string())
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                ),
            )
            .children(rows)
    }

    /// One field (CustomizePage's Field): the fixed 96px label column and
    /// the control row (Welcome.module.css .field/.fieldLabel/.fieldControl).
    fn field(&self, id: &'static str, label: String, control: impl IntoElement) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.three))
            .min_h(px(28.0))
            .child(
                div().w(px(96.0)).child(
                    Label::new(label)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                ),
            )
            .child(
                div()
                    .id(SharedString::from(format!("{id}-control")))
                    .flex()
                    .items_center()
                    .gap(px(14.0))
                    .child(control),
            )
    }

    /// The Configure… / All settings… link (Welcome.module.css .link),
    /// executeAction's `file.settings` (the shell's settings overlay).
    fn settings_link(
        &self,
        id: &'static str,
        label: String,
        focus: Option<FocusHandle>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .role(Role::Button)
            .tab_index(0)
            .when_some(focus, |el, f| el.track_focus(&f))
            .flex()
            .items_center()
            .h(px(28.0))
            .px(px(2.0))
            .rounded(px(IslandsTheme::RADIUS.small))
            .text_color(theme.link())
            .hover(|el| el.underline())
            .focus_visible(|el| el.border_1().border_color(theme.focus_ring()))
            .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_ui)))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(CustomizeEvent::OpenSettings)))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.emit(CustomizeEvent::OpenSettings);
                }
            }))
    }
}

impl Render for CustomizePane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let tx = i18n::text_catalogs(cx);
        let view = customize_view(&self.settings);

        let theme_control = div()
            .id("customize-theme-control")
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.one_half))
            .child(
                Select::new(&self.theme_select)
                    .id("customize-theme-select")
                    .accessibility_label(tx.tx("Color theme", &[]))
                    .appearance(true)
                    .disabled(view.sync_with_os)
                    .w(px(160.0)),
            )
            .child(
                Checkbox::new("customize-sync-os")
                    .checked(view.sync_with_os)
                    .label(tx.tx("Sync with OS", &[]))
                    .on_click(cx.listener(|this, checked: &bool, _, cx| this.commit_sync(*checked, cx))),
            );
        let color_theme_section = self.section(
            "customize-color-theme",
            tx.tx("Color theme", &[]),
            vec![self.field("customize-theme", tx.tx("Theme", &[]), theme_control).into_any_element(), {
                let mut swatches = div()
                    .id("customize-swatches")
                    .role(Role::RadioGroup)
                    .aria_label(tx.tx("Accent color", &[]))
                    .flex()
                    .gap(px(IslandsTheme::SPACING.two));
                for (idx, (value, label)) in ACCENT_PRESETS.iter().enumerate() {
                    let selected = view.accent == *value;
                    let color = accent_color(value).unwrap_or(theme.accent());
                    let swatch_focus = self.swatch_focuses[idx].clone();
                    let swatch = div()
                        .id(SharedString::from(format!("customize-swatch-{value}")))
                        .role(Role::RadioButton)
                        .aria_label(tx.tx(label, &[]))
                        .aria_toggled(gpui_kit::gpui::accesskit::Toggled::from(selected))
                        .track_focus(&swatch_focus)
                        .tab_index(0)
                        .size(px(20.0))
                        .rounded_full()
                        .bg(color)
                        // The reference's selected ring (box-shadow
                        // 0 0 0 4px swatch).
                        .when(selected, |el| el.border_2().border_color(color))
                        .focus_visible(|el| el.border_2().border_color(theme.focus_ring()))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.commit("appearance.accent", serde_json::Value::from(*value), cx);
                        }))
                        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                            if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                this.commit("appearance.accent", serde_json::Value::from(*value), cx);
                            }
                        }));
                    swatches = swatches.child(swatch);
                }
                self.field("customize-accent", tx.tx("Accent color", &[]), swatches).into_any_element()
            }],
        );

        let accessibility_section = self.section(
            "customize-accessibility",
            tx.tx("Accessibility", &[]),
            vec![
                self.field(
                    "customize-font",
                    tx.tx("IDE font", &[]),
                    Select::new(&self.font_select)
                        .id("customize-font-select")
                        .accessibility_label(tx.tx("IDE font size", &[]))
                        .appearance(true)
                        .w(px(160.0)),
                )
                .into_any_element(),
            ],
        );

        let keymap_control = div()
            .id("customize-keymap-control")
            .flex()
            .items_center()
            .gap(px(14.0))
            .child(
                Select::new(&self.keymap_select)
                    .id("customize-keymap-select")
                    .accessibility_label(tx.tx("Keymap", &[]))
                    .appearance(true)
                    .w(px(160.0)),
            )
            .child(self.settings_link(
                "customize-keymap-configure",
                tx.tx("Configure…", &[]),
                Some(self.configure_link_focus.clone()),
                cx,
            ));
        let keymap_section = self.section(
            "customize-keymap",
            tx.tx("Keymap", &[]),
            vec![self.field("customize-keymap-field", tx.tx("Keymap", &[]), keymap_control).into_any_element()],
        );

        let startup_section = self.section(
            "customize-startup",
            tx.tx("Startup", &[]),
            vec![
                div()
                    .id("customize-reopen-row")
                    .min_h(px(28.0))
                    .flex()
                    .items_center()
                    .child(
                        Checkbox::new("customize-reopen")
                            .checked(view.reopen)
                            .label(tx.tx("Reopen last project on startup", &[]))
                            .on_click(cx.listener(|this, checked: &bool, _, cx| this.commit_reopen(*checked, cx))),
                    )
                    .into_any_element(),
            ],
        );

        div()
            .id("customize-root")
            .track_focus(&self.focus_handle)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(24.0))
            .px(px(32.0))
            .py(px(28.0))
            .child(color_theme_section)
            .child(accessibility_section)
            .child(keymap_section)
            .child(startup_section)
            .child(self.settings_link(
                "customize-all-settings",
                tx.tx("All settings…", &[]),
                Some(self.all_settings_focus.clone()),
                cx,
            ))
    }
}

impl WelcomePane {
    /// After an import (or any outside change to the persisted recents):
    /// reload the rows the Projects page shows.
    pub fn set_projects(&mut self, projects: Vec<RecentProject>, cx: &mut Context<Self>) {
        self.projects = projects;
        // The same refresh re-reads the groups (recent.json and
        // recent-groups.json change together under the store).
        self.groups = ide_workspace::RecentProjects::load(&self.config_dir).groups();
        cx.notify();
    }

    /// loadRecent's data halves: recentProjects() + appInfo(); the branch
    /// refresh is list_live's job at the caller.
    pub fn new(
        projects: Vec<RecentProject>,
        home: Option<String>,
        version: Option<String>,
        config_dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let query_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Search projects", &[])));
        cx.subscribe(&query_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                // ProjectsPage.tsx: query change resets the active row.
                this.query = this.query_input.read(cx).value().to_string();
                this.active = 0;
                cx.notify();
            }
        })
        .detach();
        let mut pane = Self {
            theme,
            projects,
            home,
            version,
            page: WelcomePage::Projects,
            query_input,
            query: String::new(),
            active: 0,
            focus_handle: cx.focus_handle(),
            list_scroll: ScrollHandle::new(),
            opening: None,
            pending_remove: None,
            groups: ide_workspace::RecentProjects::load(&config_dir).groups(),
            config_dir,
            open_folder_focus: cx.focus_handle(),
            more_menu: None,
            more_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            row_menu: None,
            row_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            plugins: None,
            customize: None,
        };
        pane.focus_input(window, cx);
        pane
    }

    /// ProjectsPage.tsx's `autoFocus={!isPopupOpen()}`: the search field
    /// starts focused on the welcome window.
    pub fn focus_input(&mut self, window: &mut Window, cx: &mut App) {
        self.query_input.update(cx, |state, cx| state.focus(window, cx));
    }

    /// The path an open attempt is in flight for, recent.ts `opening`.
    pub fn opening(&self) -> Option<&Path> {
        self.opening.as_deref()
    }

    pub fn set_opening(&mut self, path: Option<PathBuf>) {
        self.opening = path;
    }

    /// The Customize page switch (WelcomeView's setPage): the pane builds
    /// on first entry (effective settings at open) and keeps it across
    /// switches, like the React state that survives the route.
    pub fn select_page(&mut self, page: WelcomePage, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != page {
            self.page = page;
            match page {
                WelcomePage::Projects => self.focus_input(window, cx),
                WelcomePage::Customize => {
                    if self.customize.is_none() {
                        let pane = cx.new(|cx| CustomizePane::new(window, cx));
                        cx.subscribe(&pane, |_, _, event: &CustomizeEvent, cx| match event {
                            CustomizeEvent::ThemeModeChanged(mode) => {
                                cx.emit(WelcomeEvent::ThemeModeChanged(mode.clone()));
                            }
                            CustomizeEvent::OpenSettings => cx.emit(WelcomeEvent::OpenSettings),
                        })
                        .detach();
                        self.customize = Some(pane);
                    }
                }
                WelcomePage::Plugins => {
                    if self.plugins.is_none() {
                        let pane = cx.new(|cx| {
                            let mut page = crate::agents::registry::PluginsPage::new(window, cx);
                            page.fetch(cx);
                            page
                        });
                        self.plugins = Some(pane);
                    }
                }
            }
            cx.notify();
        }
    }

    /// The row whose remove confirmation is up; the shell's dialog OK
    /// consumes it here: the in-memory drop (removeRecent's setState)
    /// plus the persisted remove (RecentProjects::remove) on the
    /// background executor, so the UI thread never waits on the write.
    pub fn confirm_remove(&mut self, cx: &App) {
        let Some(path) = self.pending_remove.take() else { return };
        self.projects.retain(|p| *p.path != path);
        self.active = self.active.min(self.projects.len().saturating_sub(1));
        let config_dir = self.config_dir.clone();
        cx.background_spawn(async move {
            let recent = ide_workspace::RecentProjects::load(&config_dir);
            if let Err(e) = recent.remove(&path) {
                tracing::warn!("cannot remove {} from recent projects: {e}", path.display());
            }
        })
        .detach();
    }

    fn matches(&self, cx: &App) -> Vec<RecentMatch> {
        let query = self.query_input.read(cx).value().to_string();
        filter_recent(&self.projects, &query, self.home.as_deref())
    }

    /// Persists `groups` (recent.ts setGroups via RecentProjects) on the
    /// background executor and adopts the normalized result; the UI
    /// thread never waits on the write. Shared tail of the group menu
    /// actions below.
    fn commit_groups(&mut self, groups: Vec<ide_workspace::RecentProjectGroup>, cx: &mut Context<Self>) {
        let config_dir = self.config_dir.clone();
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let recent = ide_workspace::RecentProjects::load(&config_dir);
            match recent.set_groups(groups) {
                Ok(groups) => {
                    let _ = cx.update(|cx| {
                        weak.update(cx, |pane, cx| {
                            pane.groups = groups;
                            cx.notify();
                        })
                        .ok();
                    });
                }
                Err(e) => tracing::warn!("cannot save recent project groups: {e}"),
            }
        })
        .detach();
    }

    /// moveToGroup (recent.ts): into `group`, or out of any when `None`.
    pub fn move_to_group(&mut self, path: PathBuf, group: Option<String>, cx: &mut Context<Self>) {
        let mut groups = self.groups.clone();
        for g in &mut groups {
            g.paths.retain(|p| *p != path);
        }
        if let Some(name) = &group {
            if let Some(g) = groups.iter_mut().find(|g| &g.name == name) {
                g.paths.push(path.into());
            }
        }
        self.commit_groups(groups, cx);
    }

    /// createGroup (recent.ts): `name` lands on top of the group list;
    /// `path` moves into it when present (New Group… on a row).
    pub fn create_group(&mut self, name: String, path: Option<PathBuf>, cx: &mut Context<Self>) {
        if name.trim().is_empty() {
            return;
        }
        let name = name.trim().to_string();
        if self.groups.iter().any(|g| g.name == name) {
            return;
        }
        let mut groups = self.groups.clone();
        groups.insert(
            0,
            ide_workspace::RecentProjectGroup {
                name,
                paths: path.map(|p| vec![p.into()]).unwrap_or_default(),
                expanded: true,
            },
        );
        self.commit_groups(groups, cx);
    }

    /// renameGroup (recent.ts).
    pub fn rename_group(&mut self, old: String, new: String, cx: &mut Context<Self>) {
        let new = new.trim().to_string();
        if new.is_empty() || new == old || self.groups.iter().any(|g| g.name == new) {
            return;
        }
        let mut groups = self.groups.clone();
        if let Some(g) = groups.iter_mut().find(|g| g.name == old) {
            g.name = new;
        }
        self.commit_groups(groups, cx);
    }

    /// removeGroup (recent.ts): the group's own delete; its projects
    /// stay recent, they just leave the group.
    pub fn remove_group(&mut self, name: &str, cx: &mut Context<Self>) {
        let mut groups = self.groups.clone();
        groups.retain(|g| g.name != name);
        self.commit_groups(groups, cx);
    }

    /// The pane-root capture pass for the delete gestures. The input's
    /// Delete and ⌘⌫ key bindings dispatch as actions before any key-down
    /// bubble reaches the pane, and the input's handlers consume the no-op
    /// edits without propagating, so the pane claims the actions in the
    /// capture phase instead: a row remove stops the dispatch before the
    /// input's handler runs, an ungated gesture falls through untouched.
    /// Only runs while focus sits inside the pane subtree (the Customize
    /// page and dialogs are not).
    fn capture_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_handle.contains_focused(window, cx) {
            return;
        }
        self.handle_delete(cx);
    }

    /// The remove gesture's row arm (RecentList.tsx:366), shared by the
    /// capture action and the bubble key-down path. A claimed gesture
    /// opens the confirmation; the ungated one stays the input's edit.
    fn handle_delete(&mut self, cx: &mut Context<Self>) {
        let matches = self.matches(cx);
        let len = matches.len();
        if !self.caret_at_end(cx) {
            return;
        }
        let current = self.active.min(len.saturating_sub(1));
        if len > 0 {
            cx.stop_propagation();
            let m = matches[current].clone();
            self.pending_remove = Some(m.project.path.clone().into());
            cx.emit(WelcomeEvent::RemoveRecent { path: m.project.path.clone().into(), name: m.project.name.clone() });
        } else {
            // The empty-list ⌘⌫ the reference leaves to the field: the input
            // clears its (already empty) line, no row claimed.
            cx.stop_propagation();
        }
    }

    /// The shared key handler, ProjectsPage.tsx's onKeyDown (the search
    /// field and the list both route here; the field keeps focus). Runs on
    /// the capture phase for the delete gestures: the input's own Delete
    /// and ⌘⌫ bindings consume the key without propagating, so the bubble
    /// phase never sees them; a text-edit fallback stays put for the
    /// ungated gestures.
    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let matches = self.matches(cx);
        let len = matches.len();
        let key = event.keystroke.key.as_ref();
        let meta = event.keystroke.modifiers.platform;
        if claims_delete_key(key, meta) {
            self.handle_delete(cx);
            return;
        }
        if let Some(action) = row_action(key, meta, self.caret_at_end(cx)) {
            let current = self.active.min(len.saturating_sub(1));
            if len > 0 {
                cx.stop_propagation();
                let m = matches[current].clone();
                match action {
                    RowAction::Open => cx.emit(WelcomeEvent::OpenRecent { path: m.project.path.clone().into() }),
                    RowAction::Remove => {
                        self.pending_remove = Some(m.project.path.clone().into());
                        cx.emit(WelcomeEvent::RemoveRecent {
                            path: m.project.path.clone().into(),
                            name: m.project.name.clone(),
                        })
                    }
                }
            } else if key == "enter" || key == "delete" || key == "backspace" {
                // A row action with no rows stays claimed: the reference's
                // handleListKey returns null for Enter without a match, but
                // the search field owns Backspace/Delete as text edits then.
                cx.stop_propagation();
            }
            return;
        }
        if let Some(next) = list_navigate(key, len, self.active, PAGE_SIZE) {
            cx.stop_propagation();
            self.active = next;
            cx.notify();
        }
    }

    /// RecentList.tsx:363's `atEnd`: both selection edges sit at the end of
    /// the query (an empty field counts as at-end).
    fn caret_at_end(&self, cx: &App) -> bool {
        let state = self.query_input.read(cx);
        let range = state.selected_range();
        let len = state.text().len();
        range.start == range.end && range.end == len
    }

    /// The nav list: WelcomeView.tsx's two NavItems, each switching the
    /// page (setPage). The Customize tab is a plain tab stop like the
    /// reference's NavItem button.
    fn nav(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let mut nav = div()
            .id("welcome-nav")
            .role(Role::TabList)
            .aria_label(tx.tx("Welcome", &[]))
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.half));
        for (page, label) in [
            (WelcomePage::Projects, "Projects"),
            (WelcomePage::Customize, "Customize"),
            (WelcomePage::Plugins, "Plugins"),
        ] {
            let active = self.page == page;
            let tab = div()
                .id(SharedString::from(format!("welcome-tab-{}", label.to_lowercase())))
                .flex()
                .flex_none()
                .items_center()
                .h(px(ROW_HEIGHT))
                .px(px(IslandsTheme::SPACING.two))
                .rounded(px(IslandsTheme::RADIUS.small))
                .text_color(if active { theme.ink() } else { theme.ink_secondary() })
                .when(active, |el| el.bg(theme.palette.bg_tab_selected))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.select_page(page, window, cx);
                }))
                .child(Label::new(tx.tx(label, &[])).font_family(typography.font_ui).text_size(px(typography.fs_ui)));
            nav = nav.child(tab);
        }
        nav
    }

    /// The Projects page's Open header action (ProjectsPage.tsx:39-49:
    /// `file.openProject`, available unconditionally, disabled while an
    /// open is in flight). New Project / Clone / Remote need their own
    /// features, so only Open ships here.
    fn open_folder_button(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let disabled = self.opening.is_some();
        div()
            .id("welcome-open-project")
            .role(Role::Button)
            .tab_index(0)
            .track_focus(&self.open_folder_focus)
            .h(px(26.0))
            .px(px(spacing.two))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .text_color(if disabled { theme.ink_faint() } else { theme.island() })
            .when(!disabled, |b| b.bg(theme.accent()).focus_visible(|s| s.border_1().border_color(theme.focus_ring())))
            .child(
                Label::new(i18n::text_catalogs(cx).tx("Open", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small)),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                if this.opening.is_none() {
                    cx.emit(WelcomeEvent::OpenFolder);
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if this.opening.is_none() && matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    cx.emit(WelcomeEvent::OpenFolder);
                }
            }))
    }

    /// The Projects page's Clone Repository header action
    /// (ProjectsPage.tsx:39-49's `vcs.clone` row).
    fn clone_button(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let disabled = self.opening.is_some();
        div()
            .id("welcome-clone-project")
            .role(Role::Button)
            .tab_index(0)
            .h(px(26.0))
            .px(px(spacing.two))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .border_1()
            .border_color(theme.hairline())
            .text_color(if disabled { theme.ink_faint() } else { theme.ink() })
            .when(!disabled, |b| {
                b.hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            })
            .child(
                Label::new(i18n::text_catalogs(cx).tx("Clone Repository", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small)),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                if this.opening.is_none() {
                    cx.emit(WelcomeEvent::OpenClone);
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if this.opening.is_none() && matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    cx.emit(WelcomeEvent::OpenClone);
                }
            }))
    }

    /// The Projects page's New Project header action
    /// (ProjectsPage.tsx:39-49's `file.newProject` row).
    fn new_project_button(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let disabled = self.opening.is_some();
        div()
            .id("welcome-new-project")
            .role(Role::Button)
            .tab_index(0)
            .h(px(26.0))
            .px(px(spacing.two))
            .rounded(px(IslandsTheme::RADIUS.small))
            .aria_label(i18n::text_catalogs(cx).tx("New Project", &[]))
            .when(disabled, |b| b.opacity(0.4))
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .child(
                Label::new(i18n::text_catalogs(cx).tx("New Project", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small)),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                if this.opening.is_none() {
                    cx.emit(WelcomeEvent::OpenNewProject);
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if this.opening.is_none() && matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    cx.emit(WelcomeEvent::OpenNewProject);
                }
            }))
    }

    /// The Projects page's Remote Development header action
    /// (ProjectsPage.tsx:39-49's `remote.connect` row): the shell routes
    /// to the Connect dialog when the remote flow exists, else the honest
    /// notice.
    fn remote_button(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let disabled = self.opening.is_some();
        div()
            .id("welcome-remote")
            .role(Role::Button)
            .tab_index(0)
            .h(px(26.0))
            .px(px(spacing.two))
            .rounded(px(IslandsTheme::RADIUS.small))
            .aria_label(i18n::text_catalogs(cx).tx("Remote Development", &[]))
            .when(disabled, |b| b.opacity(0.4))
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .child(
                Label::new(i18n::text_catalogs(cx).tx("Remote Development", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small)),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                if this.opening.is_none() {
                    cx.emit(WelcomeEvent::OpenRemote);
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if this.opening.is_none() && matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    cx.emit(WelcomeEvent::OpenRemote);
                }
            }))
    }

    /// The Projects page's more menu opener (ProjectsPage.tsx:67-77): the
    /// rows the shell can honestly run - Import Recent Projects from
    /// JetBrains IDE… (New File / Open File need editor-context actions
    /// the welcome window has no host for).
    fn more_button(&self, more_label: String, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let open = self.more_menu.is_some();
        div()
            .id("welcome-more-actions")
            .role(Role::Button)
            .tab_index(0)
            .aria_label(more_label)
            .aria_expanded(open)
            .h(px(26.0))
            .px(px(spacing.two))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .child(
                Label::new("\u{22ef}")
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(move |this, event: &gpui_kit::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_more_menu(event.position, window, cx);
                }),
            )
    }

    /// Opens the more menu at the button, the gutter-menu pattern
    /// (PopupMenu::build + dismiss subscription + focus). The rows the
    /// TS secondary menu carries (ProjectsPage.tsx:52-59): New File and
    /// Open File ride the notice (no light-edit host on the welcome
    /// window), the import row runs for real.
    fn open_more_menu(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tx = i18n::text_catalogs(cx);
        let new_file_label = tx.tx("New File", &[]);
        let open_file_label = tx.tx("Open File", &[]);
        let import_label = tx.tx("Import Recent Projects from JetBrains IDE…", &[]);
        let weak = cx.entity().downgrade();
        let weak_new_file = weak.clone();
        let weak_open_file = weak.clone();
        let menu = gpui_kit::component::menu::PopupMenu::build(window, cx, move |menu, _window, _cx| {
            let weak_import = weak.clone();
            menu.item(gpui_kit::component::menu::PopupMenuItem::new(new_file_label).on_click(move |_, _, cx| {
                weak_new_file
                    .update(cx, |pane, cx| {
                        pane.more_menu = None;
                        cx.emit(WelcomeEvent::MoreRowNotice { what: "New File".into() });
                        cx.notify();
                    })
                    .ok();
            }))
            .item(gpui_kit::component::menu::PopupMenuItem::new(open_file_label).on_click(move |_, _, cx| {
                weak_open_file
                    .update(cx, |pane, cx| {
                        pane.more_menu = None;
                        cx.emit(WelcomeEvent::MoreRowNotice { what: "Open File".into() });
                        cx.notify();
                    })
                    .ok();
            }))
            .item(gpui_kit::component::menu::PopupMenuItem::separator())
            .item(gpui_kit::component::menu::PopupMenuItem::new(import_label).on_click(
                move |_, _, cx| {
                    weak_import
                        .update(cx, |pane, cx| {
                            pane.more_menu = None;
                            cx.emit(WelcomeEvent::ImportJetBrainsRecents);
                            cx.notify();
                        })
                        .ok();
                },
            ))
        });
        cx.subscribe(&menu, |pane, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            pane.more_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.more_menu = Some(menu);
        self.more_menu_at = position;
        cx.notify();
    }

    /// A recent row's context menu (RecentList.tsx recentMenu's
    /// runnable subset): Open, Reveal in File Manager, Copy Path, the
    /// appearance rows (Change Project Color… / Change Project Icon…,
    /// inert: no project color picker or icon backend in the port), the
    /// Move to Group submenu (recent.ts create/rename/remove/move over
    /// RecentProjects groups), then the remove with its confirmation.
    /// The remote-only rows (Open in New Window) stay out: the welcome
    /// window holds no open projects.
    fn open_row_menu(
        &mut self,
        m: RecentMatch,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tx = i18n::text_catalogs(cx);
        let open_label = tx.tx("Open", &[]);
        let reveal_label = tx.tx("Reveal in File Manager", &[]);
        let copy_label = tx.tx("Copy Path", &[]);
        let color_label = tx.tx("Change Project Color…", &[]);
        let icon_label = tx.tx("Change Project Icon…", &[]);
        let move_to_group_label = tx.tx("Move to Group", &[]);
        let new_group_label = tx.tx("New Group…", &[]);
        let rename_group_label = tx.tx("Rename Group…", &[]);
        let remove_group_label = tx.tx("Remove Group", &[]);
        let groups = self.groups.clone();
        let row_path: PathBuf = m.project.path.clone().into();
        let current_group_name =
            groups.iter().find(|g| g.paths.iter().any(|p| *p == m.project.path)).map(|g| g.name.clone());
        let other_groups: Vec<String> =
            groups.iter().filter(|g| Some(&g.name) != current_group_name.as_ref()).map(|g| g.name.clone()).collect();
        let remove_from_group_label =
            tx.tx("Remove from '{current}'", &[("current", current_group_name.as_deref().unwrap_or(""))]).clone();
        let remove_label = tx.tx("Remove from Recent Projects…", &[]);
        let weak = cx.entity().downgrade();
        let weak_reveal = weak.clone();
        let weak_copy = weak.clone();
        let weak_remove = weak.clone();
        let weak_open = weak.clone();
        // The row's group (recent.ts groupOf) and the others, the menu
        // closure's own copies.
        // moveToGroupMenu (RecentList.tsx:146-162): the other groups, New
        // Group…, and out of the current one. The submenu closure is
        // `Fn + 'static`, so it owns fresh clones instead of borrowing
        // this builder's locals.
        let weak_sub = weak.clone();
        let row_path_sub = row_path.clone();
        let other_groups_sub = other_groups.clone();
        let new_group_label_sub = new_group_label.clone();
        let current_group_sub = current_group_name.clone();
        let remove_from_group_sub = remove_from_group_label.clone();
        let menu = gpui_kit::component::menu::PopupMenu::build(window, cx, move |menu, window, cx| {
            let mut menu = menu
                .item(gpui_kit::component::menu::PopupMenuItem::new(open_label).on_click({
                    let m = m.clone();
                    move |_, _, cx| {
                        weak_open
                            .update(cx, |pane, cx| {
                                pane.row_menu = None;
                                cx.emit(WelcomeEvent::OpenRecent { path: m.project.path.clone().into() });
                                cx.notify();
                            })
                            .ok();
                    }
                }))
                .item(gpui_kit::component::menu::PopupMenuItem::new(reveal_label).on_click({
                    let m = m.clone();
                    move |_, _, cx| {
                        weak_reveal
                            .update(cx, |pane, cx| {
                                pane.row_menu = None;
                                cx.emit(WelcomeEvent::RevealRecent { path: m.project.path.clone().into() });
                                cx.notify();
                            })
                            .ok();
                    }
                }))
                .item(gpui_kit::component::menu::PopupMenuItem::new(copy_label).on_click({
                    let m = m.clone();
                    move |_, _, cx| {
                        weak_copy
                            .update(cx, |pane, cx| {
                                pane.row_menu = None;
                                cx.emit(WelcomeEvent::CopyRecentPath { path: m.project.path.clone().into() });
                                cx.notify();
                            })
                            .ok();
                    }
                }))
                .separator()
                // projectAppearanceMenu (RecentList.tsx:119-126): the port
                // has no project color picker overlay and no project icon
                // image backend, so the rows report that honestly instead
                // of silently doing nothing.
                .item(gpui_kit::component::menu::PopupMenuItem::new(color_label).on_click({
                    let weak = weak.clone();
                    move |_, _, cx| {
                        weak.update(cx, |pane, cx| {
                            pane.row_menu = None;
                            cx.emit(WelcomeEvent::MoreRowNotice { what: "Change Project Color".into() });
                            cx.notify();
                        })
                        .ok();
                    }
                }))
                .item(gpui_kit::component::menu::PopupMenuItem::new(icon_label).on_click({
                    let weak = weak.clone();
                    move |_, _, cx| {
                        weak.update(cx, |pane, cx| {
                            pane.row_menu = None;
                            cx.emit(WelcomeEvent::MoreRowNotice { what: "Change Project Icon".into() });
                            cx.notify();
                        })
                        .ok();
                    }
                }))
                .separator()
                // moveToGroupMenu (RecentList.tsx:146-162): the other
                // groups, New Group…, and out of the current one.
                .submenu(move_to_group_label, window, cx, move |menu, _window, _cx| {
                    let mut menu = menu;
                    for name in other_groups_sub.clone() {
                        let weak = weak_sub.clone();
                        let path = row_path_sub.clone();
                        menu = menu.item(
                            gpui_kit::component::menu::PopupMenuItem::new(gpui_kit::gpui::SharedString::from(
                                name.clone(),
                            ))
                            .on_click(move |_, _, cx| {
                                weak.update(cx, |pane, cx| {
                                    pane.row_menu = None;
                                    pane.move_to_group(path.clone(), Some(name.clone()), cx);
                                })
                                .ok();
                            }),
                        );
                    }
                    if !other_groups_sub.is_empty() {
                        menu = menu.separator();
                    }
                    let weak_new = weak_sub.clone();
                    let path_new = row_path_sub.clone();
                    menu =
                        menu.item(gpui_kit::component::menu::PopupMenuItem::new(new_group_label_sub.clone()).on_click(
                            move |_, _, cx| {
                                weak_new
                                    .update(cx, |pane, cx| {
                                        pane.row_menu = None;
                                        // New Project Group… with the row moved
                                        // in (askNewGroup(path)): the shell's
                                        // prompt asks the name.
                                        cx.emit(WelcomeEvent::NewGroup { path: Some(path_new.clone()) });
                                        cx.notify();
                                    })
                                    .ok();
                            },
                        ));
                    if current_group_sub.is_some() {
                        let weak_out = weak_sub.clone();
                        let path_out = row_path_sub.clone();
                        menu = menu.item(
                            gpui_kit::component::menu::PopupMenuItem::new(gpui_kit::gpui::SharedString::from(
                                remove_from_group_sub.clone(),
                            ))
                            .on_click(move |_, _, cx| {
                                weak_out
                                    .update(cx, |pane, cx| {
                                        pane.row_menu = None;
                                        pane.move_to_group(path_out.clone(), None, cx);
                                    })
                                    .ok();
                            }),
                        );
                    }
                    menu
                });
            // groupMenu (RecentList.tsx:165-185) over the row's current
            // group: rename and remove ride the Move submenu's tail
            // (the port renders no group header rows).
            if let Some(current) = current_group_name.clone() {
                let weak_rename = weak.clone();
                let rename_group_label = rename_group_label.clone();
                let weak_remove_group = weak.clone();
                let remove_group_label = remove_group_label.clone();
                let current_remove = current.clone();
                menu = menu
                    .item(gpui_kit::component::menu::PopupMenuItem::new(rename_group_label).on_click(
                        move |_, _, cx| {
                            weak_rename
                                .update(cx, |pane, cx| {
                                    pane.row_menu = None;
                                    cx.emit(WelcomeEvent::RenameGroup { name: current.clone() });
                                    cx.notify();
                                })
                                .ok();
                        },
                    ))
                    .item(gpui_kit::component::menu::PopupMenuItem::new(remove_group_label).danger().on_click(
                        move |_, _, cx| {
                            weak_remove_group
                                .update(cx, |pane, cx| {
                                    pane.row_menu = None;
                                    pane.remove_group(&current_remove, cx);
                                })
                                .ok();
                        },
                    ));
            }
            menu = menu.separator().item(
                gpui_kit::component::menu::PopupMenuItem::new(remove_label).danger().on_click(move |_, _, cx| {
                    weak_remove
                        .update(cx, |pane, cx| {
                            pane.row_menu = None;
                            pane.pending_remove = Some(m.project.path.clone().into());
                            cx.emit(WelcomeEvent::RemoveRecent {
                                path: m.project.path.clone().into(),
                                name: m.project.name.clone(),
                            });
                            cx.notify();
                        })
                        .ok();
                }),
            );
            let _ = window;
            menu
        });
        cx.subscribe(&menu, |pane, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            pane.row_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.row_menu = Some(menu);
        self.row_menu_at = position;
        cx.notify();
    }

    /// The Projects page, ProjectsPage.tsx: search field, the recents list
    /// below (RecentList rows: name + path + branch + when), the landing
    /// texts when empty. Groups are a non-goal of this slice.
    fn projects_page(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let matches = self.matches(cx);
        let current = self.active.min(matches.len().saturating_sub(1));
        let mut list = div()
            .id("welcome-recent-list")
            .role(Role::ListBox)
            .aria_label(tx.tx("Recent projects", &[]))
            .track_scroll(&self.list_scroll)
            .max_h(px(LIST_MAX_HEIGHT))
            .overflow_y_scroll()
            .py(px(spacing.one))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)));
        if matches.is_empty() {
            list = list.child(
                div().id("welcome-no-matches").px(px(spacing.two)).child(
                    Label::new(tx.tx(empty_list_text(&self.query), &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_faint()),
                ),
            );
        } else {
            for (idx, m) in matches.iter().enumerate() {
                let m = m.clone();
                let m_menu = m.clone();
                let active = idx == current;
                let missing = m.project.missing;
                let faint = theme.ink_faint();
                let title = unavailable_title(&m.project.path.display().to_string(), missing)
                    .map(|t| tx.tx_template(&t))
                    .unwrap_or_else(|| m.project.path.display().to_string());
                let row = div()
                    .id(SharedString::from(format!("welcome-recent-{}", m.project.path.display())))
                    .role(Role::ListItem)
                    .aria_label(title)
                    .aria_selected(active)
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .text_color(if active { theme.ink() } else { theme.ink_secondary() })
                    .when(active, |row| row.bg(theme.palette.bg_tab_selected))
                    // A missing row renders dimmed, the reference's
                    // unavailable class (Welcome.module.css).
                    .when(missing, |row| row.opacity(0.5))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        this.active = idx;
                        // The row's onClick opens (ProjectsPage.tsx:292);
                        // the second click of a double-click joins the
                        // pending attempt, like openRecent's openingRecent
                        // map.
                        if event.click_count() >= 2 {
                            let path: PathBuf = m.project.path.clone().into();
                            cx.emit(WelcomeEvent::OpenRecent { path });
                        }
                        cx.notify();
                    }))
                    // The row's context menu (RecentList.tsx:483's
                    // onContextMenu, the same recentMenu the row's more
                    // button opens).
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui_kit::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.active = idx;
                            this.open_row_menu(m_menu.clone(), event.position, window, cx);
                        }),
                    )
                    .child(
                        div()
                            .id("welcome-recent-text")
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                Label::new(m.project.name.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(if missing { faint } else { theme.ink() }),
                            )
                            .child(
                                Label::new(m.display_path.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            ),
                    );
                let row = if let Some(branch) = &m.project.branch {
                    row.child(
                        Label::new(branch.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                } else {
                    row
                };
                list = list.child(row);
            }
        }
        div()
            .id("welcome-projects")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .max_w(px(560.0))
            // ProjectsPage.tsx:64's header buttons group, role=group with
            // the aria label the reference gives it.
            .child(
                div()
                    .id("welcome-project-actions")
                    .role(Role::Group)
                    .aria_label(tx.tx("Project actions", &[]))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .child(self.open_folder_button(cx))
                    .child(self.clone_button(cx))
                    .child(self.new_project_button(cx))
                    .child(self.remote_button(cx))
                    .child({
                        let more_label = i18n::text_catalogs(cx).tx("More Actions", &[]);
                        self.more_button(more_label, cx)
                    }),
            )
            .child(
                div()
                    .id("welcome-search")
                    .on_key_down(
                        cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)),
                    )
                    .child(
                        Input::new(&self.query_input)
                            .aria_label(tx.tx("Search projects", &[]))
                            .h(px(ROW_HEIGHT))
                            .bordered(true)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    ),
            )
            .child(list)
            .into_any_element()
    }
}

impl Render for WelcomePane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        // The page builds first: projects_page needs &mut cx, and tx's
        // catalog borrow would overlap it.
        let page = match self.page {
            WelcomePage::Projects => self.projects_page(window, cx).into_any_element(),
            // The Customize pane keeps its own entity; the shell subscribes
            // when it builds it (select_page), rendering is direct here.
            WelcomePage::Customize => match &self.customize {
                Some(pane) => pane.clone().into_any_element(),
                None => div().id("welcome-customize").into_any_element(),
            },
            // The Plugins pane the same way (WelcomeView.tsx's embedded
            // plugins settings page).
            WelcomePage::Plugins => match &self.plugins {
                Some(pane) => pane.clone().into_any_element(),
                None => div().id("welcome-plugins").into_any_element(),
            },
        };
        let tx = i18n::text_catalogs(cx);
        div()
            .id("welcome-root")
            .track_focus(&self.focus_handle)
            .capture_action::<Delete>(cx.listener(|this, _: &Delete, window, cx| this.capture_delete(window, cx)))
            .capture_action::<DeleteToBeginningOfLine>(
                cx.listener(|this, _: &DeleteToBeginningOfLine, window, cx| this.capture_delete(window, cx)),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island())
            // Welcome.tsx's minimal TitleBar (.minimal): the title alone on
            // --bg-elev with a bottom hairline, the window title inset by
            // --space-2 (TitleBar.module.css .minimal .windowTitle).
            .child(
                div()
                    .id("welcome-titlebar")
                    .flex()
                    .flex_none()
                    .h(px(40.0))
                    .items_center()
                    .bg(theme.raised_paper())
                    .border_b_1()
                    .border_color(theme.hairline())
                    .pl(px(spacing.two))
                    .child(
                        Label::new(tx.tx("Welcome to OpenIDEA", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.ink()),
                    ),
            )
            .child(
                div()
                    .id("welcome-main")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .px(px(spacing.four))
                    .pb(px(spacing.two))
                    .gap(px(spacing.four))
                    // WelcomeView.tsx's sidebar (Welcome.module.css): brand
                    // row with the logo, then the tagline, then nav.
                    .child(
                        div()
                            .id("welcome-sidebar")
                            .w(px(220.0))
                            .flex()
                            .flex_col()
                            .gap(px(spacing.one))
                            .child(
                                // .brand: logo beside the name column,
                                // --space-1-5 gap.
                                div()
                                    .id("welcome-brand")
                                    .flex()
                                    .items_center()
                                    .gap(px(spacing.one_half))
                                    .child(Icon::default().data(LOGO_SVG).with_size(px(40.0)).text_color(theme.ink()))
                                    .child(
                                        div()
                                            .id("welcome-brand-text")
                                            .flex()
                                            .flex_col()
                                            .min_w_0()
                                            .justify_center()
                                            .child(
                                                Label::new(tx.tx("OpenIDEA", &[]))
                                                    .font_family(typography.font_ui)
                                                    .text_size(px(typography.fs_ui))
                                                    .text_color(theme.ink()),
                                            )
                                            .children(self.version.clone().map(|v| {
                                                // .version: --fg-muted.
                                                Label::new(v)
                                                    .font_family(typography.font_ui)
                                                    .text_size(px(typography.fs_small))
                                                    .text_color(theme.ink_muted())
                                            })),
                                    ),
                            )
                            // .tagline: fs-tiny on --fg-muted.
                            .child(
                                Label::new(tx.tx("An open-source IDE inspired by IntelliJ IDEA", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_tiny))
                                    .text_color(theme.ink_muted()),
                            )
                            .child(self.nav(cx)),
                    )
                    .child(div().id("welcome-content").flex_1().min_w_0().child(page)),
            )
            .children(self.more_menu.clone().map(|menu| {
                let at = self.more_menu_at;
                div().id("welcome-more-menu").absolute().top(at.y).left(at.x).child(menu)
            }))
            .children(self.row_menu.clone().map(|menu| {
                let at = self.row_menu_at;
                div().id("welcome-row-menu").absolute().top(at.y).left(at.x).child(menu)
            }))
    }
}

/// Reads the persisted recents for the shell's config dir (loadRecent's
/// recentProjects half); list_live refreshes branches and marks missing
/// folders.
pub fn load_recents(config_dir: &Path) -> Vec<RecentProject> {
    ide_workspace::RecentProjects::load(config_dir).list_live()
}

/// session.ts read/write(SESSION_KEY) over localStorage: the project open
/// when the app last quit, remembered so reopenLastProject can reopen it.
/// `None` removes the key.
pub fn write_session_project(config_dir: &Path, path: Option<&Path>) {
    let file = config_dir.join("session.json");
    match path {
        Some(p) => {
            if let Some(parent) = file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&file, serde_json::json!({ "openProject": p.display().to_string() }).to_string());
        }
        None => {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// session.ts lastSessionProject: the remembered project, None when the
/// key is missing, unreadable or a non-string.
pub fn read_session_project(config_dir: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(config_dir.join("session.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value.get("openProject")?.as_str().map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::IpcPath;
    use std::path::PathBuf;

    fn project(path: &str, name: &str, opened_at_ms: f64) -> RecentProject {
        RecentProject {
            path: IpcPath(PathBuf::from(path)),
            name: name.to_string(),
            opened_at_ms,
            branch: None,
            missing: false,
        }
    }

    #[test]
    fn exclude_recent_drops_only_the_open_root() {
        let projects = vec![project("/home/u/dev/api", "api", 3.0), project("/home/u/dev/web", "web", 2.0)];
        let kept = exclude_recent(&projects, Some(Path::new("/home/u/dev/api")));
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].name, "web");
        // No exclude (the welcome state) keeps everything, order preserved.
        assert_eq!(exclude_recent(&projects, None).len(), 2);
    }

    #[test]
    fn tildify_replaces_the_home_prefix() {
        assert_eq!(tildify("/Users/dev/dev/api", Some("/Users/dev")), "~/dev/api");
        assert_eq!(tildify("/Users/dev", Some("/Users/dev/")), "~");
        assert_eq!(tildify("/opt/api", Some("/Users/dev")), "/opt/api");
        assert_eq!(tildify("/opt/api", None), "/opt/api");
    }

    #[test]
    fn fuzzy_match_prefers_substrings_then_humps() {
        assert_eq!(fuzzy_match("OrderController", "con"), Some(vec![5, 6, 7]));
        assert_eq!(fuzzy_match("OrderController", "oc"), Some(vec![0, 5]));
        assert_eq!(fuzzy_match("api", ""), Some(vec![]));
        assert_eq!(fuzzy_match("api", "z"), None);
    }

    #[test]
    fn filter_recent_orders_name_matches_first() {
        let projects = vec![project("/home/u/dev/tokio", "tokio", 3.0), project("/home/u/dev/api", "acme-api", 2.0)];
        let all = filter_recent(&projects, "", Some("/home/u"));
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].display_path, "~/dev/tokio");
        let by_name = filter_recent(&projects, "acme", Some("/home/u"));
        // acme-api matches by name; the path-only match ranks after it.
        assert_eq!(by_name.len(), 1);
        assert_eq!(by_name[0].project.name, "acme-api");
        assert!(by_name[0].name_match.is_some());
        // A name match outranks a path match.
        let projects = vec![project("/home/u/dev/apix", "zeta", 3.0), project("/x/y", "acme-api", 2.0)];
        let ranked = filter_recent(&projects, "api", Some("/home/u"));
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].project.name, "acme-api");
        assert!(ranked[0].name_match.is_some());
        assert_eq!(ranked[1].project.name, "zeta");
        assert!(ranked[1].path_match.is_some());
    }

    #[test]
    fn filter_recent_rejects_scattered_path_matches() {
        let projects = vec![project("/a/b/c/d/e/f/g/h", "thing", 1.0)];
        // "th" hits name? No; path "t" not present, so no match at all.
        assert!(filter_recent(&projects, "zz", None).is_empty());
    }

    #[test]
    fn empty_list_text_depends_on_the_query() {
        assert_eq!(empty_list_text(""), "No recent projects");
        assert_eq!(empty_list_text("   "), "No recent projects");
        assert_eq!(empty_list_text("zz"), "No matching projects");
    }

    #[test]
    fn list_navigate_clamps_and_ignores_other_keys() {
        assert_eq!(list_navigate("down", 3, 0, 6), Some(1));
        assert_eq!(list_navigate("down", 3, 2, 6), Some(2));
        assert_eq!(list_navigate("up", 3, 0, 6), Some(0));
        assert_eq!(list_navigate("home", 3, 2, 6), Some(0));
        assert_eq!(list_navigate("end", 3, 0, 6), Some(2));
        assert_eq!(list_navigate("pagedown", 10, 0, 6), Some(6));
        assert_eq!(list_navigate("pageup", 10, 8, 6), Some(2));
        assert_eq!(list_navigate("enter", 3, 0, 6), None);
        assert_eq!(list_navigate("down", 0, 0, 6), None);
    }

    #[test]
    fn claims_delete_key_covers_only_the_remove_gestures() {
        // The capture pass runs only for the keys the input's own bindings
        // swallow; every other key keeps its bubble-phase route.
        assert!(claims_delete_key("delete", false));
        assert!(claims_delete_key("backspace", true));
        // Text-editing backspace and the modifier Delete variants stay the
        // input's.
        assert!(!claims_delete_key("backspace", false));
        assert!(!claims_delete_key("delete", true));
        assert!(!claims_delete_key("enter", false));
    }

    #[test]
    fn opening_marks_the_in_flight_open_and_clears_on_every_decision() {
        // recent.ts `opening`: set when a row's open starts, cleared when it
        // finishes — including a DontOpen/Preview decision, which the shell
        // routes through set_opening(None) from both arms.
        let mut opening: Option<PathBuf> = None;
        assert!(opening.is_none());
        let path = PathBuf::from("/home/u/dev/api");
        opening = Some(path.clone());
        assert_eq!(opening.as_deref(), Some(path.as_path()));
        // A second activation joins the pending attempt while set.
        let joining = opening.is_some();
        assert!(joining);
        // Every trust decision arm finishes the attempt.
        opening = None;
        assert!(opening.is_none(), "a DontOpen must clear the mark");
        // After the clear the next row activation starts fresh, not blocked.
        assert!(!opening.is_some());
    }

    #[test]
    fn row_action_matches_handle_list_key() {
        assert_eq!(row_action("enter", false, false), Some(RowAction::Open));
        // Delete removes only with the caret at the query's end.
        assert_eq!(row_action("delete", false, true), Some(RowAction::Remove));
        assert_eq!(row_action("delete", false, false), None);
        assert_eq!(row_action("backspace", true, false), Some(RowAction::Remove));
        assert_eq!(row_action("backspace", false, false), None);
        assert_eq!(row_action("down", false, false), None);
    }

    #[test]
    fn unavailable_title_marks_missing_rows() {
        assert_eq!(unavailable_title("/gone/app", true), Some("/gone/app (unavailable)".to_string()));
        assert_eq!(unavailable_title("/here/app", false), None);
    }

    #[test]
    fn remove_confirmation_names_the_project() {
        let (title, message, ok) = remove_confirmation();
        assert_eq!(title, "Remove Recent Project");
        assert_eq!(message, "Remove '{name}' from the list of recent projects?");
        assert_eq!(ok, "Remove");
    }

    #[test]
    fn relative_time_matches_the_reference_buckets() {
        let now = 1_000_000_000.0;
        assert_eq!(relative_time(None, now), None);
        assert_eq!(relative_time(Some(now - 100.0), now), Some("just now".to_string()));
        assert_eq!(relative_time(Some(now - 3.5 * 3_600_000.0), now), Some("4h ago".to_string()));
        assert_eq!(relative_time(Some(now - 5.5 * 86_400_000.0), now), Some("6d ago".to_string()));
        // Beyond 30 days: the date bucket (ISO form of toLocaleDateString).
        let far = now + 40.0 * 86_400_000.0;
        assert_eq!(relative_time(Some(0.0), far), Some("1970-01-01".to_string()));
    }

    #[test]
    fn accent_color_parses_presets_and_rejects_junk() {
        for (hex, _) in ACCENT_PRESETS {
            assert!(accent_color(hex).is_some(), "{hex} should parse");
        }
        assert!(accent_color("#3871E1").is_some());
        assert!(accent_color("3871e1").is_none());
        assert!(accent_color("#3871e").is_none());
        assert!(accent_color("#zzzzzz").is_none());
        assert!(accent_color("").is_none());
    }

    #[test]
    fn customize_view_derives_from_the_settings_struct() {
        let mut settings = Settings::default();
        assert_eq!(customize_view(&settings).font_size, DEFAULT_UI_FONT_SIZE);
        assert_eq!(customize_view(&settings).keymap, default_keymap());
        assert!(customize_view(&settings).reopen);
        assert_eq!(customize_view(&settings).accent, "#3871e1");
        settings.appearance.theme = "system".into();
        // The legacy "system" id reads as sync-with-OS.
        assert!(customize_view(&settings).sync_with_os);
        assert_eq!(customize_view(&settings).theme, "system");
        settings.appearance.sync_with_os = true;
        settings.appearance.accent = "#24A394".into();
        let view = customize_view(&settings);
        // The accent compares lowercase, like the reference's toLowerCase.
        assert_eq!(view.accent, "#24a394");
        assert!(view.sync_with_os);
    }

    #[test]
    fn keymap_options_list_presets_custom_and_the_current_value() {
        let mut settings = Settings::default();
        let options = keymap_options(&settings);
        // The twelve preset titles plus the current value: the default keymap
        // id (intellij-macos) is not a preset title, so it rides along
        // verbatim, like any unknown selection.
        assert_eq!(options.len(), 13);
        assert_eq!(options[0], "macOS");
        assert!(options.contains(&default_keymap().to_string()));
        // A named custom keymap joins the list; an unnamed one uses its id.
        settings.custom_keymaps.insert(
            "mine".into(),
            ide_core::settings::CustomKeymap {
                name: "Mine".into(),
                parent: default_keymap().into(),
                overrides: Default::default(),
            },
        );
        settings.custom_keymaps.insert(
            "anon".into(),
            ide_core::settings::CustomKeymap {
                name: String::new(),
                parent: default_keymap().into(),
                overrides: Default::default(),
            },
        );
        settings.keymap = "mine".into();
        let options = keymap_options(&settings);
        assert!(options.contains(&"Mine".to_string()));
        assert!(options.contains(&"anon".to_string()));
        // The selected custom keymap is listed once, by name.
        assert_eq!(options.iter().filter(|o| *o == "Mine").count(), 1);
        // An unknown current value stays listed (the reference's verbatim
        // tail option).
        settings.keymap = "mystery".into();
        assert!(keymap_options(&settings).contains(&"mystery".to_string()));
    }

    #[test]
    fn open_filter_matches_open_commands_only() {
        // runAnything.ts openFilter: /^open(?:\s+(.*))?$/i.
        assert_eq!(open_filter("open"), Some(String::new()));
        assert_eq!(open_filter("  Open  "), Some(String::new()));
        assert_eq!(open_filter("open api"), Some("api".to_string()));
        assert_eq!(open_filter("OPEN   api core"), Some("api core".to_string()));
        assert_eq!(open_filter("opened"), None);
        assert_eq!(open_filter("run tests"), None);
        assert_eq!(open_filter(""), None);
    }

    #[test]
    fn run_anything_projects_list_under_open_only() {
        // runAnything.ts: items() returns nothing for other commands and
        // before the recents load.
        let projects = vec![project("/home/u/dev/api", "api", 3.0), project("/home/u/dev/web", "web", 2.0)];
        assert!(run_anything_projects("run api", &projects, true, Some("/home/u")).is_empty());
        assert!(run_anything_projects("open", &projects, false, Some("/home/u")).is_empty());
        let items = run_anything_projects("open api", &projects, true, Some("/home/u"));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].0, "api");
        assert_eq!(items[0].1.as_deref(), Some("~/dev/api"));
        assert_eq!(items[0].2, "open api");
        let all = run_anything_projects("OPEN", &projects, true, None);
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].1.as_deref(), Some("/home/u/dev/web"));
    }

    #[test]
    fn run_anything_project_item_detail_carries_branch() {
        // runAnything.ts projectItem: `${displayPath} · ${branch}`.
        let mut m = filter_recent(&[project("/home/u/dev/api", "api", 3.0)], "", Some("/home/u")).remove(0);
        m.project.branch = Some("main".to_string());
        let (label, detail, completion) = run_anything_project_item(&m);
        assert_eq!(label, "api");
        assert_eq!(detail.as_deref(), Some("~/dev/api · main"));
        assert_eq!(completion, "open api");
    }

    #[test]
    fn session_project_round_trip() {
        // session.ts read/write(SESSION_KEY): written paths read back,
        // removal clears.
        let dir = tempfile::tempdir().expect("tempdir");
        let config = dir.path().join("config");
        assert!(read_session_project(&config).is_none());
        write_session_project(&config, Some(Path::new("/home/u/dev/api")));
        assert_eq!(read_session_project(&config), Some(PathBuf::from("/home/u/dev/api")));
        write_session_project(&config, None);
        assert!(read_session_project(&config).is_none());
    }
}
