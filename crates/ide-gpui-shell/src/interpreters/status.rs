//! The status bar's Python interpreter widget (PythonStatus.tsx): the
//! model behind the label and its popup. One refresh resolves what the
//! backend would run Python with (sdk_python_effective), the discovered +
//! remembered interpreters (sdk_detect + languages.python.interpreters)
//! and the project's Python visibility (hasPythonFiles via find_files).

use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::project::{settings_get, settings_set};
use ide_sdk::SdkKind;
use ide_workspace::settings::SettingsScope;
use std::sync::Arc;

/// PythonStatus.tsx's markers list (isPythonPath).
pub const MARKERS: [&str; 12] = [
    "pyproject.toml",
    "setup.py",
    "setup.cfg",
    "requirements.txt",
    "Pipfile",
    "pyrightconfig.json",
    "ty.toml",
    "uv.lock",
    "poetry.lock",
    "SConstruct",
    "SConscript",
    ".python-version",
];

/// isPythonPath's name test: a Python file or one of the markers.
fn is_python_file_name(name: &str) -> bool {
    name.ends_with(".py") || name.ends_with(".pyi") || name.ends_with(".pyw") || MARKERS.contains(&name)
}

/// hasPythonFiles (PythonStatus.tsx:84-89): find_files over the marker
/// names and ".py", on the host runtime like every op call. Runs during a
/// refresh, off the render thread.
async fn has_python_files(host: &Arc<ide_host::Host>) -> bool {
    let queries = [
        ".py",
        "pyproject.toml",
        "setup.py",
        "setup.cfg",
        "requirements.txt",
        "Pipfile",
        "pyrightconfig.json",
        "ty.toml",
        "uv.lock",
        "poetry.lock",
        "SConstruct",
        "SConscript",
        ".python-version",
    ];
    for query in queries {
        let found = ide_host::ops::nav::find_files(host, WindowRegistry::MAIN, query.to_string(), 1).await;
        if let Ok(files) = found
            && files.iter().any(|f| f.rel_path.rsplit('/').next().is_some_and(is_python_file_name))
        {
            return true;
        }
    }
    false
}

/// The interpreter widget's data (PythonStatus.tsx's Status), as the bar
/// and the popup render it. `visible` mirrors the TS rule: Python files
/// or a configured interpreter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InterpreterStatus {
    /// languages.python.interpreter ("" or a `target:<id>` run target).
    pub configured: String,
    /// sdk_python_effective's answer (the executable the backend runs).
    pub python: Option<String>,
    /// Discovered + remembered interpreters, hidden ones removed, in
    /// interpreterChoices order (dedup by path, the configured one kept).
    pub sdks: Vec<InterpreterChoice>,
    /// The widget's own rule: Python files or a configured interpreter.
    pub visible: bool,
    /// Run targets usable as the interpreter (api.ts targetChoices: docker,
    /// compose, wsl), as (`target:<id>`, label) pairs. A `target:<id>`
    /// configured value resolves its label through this list.
    pub target_labels: Vec<(String, String)>,
}

/// One popup row (Sdk): the path the selection writes and its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterpreterChoice {
    pub path: String,
    pub name: String,
}

impl InterpreterStatus {
    /// The localized widget label (PythonStatus.tsx:184-189): a configured
    /// `target:` string, "Invalid interpreter" when the configured one
    /// cannot resolve, the current interpreter's name, else "No interpreter".
    pub fn label(&self, tx: &i18n::TextCatalogs) -> String {
        if let Some(target) = self.target_label() {
            return target;
        }
        if self.invalid() {
            return tx.tx("Invalid interpreter", &[]);
        }
        self.sdks
            .iter()
            .find(|sdk| Some(sdk.path.as_str()) == self.python.as_deref())
            .map(|sdk| sdk.name.clone())
            .or_else(|| self.python.clone())
            .unwrap_or_else(|| tx.tx("No interpreter", &[]))
    }

    /// A configured run target (`target:<id>`) paints as its target's
    /// label (PythonStatus.tsx targetLabel: `t.name || t.id`), the id
    /// itself when the target no longer exists.
    fn target_label(&self) -> Option<String> {
        let target = self.configured.trim().strip_prefix("target:")?.trim();
        if target.is_empty() {
            return None;
        }
        Some(
            self.target_labels
                .iter()
                .find(|(id, _)| id.trim().strip_prefix("target:").map(str::trim) == Some(target))
                .map(|(_, label)| label.clone())
                .unwrap_or_else(|| target.to_string()),
        )
    }

    /// PythonStatus.tsx:211: the configured interpreter cannot resolve.
    pub fn invalid(&self) -> bool {
        !self.configured.is_empty() && self.python.is_none()
    }

    /// The tooltip text (PythonStatus.tsx:219-225): the target id, the
    /// missing-path message when invalid, else the resolved interpreter.
    pub fn tooltip(&self, tx: &i18n::TextCatalogs) -> String {
        if let Some(target) = self.target_label() {
            return target;
        }
        if self.invalid() {
            return tx.tx("The configured interpreter does not exist", &[]);
        }
        self.python.clone().unwrap_or_else(|| tx.tx("No interpreter", &[]))
    }

