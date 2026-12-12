//! Run dialog helpers (src/features/run/dialogs.tsx): the pure halves of
//! the three run dialogs. `confirm_rerun_spec` builds the "Process 'x' Is
//! Running" confirm's `PromptSpec` (the overlay itself is the shell's
//! generic `PromptDialog`, as run/dialogs.tsx's overlays compose over the
//! workbench's `Dialog`); `start_remedy` classifies a failed remote
//! `run_start` (remote.ts:151 `startRemedy`, the same backend prefixes
//! ide-ssh/session.rs prints); `ssh_config_of` maps a run config's target
//! to its SSH configuration id (remote.ts:18 `targetOf`).
//!
//! The `$Prompt$` input (dialogs.tsx:58 `promptValue`) rides the shell's
//! `PromptSpec::value` prompt (overlays/prompt.rs:100); its TS trigger is
//! the External Tools action family (externalTools.ts:174
//! `externalTools.<id>`, the `$Prompt$` ask at :145-149), which the port
//! has no runner for (only the settings editor page exists), an honest
//! gap: no surface asks for `$Prompt$` until that runner lands.

use gpui_kit::App;
use ide_gpui::platform::i18n;

use crate::overlays::prompt::PromptSpec;

/// The confirm's spec (dialogs.tsx:34 `confirmRerun` over
/// messages.tsx:97 `confirmChecked`): the interpolated title and body,
/// OK reads "Stop and Rerun" (the default, only button), the checkbox
/// "Do not ask again". `instances > 1` counts the running instances
/// into the body (store.ts:1112's count).
pub fn confirm_rerun_spec(name: &str, instances: u32, cx: &App) -> PromptSpec {
    let tx = i18n::text_catalogs(cx);
    let title = tx.tx("Process '{name}' Is Running", &[("name", name)]);
    let message = if instances > 1 {
        tx.tx(
            "'{name}' is not allowed to run in parallel.\nWould you like to stop {count} running instances?",
            &[("name", name), ("count", &instances.to_string())],
        )
    } else {
        tx.tx("'{name}' is not allowed to run in parallel.\nWould you like to stop the running one?", &[("name", name)])
    };
    let checkbox = tx.tx("Do not ask again", &[]);
    PromptSpec::confirm(title, message).with_ok_label(tx.tx("Stop and Rerun", &[])).with_checkbox(checkbox)
}

/// What a failed remote `run_start` needs from the user (remote.ts:151
/// `startRemedy`): the backend prefixes ide-ssh/session.rs prints
/// (`Unknown SSH host key`, :57; `SSH password required`, :881; `SSH key
/// passphrase required`, :921/:933; `cannot decrypt SSH key`, :935).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartRemedy {
    TrustHost,
    SshSecret,
}

/// Classifies the host's start error; `None` for anything the remedy
/// flow cannot answer (a declined remedy rethrows in TS, the port just
/// reports the failure as before).
pub fn start_remedy(message: &str) -> Option<StartRemedy> {
    if message.starts_with("Unknown SSH host key") {
        return Some(StartRemedy::TrustHost);
    }
    let known = message.starts_with("SSH password required")
        || message.starts_with("SSH key passphrase required")
        || message.starts_with("passphrase required")
        || message.starts_with("cannot decrypt SSH key");
    known.then_some(StartRemedy::SshSecret)
}

/// The SSH configuration id a run config's target names (remote.ts:18
/// `targetOf`: the target id over the settings' run targets, its
/// `ssh_config`). The port reads the same effective settings the host
/// applies (`settings_get`); an absent target or configuration yields
/// none, the caller then reports the original error.
pub fn ssh_config_of(config: &ide_run::RunConfig, cx: &App) -> Option<String> {
    let target = config.extras.target.as_deref()?;
    if target.is_empty() {
        return None;
    }
    let settings = ide_host::ops::project::settings_get(
        &ide_gpui::platform::ipc::host(cx),
        ide_gpui::platform::window::WindowRegistry::MAIN,
    );
    settings.run_targets.iter().find(|t| t.id == target).map(|t| t.ssh_config.clone()).filter(|id| !id.is_empty())
}

/// The `save` prefill of the secret prompt (remote.ts:211: the SSH
/// configuration's `saveSecret`), and whether the prompt's Save
/// checkbox is part of the answer at all.
pub fn secret_save_flag(ssh_config: &str, cx: &App) -> bool {
    let settings = ide_host::ops::project::settings_get(
        &ide_gpui::platform::ipc::host(cx),
        ide_gpui::platform::window::WindowRegistry::MAIN,
    );
    settings.ssh.configs.iter().find(|c| c.id == ssh_config).map(|c| c.save_secret).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remedy_matches_backend_prefixes() {
        assert_eq!(start_remedy("Unknown SSH host key for 10.0.0.1:22 (aa:bb)"), Some(StartRemedy::TrustHost));
        assert_eq!(start_remedy("SSH password required for me@box:22"), Some(StartRemedy::SshSecret));
        assert_eq!(start_remedy("SSH key passphrase required for /home/me/.ssh/id_rsa"), Some(StartRemedy::SshSecret));
        assert_eq!(start_remedy("cannot decrypt SSH key /k (wrong passphrase?): no"), Some(StartRemedy::SshSecret));
        assert_eq!(start_remedy("passphrase required"), Some(StartRemedy::SshSecret));
        assert_eq!(start_remedy("no such command"), None);
    }
}
