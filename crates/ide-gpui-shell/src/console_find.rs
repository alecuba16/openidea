//! ConsoleFindBar (ui/ConsoleFindBar.tsx) + consoleFind (ui/consoleFind.ts):
//! the find bar the run console, the debug console and the HTTP response
//! share. The markdown preview's PreviewFind (viewers/markdown.rs) is the
//! native find precedent; this is its line-based sibling: every
//! occurrence in every line, IDEA's Match Case / Words / Regex options,
//! the `n/m` counter with the `N+` overflow arm and the "Bad regex"
//! indicator, Enter/Shift-Enter/arrows stepping and Escape closing.
//!
//! The four TS consumers: run (ConsoleView.tsx), debugger
//! (DebugConsole.tsx), http-client (HttpClientView.tsx, label "Find in
//! response") and markdown (PreviewFind.tsx, already ported). Each port
//! consumer holds one `ConsoleFind` state and renders the bar through
//! [`render_find_bar`]; the matching core lives here so the three agree.

use crate::theme::IslandsTheme;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Disableable as _, Selectable as _, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, FocusHandle, Styled, div, px};
use ide_gpui::platform::i18n::TextCatalogs;
use std::collections::BTreeMap;
use std::rc::Rc;

/// MAX_MATCHES (consoleFind.ts): matches collected per search; the
/// counter shows `N+` beyond this.
pub const MAX_MATCHES: usize = 2000;

/// FindOptions (consoleFind.ts): the three IDEA toggles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

/// DEFAULT_FIND_OPTIONS.
pub const DEFAULT_FIND_OPTIONS: FindOptions = FindOptions { case_sensitive: false, whole_word: false, regex: false };

/// Which toggle a bar click flipped (ConsoleFindBar's toggle key).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindToggle {
    Case,
    Word,
    Regex,
}

/// ConsoleMatch (consoleFind.ts): char offsets into the row's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsoleMatch {
    /// Index into the console's current rows.
    pub line: usize,
    /// The row's stable id (survives trimming of older lines).
    pub line_id: u64,
    pub start: usize,
    pub end: usize,
}

/// FindResult (consoleFind.ts).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FindResult {
    pub matches: Vec<ConsoleMatch>,
    /// More matches exist than were collected.
    pub overflow: bool,
    /// The query is an invalid regular expression.
    pub invalid: bool,
}

/// One searchable row: the line's stable id, its plain text and whether
/// it was cut off a longer line (the models' `continues`, a row split at
/// MAX_LINE_LENGTH whose next row carries on the same line).
pub struct FindRow<'a> {
    pub id: u64,
    pub text: &'a str,
    pub continues: bool,
}

/// WORD_CHAR (consoleFind.ts): a letter, digit, `_` or `$`.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// wholeWord (consoleFind.ts): both sides of the match sit outside word
/// characters.
fn whole_word(chars: &[char], start: usize, end: usize) -> bool {
    let before = start > 0 && is_word_char(chars[start - 1]);
    let after = end < chars.len() && is_word_char(chars[end]);
    !before && !after
}

/// The plain arm of findInLines: substring matches, case-folded unless
/// case-sensitive, word-bounded when wholeWord. Unicode folding through
/// `to_lowercase` (the TS regex "u" flag folds the same way for the
/// common cases).
fn find_plain(text: &str, query: &[char], options: FindOptions, matches: &mut Vec<(usize, usize)>) {
    let chars: Vec<char> = text.chars().collect();
    let fold = |c: char| c.to_lowercase().next().unwrap_or(c);
    let needle: Vec<char> =
        if options.case_sensitive { query.to_vec() } else { query.iter().map(|c| fold(*c)).collect() };
    if needle.is_empty() {
        return;
    }
    let mut at = 0;
    while at + needle.len() <= chars.len() {
        let hit = (at..=chars.len() - needle.len()).find(|i| {
            (0..needle.len()).all(|k| {
                let hay = if options.case_sensitive { chars[i + k] } else { fold(chars[i + k]) };
                hay == needle[k]
            })
        });
        let Some(i) = hit else { break };
        let end = i + needle.len();
        at = end;
        if !options.whole_word || whole_word(&chars, i, end) {
            matches.push((i, end));
            if matches.len() > MAX_MATCHES {
                return;
            }
        }
    }
}

