//! The action registry ("everything is an action"), ported from
//! `src/platform/actions.ts` (lines cited below): menus, keybindings, toolbar
//! buttons, context menus and the Actions tab of Search Everywhere all
//! resolve to the same registry, so a feature registers its behaviour once.
//!
//! Wave 1 scope: registration, lookup, when-gating and execution with the
//! registry as a gpui global. Wave 4 adds action-title localization
//! (`retitle`, re-localization on locale change). `indicatesRunning`
//! tracking, arg-context overlays and action listeners arrive with the
//! features that need them.
//!
//! Where titles localize: the registry, at registration and relocalize
//! (mirroring `registerAction`/`localize`, actions.ts:110-164), so specs
//! always carry the source (English) title; callers never pre-translate.
//! Known gap: the TS also tries the `action.<id>` message-catalog entry
//! before the text catalog (actions.ts:105-107); the Rust port carries
//! only the text catalog (i18n.rs), so `action.*` keys would not apply
//! until message catalogs arrive with the feature that needs them.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use gpui_kit::{App, Global};
use parking_lot::RwLock;

use super::context::{ContextKeys, WhenError, WhenExpr, parse_when};
use super::i18n;

/// Title localization: maps a source (English) title to its display form
/// (`tx`, actions.ts:103). Passed as a closure because gpui globals only
/// resolve through an `App`; [`catalog_tx`] supplies the installed catalog's
/// `tx`, and tests can pass their own.
fn catalog_tx(cx: &App) -> impl Fn(&str) -> String + '_ {
    let catalogs = i18n::text_catalogs(cx);
    move |text| catalogs.tx(text, &[])
}

/// Placeholder for what the TS `ActionContext` carries (`ctx` plus the
/// invoker's `arg`, actions.ts:22-26). The arg-context overlay
/// (`registerArgContext`, actions.ts:236) lands with the features that use
/// it; until then execution merges nothing and the caller passes the keys.
pub struct ActionContext<'a> {
    pub ctx: &'a ContextKeys,
}

/// The current state of a toggle action, or `None` for plain actions
/// (`actionToggled`, actions.ts:276-283: a toggled callback that throws
/// reads as false).
pub type ToggledFn = Box<dyn Fn() -> bool + Send + Sync>;

/// `Action.enabled` (actions.ts:45): extra enablement beyond `when`, decided
/// at call time.
pub type EnabledFn = Box<dyn Fn(&ActionContext) -> bool + Send + Sync>;

/// The run handler (`Action.run`, actions.ts:70). Wave 1 actions run
/// synchronously; the TS also allows `Promise<void>`, which arrives with the
/// async feature wave.
pub type RunFn = Box<dyn Fn(&ActionContext) + Send + Sync>;

/// An action as registered (`Action`, actions.ts:28-71). Field docs cite the
/// TS; semantics are identical unless noted.
pub struct Action {
    /// Dotted, stable id, e.g. `navigate.searchEverywhere`.
    pub id: String,
    /// Display title: localized from the source (`tx`) at registration and
    /// on [`ActionRegistry::relocalize`], or from the current `retitle`
    /// override (`localize`, actions.ts:110-114). Private: only the registry
    /// writes it, keeping `title_overrides`/`source_title` and the display
    /// copy in sync; read through [`Action::title`].
    title: RwLock<String>,
    /// Title as written (English), kept for re-localization on locale change
    /// (`sources`, actions.ts:92).
    pub source_title: String,
    /// Group shown in Search Everywhere and the keymap editor, e.g.
    /// `Navigate`. `None` keeps it ungrouped.
    pub category: Option<String>,
    pub description: Option<String>,
    /// Icon name from `ui/icons` (a plain string in the TS, actions.ts:35).
    pub icon: Option<String>,
    /// Enablement; evaluated against context keys at lookup and before run.
    pub when: Option<WhenExpr>,
    /// Menus and popups leave the action out while this is false
    /// (actions.ts:39-41); a false `when` only disables it.
    pub visible_when: Option<WhenExpr>,
    /// Extra enablement for a parameterised action or the current selection
    /// (actions.ts:45).
    pub enabled: Option<EnabledFn>,
    /// Extra condition for keyboard shortcuts only (actions.ts:47-49).
    pub key_when: Option<WhenExpr>,
    /// Extra search terms for the Actions tab, with the English title
    /// appended after localization moved it (`localize`, actions.ts:120).
    /// Private for the same reason as `title`.
    keywords: RwLock<Vec<String>>,
    /// The title comes from outside the IDE (a plugin) and is shown as
    /// written (actions.ts:53).
    pub verbatim: bool,
    /// Hidden from Search Everywhere (internal / parameterised actions).
    pub hidden: bool,
    /// Listed in Settings › Keymap although `hidden` (actions.ts:57-58).
    pub keymap: bool,
    /// Toggle action (IDEA's ToggleAction), actions.ts:62.
    pub toggled: Option<ToggledFn>,
    /// The run takes long enough to need feedback where it was clicked
    /// (actions.ts:64-68); the running-count store lands with the toolbar.
    pub indicates_running: bool,
    /// `None` registers a no-op, so `..Default::default()` struct updates
    /// stay possible; the TS always provides `run` (actions.ts:70).
    pub run: Option<RunFn>,
}

