//! Scratch Files (scratch/index.ts, ⇧⌘N): throwaway files in any language,
//! stored in the host's `<data>/scratches` and opened as normal documents.
//! "New Scratch File…" opens a language chooser overlay; "New Scratch
//! Buffer" cycles five plain-text buffers. No virtual backend doc: TS also
//! creates real files through fs commands (scratches.ts createScratch), so
//! the editor's ordinary save path covers everything.

use crate::theme::IslandsTheme;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{MouseButton, MouseDownEvent, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent,
    ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::fs::{fs_create_file, fs_create_file_bytes, fs_read_dir, fs_scratches_dir};
use ide_language::LanguageConfig;
use std::path::PathBuf;

/// IDEA's ide.scratch.buffers registry default (scratches.ts SCRATCH_BUFFERS).
pub const SCRATCH_BUFFERS: usize = 5;
/// store.ts MAX_RECENT.
pub const MAX_RECENT: usize = 5;
/// The popup's width, ScratchChooser.module.css:3 min(560px, …).
const PANEL_WIDTH: f32 = 560.0;
/// The list's max height, ScratchChooser.module.css:52-53.
const LIST_MAX_HEIGHT: f32 = 400.0;
const ROW_HEIGHT: f32 = 24.0;
const INPUT_HEIGHT: f32 = 26.0;

/// One choosable language, model.ts ScratchLanguage (the fields the
/// chooser and file creation need).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScratchLanguage {
    pub id: String,
    pub name: String,
    /// Extension (no dot) new scratch files of this language get.
    pub ext: String,
    pub first_line: Option<String>,
    /// Initial content; `$END$` marks the caret.
    pub template: Option<String>,
}

/// model.ts scratchLanguages: languages with an extension, sorted by name.
pub fn scratch_languages(langs: &[LanguageConfig]) -> Vec<ScratchLanguage> {
    let mut out: Vec<ScratchLanguage> = langs
        .iter()
        .filter_map(|l| {
            let ext = l.extensions.first()?.trim().trim_start_matches('.').to_string();
            if ext.is_empty() {
                return None;
            }
            Some(ScratchLanguage {
                id: l.id.0.clone(),
                name: l.name.clone(),
                ext,
                first_line: l.first_line.clone(),
                template: l.scratch_template.clone(),
            })
        })
        .collect();
    out.sort_by_key(|l| l.name.to_lowercase());
    out
}

/// model.ts scratchFileName: `scratch.<ext>`, then `scratch_1.<ext>`, …
pub fn scratch_file_name(existing: &[String], ext: &str) -> String {
    let taken: std::collections::HashSet<String> = existing.iter().map(|n| n.to_lowercase()).collect();
    let suffix = if ext.is_empty() { String::new() } else { format!(".{ext}") };
    let base = format!("scratch{suffix}");
    if !taken.contains(&base.to_lowercase()) {
        return base;
    }
    for i in 1.. {
        let name = format!("scratch_{i}{suffix}");
        if !taken.contains(&name.to_lowercase()) {
            return name;
        }
    }
    unreachable!()
}

/// model.ts scratchContent: template text with every `$END$` removed and
/// the caret at the first one (0-based line, UTF-16 column; templates are
/// ASCII, chars == UTF-16 units).
pub fn scratch_content(template: Option<&str>) -> (String, Option<(u32, u32)>) {
    const CARET: &str = "$END$";
    let Some(template) = template else { return (String::new(), None) };
    let at = match template.find(CARET) {
        Some(at) => at,
        None => return (template.to_string(), None),
    };
    let before = &template[..at];
    let text = format!("{before}{}", template[at + CARET.len()..].replace(CARET, ""));
    let (line, col) = before
        .rsplit_once('\n')
        .map(|(_, last)| (before.matches('\n').count() as u32, last.chars().count() as u32))
        .unwrap_or((0, before.chars().count() as u32));
    (text, Some((line, col)))
}

/// scratches.ts newScratchBuffer's advance: 1..=5, wrapping, synchronous so
/// overlapping invocations differ.
pub fn next_buffer(current: usize) -> usize {
    (current % SCRATCH_BUFFERS) + 1
}

pub fn buffer_name(current: usize) -> String {
    format!("buffer{current}.txt")
}

/// One chooser row. The divider between recent and the rest is
/// ScratchChooser.tsx's null row; no highlight positions (the shell has no
/// fuzzy matcher yet, so filtering is prefix then substring — a documented
/// simplification of chooserRows).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Divider,
    Language(ScratchLanguage),
}

