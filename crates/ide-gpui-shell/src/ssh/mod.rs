//! The SSH feature (ssh/index.ts): the legacy-password migration notice
//! (passwordMigration.ts) and the Start SSH Session / Browse SSH Host row
//! helpers (session.ts). The configurations themselves are Settings ›
//! Tools › SSH Configurations (settings/tools_pages.rs SshConfigsPage);
//! credential prompts of ssh / git children are overlays/askpass.rs.

use std::sync::Arc;

/// The notification group of the migration notice (passwordMigration.ts's
/// `key: "ssh.legacyPasswords"`).
pub const LEGACY_PASSWORD_GROUP: &str = "ssh.legacyPasswords";

/// The migration notice's translated texts, resolved once on the gpui
/// thread (passwordMigration.ts's `tx` calls) and carried through every
/// round, including the notification action buttons, which run without a
/// gpui context.
#[derive(Clone)]
pub struct LegacyPasswordTexts {
    pub still_plaintext: String,
    pub body_plain: String,
    pub none_remain: String,
    pub could_not: String,
    pub retry: String,
    pub remove: String,
}

impl LegacyPasswordTexts {
    /// English passthrough (the catalog's own fallback shape).
    pub fn english() -> Self {
        Self {
            still_plaintext: "Saved credentials are still in plaintext".into(),
            body_plain: "Unlock the OS credential store and retry, or remove the plaintext copy in ssh-passwords.json."
                .into(),
            none_remain: "No legacy plaintext credentials remain in ssh-passwords.json".into(),
            could_not: "Could not check or update ssh-passwords.json".into(),
            retry: "Retry migration".into(),
            remove: "Remove plaintext copy".into(),
        }
    }

    pub fn from_catalog(catalogs: &ide_gpui::platform::i18n::TextCatalogs) -> Self {
        Self {
            still_plaintext: catalogs.tx("Saved credentials are still in plaintext", &[]).to_string(),
            body_plain: catalogs
                .tx(
                    "Unlock the OS credential store and retry, or remove the plaintext copy in ssh-passwords.json.",
                    &[],
                )
                .to_string(),
            none_remain: catalogs.tx("No legacy plaintext credentials remain in ssh-passwords.json", &[]).to_string(),
            could_not: catalogs.tx("Could not check or update ssh-passwords.json", &[]).to_string(),
            retry: catalogs.tx("Retry migration", &[]).to_string(),
            remove: catalogs.tx("Remove plaintext copy", &[]).to_string(),
        }
    }
}

/// passwordMigration.ts resolve: one `ssh_legacy_passwords` round and its
/// notification. The op blocks, so it runs on the host runtime.
fn resolve_legacy_passwords(
    host: Arc<ide_host::Host>,
    runtime: tokio::runtime::Handle,
    action: ide_ssh::secrets::LegacyPasswordAction,
    texts: LegacyPasswordTexts,
) {
    let group = LEGACY_PASSWORD_GROUP;
    runtime.clone().spawn_blocking(move || {
        let result = host.runtime.block_on(ide_host::ops::ssh::ssh_legacy_passwords(&host, action));
        let retry = {
            let host = host.clone();
            let runtime = runtime.clone();
            let texts = texts.clone();
            Arc::new(move || {
                resolve_legacy_passwords(
                    host.clone(),
                    runtime.clone(),
                    ide_ssh::secrets::LegacyPasswordAction::Retry,
                    texts.clone(),
                );
            })
        };
        let remove = {
            let host = host.clone();
            let runtime = runtime.clone();
            let texts = texts.clone();
            Arc::new(move || {
                resolve_legacy_passwords(
                    host.clone(),
                    runtime.clone(),
                    ide_ssh::secrets::LegacyPasswordAction::RemovePlaintext,
                    texts.clone(),
                );
            })
        };
        match result {
            // `Some(pending)`: the store is still locked; the pending message
            // is the host's own (the TS `${tx(pending)}` slot stays raw: the
            // catalog has no such keys, so the TS shows it as written too).
            Ok(Some(pending)) => {
                let body = format!("{} {}", texts.body_plain, pending);
                crate::notifications::notify_grouped(
                    crate::notifications::NotificationLevel::Warning,
                    &texts.still_plaintext,
                    Some(body),
                    vec![
                        std::sync::Arc::new(crate::notifications::NotificationAction {
                            label: texts.retry.clone(),
                            run: retry,
                        }),
                        std::sync::Arc::new(crate::notifications::NotificationAction {
                            label: texts.remove.clone(),
                            run: remove,
                        }),
                    ],
                    group,
                    true,
                );
            }
            Ok(None) if !matches!(action, ide_ssh::secrets::LegacyPasswordAction::Check) => {
                crate::notifications::notify_grouped(
                    crate::notifications::NotificationLevel::Info,
                    &texts.none_remain,
                    None,
                    Vec::new(),
                    group,
                    true,
                );
            }
            Ok(None) => {}
            Err(e) => {
                crate::notifications::notify_grouped(
                    crate::notifications::NotificationLevel::Error,
                    &texts.could_not,
                    Some(e.message),
                    vec![std::sync::Arc::new(crate::notifications::NotificationAction {
                        label: texts.retry.clone(),
                        run: retry,
                    })],
                    group,
                    true,
                );
            }
        }
    });
}

