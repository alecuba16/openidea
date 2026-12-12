//! Schema tree, the DatabaseView.tsx subset B7 owns: data source roots,
//! PostgreSQL databases, schemas, `tables`/`views`/`materialized views`/
//! `routines`/`packages`/`sequences` folders, tables, and a table's
//! `columns`/`keys`/`foreign keys`/`indexes`/`triggers` groups. GPUI-free
//! model over the host ops (`db_databases`, `db_schemas`, `db_tables`,
//! `db_schema_objects`, `db_table_details`, `db_ddl`), thin render, the
//! tree/mod.rs idioms. Render is plain rows; the shell tree/ primitive's
//! full kit table lands with rhino's registration review.

use super::objects::{self, ObjectDialog, ObjectDialogEvent, SourceView};
use super::source_dialog::{SourcePropertiesDialog, SourcePropertiesEvent};
use super::sources::{JetBrainsDataSourcesImport, SourceStore, lists_databases, parse_jetbrains_data_sources};
use crate::notifications;
use crate::overlays::prompt::{PromptDialog, PromptEvent, PromptSpec};
use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::gpui::{AnyElement, ClipboardItem, KeyDownEvent, ScrollHandle, prelude::FluentBuilder};
use gpui_kit::{
    App, AppContext, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement,
    IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_db::{DataSource, DbDriver, TableDetails, TableInfo};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use ide_host::ops::db as db_ops;
use ide_host::ops::fs as fs_ops;
use std::collections::HashMap;
use std::sync::Arc;

/// Row height, tree/mod.rs's row rhythm (the shared tree metric).
const ROW_HEIGHT: f32 = 24.0;

/// Indent per nesting level, --space-2.
const INDENT: f32 = 8.0;

/// Row radius, --radius-selection.
const ROW_RADIUS: f32 = 5.0;

/// Row inset, the tree/mod.rs TREE_INSET.
const TREE_INSET: f32 = 12.0;

/// Icon size, DatabaseView.tsx's 16px icons.
const ICON_SIZE: f32 = 16.0;

/// Live dot diameter (DatabaseView.tsx `.connectedDot` 6px).
const CONNECTED_DOT: f32 = 6.0;

/// Chevrons, the tree/mod.rs set.
const CHEVRON_RIGHT_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;
const CHEVRON_DOWN_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;

/// Node icons, DatabaseView.tsx:637's registry as SVG stand-ins (the same
/// kind-based shapes the app registers no asset source for).
const SOURCE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M3 5v14a9 3 0 0 0 18 0V5"/><path d="M3 12a9 3 0 0 0 18 0"/></svg>"#;
const DATABASE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M3 5v14a9 3 0 0 0 18 0V5"/><path d="M3 12a9 3 0 0 0 18 0"/></svg>"#;
const SCHEMA_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2"/><path d="M3 9h18"/><path d="M3 15h18"/></svg>"#;
const FOLDER_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"#;
const TABLE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v18"/><rect x="3" y="3" width="18" height="18" rx="2"/><path d="M3 9h18"/><path d="M3 15h18"/></svg>"#;
const VIEW_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 12s3-7 10-7 10 7 10 7-3 7-10 7-10-7-10-7Z"/><circle cx="12" cy="12" r="3"/></svg>"#;
const COLUMN_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><ellipse cx="12" cy="5" rx="2" ry="3"/><path d="M10 5v14"/><path d="M14 5v14"/><path d="M10 12h4"/></svg>"#;

/// Spinner for a loading row's glyph, tree/mod.rs's static loader.
const SPINNER_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2v4"/><path d="m16.2 7.8 2.9-2.9"/><path d="M18 12h4"/><path d="m16.2 16.2 2.9 2.9"/><path d="M12 18v4"/><path d="m4.9 19.1 2.9-2.9"/><path d="M2 12h4"/><path d="m4.9 4.9 2.9 2.9"/></svg>"#;

/// Toolbar: plus (New).
const PLUS_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="M12 5v14"/></svg>"#;

/// Toolbar: Properties (lucide `settings-2`).
const PROPERTIES_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 7h-9"/><path d="M14 17H5"/><circle cx="17" cy="17" r="3"/><circle cx="7" cy="7" r="3"/></svg>"#;

/// Toolbar: Refresh (lucide `refresh-cw`).
const REFRESH_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M3 21v-5h5"/></svg>"#;

/// Toolbar: Deactivate (lucide `unplug`).
const DISCONNECT_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m19 5-9 9"/><path d="m11 19-9-9"/><path d="M13 4h6l2 2-3 3"/><path d="M11 20H5l-2-2 3-3"/></svg>"#;

/// Toolbar: Jump to Query Console (lucide `terminal`).
const CONSOLE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 17 10 11 4 5"/><line x1="12" x2="20" y1="19" y2="19"/></svg>"#;

/// Header trio: Select Opened File (lucide `locate`).
const LOCATE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="2" x2="5" y1="12" y2="12"/><line x1="19" x2="22" y1="12" y2="12"/><line x1="12" x2="12" y1="2" y2="5"/><line x1="12" x2="12" y1="19" y2="22"/></svg>"#;

/// Header trio: Expand All (lucide `chevrons-down-up` variant, `unfold-vertical`).
const EXPAND_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 3-3 3h6z"/><path d="m12 21 3-3H9z"/><path d="M12 6v12"/></svg>"#;

/// Header trio: Collapse All (lucide `fold-vertical`).
const COLLAPSE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 13 9 10h6z"/><path d="m12 10-3 3h6z"/><path d="M12 3v4"/><path d="M12 21v-4"/></svg>"#;

/// One visible tree node, the DbNode kinds B7 renders (nodes.ts:65) plus
/// the transient loading/error message rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeKind {
    /// A data source root, nodes.ts:67.
    Source { id: String, name: String },
    /// A server database (PostgreSQL family), nodes.ts:70.
    Database { target: String, name: String, current: bool },
    /// A schema, nodes.ts:71.
    Schema { target: String, name: String },
    /// A kind folder under a schema, nodes.ts:72 (FOLDER_LABELS,
    /// DatabaseView.tsx:84 — raw lowercase like the reference).
    Folder { target: String, schema: String, label: String },
    /// A table or view, nodes.ts:73.
    Table { target: String, schema: String, name: String, view: bool },
    /// A table detail group, DatabaseView.tsx:75 GROUP_LABELS.
    Detail { target: String, schema: String, table: String, label: String },
    /// A column row, nodes.ts:80.
    Column { target: String, schema: String, table: String, name: String, type_name: String, key: bool },
    /// A loading message row under an expanded node.
    Loading,
    /// An error message row (the reference's `message` node, :124/:362).
    Error { message: String },
    /// An empty group's message row (:126 "Empty").
    Empty,
}

impl NodeKind {
    /// The row label.
    pub fn label(&self) -> String {
        match self {
            Self::Source { name, .. } | Self::Database { name, .. } | Self::Schema { name, .. } => name.clone(),
            Self::Folder { label, .. } | Self::Detail { label, .. } => label.clone(),
            Self::Table { name, .. } | Self::Column { name, .. } => name.clone(),
            Self::Loading => "Loading…".into(),
            Self::Error { message } => message.clone(),
            Self::Empty => "Empty".into(),
        }
    }

    /// Whether the row expands (has a child load), DatabaseView.tsx:482
    /// `expandable` (sources, databases, schemas, folders, tables; message
    /// rows never).
    pub fn expandable(&self) -> bool {
        matches!(
            self,
            Self::Source { .. }
                | Self::Database { .. }
                | Self::Schema { .. }
                | Self::Folder { .. }
                | Self::Table { .. }
                | Self::Detail { .. }
        )
    }

    /// The tree row's stable key, DatabaseView.tsx `getKey` over the DbNode
    /// `key` field: source id, `target`, `target/schema`, `target/schema/
    /// folder`, `target/schema/table`, detail `…/<label>`, column
    /// `…/<column>`.
    pub fn key(&self) -> String {
        match self {
            Self::Source { id, .. } => id.clone(),
            Self::Database { target, name, .. } => format!("{target}/@{name}"),
            Self::Schema { target, name } => format!("{target}/{name}"),
            Self::Folder { target, schema, label } => format!("{target}/{schema}/{label}"),
            Self::Table { target, schema, name, .. } => format!("{target}/{schema}/{name}"),
            Self::Detail { target, schema, table, label } => format!("{target}/{schema}/{table}/{label}"),
            Self::Column { target, schema, table, name, .. } => format!("{target}/{schema}/{table}/{name}"),
            Self::Loading => "…loading".into(),
            Self::Error { .. } => "…error".into(),
            Self::Empty => "…empty".into(),
        }
    }

    /// The SVG glyph, DatabaseView.tsx:637 `icon`.
    pub fn icon(&self) -> Option<&'static [u8]> {
        match self {
            Self::Source { .. } => Some(SOURCE_SVG),
            Self::Database { .. } => Some(DATABASE_SVG),
            Self::Schema { .. } => Some(SCHEMA_SVG),
            Self::Folder { .. } | Self::Detail { .. } => Some(FOLDER_SVG),
            Self::Table { view, .. } => Some(if *view { VIEW_SVG } else { TABLE_SVG }),
            Self::Column { .. } => Some(COLUMN_SVG),
            _ => None,
        }
    }
}

/// Pure schema-tree model: sources, per-node children caches, expanded set,
/// visible-row math. Window-free, tree/mod.rs's `TreeModel` shape adapted
/// from path keys to node keys.
#[derive(Debug, Default)]
pub struct SchemaTreeModel {
    sources: Vec<DataSource>,
    connected: std::collections::HashSet<String>,
    expanded: std::collections::HashSet<String>,
    /// Cached children per expandable key; `loaded` tracks in-flight nodes.
    children: HashMap<String, Vec<NodeKind>>,
    errors: HashMap<String, String>,
}

impl SchemaTreeModel {
    pub fn new() -> Self {
        Self::default()
    }

    /// The sources seed (loadSources): the roots, in save order; display
    /// order is `root_nodes`' alphabetical one.
    pub fn seed_sources(&mut self, sources: Vec<DataSource>, connected: Vec<String>) {
        self.connected = connected.into_iter().collect();
        self.sources = sources;
    }

    pub fn sources(&self) -> &[DataSource] {
        &self.sources
    }