/// model.ts chooserRows, prefix/substring form: empty filter = recent first
/// (most recent first) then a divider then the rest; a filter = name
/// prefixes, then name substrings, then ext/id prefixes.
pub fn chooser_rows(langs: &[ScratchLanguage], recent: &[String], filter: &str) -> Vec<Row> {
    let q = filter.trim().to_lowercase();
    if q.is_empty() {
        let by_id: std::collections::HashMap<&str, &ScratchLanguage> =
            langs.iter().map(|l| (l.id.as_str(), l)).collect();
        let mut seen: std::collections::HashSet<&str> = Default::default();
        let mut rows: Vec<Row> = recent
            .iter()
            .filter_map(|id| by_id.get(id.as_str()).copied())
            .map(|l| {
                seen.insert(l.id.as_str());
                Row::Language(l.clone())
            })
            .collect();
        let rest: Vec<Row> =
            langs.iter().filter(|l| !seen.contains(l.id.as_str())).map(|l| Row::Language(l.clone())).collect();
        if !rows.is_empty() && !rest.is_empty() {
            rows.push(Row::Divider);
        }
        rows.extend(rest);
        return rows;
    }
    let mut prefix = Vec::new();
    let mut substr = Vec::new();
    let mut ext = Vec::new();
    for lang in langs {
        let name = lang.name.to_lowercase();
        if name.starts_with(&q) {
            prefix.push(Row::Language(lang.clone()));
        } else if name.contains(&q) {
            substr.push(Row::Language(lang.clone()));
        } else if lang.ext.to_lowercase().starts_with(&q) || lang.id.to_lowercase().starts_with(&q) {
            ext.push(Row::Language(lang.clone()));
        }
    }
    prefix.extend(substr);
    prefix.extend(ext);
    prefix
}

/// store.ts pushRecent.
pub fn push_recent(recent: &[String], id: &str) -> Vec<String> {
    let mut out = vec![id.to_string()];
    out.extend(recent.iter().filter(|r| r.as_str() != id).cloned());
    out.truncate(MAX_RECENT);
    out
}

/// The chooser's decision, drained by the Shell.
#[derive(Clone)]
pub enum ScratchEvent {
    /// A language row's pick: create `scratch[_n].<ext>` from the template
    /// and open it.
    Accepted { language: ScratchLanguage },
    /// Esc or an outside click: no file.
    Closed,
}

impl EventEmitter<ScratchEvent> for ScratchChooserOverlay {}

/// The New Scratch File popup (ScratchChooser.tsx): searchable languages,
/// recent first.
pub struct ScratchChooserOverlay {
    theme: IslandsTheme,
    languages: Vec<ScratchLanguage>,
    /// The shell's recent-language ids (the port keeps them in memory; TS
    /// persists to browser localStorage, which the shell lacks).
    recent: Vec<String>,
    filter_input: Entity<InputState>,
    rows: Vec<Row>,
    selected: i64,
    focus_handle: FocusHandle,
    list_scroll: ScrollHandle,
}