/// startPasswordMigrationNotice's activate arm: the first `check` round at
/// boot. The TS confirm gate before `removePlaintext` rides the port's
/// prompt overlay, which needs the window; the notification action runs
/// without one, so Remove plaintext copy from a button asks nothing (the
/// plaintext copy is exactly what the notice already tells the user is
/// exposed).
pub fn start_password_migration_notice(
    host: Arc<ide_host::Host>,
    runtime: tokio::runtime::Handle,
    catalogs: &ide_gpui::platform::i18n::TextCatalogs,
) {
    let texts = LegacyPasswordTexts::from_catalog(catalogs);
    resolve_legacy_passwords(host, runtime, ide_ssh::secrets::LegacyPasswordAction::Check, texts);
}

/// The `ssh.startSession` / `ssh.browseHost` shared host-configs lookup:
/// workflowSettings().ssh.configs (a blocking settings_get, so off the
/// render thread).
pub fn ssh_configs(host: &ide_host::Host) -> Vec<ide_core::remote_settings::SshConfiguration> {
    ide_host::ops::project::settings_get(host, ide_gpui::platform::window::WindowRegistry::MAIN).ssh.configs
}

/// session.ts sessionItems: one row per configuration: its id, the trimmed
/// name (the label, then the id when both are empty), the
/// `user@host:port` label as its detail, and whether the row is disabled
/// (session.ts's `disabled: c.host.trim() ? null : tx("No host")`).
pub fn session_items(configs: &[ide_core::remote_settings::SshConfiguration]) -> Vec<SshSessionRow> {
    configs
        .iter()
        .map(|c| {
            let label = c.label();
            let name = c.name.trim();
            let title = if name.is_empty() {
                if label.is_empty() { c.id.clone() } else { label.clone() }
            } else {
                name.to_string()
            };
            let detail = if !name.is_empty() && label != c.name { label } else { String::new() };
            let no_host = c.host.trim().is_empty();
            SshSessionRow { id: c.id.clone(), title, detail, no_host }
        })
        .collect()
}

/// One chooser row (session.ts sessionItems's item).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SshSessionRow {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub no_host: bool,
}