    /// The popup's sdk rows as (name, path, checked) triples, TS order.
    pub fn menu_rows(&self) -> Vec<(String, String, bool)> {
        let target = self.target_label().is_some();
        self.sdks
            .iter()
            .map(|sdk| {
                (sdk.name.clone(), sdk.path.clone(), !target && Some(sdk.path.as_str()) == self.python.as_deref())
            })
            .collect()
    }

    /// python.selectInterpreter (PythonStatus.tsx:271-288): write the
    /// project's languages.python.interpreter. Detached on the host
    /// runtime; the SettingsChanged event wakes the refresh.
    pub fn select(host: &Arc<ide_host::Host>, path: &str, cx: &gpui_kit::App) {
        let message = i18n::text_catalogs(cx).tx("Cannot select Python interpreter", &[]);
        let host = host.clone();
        let raw = serde_json::to_string(path).unwrap_or_default();
        let runtime = host.runtime.clone();
        runtime.spawn_blocking(move || {
            if let Err(e) = settings_set(
                &host,
                WindowRegistry::MAIN,
                SettingsScope::Project,
                "languages.python.interpreter".to_string(),
                raw,
            ) {
                let body = e.to_string();
                crate::notifications::notify(crate::notifications::NotificationLevel::Error, &message, Some(body));
            }
        });
    }

    /// One refresh (PythonStatus.tsx's refresh): hasPythonFiles, then for
    /// a visible project the effective interpreter and the discovered +
    /// remembered lists. All ops on the host runtime; the caller folds the
    /// result into the Shell on the UI thread.
    pub async fn refresh(host: Arc<ide_host::Host>) -> InterpreterStatus {
        let settings = {
            let inner = host.clone();
            let runtime = host.runtime.clone();
            runtime.spawn_blocking(move || settings_get(&inner, WindowRegistry::MAIN)).await.unwrap_or_default()
        };
        let configured = settings.languages.python.interpreter.clone();
        let hidden = settings.languages.python.hidden_interpreters.clone();
        let remembered = settings.languages.python.interpreters.clone();
        let visible = !configured.is_empty() || has_python_files(&host).await;
        if !visible {
            return InterpreterStatus {
                configured,
                python: None,
                sdks: Vec::new(),
                visible,
                target_labels: Vec::new(),
            };
        }
        // api.ts targetChoices: docker / compose / wsl run targets can be the
        // interpreter; their name || id is the label a `target:<id>` paints.
        let target_labels = settings
            .run_targets
            .iter()
            .filter(|t| {
                matches!(
                    t.kind,
                    ide_core::remote_settings::RunTargetKind::Docker
                        | ide_core::remote_settings::RunTargetKind::Compose
                        | ide_core::remote_settings::RunTargetKind::Wsl
                )
            })
            .map(|t| (format!("target:{}", t.id), if t.name.is_empty() { t.id.clone() } else { t.name.clone() }))
            .collect();
        let python = super::sdk_ops::sdk_python_effective(&host, None)
            .await
            .ok()
            .flatten()
            .map(|path| path.to_string_lossy().to_string());
        let mut found = super::sdk_ops::sdk_detect(&host, SdkKind::Python).await.unwrap_or_default();
        // useSdks's remembered list joins the discovered one, dedup by path
        // (interpreterChoices's Map): a remembered path detection missed is
        // resolved on its own so it keeps a name.
        for path in remembered {
            if found.iter().any(|sdk| sdk.path.to_string_lossy() == path) {
                continue;
            }
            if let Ok(Some(sdk)) = super::sdk_ops::sdk_python_interpreter(&host, path.clone().into()).await {
                found.push(sdk);
            }
        }
        let mut sdks: Vec<InterpreterChoice> = Vec::new();
        for sdk in found {
            let path = sdk.path.to_string_lossy().to_string();
            if hidden.contains(&path) {
                continue;
            }
            if !sdks.iter().any(|row| row.path == path) {
                sdks.push(InterpreterChoice { path, name: sdk.name });
            }
        }
        // The effective interpreter the lists miss still shows as selected
        // (interpreterChoices appends it with its path as name).
        if let Some(current) = python.as_deref()
            && !sdks.iter().any(|row| row.path == current)
        {
            sdks.push(InterpreterChoice { path: current.to_string(), name: current.to_string() });
        }
        InterpreterStatus { configured, python, sdks, visible, target_labels }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_labels_resolve_the_run_target_name() {
        let status = InterpreterStatus {
            configured: "target:docker1".into(),
            python: None,
            sdks: Vec::new(),
            visible: true,
            target_labels: vec![("target:docker1".into(), "Docker app".into())],
        };
        assert_eq!(status.target_label().as_deref(), Some("Docker app"));
        // PythonStatus.tsx targetLabel: the id when the target is gone.
        let missing = InterpreterStatus { configured: "target:gone".into(), ..status };
        assert_eq!(missing.target_label().as_deref(), Some("gone"));
        // A local interpreter is not a target.
        let local = InterpreterStatus { configured: "/usr/bin/python3".into(), ..missing };
        assert_eq!(local.target_label(), None);
        let empty = InterpreterStatus { configured: "target: ".into(), ..local };
        assert_eq!(empty.target_label(), None);
    }
}
