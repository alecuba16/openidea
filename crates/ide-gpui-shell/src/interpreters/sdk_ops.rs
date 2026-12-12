//! Thin routing between the interpreter dialogs and the ide-host sdk ops:
//! host ops run on the host runtime (never a GPUI executor thread, the
//! sync.rs trap), and remembered SDKs go through settings_set like api.ts
//! rememberSdk reaches the backend lists.

use ide_workspace::settings::SettingsScope;

use ide_core::RequestId;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::project::{settings_get, settings_set};
use ide_host::ops::sdk;
use ide_host::ops::tools;
use ide_sdk::{Sdk, SdkKind};
use std::sync::Mutex;

/// A line queue createVenv's output drains through (the Channel push side).
#[derive(Default)]
pub struct LogQueue {
    inner: Mutex<Vec<String>>,
}

impl LogQueue {
    pub fn push(&self, line: String) {
        self.inner.lock().unwrap().push(line);
    }

    /// Takes everything queued so far, capped at the TS dialog's 200 lines.
    pub fn take(&self) -> Vec<String> {
        let mut lines = std::mem::take(&mut *self.inner.lock().unwrap());
        let kept = lines.len().saturating_sub(200);
        lines.drain(kept..);
        lines
    }
}

/// sdk_python_effective (ops/sdk.rs:210), the status widget's resolved
/// interpreter.
pub async fn sdk_python_effective(
    host: &std::sync::Arc<ide_host::Host>,
    near: Option<std::path::PathBuf>,
) -> ide_core::IdeResult<Option<ide_core::IpcPath>> {
    let host = std::sync::Arc::clone(host);
    let runtime = host.runtime.clone();
    runtime
        .spawn(async move { sdk::sdk_python_effective(&host, WindowRegistry::MAIN, near).await })
        .await
        .map_err(|e| ide_core::IdeError::internal(e.to_string()))?
}

/// sdk_detect on the host runtime (ops/sdk.rs:40).
pub async fn sdk_detect(host: &std::sync::Arc<ide_host::Host>, kind: SdkKind) -> ide_core::IdeResult<Vec<Sdk>> {
    let host = std::sync::Arc::clone(host);
    let runtime = host.runtime.clone();
    runtime
        .spawn(async move { sdk::sdk_detect(&host, WindowRegistry::MAIN, kind).await })
        .await
        .map_err(|e| ide_core::IdeError::internal(e.to_string()))?
}

/// sdk_python_interpreter (ops/sdk.rs:135).
pub async fn sdk_python_interpreter(
    host: &std::sync::Arc<ide_host::Host>,
    path: std::path::PathBuf,
) -> ide_core::IdeResult<Option<Sdk>> {
    let host = std::sync::Arc::clone(host);
    let runtime = host.runtime.clone();
    runtime
        .spawn(async move { sdk::sdk_python_interpreter(&host, WindowRegistry::MAIN, path).await })
        .await
        .map_err(|e| ide_core::IdeError::internal(e.to_string()))?
}

/// sdk_python_hatch_envs (ops/sdk.rs:421).
pub async fn sdk_python_hatch_envs(
    host: &std::sync::Arc<ide_host::Host>,
    request: RequestId,
) -> ide_core::IdeResult<Vec<String>> {
    let host = std::sync::Arc::clone(host);
    let runtime = host.runtime.clone();
    runtime
        .spawn(async move { sdk::sdk_python_hatch_envs(&host, WindowRegistry::MAIN, request).await })
        .await
        .map_err(|e| ide_core::IdeError::internal(e.to_string()))?
}

/// sdk_python_sys_path (ops/sdk.rs:143).
pub async fn sdk_python_sys_path(
    host: &std::sync::Arc<ide_host::Host>,
    window: &str,
    python: std::path::PathBuf,
    request: RequestId,
) -> ide_core::IdeResult<Vec<ide_core::IpcPath>> {
    let host = host.clone();
    let window = window.to_string();
    let runtime = host.runtime.clone();
    runtime
        .spawn(async move { sdk::sdk_python_sys_path(&host, &window, python, request).await })
        .await
        .map_err(|e| ide_core::IdeError::internal(e.to_string()))?
}

/// sdk_python_user_path_problems (ops/sdk.rs:172), paired with the path it
/// belongs to (the op answers in input order).
pub async fn user_path_problems(
    host: &std::sync::Arc<ide_host::Host>,
    paths: Vec<String>,
) -> ide_core::IdeResult<Vec<(String, Option<ide_sdk::apply::UserPathProblem>)>> {
    let host = std::sync::Arc::clone(host);
    let runtime = host.runtime.clone();
    runtime
        .spawn(async move {
            let problems = sdk::sdk_python_user_path_problems(&host, WindowRegistry::MAIN, paths.clone()).await;
            problems.map(|found| paths.into_iter().zip(found).collect())
        })
        .await
        .map_err(|e| ide_core::IdeError::internal(e.to_string()))?
}

#[allow(clippy::too_many_arguments)]
/// sdk_python_create_venv (ops/sdk.rs:435), the output line channel from
/// the caller's ipc Stream.
pub async fn sdk_python_create_venv(
    host: &std::sync::Arc<ide_host::Host>,
    window: &str,
    tool: ide_sdk::python::VenvTool,
    base: std::path::PathBuf,
    location: std::path::PathBuf,
    install_packages: bool,
    system_site_packages: bool,
    request: RequestId,
    on_output: ide_host::ops::Channel<String>,
) -> ide_core::IdeResult<Sdk> {
    let host = host.clone();
    let window = window.to_string();
    let runtime = host.runtime.clone();
    runtime
        .spawn(async move {
            sdk::sdk_python_create_venv(
                &host,
                &window,
                tool,
                base,
                location,
                install_packages,
                system_site_packages,
                request,
                on_output,
            )
            .await
        })
        .await
        .map_err(|e| ide_core::IdeError::internal(e.to_string()))?
}