/// The regex arm of findInLines: the query compiles as-is, case folded
/// through the regex flag; a compile error is the `invalid` result.
fn find_regex(text: &str, query: &str, options: FindOptions, matches: &mut Vec<(usize, usize)>) -> Result<(), ()> {
    let mut builder = regex::RegexBuilder::new(query);
    builder.case_insensitive(!options.case_sensitive).unicode(true);
    let re = builder.build().map_err(|_| ())?;
    let chars: Vec<char> = text.chars().collect();
    let mut char_at_byte = text.char_indices().map(|(b, _)| b).collect::<Vec<_>>();
    char_at_byte.push(text.len());
    let byte_to_char = |byte: usize| text[..byte].chars().count();
    for found in re.find_iter(text) {
        // Empty matches (e.g. `x*`) are skipped, advancing one char past
        // the hit like the TS's lastIndex bump.
        if found.start() == found.end() {
            continue;
        }
        let start = byte_to_char(found.start());
        let end = byte_to_char(found.end());
        if options.whole_word && !whole_word(&chars, start, end) {
            continue;
        }
        matches.push((start, end));
        if matches.len() > MAX_MATCHES {
            return Ok(());
        }
    }
    Ok(())
}

fn find_in_one(text: &str, query: &str, options: FindOptions, out: &mut Vec<(usize, usize)>) -> Result<(), ()> {
    if options.regex {
        find_regex(text, query, options, out)
    } else {
        let query_chars: Vec<char> = query.chars().collect();
        find_plain(text, &query_chars, options, out);
        Ok(())
    }
}

/// findInLines (consoleFind.ts): all matches of `query` in the rows, in
/// document order, each row searched on its own (no cut joining).
pub fn find_in_lines(rows: &[FindRow], query: &str, options: FindOptions) -> FindResult {
    if query.is_empty() {
        return FindResult::default();
    }
    let mut matches = Vec::new();
    for (line, row) in rows.iter().enumerate() {
        let mut row_matches = Vec::new();
        if find_in_one(row.text, query, options, &mut row_matches).is_err() {
            return FindResult { matches: Vec::new(), overflow: false, invalid: true };
        }
        for (start, end) in row_matches {
            if matches.len() >= MAX_MATCHES {
                return FindResult { matches, overflow: true, invalid: false };
            }
            matches.push(ConsoleMatch { line, line_id: row.id, start, end });
        }
    }
    FindResult { matches, overflow: false, invalid: false }
}

/// findInCutLines (consoleFind.ts): rows cut at MAX_LINE_LENGTH are
/// joined back into their full lines, searched, and a match is reported
/// on the row where it starts, its `end` running past the row when it
/// crosses a cut.
pub fn find_in_cut_lines(rows: &[FindRow], query: &str, options: FindOptions) -> FindResult {
    if query.is_empty() {
        return FindResult::default();
    }
    // Join the continues runs back into whole lines.
    let mut joined: Vec<(u64, String)> = Vec::new();
    let mut first_row: Vec<usize> = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        if i > 0
            && rows[i - 1].continues
            && let Some(last) = joined.last_mut()
        {
            last.1.push_str(row.text);
        } else {
            joined.push((row.id, row.text.to_owned()));
            first_row.push(i);
        }
    }
    let joined_rows: Vec<FindRow> =
        joined.iter().map(|(id, text)| FindRow { id: *id, text, continues: false }).collect();
    let result = find_in_lines(&joined_rows, query, options);
    let matches = result
        .matches
        .iter()
        .map(|m| {
            let mut row = first_row[m.line];
            let mut offset = 0;
            while rows[row].continues && m.start >= offset + rows[row].text.chars().count() {
                offset += rows[row].text.chars().count();
                row += 1;
            }
            ConsoleMatch {
                line: row,
                line_id: rows[row].id,
                start: m.start - offset,
                end: m.end.saturating_sub(offset),
            }
        })
        .collect();
    FindResult { matches, overflow: result.overflow, invalid: result.invalid }
}

