//! Plugin gutter projection (census BL105): gutter icons from plugins'
//! `line-markers` providers and action buttons from their
//! gutter-actions providers, asked per document version and after a
//! save a plugin covers. TS reference: src/features/plugins/
//! lineMarkerGutter.ts and languageVisuals.ts; the host ops are
//! ide-host ops/lsp.rs plugin_line_markers, plugin_gutter_actions and
//! plugin_line_marker_languages.
//!
//! Differences kept honest:
//! - plugin-declared custom marker icons (TS markerIcons.ts) have no
//!   shell asset seam: the icon name resolves to the fixed glyph set
//!   below, unknown names show navigate.
//! - the TS ask-again retry loop for late plugins (3 retries 1 s apart,
//!   languageVisuals.ts:161) is not implemented: `PluginGutterActions.late`
//!   is reported by the host but currently unconsumed, and no timed re-ask
//!   happens; a late plugin's actions reappear on the next edit or save.
//! - the TS stale-action dimming (cm-plugin-actions-stale) has no kit
//!   decoration seam; a placed action simply keeps its line.

use crate::theme::IslandsTheme;
use gpui_kit::component::input::{LineDecoration, LineDecorationProvider};
use ide_core::Location;
use std::cell::RefCell;
use std::rc::Rc;

/// One line's markers merged by icon, retaining all distinct targets
/// (TS lineMarkerGutter.ts placeMarkers: one gutter icon per line and
/// resolved icon, the click opens the targets in turn).
#[derive(Clone, Debug)]
pub struct PluginGutterMark {
    /// 0-based buffer row.
    pub row: usize,
    /// lineMarkerGutter.ts markerIcon's resolved name.
    pub icon: &'static str,
    /// The joined tooltip (markerTooltip: one description, or
    /// "Related targets (n)" plus up to five descriptions).
    pub tooltip: String,
    /// Every marker's target on the line, the click's destinations in
    /// order.
    pub targets: Vec<Location>,
    /// How many markers merged into this mark (markerTooltip's count).
    pub count: usize,
    /// The plugin ids that answered the line (late plugins keep their
    /// shown markers, TS run()'s shownMarkers).
    pub plugins: Vec<String>,
}

/// Legacy marker icon aliases and ordinary names, navigate when unknown
/// (TS lineMarkerGutter.ts ICONS + markerIcon).
pub fn marker_icon(icon: Option<&str>) -> &'static str {
    match icon {
        Some("implemented") => "icons/circle-check.svg",
        Some("implementing") => "icons/circle-dot.svg",
        Some("overridden") => "icons/circle-dot-dashed.svg",
        Some("overriding") => "icons/circle-dot-dashed.svg",
        Some("run") => "icons/circle-play.svg",
        _ => "icons/circle-arrow-right.svg",
    }
}

/// The icon's tint: the run family keeps the run gutter's success green,
/// the rest the plain fg like the bookmark marks (gutter.rs palette use).
fn marker_tint(icon: &'static str, theme: &IslandsTheme) -> gpui_kit::Hsla {
    if icon == "icons/circle-play.svg" { theme.success() } else { theme.palette.fg_muted }
}

impl PluginGutterMark {
    pub fn decoration(&self, theme: &IslandsTheme) -> LineDecoration {
        LineDecoration::new(self.row).with_gutter_icon(self.icon, marker_tint(self.icon, theme))
    }
}

impl DecoratableMark for PluginGutterMark {
    fn row(&self) -> usize {
        self.row
    }

    fn decoration(&self, theme: &IslandsTheme) -> LineDecoration {
        PluginGutterMark::decoration(self, theme)
    }
}

/// The plugin gutter provider (the run-gutter provider's shape over the
/// pane's marks vector; the pane swaps the marks after each refresh).
/// Generic over the mark so the marker and action rows share the shape.
pub struct PluginGutterLineDecorations<M: DecoratableMark> {
    marks: Rc<RefCell<Vec<M>>>,
}

/// A mark the plugin gutter paints, marker or action row.
pub trait DecoratableMark {
    fn row(&self) -> usize;
    fn decoration(&self, theme: &IslandsTheme) -> LineDecoration;
}

impl<M: DecoratableMark> PluginGutterLineDecorations<M> {
    pub fn new(marks: Rc<RefCell<Vec<M>>>) -> Self {
        Self { marks }
    }
}

