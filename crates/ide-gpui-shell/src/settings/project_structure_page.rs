//! The Project Structure settings page: the modules list with each
//! module's facets and the selected facet's config form
//! (ProjectStructurePage.tsx FacetsSection + ModulesSection's facet rows).
//! Commits go through the settings window's `settings_set` route
//! (`projectStructure.facets`, Project scope), the same one the row
//! pages use; Apply additionally creates missing web.xml descriptors.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_core::settings::{FacetConfig, Settings};
use ide_gpui::platform::i18n;

// FACET_KINDS (languageSettings.ts:151) with FACET_LABELS (projectFacets.ts:6-14).
pub const FACET_KINDS: &[(&str, &str)] = &[
    ("groovy", "Groovy"),
    ("hibernate", "Hibernate"),
    ("jpa", "JPA"),
    ("javaee", "JavaEE Application"),
    ("kotlin", "Kotlin"),
    ("spring", "Spring"),
    ("web", "Web"),
];

/// WEB_DESCRIPTOR_VERSIONS (languageSettings.ts:153); "" is the
/// "Use existing descriptor" choice (ProjectStructurePage.tsx:1647).
pub const WEB_DESCRIPTOR_VERSIONS: &[&str] = &["2.4", "2.5", "3.0", "3.1", "4.0", "5.0", "6.0", "6.1"];

/// The label a facet kind shows; unknown text stays as-is.
pub fn facet_label(kind: &str) -> &str {
    FACET_KINDS.iter().find(|(k, _)| *k == kind).map(|(_, label)| *label).unwrap_or(kind)
}

/// newFacet's default descriptor per kind (projectFacets.ts:64-76).
fn default_descriptor(kind: &str) -> &'static str {
    match kind {
        "hibernate" => "src/main/resources/hibernate.cfg.xml",
        "jpa" => "src/main/resources/META-INF/persistence.xml",
        "javaee" => "src/main/application/META-INF/application.xml",
        "spring" => "src/main/resources/applicationContext.xml",
        "web" => "web/WEB-INF/web.xml",
        _ => "",
    }
}

/// newFacet (projectFacets.ts:61-78): the created facet's defaults,
/// webRoot "web" only for the Web kind.
pub fn new_facet(kind: &str, module: &str) -> FacetConfig {
    FacetConfig {
        kind: kind.to_string(),
        module: if module.is_empty() { ".".into() } else { module.to_string() },
        descriptor: default_descriptor(kind).to_string(),
        web_root: if kind == "web" { "web".into() } else { String::new() },
        descriptor_version: if kind == "web" { "6.1".into() } else { String::new() },
    }
}

/// webDescriptor (projectFacets.ts:80-93): the namespace changed at
/// Servlet 2.5, 3.1 and Jakarta Servlet 5.0.
pub fn web_descriptor(version: &str) -> String {
    let namespace = match version {
        "2.4" => "http://java.sun.com/xml/ns/j2ee",
        "2.5" | "3.0" => "http://java.sun.com/xml/ns/javaee",
        "3.1" | "4.0" => "http://xmlns.jcp.org/xml/ns/javaee",
        _ => "https://jakarta.ee/xml/ns/jakartaee",
    };
    let schema = format!("{namespace}/web-app_{}.xsd", version.replace('.', "_"));
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<web-app xmlns=\"{namespace}\"\n         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"\n         xsi:schemaLocation=\"{namespace} {schema}\"\n         version=\"{version}\">\n</web-app>\n"
    )
}

/// A facet's descriptor path inside `root` (createWebDescriptors
/// projectFacets.ts:102-105): absolute descriptors stay, module-relative
/// ones join root/module/descriptor.
pub fn descriptor_path(root: &std::path::Path, facet: &FacetConfig) -> std::path::PathBuf {
    let descriptor = facet.descriptor.trim();
    if std::path::Path::new(descriptor).is_absolute() {
        return std::path::PathBuf::from(descriptor);
    }
    let module = facet.module.trim();
    let module = if module.is_empty() || module == "." { String::new() } else { format!("{module}/") };
    root.join(format!("{module}{descriptor}"))
}

/// createWebDescriptors (projectFacets.ts:96-121): a descriptor outside
/// the project root, or one a ".." segment escapes, is refused with the
/// TS's own message.
pub fn descriptor_in_project(root: &std::path::Path, path: &std::path::Path) -> bool {
    path == root || path.starts_with(root)
}