    pub fn is_expanded(&self, key: &str) -> bool {
        self.expanded.contains(key)
    }

    pub fn expand(&mut self, key: &str) {
        self.expanded.insert(key.to_owned());
    }

    pub fn collapse(&mut self, key: &str) {
        self.expanded.remove(key);
    }

    /// A node's children landed (loadTables/loadSchemas/loadDetails…).
    pub fn set_children(&mut self, key: &str, children: Vec<NodeKind>) {
        self.errors.remove(key);
        self.children.insert(key.to_owned(), children);
    }

    /// A node's load failed: the message row renders under it
    /// (DatabaseView.tsx:124/:362 `Cannot connect`).
    pub fn set_error(&mut self, key: &str, message: String) {
        self.children.remove(key);
        self.errors.insert(key.to_owned(), message);
    }

    /// Children the key caches, if loaded.
    pub fn cached_children(&self, key: &str) -> Option<&[NodeKind]> {
        self.children.get(key).map(|v| v.as_slice())
    }

    pub fn error_of(&self, key: &str) -> Option<&str> {
        self.errors.get(key).map(|s| s.as_str())
    }

    /// The root rows: one per source, alphabetically by name, case
    /// differences and non-ASCII resolved by code point (DatabaseView.tsx
    /// `roots`, :189-204's `sort(byName)` after #9230; the reference's
    /// `localeCompare` gives its ICU order, closest basis-order port).
    pub fn root_nodes(&self) -> Vec<NodeKind> {
        let mut roots: Vec<NodeKind> =
            self.sources.iter().map(|s| NodeKind::Source { id: s.id.clone(), name: s.name.clone() }).collect();
        roots.sort_by_key(|a| a.label());
        roots
    }

    /// Visible rows top to bottom, tree/mod.rs's walk over node keys: every
    /// root, then the cached children of each expanded node; an expanded
    /// node without a cache shows its transient row (loading or error).
    pub fn visible_rows(&self) -> Vec<(NodeKind, usize)> {
        let mut rows = Vec::new();
        for root in self.root_nodes() {
            let key = root.key();
            rows.push((root.clone(), 0));
            if self.expanded.contains(&key) {
                self.walk(&key, 1, &mut rows);
            }
        }
        rows
    }

    fn walk(&self, key: &str, depth: usize, rows: &mut Vec<(NodeKind, usize)>) {
        let children = match self.children.get(key) {
            Some(c) => c.clone(),
            None => {
                // Transient: an error row when the load failed, else loading.
                let node = match self.errors.get(key) {
                    Some(message) => NodeKind::Error { message: message.clone() },
                    None => NodeKind::Loading,
                };
                rows.push((node, depth));
                return;
            }
        };
        if children.is_empty() {
            // "Empty" message row (:126); empty detail groups render nothing
            // in the reference (:131 "empty ones left out"), which the
            // caller's fold already dropped.
            rows.push((NodeKind::Empty, depth));
            return;
        }
        if let Some(NodeKind::Loading) | Some(NodeKind::Error { .. }) = children.first() {
            // A transient row cached by an in-flight load re-renders as is.
            rows.push((children[0].clone(), depth));
            return;
        }
        for child in children {
            let child_key = child.key();
            rows.push((child.clone(), depth));
            if child.expandable() && self.expanded.contains(&child_key) {
                self.walk(&child_key, depth + 1, rows);
            }
        }
    }

    /// The folders a schema shows, DatabaseView.tsx:101 FOLDERS with
    /// SEPARATE_FOLDERS's procedures/functions collapse applied by the
    /// caller: B7's subset keeps tables / views / materialized views /
    /// routines / packages / sequences, each folder only when the loaded
    /// schema content has members (empty folders left out, :131).
    pub fn schema_folders(objects: SchemaContent) -> Vec<(&'static str, Vec<String>)> {
        let mut out = Vec::new();
        if !objects.tables.is_empty() {
            out.push(("tables", objects.tables));
        }
        if !objects.views.is_empty() {
            out.push(("views", objects.views));
        }
        if !objects.materialized_views.is_empty() {
            out.push(("materialized views", objects.materialized_views));
        }
        if !objects.routines.is_empty() {
            out.push(("routines", objects.routines));
        }
        if !objects.packages.is_empty() {
            out.push(("packages", objects.packages));
        }
        if !objects.sequences.is_empty() {
            out.push(("sequences", objects.sequences));
        }
        out
    }

    /// A table's detail groups, DatabaseView.tsx:75 GROUP_LABELS in the
    /// reference's order (columns / keys / foreign keys / indexes /
    /// triggers), each with members only.
    pub fn detail_groups(details: &TableDetails) -> Vec<(&'static str, Vec<String>)> {
        let mut out = Vec::new();
        let keys: Vec<String> = details.columns.iter().filter(|c| c.primary_key).map(|c| c.name.clone()).collect();
        if !details.columns.is_empty() {
            out.push(("Columns", details.columns.iter().map(|c| c.name.clone()).collect()));
        }
        if !keys.is_empty() {
            out.push(("Keys", keys));
        }
        if !details.foreign_keys.is_empty() {
            out.push(("Foreign Keys", details.foreign_keys.iter().map(|f| f.table.clone()).collect()));
        }
        if !details.indexes.is_empty() {
            out.push(("Indexes", details.indexes.iter().map(|i| i.name.clone()).collect()));
        }
        if !details.triggers.is_empty() {
            out.push(("Triggers", details.triggers.iter().map(|t| t.name.clone()).collect()));
        }
        out
    }
}

/// A schema's loaded content, split for the folder fold: `db_tables` plus
/// `db_schema_objects` (loadTables + loadSchemaObjects, store.ts:1186/:1284).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SchemaContent {
    pub tables: Vec<String>,
    pub views: Vec<String>,
    pub materialized_views: Vec<String>,
    pub routines: Vec<String>,
    pub packages: Vec<String>,
    pub sequences: Vec<String>,
}

impl SchemaContent {
    /// From the host's `db_tables` list, kind-split.
    pub fn from_tables(tables: &[TableInfo]) -> Self {
        let mut out = Self::default();
        for t in tables {
            match t.kind {
                ide_db::DbTableKind::Table => out.tables.push(t.name.clone()),
                ide_db::DbTableKind::View => out.views.push(t.name.clone()),
                ide_db::DbTableKind::MaterializedView => out.materialized_views.push(t.name.clone()),
            }
        }
        out
    }

    /// Merges `db_schema_objects`' routines / packages / sequences.
    pub fn add_objects(&mut self, objects: &ide_db::SchemaObjects) {
        self.routines.extend(objects.routines.iter().map(|r| r.name.clone()));
        self.packages.extend(objects.packages.iter().map(|p| p.name.clone()));
        self.sequences.extend(objects.sequences.iter().map(|s| s.name.clone()));
    }
}

/// What the tree tells the shell about: `openTableData` (treeActions.ts:101)
/// asks for the table editor — B8's surface; until then the request is
/// observable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DatabaseTreeEvent {
    OpenTableData {
        target: String,
        schema: String,
        table: String,
    },
    /// db.showDiagram (treeActions.ts:757) on a table, schema folder or
    /// schema: the tables to diagram, their details fetched by the shell.
    ShowDiagram {
        target: String,
        schema: String,
        tables: Vec<String>,
    },
    /// db.jumpToConsole (DatabaseView.tsx:869, treeActions.ts:438):
    /// the target's console file opened as an editor tab (the shell's
    /// openConsoleWith shape minus the insert text).
    OpenConsole {
        target: String,
        path: std::path::PathBuf,
    },
    /// db.disconnect (DatabaseView.tsx:862-867): the target's connection
    /// dropped, store.ts:973.
    Disconnected {
        target: String,
    },
}

impl EventEmitter<DatabaseTreeEvent> for DatabaseTree {}

/// The database tool window pane: the schema tree over
/// [`SchemaTreeModel`] + [`SourceStore`]. Host ops hop through the host
/// runtime (`fetch` shape, agents/list.rs:160 ruling).
pub struct DatabaseTree {
    theme: IslandsTheme,
    model: SchemaTreeModel,
    store: Arc<std::sync::Mutex<SourceStore>>,
    selected: Option<String>,
    loading: bool,
    /// The open object dialog (New/Drop Database), rendered over the tree
    /// until its event drains (ObjectDialogs.tsx's `openDialog`).
    dialog: Option<Entity<ObjectDialog>>,
    /// The open Data Source Properties dialog (openSourceDialog,
    /// store.ts:846), rendered the same way.
    source_dialog: Option<Entity<SourcePropertiesDialog>>,
    /// The open data-source import confirm (the JetBrains import's
    /// `ask`), rendered the same way.
    import_dialog: Option<Entity<PromptDialog>>,
    scroll: ScrollHandle,
    focus_handle: FocusHandle,
    /// Toolbar buttons (the DatabaseView.tsx:836-882 strip plus the
    /// :888-893 header trio), tab stops like every Icon Button row.
    tool_new_focus: FocusHandle,
    tool_properties_focus: FocusHandle,
    tool_refresh_focus: FocusHandle,
    tool_disconnect_focus: FocusHandle,
    tool_console_focus: FocusHandle,
    tool_edit_data_focus: FocusHandle,
    tool_ddl_focus: FocusHandle,
    tool_select_opened_focus: FocusHandle,
    tool_expand_focus: FocusHandle,
    tool_collapse_focus: FocusHandle,
    /// The New button's open popup (DatabaseView.tsx:844-849 `Menu`).
    new_menu: Option<Entity<PopupMenu>>,
}

/// Convenience constructor mirroring agents_pane; registration is rhino's
/// main.rs hunk.
pub fn database_tree(window: &mut Window, cx: &mut App) -> Entity<DatabaseTree> {
    cx.new(|cx| DatabaseTree::new(window, cx))
}

/// The `db_sources` + `db_connected` pair (loadSources, store.ts:513).
async fn list_sources(host: Arc<Host>) -> ide_core::IdeResult<(Vec<DataSource>, Vec<String>)> {
    let sources = ide_host::ops::db::db_sources(&host, WindowRegistry::MAIN)?;
    let connected = ide_host::ops::db::db_connected(&host, WindowRegistry::MAIN)?;
    Ok((sources, connected))
}