/// One painted mark: char range within a row and whether it is the
/// current match (marksByRow's mark shape).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowMark {
    pub start: usize,
    pub end: usize,
    pub current: bool,
}

/// marksByRow (consoleFind.ts): the matches folded per row for painting,
/// a match across a cut marked on each row it covers.
pub fn marks_by_row(
    matches: &[ConsoleMatch],
    active_index: Option<usize>,
    rows: &[FindRow],
) -> BTreeMap<usize, Vec<RowMark>> {
    let mut by_row: BTreeMap<usize, Vec<RowMark>> = BTreeMap::new();
    for (i, m) in matches.iter().enumerate() {
        let current = Some(i) == active_index;
        let mut line = m.line;
        let mut start = m.start;
        let mut end = m.end;
        while let Some(row) = rows.get(line) {
            let len = row.text.chars().count();
            if end > len && row.continues {
                by_row.entry(line).or_default().push(RowMark { start, end: len, current });
                start = 0;
                end -= len;
                line += 1;
            } else {
                by_row.entry(line).or_default().push(RowMark { start, end, current });
                break;
            }
        }
    }
    by_row
}

/// The per-consumer find state: the TS consumer's `findOpen`, `query`,
/// `findOptions` and `active` fields, one instance per console surface.
#[derive(Clone, Debug, Default)]
pub struct ConsoleFind {
    pub open: bool,
    pub query: String,
    pub options: FindOptions,
    /// Zero-based cursor into the matches (the TS `active`); wrapped on
    /// step, reset when the query or an option changes.
    pub active: usize,
}

impl ConsoleFind {
    /// openFind's state half; the consumer focuses the query field.
    pub fn open(&mut self) {
        self.open = true;
    }

    /// closeFind's state half; the consumer refocuses the output.
    pub fn close(&mut self) {
        self.open = false;
    }

    /// changeQuery: a new query restarts from the top (the TS anchors at
    /// the viewport's first line; the port has no per-row virtualizer, so
    /// the anchor is the first line).
    pub fn set_query(&mut self, query: String) {
        self.query = query;
        self.active = 0;
    }

    /// changeOptions: a flipped toggle restarts the walk the same way.
    pub fn toggle(&mut self, which: FindToggle) {
        match which {
            FindToggle::Case => self.options.case_sensitive = !self.options.case_sensitive,
            FindToggle::Word => self.options.whole_word = !self.options.whole_word,
            FindToggle::Regex => self.options.regex = !self.options.regex,
        }
        self.active = 0;
    }

    /// goToMatch: the cursor wraps through the match count (the TS's
    /// `(from + direction + total) % total`).
    pub fn step(&mut self, delta: i32, count: usize) {
        if count == 0 {
            return;
        }
        self.active = (self.active as i32 + delta).rem_euclid(count as i32) as usize;
    }

    /// activeIndex: the clamped zero-based cursor, None with no match
    /// (ConsoleView.tsx's `activeIndex`).
    pub fn active_index(&self, count: usize) -> Option<usize> {
        if count == 0 { None } else { Some(self.active.min(count - 1)) }
    }
}

/// The bar's read of its consumer: everything render_find_bar paints from.
pub struct FindBarSnapshot {
    pub options: FindOptions,
    /// Number of collected matches.
    pub count: usize,
    /// Zero-based current match; None when there is none.
    pub active: Option<usize>,
    pub overflow: bool,
    pub invalid: bool,
}

/// The bar's write side, one Rc closure per action (the header_button
/// pattern: consumers wrap their weak entity updates).
#[allow(clippy::type_complexity)]
pub struct FindBarHandlers {
    pub on_toggle: Rc<dyn Fn(FindToggle, &mut App)>,
    pub on_step: Rc<dyn Fn(i32, &mut App)>,
    pub on_close: Rc<dyn Fn(&mut App)>,
}