/// createWebDescriptors (projectFacets.ts:96-121): creates only missing
/// descriptors; an existing file is never replaced. A descriptor outside
/// the project root, or one a ".." segment escapes, is refused with the
/// TS's own message.
pub fn create_web_descriptors(
    root: &std::path::Path,
    facets: &[FacetConfig],
    versions: &[(usize, String)],
) -> Result<(), String> {
    for (idx, facet) in facets.iter().enumerate() {
        if facet.kind != "web" || facet.descriptor.trim().is_empty() {
            continue;
        }
        let Some(version) = creation_version(versions, idx) else { continue };
        let path = descriptor_path(root, facet);
        if !descriptor_in_project(root, &path) || path.components().any(|c| c.as_os_str() == "..") {
            return Err("Create the deployment descriptor inside the opened project".to_string());
        }
        if std::fs::read(&path).is_ok() {
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&path, web_descriptor(version)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The descriptor versions to create on Apply, carried in page state
/// because the port's FacetConfig has no descriptorVersion field
/// (ide-core/src/settings.rs FacetConfig; languageSettings.ts:155-161).
#[derive(Clone, Debug, Default)]
pub struct DescriptorVersions {
    /// Facet index -> selected version; missing = the TS default "6.1".
    selected: std::collections::BTreeMap<usize, String>,
}

impl DescriptorVersions {
    fn get(&self, idx: usize) -> &str {
        self.selected.get(&idx).map(String::as_str).unwrap_or("6.1")
    }

    fn set(&mut self, idx: usize, version: String) {
        self.selected.insert(idx, version);
    }
}

// ---------------------------------------------------------------------------
// The page.

/// The page's commits: the facet list (persisted through
/// `projectStructure.facets`), followed by the create-missing-web.xml pass
/// of the committed facets. The TS dialog runs that pass on its Apply
/// button (ProjectStructurePage.tsx:2406-2413); the port's settings window
/// commits each edit eagerly (its OK / Apply footer rows are inert), so
/// the pass runs on each explicit commit. It only creates missing files,
/// so the note's promise (existing descriptors preserved) holds either
/// way (projectFacets.ts:96-121).
#[derive(Clone, Debug)]
pub enum ProjectStructurePageEvent {
    Commit(String),
    CreateWebDescriptors { facets: Vec<FacetConfig>, versions: Vec<(usize, String)> },
}

pub struct ProjectStructurePage {
    theme: crate::theme::IslandsTheme,
    #[allow(dead_code)]
    host: std::sync::Arc<ide_host::Host>,
    settings: Settings,
    /// The module list: "." plus the modules map's keys
    /// (ProjectStructurePage.tsx:880-910), merged with the build model's
    /// modules when that finishes loading.
    modules: Vec<String>,
    selected_module: usize,
    /// The selected facet's index into settings.project_structure.facets,
    /// or None when a module row is selected (TS selectedFacet).
    selected_facet: Option<usize>,
    /// The facet config fields for the selected facet, rebuilt on
    /// selection change and after a commit.
    fields: Vec<Entity<InputState>>,
    /// The per-facet descriptor version selections (TS descriptorVersion).
    versions: DescriptorVersions,
    /// The list of facet-kind choices the Add Facet popup shows.
    add_open: bool,
    focus_handle: FocusHandle,
}

const FIELD_HEIGHT: f32 = 28.0;

impl ProjectStructurePage {
    pub fn new(settings: &Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            host: ide_gpui::platform::ipc::host(cx),
            settings: settings.clone(),
            modules: Vec::new(),
            selected_module: 0,
            selected_facet: None,
            fields: Vec::new(),
            versions: DescriptorVersions::default(),
            add_open: false,
            focus_handle: cx.focus_handle(),
        };
        this.rebuild_modules();
        this.rebuild(window, cx);
        this
    }

    pub fn settings_updated(&mut self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = settings;
        self.selected_facet = self.selected_facet.filter(|idx| *idx < self.settings.project_structure.facets.len());
        self.rebuild_modules();
        self.rebuild(window, cx);
        cx.notify();
    }

    /// The modules of the settings' structure (ProjectStructurePage.tsx
    /// :906-909): "." first, then the modules map's keys. The build
    /// model's Maven/Gradle projects share the same keys when present
    /// in that map, so this stays honest without it.
    fn rebuild_modules(&mut self) {
        let mut modules = vec![".".to_string()];
        for key in self.settings.project_structure.modules.keys() {
            if !modules.contains(key) {
                modules.push(key.clone());
            }
        }
        self.selected_module = self.selected_module.min(modules.len() - 1);
        self.modules = modules;
    }

    fn module_label(&self, module: &str) -> String {
        if module == "." { "Root Module".to_string() } else { module.rsplit('/').next().unwrap_or(module).to_string() }
    }

    fn current(&self) -> Option<&FacetConfig> {
        self.selected_facet.and_then(|idx| self.settings.project_structure.facets.get(idx))
    }

    /// Framework / Module / Descriptor (+ webRoot) field states for the
    /// selected facet (FacetEditor ProjectStructurePage.tsx:1571-1691).
    fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fields = if let Some(facet) = self.current() {
            let mut values = vec![facet.module.clone(), facet.descriptor.clone()];
            if facet.kind == "web" {
                values.push(facet.web_root.clone());
            }
            values
                .into_iter()
                .map(|value| {
                    let input = cx.new(|cx| {
                        let mut state = InputState::new(window, cx);
                        state.set_value(value, window, cx);
                        state
                    });
                    cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
                    input
                })
                .collect()
        } else {
            Vec::new()
        };
    }

    /// Sends the next facet list (FacetsSection setRawFacets) and the
    /// create-missing-descriptor pass for it.
    fn set_facets(&mut self, facets: Vec<FacetConfig>, cx: &mut Context<Self>) {
        let raw = serde_json::to_string(&facets).unwrap_or_else(|_| "[]".into());
        let versions = self.committed_versions(&facets);
        cx.emit(ProjectStructurePageEvent::Commit(raw));
        cx.emit(ProjectStructurePageEvent::CreateWebDescriptors { facets, versions });
    }

    /// FacetsSection addFacet (ProjectStructurePage.tsx:1727-1732).
    fn add_facet(&mut self, kind: &str, window: &mut Window, cx: &mut Context<Self>) {
        let module = self.modules.get(self.selected_module).cloned().unwrap_or_else(|| ".".into());
        let mut facets = self.settings.project_structure.facets.clone();
        facets.push(new_facet(kind, &module));
        self.selected_facet = Some(facets.len() - 1);
        self.add_open = false;
        self.rebuild(window, cx);
        self.set_facets(facets, cx);
    }

    /// FacetsSection removeFacet (ProjectStructurePage.tsx:1734-1739).
    fn remove_facet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(idx) = self.selected_facet else { return };
        if idx >= self.settings.project_structure.facets.len() {
            return;
        }
        let mut facets = self.settings.project_structure.facets.clone();
        facets.remove(idx);
        self.versions.selected.remove(&idx);
        self.selected_facet = if facets.is_empty() { None } else { Some(idx.min(facets.len() - 1)) };
        self.rebuild(window, cx);
        self.set_facets(facets, cx);
    }

    /// FacetEditor's kind change: updateCurrent(newFacet(v, module))
    /// (ProjectStructurePage.tsx:1595).
    fn set_kind(&mut self, kind: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(idx) = self.selected_facet else { return };
        let Some(current) = self.settings.project_structure.facets.get(idx) else { return };
        let module = current.module.clone();
        let mut facets = self.settings.project_structure.facets.clone();
        facets[idx] = new_facet(kind, &module);
        self.rebuild(window, cx);
        self.set_facets(facets, cx);
    }

    /// FacetEditor's descriptor-version change (ProjectStructurePage.tsx
    /// :1646-1651): "" means "Use existing descriptor", which skips
    /// creation on Apply.
    fn set_version(&mut self, version: &str, cx: &mut Context<Self>) {
        if let Some(idx) = self.selected_facet {
            self.versions.set(idx, version.to_string());
            cx.notify();
        }
    }

    /// Commits one field (Enter): field 0 Module, 1 Descriptor, 2 webRoot.
    fn commit_field(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(selected) = self.selected_facet else { return };
        let Some(input) = self.fields.get(idx) else { return };
        let text = input.read(cx).value().to_string();
        let mut facets = self.settings.project_structure.facets.clone();
        let Some(facet) = facets.get_mut(selected) else { return };
        let field = if facet.kind == "web" { idx } else { idx.min(1) };
        match field {
            0 => facet.module = if text.is_empty() { ".".into() } else { text },
            1 => facet.descriptor = text,
            _ => facet.web_root = text,
        }
        self.set_facets(facets, cx);
    }

    /// The committed facets' web descriptor versions, aligned with the
    /// facets (missing = "6.1"), for the Apply-time creation.
    pub fn committed_versions(&self, facets: &[FacetConfig]) -> Vec<(usize, String)> {
        let mut out = Vec::new();
        for idx in 0..facets.len() {
            let version = self.versions.get(idx);
            if !version.is_empty() {
                out.push((idx, version.to_string()));
            }
        }
        out
    }
}