impl fmt::Debug for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Action")
            .field("id", &self.id)
            .field("title", &self.title())
            .field("category", &self.category)
            .field("when", &self.when)
            .field("visible_when", &self.visible_when)
            .field("key_when", &self.key_when)
            .field("hidden", &self.hidden)
            .field("keymap", &self.keymap)
            .field("indicates_running", &self.indicates_running)
            .finish_non_exhaustive()
    }
}

impl Action {
    /// The display title (the localized / overridden copy, actions.ts:110-125).
    pub fn title(&self) -> String {
        self.title.read().clone()
    }

    /// The search terms for the Actions tab (localized keywords plus the
    /// English title once localization moved it, actions.ts:120).
    pub fn keywords(&self) -> Vec<String> {
        self.keywords.read().clone()
    }

    /// `isActionEnabled` (actions.ts:255-263): the `when` clause over the
    /// given keys, then the `enabled` callback. The `projectOpening`
    /// short-circuit and the arg-context overlay arrive with the workbench.
    pub fn is_enabled(&self, ctx: &ContextKeys) -> bool {
        evaluate(&self.when, ctx) && self.enabled.as_ref().is_none_or(|e| e(&ActionContext { ctx }))
    }

    /// `isActionVisible` (actions.ts:266-268): `visibleWhen` only.
    pub fn is_visible(&self, ctx: &ContextKeys) -> bool {
        evaluate(&self.visible_when, ctx)
    }

    /// `isActionKeyEnabled` (actions.ts:271-273): `when` and `keyWhen`.
    pub fn is_key_enabled(&self, ctx: &ContextKeys) -> bool {
        self.is_key_enabled_with(ctx, ctx)
    }

    /// [`Action::is_key_enabled`] with `actionEnabledForKey`'s split
    /// contexts (keymap.ts:716): `when` against `when_ctx`, `keyWhen`
    /// against the raw `ctx`.
    pub fn is_key_enabled_with(&self, when_ctx: &ContextKeys, ctx: &ContextKeys) -> bool {
        self.is_enabled(when_ctx) && evaluate(&self.key_when, ctx)
    }

    /// `actionToggled` (actions.ts:276-283): `None` when the action is not
    /// a toggle; a panicking callback reads as false, as a throwing one
    /// does in the TS.
    pub fn toggled_state(&self) -> Option<bool> {
        self.toggled.as_ref().map(|f| std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or(false))
    }
}

fn evaluate(expr: &Option<WhenExpr>, ctx: &ContextKeys) -> bool {
    expr.as_ref().is_none_or(|e| e.evaluate(ctx))
}

/// Registration failure: a bad `when` clause. Developer error, surfaced at
/// registration instead of the TS's throw inside `compileWhen`.
#[derive(Debug)]
pub struct RegisterError {
    pub id: String,
    pub when: WhenError,
}

impl fmt::Display for RegisterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "action {}: {}", self.id, self.when)
    }
}

impl std::error::Error for RegisterError {}

/// Why an action did not run (`runAction`, actions.ts:314-346).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExecuteError {
    /// The TS logs `unknown action` and returns false (actions.ts:316-319).
    NotFound(String),
    /// Registered but disabled under the current context keys.
    Disabled(String),
}

impl fmt::Display for ExecuteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExecuteError::NotFound(id) => write!(f, "unknown action: {id}"),
            ExecuteError::Disabled(id) => write!(f, "action disabled: {id}"),
        }
    }
}

impl std::error::Error for ExecuteError {}

