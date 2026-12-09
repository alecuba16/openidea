//! Settings › Version Control sub-pages with entity bodies: Issue
//! Navigation (vcs.tsx IssueTable / IssuePresets) and Directory Mappings
//! (vcs.tsx MappingsTable). Both persist one project-scope key per commit
//! through the same `settings_set` route the row pages use (vcs.tsx
//! `projectScope: true`).

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_core::settings::Settings;
use ide_core::workflow_settings::IssueLink;
use ide_gpui::platform::i18n;

// ---------------------------------------------------------------------------
// Plain data (vcs.tsx ported).

/// A mapping's directory as stored: relative to the project root (`.` for
/// the root), absolute outside it (vcs.tsx:60 mappingKey).
pub fn mapping_key(root: &str, path: &str) -> String {
    let p = path.trim_end_matches(['/', '\\']);
    if p == root {
        return ".".into();
    }
    if let Some(rest) = p.strip_prefix(&format!("{root}/")).or_else(|| p.strip_prefix(&format!("{root}\\"))) {
        return rest.replace('\\', "/");
    }
    p.to_string()
}

/// The absolute path a stored mapping key names (vcs.tsx:66 mappingPath).
pub fn mapping_path(root: &str, key: &str) -> String {
    if key == "." || key.is_empty() {
        return root.to_string();
    }
    let absolute = key.strip_prefix('/').is_some()
        || key.len() >= 2 && key.as_bytes()[1] == b':' && key.as_bytes()[0].is_ascii_alphabetic();
    if absolute { key.to_string() } else { format!("{root}/{key}") }
}

/// The issue presets the buttons add (vcs.tsx IssuePresets).
pub const ISSUE_PRESETS: &[(&str, &str, &str)] = &[
    ("Add JIRA Pattern", "[A-Z][A-Z0-9]+-\\d+", "https://jira.example.com/browse/$0"),
    ("Add YouTrack Pattern", "[A-Z][A-Z0-9]+-\\d+", "https://youtrack.example.com/issue/$0"),
    ("Add GitHub Pattern", "#(\\d+)", "https://github.com/owner/repo/issues/$1"),
];

/// Whether `pattern` compiles as a regular expression (vcs.tsx invalid).
pub fn pattern_is_valid(pattern: &str) -> bool {
    regex::Regex::new(pattern).is_ok()
}

/// One row of the Directory Mappings table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingRow {
    pub key: String,
    /// The stored key is detected as a repository root.
    pub detected: bool,
    /// The mapping list excludes it (VCS `<none>`).
    pub unregistered: bool,
    /// The VCS that holds it (git, or another system's own scan).
    pub kind: String,
}

/// The mappings table's rows: detected roots plus the settings' added and
/// excluded ones (vcs.tsx:107 rows useMemo).
pub fn mapping_rows(
    root: Option<&str>,
    detected: Option<&[String]>,
    registered: &[(String, String)],
    added: &[String],
    excluded: &[String],
    project_is_git: bool,
) -> Vec<MappingRow> {
    let Some(root) = root else { return Vec::new() };
    let mut keys: Vec<String> = Vec::new();
    let push = |k: String, keys: &mut Vec<String>| {
        if !keys.contains(&k) {
            keys.push(k);
        }
    };
    let detected_keys: Vec<String> = detected.unwrap_or(&[]).iter().map(|p| mapping_key(root, p)).collect();
    for k in &detected_keys {
        push(k.clone(), &mut keys);
    }
    for (r, kind) in registered {
        if kind != "git" {
            push(mapping_key(root, r), &mut keys);
        }
    }
    for k in added {
        push(k.clone(), &mut keys);
    }
    for k in excluded {
        push(k.clone(), &mut keys);
    }
    if keys.is_empty() && detected.is_none() && project_is_git {
        keys.push(".".into());
    }
    keys.sort_by(|a, b| {
        if a == "." {
            std::cmp::Ordering::Less
        } else if b == "." {
            std::cmp::Ordering::Greater
        } else {
            a.cmp(b)
        }
    });
    keys.into_iter()
        .map(|key| MappingRow {
            detected: detected_keys.contains(&key),
            unregistered: excluded.contains(&key),
            kind: registered
                .iter()
                .find(|(r, _)| mapping_key(root, r) == key)
                .map(|(_, k)| k.clone())
                .unwrap_or_else(|| "git".into()),
            key,
        })
        .collect()
}

