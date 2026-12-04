//! Window identity: every `ide_host` op takes a `window: &str` label, the key
//! projects are stored under. GPUI windows get stable labels from this
//! registry, mirroring the Tauri app's per-window project keying.

use gpui_kit::*;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_WINDOW: AtomicU64 = AtomicU64::new(1);

/// Global map from window label to GPUI window handle.
#[derive(Default)]
pub struct WindowRegistry {
    windows: Mutex<HashMap<String, AnyWindowHandle>>,
}

impl Global for WindowRegistry {}

impl WindowRegistry {
    /// The main window label, matching the Tauri app's primary window.
    pub const MAIN: &'static str = "main";

    pub fn register(&self, handle: AnyWindowHandle) -> String {
        let label = format!("aux-{}", NEXT_WINDOW.fetch_add(1, Ordering::Relaxed));
        self.windows.lock().insert(label.clone(), handle);
        label
    }

    pub fn register_main(&self, handle: AnyWindowHandle) {
        self.windows.lock().insert(Self::MAIN.to_string(), handle);
    }

    /// The label of `window`; unregistered windows are a bug (its project
    /// keying and events would land on the main window), so it warns instead
    /// of silently mis-keying (they read "main" while unfixed).
    pub fn label_for(&self, window: &Window) -> String {
        let handle = window.window_handle();
        let windows = self.windows.lock();
        match windows.iter().find(|(_, h)| **h == handle) {
            Some((label, _)) => label.clone(),
            None => {
                tracing::warn!("window {:?} never registered; treating as main", handle);
                Self::MAIN.to_string()
            }
        }
    }

    pub fn remove(&self, label: &str) {
        self.windows.lock().remove(label);
    }
}

pub fn init(cx: &mut App) {
    cx.set_global(WindowRegistry::default());
}

pub fn registry(cx: &App) -> &WindowRegistry {
    cx.global::<WindowRegistry>()
}