/// The fields a feature states at registration, mirroring the TS object
/// literal. `when`/`visibleWhen`/`keyWhen` are parsed here so a malformed
/// clause fails in `register`, not at evaluation time; `None` means the
/// field was absent. Default is a no-run placeholder for struct-update
/// syntax (`..spec(id)` in tests, feature registrations later).
#[derive(Default)]
pub struct ActionSpec {
    pub id: String,
    pub title: String,
    pub category: Option<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub when: Option<String>,
    pub visible_when: Option<String>,
    pub key_when: Option<String>,
    pub enabled: Option<EnabledFn>,
    pub keywords: Vec<String>,
    pub verbatim: bool,
    pub hidden: bool,
    pub keymap: bool,
    pub toggled: Option<ToggledFn>,
    pub indicates_running: bool,
    pub run: Option<RunFn>,
}

/// The registry, a gpui `Global` (`Theme` pattern, theme.rs:1015-1031).
/// Re-registering an id replaces it (`registerAction`, actions.ts:159-164).
/// Actions are `Arc` so `execute` can run the handler without holding the
/// read lock: the TS lets one action's `run` execute another (nesting,
/// actions.ts:292-293), and parking_lot's `RwLock` is not reentrant.
#[derive(Default)]
pub struct ActionRegistry {
    actions: RwLock<HashMap<String, Arc<Action>>>,
    /// Titles that follow state, as written (`titleOverrides`, actions.ts:108).
    title_overrides: RwLock<HashMap<String, String>>,
}

impl Global for ActionRegistry {}

impl ActionRegistry {
    /// `localize` (actions.ts:110-114) minus the `action.<id>` message-catalog
    /// entry (deliberately out, see the module doc): the `retitle` override
    /// if set — through `tx` when not verbatim, since the TS runs the
    /// override text through `localized(null, override)` — else the source
    /// title through `tx`; verbatim skips the catalog entirely.
    fn resolve_title(
        &self,
        tx: Option<&dyn Fn(&str) -> String>,
        id: &str,
        source_title: &str,
        verbatim: bool,
    ) -> String {
        let raw = match self.title_overrides.read().get(id) {
            Some(override_title) if verbatim => return override_title.clone(),
            Some(override_title) => override_title.clone(),
            None if verbatim => return source_title.to_string(),
            None => source_title.to_string(),
        };
        match tx {
            Some(tx) => tx(&raw),
            None => raw,
        }
    }

    /// Resolves and applies one action's localization: the display title,
    /// and the English text joining `keywords` when the title moved
    /// (`localize`, actions.ts:110-125).
    fn apply_localization(&self, action: &Arc<Action>, tx: Option<&dyn Fn(&str) -> String>) {
        let resolved = self.resolve_title(tx, &action.id, &action.source_title, action.verbatim);
        let english =
            self.title_overrides.read().get(action.id.as_str()).cloned().unwrap_or_else(|| action.source_title.clone());
        *action.title.write() = resolved.clone();
        if tx.is_some() && resolved != english && !action.keywords.read().contains(&english) {
            action.keywords.write().push(english);
        }
    }

    /// `retitleAction` (actions.ts:137-143): shows `id` as `title` (English
    /// text, translated through the text catalog when not verbatim; the
    /// id's `action.<id>` catalog entry is what stays skipped) while its
    /// state calls for it; `None` returns to the registered title. A
    /// same-value call is a no-op.
    pub fn retitle(&self, tx: Option<&dyn Fn(&str) -> String>, id: &str, title: Option<&str>) {
        {
            let mut overrides = self.title_overrides.write();
            if overrides.get(id).map(String::as_str) == title {
                return;
            }
            match title {
                Some(t) => {
                    overrides.insert(id.to_string(), t.to_string());
                }
                None => {
                    overrides.remove(id);
                }
            }
        }
        if let Some(action) = self.actions.read().get(id) {
            self.apply_localization(action, tx);
        }
    }

    /// Re-localizes every action's title from its source, on locale change
    /// (`useI18n.subscribe`, actions.ts:127-130). Call after a successful
    /// `set_locale` (i18n has no notification layer yet).
    pub fn relocalize(&self, tx: Option<&dyn Fn(&str) -> String>) {
        for action in self.actions.read().values() {
            self.apply_localization(action, tx);
        }
    }