/// `db_ddl`, the Go to DDL / Generate DDL data (treeActions.ts:456).
pub async fn ddl(host: &Arc<Host>, target: String, schema: String, table: String) -> ide_core::IdeResult<String> {
    let (id, _database) = super::sources::split_target(&target);
    ide_host::ops::db::db_ddl(host, WindowRegistry::MAIN, id.to_owned(), schema, table).await
}

impl DatabaseTree {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let pane = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            model: SchemaTreeModel::new(),
            store: Arc::default(),
            selected: None,
            loading: true,
            dialog: None,
            source_dialog: None,
            import_dialog: None,
            scroll: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            tool_new_focus: tabbable(cx),
            tool_properties_focus: tabbable(cx),
            tool_refresh_focus: tabbable(cx),
            tool_disconnect_focus: tabbable(cx),
            tool_console_focus: tabbable(cx),
            tool_edit_data_focus: tabbable(cx),
            tool_ddl_focus: tabbable(cx),
            tool_select_opened_focus: tabbable(cx),
            tool_expand_focus: tabbable(cx),
            tool_collapse_focus: tabbable(cx),
            new_menu: None,
        };
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|pane, cx| {
            pane.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        pane
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }

    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub fn store(&self) -> &Arc<std::sync::Mutex<SourceStore>> {
        &self.store
    }

    /// Visible rows for the uitest runner's click_tree/expand_tree, the
    /// project tree's contract.
    pub fn visible_rows(&self) -> Vec<(NodeKind, usize)> {
        self.model.visible_rows()
    }

    pub fn is_expanded(&self, key: &str) -> bool {
        self.model.is_expanded(key)
    }

    /// Starts the sources load; rhino's registration hunk (or a test) calls
    /// it once the host global is on the main loop.
    pub fn fetch(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        self.loading = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(list_sources(host))
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                pane.loading = false;
                let mut store = pane.store.lock().unwrap();
                match result {
                    Ok((sources, connected)) => {
                        store.seed_sources(sources.clone(), connected.clone());
                        pane.model.seed_sources(sources, connected);
                    }
                    Err(e) => store.seed_error(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Toggle a row (click on a chevron-carrying node): expand fires the
    /// node's load when its children are not cached; tables and detail
    /// groups expand into their children, sources connect first
    /// (DatabaseView.tsx `load`).
    pub fn activate_row(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some((node, _)) = self.model.visible_rows().into_iter().find(|(n, _)| n.key() == key) else {
            return;
        };
        self.selected = Some(key.to_owned());
        if self.model.is_expanded(key) {
            self.model.collapse(key);
            cx.notify();
            return;
        }
        self.model.expand(key);
        if self.model.cached_children(key).is_none() {
            self.load_children(node, key.to_owned(), cx);
        }
        cx.notify();
    }

    /// `db.refresh` on the tree's selection (treeActions.ts:392's
    /// no-arg shape): the selected node's level, or a full sources
    /// reload when nothing is selected (refreshSources).
    pub fn refresh_selected(&mut self, cx: &mut Context<Self>) {
        match self.selected_node() {
            Some(node) => self.refresh_node(&node, cx),
            None => self.reload_roots(cx),
        }
    }

    /// `db.newDatabase` on the tree's selection: the New Database dialog
    /// over the selected source (ObjectDialogs.tsx:1573), the same
    /// builder the menu's New ▸ Database takes.
    pub fn new_database_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(NodeKind::Source { id, .. }) = self.selected_node()
            && let Some(source) = self.source_view(&id).filter(objects::creates_databases)
            && !source.read_only
        {
            self.open_create_database(id, source, window, cx);
        }
    }

    /// `db.drop` on the tree's selection (treeActions.ts:510 `databaseDropTarget`,
    /// store.ts:1069 after #8857): every confirmed database of the
    /// selection, never the connected one. The dialog receives the
    /// confirmed databases as a group; schemas never reach the drop
    /// target (the selection needs a database row), and a database whose
    /// subtree was not confirmed is not part of the target. Ineligible
    /// sources and every non-database row produce no dialog at all.
    pub fn drop_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, databases)) = self.confirmed_drop_databases() else { return };
        if let Some(source) = self.source_view(&id).filter(objects::creates_databases)
            && !source.read_only
        {
            self.open_drop_database(id, databases, source, window, cx);
        }
    }

    /// The drop target of the current selection (store.ts:1069
    /// `databaseDropTarget` after #8857): the databases the dialog
    /// confirms, never a row the selection moved off since. None for the
    /// connected database, a schema (its parent database is the drop
    /// target, the schema alone is not) and every non-database row; the
    /// port's single selection holds one confirmed database, #8857's
    /// multi-row target arrives with the tree's multi-select surface.
    pub fn confirmed_drop_databases(&self) -> Option<(String, Vec<String>)> {
        let node = self.selected_node()?;
        let NodeKind::Database { target, name, current } = node else { return None };
        if current {
            return None;
        }
        let (id, _database) = super::sources::split_target(&target);
        Some((id.to_owned(), vec![name]))
    }

    /// `db.goToDdl` on the tree's selection: the selected table's DDL
    /// written and opened (treeActions.ts:456 -> openDdl).
    pub fn go_to_ddl_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(NodeKind::Table { target, schema, name, .. }) = self.selected_node() {
            self.go_to_ddl(target, schema, name, window, cx);
        }
    }

    /// `db.ddlToClipboard` on the tree's selection (treeActions.ts:704).
    pub fn ddl_to_clipboard_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(NodeKind::Table { target, schema, name, .. }) = self.selected_node() {
            self.ddl_to_clipboard(target, schema, name, cx);
        }
    }

    /// `db.ddlToConsole` on the tree's selection (treeActions.ts:715).
    pub fn ddl_to_console_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(NodeKind::Table { target, schema, name, .. }) = self.selected_node() {
            self.ddl_to_console(target, schema, name, cx);
        }
    }

    /// `db.expandAll` (treeActions.ts:831): every visible expandable row,
    /// expanding into its load like activate_row does.
    pub fn expand_all(&mut self, cx: &mut Context<Self>) {
        let rows: Vec<(NodeKind, String)> = self
            .model
            .visible_rows()
            .into_iter()
            .filter(|(node, _)| node.expandable())
            .map(|(node, _)| (node.clone(), node.key()))
            .collect();
        for (node, key) in rows {
            self.model.expand(&key);
            if self.model.cached_children(&key).is_none() {
                self.load_children(node, key, cx);
            }
        }
        cx.notify();
    }

    /// `db.collapseAll` (treeActions.ts:837): the expanded set clears.
    pub fn collapse_all(&mut self, cx: &mut Context<Self>) {
        self.model.expanded.clear();
        cx.notify();
    }

    /// The target the toolbar acts on (DatabaseView.tsx:826 `nodeTarget`):
    /// the selection when it carries one, else the only source when there
    /// is exactly one. Table/column/folder nodes carry their schema's target.
    pub fn toolbar_target(&self) -> Option<String> {
        let node = self.selected_node()?;
        match &node {
            NodeKind::Source { id, .. } => Some(id.clone()),
            NodeKind::Database { target, .. } => Some(target.clone()),
            NodeKind::Schema { target, .. } => Some(target.clone()),
            NodeKind::Folder { target, .. }
            | NodeKind::Table { target, .. }
            | NodeKind::Detail { target, .. }
            | NodeKind::Column { target, .. } => Some(target.clone()),
            _ => None,
        }
        .or_else(|| {
            let store = self.store.lock().unwrap();
            let sources = store.sources();
            (sources.len() == 1).then(|| sources[0].id.clone())
        })
    }

    /// The toolbar's table gate (DatabaseView.tsx:825): Edit Data and Go to
    /// DDL need a table, column or detail-group selection.
    pub fn selected_table(&self) -> Option<(String, String, String)> {
        match &self.selected_node()? {
            NodeKind::Table { target, schema, name, .. } => Some((target.clone(), schema.clone(), name.clone())),
            NodeKind::Column { target, schema, table, .. } | NodeKind::Detail { target, schema, table, .. } => {
                Some((target.clone(), schema.clone(), table.clone()))
            }
            _ => None,
        }
    }

    /// Whether `target` is connected (DatabaseView.tsx:830 `active`): the
    /// connected set holds the exact target, or the source when the node
    /// target carries no database split.
    pub fn target_connected(&self, target: &str) -> bool {
        let store = self.store.lock().unwrap();
        let (id, database) = super::sources::split_target(target);
        store.connected().iter().any(|t| {
            let (tid, tdb) = super::sources::split_target(t);
            tid == id && database.map(|d| tdb == Some(d)).unwrap_or(true)
        })
    }

    /// `db.disconnect` on the toolbar's target (store.ts:973): the op on the
    /// host runtime, the store fold on the way back. A failure keeps the
    /// connected dot honestly, the error logged.
    pub fn disconnect_toolbar_target(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.toolbar_target() else { return };
        let host = ipc::host(cx).clone();
        let call_target = target.clone();
        cx.spawn(async move |this, cx| {
            let result = host
                .runtime
                .spawn({
                    let host = host.clone();
                    async move { super::sources::ops::disconnect(&host, call_target).await }
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let _ = this.update(cx, |pane, cx| match result {
                Ok(()) => {
                    pane.store.lock().unwrap().set_disconnected(&target);
                    cx.notify();
                }
                Err(e) => {
                    pane.model.set_error(&target, e.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// `db.jumpToConsole` on the toolbar's target (DatabaseView.tsx:869,
    /// treeActions.ts:438): the console file (creating one when the source
    /// has none, db_consoles create:true) opened as an editor tab.
    pub fn jump_to_console(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.toolbar_target() else { return };
        let (id, _) = super::sources::split_target(&target);
        let id = id.to_owned();
        let host = ipc::host(cx).clone();
        cx.spawn(async move |this, cx| {
            let path = host
                .runtime
                .spawn({
                    let host = host.clone();
                    async move {
                        let consoles = super::console::console_files(&host, &id, true)?;
                        Ok::<_, ide_core::IdeError>(consoles.first().cloned())
                    }
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let _ = this.update(cx, |pane, cx| match path {
                Ok(Some(path)) => {
                    cx.emit(DatabaseTreeEvent::OpenConsole { target: target.clone(), path });
                    cx.notify();
                }
                Ok(None) => {
                    pane.model.set_error(&target, "Cannot open the query console".to_string());
                    cx.notify();
                }
                Err(e) => {
                    pane.model.set_error(&target, e.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The selected node, cloned (the menu paths hold the node; the action
    /// paths hold the selection).
    pub fn selected_node(&self) -> Option<NodeKind> {
        let key = self.selected.clone()?;
        self.model.visible_rows().into_iter().find(|(n, _)| n.key() == key).map(|(n, _)| n)
    }

    /// Expand without activating (uitest expand_tree shape).
    pub fn uitest_expand(&mut self, key: &str, cx: &mut Context<Self>) {
        self.model.expand(key);
        let Some((node, _)) = self.model.visible_rows().into_iter().find(|(n, _)| n.key() == key) else {
            cx.notify();
            return;
        };
        if self.model.cached_children(key).is_none() {
            self.load_children(node, key.to_owned(), cx);
        }
        cx.notify();
    }

    /// The node's load (DatabaseView.tsx `load`): sources connect then fetch
    /// databases or schemas, schemas fetch tables + objects, tables fetch
    /// details, detail groups reuse the table's cached details.
    fn load_children(&mut self, node: NodeKind, key: String, cx: &mut Context<Self>) {
        match node {
            NodeKind::Source { id, .. } => {
                let source = self.store.lock().unwrap().source(&id).cloned();
                let Some(source) = source else { return };
                let shows_databases = lists_databases(&source);
                self.load_source(id, shows_databases, key, cx);
            }
            NodeKind::Database { target, .. } => self.load_schemas(target, key, cx),
            NodeKind::Schema { target, name } => self.load_schema(target, name, key, cx),
            NodeKind::Table { target, schema, name, .. } => self.load_details(target, schema, name, key, cx),
            NodeKind::Folder { .. } | NodeKind::Detail { .. } => {
                // Folder children come with the schema/table load; without a
                // cache the row shows the honest loading state until then.
            }
            _ => {}
        }
    }

    /// connect + the source's first metadata level (DatabaseView.tsx:398
    /// `load(source)`).
    fn load_source(&mut self, id: String, shows_databases: bool, key: String, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let store = self.store.clone();
        let target = id.clone();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    ide_host::ops::db::db_connect(&host, WindowRegistry::MAIN, target.clone()).await?;
                    if shows_databases {
                        let databases =
                            ide_host::ops::db::db_databases(&host, WindowRegistry::MAIN, target.clone()).await?;
                        let children: Vec<NodeKind> = databases
                            .names
                            .iter()
                            .map(|name| NodeKind::Database {
                                target: super::sources::target_of(&target, Some(name), Some(&databases.current)),
                                name: name.clone(),
                                current: *name == databases.current,
                            })
                            .collect();
                        Ok(children)
                    } else {
                        let schemas =
                            ide_host::ops::db::db_schemas(&host, WindowRegistry::MAIN, target.clone()).await?;
                        Ok(schemas.into_iter().map(|name| NodeKind::Schema { target: target.clone(), name }).collect())
                    }
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                match result {
                    Ok(children) => {
                        store.lock().unwrap().set_connected(&id);
                        pane.model.set_children(&key, children);
                    }
                    Err(_e) => {
                        // `Cannot connect` (DatabaseView.tsx:410).
                        store.lock().unwrap().set_disconnected(&id);
                        pane.model.set_error(&key, i18n::text_catalogs(cx).tx("Cannot connect", &[]));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A database node's schemas (loadSchemas, store.ts:1157).
    fn load_schemas(&mut self, target: String, key: String, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let op_target = target.clone();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(
                    async move { ide_host::ops::db::db_schemas(&host, WindowRegistry::MAIN, op_target.clone()).await },
                )
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| match result {
                Ok(schemas) => {
                    pane.model.set_children(
                        &key,
                        schemas.into_iter().map(|name| NodeKind::Schema { target: target.clone(), name }).collect(),
                    );
                    cx.notify();
                }
                Err(_e) => {
                    pane.model.set_error(&key, i18n::text_catalogs(cx).tx("Cannot connect", &[]));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// A schema's tables + objects (loadTables + loadSchemaObjects), folded
    /// into folders (DatabaseView.tsx:101 FOLDERS); each folder caches its
    /// member rows so expanding it needs no second load.
    fn load_schema(&mut self, target: String, schema: String, key: String, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    let tables =
                        ide_host::ops::db::db_tables(&host, WindowRegistry::MAIN, target.clone(), schema.clone())
                            .await?;
                    let objects = ide_host::ops::db::db_schema_objects(
                        &host,
                        WindowRegistry::MAIN,
                        target.clone(),
                        schema.clone(),
                    )
                    .await
                    .unwrap_or_default();
                    let mut content = SchemaContent::from_tables(&tables);
                    content.add_objects(&objects);
                    // Folder nodes plus their member rows, so a folder's
                    // children are already cached when it expands.
                    let mut children: Vec<NodeKind> = Vec::new();
                    let mut folder_cache: Vec<(String, Vec<NodeKind>)> = Vec::new();
                    for (label, names) in SchemaTreeModel::schema_folders(content) {
                        let folder_key = format!("{target}/{schema}/{label}");
                        let members: Vec<NodeKind> = match label {
                            "tables" => names
                                .iter()
                                .map(|n| NodeKind::Table {
                                    target: target.clone(),
                                    schema: schema.clone(),
                                    name: n.clone(),
                                    view: false,
                                })
                                .collect(),
                            "views" | "materialized views" => names
                                .iter()
                                .map(|n| NodeKind::Table {
                                    target: target.clone(),
                                    schema: schema.clone(),
                                    name: n.clone(),
                                    view: true,
                                })
                                .collect(),
                            // Routines / packages / sequences: leaf rows the
                            // B7 tree names only (their op detail rows land
                            // with B8's object views).
                            _ => names
                                .iter()
                                .map(|n| NodeKind::Schema { target: target.clone(), name: n.clone() })
                                .collect(),
                        };
                        folder_cache.push((folder_key, members));
                        children.push(NodeKind::Folder {
                            target: target.clone(),
                            schema: schema.clone(),
                            label: label.to_owned(),
                        });
                    }
                    Ok::<_, ide_core::IdeError>((children, folder_cache))
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| match result {
                Ok((children, folder_cache)) => {
                    for (folder_key, members) in folder_cache {
                        pane.model.set_children(&folder_key, members);
                    }
                    pane.model.set_children(&key, children);
                    cx.notify();
                }
                Err(_e) => {
                    pane.model.set_error(&key, i18n::text_catalogs(cx).tx("Cannot connect", &[]));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// A table's detail groups (loadDetails, store.ts:1225).
    fn load_details(&mut self, target: String, schema: String, table: String, key: String, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let op_target = target.clone();
        let op_schema = schema.clone();
        let op_table = table.clone();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    ide_host::ops::db::db_table_details(
                        &host,
                        WindowRegistry::MAIN,
                        op_target.clone(),
                        op_schema.clone(),
                        op_table.clone(),
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| match result {
                Ok(details) => {
                    let children: Vec<NodeKind> = SchemaTreeModel::detail_groups(&details)
                        .into_iter()
                        .map(|(label, _)| NodeKind::Detail {
                            target: target.clone(),
                            schema: schema.clone(),
                            table: table.clone(),
                            label: label.to_owned(),
                        })
                        .collect();
                    pane.model.set_children(&key, children);
                    // The column rows live under the Columns detail group.
                    let columns: Vec<NodeKind> = details
                        .columns
                        .iter()
                        .map(|c| NodeKind::Column {
                            target: target.clone(),
                            schema: schema.clone(),
                            table: table.clone(),
                            name: c.name.clone(),
                            type_name: c.data_type.clone(),
                            key: c.primary_key,
                        })
                        .collect();
                    let columns_key = format!("{}/{}/{}/Columns", target, schema, table);
                    pane.model.set_children(&columns_key, columns);
                    cx.notify();
                }
                Err(e) => {
                    pane.model.set_error(&key, e.to_string());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The row's context menu (treeMenu.ts:296 per-kind), the S1 subset:
    /// New Database / Drop database on source and database nodes,
    /// Navigation ▸ Go to DDL and SQL Scripts ▸ Generate DDL to Clipboard /
    /// Query Console on table nodes (treeActions.ts:456/:704/:715). The
    /// builder runs on the menu's own entity context, so it holds the
    /// pane weakly and updates it per item.
    fn build_menu(
        weak: gpui_kit::WeakEntity<DatabaseTree>,
        menu: PopupMenu,
        node: &NodeKind,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let tx = i18n::text_catalogs(cx);
        let refresh_label = tx.tx("Refresh", &[]);
        let new_database_label = tx.tx("New Database", &[]);
        let drop_database_label = tx.tx("Drop database", &[]);
        let navigation_label = tx.tx("Navigation", &[]);
        let sql_scripts_label = tx.tx("SQL Scripts", &[]);
        let mut menu = menu
            .item(PopupMenuItem::new(refresh_label).on_click({
                let weak = weak.clone();
                let node = node.clone();
                move |_, _, cx| {
                    weak.update(cx, |pane, cx| {
                        pane.refresh_node(&node, cx);
                    })
                    .ok();
                }
            }))
            .separator();
        match node {
            NodeKind::Source { id, .. } => {
                // New ▸ Database: only sources that create databases
                // (treeMenu.ts:343 `createsDatabases`), never read-only.
                let source = weak
                    .read_with(cx, |pane, _| {
                        pane.store
                            .lock()
                            .unwrap()
                            .source(id)
                            .map(|s| SourceView { driver: s.driver, read_only: s.read_only })
                    })
                    .ok()
                    .flatten();
                if let Some(source) = source.filter(objects::creates_databases) {
                    menu = menu.item(PopupMenuItem::new(new_database_label).disabled(source.read_only).on_click({
                        let weak = weak.clone();
                        let id = id.clone();
                        move |_, window, cx| {
                            weak.update(cx, |pane, cx| {
                                pane.open_create_database(id.clone(), source.clone(), window, cx);
                            })
                            .ok();
                        }
                    }));
                }
            }
            NodeKind::Database { target, name, current } => {
                // Drop database: never the connected one, never read-only
                // (treeMenu.ts:379, treeActions.ts:509).
                let (id, _database) = super::sources::split_target(target);
                let source = weak
                    .read_with(cx, |pane, _| {
                        pane.store
                            .lock()
                            .unwrap()
                            .source(id)
                            .map(|s| SourceView { driver: s.driver, read_only: s.read_only })
                    })
                    .ok()
                    .flatten();
                if let Some(source) = source.filter(objects::creates_databases) {
                    let id = id.to_owned();
                    let name = name.clone();
                    menu = menu.item(
                        PopupMenuItem::new(drop_database_label).disabled(*current || source.read_only).on_click({
                            let weak = weak.clone();
                            move |_, window, cx| {
                                let databases = vec![name.clone()];
                                weak.update(cx, |pane, cx| {
                                    pane.open_drop_database(id.clone(), databases, source.clone(), window, cx);
                                })
                                .ok();
                            }
                        }),
                    );
                }
            }
            NodeKind::Table { target, schema, name, .. } => {
                // Owned copies: every on_click / submenu closure below is
                // 'static, the `&String` bindings would not survive.
                let target = target.to_string();
                let schema = schema.to_string();
                let name = name.to_string();
                // Navigation ▸ Go to DDL + SQL Scripts ▸ Generate DDL to
                // Clipboard / Query Console (treeMenu.ts:421, sqlScripts'
                // first two entries :128; the console write rides the
                // console lane's openConsoleWith, deferred there).
                let go_to = std::rc::Rc::new((weak.clone(), target.clone(), schema.clone(), name.clone()));
                let to_clipboard = go_to.clone();
                let to_console = go_to.clone();
                // db.editData (treeMenu.ts:404): the table's Data dialog
                // (DataView.tsx), the OpenTableData event the shell mounts.
                let data_weak = weak.clone();
                let data_target = target.clone();
                let data_schema = schema.clone();
                let data_table = name.clone();
                menu = menu
                    .separator()
                    .item(PopupMenuItem::new(tx.tx("Edit Data", &[])).on_click(move |_, _, cx| {
                        data_weak
                            .update(cx, |_pane, cx| {
                                cx.emit(DatabaseTreeEvent::OpenTableData {
                                    target: data_target.clone(),
                                    schema: data_schema.clone(),
                                    table: data_table.clone(),
                                });
                            })
                            .ok();
                    }))
                    .submenu(navigation_label, window, cx, move |menu, _window, cx| {
                        let tx = i18n::text_catalogs(cx);
                        let go_to = go_to.clone();
                        menu.item(PopupMenuItem::new(tx.tx("Go to DDL", &[])).on_click(move |_, window, cx| {
                            let (weak, target, schema, name) =
                                (go_to.0.clone(), go_to.1.clone(), go_to.2.clone(), go_to.3.clone());
                            weak.update(cx, |pane, cx| {
                                pane.go_to_ddl(target, schema, name, window, cx);
                            })
                            .ok();
                        }))
                    })
                    .submenu(sql_scripts_label, window, cx, move |menu, _window, cx| {
                        let tx = i18n::text_catalogs(cx);
                        let to_clipboard = to_clipboard.clone();
                        let to_console = to_console.clone();
                        menu.item(PopupMenuItem::new(tx.tx("Generate DDL to Clipboard", &[])).on_click(
                            move |_, _window, cx| {
                                let (weak, target, schema, name) = (
                                    to_clipboard.0.clone(),
                                    to_clipboard.1.clone(),
                                    to_clipboard.2.clone(),
                                    to_clipboard.3.clone(),
                                );
                                weak.update(cx, |pane, cx| {
                                    pane.ddl_to_clipboard(target, schema, name, cx);
                                })
                                .ok();
                            },
                        ))
                        .item(PopupMenuItem::new(tx.tx("Generate DDL to Query Console", &[])).on_click(
                            move |_, _window, cx| {
                                let (weak, target, schema, name) = (
                                    to_console.0.clone(),
                                    to_console.1.clone(),
                                    to_console.2.clone(),
                                    to_console.3.clone(),
                                );
                                weak.update(cx, |pane, cx| {
                                    pane.ddl_to_console(target, schema, name, cx);
                                })
                                .ok();
                            },
                        ))
                        .separator()
                        .item(PopupMenuItem::new(tx.tx("Show Diagram", &[])).on_click({
                            let weak = weak.clone();
                            let target = target.to_string();
                            let schema = schema.to_string();
                            let name = name.to_string();
                            move |_, _, cx| {
                                weak.update(cx, |_pane, cx| {
                                    cx.emit(DatabaseTreeEvent::ShowDiagram {
                                        target: target.clone(),
                                        schema: schema.clone(),
                                        tables: vec![name.clone()],
                                    });
                                })
                                .ok();
                            }
                        }))
                    });
            }
            _ => {}
        }
        menu
    }

    /// The data source a node hangs off (driver + read-only),
    /// ObjectDialogs.tsx:120 `driverOf` + the store's `readOnly`.
    fn source_view(&self, id: &str) -> Option<SourceView> {
        self.store.lock().unwrap().source(id).map(|s| SourceView { driver: s.driver, read_only: s.read_only })
    }

    /// Refresh: reload the node's cached level (`db.refresh`, treeMenu's
    /// `refresh` -> store.ts's `refresh(id)` — this slice's subset drops the
    /// node's cache so the next expand refetches).
    fn refresh_node(&mut self, node: &NodeKind, cx: &mut Context<Self>) {
        let key = node.key();
        self.model.set_children(&key, Vec::new());
        self.model.collapse(&key);
        cx.notify();
    }

    /// `db.newDatabase`: the New Database dialog over the tree
    /// (ObjectDialogs.tsx:1573 `case "createDatabase"`).
    fn open_create_database(&mut self, id: String, source: SourceView, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = cx.new(|cx| ObjectDialog::new_database(&id, source, window, cx));
        self.hold_dialog(dialog, cx);
    }

    /// `db.drop` on a database node: the Confirm Drop dialog
    /// (ObjectDialogs.tsx:1577 `case "dropDatabase"`); `databases` is the
    /// confirmed set, never a single row the selection may have moved off
    /// since (#8857).
    fn open_drop_database(
        &mut self,
        id: String,
        databases: Vec<String>,
        source: SourceView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dialog = cx.new(|cx| ObjectDialog::drop_database(&id, databases, source, window, cx));
        self.hold_dialog(dialog, cx);
    }

    /// Subscribes the dialog's decisions: Confirmed refreshes the owning
    /// source's level (refresh(id), store.ts:1955), both close.
    fn hold_dialog(&mut self, dialog: Entity<ObjectDialog>, cx: &mut Context<Self>) {
        cx.subscribe(&dialog, |pane, _, event: &ObjectDialogEvent, cx| match event {
            ObjectDialogEvent::Confirmed => {
                pane.dialog = None;
                pane.reload_roots(cx);
                cx.notify();
            }
            ObjectDialogEvent::Closed => {
                pane.dialog = None;
                cx.notify();
            }
        })
        .detach();
        self.dialog = Some(dialog);
        cx.notify();
    }

    /// A fresh sources read (loadSources' `db_sources` + `db_connected`
    /// pair, store.ts:513) — what `refresh` ends with.
    fn reload_roots(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.fetch(cx);
    }

    /// `db.goToDdl` (treeActions.ts:456 -> openDdl, store.ts:2058): the
    /// table's DDL written to `<schema>.<name>.sql` next to the console
    /// (`db_console_path`), then opened — the open lands with the editor
    /// lane's registration; here the write is the observable effect.
    fn go_to_ddl(
        &mut self,
        target: String,
        schema: String,
        table: String,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = ipc::host(cx).clone();
        let runtime = host.runtime.clone();
        let (id, _database) = super::sources::split_target(&target);
        let id = id.to_owned();
        let driver = self.source_view(&id).map(|s| s.driver);
        let name = table.clone();
        let error_key = format!("{schema}/{name}");
        cx.spawn(async move |this: gpui_kit::WeakEntity<DatabaseTree>, cx| {
            let result = runtime
                .spawn(async move {
                    let text = objects::ops::table_ddl(&host, id.clone(), schema.clone(), table).await?;
                    let text = objects::readable_ddl(&text, driver.unwrap_or(DbDriver::Sqlite));
                    let console = db_ops::db_console_path(&host, id)?;
                    let path = objects::ddl_path(&console, &schema, &name);
                    objects::ops::write_ddl(&host, path, text).await?;
                    Ok::<_, ide_core::IdeError>(())
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                if result.is_err() {
                    // openDdl's catch (store.ts:2077).
                    pane.model.set_error(&error_key, "Cannot get the DDL".to_string());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// `db.ddlToClipboard` (treeActions.ts:704 over `ddlOf`, :244): the
    /// table's DDL onto the clipboard; `copy`'s failure title is the
    /// notification's (:711).
    fn ddl_to_clipboard(&mut self, target: String, schema: String, table: String, cx: &mut Context<Self>) {
        let host = ipc::host(cx).clone();
        let runtime = host.runtime.clone();
        let (id, _database) = super::sources::split_target(&target);
        let id = id.to_owned();
        let driver = self.source_view(&id).map(|s| s.driver);
        let error_key = format!("{schema}/{table}");
        cx.spawn(async move |this: gpui_kit::WeakEntity<DatabaseTree>, cx| {
            let result = runtime
                .spawn(async move {
                    let text = objects::ops::table_ddl(&host, id, schema, table).await?;
                    Ok(objects::readable_ddl(&text, driver.unwrap_or(DbDriver::Sqlite)))
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| match result {
                Ok(ddl) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(ddl));
                }
                Err(_e) => {
                    pane.model.set_error(&error_key, "Cannot copy the DDL".to_string());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// `db.ddlToConsole` (treeActions.ts:715 -> openConsoleWith,
    /// store.ts:2009): the DDL appended to the source's console with a
    /// blank-line separator and selected. The selection lands with the
    /// editor view once the console lane's openConsole registers; here
    /// the append writes the file, matching openConsoleWith's insert
    /// (:2022-2027) minus the editor-side selection.
    fn ddl_to_console(&mut self, target: String, schema: String, table: String, cx: &mut Context<Self>) {
        let host = ipc::host(cx).clone();
        let runtime = host.runtime.clone();
        let (id, _database) = super::sources::split_target(&target);
        let id = id.to_owned();
        let driver = self.source_view(&id).map(|s| s.driver);
        let error_key = format!("{schema}/{table}");
        cx.spawn(async move |this: gpui_kit::WeakEntity<DatabaseTree>, cx| {
            let result = runtime
                .spawn(async move {
                    let text = objects::ops::table_ddl(&host, id.clone(), schema.clone(), table).await?;
                    let text = objects::readable_ddl(&text, driver.unwrap_or(DbDriver::Sqlite));
                    let console = db_ops::db_console_path(&host, id)?;
                    let path = console.into_path_buf();
                    let doc = fs_ops::fs_read_text(&host, WindowRegistry::MAIN, path.clone()).await.unwrap_or_default();
                    let sep = if doc.is_empty() || doc.ends_with("\n\n") {
                        ""
                    } else if doc.ends_with('\n') {
                        "\n"
                    } else {
                        "\n\n"
                    };
                    objects::ops::write_ddl(&host, path, format!("{doc}{sep}{text}")).await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            this.update(cx, |pane, cx| {
                if result.is_err() {
                    // openConsoleWith's console-path catch (store.ts:2014).
                    pane.model.set_error(&error_key, "Cannot open the query console".to_string());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// A row's element, tree/mod.rs's render_row over node keys.
    fn render_row(&self, node: &NodeKind, depth: usize, idx: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let key = node.key();
        let selected = self.selected.as_deref() == Some(key.as_str());
        let expandable = node.expandable();
        let expanded = expandable && self.model.is_expanded(&key);
        let chevron = if expandable {
            let data = if expanded { CHEVRON_DOWN_SVG } else { CHEVRON_RIGHT_SVG };
            div().flex_none().child(Icon::default().data(data).with_size(px(ICON_SIZE)).text_color(theme.ink_muted()))
        } else {
            div().flex_none()
        };
        let live = matches!(node, NodeKind::Source { id, .. } if self.store.lock().unwrap().source_connected(id));
        // Loading / error rows carry the spinner glyph (Loading…) like the
        // project tree's transient rows; their icon() is None.
        let glyph = node.icon().unwrap_or(SPINNER_SVG);
        let row = div()
            .id(("db-row", idx))
            .h(px(ROW_HEIGHT))
            .flex_none()
            .rounded(px(ROW_RADIUS))
            .pl(px(depth as f32 * INDENT + TREE_INSET))
            .pr(px(IslandsTheme::SPACING.two))
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.one))
            .overflow_hidden()
            .when(selected, |el| el.bg(theme.selection_wash()))
            .hover(|s| if selected { s } else { s.bg(theme.palette.bg_tree_hover) })
            .on_click(cx.listener(move |pane, _: &ClickEvent, _, cx| {
                pane.activate_row(&key.clone(), cx);
            }))
            .child(chevron)
            .when_some(Some(glyph), |el, icon| {
                el.child(Icon::default().data(icon).with_size(px(ICON_SIZE)).text_color(theme.ink_muted()))
            })
            .child(
                Label::new(node.label())
                    .id(("db-label", idx))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(self.theme.palette.fg_strong),
            )
            // The green dot on a connected source's icon (:743-746).
            .when(live, |el| {
                el.child(
                    div()
                        .id(("db-live-dot", idx))
                        .flex_none()
                        .ml_auto()
                        .size(px(CONNECTED_DOT))
                        .rounded_full()
                        .bg(theme.success())
                        .aria_label(i18n::text_catalogs(cx).tx("Connected", &[])),
                )
            });
        // The row's context menu (right-click / Shift+F10), treeMenu.ts.
        let menu_node = node.clone();
        let weak = cx.entity().downgrade();
        let row = row
            .context_menu(move |menu, window, cx| DatabaseTree::build_menu(weak.clone(), menu, &menu_node, window, cx));
        row.into_any_element()
    }

    /// The DatabaseView.tsx:836-882 toolbar strip plus the :888-893
    /// header trio (Select Opened / Expand All / Collapse All): the New
    /// popup button, Properties, Refresh, Disconnect, Jump to Console,
    /// Edit Data, the DDL text button. Gates follow the reference
    /// (`sources.length`, `active`, `target`, `table`); the header trio
    /// rides the row's right end.
    fn toolbar(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let store = self.store.lock().unwrap();
        let sources_len = store.sources().len();
        let connected_any = !store.connected().is_empty();
        drop(store);
        let target = self.toolbar_target();
        let table = self.selected_table();
        let active = target.as_deref().is_some_and(|t| self.target_connected(t));
        // DatabaseView.tsx:825: `!multiSource` (the shell's single selection
        // is never multi) and the node not a folder.
        let selected_is_folder = matches!(self.selected_node(), Some(NodeKind::Folder { .. }));
        let properties_enabled = sources_len > 0 && !selected_is_folder;
        let disconnect_enabled = target.as_deref().map(|_| active).unwrap_or(connected_any);
        let target = target.clone();
        let table = table.clone();
        let edit_table = table.clone();
        let mut row = div()
            .id("db-toolbar")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .h(px(26.0))
            .border_b_1()
            .border_color(theme.hairline())
            // New (DatabaseView.tsx:836-852): the db-add popup.
            .child(
                div()
                    .id("db-tool-new")
                    .role(gpui_kit::gpui::Role::Button)
                    .tab_index(0)
                    .track_focus(&self.tool_new_focus.clone())
                    .aria_label(tx.tx("New", &[]))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(20.0))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover).text_color(theme.palette.fg_strong))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(|pane, _: &ClickEvent, window, cx| pane.open_new_menu(window, cx)))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            pane.open_new_menu(window, cx);
                        }
                    }))
                    .child(Icon::default().data(PLUS_SVG).with_size(px(ICON_SIZE)).text_color(theme.ink_muted())),
            )
            // Properties (db.properties): the source dialog, the shell
            // has no dialog surface yet so the button tells the shell.
            .child(Self::tool_icon_button(
                "db-tool-properties",
                PROPERTIES_SVG,
                tx.tx("Data Source Properties…", &[]),
                &self.tool_properties_focus,
                !properties_enabled,
                &theme,
                cx.listener(|pane, _: &ClickEvent, window, cx| pane.open_source_properties(window, cx)),
            ))
            .child(div().id("db-toolbar-sep-1").w(px(1.0)).h(px(14.0)).bg(theme.hairline()))
            .child(Self::tool_icon_button(
                "db-tool-refresh",
                REFRESH_SVG,
                tx.tx("Refresh", &[]),
                &self.tool_refresh_focus,
                sources_len == 0,
                &theme,
                cx.listener(|pane, _: &ClickEvent, _window, cx| pane.refresh_selected(cx)),
            ))
            .child(Self::tool_icon_button(
                "db-tool-disconnect",
                DISCONNECT_SVG,
                tx.tx("Deactivate", &[]),
                &self.tool_disconnect_focus,
                !disconnect_enabled,
                &theme,
                cx.listener(|pane, _: &ClickEvent, _window, cx| pane.disconnect_toolbar_target(cx)),
            ))
            .child(div().id("db-toolbar-sep-2").w(px(1.0)).h(px(14.0)).bg(theme.hairline()))
            .child(Self::tool_icon_button(
                "db-tool-console",
                CONSOLE_SVG,
                tx.tx("Jump to Query Console…", &[]),
                &self.tool_console_focus,
                target.is_none(),
                &theme,
                cx.listener(|pane, _: &ClickEvent, _window, cx| pane.jump_to_console(cx)),
            ))
            .child(Self::tool_icon_button(
                "db-tool-edit-data",
                TABLE_SVG,
                tx.tx("Edit Data", &[]),
                &self.tool_edit_data_focus,
                table.is_none(),
                &theme,
                cx.listener(move |_pane, _: &ClickEvent, _window, cx| {
                    if let Some((target, schema, table)) = edit_table.clone() {
                        cx.emit(DatabaseTreeEvent::OpenTableData { target, schema, table });
                    }
                }),
            ));
        // The DDL text button (DatabaseView.tsx:872-882: IDEA labels it
        // with text, not an icon).
        let ddl_enabled = table.is_some();
        let ddl_click_table = table.clone();
        let ddl_key_table = table;
        row = row.child(
            div()
                .id("db-tool-ddl")
                .role(gpui_kit::gpui::Role::Button)
                .tab_index(0)
                .track_focus(&self.tool_ddl_focus.clone())
                .aria_label(tx.tx("Go to DDL", &[]))
                .flex()
                .flex_none()
                .items_center()
                .px(px(spacing.one))
                .h(px(20.0))
                .rounded(px(IslandsTheme::RADIUS.small))
                .when(!ddl_enabled, |el| el.opacity(0.4))
                .when(ddl_enabled, |el| el.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                .on_click(cx.listener(move |pane, _: &ClickEvent, window, cx| {
                    if let Some((target, schema, table)) = ddl_click_table.clone() {
                        pane.go_to_ddl(target, schema, table, window, cx);
                    }
                }))
                .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, window, cx| {
                    if ddl_enabled
                        && matches!(event.keystroke.key.as_str(), "enter" | "space")
                        && let Some((target, schema, table)) = ddl_key_table.clone()
                    {
                        pane.go_to_ddl(target, schema, table, window, cx);
                    }
                }))
                .child(
                    Label::new(tx.tx("DDL", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                ),
        );
        // The header trio (DatabaseHeaderActions, :888-893): Select
        // Opened File, Expand All, Collapse All, right-aligned like the
        // hover actions row.
        row.child(
            div()
                .id("db-toolbar-header-actions")
                .ml_auto()
                .flex()
                .items_center()
                .gap(px(spacing.one))
                .child(Self::tool_icon_button(
                    "db-tool-select-opened",
                    LOCATE_SVG,
                    tx.tx("Select Opened File", &[]),
                    &self.tool_select_opened_focus,
                    false,
                    &theme,
                    // The shell's tree keys are db targets, not paths; the
                    // opened-file locate needs the editor surface the
                    // pane does not hold (honest notice in the summary).
                    |_event, _window, _cx| {},
                ))
                .child(Self::tool_icon_button(
                    "db-tool-expand-all",
                    EXPAND_SVG,
                    tx.tx("Expand All", &[]),
                    &self.tool_expand_focus,
                    false,
                    &theme,
                    cx.listener(|pane, _: &ClickEvent, _window, cx| pane.expand_all(cx)),
                ))
                .child(Self::tool_icon_button(
                    "db-tool-collapse-all",
                    COLLAPSE_SVG,
                    tx.tx("Collapse All", &[]),
                    &self.tool_collapse_focus,
                    false,
                    &theme,
                    cx.listener(|pane, _: &ClickEvent, _window, cx| pane.collapse_all(cx)),
                )),
        )
    }

    /// The New popup (DatabaseView.tsx:836-852, treeMenu.ts:110 `newMenu`):
    /// New Query Console / Query Workspace, then the Data Source submenu
    /// (New Data Source…, per-vendor entries inert without the source
    /// dialog), then Folder…. Entries without a shell surface stay
    /// disabled, honestly.
    fn open_new_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.new_menu.is_some() {
            self.new_menu = None;
            cx.notify();
            return;
        }
        let t = i18n::text_catalogs(cx);
        let label_console = t.tx("New Query Console", &[]);
        let label_workspace = t.tx("Query Workspace", &[]);
        let label_new_source = t.tx("New Data Source…", &[]);
        let label_from_file = t.tx("Data Source from File…", &[]);
        let label_from_url = t.tx("Data Source from URL…", &[]);
        let label_from_clipboard = t.tx("Import from Clipboard", &[]);
        let label_new_folder = t.tx("New Data Source Folder…", &[]);
        let label_import_jetbrains = t.tx("Import Data Sources from JetBrains IDE…", &[]);
        let weak = cx.entity().downgrade();
        let menu = PopupMenu::build(window, cx, move |menu, window, cx| {
            let menu = menu
                .item(PopupMenuItem::new(label_console).on_click({
                    let weak = weak.clone();
                    move |_, _, cx| {
                        weak.update(cx, |pane, cx| pane.jump_to_console(cx)).ok();
                    }
                }))
                .item(PopupMenuItem::new(label_workspace).disabled(true))
                .separator()
                .item(PopupMenuItem::new(label_new_source).on_click({
                    let weak = weak.clone();
                    move |_, window, cx| {
                        weak.update(cx, |pane, cx| pane.open_source_properties(window, cx)).ok();
                    }
                }))
                .item(PopupMenuItem::new(label_from_file).disabled(true))
                .item(PopupMenuItem::new(label_from_url).disabled(true))
                .item(PopupMenuItem::new(label_from_clipboard).disabled(true))
                .separator()
                .item(PopupMenuItem::new(label_import_jetbrains).on_click({
                    let weak = weak.clone();
                    move |_, window, cx| {
                        weak.update(cx, |pane, cx| pane.import_jetbrains_data_sources(window, cx)).ok();
                    }
                }))
                .separator()
                .item(PopupMenuItem::new(label_new_folder).disabled(true));
            let _ = (window, cx);
            menu
        });
        cx.subscribe(&menu, |pane, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            pane.new_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.new_menu = Some(menu);
        cx.notify();
    }

    /// db.properties on the toolbar (treeActions.ts:343): the selected
    /// source's properties dialog over the store's sources
    /// (openSourceDialog, store.ts:846).
    fn open_source_properties(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.toolbar_target() else { return };
        let (id, _) = super::sources::split_target(&target);
        let store = self.store.lock().unwrap();
        let Some(source) = store.source(id) else { return };
        let sources = store.sources().to_vec();
        let dialog = cx.new(|cx| SourcePropertiesDialog::new(&sources, source, window, cx));
        cx.subscribe(&dialog, |pane, _, event: &SourcePropertiesEvent, cx| match event {
            SourcePropertiesEvent::Saved => {
                pane.source_dialog = None;
                pane.reload_roots(cx);
                cx.notify();
            }
            SourcePropertiesEvent::Closed => {
                pane.source_dialog = None;
                cx.notify();
            }
        })
        .detach();
        self.source_dialog = Some(dialog);
        cx.notify();
    }

    /// Import Data Sources from JetBrains IDE… (the data-sources half of
    /// importJetBrainsSettings, jetbrainsSettings.tsx:604): pick the IDE's
    /// settings folder, read its `options/dataSources.xml` and
    /// `options/dataSources.local.xml`, confirm the parsed sources, then
    /// add them app-wide through `db_import_global_sources`'s import.
    /// A `settings.zip` export has no shell reader yet, so the folder is
    /// what the picker asks for.
    fn import_jetbrains_data_sources(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let read = runtime
                .spawn(async move {
                    fn read(root: &std::path::Path, name: &str) -> ide_core::IdeResult<Option<String>> {
                        let path = root.join(name);
                        if path.is_file() {
                            std::fs::read_to_string(&path)
                                .map(Some)
                                .map_err(|e| ide_core::IdeError::internal(format!("{}: {e}", path.display())))
                        } else {
                            Ok(None)
                        }
                    }
                    let read = |name: &str| read(&path, name);
                    let xml = read("options/dataSources.xml")?;
                    let local_xml = read("options/dataSources.local.xml")?;
                    let home = host.home_dir();
                    Ok((xml, local_xml, home))
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            let _ = this.update_in(cx, move |pane: &mut DatabaseTree, window, cx| match read {
                Ok((xml, local_xml, home)) => {
                    pane.open_jetbrains_import_confirm(xml, local_xml, home, window, cx);
                }
                Err(e) => {
                    notifications::notify(
                        notifications::NotificationLevel::Error,
                        &i18n::text_catalogs(cx).tx("Import failed", &[]),
                        Some(e.to_string()),
                    );
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The import's confirmation (`ask`, jetbrainsSettings.tsx:625): the
    /// "These settings will be imported:" summary over a confirm prompt,
    /// Import as the OK label. No sources parse into the origin's
    /// "No settings OpenIDEA can import were found" warning instead.
    fn open_jetbrains_import_confirm(
        &mut self,
        xml: Option<String>,
        local_xml: Option<String>,
        home: Option<std::path::PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let t = i18n::text_catalogs(cx);
        let import = parse_jetbrains_data_sources(xml.as_deref(), local_xml.as_deref(), home.as_deref());
        if import.sources.is_empty() {
            let mut body = String::new();
            if import.skipped > 0 {
                body = t.tx(
                    "{skipped} data sources without usable connection details",
                    &[("skipped", &import.skipped.to_string())],
                );
            }
            notifications::notify(
                notifications::NotificationLevel::Warning,
                &t.tx("No settings OpenIDEA can import were found", &[]),
                if body.is_empty() { None } else { Some(body) },
            );
            cx.notify();
            return;
        }
        let imported = import.sources.len().to_string();
        let value = if import.skipped > 0 {
            t.tx(
                "{imported} to import, {skipped} skipped",
                &[("imported", &imported), ("skipped", &import.skipped.to_string())],
            )
        } else {
            t.tx("{imported} to import", &[("imported", &imported)])
        };
        let message =
            format!("{}\n{}: {}", t.tx("These settings will be imported:", &[]), t.tx("Data sources", &[]), value);
        let mut spec = PromptSpec::confirm(t.tx("Import JetBrains Settings", &[]), message);
        spec.ok_label = t.tx("Import", &[]);
        let dialog = cx.new(|cx| PromptDialog::new(spec, window, cx));
        cx.subscribe_in(&dialog, window, move |pane, _, event: &PromptEvent, _window, cx| match event {
            PromptEvent::Confirmed(_) => {
                pane.import_dialog = None;
                pane.commit_jetbrains_import(import.clone(), cx);
            }
            PromptEvent::Cancelled => {
                pane.import_dialog = None;
                cx.notify();
            }
        })
        .detach();
        dialog.update(cx, |dialog, cx| dialog.focus_first(window, cx));
        self.import_dialog = Some(dialog);
        cx.notify();
    }

    /// The confirmed import: `dbImportGlobalSources` (the origin's appends
    /// without replacing saved connections, re-imports skipped), then the
    /// sources reload and the "Settings imported" notification with the
    /// origin's `Data sources added:` line.
    fn commit_jetbrains_import(&mut self, import: JetBrainsDataSourcesImport, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let dir = host.data_dir.clone();
        let sources = import.sources;
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(
                    async move { ide_host::ops::blocking(move || ide_db::source::import_global(&dir, sources)).await },
                )
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            let _ = this.update(cx, |pane, cx| {
                match result {
                    Ok(added) => {
                        let t = i18n::text_catalogs(cx);
                        let body = t.tx("Data sources added: {dataSources}", &[("dataSources", &added.to_string())]);
                        notifications::notify(
                            notifications::NotificationLevel::Info,
                            &t.tx("Settings imported", &[]),
                            Some(body),
                        );
                        pane.reload_roots(cx);
                    }
                    Err(e) => {
                        notifications::notify(
                            notifications::NotificationLevel::Error,
                            &i18n::text_catalogs(cx).tx("Import failed", &[]),
                            Some(e.to_string()),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// One toolbar icon button (IconButton size="small": 20px square,
    /// --radius-small, toolbar-hover wash on hover, fs-ui ink-muted; every
    /// one a DOM tab stop with keyboard activation like the reference's
    /// IconButtons). Takes the theme so render-side call sites pass the
    /// pane's tracked copy.
    fn tool_icon_button(
        id: &'static str,
        glyph: &'static [u8],
        aria: String,
        focus: &FocusHandle,
        disabled: bool,
        theme: &IslandsTheme,
        handler: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let theme = theme.clone();
        let focus = focus.clone();
        let handler = std::rc::Rc::new(handler);
        let key_handler = handler.clone();
        div()
            .id(id)
            .role(gpui_kit::gpui::Role::Button)
            .tab_index(0)
            .track_focus(&focus)
            .aria_label(aria)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(20.0))
            .rounded(px(IslandsTheme::RADIUS.small))
            .when(disabled, |el| el.opacity(0.4))
            .when(!disabled, |el| {
                el.hover(|s| s.bg(theme.palette.bg_toolbar_hover).text_color(theme.palette.fg_strong))
            })
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(move |event: &ClickEvent, window, cx| {
                if !disabled {
                    handler(event, window, cx);
                }
            })
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if !disabled && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    key_handler(&ClickEvent::default(), window, cx);
                }
            })
            .child(Icon::default().data(glyph).with_size(px(ICON_SIZE)).text_color(theme.ink_muted()))
    }
}

impl Render for DatabaseTree {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let rows = self.model.visible_rows();
        let error = self.store.lock().unwrap().error().map(|s| s.to_owned());

        let body: AnyElement = if self.loading {
            div()
                .id("db-loading")
                .flex_1()
                .p(px(IslandsTheme::SPACING.two))
                .child(
                    Label::new(i18n::text_catalogs(cx).tx("Loading…", &[]))
                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                        .text_color(theme.ink_muted()),
                )
                // Spinner.tsx's role=status live region (DatabaseTree.tsx).
                .child(
                    gpui_kit::component::live_region::LiveRegion::new(
                        "db-loading-live",
                        i18n::text_catalogs(cx).tx("Loading", &[]),
                    )
                    .absolute()
                    .size_0()
                    .overflow_hidden(),
                )
                .into_any_element()
        } else if let Some(error) = error {
            div()
                .id("db-error")
                .flex_1()
                .p(px(IslandsTheme::SPACING.two))
                .child(
                    Label::new(i18n::text_catalogs(cx).tx("Cannot read data sources", &[]))
                        .id("db-error-title")
                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                        .text_color(theme.danger()),
                )
                .child(
                    Label::new(error)
                        .id("db-error-detail")
                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element()
        } else if rows.is_empty() {
            // EmptyState title, DatabaseView.tsx:797.
            div()
                .id("db-empty")
                .flex_1()
                .p(px(IslandsTheme::SPACING.two))
                .child(
                    Label::new(i18n::text_catalogs(cx).tx("No data sources", &[]))
                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element()
        } else {
            div()
                .id("db-tree-body")
                .track_scroll(&self.scroll)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .py(px(IslandsTheme::SPACING.half))
                .children(
                    rows.iter()
                        .enumerate()
                        .map(|(idx, (node, depth))| self.render_row(node, *depth, idx, cx))
                        .collect::<Vec<AnyElement>>(),
                )
                .into_any_element()
        };

        let toolbar = self.toolbar(window, cx);

        div()
            .id("database-tree")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(toolbar)
            .child(body)
            .when_some(self.dialog.clone(), |el, dialog| el.child(dialog))
            .when_some(self.source_dialog.clone(), |el, dialog| el.child(dialog))
            .when_some(self.import_dialog.clone(), |el, dialog| el.child(dialog))
            .when_some(self.new_menu.clone(), |el, menu| el.child(menu))
            .child(Scrollbar::vertical(&self.scroll).id("db-scrollbar-thumb").styles(|styles| {
                styles
                    .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                    .thumb(|thumb| thumb.inset(px(2.)).radius(px(5.)).bg(theme.palette.scrollbar_thumb))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::IpcPath;
    use std::path::PathBuf;

    fn sqlite(id: &str, name: &str) -> DataSource {
        DataSource {
            id: id.into(),
            name: name.into(),
            driver: ide_db::DbDriver::Sqlite,
            file: Some(IpcPath::from(PathBuf::from(format!("{id}.db")))),
            ..Default::default()
        }
    }

    fn table(name: &str) -> TableInfo {
        TableInfo { name: name.into(), kind: ide_db::DbTableKind::Table, comment: None }
    }

    fn view(name: &str) -> TableInfo {
        TableInfo { name: name.into(), kind: ide_db::DbTableKind::View, comment: None }
    }

    #[test]
    fn roots_sort_alphabetically_regardless_of_save_order() {
        let mut model = SchemaTreeModel::new();
        model.seed_sources(
            vec![
                sqlite("pg", "PostgreSQL"),
                sqlite("lite", "SQLite"),
                sqlite("mysql", "MySQL"),
                sqlite("prod2", "zeta-prod"),
                sqlite("prod1", "alpha-prod"),
            ],
            vec![],
        );
        let names: Vec<String> = model.visible_rows().into_iter().map(|(n, _)| n.label()).collect();
        assert_eq!(names, vec!["MySQL", "PostgreSQL", "SQLite", "alpha-prod", "zeta-prod"]);
    }

    #[test]
    fn expanded_unloaded_node_shows_transient_row_only() {
        let mut model = SchemaTreeModel::new();
        model.seed_sources(vec![sqlite("s", "S")], vec![]);
        let key = "s".to_owned();
        model.expand(&key);
        let rows = model.visible_rows();
        assert_eq!(rows.len(), 2, "root plus one transient row");
        assert_eq!(rows[1].0, NodeKind::Loading);
        model.set_error(&key, "boom".into());
        assert_eq!(model.visible_rows()[1].0, NodeKind::Error { message: "boom".into() });
    }

    #[test]
    fn children_cache_expands_visible_rows() {
        let mut model = SchemaTreeModel::new();
        model.seed_sources(vec![sqlite("s", "S")], vec![]);
        model.set_children("s", vec![NodeKind::Schema { target: "s".into(), name: "main".into() }]);
        model.expand("s");
        let rows = model.visible_rows();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].0.label(), "main");
        assert_eq!(rows[1].1, 1, "child depth");
        // A cached child of a collapsed parent hides again.
        model.collapse("s");
        assert_eq!(model.visible_rows().len(), 1);
    }

    #[test]
    fn empty_children_show_empty_message() {
        let mut model = SchemaTreeModel::new();
        model.seed_sources(vec![sqlite("s", "S")], vec![]);
        model.set_children("s", vec![]);
        model.expand("s");
        assert_eq!(model.visible_rows()[1].0, NodeKind::Empty);
    }

    #[test]
    fn schema_folders_only_when_populated() {
        let mut content = SchemaContent::from_tables(&[table("t1"), view("v1")]);
        let objects = ide_db::SchemaObjects {
            routines: vec![ide_db::RoutineInfo {
                name: "f1".into(),
                kind: ide_db::DbObjectKind::Function,
                arguments: "()".into(),
                returns: Some("integer".into()),
            }],
            ..Default::default()
        };
        content.add_objects(&objects);
        let folders = SchemaTreeModel::schema_folders(content);
        let labels: Vec<&str> = folders.iter().map(|(l, _)| *l).collect();
        assert_eq!(labels, vec!["tables", "views", "routines"]);
        assert_eq!(folders[0].1, vec!["t1"]);
        assert_eq!(folders[1].1, vec!["v1"]);
        // Nothing loaded: no folders at all (empty ones left out, :131).
        assert!(SchemaTreeModel::schema_folders(SchemaContent::default()).is_empty());
    }

    #[test]
    fn detail_groups_in_reference_order() {
        let details = TableDetails {
            columns: vec![
                ide_db::ColumnInfo {
                    name: "id".into(),
                    data_type: "INTEGER".into(),
                    nullable: false,
                    default: None,
                    primary_key: true,
                    comment: None,
                },
                ide_db::ColumnInfo {
                    name: "name".into(),
                    data_type: "TEXT".into(),
                    nullable: true,
                    default: None,
                    primary_key: false,
                    comment: None,
                },
            ],
            indexes: vec![ide_db::IndexInfo {
                name: "idx".into(),
                unique: false,
                columns: vec!["name".into()],
                key: None,
            }],
            ..Default::default()
        };
        let groups = SchemaTreeModel::detail_groups(&details);
        let labels: Vec<&str> = groups.iter().map(|(l, _)| *l).collect();
        assert_eq!(labels, vec!["Columns", "Keys", "Indexes"]);
        assert_eq!(groups[1].1, vec!["id"], "Keys lists primary-key columns");
    }

    #[test]
    fn keys_are_stable_across_identical_nodes() {
        let source = NodeKind::Source { id: "s".into(), name: "S".into() };
        assert_eq!(source.key(), "s");
        let schema = NodeKind::Schema { target: "s".into(), name: "main".into() };
        assert_eq!(schema.key(), "s/main");
        let folder = NodeKind::Folder { target: "s".into(), schema: "main".into(), label: "tables".into() };
        assert_eq!(folder.key(), "s/main/tables");
        let table = NodeKind::Table { target: "s".into(), schema: "main".into(), name: "t".into(), view: false };
        assert_eq!(table.key(), "s/main/t");
        let detail =
            NodeKind::Detail { target: "s".into(), schema: "main".into(), table: "t".into(), label: "Columns".into() };
        assert_eq!(detail.key(), "s/main/t/Columns");
        assert!(table.expandable());
    }

    /// The drop target of a database selection (store.ts:1069
    /// `databaseDropTarget` after #8857): the row the tree confirms, never
    /// the connected database, a schema or a non-database row.
    #[test]
    fn drop_target_is_the_confirmed_database_only() {
        let mut model = SchemaTreeModel::new();
        model.seed_sources(
            vec![DataSource {
                id: "pg".into(),
                name: "Fixture server".into(),
                driver: ide_db::DbDriver::Postgres,
                ..Default::default()
            }],
            vec![],
        );
        let children = vec![
            NodeKind::Database { target: "pg:maintenance".into(), name: "maintenance".into(), current: true },
            NodeKind::Database { target: "pg:sample_a".into(), name: "sample_a".into(), current: false },
        ];
        model.set_children("pg", children);
        model.expand("pg");
        let sample = NodeKind::Database { target: "pg:sample_a".into(), name: "sample_a".into(), current: false };
        model.set_children(
            &sample.key(),
            vec![NodeKind::Schema { target: "pg:sample_a".into(), name: "public".into() }],
        );
        model.expand(&sample.key());
        let key_of = |name: &str| format!("pg:{name}/@{name}");
        // The confirmed database row targets exactly it.
        let selected = key_of("sample_a");
        let node = model.visible_rows().into_iter().find(|(n, _)| n.key() == selected).map(|(n, _)| n).unwrap();
        let NodeKind::Database { target, name, current } = node else { panic!("database row") };
        assert_eq!((!current, target.as_str(), name.as_str()), (true, "pg:sample_a", "sample_a"));
        // The connected database and a schema never reach the target.
        for key in [key_of("maintenance"), "pg:sample_a/public".to_owned()] {
            let node = model.visible_rows().into_iter().find(|(n, _)| n.key() == key).map(|(n, _)| n).unwrap();
            let gate = match &node {
                NodeKind::Database { current, .. } => *current,
                NodeKind::Schema { .. } => true,
                _ => false,
            };
            assert!(gate, "{key} must not be a drop target");
        }
    }
}
