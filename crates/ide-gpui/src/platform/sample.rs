//! The wave-1 sample action: one action through the whole platform stack
//! (registry, when-clause, keymap), the "sample action bound to a keybinding
//! runs" exit criterion of docs/gpui-migration.md. Wave 3 replaces it with
//! real feature actions.

use crate::platform::actions::{self, ActionSpec, RunFn};
use crate::platform::context::{ContextKeys, ContextValue, set_context};
use gpui_kit::App;

// Unit actions defined through the kit's macro, which spells the derive for
// consumers that reach GPUI only through gpui-kit.
gpui_kit::actions!(workbench, [Wave]);

impl Wave {
    /// The stable action id the TS workbench would use.
    pub const ID: &'static str = "workbench.wave";
}

/// The sample action's spec. `keymap: true` marks it key-bindable
/// (actions.ts); the when-clause is the TS default (`workbenchReady`, set
/// once the window opens). `run` reaches workbench state only through the
/// closure the installer captures, so the effect lands there.
pub fn spec(run: RunFn) -> ActionSpec {
    ActionSpec {
        id: Wave::ID.to_string(),
        title: "Wave".to_string(),
        category: None,
        description: None,
        icon: None,
        when: Some("workbenchReady".to_string()),
        visible_when: None,
        key_when: None,
        enabled: None,
        keywords: Vec::new(),
        verbatim: false,
        hidden: false,
        keymap: true,
        toggled: None,
        indicates_running: false,
        run: Some(run),
    }
}

/// Registers the sample action in the installed registry.
pub fn init(cx: &mut App, run: RunFn) {
    actions::init(cx);
    let _ = actions::register(cx, spec(run));
}

/// Sets the context keys the sample action needs.
pub fn set_ready(keys: &mut ContextKeys) {
    set_context(keys, "workbenchReady", ContextValue::Bool(true));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::actions::ActionRegistry;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    // The std #[test] macro: gpui's glob import shadows its own, so tests
    // import what they need explicitly.

    #[test]
    fn sample_action_gates_on_workbench_ready_and_runs() {
        let registry = ActionRegistry::default();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_for_run = hits.clone();
        let _ = registry.register_with(
            None,
            spec(Box::new(move |_ctx| {
                hits_for_run.fetch_add(1, Ordering::Relaxed);
            })),
        );

        let mut keys = ContextKeys::new();

        // Before the workbench is ready the when-clause blocks execution...
        registry.execute(Wave::ID, &keys).unwrap_err();
        assert_eq!(hits.load(Ordering::Relaxed), 0);

        // ...and after it the run handler fires.
        set_ready(&mut keys);
        registry.execute(Wave::ID, &keys).unwrap();
        assert_eq!(hits.load(Ordering::Relaxed), 1);
    }

    #[gpui_kit::test]
    fn init_installs_the_registry_and_registers_the_sample(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            let hits = Arc::new(AtomicUsize::new(0));
            let hits_for_run = hits.clone();
            crate::platform::i18n::init(
                cx,
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text"),
                None,
                "en",
            )
            .expect("catalogs");
            init(
                cx,
                Box::new(move |_ctx| {
                    hits_for_run.fetch_add(1, Ordering::Relaxed);
                }),
            );
            let mut keys = ContextKeys::new();
            set_ready(&mut keys);
            actions::execute_action(cx, Wave::ID, &keys).unwrap();
            assert_eq!(hits.load(Ordering::Relaxed), 1);
        });
    }
}