    /// Parses the spec's clauses and stores the action, resolving the title
    /// through `tx`. A malformed clause is a [`RegisterError`]; the TS
    /// throws from `compileWhen` instead. The registry owns title resolution
    /// (one place, the choice recorded in the module doc): the spec carries
    /// the source (English) title, kept for later `relocalize`.
    pub fn register_with(&self, tx: Option<&dyn Fn(&str) -> String>, spec: ActionSpec) -> Result<(), RegisterError> {
        let parse = |src: &Option<String>| -> Result<Option<WhenExpr>, WhenError> {
            match src {
                Some(s) if !s.trim().is_empty() => parse_when(s).map(Some),
                _ => Ok(None),
            }
        };
        let when = parse(&spec.when).map_err(|when| RegisterError { id: spec.id.clone(), when })?;
        let visible_when = parse(&spec.visible_when).map_err(|when| RegisterError { id: spec.id.clone(), when })?;
        let key_when = parse(&spec.key_when).map_err(|when| RegisterError { id: spec.id.clone(), when })?;
        let action = Arc::new(Action {
            id: spec.id,
            title: RwLock::new(String::new()),
            source_title: spec.title,
            category: spec.category,
            description: spec.description,
            icon: spec.icon,
            when,
            visible_when,
            enabled: spec.enabled,
            key_when,
            keywords: RwLock::new(spec.keywords),
            verbatim: spec.verbatim,
            hidden: spec.hidden,
            keymap: spec.keymap,
            toggled: spec.toggled,
            indicates_running: spec.indicates_running,
            run: spec.run,
        });
        self.apply_localization(&action, tx);
        self.actions.write().insert(action.id.clone(), action);
        Ok(())
    }

    /// `getAction` (actions.ts:219-221), as a callback: the borrow ends with
    /// `f`, so no handle outlives the lock.
    pub fn with_action<T>(&self, id: &str, f: impl FnOnce(&Action) -> T) -> Option<T> {
        self.actions.read().get(id).map(|a| f(a))
    }

    /// `allActions` (actions.ts:223-225), sorted by category then title for
    /// palette-style listings, mapped through `f` so the result owns its
    /// data.
    pub fn all_sorted<T>(&self, mut f: impl FnMut(&Action) -> T) -> Vec<T> {
        let guard = self.actions.read();
        let mut entries: Vec<(&Option<String>, String, Arc<Action>)> =
            guard.values().map(|a| (&a.category, a.title(), a.clone())).collect();
        entries.sort_by(|(ca, ta, _), (cb, tb, _)| ca.cmp(cb).then_with(|| ta.cmp(tb)));
        entries.into_iter().map(|(_, _, a)| f(&a)).collect()
    }

    /// Visible, non-hidden actions for Search Everywhere's Actions tab
    /// (`matchActions` skips `hidden`, model.ts:362, and the caller gates on
    /// visibility), sorted as [`ActionRegistry::all_sorted`] and mapped
    /// through `f`.
    pub fn visible_actions<T>(&self, ctx: &ContextKeys, mut f: impl FnMut(&Action) -> T) -> Vec<T> {
        let guard = self.actions.read();
        let mut entries: Vec<(&Option<String>, String, Arc<Action>)> = guard
            .values()
            .filter(|a| !a.hidden && a.is_visible(ctx))
            .map(|a| (&a.category, a.title(), a.clone()))
            .collect();
        entries.sort_by(|(ca, ta, _), (cb, tb, _)| ca.cmp(cb).then_with(|| ta.cmp(tb)));
        entries.into_iter().map(|(_, _, a)| f(&a)).collect()
    }

    /// `runAction` (actions.ts:314-346) minus the async/listener layers:
    /// resolves the action, checks `is_enabled` against `ctx`, runs it. The
    /// run happens outside the lock (see the type's doc).
    pub fn execute(&self, id: &str, ctx: &ContextKeys) -> Result<(), ExecuteError> {
        let action = self.actions.read().get(id).cloned().ok_or_else(|| ExecuteError::NotFound(id.to_string()))?;
        if !action.is_enabled(ctx) {
            return Err(ExecuteError::Disabled(id.to_string()));
        }
        if let Some(run) = &action.run {
            run(&ActionContext { ctx });
        }
        Ok(())
    }
}

/// Installs the registry as a gpui global (the `Theme::init` pattern).
pub fn init(cx: &mut App) {
    cx.set_global(ActionRegistry::default());
}

/// The installed registry; panics before `init`, like `cx.global::<Theme>()`.
pub fn registry(cx: &App) -> &ActionRegistry {
    cx.global::<ActionRegistry>()
}

/// [`ActionRegistry::register_with`] against the installed catalog's `tx`
/// (`registerAction`, actions.ts:160-164: the spec title is the source and
/// the store gets its localized copy).
pub fn register(cx: &App, spec: ActionSpec) -> Result<(), RegisterError> {
    let tx = catalog_tx(cx);
    registry(cx).register_with(Some(&tx), spec)
}