/// A key event that activates a row (enter or space).
fn key_activates(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_ref(), "enter" | "space")
}

/// One toolbar button (IconButton rows).
fn toolbar_button(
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

const FIELD_HEIGHT: f32 = 28.0;

/// The event both pages emit: one key, one raw JSON value, project scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VcsPageEvent {
    Commit(String, String),
    /// Refresh the detected roots (`vcs_detected_roots` / `vcs_roots`).
    RefreshRoots,
    /// A folder was picked for a new mapping root (Add button).
    PickRoot,
}

// ---------------------------------------------------------------------------
// Issue Navigation (vcs.tsx IssueTable / IssuePresets).

/// The Issue Navigation page: the pattern → link table and the preset
/// buttons that append to it.
pub struct IssueNavigationPage {
    theme: crate::theme::IslandsTheme,
    links: Vec<IssueLink>,
    /// Pattern / Link field states for each row, rebuilt after commits.
    fields: Vec<[Entity<InputState>; 2]>,
    focus_handle: FocusHandle,
}

impl IssueNavigationPage {
    pub fn new(settings: &Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let links = settings.vcs.issue_navigation.clone();
        let mut this = Self { theme, links, fields: Vec::new(), focus_handle: cx.focus_handle() };
        this.rebuild(window, cx);
        this
    }

    pub fn settings_updated(&mut self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        self.links = settings.vcs.issue_navigation.clone();
        self.rebuild(window, cx);
        cx.notify();
    }

    fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fields = self
            .links
            .iter()
            .map(|l| {
                [l.pattern.clone(), l.link.clone()].map(|value| {
                    let input = cx.new(|cx| {
                        let mut state = InputState::new(window, cx);
                        state.set_value(value, window, cx);
                        state
                    });
                    cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
                    input
                })
            })
            .collect();
    }

    /// Sends the next link list (vcs.tsx setLinks).
    fn set_links(&mut self, links: Vec<IssueLink>, cx: &mut Context<Self>) {
        let raw = serde_json::to_string(&links).unwrap_or_else(|_| "[]".into());
        cx.emit(VcsPageEvent::Commit("vcs.issueNavigation".into(), raw));
        self.links = links;
    }

    /// Commits one cell (Enter): row `row`, column 0 pattern, 1 link.
    fn commit_cell(&mut self, row: usize, col: usize, cx: &mut Context<Self>) {
        let Some(fields) = self.fields.get(row) else { return };
        let text = fields[col].read(cx).value().to_string();
        let next: Vec<IssueLink> = self
            .links
            .iter()
            .enumerate()
            .map(|(i, l)| {
                if i == row {
                    if col == 0 {
                        IssueLink { pattern: text.clone(), link: l.link.clone() }
                    } else {
                        IssueLink { pattern: l.pattern.clone(), link: text.clone() }
                    }
                } else {
                    l.clone()
                }
            })
            .collect();
        self.set_links(next, cx);
    }

    /// One of the preset buttons (IssuePresets add).
    fn add_preset(&mut self, pattern: &str, link: &str, cx: &mut Context<Self>) {
        let mut next = self.links.clone();
        next.push(IssueLink { pattern: pattern.into(), link: link.into() });
        self.set_links(next, cx);
    }
}

impl EventEmitter<VcsPageEvent> for IssueNavigationPage {}

