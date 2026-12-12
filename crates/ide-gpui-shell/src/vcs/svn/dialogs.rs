//! The svn.* overlays (slice 5): Update Directory…, Cleanup, Lock…,
//! Unlock, Properties…, Relocate…, Merge From…, the repository
//! browser, Export from Subversion…, Switch to URL…, Compare with
//! Branch…, Configure Branches… and SVN Checkout Options (the browser's
//! Checkout… flow, svnCheckout.tsx). One overlay entity, one view per
//! dialog, the remote overlay's centred-card geometry. The Update
//! File (updateFiles) and row ops (copy URL, svn:ignore, reverse
//! merge) run straight through the host, no dialog.

use super::super::remote::{dialog_heading, field_label, i18n_catalog};
use super::core::{DEPTH_KEYS, MERGE_WHITESPACE_KEYS};
use super::core::{branch_choices, depth_of, format_merge_revision_flags, normalize_url, revision_error};
use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::gpui::AnyElement;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    SharedString, Styled, Task, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::svn as ops;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

/// Which dialog the overlay shows; one at a time (merge.rs rule).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SvnView {
    UpdateOptions,
    Cleanup,
    Lock,
    Unlock,
    Relocate,
    Properties,
    Merge,
    Browser,
    Export,
    Switch,
    Compare,
    ConfigureBranches,
    Checkout,
    /// New/Edit Repository Location (svnCheckout.tsx:126
    /// RepositoryLocationDialog).
    LocationAsk,
    /// Choose Revision (svnCheckout.tsx:569 RevisionChooser).
    ChooseRevision,
}

/// What opened the overlay (the svn.* action ids; main.rs routes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SvnAction {
    UpdateOptions(Option<String>),
    Cleanup(Option<String>),
    Lock(Vec<String>),
    Unlock(Vec<String>),
    Relocate(Option<String>),
    Properties(String),
    Merge(Option<String>),
    Browser(Option<String>),
    Export(Option<String>),
    Switch(Option<String>),
    Compare(Option<String>, Option<String>),
    ConfigureBranches(Option<String>),
    /// Check Out of the browser's selected folder (svnBrowser.tsx
    /// checkoutTarget → askSvnCheckout, svnCheckout.tsx:830-848).
    Checkout(String),
}

/// What the overlay tells the shell (merge.rs MergeEvent shape).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SvnEvent {
    /// An op succeeded: refresh and show the notice.
    Done { title: String },
    /// An op finished with conflicts: show the warning notice.
    Conflicts { title: String },
    /// An op failed: show the error notice.
    Failed { message: String },
    /// A file needs opening (the browser's preview of a picked file).
    Closed,
    /// Discard Location needs its confirm answered (svnCheckout.tsx
    /// discard's confirmDialog); the shell's prompt overlay asks.
    ConfirmDiscard { url: String },
}

impl EventEmitter<SvnEvent> for SvnOverlay {}

/// The overlay: every svn dialog, one view at a time.
pub struct SvnOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    view: SvnView,
    focus_handle: FocusHandle,
    /// The running op's task slot (the A5-5 rule: refreshes never take it).
    _op: Option<Task<()>>,
    /// The secondary load slot (branch layout, sources, properties).
    _load: Option<Task<()>>,

    // Update Directory / Export / Merge shared fields
    repo: Option<String>,
    revision_input: gpui_kit::Entity<InputState>,
    depth_select: gpui_kit::Entity<SelectState<Vec<String>>>,
    set_depth: bool,
    ignore_externals: bool,

    // Cleanup
    remove_unversioned: bool,
    remove_ignored: bool,
    include_externals: bool,
    vacuum_pristines: bool,

    // Lock / Unlock
    lock_paths: Vec<String>,
    /// The focused paths the Update Directory form updates
    /// (openSvnUpdateOptionsDialog's paths, svnWcOps.tsx).
    update_paths: Vec<String>,
    lock_comment: gpui_kit::Entity<InputState>,
    lock_steal: bool,
    unlock_force: bool,

    // Relocate / Switch / Export / Merge source / Compare target
    url_input: gpui_kit::Entity<InputState>,
    ignore_ancestry: bool,
    export_dest: gpui_kit::Entity<InputState>,
    export_overwrite: bool,

    // Properties
    prop_path: String,
    prop_rows: Vec<PropRow>,
    prop_recursive: bool,

    // Merge
    merge_source: gpui_kit::Entity<InputState>,
    merge_revisions: gpui_kit::Entity<InputState>,
    merge_mode: u8, // 0 all, 1 select, 2 reintegrate
    merge_record_only: bool,
    merge_force: bool,
    merge_dry_run: bool,
    whitespace_select: gpui_kit::Entity<SelectState<Vec<String>>>,
    merge_sources: Vec<ops::SvnMergeSource>,
    eligible: Vec<ops::SvnEligibleRevision>,
    eligible_selected: HashSet<u64>,
    _eligible: Option<Task<()>>,

    // Browser
    browser_root: String,
    browser_roots: Vec<String>,
    /// The repository locations (svnLocations.ts urls), newest first;
    /// `browser_roots` mirrors them for the tree. The typed history
    /// (typedUrls) feeds the Ask dialog's Recent repository URLs menu.
    locations: Vec<String>,
    typed_urls: Vec<String>,
    locations_loaded: bool,
    /// The Ask dialog's pre-filled URL when editing, empty when adding.
    location_ask_initial: String,
    /// Choose Revision's loaded commits and the picked revision id
    /// (svnCheckout.tsx:569 RevisionChooser's `picked`).
    revision_rows: Vec<ide_vcs::Commit>,
    revision_picked: Option<String>,
    /// The browser's effective revision (effectiveRev, svnBrowser.tsx:113):
    /// the revision its listings and history read; empty = HEAD. The browser
    /// has no revision bar yet, so this stays empty and Checkout opens on
    /// the HEAD strategy, as the TS does with no revision typed.
    browser_revision: String,
    browser_expanded: HashSet<String>,
    browser_children: Vec<(String, Vec<ops::SvnRemoteEntry>)>,
    browser_selected: Option<(String, bool)>,
    browser_detail: u8, // 0 history, 1 preview
    browser_history: Vec<ide_vcs::Commit>,
    browser_preview: Option<String>,
    _browser: Option<Task<()>>,

    // Compare / ConfigureBranches
    compare_path: Option<String>,
    compare_results: Vec<ops::SvnBranchCompareEntry>,
    compare_choices: Vec<(String, String)>,
    branches_trunk: gpui_kit::Entity<InputState>,
    branches_locations: Vec<String>,
    branches_new: gpui_kit::Entity<InputState>,

    // Checkout (svnCheckout.tsx's options dialog)
    checkout_url: String,
    checkout_relative_path: String,
    checkout_base_dir: String,
    checkout_targets: Vec<String>,
    checkout_target: Option<String>,
    checkout_specified: bool,
    checkout_depth: gpui_kit::Entity<SelectState<Vec<String>>>,
    checkout_externals: bool,

    busy: bool,
    error: Option<String>,
    log: Vec<String>,
}