/// The counter text (ConsoleFindBar.tsx:75-80): "Bad regex" on an
/// invalid pattern, nothing for an empty query, "0 results" with no
/// match, else `n/m` with the `+` overflow arm.
fn counter_text(
    tx: &TextCatalogs,
    query: &str,
    count: usize,
    active: Option<usize>,
    overflow: bool,
    invalid: bool,
) -> String {
    if invalid {
        tx.tx("Bad regex", &[]).to_string()
    } else if query.is_empty() {
        String::new()
    } else if count == 0 {
        tx.tx("0 results", &[]).to_string()
    } else {
        let current = active.map(|i| i + 1).unwrap_or(0);
        format!("{current}/{count}{}", if overflow { "+" } else { "" })
    }
}

/// render_find_bar: ConsoleFindBar.tsx's row as one shared element:
/// the query field with the Case / Words / Regex toggles inside it, the
/// match counter, previous / next and close. The consumer owns the
/// InputState (query changes arrive through its own Change subscribe)
/// and the bar only handles Enter / Shift-Enter / arrows / Escape
/// (ConsoleFindBar.tsx:41-69's keydown arms that apply with no DOM
/// focus introspection; Alt+C / Alt+W / Alt+X and F3 stay a gap, the
/// kit input owns its own keystrokes).
#[allow(clippy::too_many_arguments)]
pub fn render_find_bar(
    id: &'static str,
    label: &'static str,
    input: &Entity<InputState>,
    button_focus: &FocusHandle,
    snapshot: &FindBarSnapshot,
    handlers: FindBarHandlers,
    theme: &IslandsTheme,
    tx: &TextCatalogs,
    cx: &App,
) -> AnyElement {
    let p = &theme.palette;
    let s = IslandsTheme::SPACING;
    let ty = &IslandsTheme::TYPOGRAPHY;
    let query = input.read(cx).value().to_string();
    let none = !query.is_empty() && !snapshot.invalid && snapshot.count == 0;

    // Button.module.css .iconButton: idle fg-muted, hover the toolbar
    // wash (find_strip's icon_variant).
    let icon_variant = ButtonCustomVariant::new(cx)
        .color(p.danger.alpha(0.))
        .foreground(p.fg_muted)
        .hover_foreground(p.fg_strong)
        .hover(p.bg_toolbar_hover)
        .active(p.bg_toolbar_pressed);
    let icon_variant_pressed = icon_variant.active(p.accent.opacity(0.15));

    let toggle =
        |key: &'static str, icon: gpui_kit::assets::IconName, title: &'static str, pressed: bool, which: FindToggle| {
            let on_toggle = handlers.on_toggle.clone();
            let title = tx.tx(title, &[]);
            Button::new(key)
                .icon(icon)
                .accessibility_label(title.clone())
                .tooltip(title)
                .xsmall()
                .compact()
                .custom(if pressed { icon_variant_pressed } else { icon_variant })
                .track_focus(button_focus)
                .selected(pressed)
                .toggled(pressed)
                .on_click(move |_, _, cx| on_toggle(which, cx))
        };

    // Input.module.css .framed: the pill wrapper owns bg/border/radius.
    let frame = if snapshot.invalid || none { p.danger } else { p.border_button };
    let field = div()
        .h(px(28.))
        .flex_1()
        .min_w(px(120.))
        .flex()
        .items_center()
        .gap(px(s.half))
        .pl(px(8.))
        .pr(px(4.))
        .rounded(px(IslandsTheme::RADIUS.control))
        .bg(p.bg_field)
        .border_1()
        .border_color(frame)
        .child(
            Input::new(input)
                .aria_label(label)
                .appearance(false)
                .bordered(false)
                .focus_bordered(false)
                .with_size(gpui_kit::component::Size::Small)
                .pl_0()
                .pr_0()
                .flex_1()
                .min_w_0(),
        )
        .child(toggle(
            "case",
            gpui_kit::assets::IconName::CaseSensitive,
            "Match Case",
            snapshot.options.case_sensitive,
            FindToggle::Case,
        ))
        .child(toggle(
            "word",
            gpui_kit::assets::IconName::WholeWord,
            "Words",
            snapshot.options.whole_word,
            FindToggle::Word,
        ))
        .child(toggle("regex", gpui_kit::assets::IconName::Regex, "Regex", snapshot.options.regex, FindToggle::Regex));

    let counter = counter_text(tx, &query, snapshot.count, snapshot.active, snapshot.overflow, snapshot.invalid);
    let counter_div = div()
        .min_w(px(5.0 * ty.fs_small))
        .px(px(s.one))
        .text_size(px(ty.fs_small))
        .text_color(if snapshot.invalid || none { p.danger } else { p.fg_subtle })
        .flex()
        .items_center()
        .justify_center()
        .child(counter);

    let nav = |key: &'static str, icon: gpui_kit::assets::IconName, title: &'static str, forward: bool| {
        let on_step = handlers.on_step.clone();
        Button::new(key)
            .icon(icon)
            .accessibility_label(tx.tx(title, &[]))
            .tooltip(tx.tx(title, &[]))
            .xsmall()
            .compact()
            .custom(icon_variant)
            .track_focus(button_focus)
            .disabled(snapshot.count == 0)
            .on_click(move |_, _, cx| on_step(if forward { 1 } else { -1 }, cx))
    };

    let on_close = handlers.on_close.clone();
    let on_step = handlers.on_step.clone();
    div()
        .id(id)
        .role(gpui_kit::gpui::Role::GenericContainer)
        .aria_label(tx.tx(label, &[]))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(s.one))
        .px(px(s.one))
        .h(px(28.))
        .border_b_1()
        .border_color(p.border)
        .on_key_down(move |event: &gpui_kit::KeyDownEvent, _, cx| {
            let k = &event.keystroke;
            // ConsoleFindBar.tsx:31-37: Escape closes, Enter steps (next,
            // Shift+Enter previous), the arrows step from the field too.
            if k.key == "escape" {
                on_close(cx);
                cx.stop_propagation();
            } else if k.key == "enter" {
                on_step(if k.modifiers.shift { -1 } else { 1 }, cx);
                cx.stop_propagation();
            } else if k.key == "up" && !k.modifiers.alt && !k.modifiers.shift && !k.modifiers.platform {
                on_step(-1, cx);
                cx.stop_propagation();
            } else if k.key == "down" && !k.modifiers.alt && !k.modifiers.shift && !k.modifiers.platform {
                on_step(1, cx);
                cx.stop_propagation();
            }
        })
        .child(field)
        .child(counter_div)
        .child(nav("prev", gpui_kit::assets::IconName::ArrowUp, "Previous Occurrence", false))
        .child(nav("next", gpui_kit::assets::IconName::ArrowDown, "Next Occurrence", true))
        .child({
            let on_close = handlers.on_close.clone();
            Button::new("close")
                .icon(gpui_kit::assets::IconName::Close)
                .accessibility_label(tx.tx("Close", &[]))
                .tooltip(tx.tx("Close", &[]))
                .xsmall()
                .compact()
                .custom(icon_variant)
                .track_focus(button_focus)
                .on_click(move |_, _, cx| on_close(cx))
        })
        .into_any_element()
}