/// [`ActionRegistry::retitle`] against the installed catalog's `tx`
/// (`retitleAction`, actions.ts:137-143).
pub fn retitle(cx: &App, id: &str, title: Option<&str>) {
    let tx = catalog_tx(cx);
    registry(cx).retitle(Some(&tx), id, title);
}

/// [`ActionRegistry::relocalize`] against the installed catalog's `tx`; the
/// locale-change call site (`useI18n.subscribe`, actions.ts:127-130).
pub fn relocalize(cx: &App) {
    let tx = catalog_tx(cx);
    registry(cx).relocalize(Some(&tx));
}

/// `executeAction` against the global registry, for call sites that already
/// hold an `App`.
pub fn execute_action(cx: &App, id: &str, ctx: &ContextKeys) -> Result<(), ExecuteError> {
    registry(cx).execute(id, ctx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::context::ContextValue;

    fn keys(pairs: &[(&str, ContextValue)]) -> ContextKeys {
        pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    fn spec(id: &str) -> ActionSpec {
        ActionSpec {
            id: id.to_string(),
            title: format!("Title {id}"),
            run: Some(Box::new(|_| {})),
            ..Default::default()
        }
    }

    fn spy_spec(id: &str, when: Option<&str>) -> (ActionSpec, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let h = hits.clone();
        (
            ActionSpec {
                id: id.to_string(),
                title: id.to_string(),
                when: when.map(|s| s.to_string()),
                run: Some(Box::new(move |_| {
                    h.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                })),
                ..Default::default()
            },
            hits,
        )
    }

    #[test]
    fn register_and_lookup() {
        let reg = ActionRegistry::default();
        reg.register_with(None, spec("editor.formatDocument")).unwrap();
        let title = reg.with_action("editor.formatDocument", |a| a.title());
        assert_eq!(title.as_deref(), Some("Title editor.formatDocument"));
        assert!(reg.with_action("nope", |a| a.id.clone()).is_none());
        assert_eq!(reg.all_sorted(|a| a.id.clone()), vec!["editor.formatDocument"]);
    }

    #[test]
    fn reregister_replaces() {
        let reg = ActionRegistry::default();
        reg.register_with(None, spec("a.b")).unwrap();
        reg.register_with(None, ActionSpec { title: "Replaced".into(), ..spec("a.b") }).unwrap();
        let title = reg.with_action("a.b", |a| a.title());
        assert_eq!(title.as_deref(), Some("Replaced"));
        assert_eq!(reg.all_sorted(|a| a.id.clone()).len(), 1);
    }

    #[test]
    fn malformed_when_clause_fails_registration() {
        let reg = ActionRegistry::default();
        let err = reg.register_with(None, ActionSpec { when: Some("(a".into()), ..spec("a.b") }).unwrap_err();
        assert_eq!(err.id, "a.b");
        assert!(err.to_string().contains("(a"));
        assert!(reg.with_action("a.b", |a| a.id.clone()).is_none());
    }

    #[test]
    fn execute_runs_registered_action() {
        let reg = ActionRegistry::default();
        let (s, hits) = spy_spec("x.y", None);
        reg.register_with(None, s).unwrap();
        reg.execute("x.y", &ContextKeys::new()).unwrap();
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn execute_unknown_action_is_not_found() {
        let reg = ActionRegistry::default();
        assert_eq!(reg.execute("nope", &ContextKeys::new()), Err(ExecuteError::NotFound("nope".into())));
    }

    #[test]
    fn when_gate_blocks_run() {
        let reg = ActionRegistry::default();
        let (s, hits) = spy_spec("vcs.commit", Some("editorFocus"));
        reg.register_with(None, s).unwrap();
        let off = keys(&[]);
        assert_eq!(reg.execute("vcs.commit", &off), Err(ExecuteError::Disabled("vcs.commit".into())));
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 0);
        let on = keys(&[("editorFocus", ContextValue::Bool(true))]);
        reg.execute("vcs.commit", &on).unwrap();
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn enabled_callback_gates_run() {
        let reg = ActionRegistry::default();
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let h = hits.clone();
        reg.register_with(
            None,
            ActionSpec {
                id: "sel.join".into(),
                title: "Join".into(),
                enabled: Some(Box::new(|c| c.ctx.get("multiCaret").is_some_and(|v| v.truthy()))),
                run: Some(Box::new(move |_| {
                    h.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                })),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(reg.execute("sel.join", &ContextKeys::new()), Err(ExecuteError::Disabled("sel.join".into())));
        let on = keys(&[("multiCaret", ContextValue::Bool(true))]);
        reg.execute("sel.join", &on).unwrap();
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn visible_when_and_hidden_filter() {
        let reg = ActionRegistry::default();
        reg.register_with(None, ActionSpec { visible_when: Some("vcs == git".into()), ..spec("git.push") }).unwrap();
        reg.register_with(None, ActionSpec { hidden: true, ..spec("internal.a") }).unwrap();
        reg.register_with(None, spec("plain.b")).unwrap();
        let git = keys(&[("vcs", ContextValue::Str("git".into()))]);
        let svn = keys(&[("vcs", ContextValue::Str("svn".into()))]);
        let ids = |ctx: &ContextKeys| reg.visible_actions(ctx, |a| a.id.clone());
        assert_eq!(ids(&git), vec!["git.push", "plain.b"]);
        assert_eq!(ids(&svn), vec!["plain.b"]);
        // `when` alone does not hide, only disables (actions.ts:39-41).
        reg.register_with(None, ActionSpec { when: Some("false".into()), ..spec("gated.c") }).unwrap();
        assert_eq!(reg.with_action("gated.c", |a| a.is_visible(&ContextKeys::new())), Some(true));
    }

    #[test]
    fn key_when_extends_when() {
        let reg = ActionRegistry::default();
        reg.register_with(
            None,
            ActionSpec { when: Some("editorFocus".into()), key_when: Some("!typing".into()), ..spec("editor.expand") },
        )
        .unwrap();
        let typing = keys(&[("editorFocus", ContextValue::Bool(true)), ("typing", ContextValue::Bool(true))]);
        let states = reg.with_action("editor.expand", |a| (a.is_enabled(&typing), a.is_key_enabled(&typing)));
        assert_eq!(states, Some((true, false)));
        let not_typing = keys(&[("editorFocus", ContextValue::Bool(true)), ("typing", ContextValue::Bool(false))]);
        let states = reg.with_action("editor.expand", |a| (a.is_enabled(&not_typing), a.is_key_enabled(&not_typing)));
        assert_eq!(states, Some((true, true)));
    }

    #[test]
    fn toggled_state() {
        let reg = ActionRegistry::default();
        reg.register_with(None, ActionSpec { toggled: Some(Box::new(|| true)), ..spec("view.wrap") }).unwrap();
        reg.register_with(None, spec("plain.c")).unwrap();
        assert_eq!(reg.with_action("view.wrap", |a| a.toggled_state()), Some(Some(true)));
        assert_eq!(reg.with_action("plain.c", |a| a.toggled_state()), Some(None));
        reg.register_with(None, ActionSpec { toggled: Some(Box::new(|| panic!("boom"))), ..spec("broken.d") }).unwrap();
        assert_eq!(reg.with_action("broken.d", |a| a.toggled_state()), Some(Some(false)));
    }

    #[test]
    fn visible_actions_sorted_category_then_title() {
        let reg = ActionRegistry::default();
        for (id, title, category) in [
            ("n.b", "Beta", Some("Navigate")),
            ("e.z", "Zed", None),
            ("n.a", "Alpha", Some("Navigate")),
            ("n.c", "Gamma", Some("Code")),
        ] {
            reg.register_with(
                None,
                ActionSpec { title: title.into(), category: category.map(|c| c.to_string()), ..spec(id) },
            )
            .unwrap();
        }
        let ids = reg.all_sorted(|a| a.id.clone());
        // None category sorts first; then categories alphabetically, titles within.
        assert_eq!(ids, vec!["e.z", "n.c", "n.a", "n.b"]);
        assert_eq!(reg.visible_actions(&ContextKeys::new(), |a| a.id.clone()), ids);
    }

    #[test]
    fn action_debug_lists_identity_not_callbacks() {
        let reg = ActionRegistry::default();
        reg.register_with(None, ActionSpec { when: Some("a == 1".into()), ..spec("x.y") }).unwrap();
        let dbg = reg.with_action("x.y", |a| format!("{a:?}"));
        let dbg = dbg.unwrap();
        assert!(dbg.contains("x.y"));
        assert!(dbg.contains("Cmp"));
    }

    // localized titles (actions.ts:110-143). The zh catalog maps "Large
    // Files" to "大文件"; translations for the other fixture titles exist in
    // src/platform/locales/text/zh.json.
    fn zh_tx(text: &str) -> String {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text");
        super::super::i18n::TextCatalog::load(&dir, "zh").expect("zh catalog").tx(text, &[])
    }

    fn en_tx(text: &str) -> String {
        text.to_string()
    }

    #[test]
    fn registration_localizes_through_tx() {
        let reg = ActionRegistry::default();
        reg.register_with(Some(&zh_tx), ActionSpec { title: "Large Files".into(), ..spec("vcs.largeFiles") }).unwrap();
        assert_eq!(reg.with_action("vcs.largeFiles", |a| a.title()), Some("大文件".to_string()));
        // The source stays for relocalize.
        assert_eq!(reg.with_action("vcs.largeFiles", |a| a.source_title.clone()), Some("Large Files".to_string()));
    }

    #[test]
    fn relocalize_switches_locale_and_back() {
        let reg = ActionRegistry::default();
        reg.register_with(Some(&en_tx), ActionSpec { title: "Large Files".into(), ..spec("vcs.largeFiles") }).unwrap();
        reg.relocalize(Some(&zh_tx));
        assert_eq!(reg.with_action("vcs.largeFiles", |a| a.title()), Some("大文件".to_string()));
        reg.relocalize(Some(&en_tx));
        assert_eq!(reg.with_action("vcs.largeFiles", |a| a.title()), Some("Large Files".to_string()));
    }

    #[test]
    fn verbatim_titles_stay_untranslated() {
        let reg = ActionRegistry::default();
        reg.register_with(Some(&zh_tx), ActionSpec { title: "Large Files".into(), verbatim: true, ..spec("plugin.a") })
            .unwrap();
        assert_eq!(reg.with_action("plugin.a", |a| a.title()), Some("Large Files".to_string()));
        reg.relocalize(Some(&zh_tx));
        assert_eq!(reg.with_action("plugin.a", |a| a.title()), Some("Large Files".to_string()));
    }

    #[test]
    fn retitle_set_clear_and_noop() {
        let reg = ActionRegistry::default();
        reg.register_with(None, spec("view.toolwindows")).unwrap();
        reg.retitle(None, "view.toolwindows", Some("Restore Tool Windows"));
        assert_eq!(reg.with_action("view.toolwindows", |a| a.title()), Some("Restore Tool Windows".to_string()));
        // A same-value call is a no-op; clearing returns to the source's
        // localized form.
        reg.retitle(None, "view.toolwindows", Some("Restore Tool Windows"));
        assert_eq!(reg.with_action("view.toolwindows", |a| a.title()), Some("Restore Tool Windows".to_string()));
        reg.retitle(None, "view.toolwindows", None);
        assert_eq!(reg.with_action("view.toolwindows", |a| a.title()), Some("Title view.toolwindows".to_string()));
        // Retitling an unknown id is a no-op (no panic).
        reg.retitle(None, "nope", Some("Whatever"));
    }

    #[test]
    fn override_text_goes_through_the_catalog_when_not_verbatim() {
        // actions.ts:112-114: the override replaces the title BEFORE tx runs
        // (`localized(null, override)`), so catalog text in an override
        // localizes; only the `action.<id>` entry stays skipped.
        let reg = ActionRegistry::default();
        reg.register_with(Some(&en_tx), ActionSpec { title: "Large Files".into(), ..spec("vcs.largeFiles") }).unwrap();
        reg.retitle(Some(&zh_tx), "vcs.largeFiles", Some("Large Files"));
        assert_eq!(reg.with_action("vcs.largeFiles", |a| a.title()), Some("大文件".to_string()));
        // Unknown override text stays as written (tx passthrough).
        reg.retitle(Some(&zh_tx), "vcs.largeFiles", Some("No catalog ever had this text zqx"));
        assert_eq!(
            reg.with_action("vcs.largeFiles", |a| a.title()),
            Some("No catalog ever had this text zqx".to_string())
        );
        reg.retitle(Some(&zh_tx), "vcs.largeFiles", None);
        // Clearing returns to the registered title, localized in the CURRENT
        // locale (zh): still 大文件. Only the override is gone. (A second
        // clear with the en tx is a same-value no-op, so going back to
        // English goes through relocalize instead.)
        assert_eq!(reg.with_action("vcs.largeFiles", |a| a.title()), Some("大文件".to_string()));
        reg.relocalize(Some(&en_tx));
        assert_eq!(reg.with_action("vcs.largeFiles", |a| a.title()), Some("Large Files".to_string()));
    }

    #[test]
    fn verbatim_override_stays_as_written() {
        // Verbatim never reaches tx (actions.ts:114: `title` stays undefined,
        // so `action.title` is the raw override).
        let reg = ActionRegistry::default();
        reg.register_with(Some(&zh_tx), ActionSpec { title: "Large Files".into(), verbatim: true, ..spec("plugin.a") })
            .unwrap();
        reg.retitle(Some(&zh_tx), "plugin.a", Some("Large Files"));
        assert_eq!(reg.with_action("plugin.a", |a| a.title()), Some("Large Files".to_string()));
    }

    #[test]
    fn override_wins_over_relocalize() {
        let reg = ActionRegistry::default();
        reg.register_with(Some(&en_tx), ActionSpec { title: "Large Files".into(), ..spec("vcs.largeFiles") }).unwrap();
        reg.retitle(None, "vcs.largeFiles", Some("Old Large Files"));
        reg.relocalize(Some(&zh_tx));
        assert_eq!(reg.with_action("vcs.largeFiles", |a| a.title()), Some("Old Large Files".to_string()));
    }

    #[test]
    fn translated_title_joins_keywords_once() {
        // actions.ts:120: a localized title appends the English text so
        // Search Everywhere matches it; repeated relocalize must not
        // duplicate it.
        let reg = ActionRegistry::default();
        reg.register_with(Some(&en_tx), ActionSpec { title: "Large Files".into(), ..spec("vcs.largeFiles") }).unwrap();
        assert_eq!(reg.with_action("vcs.largeFiles", |a| a.keywords()), Some(Vec::<String>::new()));
        reg.relocalize(Some(&zh_tx));
        assert_eq!(reg.with_action("vcs.largeFiles", |a| a.keywords()), Some(vec!["Large Files".to_string()]));
        reg.relocalize(Some(&zh_tx));
        assert_eq!(reg.with_action("vcs.largeFiles", |a| a.keywords()), Some(vec!["Large Files".to_string()]));
        // Back to English: the English title IS the display title again,
        // the keyword stays (harmless, and the TS keeps it too).
        reg.relocalize(Some(&en_tx));
        assert_eq!(reg.with_action("vcs.largeFiles", |a| a.keywords()), Some(vec!["Large Files".to_string()]));
        // No translation, no keyword.
        reg.register_with(
            Some(&zh_tx),
            ActionSpec { title: "No catalog ever had this text zqx".into(), ..spec("plain.q") },
        )
        .unwrap();
        assert_eq!(reg.with_action("plain.q", |a| a.keywords()), Some(Vec::<String>::new()));
        // Verbatim never moves the title, so keywords stay as registered.
        reg.register_with(
            Some(&zh_tx),
            ActionSpec {
                title: "Large Files".into(),
                keywords: vec!["plugin".into()],
                verbatim: true,
                ..spec("plugin.b")
            },
        )
        .unwrap();
        assert_eq!(reg.with_action("plugin.b", |a| a.keywords()), Some(vec!["plugin".to_string()]));
    }

    // The App-wrappers (register/retitle/relocalize/execute_action/registry)
    // need the two globals installed; the catalog global rides the same
    // text dir the i18n tests use.
    fn text_dir() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text")
    }

    fn install_globals(cx: &mut gpui_kit::App) {
        super::init(cx);
        super::super::i18n::init(cx, text_dir(), None, "en").expect("catalogs");
    }

    #[gpui_kit::test]
    fn app_wrappers_register_retitle_and_relocalize(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            install_globals(cx);
            super::register(cx, ActionSpec { title: "Large Files".into(), ..spec("vcs.largeFiles") }).unwrap();
            assert_eq!(
                super::registry(cx).with_action("vcs.largeFiles", |a| a.title()),
                Some("Large Files".to_string())
            );

            // retitle routes through the catalog: the override also localizes.
            super::retitle(cx, "vcs.largeFiles", Some("Large Files"));
            let _ = super::super::i18n::text_catalogs(cx).set_locale(Some("zh"), "en");
            super::relocalize(cx);
            assert_eq!(super::registry(cx).with_action("vcs.largeFiles", |a| a.title()), Some("大文件".to_string()));

            // execute_action runs through the installed registry.
            let (run, hits) = spy_spec("run.me", None);
            super::register(cx, run).unwrap();
            super::execute_action(cx, "run.me", &crate::platform::context::ContextKeys::new()).unwrap();
            assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
        });
    }

    #[gpui_kit::test]
    fn catalog_tx_resolves_through_the_installed_catalog(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            install_globals(cx);
            let tx = super::catalog_tx(cx);
            assert_eq!(tx("Nothing matches this zqx"), "Nothing matches this zqx");
            let _ = super::super::i18n::text_catalogs(cx).set_locale(Some("zh"), "en");
            assert_eq!(tx("Large Files"), "大文件");
        });
    }
}