/// One properties row (svnWcOps.tsx DiffRow).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropRow {
    pub name: String,
    pub value: String,
    pub deleted: bool,
    pub base_value: Option<String>,
}

impl PropRow {
    /// The row's status badge (statusBadge, svnWcOps.tsx:503-508).
    pub fn status(&self) -> Option<&'static str> {
        if self.deleted {
            Some("Deleted")
        } else if self.base_value.is_none() {
            Some("Added")
        } else if Some(&self.value) != self.base_value.as_ref() {
            Some("Modified")
        } else {
            None
        }
    }
}

impl SvnOverlay {
    pub fn new(action: SvnAction, host: Arc<ide_host::Host>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let revision_input = cx.new(|cx| InputState::new(window, cx));
        let depth_options: Vec<String> = DEPTH_KEYS.iter().map(|s| s.to_string()).collect();
        let depth_select =
            cx.new(|cx| SelectState::new(depth_options, Some(gpui_kit::base::IndexPath::default().row(0)), window, cx));
        let lock_comment = cx.new(|cx| InputState::new(window, cx));
        let url_input = cx.new(|cx| InputState::new(window, cx));
        let export_dest = cx.new(|cx| InputState::new(window, cx));
        let merge_source = cx.new(|cx| InputState::new(window, cx));
        let merge_revisions = cx.new(|cx| InputState::new(window, cx));
        let whitespace_options: Vec<String> = MERGE_WHITESPACE_KEYS.iter().map(|s| s.to_string()).collect();
        let whitespace_select = cx.new(|cx| {
            SelectState::new(whitespace_options, Some(gpui_kit::base::IndexPath::default().row(0)), window, cx)
        });
        let branches_trunk = cx.new(|cx| InputState::new(window, cx));
        let branches_new = cx.new(|cx| InputState::new(window, cx));
        let checkout_depth_options: Vec<String> =
            super::checkout::CHECKOUT_DEPTH_KEYS.iter().map(|s| s.to_string()).collect();
        let checkout_depth = cx.new(|cx| {
            SelectState::new(checkout_depth_options, Some(gpui_kit::base::IndexPath::default().row(0)), window, cx)
        });
        let focus_handle = cx.focus_handle();

        let (view, repo) = match &action {
            SvnAction::UpdateOptions(repo) => (SvnView::UpdateOptions, repo.clone()),
            SvnAction::Cleanup(repo) => (SvnView::Cleanup, repo.clone()),
            SvnAction::Lock(_) => (SvnView::Lock, None),
            SvnAction::Unlock(_) => (SvnView::Unlock, None),
            SvnAction::Relocate(repo) => (SvnView::Relocate, repo.clone()),
            SvnAction::Properties(path) => (SvnView::Properties, Some(path.clone())),
            SvnAction::Merge(repo) => (SvnView::Merge, repo.clone()),
            SvnAction::Browser(url) => (SvnView::Browser, url.clone()),
            SvnAction::Export(source) => (SvnView::Export, source.clone()),
            SvnAction::Switch(repo) => (SvnView::Switch, repo.clone()),
            SvnAction::Compare(repo, _) => (SvnView::Compare, repo.clone()),
            SvnAction::ConfigureBranches(repo) => (SvnView::ConfigureBranches, repo.clone()),
            SvnAction::Checkout(url) => (SvnView::Checkout, Some(url.clone())),
        };
        let lock_paths = match &action {
            SvnAction::Lock(paths) | SvnAction::Unlock(paths) => paths.clone(),
            _ => Vec::new(),
        };
        let prop_path = match &action {
            SvnAction::Properties(path) => path.clone(),
            _ => String::new(),
        };
        let compare_path = match &action {
            SvnAction::Compare(_, path) => path.clone(),
            _ => None,
        };
        let compare_choices = Vec::new();

        let mut this = Self {
            theme,
            host,
            view,
            focus_handle,
            _op: None,
            _load: None,
            repo,
            revision_input,
            depth_select,
            set_depth: false,
            ignore_externals: false,
            remove_unversioned: false,
            remove_ignored: false,
            include_externals: false,
            vacuum_pristines: false,
            lock_paths,
            update_paths: Vec::new(),
            lock_comment,
            lock_steal: false,
            unlock_force: false,
            url_input,
            ignore_ancestry: false,
            export_dest,
            export_overwrite: false,
            prop_path,
            prop_rows: Vec::new(),
            prop_recursive: false,
            merge_source,
            merge_revisions,
            merge_mode: 0,
            merge_record_only: false,
            merge_force: false,
            merge_dry_run: false,
            whitespace_select,
            merge_sources: Vec::new(),
            eligible: Vec::new(),
            eligible_selected: HashSet::new(),
            _eligible: None,
            browser_root: String::new(),
            browser_roots: Vec::new(),
            locations: Vec::new(),
            typed_urls: Vec::new(),
            locations_loaded: false,
            location_ask_initial: String::new(),
            revision_rows: Vec::new(),
            revision_picked: None,
            browser_revision: String::new(),
            browser_expanded: HashSet::new(),
            browser_children: Vec::new(),
            browser_selected: None,
            browser_detail: 0,
            browser_history: Vec::new(),
            browser_preview: None,
            _browser: None,
            compare_path,
            compare_results: Vec::new(),
            compare_choices,
            branches_trunk,
            branches_locations: Vec::new(),
            branches_new,
            checkout_url: String::new(),
            checkout_relative_path: String::new(),
            checkout_base_dir: String::new(),
            checkout_targets: Vec::new(),
            checkout_target: None,
            checkout_specified: false,
            checkout_depth,
            checkout_externals: true,
            busy: false,
            error: None,
            log: Vec::new(),
        };
        this.open_action(action, window, cx);
        this
    }

    /// Sets the focused paths the Update Directory form updates
    /// (main.rs' svn.updateOptions drain).
    pub fn set_update_paths(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        self.update_paths = paths;
        cx.notify();
    }

    /// An action on an already-open overlay swaps the dialog.
    pub fn run_action(&mut self, action: SvnAction, window: &mut Window, cx: &mut Context<Self>) {
        self.open_action(action, window, cx);
        cx.notify();
    }