/// jdk_download_vendors (ops/tools.rs:124), pure.
pub fn jdk_download_vendors() -> Vec<ide_tools::jdk::JdkVendor> {
    tools::jdk_download_vendors()
}

/// jdk_download_location (ops/tools.rs:140).
pub fn jdk_download_location(host: &std::sync::Arc<ide_host::Host>) -> ide_core::IdeResult<ide_core::IpcPath> {
    tools::jdk_download_location(host)
}

/// jdk_download_releases (ops/tools.rs:130) on the host runtime.
pub async fn jdk_download_releases(
    host: &std::sync::Arc<ide_host::Host>,
    vendor: String,
    request: RequestId,
) -> ide_core::IdeResult<ide_tools::jdk::JdkReleases> {
    let host = std::sync::Arc::clone(host);
    let runtime = host.runtime.clone();
    runtime
        .spawn(async move { tools::jdk_download_releases(&host, vendor, request).await })
        .await
        .map_err(|e| ide_core::IdeError::internal(e.to_string()))?
}

/// jdk_download (ops/tools.rs:149), progress on the caller's channel.
pub async fn jdk_download(
    host: &std::sync::Arc<ide_host::Host>,
    vendor: String,
    version: u32,
    location: Option<std::path::PathBuf>,
    request: RequestId,
    on_event: ide_host::ops::Channel<ide_tools::InstallEvent>,
) -> ide_core::IdeResult<Sdk> {
    let host = std::sync::Arc::clone(host);
    let runtime = host.runtime.clone();
    runtime
        .spawn(async move { tools::jdk_download(&host, vendor, version, location, request, on_event).await })
        .await
        .map_err(|e| ide_core::IdeError::internal(e.to_string()))?
}

/// rememberSdk("python"): add the interpreter to
/// languages.python.interpreters (api.ts's store write the backend list
/// mirrors). The read-modify-write runs on the host runtime.
pub fn remember_python(host: &std::sync::Arc<ide_host::Host>, sdk: &Sdk, cx: &gpui_kit::App) {
    let message = {
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        format!("{} ({})", tx.tx("Interpreter added", &[]), sdk.name,)
    };
    let host = host.clone();
    let path = sdk.path.to_string_lossy().to_string();
    let runtime = host.runtime.clone();
    runtime.spawn_blocking(move || {
        let settings = settings_get(&host, WindowRegistry::MAIN);
        let mut interpreters = settings.languages.python.interpreters.clone();
        if !interpreters.contains(&path) {
            interpreters.push(path.clone());
            let raw = serde_json::to_string(&interpreters).unwrap_or_default();
            if settings_set(
                &host,
                WindowRegistry::MAIN,
                SettingsScope::Global,
                "languages.python.interpreters".to_string(),
                raw.clone(),
            )
            .is_ok()
            {
                crate::notifications::notify(crate::notifications::NotificationLevel::Info, &message, None);
            }
        }
    });
}

/// rememberSdk("jdk"): add the JDK home to languages.java.addedJdks.
pub fn remember_jdk(host: &std::sync::Arc<ide_host::Host>, sdk: &Sdk, cx: &gpui_kit::App) {
    let message = {
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        format!("{} ({})", tx.tx("JDK added", &[]), sdk.name)
    };
    let host = host.clone();
    let path = sdk.path.to_string_lossy().to_string();
    let runtime = host.runtime.clone();
    runtime.spawn_blocking(move || {
        let settings = settings_get(&host, WindowRegistry::MAIN);
        let mut added = settings.languages.java.added_jdks.clone();
        if !added.contains(&path) {
            added.push(path);
            let raw = serde_json::to_string(&added).unwrap_or_default();
            if settings_set(
                &host,
                WindowRegistry::MAIN,
                SettingsScope::Global,
                "languages.java.addedJdks".to_string(),
                raw.clone(),
            )
            .is_ok()
            {
                crate::notifications::notify(crate::notifications::NotificationLevel::Info, &message, None);
            }
        }
    });
}

/// InterpreterPathsDialog.tsx's OK: replace the interpreter's user folders
/// in languages.python.interpreterPaths (AddInterpreterPathsDialog save
/// shape; the map the backend's with_user_paths reads). The write hops to
/// the host runtime; the caller awaits the returned handle for the outcome.
/// The empty interpreter writes nothing and reports it (no base picked).
pub fn save_interpreter_paths(
    host: &std::sync::Arc<ide_host::Host>,
    interpreter: &str,
    paths: Vec<String>,
) -> ide_core::IdeResult<tokio::task::JoinHandle<ide_core::IdeResult<()>>> {
    if interpreter.is_empty() {
        return Err(ide_core::IdeError::internal("no interpreter selected"));
    }
    let host = host.clone();
    let key = interpreter.to_string();
    let runtime = host.runtime.clone();
    let handle = runtime.spawn_blocking(move || {
        let settings = settings_get(&host, WindowRegistry::MAIN);
        let mut map = settings.languages.python.interpreter_paths.clone();
        map.insert(key, paths);
        let raw = serde_json::to_string(&map).unwrap_or_default();
        settings_set(
            &host,
            WindowRegistry::MAIN,
            SettingsScope::Global,
            "languages.python.interpreterPaths".to_string(),
            raw,
        )
        .map(|_| ())
    });
    Ok(handle)
}