impl ScratchChooserOverlay {
    pub fn new(
        languages: Vec<ScratchLanguage>,
        recent: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let filter_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Select a language", &[])));
        cx.subscribe(&filter_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                // ScratchChooser.tsx's filter state resets the active row.
                this.selected = -1;
                this.rebuild_rows(cx);
            }
        })
        .detach();
        let mut overlay = Self {
            theme,
            languages,
            recent,
            filter_input,
            rows: Vec::new(),
            selected: -1,
            focus_handle: cx.focus_handle(),
            list_scroll: ScrollHandle::new(),
        };
        overlay.rebuild_rows(cx);
        overlay
    }

    /// The ids the shell reads back when a pick lands (rememberLanguage).
    pub fn recent(&self) -> &[String] {
        &self.recent
    }

    /// Focuses the filter on open, the popup's autofocus input.
    pub fn focus_input(&mut self, window: &mut Window, cx: &mut App) {
        self.filter_input.update(cx, |state, cx| state.focus(window, cx));
    }

    fn typed(&self, cx: &App) -> String {
        self.filter_input.read(cx).value().to_string()
    }

    fn rebuild_rows(&mut self, cx: &App) {
        self.rows = chooser_rows(&self.languages, &self.recent, self.typed(cx).trim());
        if self.selected >= self.rows.len() as i64 {
            self.selected = -1;
        }
    }

    /// First language row (a divider can sit at the top only when recent is
    /// empty, which never has one).
    fn first_language(&self) -> Option<usize> {
        self.rows.iter().position(|r| matches!(r, Row::Language(_)))
    }

    fn accept(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let row = self
            .rows
            .get(self.selected.max(0) as usize)
            .filter(|_| self.selected >= 0)
            .cloned()
            .or_else(|| self.first_language().map(|i| self.rows[i].clone()));
        if let Some(Row::Language(language)) = row {
            self.recent = push_recent(&self.recent, &language.id);
            cx.emit(ScratchEvent::Accepted { language });
        } else {
            cx.emit(ScratchEvent::Closed);
        }
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let len = self.rows.len() as i64;
        match event.keystroke.key.as_ref() {
            "escape" => {
                cx.stop_propagation();
                cx.emit(ScratchEvent::Closed);
            }
            "enter" => {
                cx.stop_propagation();
                self.accept(window, cx);
            }
            "up" => {
                cx.stop_propagation();
                if len == 0 {
                    return;
                }
                let current = if self.selected < 0 { self.first_language().unwrap_or(0) as i64 } else { self.selected };
                self.selected = (current - 1 + len) % len;
                cx.notify();
            }
            "down" => {
                cx.stop_propagation();
                if len == 0 {
                    return;
                }
                let current =
                    if self.selected < 0 { self.first_language().unwrap_or(0) as i64 - 1 } else { self.selected };
                self.selected = (current + 1) % len;
                cx.notify();
            }
            _ => {}
        }
    }

    fn row(&self, idx: usize, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let active = self.selected == idx as i64;
        match &self.rows[idx] {
            Row::Divider => div()
                .id(SharedString::from(format!("scratch-divider-{idx}")))
                .h(px(1.0))
                .mx(px(spacing.two))
                .my(px(spacing.half))
                .border_t_1()
                .border_color(theme.hairline())
                .into_any_element(),
            Row::Language(lang) => div()
                .id(SharedString::from(format!("scratch-row-{}", lang.id)))
                .role(Role::Button)
                .tab_index(0)
                .aria_label(lang.name.clone())
                .h(px(ROW_HEIGHT))
                .flex()
                .items_center()
                .px(px(spacing.two))
                .rounded(px(IslandsTheme::RADIUS.small))
                .when(active, |row| row.bg(theme.palette.bg_tab_selected))
                .text_color(if active { theme.ink() } else { theme.ink_secondary() })
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.selected = idx as i64;
                    this.accept(window, cx);
                }))
                .child(Label::new(lang.name.clone()).font_family(typography.font_ui).text_size(px(typography.fs_small)))
                .into_any_element(),
        }
    }

    fn panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let input = self.filter_input.clone();
        div()
            .id("scratch-panel")
            .w(px(PANEL_WIDTH))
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
                    .id("scratch-header")
                    .h(px(INPUT_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(spacing.one_half))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(input),
            )
            .child(
                div()
                    .id("scratch-list")
                    .max_h(px(LIST_MAX_HEIGHT))
                    .overflow_y_scroll()
                    .track_scroll(&self.list_scroll)
                    .py(px(spacing.one_half))
                    .when(self.rows.is_empty(), |list| {
                        list.child(
                            div().id("scratch-empty").px(px(spacing.two)).child(
                                Label::new(tx.tx("No languages match", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            ),
                        )
                    })
                    .children(self.rows.iter().enumerate().map(|(idx, _)| self.row(idx, cx))),
            )
    }
}

impl Render for ScratchChooserOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let bounds = window.bounds();
        let vw = bounds.size.width.as_f32();
        let pos = px((vw - PANEL_WIDTH) / 2.0);
        div()
            .id("scratch-overlay")
            .aria_label(i18n::text_catalogs(cx).tx("New Scratch File…", &[]))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(ScratchEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(div().id("scratch-anchor").absolute().left(pos).top(px(72.0)).child(self.panel(cx)))
    }
}

/// Creates `scratch[_n].<ext>` in the host's scratches dir and returns its
/// path plus the template's caret (scratches.ts createScratch without the
/// chooser). The file watcher covers the project only, so TS also emits a
/// local fsChanged; the shell has no project-view scratches root yet, so
/// nothing needs the notification today.
pub async fn create_scratch(
    host: &std::sync::Arc<ide_host::Host>,
    language: &ScratchLanguage,
) -> ide_core::IdeResult<(PathBuf, Option<(u32, u32)>)> {
    let scratch_host = host.clone();
    let dir: PathBuf = host.blocking(move || fs_scratches_dir(&scratch_host).map(PathBuf::from)).await?;
    let ext = language.ext.clone();
    let names = fs_read_dir(host, WindowRegistry::MAIN, dir.clone())
        .await
        .map(|entries| entries.into_iter().map(|e| e.name).collect::<Vec<String>>());
    let name = names.map(|names| scratch_file_name(&names, &ext)).unwrap_or_else(|_| format!("scratch.{ext}"));
    let path = dir.join(&name);
    let (text, caret) = scratch_content(language.template.as_deref());
    if text.is_empty() {
        let create_host = host.clone();
        let create_path = path.clone();
        host.blocking(move || fs_create_file(&create_host, WindowRegistry::MAIN, create_path)).await?;
    } else {
        fs_create_file_bytes(host, WindowRegistry::MAIN, path.clone(), ide_core::IpcBytes(text.into_bytes())).await?;
    }
    Ok((path, caret))
}