    /// The overlay's Esc seam (uitest svn_cancel).
    pub fn uitest_cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(SvnEvent::Closed);
    }

    /// The current dialog as a stable number for expect_svn_view:
    /// 0 updateOptions, 1 cleanup, 2 lock, 3 unlock, 4 relocate,
    /// 5 properties, 6 merge, 7 browser, 8 export, 9 switch,
    /// 10 compare, 11 branches, 12 checkout, 13 location ask,
    /// 14 choose revision.
    pub fn uitest_view(&self) -> usize {
        match self.view {
            SvnView::UpdateOptions => 0,
            SvnView::Cleanup => 1,
            SvnView::Lock => 2,
            SvnView::Unlock => 3,
            SvnView::Relocate => 4,
            SvnView::Properties => 5,
            SvnView::Merge => 6,
            SvnView::Browser => 7,
            SvnView::Export => 8,
            SvnView::Switch => 9,
            SvnView::Compare => 10,
            SvnView::ConfigureBranches => 11,
            SvnView::Checkout => 12,
            SvnView::LocationAsk => 13,
            SvnView::ChooseRevision => 14,
        }
    }

    fn open_action(&mut self, action: SvnAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            SvnAction::UpdateOptions(repo) => {
                self.view = SvnView::UpdateOptions;
                self.repo = repo;
            }
            SvnAction::Cleanup(repo) => {
                self.view = SvnView::Cleanup;
                self.repo = repo;
            }
            SvnAction::Lock(paths) => {
                self.view = SvnView::Lock;
                self.lock_paths = paths;
            }
            SvnAction::Unlock(paths) => {
                self.view = SvnView::Unlock;
                self.lock_paths = paths;
            }
            SvnAction::Relocate(repo) => {
                self.view = SvnView::Relocate;
                self.repo = repo;
                self.load_repository_url(window, cx);
            }
            SvnAction::Properties(path) => {
                self.view = SvnView::Properties;
                self.prop_path = path;
                self.load_properties(cx);
            }
            SvnAction::Merge(repo) => {
                self.view = SvnView::Merge;
                self.repo = repo;
                self.load_merge_sources(window, cx);
            }
            SvnAction::Browser(url) => {
                self.view = SvnView::Browser;
                // The locations always show (svnLocations.ts loadSvnLocations);
                // a Browser(url) action only picks the initial selection.
                self.load_locations(cx);
                if let Some(url) = url {
                    let clean = normalize_url(&url);
                    if !clean.is_empty() {
                        self.browser_root = clean.clone();
                        self.browser_selected = Some((clean.clone(), true));
                        self.browser_expanded.insert(clean.clone());
                        if !self.locations.iter().any(|u| u == &clean) {
                            self.locations.insert(0, clean.clone());
                            self.browser_roots = self.locations.clone();
                        }
                        self.load_dir(clean, cx);
                    }
                }
            }
            SvnAction::Export(source) => {
                self.view = SvnView::Export;
                self.repo = source;
            }
            SvnAction::Switch(repo) => {
                self.view = SvnView::Switch;
                self.repo = repo;
                self.load_branch_choices(window, cx);
            }
            SvnAction::Compare(repo, path) => {
                self.view = SvnView::Compare;
                self.repo = repo;
                self.compare_path = path;
                self.load_branch_choices(window, cx);
            }
            SvnAction::ConfigureBranches(repo) => {
                self.view = SvnView::ConfigureBranches;
                self.repo = repo;
                self.load_working_copy_for_branches(window, cx);
            }
            SvnAction::Checkout(url) => {
                self.view = SvnView::Checkout;
                self.checkout_open(url, window, cx);
            }
        }
        let _ = window;
    }

    // ---- submit arms (one per dialog, runOp semantics) ----

    /// Update Directory's submit (svnUpdateOptionsDialog.submit):
    /// revision must be HEAD or numeric; the log collects the stream.
    pub fn submit_update(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let rev = self.revision(cx);
        let trimmed = rev.trim();
        if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("HEAD") && !trimmed.chars().all(|c| c.is_ascii_digit())
        {
            self.error = Some(i18n_catalog(cx, "Enter HEAD or a numeric revision"));
            cx.notify();
            return;
        }
        let host = self.host.clone();
        let repo = self.repo.clone().map(path_to_buf);
        let paths = if self.update_paths.is_empty() {
            vec![repo.clone().unwrap_or_else(|| PathBuf::from("."))]
        } else {
            self.update_paths.clone().into_iter().map(path_to_buf).collect()
        };
        let depth = self.depth_of(cx);
        let set_depth = self.set_depth;
        let ignore_externals = self.ignore_externals;
        self.busy = true;
        self.log.clear();
        cx.notify();
        let revision = trimmed.to_string();
        self._op = Some(cx.spawn(async move |this, cx| {
            let options = ops::SvnUpdateOptions {
                revision: (!revision.is_empty()).then_some(revision),
                depth: Some(depth),
                set_depth,
                ignore_externals,
            };
            let result = ops::svn_update_options(
                &host,
                WindowRegistry::MAIN,
                repo,
                ide_core::RequestId::next(),
                paths,
                options,
                ide_host::ops::Channel::new(|_| {}),
            )
            .await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                this._op = None;
                match result {
                    Ok(res) if res.conflicted > 0 => {
                        // svnWcOps.tsx:359-371: the warning notice with the
                        // Resolve action, not the info notice.
                        let t = i18n::text_catalogs(cx);
                        this.error = None;
                        cx.emit(SvnEvent::Conflicts {
                            title: t.tx(
                                "Update finished with {conflicted} conflicts",
                                &[("conflicted", res.conflicted.to_string().as_str())],
                            ),
                        });
                    }
                    Ok(res) => {
                        let t = i18n::text_catalogs(cx);
                        let title = match res.revision {
                            Some(r) => t.tx("Updated to r{revision}", &[("revision", r.to_string().as_str())]),
                            None => t.tx("Updated working copy", &[]),
                        };
                        this.error = None;
                        cx.emit(SvnEvent::Done { title });
                    }
                    Err(e) => this.error = Some(e.message.clone()),
                }
                cx.notify();
            });
        }));
    }

    /// Cleanup's submit (SvnCleanupDialog.submit, svn_cleanup_options).
    pub fn submit_cleanup(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let host = self.host.clone();
        let repo = self.repo.clone().map(path_to_buf);
        let options = ops::SvnCleanupOptions {
            remove_unversioned: self.remove_unversioned,
            remove_ignored: self.remove_ignored,
            include_externals: self.include_externals,
            vacuum_pristines: self.vacuum_pristines,
        };
        self.busy = true;
        cx.notify();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = ops::svn_cleanup_options(&host, WindowRegistry::MAIN, repo, options).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                this._op = None;
                match result {
                    Ok(()) => {
                        this.error = None;
                        cx.emit(SvnEvent::Done { title: i18n_catalog(cx, "Subversion cleanup completed") });
                    }
                    Err(e) => this.error = Some(e.message.clone()),
                }
                cx.notify();
            });
        }));
    }

    /// Lock's submit (svnLock, svn.tsx:69-82).
    pub fn submit_lock(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.lock_paths.is_empty() {
            return;
        }
        let host = self.host.clone();
        let paths = self.lock_paths.clone().into_iter().map(path_to_buf).collect::<Vec<_>>();
        let comment = self.input_text(&self.lock_comment, cx);
        let steal = self.lock_steal;
        self.busy = true;
        cx.notify();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = ops::svn_lock(&host, WindowRegistry::MAIN, paths, comment, steal).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                this._op = None;
                match result {
                    Ok(()) => {
                        this.error = None;
                        cx.emit(SvnEvent::Done { title: i18n_catalog(cx, "Locked") });
                    }
                    Err(e) => this.error = Some(e.message.clone()),
                }
                cx.notify();
            });
        }));
    }

    /// Unlock's submit (SvnUnlockDialog.submit, svn_unlock).
    pub fn submit_unlock(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.lock_paths.is_empty() {
            return;
        }
        let host = self.host.clone();
        let paths = self.lock_paths.clone().into_iter().map(path_to_buf).collect::<Vec<_>>();
        let force = self.unlock_force;
        self.busy = true;
        cx.notify();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = ops::svn_unlock(&host, WindowRegistry::MAIN, paths, force).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                this._op = None;
                match result {
                    Ok(()) => {
                        this.error = None;
                        let t = i18n::text_catalogs(cx);
                        let title =
                            t.tx("Unlocked {length} files", &[("length", this.lock_paths.len().to_string().as_str())]);
                        cx.emit(SvnEvent::Done { title });
                    }
                    Err(e) => this.error = Some(e.message.clone()),
                }
                cx.notify();
            });
        }));
    }

    /// Relocate's submit (svnRelocate, svn.tsx:88-105): the new URL
    /// must differ from the current one.
    pub fn submit_relocate(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let url = normalize_url(&self.input_text(&self.url_input, cx));
        if url.is_empty() || !url.contains("://") {
            self.error = Some(i18n_catalog(cx, "Enter a repository URL"));
            cx.notify();
            return;
        }
        let host = self.host.clone();
        let repo = self.repo.clone().map(path_to_buf);
        let target = url.clone();
        self.busy = true;
        cx.notify();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = ops::svn_relocate(&host, WindowRegistry::MAIN, repo, target.clone()).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                this._op = None;
                match result {
                    Ok(()) => {
                        this.error = None;
                        let t = i18n::text_catalogs(cx);
                        cx.emit(SvnEvent::Done { title: t.tx("Relocated to {value}", &[("value", target.as_str())]) });
                    }
                    Err(e) => this.error = Some(e.message.clone()),
                }
                cx.notify();
            });
        }));
    }

    /// Properties' save (SvnPropertiesDiffDialog.save): one serial
    /// svn_set_property_options per change, deletes then sets.
    pub fn submit_properties(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.prop_rows.is_empty() {
            return;
        }
        let before: Vec<(String, String)> = self
            .prop_rows
            .iter()
            .filter(|r| r.base_value.is_some())
            .map(|r| (r.name.clone(), r.base_value.clone().unwrap_or_default()))
            .collect();
        let after: Vec<(String, Option<String>)> = self
            .prop_rows
            .iter()
            .filter(|r| !r.deleted)
            .map(|r| (r.name.trim().to_string(), Some(r.value.clone())))
            .collect();
        let changes = super::core::property_changes(&before, &after);
        if changes.is_empty() {
            cx.emit(SvnEvent::Closed);
            return;
        }
        let host = self.host.clone();
        let path = path_to_buf(self.prop_path.clone());
        let recursive = self.prop_recursive;
        self.busy = true;
        cx.notify();
        self._op = Some(cx.spawn(async move |this, cx| {
            let mut failure = None;
            for (name, value) in &changes {
                // Serial propset/propdel calls: svn's wc.db takes one
                // writer (svnWcOps.tsx:489-491).
                if let Err(e) = ops::svn_set_property_options(
                    &host,
                    WindowRegistry::MAIN,
                    path.clone(),
                    name.clone(),
                    value.clone(),
                    recursive,
                )
                .await
                {
                    failure = Some(e.message);
                    break;
                }
            }
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                this._op = None;
                match failure {
                    None => {
                        this.error = None;
                        cx.emit(SvnEvent::Done { title: i18n_catalog(cx, "Properties saved") });
                    }
                    Some(message) => this.error = Some(message),
                }
                cx.notify();
            });
        }));
    }

    /// Merge's submit (SvnMergeDialog.submit) over svn_merge; reverse
    /// merge (svn.revertRevision) and Update File run outside the
    /// overlay, in main.rs's action drains.
    pub fn submit_merge(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let source = normalize_url(&self.input_text(&self.merge_source, cx));
        if source.is_empty() {
            self.error = Some(i18n_catalog(cx, "Select or enter a merge source URL"));
            cx.notify();
            return;
        }
        let revisions = if self.merge_mode == 1 {
            let text = self.input_text(&self.merge_revisions, cx).trim().to_string();
            if text.is_empty() {
                let mut picked: Vec<u64> = self.eligible_selected.iter().copied().collect();
                picked.sort_unstable();
                if picked.is_empty() {
                    self.error = Some(i18n_catalog(cx, "Select at least one revision or enter a revision range"));
                    cx.notify();
                    return;
                }
                Some(picked.into_iter().map(|r| r.to_string()).collect::<Vec<_>>().join(","))
            } else {
                Some(text)
            }
        } else {
            None
        };
        if let Some(rev) = &revisions
            && format_merge_revision_flags(rev).is_none()
        {
            self.error = Some(i18n_catalog(cx, "Enter revisions like 100:120 or 105,108"));
            cx.notify();
            return;
        }
        let host = self.host.clone();
        let repo = self.repo.clone().map(path_to_buf);
        let request = ide_core::RequestId::next();
        let options = ops::SvnMergeOptions {
            source_url: source.clone(),
            revisions,
            reintegrate: self.merge_mode == 2,
            dry_run: self.merge_dry_run,
            record_only: self.merge_record_only,
            ignore_ancestry: self.ignore_ancestry,
            force: self.merge_force,
            ignore_whitespace: self.whitespace_selection(cx),
            depth: Some(self.depth_of(cx)),
        };
        self.busy = true;
        cx.notify();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = ops::svn_merge(
                &host,
                WindowRegistry::MAIN,
                repo,
                request,
                options,
                ide_host::ops::Channel::new(|_| {}),
            )
            .await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                this._op = None;
                match result {
                    Ok(res) if res.conflicted > 0 => {
                        this.error = None;
                        let t = i18n::text_catalogs(cx);
                        cx.emit(SvnEvent::Conflicts {
                            title: t.tx(
                                "Merge finished with {conflicted} conflicts",
                                &[("conflicted", res.conflicted.to_string().as_str())],
                            ),
                        });
                    }
                    Ok(res) => {
                        this.error = None;
                        let t = i18n::text_catalogs(cx);
                        cx.emit(SvnEvent::Done {
                            title: t.tx("Merged from {trimmedSource}", &[("trimmedSource", source.as_str())]),
                        });
                        this.log = res.output;
                    }
                    Err(e) => this.error = Some(e.message.clone()),
                }
                cx.notify();
            });
        }));
    }

    /// Export's submit (SvnExportDialog.submit, svn_export).
    pub fn submit_export(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let source = self.input_text(&self.url_input, cx).trim().to_string();
        let dest = self.input_text(&self.export_dest, cx).trim().to_string();
        if source.is_empty() {
            self.error = Some(i18n_catalog(cx, "Enter a Subversion URL or working copy path to export"));
            cx.notify();
            return;
        }
        if dest.is_empty() {
            self.error = Some(i18n_catalog(cx, "Select a destination directory"));
            cx.notify();
            return;
        }
        if revision_error(&self.revision(cx)).is_some() {
            self.error = Some(i18n_catalog(cx, "Enter HEAD, a numeric revision, or {YYYY-MM-DD}"));
            cx.notify();
            return;
        }
        let host = self.host.clone();
        let revision = self.revision(cx).trim().to_string();
        let revision = (!revision.is_empty()).then_some(revision);
        let depth = Some(self.depth_of(cx));
        let ignore_externals = self.ignore_externals;
        let overwrite = self.export_overwrite;
        let dest_path = path_to_buf(dest.clone());
        self.busy = true;
        self.log.clear();
        cx.notify();
        let src = source.clone();
        self._op = Some(cx.spawn(async move |this, cx| {
            let request = ide_core::RequestId::next();
            let result = ops::svn_export(
                &host,
                WindowRegistry::MAIN,
                request,
                src.clone(),
                dest_path.clone(),
                revision,
                depth,
                Some(ignore_externals),
                Some(overwrite),
                ide_host::ops::Channel::new(|_| {}),
            )
            .await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                this._op = None;
                match result {
                    Ok(()) => {
                        this.error = None;
                        let t = i18n::text_catalogs(cx);
                        cx.emit(SvnEvent::Done {
                            title: t.tx("Exported Subversion tree to {dst}", &[("dst", dest.as_str())]),
                        });
                    }
                    Err(e) => this.error = Some(e.message.clone()),
                }
                cx.notify();
            });
        }));
    }

    /// Check Out's prelude (askSvnCheckout, svnCheckout.tsx:830-848):
    /// Destination Directory (chooseCheckoutDirectory, the OS picker),
    /// and the relative path the checkout is named by (relativePathOf:
    /// svn_url_repository_root unless the browser's root itself).
    pub fn checkout_open(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        self.checkout_url = normalize_url(&url);
        self.error = None;
        // The browser's effective revision seeds the Specified strategy
        // (svnBrowser.tsx:166 passes effectiveRev into askSvnCheckout;
        // svnCheckout.tsx:628-633: non-empty and not HEAD checks the radio
        // and fills the revision field).
        let seeded = self.browser_revision.trim().to_string();
        let has_seeded = !seeded.is_empty() && !seeded.eq_ignore_ascii_case("HEAD");
        self.checkout_specified = has_seeded;
        if has_seeded {
            self.revision_input.update(cx, |state, cx| state.set_value(seeded, window, cx));
        }
        // Destination Directory (chooseCheckoutDirectory, svnCheckout.tsx:817-824):
        // the OS picker runs before the async work
        // (clone.rs:232-236 create_repository's shape).
        let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(i18n_catalog(cx, "Destination Directory").into()),
        });
        let is_root = self.browser_selected.as_ref().map(|(_, r)| *r).unwrap_or(true);
        let host = self.host.clone();
        let url_for_root = self.checkout_url.clone();
        self._load = Some(cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                let _ = this.update(cx, |_this: &mut Self, cx| cx.emit(SvnEvent::Closed));
                return;
            };
            let Some(dir) = paths.into_iter().next() else {
                let _ = this.update(cx, |_this: &mut Self, cx| cx.emit(SvnEvent::Closed));
                return;
            };
            // relativePathOf (svnCheckout.tsx:823-828)
            let root = if is_root {
                None
            } else {
                ops::svn_url_repository_root(
                    &host,
                    WindowRegistry::MAIN,
                    ide_core::RequestId::next(),
                    url_for_root.clone(),
                )
                .await
                .ok()
            };
            let _ = this.update_in(cx, |this: &mut Self, _window, cx| {
                let dir = dir.to_string_lossy().into_owned();
                let relative = super::checkout::checkout_relative_path(&this.checkout_url, root.as_deref());
                let targets = super::checkout::checkout_targets(&dir, &relative);
                // The TS picks `dir` when it is a target, the first otherwise
                // (svnCheckout.tsx:630).
                let target = if targets.contains(&dir) { Some(dir.clone()) } else { targets.first().cloned() };
                this.checkout_base_dir = dir;
                this.checkout_relative_path = relative;
                this.checkout_targets = targets;
                this.checkout_target = target;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The options dialog's `…` browse (chooseDir, svnCheckout.tsx:654-661):
    /// re-picks the base folder and recomputes the targets.
    pub fn checkout_choose_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            // chooseCheckoutDirectory's title (svnCheckout.tsx:817).
            prompt: Some(i18n_catalog(cx, "Destination Directory").into()),
        });
        let relative = self.checkout_relative_path.clone();
        self._load = Some(cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else { return };
            let Some(dir) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |this: &mut Self, cx| {
                let dir = dir.to_string_lossy().into_owned();
                let targets = super::checkout::checkout_targets(&dir, &relative);
                let target = if targets.contains(&dir) { Some(dir.clone()) } else { targets.first().cloned() };
                this.checkout_base_dir = dir;
                this.checkout_targets = targets;
                this.checkout_target = target;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Check Out's submit (finish + runSvnCheckout, svnCheckout.tsx:640-653
    /// and clone.tsx:193): `svn_checkout` with the plan; the streamed lines
    /// collect into the log and the notice names the checked-out folder.
    pub fn submit_checkout(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let revision_text = if self.checkout_specified {
            let rev = self.input_text(&self.revision_input, cx).trim().to_string();
            if rev.is_empty() { "HEAD".to_string() } else { rev }
        } else {
            "HEAD".to_string()
        };
        if super::core::revision_error(&revision_text).is_some() {
            let t = i18n::text_catalogs(cx);
            self.error =
                Some(t.tx("Invalid svn revision: {revisionText}", &[("revisionText", revision_text.as_str())]));
            cx.notify();
            return;
        }
        let Some(target) = self.checkout_target.clone() else {
            self.error = Some(i18n_catalog(cx, "Select a destination directory"));
            cx.notify();
            return;
        };
        let plan = super::checkout::SvnCheckoutPlan::finish(
            self.checkout_url.clone(),
            target,
            revision_text,
            self.checkout_depth_of(cx),
            self.checkout_externals,
        );
        let host = self.host.clone();
        let name = std::path::Path::new(&plan.dest)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| plan.dest.clone());
        self.busy = true;
        self.log.clear();
        cx.notify();
        self._op = Some(cx.spawn(async move |this, cx| {
            let lines: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
            let sink = lines.clone();
            let result = ops::svn_checkout(
                &host,
                WindowRegistry::MAIN,
                ide_core::RequestId::next(),
                plan.url,
                path_to_buf(plan.dest),
                ide_host::ops::Channel::new(move |line| {
                    if let Ok(mut log) = sink.lock()
                        && log.len() < 500
                    {
                        log.push(line);
                    }
                }),
                plan.revision,
                Some(plan.depth),
                Some(plan.ignore_externals),
                Some(true),
            )
            .await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                this._op = None;
                this.log = lines.lock().map(|l| l.clone()).unwrap_or_default();
                match result {
                    Ok(()) => {
                        this.error = None;
                        let t = i18n::text_catalogs(cx);
                        cx.emit(SvnEvent::Done { title: t.tx("Checked out {name}", &[("name", name.as_str())]) });
                    }
                    Err(e) => this.error = Some(e.message.clone()),
                }
                cx.notify();
            });
        }));
    }

    /// The checkout dialog's selected depth (CHECKOUT_DEPTHS' row).
    fn checkout_depth_of(&self, cx: &App) -> ops::SvnDepth {
        let index = self.checkout_depth.read(cx).selected_index(cx).map(|i| i.row).unwrap_or(0);
        super::core::depth_of(index)
    }

    /// Switch's submit (SvnSwitchUrlDialog.submit, svn_switch_url).
    pub fn submit_switch(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let url = normalize_url(&self.input_text(&self.url_input, cx));
        if url.is_empty() || !url.contains("://") {
            self.error = Some(i18n_catalog(cx, "Enter a valid Subversion repository URL"));
            cx.notify();
            return;
        }
        if revision_error(&self.revision(cx)).is_some() {
            self.error = Some(i18n_catalog(cx, "Enter HEAD, a numeric revision, or {YYYY-MM-DD}"));
            cx.notify();
            return;
        }
        let host = self.host.clone();
        let target = self.repo.clone().unwrap_or_default();
        let request = ide_core::RequestId::next();
        let revision = {
            let rev = self.revision(cx).trim().to_string();
            (!rev.is_empty()).then_some(rev)
        };
        let depth = Some(self.depth_of(cx));
        let ignore_ancestry = self.ignore_ancestry;
        let url_for_note = url.clone();
        self.busy = true;
        cx.notify();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = ops::svn_switch_url(
                &host,
                WindowRegistry::MAIN,
                request,
                Some(path_to_buf(target.clone())),
                url.clone(),
                revision,
                depth,
                Some(ignore_ancestry),
            )
            .await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                this._op = None;
                match result {
                    Ok(_) => {
                        this.error = None;
                        let t = i18n::text_catalogs(cx);
                        cx.emit(SvnEvent::Done {
                            title: t.tx(
                                "Switched {switchTarget} to {targetUrl}",
                                &[("switchTarget", target.as_str()), ("targetUrl", url_for_note.as_str())],
                            ),
                        });
                    }
                    Err(e) => this.error = Some(e.message.clone()),
                }
                cx.notify();
            });
        }));
    }

    /// Compare's Compare button (SvnCompareWithBranchDialog.compare,
    /// svn_compare_with_url).
    pub fn submit_compare(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let target = normalize_url(&self.input_text(&self.url_input, cx));
        if target.is_empty() {
            self.error = Some(i18n_catalog(cx, "Enter or choose a Subversion branch URL"));
            cx.notify();
            return;
        }
        let host = self.host.clone();
        let repo = self.repo.clone().unwrap_or_default();
        let path = self.compare_path.clone().map(path_to_buf);
        let request = ide_core::RequestId::next();
        self.busy = true;
        cx.notify();
        self._op = Some(cx.spawn(async move |this, cx| {
            let result = ops::svn_compare_with_url(
                &host,
                WindowRegistry::MAIN,
                request,
                Some(path_to_buf(repo.clone())),
                target,
                path,
            )
            .await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                this._op = None;
                match result {
                    Ok(entries) => {
                        this.error = None;
                        this.compare_results = entries;
                    }
                    Err(e) => this.error = Some(e.message.clone()),
                }
                cx.notify();
            });
        }));
    }

    /// Configure Branches' Save (SvnConfigureBranchesDialog.save): the
    /// settings write happens on the shell side (SvnEvent::Done carries
    /// the values; main.rs persists them), keeping this side pure host.
    pub fn submit_configure_branches(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let trunk = normalize_url(&self.input_text(&self.branches_trunk, cx));
        let locations: Vec<String> = self.branches_locations.iter().map(|l| normalize_url(l)).collect();
        if trunk.is_empty() && locations.is_empty() {
            self.error = Some(i18n_catalog(cx, "Enter a branch name, or tags/<name> for a tag"));
            cx.notify();
            return;
        }
        let repo = self.repo.clone().unwrap_or_default();
        let t = i18n::text_catalogs(cx);
        cx.emit(SvnEvent::Done {
            title: t.tx("Saved Subversion branch configuration for {repo}", &[("repo", repo_name(&repo).as_str())]),
        });
        // The locations/trunk ride on the overlay's state; main.rs reads
        // them through accessors before clearing the overlay.
        cx.notify();
    }

    // ---- repository locations (svnLocations.ts) ----

    /// loadSvnLocations (svnLocations.ts:63): reads the global settings
    /// once; the browser and the Ask dialog share the result.
    pub fn load_locations(&mut self, cx: &mut Context<Self>) {
        if self.locations_loaded {
            return;
        }
        self.locations_loaded = true;
        let host = self.host.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let settings = host
                .runtime
                .spawn_blocking({
                    let host = host.clone();
                    move || ide_host::ops::project::settings_get_global(&host).vcs.svn
                })
                .await
                .unwrap_or_default();
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.locations = unique_urls(settings.checkout_urls);
                this.typed_urls = unique_urls(settings.typed_urls);
                this.browser_roots = this.locations.clone();
                cx.notify();
            });
        }));
    }

    /// update (svnLocations.ts:93): store first, then persist both keys;
    /// a failed write reports Cannot save the repository locations
    /// (svnCheckout.tsx:357).
    fn save_locations(&mut self, typed_url: Option<String>, cx: &mut Context<Self>) {
        if let Some(url) = typed_url {
            let mut typed = unique_urls(std::iter::once(url).chain(self.typed_urls.iter().cloned()));
            typed.truncate(MAX_TYPED_URLS);
            self.typed_urls = typed;
        }
        self.browser_roots = self.locations.clone();
        let urls = self.locations.clone();
        let typed = self.typed_urls.clone();
        let host = self.host.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let write = |key: &str, value: &[String]| {
                ide_host::ops::project::settings_set(
                    &host,
                    WindowRegistry::MAIN,
                    ide_workspace::settings::SettingsScope::Global,
                    format!("vcs.svn.{key}"),
                    serde_json::to_string(value).unwrap_or_default(),
                )
            };
            let failed = write("checkoutUrls", &urls).is_err() || write("typedUrls", &typed).is_err();
            let _ = this.update(cx, |this: &mut Self, cx| {
                this._load = None;
                if failed {
                    this.error = Some(i18n_catalog(cx, "Cannot save the repository locations"));
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// addSvnLocation (svnLocations.ts:96): first in the list unless
    /// present, always records the typed URL.
    pub fn add_location(&mut self, url: String, cx: &mut Context<Self>) {
        let clean = normalize_url(&url);
        if !clean.is_empty() && !self.locations.iter().any(|u| u == &clean) {
            self.locations.insert(0, clean.clone());
        }
        self.save_locations(Some(clean), cx);
    }

    /// editSvnLocation (svnLocations.ts:102): `from` leaves the list,
    /// `to` joins it as a new location.
    pub fn edit_location(&mut self, from: String, to: String, cx: &mut Context<Self>) {
        let clean_from = normalize_url(&from);
        let clean = normalize_url(&to);
        self.locations.retain(|u| *u != clean_from);
        if !clean.is_empty() && !self.locations.iter().any(|u| u == &clean) {
            self.locations.insert(0, clean.clone());
        }
        self.save_locations(Some(clean), cx);
    }

    /// discardSvnLocation (svnLocations.ts:108).
    pub fn discard_location(&mut self, url: String, cx: &mut Context<Self>) {
        let clean = normalize_url(&url);
        self.locations.retain(|u| *u != clean);
        if self.browser_root == clean {
            self.browser_root = self.locations.first().cloned().unwrap_or_default();
        }
        self.save_locations(None, cx);
    }

    /// The toolbar's Add (svnCheckout.tsx add): the Ask dialog with an
    /// empty initial URL. Returns to the browser view when it closes.
    pub fn ask_new_location(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.location_ask_initial = String::new();
        self.open_location_ask("", window, cx);
    }

    /// The toolbar's Edit (svnCheckout.tsx edit): only a selected root
    /// opens it, pre-filled with that root's URL.
    pub fn ask_edit_location(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((url, is_root)) = self.browser_selected.clone() else { return };
        if !is_root {
            return;
        }
        self.location_ask_initial = url.clone();
        self.open_location_ask(&url, window, cx);
    }

    /// RepositoryLocationDialog opens (svnCheckout.tsx:126): the field
    /// starts at `initial`, the typed history feeds the combo's menu.
    fn open_location_ask(&mut self, initial: &str, window: &mut Window, cx: &mut Context<Self>) {
        let initial = initial.to_string();
        self.url_input.update(cx, |state, cx| state.set_value(initial, window, cx));
        self.error = None;
        self.view = SvnView::LocationAsk;
        cx.notify();
    }

    /// The Ask dialog's OK (askLocation's onDone with a URL).
    pub fn submit_location(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.input_text(&self.url_input, cx).trim().to_string();
        if !super::checkout::valid_repository_url(&value) {
            self.error = Some(i18n_catalog(cx, "Could not parse url"));
            cx.notify();
            return;
        }
        self.error = None;
        let initial = std::mem::take(&mut self.location_ask_initial);
        let editing = !initial.is_empty();
        self.view = SvnView::Browser;
        if editing {
            self.edit_location(initial, value, cx);
        } else {
            self.add_location(value, cx);
        }
        let _ = window;
    }

    /// The Ask dialog's Cancel / Esc: back to the browser.
    pub fn cancel_location(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.view = SvnView::Browser;
        cx.notify();
    }

    /// The browser's Refresh (svnCheckout.tsx refresh): re-lists every
    /// expanded directory of the roots.
    pub fn refresh_roots(&mut self, cx: &mut Context<Self>) {
        let urls: Vec<String> = self.browser_expanded.iter().cloned().collect();
        for url in urls {
            self.load_dir(url, cx);
        }
    }

    /// The browser's Collapse All (svnCheckout.tsx setExpanded(new Set())).
    pub fn collapse_all(&mut self, cx: &mut Context<Self>) {
        self.browser_expanded.clear();
        cx.notify();
    }

    /// The checkout dialog's Choose Revision (svnCheckout.tsx:757
    /// setChoosing): loads the URL's recent commits.
    pub fn open_choose_revision(&mut self, cx: &mut Context<Self>) {
        self.view = SvnView::ChooseRevision;
        self.revision_picked = None;
        self.revision_rows = Vec::new();
        self.error = None;
        let url = self.checkout_url.clone();
        let host = self.host.clone();
        let request = ide_core::RequestId::next();
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = ops::svn_remote_log(&host, WindowRegistry::MAIN, request, url, None, Some(100)).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                match result {
                    Ok(commits) => this.revision_rows = commits,
                    Err(e) => this.error = Some(e.message.clone()),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// A row pick in Choose Revision (setPicked; double-click submits).
    pub fn pick_revision(&mut self, id: String, submit: bool, window: &mut Window, cx: &mut Context<Self>) {
        if submit {
            self.revision_input.update(cx, |state, cx| state.set_value(id, window, cx));
            self.checkout_specified = true;
            self.view = SvnView::Checkout;
            cx.notify();
        } else {
            self.revision_picked = Some(id);
            cx.notify();
        }
    }

    /// Choose Revision's Cancel / Esc: back to the checkout dialog.
    pub fn cancel_choose_revision(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.view = SvnView::Checkout;
        cx.notify();
    }

    // ---- loads ----

    fn load_repository_url(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let repo = self.repo.clone().map(path_to_buf);
        self._load = Some(cx.spawn_in(window, async move |this, cx| {
            let result = ops::svn_repository_info(&host, WindowRegistry::MAIN, repo).await;
            let _ = this.update_in(cx, |this: &mut Self, window, cx| {
                if let Ok(info) = result {
                    this.url_input.update(cx, |state, cx| state.set_value(info.url, window, cx));
                }
                cx.notify();
            });
        }));
    }

    fn load_properties(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let path = path_to_buf(self.prop_path.clone());
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = ops::svn_properties_diff(&host, WindowRegistry::MAIN, path).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                match result {
                    Ok(diffs) => {
                        this.prop_rows = diffs
                            .into_iter()
                            .map(|d| {
                                let deleted = d.value.is_none();
                                PropRow {
                                    name: d.name,
                                    value: d.value.unwrap_or_default(),
                                    deleted,
                                    base_value: d.base_value,
                                }
                            })
                            .collect();
                    }
                    Err(e) => this.error = Some(e.message.clone()),
                }
                cx.notify();
            });
        }));
    }

    fn load_merge_sources(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let repo = self.repo.clone().map(path_to_buf);
        self._load = Some(cx.spawn_in(window, async move |this, cx| {
            let result = ops::svn_merge_sources(&host, WindowRegistry::MAIN, repo).await;
            let _ = this.update_in(cx, |this: &mut Self, window, cx| {
                if let Ok(sources) = result {
                    this.merge_sources = sources;
                    // The trunk is the default source when nothing else
                    // was picked (svnMerge.tsx:187-190).
                    if this.merge_mode != 2
                        && let Some(trunk) = this.merge_sources.iter().find(|s| s.name == "trunk")
                    {
                        let url = trunk.url.clone();
                        this.merge_source.update(cx, |state, cx| state.set_value(url, window, cx));
                    }
                }
                cx.notify();
            });
        }));
    }

    fn load_eligible(&mut self, cx: &mut Context<Self>) {
        let source = normalize_url(&self.input_text(&self.merge_source, cx));
        if source.is_empty() {
            return;
        }
        let host = self.host.clone();
        let repo = self.repo.clone().map(path_to_buf);
        let request = ide_core::RequestId::next();
        self._eligible = Some(cx.spawn(async move |this, cx| {
            let result =
                ops::svn_eligible_revisions(&host, WindowRegistry::MAIN, repo, source, Some(200), None, request).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                match result {
                    Ok(page) => this.eligible = page.items,
                    Err(e) => this.error = Some(e.message.clone()),
                }
                cx.notify();
            });
        }));
    }

    fn load_branch_choices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let repo = self.repo.clone().map(path_to_buf);
        self._load = Some(cx.spawn_in(window, async move |this, cx| {
            let request = ide_core::RequestId::next();
            let result = ops::svn_branch_layout(&host, WindowRegistry::MAIN, request, repo).await;
            let _ = this.update_in(cx, |this: &mut Self, window, cx| {
                match result {
                    Ok(layout) => {
                        this.compare_choices = branch_choices(&layout);
                        // The first choice (trunk) is the initial target
                        // (svnPanels.tsx:366-367 branchUrl default).
                        if (this.view == SvnView::Switch || this.view == SvnView::Compare)
                            && let Some((url, _)) = this.compare_choices.first()
                        {
                            let url = url.clone();
                            this.url_input.update(cx, |state, cx| state.set_value(url, window, cx));
                        }
                    }
                    Err(_) => this.compare_choices = Vec::new(),
                }
                cx.notify();
            });
        }));
    }

    fn load_working_copy_for_branches(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let repo = self.repo.clone().map(path_to_buf);
        self._load = Some(cx.spawn_in(window, async move |this, cx| {
            let request = ide_core::RequestId::next();
            let result = ops::svn_working_copy_info(&host, WindowRegistry::MAIN, request, repo).await;
            let _ = this.update_in(cx, |this: &mut Self, window, cx| {
                if let Ok(infos) = result
                    && let Some(info) = infos.first()
                {
                    // The default layout from the URL's trunk/branches/tags
                    // folder (defaultLayoutBase, svnPanels.tsx:84-96).
                    let root = normalize_url(&info.repository_root);
                    let url = normalize_url(&info.url);
                    let base = if url.starts_with(&root) { &url[root.len()..] } else { &url[..] }
                        .find("/trunk")
                        .map(|i| normalize_url(&url[..root.len() + i]))
                        .unwrap_or(root);
                    let trunk = format!("{base}/trunk");
                    this.branches_trunk.update(cx, |state, cx| state.set_value(trunk, window, cx));
                    this.branches_locations = vec![format!("{base}/branches"), format!("{base}/tags")];
                }
                cx.notify();
            });
        }));
    }

    /// One browser directory listing (fetchDir, svnBrowser.tsx:249).
    fn load_dir(&mut self, url: String, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let request = ide_core::RequestId::next();
        self._browser = Some(cx.spawn(async move |this, cx| {
            let result = ops::svn_list_url(&host, WindowRegistry::MAIN, request, url.clone(), None).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                match result {
                    Ok(entries) => {
                        this.browser_children.retain(|(u, _)| u != &url);
                        this.browser_children.push((url, entries));
                    }
                    Err(e) => this.error = Some(e.message.clone()),
                }
                cx.notify();
            });
        }));
    }

    /// The browser's detail pane: history (svn_remote_log) or file
    /// preview (svn_cat_url) for the selection.
    fn load_detail(&mut self, cx: &mut Context<Self>) {
        let Some((url, is_dir)) = self.browser_selected.clone() else { return };
        let host = self.host.clone();
        let request = ide_core::RequestId::next();
        let detail = self.browser_detail;
        self._browser = Some(cx.spawn(async move |this, cx| {
            if detail == 1 && !is_dir {
                let result = ops::svn_cat_url(&host, WindowRegistry::MAIN, request, url, None).await;
                let _ = this.update(cx, |this: &mut Self, cx| {
                    match result {
                        Ok(content) => this.browser_preview = Some(content),
                        Err(e) => this.error = Some(e.message.clone()),
                    }
                    cx.notify();
                });
            } else {
                let result = ops::svn_remote_log(&host, WindowRegistry::MAIN, request, url, None, Some(100)).await;
                let _ = this.update(cx, |this: &mut Self, cx| {
                    match result {
                        Ok(commits) => this.browser_history = commits,
                        Err(e) => this.error = Some(e.message.clone()),
                    }
                    cx.notify();
                });
            }
        }));
    }

    // ---- state accessors ----

    /// The browser's loaded directory listings (core::walk_tree).
    pub fn children(&self) -> impl Iterator<Item = (&String, &Vec<ops::SvnRemoteEntry>)> {
        self.browser_children.iter().map(|(url, entries)| (url, entries))
    }

    /// The browser's expanded directory urls (core::walk_tree).
    pub fn expanded(&self) -> &HashSet<String> {
        &self.browser_expanded
    }

    fn revision(&self, cx: &App) -> String {
        self.input_text(&self.revision_input, cx)
    }

    fn input_text(&self, input: &gpui_kit::Entity<InputState>, cx: &App) -> String {
        input.read(cx).value().to_string()
    }

    fn depth_of(&self, cx: &App) -> ops::SvnDepth {
        let index = self.depth_select.read(cx).selected_index(cx).map(|i| i.row).unwrap_or(0);
        depth_of(index)
    }

    fn whitespace_selection(&self, cx: &App) -> Option<String> {
        let index = self.whitespace_select.read(cx).selected_index(cx).map(|i| i.row).unwrap_or(0);
        (index > 0).then(|| MERGE_WHITESPACE_KEYS[index].to_string())
    }

    /// Configure Branches' saved values (main.rs persists them).
    pub fn branches_config(&self, cx: &App) -> (String, Vec<String>) {
        (self.input_text(&self.branches_trunk, cx), self.branches_locations.clone())
    }

    /// The ignore rows the svn.ignoreName / svn.ignoreExtension drains
    /// run on (groupSvnIgnoreTargets over the commit panel's selection).
    pub fn ignore_op_paths(paths: &[String]) -> Vec<(String, String)> {
        paths.iter().map(|p| (p.clone(), p.clone())).collect()
    }

    // ---- locations uitest seams ----

    /// The loaded locations, newest first (expect_svn_rows shape).
    pub fn uitest_locations(&self) -> &[String] {
        &self.locations
    }

    /// The typed history (Recent repository URLs), newest first.
    pub fn uitest_typed_urls(&self) -> &[String] {
        &self.typed_urls
    }

    /// The Ask dialog's pre-filled URL (empty when adding).
    pub fn uitest_location_initial(&self) -> &str {
        &self.location_ask_initial
    }

    pub fn uitest_set_url_input(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.url_input.update(cx, |state, cx| state.set_value(value.to_string(), window, cx));
    }

    /// Choose Revision's loaded rows (r-id + summary pairs).
    pub fn uitest_revision_rows(&self) -> Vec<(String, String)> {
        self.revision_rows.iter().map(|c| (c.id.clone(), c.summary.clone())).collect()
    }

    /// The picked revision id.
    pub fn uitest_revision_picked(&self) -> Option<&str> {
        self.revision_picked.as_deref()
    }
}

fn path_to_buf(path: String) -> std::path::PathBuf {
    std::path::PathBuf::from(path)
}

/// IntelliJ's `LimitedStringsList` cap (svnLocations.ts:16).
const MAX_TYPED_URLS: usize = 20;

/// `unique` (svnLocations.ts:29): normalize, drop empties, dedup, keep order.
fn unique_urls(urls: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out = Vec::new();
    for url in urls {
        let clean = normalize_url(&url);
        if !clean.is_empty() && !out.contains(&clean) {
            out.push(clean);
        }
    }
    out
}

fn repo_name(repo: &str) -> String {
    std::path::Path::new(repo).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| repo.to_string())
}

// render + views live in render.rs to keep this file at the op layer
include!("dialogs_render.rs");