impl Render for IssueNavigationPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let invalid: Vec<String> =
            self.links.iter().filter(|l| !pattern_is_valid(&l.pattern)).map(|l| l.pattern.clone()).collect();
        // The toolbar over the table.
        let mut toolbar = div()
            .id("issue-toolbar")
            .role(Role::Toolbar)
            .aria_label(tx.tx("Issue navigation actions", &[]))
            .flex()
            .gap(px(spacing.half))
            .py(px(spacing.half));
        toolbar = toolbar
            .child(toolbar_button(
                cx,
                "issue-add".into(),
                "Add",
                false,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let mut next = this.links.clone();
                    next.push(IssueLink::default());
                    this.set_links(next, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "issue-remove".into(),
                "Remove",
                self.links.is_empty(),
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let mut next = this.links.clone();
                    next.pop();
                    this.set_links(next, cx);
                }),
            ));
        // The pattern → link table (TableEditor, ISSUE_COLUMNS).
        let mut table = div().id("issue-table").flex().flex_col().gap(px(spacing.half));
        if self.links.is_empty() {
            table = table.child(
                Label::new(tx.tx("No issue navigation links", &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        for (row, link) in self.links.iter().enumerate() {
            let pattern_ok = pattern_is_valid(&link.pattern);
            let mut cells = div().id(SharedString::from(format!("issue-row-{row}"))).flex().gap(px(spacing.two));
            for col in 0..2 {
                if let Some(input) = self.fields.get(row).and_then(|f| f.get(col)) {
                    cells = cells.child(
                        div()
                            .flex_1()
                            .when(col == 0 && !pattern_ok, |b| b.border_1().border_color(theme.palette.border_strong))
                            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                if event.keystroke.key == "enter" {
                                    this.commit_cell(row, col, cx);
                                }
                            }))
                            .child(
                                Input::new(input)
                                    .h(px(FIELD_HEIGHT))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            ),
                    );
                }
            }
            table = table.child(cells);
        }
        // The preset buttons (IssuePresets).
        let mut presets = div().id("issue-presets").flex().gap(px(spacing.two));
        for (label, pattern, link) in ISSUE_PRESETS {
            let pattern = *pattern;
            let link = *link;
            presets = presets.child(
                div()
                    .id(SharedString::from(format!("issue-preset-{label}")))
                    .role(Role::Button)
                    .aria_label(tx.tx(label, &[]))
                    .tab_index(0)
                    .h(px(24.0))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.control))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.add_preset(pattern, link, cx)))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        if key_activates(event) {
                            this.add_preset(pattern, link, cx);
                        }
                    }))
                    .child(
                        Label::new(tx.tx(label, &[])).font_family(typography.font_ui).text_size(px(typography.fs_ui)),
                    ),
            );
        }
        let mut hint = Label::new(tx.tx(
            "Matches of an Issue ID regular expression in commit messages (Git log, commit details) become links; $0 is the whole match, $1… the groups.",
            &[],
        ))
        .font_family(typography.font_ui)
        .text_size(px(typography.fs_small))
        .text_color(theme.ink_faint());
        if !invalid.is_empty() {
            hint = hint.text_color(theme.palette.border_strong);
        }
        div()
            .id("issue-navigation-page")
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .child(toolbar)
            .child(table)
            .child(presets)
            .child(hint)
            .track_focus(&self.focus_handle)
    }
}

// ---------------------------------------------------------------------------
// Directory Mappings (vcs.tsx MappingsTable).

/// The Directory Mappings page: the detected repositories plus the
/// settings' added and excluded ones, with a VCS select per row.
pub struct MappingsPage {
    theme: crate::theme::IslandsTheme,
    mappings: ide_core::workflow_settings::VcsMappings,
    root: Option<String>,
    detected: Option<Vec<String>>,
    registered: Vec<(String, String)>,
    selected: Option<String>,
    focus_handle: FocusHandle,
}