/// The read half for render_find_bar's consumer closures that already
/// hold the App: the query comes off the InputState (the TS reads it
/// from the controlled input the same way).
pub fn input_query(input: &Entity<InputState>, cx: &App) -> String {
    input.read(cx).value().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<'a>(lines: &[(&'a str, bool)]) -> Vec<FindRow<'a>> {
        lines.iter().enumerate().map(|(i, (text, c))| FindRow { id: i as u64, text, continues: *c }).collect()
    }

    #[test]
    fn plain_matches_fold_case_and_bound_words_like_the_ts() {
        let lines = rows(&[("Find and find again, FIND", false)]);
        let found = find_in_lines(&lines, "find", DEFAULT_FIND_OPTIONS);
        assert_eq!(found.matches.len(), 3);
        assert!(!found.overflow && !found.invalid);

        let case = FindOptions { case_sensitive: true, ..DEFAULT_FIND_OPTIONS };
        assert_eq!(find_in_lines(&lines, "find", case).matches.len(), 1);

        let word = FindOptions { whole_word: true, ..DEFAULT_FIND_OPTIONS };
        let lines = rows(&[("finder find findx find", false)]);
        let found = find_in_lines(&lines, "find", word);
        assert_eq!(found.matches.len(), 2);
        assert_eq!(found.matches[0].start, 7);
        assert_eq!(found.matches[1].start, 18);
    }

    #[test]
    fn regex_mode_matches_and_flags_invalid_patterns() {
        let lines = rows(&[("abc 123 x", false)]);
        let opts = FindOptions { regex: true, ..DEFAULT_FIND_OPTIONS };
        assert_eq!(find_in_lines(&lines, "\\d+", opts).matches.len(), 1);
        assert_eq!(find_in_lines(&lines, "\\d+", opts).matches[0].start, 4);

        let found = find_in_lines(&lines, "(", opts);
        assert!(found.invalid);
        assert!(found.matches.is_empty());

        // Empty regex matches are skipped (the `x*` loop guard).
        let found = find_in_lines(&rows(&[("b", false)]), "a*", opts);
        assert!(!found.invalid);
        assert!(found.matches.is_empty());
    }

    #[test]
    fn match_collection_caps_with_overflow() {
        let text = "a ".repeat(MAX_MATCHES + 5);
        let lines = rows(&[(text.as_str(), false)]);
        let found = find_in_lines(&lines, "a", DEFAULT_FIND_OPTIONS);
        assert!(found.overflow);
        assert_eq!(found.matches.len(), MAX_MATCHES);
    }

    #[test]
    fn empty_query_returns_nothing_without_flags() {
        let found = find_in_lines(&rows(&[("text", false)]), "", DEFAULT_FIND_OPTIONS);
        assert_eq!(found, FindResult::default());
    }

    #[test]
    fn cut_lines_join_across_the_max_length_cuts() {
        // A line cut into two rows: "abcdefgh" + "ijkl".
        let lines = rows(&[("abcdefgh", true), ("ijkl", false)]);
        let found = find_in_cut_lines(&lines, "hij", DEFAULT_FIND_OPTIONS);
        assert_eq!(found.matches.len(), 1);
        let m = found.matches[0];
        assert_eq!(m.line, 0);
        assert_eq!(m.start, 7);
        assert_eq!(m.end, 10);
    }

    #[test]
    fn marks_by_row_splits_a_match_across_cuts() {
        let lines = rows(&[("abcdefgh", true), ("ijkl", false)]);
        let found = find_in_cut_lines(&lines, "hij", DEFAULT_FIND_OPTIONS);
        let marks = marks_by_row(&found.matches, Some(0), &lines);
        assert_eq!(marks[&0], vec![RowMark { start: 7, end: 8, current: true }]);
        assert_eq!(marks[&1], vec![RowMark { start: 0, end: 2, current: true }]);
    }

    #[test]
    fn console_find_state_steps_and_resets_like_the_ts() {
        let mut find = ConsoleFind::default();
        find.open();
        assert!(find.open);
        find.set_query("x".into());
        assert_eq!(find.active, 0);
        find.step(1, 3);
        find.step(1, 3);
        assert_eq!(find.active, 2);
        find.step(1, 3);
        assert_eq!(find.active, 0, "the cursor wraps");
        find.step(-1, 3);
        assert_eq!(find.active, 2, "previous wraps too");
        find.step(1, 0);
        assert_eq!(find.active, 2, "no matches is a no-op");
        find.toggle(FindToggle::Case);
        assert!(find.options.case_sensitive);
        assert_eq!(find.active, 0, "an option change restarts the walk");
        assert_eq!(find.active_index(5), Some(0));
        assert_eq!(find.active_index(0), None);
        find.active = 9;
        assert_eq!(find.active_index(3), Some(2), "the cursor clamps to the count");
        find.close();
        assert!(!find.open);
    }
}