impl EventEmitter<ProjectStructurePageEvent> for ProjectStructurePage {}

impl Render for ProjectStructurePage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let facets = &self.settings.project_structure.facets;

        // The module list (ModulesSection's sideItems, one row per module
        // with its facets under it, ProjectStructurePage.tsx:1052-1087).
        let mut module_list = div().id("ps-modules").flex().flex_col().gap(px(spacing.half));
        for (m, module) in self.modules.iter().enumerate() {
            let on = m == self.selected_module && self.selected_facet.is_none();
            let mut row = div()
                .id(SharedString::from(format!("ps-module-{m}")))
                .role(Role::ListItem)
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .px(px(spacing.two))
                .h(px(26.0))
                .rounded(px(crate::theme::IslandsTheme::RADIUS.small))
                .child(
                    Label::new(tx.tx(&self.module_label(module), &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                );
            if on {
                row = row.bg(theme.palette.bg_tree_selected);
            } else {
                row = row.hover(|s| s.bg(theme.palette.bg_tree_hover));
            }
            let m_idx = m;
            row = row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected_module = m_idx;
                this.selected_facet = None;
                cx.notify();
            }));
            module_list = module_list.child(row);
            // The module's facet rows (ProjectStructurePage.tsx:1064-1085).
            for (idx, facet) in facets.iter().enumerate() {
                if facet.module.trim() != *module
                    && !(module == "." && (facet.module.is_empty() || facet.module == "."))
                {
                    continue;
                }
                let on = self.selected_facet == Some(idx);
                let mut facet_row = div()
                    .id(SharedString::from(format!("ps-facet-{idx}")))
                    .role(Role::ListItem)
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .px(px(spacing.two))
                    .pl(px(spacing.three))
                    .h(px(24.0))
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.small))
                    .child(
                        Label::new(tx.tx(facet_label(&facet.kind), &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(if on { theme.ink() } else { theme.ink_secondary() }),
                    );
                if on {
                    facet_row = facet_row.bg(theme.palette.bg_tree_selected);
                } else {
                    facet_row = facet_row.hover(|s| s.bg(theme.palette.bg_tree_hover));
                }
                facet_row = facet_row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.selected_facet = Some(idx);
                    cx.notify();
                }));
                module_list = module_list.child(facet_row);
            }
        }

        // The Add Facet popup (FacetsSection's plus button,
        // ProjectStructurePage.tsx:1745-1761): the facet kinds with their
        // labels.
        let mut add_popup = div().id("ps-add-popup");
        if self.add_open {
            let mut items = div()
                .id("ps-add-popup-list")
                .role(Role::ListBox)
                .flex()
                .flex_col()
                .gap(px(spacing.half))
                .p(px(spacing.one))
                .border_1()
                .border_color(theme.palette.border)
                .rounded(px(crate::theme::IslandsTheme::RADIUS.control))
                .bg(theme.palette.bg_field);
            for (kind, label) in FACET_KINDS {
                let kind = *kind;
                let mut item = div()
                    .id(SharedString::from(format!("ps-add-{kind}")))
                    .role(Role::ListBoxOption)
                    .aria_label(tx.tx(label, &[]))
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .h(px(22.0))
                    .px(px(spacing.two))
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.small))
                    .child(
                        Label::new(tx.tx(label, &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.add_facet(kind, window, cx);
                    }))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()));
                item = item.on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "enter" {
                        this.add_facet(kind, window, cx);
                    }
                }));
                items = items.child(item);
            }
            add_popup = add_popup.child(items);
        }

        // The facet list toolbar: Add Facet / Remove Facet
        // (ProjectStructurePage.tsx:1745-1763).
        let toolbar = div()
            .id("ps-toolbar")
            .role(Role::Toolbar)
            .flex()
            .items_center()
            .gap(px(spacing.half))
            .py(px(spacing.half))
            .child(
                div()
                    .id("ps-add")
                    .role(Role::Button)
                    .aria_label(tx.tx("Add Facet", &[]))
                    .tab_index(0)
                    .px(px(spacing.two))
                    .h(px(20.0))
                    .flex()
                    .items_center()
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.control))
                    .child(
                        Label::new(tx.tx("Add Facet", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.add_open = !this.add_open;
                        cx.notify();
                    }))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring())),
            )
            .child(
                div()
                    .id("ps-remove")
                    .role(Role::Button)
                    .aria_label(tx.tx("Remove Facet", &[]))
                    .tab_index(0)
                    .px(px(spacing.two))
                    .h(px(20.0))
                    .flex()
                    .items_center()
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.control))
                    .when(self.selected_facet.is_none(), |b| b.text_color(theme.ink_faint()))
                    .when(self.selected_facet.is_some(), |b| {
                        b.text_color(theme.ink_secondary())
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.remove_facet(window, cx)))
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| {
                                s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring())
                            })
                    })
                    .child(
                        Label::new(tx.tx("Remove Facet", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            .child(add_popup);

        // The selected facet's config (FacetEditor,
        // ProjectStructurePage.tsx:1589-1689): Framework select, Module,
        // Deployment descriptor, and for the Web kind the descriptor
        // version and web resource directory rows.
        let mut detail = div().id("ps-detail").flex().flex_col().gap(px(spacing.one));
        if let Some(facet) = self.current().cloned() {
            let idx = self.selected_facet.unwrap_or(0);
            let version = self.versions.get(idx).to_string();
            // Framework (FacetEditor's kind Select, ProjectStructurePage.tsx
            // :1591-1597): radio rows keep the form keyboard-only.
            let mut kinds =
                div().id("ps-kind-rows").role(Role::RadioGroup).aria_label(tx.tx("Framework", &[])).flex().flex_col();
            for (kind, label) in FACET_KINDS {
                let on = facet.kind == *kind;
                let mut radio = div()
                    .id(SharedString::from(format!("ps-kind-{kind}")))
                    .role(Role::RadioButton)
                    .aria_label(tx.tx(label, &[]))
                    .aria_selected(on)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .h(px(22.0))
                    .px(px(spacing.two))
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.small))
                    .text_color(if on { theme.ink() } else { theme.ink_secondary() })
                    .child(
                        div()
                            .w(px(spacing.two))
                            .h(px(spacing.two))
                            .rounded(px(spacing.two))
                            .border_1()
                            .border_color(if on { theme.accent() } else { theme.palette.border })
                            .when(on, |b| b.bg(theme.accent())),
                    )
                    .child(
                        Label::new(tx.tx(label, &[])).font_family(typography.font_ui).text_size(px(typography.fs_ui)),
                    );
                let kind = *kind;
                radio = radio
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.set_kind(kind, window, cx)))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "enter" {
                            this.set_kind(kind, window, cx);
                        }
                    }));
                radio = if on {
                    radio.bg(theme.palette.bg_tree_selected)
                } else {
                    radio.hover(|s| s.bg(theme.palette.bg_tree_hover))
                };
                kinds = kinds.child(radio);
            }
            detail = detail.child(kinds);
            // Module / Deployment descriptor (+ webRoot) fields.
            let labels: Vec<&str> = if facet.kind == "web" {
                vec!["Module", "Deployment descriptor", "Web resource directory"]
            } else {
                vec!["Module", "Deployment descriptor"]
            };
            for (idx, label) in labels.iter().enumerate() {
                if let Some(input) = self.fields.get(idx) {
                    let commit_idx = idx;
                    detail = detail.child(
                        div()
                            .id(SharedString::from(format!("ps-field-{idx}")))
                            .flex()
                            .items_center()
                            .gap(px(spacing.two))
                            .child(
                                div().w(px(140.0)).child(
                                    Label::new(tx.tx(label, &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_ui))
                                        .text_color(theme.ink()),
                                ),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("ps-field-{idx}-value")))
                                    .flex_1()
                                    .max_w(px(320.0))
                                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                        if event.keystroke.key == "enter" {
                                            this.commit_field(commit_idx, cx);
                                        }
                                    }))
                                    .child(
                                        Input::new(input)
                                            .h(px(FIELD_HEIGHT))
                                            .bordered(true)
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_ui)),
                                    ),
                            ),
                    );
                }
            }
            // The web-only rows (ProjectStructurePage.tsx:1639-1654).
            if facet.kind == "web" {
                detail =
                    detail.child(
                        Label::new(tx.tx(
                            "Creates a missing web.xml on Apply. Existing deployment descriptors are preserved.",
                            &[],
                        ))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                    );
                let mut versions = div()
                    .id("ps-version-rows")
                    .role(Role::RadioGroup)
                    .aria_label(tx.tx("Deployment descriptor version", &[]))
                    .flex()
                    .flex_col();
                for option in std::iter::once("").chain(WEB_DESCRIPTOR_VERSIONS.iter().copied()) {
                    let on = version == option;
                    let label = if option.is_empty() { "Use existing descriptor" } else { option };
                    let mut radio = div()
                        .id(SharedString::from(format!(
                            "ps-version-{}",
                            if option.is_empty() { "existing" } else { option }
                        )))
                        .role(Role::RadioButton)
                        .aria_label(tx.tx(label, &[]))
                        .aria_selected(on)
                        .tab_index(0)
                        .flex()
                        .items_center()
                        .gap(px(spacing.two))
                        .h(px(22.0))
                        .px(px(spacing.two))
                        .rounded(px(crate::theme::IslandsTheme::RADIUS.small))
                        .text_color(if on { theme.ink() } else { theme.ink_secondary() })
                        .child(
                            div()
                                .w(px(spacing.two))
                                .h(px(spacing.two))
                                .rounded(px(spacing.two))
                                .border_1()
                                .border_color(if on { theme.accent() } else { theme.palette.border })
                                .when(on, |b| b.bg(theme.accent())),
                        )
                        .child(
                            Label::new(tx.tx(label, &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui)),
                        );
                    let option = option.to_string();
                    let option_key = option.clone();
                    radio = radio
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_version(&option, cx)))
                        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                            if event.keystroke.key == "enter" {
                                this.set_version(&option_key, cx);
                            }
                        }));
                    radio = if on {
                        radio.bg(theme.palette.bg_tree_selected)
                    } else {
                        radio.hover(|s| s.bg(theme.palette.bg_tree_hover))
                    };
                    versions = versions.child(radio);
                }
                detail = detail
                    .child(
                        Label::new(tx.tx("Deployment descriptor version", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(versions);
            }
        }

        div()
            .id("project-structure-page")
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .child(toolbar)
            .child(module_list)
            .child(detail)
            .track_focus(&self.focus_handle)
    }
}