impl MappingsPage {
    pub fn new(settings: &Settings, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let mappings = settings.vcs.mappings.clone();
        let this = Self {
            theme,
            mappings,
            root: None,
            detected: None,
            registered: Vec::new(),
            selected: None,
            focus_handle: cx.focus_handle(),
        };
        cx.emit(VcsPageEvent::RefreshRoots);
        this
    }

    pub fn settings_updated(&mut self, settings: Settings, cx: &mut Context<Self>) {
        self.mappings = settings.vcs.mappings.clone();
        cx.notify();
    }

    /// The window resolved the project root and the roots the host sees.
    pub fn roots_updated(
        &mut self,
        root: Option<String>,
        detected: Option<Vec<String>>,
        registered: Vec<(String, String)>,
        cx: &mut Context<Self>,
    ) {
        self.root = root;
        self.detected = detected;
        self.registered = registered;
        if self.selected.as_ref().is_some_and(|k| !self.rows().iter().any(|r| &r.key == k)) {
            self.selected = self.rows().first().map(|r| r.key.clone());
        }
        cx.notify();
    }

    fn rows(&self) -> Vec<MappingRow> {
        let project_is_git = self.registered.iter().any(|(_, k)| k == "git");
        mapping_rows(
            self.root.as_deref(),
            self.detected.as_deref(),
            &self.registered,
            &self.mappings.added,
            &self.mappings.excluded,
            project_is_git,
        )
    }

    /// Sends the next mappings (vcs.tsx setMappings).
    fn set_mappings(&mut self, mappings: ide_core::workflow_settings::VcsMappings, cx: &mut Context<Self>) {
        let raw = serde_json::to_string(&mappings).unwrap_or_else(|_| "{}".into());
        cx.emit(VcsPageEvent::Commit("vcs.mappings".into(), raw));
        self.mappings = mappings;
    }

    /// The Remove button: known roots become excluded, manual ones drop.
    fn remove_selected(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.selected.clone() else { return };
        let rows = self.rows();
        let Some(row) = rows.iter().find(|r| r.key == key) else { return };
        if row.kind != "git" {
            return;
        }
        let mut mappings = self.mappings.clone();
        mappings.added.retain(|k| *k != key);
        if (row.detected || row.kind == "git") && !mappings.excluded.contains(&key) {
            mappings.excluded.push(key.clone());
        }
        self.selected =
            rows.iter().find(|r| r.key != key && !mappings.excluded.contains(&r.key)).map(|r| r.key.clone());
        self.set_mappings(mappings, cx);
    }

    /// The Add button: a folder the user picked became `key`.
    pub fn root_picked(&mut self, key: String, cx: &mut Context<Self>) {
        let mut mappings = self.mappings.clone();
        if !mappings.added.contains(&key) {
            mappings.added.push(key.clone());
        }
        mappings.excluded.retain(|k| *k != key);
        self.selected = Some(key);
        self.set_mappings(mappings, cx);
    }
}

impl EventEmitter<VcsPageEvent> for MappingsPage {}