impl<M: DecoratableMark> LineDecorationProvider for PluginGutterLineDecorations<M> {
    fn line_decorations(&self, rows: std::ops::Range<usize>, cx: &gpui_kit::App) -> Vec<LineDecoration> {
        let theme = ide_gpui::platform::theme::theme(cx);
        self.marks
            .borrow()
            .iter()
            .filter(|mark| rows.contains(&mark.row()))
            .map(|mark| mark.decoration(theme))
            .collect()
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

/// One line's answer placed against `lines` total buffer lines: the
/// markers grouped per icon like the TS placeMarkers.
pub fn place_plugin_marks(
    lines: usize,
    answered: &[ide_host::plugins::LineMarkerInfo],
    shown: &[PluginGutterMark],
    late: &[String],
    // The translated "Related targets" label (markerTooltip's header
    // for a line with several markers).
    related_targets: &str,
) -> Vec<PluginGutterMark> {
    let mut groups: Vec<PluginGutterMark> = Vec::new();
    let mut push = |line: u32, icon_name: Option<&str>, tooltip: &str, target: Option<Location>, plugin: &str| {
        let Some(row) = usize::try_from(line).ok().filter(|row| *row < lines) else {
            return;
        };
        let icon = marker_icon(icon_name);
        if let Some(mark) = groups.iter_mut().find(|mark| mark.row == row && mark.icon == icon) {
            mark.count += 1;
            if !mark.plugins.iter().any(|p| p == plugin) {
                mark.plugins.push(plugin.to_owned());
            }
            if !tooltip.is_empty() && !mark.tooltip.contains(tooltip) {
                mark.tooltip = format!("{}\n{}", mark.tooltip, tooltip);
            }
            if let Some(target) = target.filter(|t| !mark.targets.contains(t)) {
                mark.targets.push(target);
            }
        } else {
            groups.push(PluginGutterMark {
                row,
                icon,
                tooltip: tooltip.to_owned(),
                targets: target.into_iter().collect(),
                count: 1,
                plugins: vec![plugin.to_owned()],
            });
        }
    };
    for m in answered {
        push(m.line, m.icon.as_deref(), &m.tooltip, m.target.clone(), &m.plugin_id);
    }
    for mark in shown {
        if mark.plugins.iter().any(|p| late.contains(p))
            && !groups.iter().any(|g| g.row == mark.row && g.icon == mark.icon)
        {
            groups.push(mark.clone());
        }
    }
    // markerTooltip: a single marker's description alone, several get the
    // "Related targets (n)" header plus up to five descriptions.
    for mark in &mut groups {
        if mark.count > 1 {
            let descriptions: Vec<&str> = mark.tooltip.split('\n').take(5).collect();
            mark.tooltip = std::iter::once(format!("{related_targets} ({})", mark.count))
                .chain(descriptions.into_iter().map(str::to_owned))
                .collect::<Vec<_>>()
                .join("\n");
        }
    }
    groups
}

/// A plugin's gutter action row (TS languageVisuals.ts ActionMarker):
/// the click runs the plugin command through lsp_execute_command.
#[derive(Clone, Debug)]
pub struct PluginGutterAction {
    pub row: usize,
    pub plugin: String,
    /// ide_plugin::language_features::GutterAction's command fields.
    pub command: String,
    pub argument: Option<String>,
    pub tooltip: String,
    pub icon: &'static str,
}

impl PluginGutterAction {
    pub fn decoration(&self, theme: &IslandsTheme) -> LineDecoration {
        LineDecoration::new(self.row).with_gutter_icon(self.icon, theme.palette.accent)
    }
}

impl DecoratableMark for PluginGutterAction {
    fn row(&self) -> usize {
        self.row
    }

    fn decoration(&self, theme: &IslandsTheme) -> LineDecoration {
        PluginGutterAction::decoration(self, theme)
    }
}

/// The actions placed against `lines` buffer lines (TS placeActions:
/// lines past the end are dropped).
pub fn place_plugin_actions(
    lines: usize,
    actions: &[(String, ide_plugin::language_features::GutterAction)],
) -> Vec<PluginGutterAction> {
    actions
        .iter()
        .filter(|(_, a)| (a.line as usize) < lines)
        .map(|(plugin, a)| PluginGutterAction {
            row: a.line as usize,
            plugin: plugin.clone(),
            command: a.command.clone(),
            argument: a.argument.clone(),
            tooltip: a.tooltip.clone(),
            icon: marker_icon(a.icon.as_deref()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::{Pos, Range};

    fn marker(line: u32, icon: Option<&str>, tooltip: &str, col: u32) -> ide_host::plugins::LineMarkerInfo {
        ide_host::plugins::LineMarkerInfo {
            plugin_id: "p".into(),
            line,
            icon: icon.map(str::to_owned),
            tooltip: tooltip.into(),
            target: Some(Location {
                path: "a.txt".into(),
                range: Range { start: Pos::new(0, col), end: Pos::new(0, col) },
                uri: None,
            }),
        }
    }

    /// One placed mark per line and icon, distinct targets kept (TS
    /// placeMarkers' groups).
    #[test]
    fn marks_group_per_line_and_icon() {
        let answered = vec![
            marker(0, Some("run"), "first", 0),
            marker(0, Some("run"), "second", 4),
            marker(0, Some("navigate"), "go", 8),
            marker(9, None, "out of range", 0),
        ];
        let placed = place_plugin_marks(2, &answered, &[], &[], "Related targets");
        assert_eq!(placed.len(), 2);
        let run = placed.iter().find(|m| m.icon == "icons/circle-play.svg").unwrap();
        assert_eq!(run.targets.len(), 2);
        assert!(run.tooltip.starts_with("Related targets (2)"));
        assert!(run.tooltip.contains("first") && run.tooltip.contains("second"));
    }

    /// Unknown icon names resolve to navigate (TS markerIcon).
    #[test]
    fn unknown_icons_navigate() {
        assert_eq!(marker_icon(Some("nope")), "icons/circle-arrow-right.svg");
        assert_eq!(marker_icon(None), "icons/circle-arrow-right.svg");
    }

    /// A late plugin's shown mark survives the refresh (TS run()'s
    /// shownMarkers merge).
    #[test]
    fn late_plugins_keep_their_marks() {
        let shown = vec![PluginGutterMark {
            row: 1,
            icon: "icons/circle-arrow-right.svg",
            tooltip: "kept".into(),
            targets: vec![],
            count: 1,
            plugins: vec!["slow".into()],
        }];
        let placed = place_plugin_marks(2, &[], &shown, &["slow".into()], "Related targets");
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].tooltip, "kept");
    }

    /// Actions past the buffer's end are dropped (TS placeActions'
    /// filter).
    #[test]
    fn actions_dropped_past_the_end() {
        let action = ide_plugin::language_features::GutterAction {
            line: 5,
            icon: None,
            tooltip: "t".into(),
            command: "run".into(),
            argument: None,
        };
        assert!(place_plugin_actions(2, &[("p".into(), action)]).is_empty());
    }
}