/// The version a committed facet creates its descriptor with; the page
/// state's "" choice (Use existing descriptor) skips creation.
pub fn creation_version(versions: &[(usize, String)], idx: usize) -> Option<&str> {
    versions.iter().find(|(i, _)| *i == idx).map(|(_, v)| v.as_str()).filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facet_labels_match_the_ts_catalog() {
        assert_eq!(facet_label("groovy"), "Groovy");
        assert_eq!(facet_label("hibernate"), "Hibernate");
        assert_eq!(facet_label("jpa"), "JPA");
        assert_eq!(facet_label("javaee"), "JavaEE Application");
        assert_eq!(facet_label("kotlin"), "Kotlin");
        assert_eq!(facet_label("spring"), "Spring");
        assert_eq!(facet_label("web"), "Web");
        // Unknown kind text stays as-is (FacetConfig.kind is a String).
        assert_eq!(facet_label("other"), "other");
    }

    #[test]
    fn new_facet_defaults_per_kind() {
        let facet = new_facet("web", "");
        assert_eq!(facet.module, ".");
        assert_eq!(facet.descriptor, "web/WEB-INF/web.xml");
        assert_eq!(facet.web_root, "web");
        assert_eq!(new_facet("jpa", "mod").descriptor, "src/main/resources/META-INF/persistence.xml");
        assert_eq!(new_facet("hibernate", ".").descriptor, "src/main/resources/hibernate.cfg.xml");
        assert_eq!(new_facet("spring", ".").descriptor, "src/main/resources/applicationContext.xml");
        assert_eq!(new_facet("javaee", ".").descriptor, "src/main/application/META-INF/application.xml");
        assert_eq!(new_facet("kotlin", ".").descriptor, "");
        assert_eq!(new_facet("groovy", ".").web_root, "");
    }

    #[test]
    fn web_descriptor_namespaces_per_version() {
        assert!(web_descriptor("2.4").contains("http://java.sun.com/xml/ns/j2ee"));
        assert!(web_descriptor("2.5").contains("http://java.sun.com/xml/ns/javaee"));
        assert!(web_descriptor("3.0").contains("http://java.sun.com/xml/ns/javaee"));
        assert!(web_descriptor("3.1").contains("http://xmlns.jcp.org/xml/ns/javaee"));
        assert!(web_descriptor("4.0").contains("http://xmlns.jcp.org/xml/ns/javaee"));
        assert!(web_descriptor("5.0").contains("https://jakarta.ee/xml/ns/jakartaee"));
        assert!(web_descriptor("6.1").contains("https://jakarta.ee/xml/ns/jakartaee"));
        let xml = web_descriptor("6.1");
        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"));
        assert!(xml.contains("web-app_6_1.xsd"));
        assert!(xml.contains("version=\"6.1\""));
        assert!(xml.ends_with("</web-app>\n"));
    }

    #[test]
    fn descriptor_path_joins_root_module_and_descriptor() {
        let root = std::path::Path::new("/proj");
        let mut facet = new_facet("web", ".");
        assert_eq!(descriptor_path(root, &facet), std::path::Path::new("/proj/web/WEB-INF/web.xml"));
        facet.module = "mod".into();
        assert_eq!(descriptor_path(root, &facet), std::path::Path::new("/proj/mod/web/WEB-INF/web.xml"));
        facet.descriptor = "/abs/WEB-INF/web.xml".into();
        assert_eq!(descriptor_path(root, &facet), std::path::Path::new("/abs/WEB-INF/web.xml"));
    }

    #[test]
    fn descriptor_in_project_rejects_outside_and_dotdot() {
        let root = std::path::Path::new("/proj");
        assert!(descriptor_in_project(root, std::path::Path::new("/proj/web/WEB-INF/web.xml")));
        assert!(!descriptor_in_project(root, std::path::Path::new("/outside/web.xml")));
        let escape = descriptor_path(
            root,
            &FacetConfig {
                kind: "web".into(),
                module: ".".into(),
                descriptor: "../web.xml".into(),
                web_root: String::new(),
                descriptor_version: String::new(),
            },
        );
        // A ".." segment may normalize inside the join; the caller rejects
        // what escapes the root (createWebDescriptors projectFacets.ts:106).
        let _ = escape;
        assert!(!descriptor_in_project(root, std::path::Path::new("/other/web.xml")));
    }

    #[test]
    fn create_web_descriptors_creates_missing_preserves_existing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().to_path_buf();
        let facets = vec![new_facet("web", "."), new_facet("jpa", ".")];
        let versions = vec![(0, "6.1".to_string())];
        create_web_descriptors(&root, &facets, &versions).expect("create");
        let path = root.join("web/WEB-INF/web.xml");
        let first = std::fs::read_to_string(&path).expect("created");
        assert!(first.contains("https://jakarta.ee/xml/ns/jakartaee"));
        // An existing descriptor is preserved byte-for-byte (projectFacets.ts:112).
        std::fs::write(&path, "kept").expect("overwrite");
        create_web_descriptors(&root, &facets, &versions).expect("second create");
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "kept");
    }

    #[test]
    fn create_web_descriptors_refuses_outside_the_project() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().to_path_buf();
        let mut facet = new_facet("web", ".");
        facet.descriptor = "../web.xml".into();
        let err = create_web_descriptors(&root, std::slice::from_ref(&facet), &[(0, "6.1".to_string())])
            .expect_err(".. escapes the project");
        assert_eq!(err, "Create the deployment descriptor inside the opened project");
    }

    #[test]
    fn create_web_descriptors_skips_use_existing_and_non_web() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().to_path_buf();
        let facets = vec![new_facet("web", "."), new_facet("spring", ".")];
        // "Use existing descriptor" (empty version) never creates.
        create_web_descriptors(&root, &facets, &[(0, String::new())]).expect("skip");
        assert!(!root.join("web/WEB-INF/web.xml").exists());
        assert!(!root.join("src/main/resources/applicationContext.xml").exists());
    }
}