impl Render for MappingsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let rows = self.rows();
        let active: Vec<&MappingRow> = rows.iter().filter(|r| !r.unregistered).collect();
        let unregistered: Vec<&MappingRow> = rows.iter().filter(|r| r.unregistered).collect();
        // The toolbar over the table.
        let mut toolbar = div()
            .id("mappings-toolbar")
            .role(Role::Toolbar)
            .aria_label(tx.tx("Directory mappings actions", &[]))
            .flex()
            .gap(px(spacing.half))
            .py(px(spacing.half));
        toolbar = toolbar
            .child(toolbar_button(
                cx,
                "mappings-add".into(),
                "Add",
                false,
                cx.listener(|_, _: &ClickEvent, _, cx| {
                    cx.emit(VcsPageEvent::PickRoot);
                }),
            ))
            .child(toolbar_button(
                cx,
                "mappings-remove".into(),
                "Remove",
                self.selected.is_none(),
                cx.listener(|this, _: &ClickEvent, _, cx| this.remove_selected(cx)),
            ));
        // The Directory / VCS table. Row clicks and labels borrow `self` in
        // the loop, so rows render inline rather than through a closure.
        let mut table = div().id("mappings-table").flex().flex_col().gap(px(spacing.half));
        if self.root.is_none() {
            table = table.child(
                Label::new(tx.tx("No project is open", &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        for (label, group) in [(None, active), (Some("Unregistered roots"), unregistered)] {
            if let Some(label) = label {
                if group.is_empty() {
                    continue;
                }
                table = table.child(
                    Label::new(tx.tx(label, &[])).text_size(px(typography.fs_small)).text_color(theme.ink_faint()),
                );
            }
            for row in group {
                let on = self.selected.as_ref() == Some(&row.key);
                let name = if row.key == "." { tx.tx("<Project>", &[]) } else { tx.tx(&row.key, &[]) };
                let mut tr = div()
                    .id(SharedString::from(format!("mapping-row-{}", row.key)))
                    .role(Role::Row)
                    .aria_selected(on)
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .px(px(spacing.two))
                    .h(px(26.0))
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.small))
                    .child(
                        div().flex_1().child(
                            Label::new(name)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                        ),
                    )
                    .child(
                        Label::new(if row.unregistered { tx.tx("<none>", &[]) } else { tx.tx("Git", &[]) })
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    );
                if on {
                    tr = tr.bg(theme.palette.bg_tree_selected);
                } else {
                    tr = tr.hover(|s| s.bg(theme.palette.bg_tree_hover));
                }
                let key = row.key.clone();
                tr = tr.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.selected = Some(key.clone());
                    cx.notify();
                }));
                table = table.child(tr);
            }
        }
        div()
            .id("mappings-page")
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .child(toolbar)
            .child(table)
            .track_focus(&self.focus_handle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping_key_and_mapping_path_round_trip() {
        let root = "/work/project";
        assert_eq!(mapping_key(root, "/work/project"), ".");
        assert_eq!(mapping_key(root, "/work/project/src/lib.rs"), "src/lib.rs");
        assert_eq!(mapping_key(root, "/other/repo"), "/other/repo");
        assert_eq!(mapping_key("C:\\work\\p", "C:\\work\\p\\src"), "src");
        assert_eq!(mapping_key(root, "/work/project/"), ".");
        assert_eq!(mapping_path(root, "."), root);
        assert_eq!(mapping_path(root, "src"), "/work/project/src");
        assert_eq!(mapping_path(root, "/other/repo"), "/other/repo");
        assert_eq!(mapping_path("C:\\work", "C:/other"), "C:/other");
    }

    #[test]
    fn mapping_rows_merge_and_sort() {
        let root = "/work/project";
        let detected = vec!["/work/project".to_string(), "/work/project/vendor/lib".to_string()];
        let rows = mapping_rows(
            Some(root),
            Some(&detected),
            &[("/work/project".into(), "git".into())],
            &["extra".into()],
            &["vendor/lib".into()],
            true,
        );
        let keys: Vec<&str> = rows.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, [".", "extra", "vendor/lib"]);
        assert!(rows[0].detected);
        assert!(rows[2].unregistered);
        // An empty project that is git shows its root.
        let rows = mapping_rows(Some(root), None, &[], &[], &[], true);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].key, ".");
    }

    #[test]
    fn issue_presets_match_the_reference() {
        assert_eq!(ISSUE_PRESETS.len(), 3);
        assert!(ISSUE_PRESETS.iter().all(|(_, pattern, _)| pattern_is_valid(pattern)));
        let (_, pattern, _) = ISSUE_PRESETS[0];
        assert!(regex::Regex::new(pattern).unwrap().is_match("PROJ-123"));
    }

    #[test]
    fn pattern_validation_rejects_bad_regex() {
        assert!(pattern_is_valid("[A-Z]+"));
        assert!(!pattern_is_valid("[A-Z"));
    }
}