/// Creates or reuses the next plain-text buffer (scratches.ts
/// newScratchBuffer) and returns its path.
pub async fn create_buffer(host: &std::sync::Arc<ide_host::Host>, current: usize) -> ide_core::IdeResult<PathBuf> {
    let next = next_buffer(current);
    let name = buffer_name(next);
    let scratch_host = host.clone();
    let dir: PathBuf = host.blocking(move || fs_scratches_dir(&scratch_host).map(PathBuf::from)).await?;
    let lower = name.to_lowercase();
    let dir_for_read = dir.clone();
    let existing = fs_read_dir(host, WindowRegistry::MAIN, dir_for_read)
        .await
        .map(|entries| entries.into_iter().map(|e| e.name).find(|n| n.to_lowercase() == lower).map(|n| dir.join(n)))
        .unwrap_or_default();
    let path = existing.unwrap_or_else(|| dir.join(&name));
    if !path.exists() {
        let create_host = host.clone();
        let create_path = path.clone();
        host.blocking(move || fs_create_file(&create_host, WindowRegistry::MAIN, create_path)).await?;
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lang(id: &str, name: &str, ext: &str) -> ScratchLanguage {
        ScratchLanguage { id: id.into(), name: name.into(), ext: ext.into(), first_line: None, template: None }
    }

    #[test]
    fn file_name_is_scratch_then_numbered() {
        assert_eq!(scratch_file_name(&[], "rs"), "scratch.rs");
        assert_eq!(scratch_file_name(&["scratch.rs".to_string()], "rs"), "scratch_1.rs");
        assert_eq!(scratch_file_name(&["scratch.rs".to_string(), "SCRATCH_1.rs".to_string()], "rs"), "scratch_2.rs");
        assert_eq!(scratch_file_name(&["scratch".to_string()], ""), "scratch_1");
    }

    #[test]
    fn languages_filter_and_sort_by_name() {
        let cfg = |id: &str, name: &str, extensions: &[&str]| LanguageConfig {
            id: ide_core::LanguageId(id.to_string()),
            name: name.to_string(),
            extensions: extensions.iter().map(|s| s.to_string()).collect(),
            ..serde_json::from_str(r#"{"id":"x","name":"x"}"#).unwrap()
        };
        let langs = scratch_languages(&[cfg("rust", "Rust", &["rs"]), cfg("text", "Text", &[])]);
        assert_eq!(langs.len(), 1);
        assert_eq!(langs[0].id, "rust");
        assert_eq!(langs[0].ext, "rs");
    }

    #[test]
    fn content_splits_template_at_first_caret() {
        assert_eq!(scratch_content(None), (String::new(), None));
        assert_eq!(scratch_content(Some("plain")), ("plain".to_string(), None));
        assert_eq!(scratch_content(Some("line1\n$END$\nline2")), ("line1\n\nline2".to_string(), Some((1, 0))));
        assert_eq!(scratch_content(Some("ab$END$$END$")), ("ab".to_string(), Some((0, 2))));
    }

    #[test]
    fn buffers_cycle_one_to_five() {
        assert_eq!(next_buffer(0), 1);
        assert_eq!(next_buffer(3), 4);
        assert_eq!(next_buffer(5), 1);
        assert_eq!(buffer_name(2), "buffer2.txt");
    }

    #[test]
    fn rows_are_recent_first_with_divider_then_filter_prefixes() {
        let langs = vec![lang("rust", "Rust", "rs"), lang("json", "JSON", "json")];
        let rows = chooser_rows(&langs, &["json".into()], "");
        assert_eq!(
            rows,
            vec![Row::Language(lang("json", "JSON", "json")), Row::Divider, Row::Language(lang("rust", "Rust", "rs")),]
        );
        let rows = chooser_rows(&langs, &[], "js");
        assert_eq!(rows, vec![Row::Language(lang("json", "JSON", "json"))]);
        let rows = chooser_rows(&langs, &[], "zzz");
        assert!(rows.is_empty());
    }

    #[test]
    fn recent_pushes_front_and_caps() {
        assert_eq!(push_recent(&["a".into(), "b".into()], "b"), vec!["b", "a"]);
        let six: Vec<String> = (1..=MAX_RECENT).map(|i| i.to_string()).collect();
        assert_eq!(push_recent(&six, "new").len(), MAX_RECENT);
        assert_eq!(push_recent(&six, "new")[0], "new");
    }
}
