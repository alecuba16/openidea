//! Phones paired with this desktop: the TS app's src-tauri mobile commands
//! (`mobile_pair` / `mobile_cancel_pairing` / `mobile_devices` /
//! `mobile_device_remove`) now live on the host
//! (`ide_host::ops::mobile`, where the GPUI shell's in-process backend
//! answers them like `openidea-server` does). What is left here is the
//! shell-side facade the Pair dialog and the boot reach without an ipc
//! round-trip: the app's single `Mobile` handle and the sink chain
//! installation the TS `AppState.sink` does.

use std::sync::{Arc, OnceLock};

static SHARED: OnceLock<Arc<ide_host::ops::mobile::Mobile>> = OnceLock::new();

/// Installs the app's `Mobile` (the boot worker, before the Host exists).
pub fn set_shared(mobile: Arc<ide_host::ops::mobile::Mobile>) {
    let _ = SHARED.set(mobile);
}

/// The app's `Mobile`, when the boot installed it.
pub fn shared() -> Option<Arc<ide_host::ops::mobile::Mobile>> {
    SHARED.get().cloned()
}