/// sshRemedy (session.ts:45): what a failed connection needs. The settings
/// page's ssh_test_remedy with the connect-time shape (no ErrorKind: the
/// session flow reads the message only).
pub fn ssh_remedy(message: &str, auth: ide_core::remote_settings::SshAuth) -> crate::settings::tools_pages::SshRemedy {
    use crate::settings::tools_pages::SshRemedy;
    if message.starts_with("Unknown SSH host key") {
        return SshRemedy::TrustHostKey;
    }
    if message.starts_with("SSH password required")
        || message.starts_with("SSH key passphrase required")
        || message.starts_with("cannot decrypt SSH key")
    {
        return SshRemedy::Secret;
    }
    // With OpenSSH config + agent there is nothing to type unless a key is
    // encrypted.
    if message.starts_with("SSH authentication failed") && auth != ide_core::remote_settings::SshAuth::OpenSsh {
        return SshRemedy::Secret;
    }
    SshRemedy::None
}

/// sessionArg (session.ts:128): the `ssh.startSession` / `ssh.browseHost`
/// argument, a configuration id, or `{ id, cwd }` to start in a remote
/// folder. The port's dispatcher passes plain string args, so the object
/// arm is the future's.
pub fn session_arg(arg: Option<&str>) -> Option<String> {
    arg.filter(|id| !id.is_empty()).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_items_follow_the_reference_rows() {
        let mut c1 = ide_core::remote_settings::SshConfiguration {
            id: "ssh-1".into(),
            name: "  My host  ".into(),
            host: "example.com".into(),
            port: Some(2222),
            user: "alice".into(),
            ..Default::default()
        };
        let items = session_items(&[c1.clone()]);
        assert_eq!(items[0].id, "ssh-1");
        assert_eq!(items[0].title, "My host");
        assert_eq!(items[0].detail, "alice@example.com:2222");
        assert!(!items[0].no_host);
        // An empty name falls back to the label; an empty host disables.
        // The label is the untrimmed name (sshLabel's `c.name`), so the
        // row title shows it like the TS `name.trim() || label || c.id`.
        c1.name = "  ".into();
        c1.host = "  ".into();
        let items = session_items(&[c1]);
        assert_eq!(items[0].title, "  ");
        assert!(items[0].no_host);
    }

    #[test]
    fn session_items_name_beats_label_when_different() {
        let c = ide_core::remote_settings::SshConfiguration {
            id: "ssh-2".into(),
            name: "Prod".into(),
            host: "example.com".into(),
            user: String::new(),
            ..Default::default()
        };
        let items = session_items(std::slice::from_ref(&c));
        assert_eq!(items[0].detail, "example.com");
        // Same name and label: the detail stays empty (the TS `undefined`).
        let c = ide_core::remote_settings::SshConfiguration { name: "example.com".into(), ..c };
        let items = session_items(&[c]);
        assert_eq!(items[0].detail, "");
    }

    #[test]
    fn session_arg_reads_the_id() {
        assert_eq!(session_arg(Some("ssh-1")).as_deref(), Some("ssh-1"));
        assert_eq!(session_arg(Some("")), None);
        assert_eq!(session_arg(None), None);
    }

    #[test]
    fn remedy_marks_trust_secret_and_none() {
        use crate::settings::tools_pages::SshRemedy;
        use ide_core::remote_settings::SshAuth;
        assert_eq!(ssh_remedy("Unknown SSH host key for example.com", SshAuth::OpenSsh), SshRemedy::TrustHostKey);
        assert_eq!(ssh_remedy("SSH password required for example.com", SshAuth::Password), SshRemedy::Secret);
        assert_eq!(ssh_remedy("cannot decrypt SSH key", SshAuth::KeyPair), SshRemedy::Secret);
        assert_eq!(ssh_remedy("SSH authentication failed", SshAuth::KeyPair), SshRemedy::Secret);
        assert_eq!(ssh_remedy("SSH authentication failed", SshAuth::OpenSsh), SshRemedy::None);
        assert_eq!(ssh_remedy("connect timed out", SshAuth::Password), SshRemedy::None);
    }

    #[test]
    fn english_texts_are_the_ts_keys() {
        let texts = LegacyPasswordTexts::english();
        assert_eq!(texts.still_plaintext, "Saved credentials are still in plaintext");
        assert_eq!(texts.retry, "Retry migration");
        assert_eq!(texts.remove, "Remove plaintext copy");
    }
}
