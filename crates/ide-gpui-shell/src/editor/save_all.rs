//! file.save (Save All): the port's answer to ctrl.saveAll
//! (editor/core/actions.ts:2026-2032, model/document.ts:1108 saveAll).
//!
//! One visible pane plus open host documents per inactive tab: the visible
//! pane's buffer is authoritative and goes through the pane's own
//! request_save/sync_and_save path, while every other dirty host document —
//! live-synced earlier through DocSync, its text fully in the host — is
//! swept by doc_save_all. Pure doc_save_all alone would race a DocSync
//! batch still in the serialized worker queue (main.rs's arm calls
//! request_save first for exactly that reason).

use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use ide_host::ops::doc::doc_save_all;
use std::sync::Arc;

/// The visible pane's pending save: the buffer value is authoritative even
/// when a DocSync batch has not landed yet.
#[cfg(test)]
#[derive(Debug, Clone)]
pub struct PaneBuffer {
    pub doc: ide_core::DocId,
    pub base_version: u32,
    pub base_text: String,
    pub value: String,
}

/// Sync-and-save the visible pane's buffer, then sweep every other dirty
/// host document with doc_save_all. Both run; the first error wins.
/// Test-only: the production path composes request_save (which owns the
/// pane's save_finished error surface) with sweep_dirty_docs below; this
/// pins the combined semantics the arm reproduces.
#[cfg(test)]
pub async fn save_all_with_pane(host: &Host, window: &str, pane: Option<PaneBuffer>) -> ide_core::IdeResult<()> {
    let pane_err = match pane {
        Some(p) => super::sync_and_save(host, p.doc, p.base_version, &p.base_text, &p.value).await.err(),
        None => None,
    };
    match (pane_err, doc_save_all(host, window).await.err()) {
        (Some(e), _) => Err(e),
        (None, Some(e)) => Err(e),
        (None, None) => Ok(()),
    }
}

/// The main.rs drain arm's half of Save All: request_save already owns the
/// visible pane, this sweeps the host's remaining dirty documents on the
/// host runtime (doc ops call host.blocking, which needs the runtime
/// context the render thread lacks — same pattern as request_save,
/// editor/mod.rs:1119-1128). Fire and forget: no visible pane carries the
/// error surface for an inactive tab, so failures are logged like
/// model/document.ts:1116 logError.
pub fn sweep_dirty_docs(host: &Arc<Host>) {
    let runtime = host.runtime.clone();
    let host = host.clone();
    runtime.spawn(async move {
        if let Err(e) = doc_save_all(host.as_ref(), WindowRegistry::MAIN).await {
            tracing::warn!("save all: {e}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{PaneBuffer, save_all_with_pane};
    use crate::editor::DocHandle;
    use crate::test_host::TestHost;
    use ide_core::{ChangeSet, TextChange};
    use ide_gpui::platform::window::WindowRegistry;
    use ide_host::ops::doc::{doc_close, doc_edit, doc_save_all};

    fn edit_to(base: &str, value: &str) -> ChangeSet {
        ChangeSet {
            changes: vec![TextChange { from: 0, to: base.encode_utf16().count() as u32, insert: value.into() }],
        }
    }

    #[test]
    fn save_all_writes_the_visible_pane_and_sweeps_an_inactive_dirty_tab() {
        let (host, root) = TestHost::with_temp_base();
        std::fs::write(root.join("b.rs"), "fn b() {}").unwrap();
        let file_a = root.join("a.rs");
        let file_b = root.join("b.rs");
        let host_ref = host.host();

        // The inactive tab: live sync landed its batch, the host document
        // is dirty and holds the full text already.
        let doc_b = host.runtime().block_on(DocHandle::open(host_ref, file_b.clone())).unwrap();
        let value_b = "fn b() { let y = 2; }".to_string();
        host.runtime()
            .block_on(doc_edit(
                host_ref,
                WindowRegistry::MAIN,
                doc_b.id,
                doc_b.base_version,
                edit_to(&doc_b.text, &value_b),
            ))
            .unwrap();

        // The visible pane: the host still has the old text (a DocSync
        // batch in flight, say) and the buffer is authoritative.
        let doc_a = host.runtime().block_on(DocHandle::open(host_ref, file_a.clone())).unwrap();
        let value_a = "fn main() { let x = 1; }".to_string();
        let pane = PaneBuffer {
            doc: doc_a.id,
            base_version: doc_a.base_version,
            base_text: doc_a.text.clone(),
            value: value_a.clone(),
        };

        host.runtime().block_on(save_all_with_pane(host_ref, WindowRegistry::MAIN, Some(pane))).unwrap();

        assert_eq!(std::fs::read_to_string(&file_a).unwrap(), value_a);
        assert_eq!(std::fs::read_to_string(&file_b).unwrap(), value_b);
    }

    #[test]
    fn doc_save_all_alone_misses_an_unsynced_pane_buffer() {
        // The evidence for the design recommendation: doc_save_all saves
        // only what the host has, so an unsynced editor buffer stays off
        // the disk while its host document still reports the old text.
        let (host, root) = TestHost::with_temp_base();
        let file = root.join("a.rs");
        let host_ref = host.host();

        let doc = host.runtime().block_on(DocHandle::open(host_ref, file.clone())).unwrap();
        let value = "fn main() { let x = 1; }".to_string();

        host.runtime().block_on(doc_save_all(host_ref, WindowRegistry::MAIN)).unwrap();
        assert_ne!(std::fs::read_to_string(&file).unwrap(), value, "no edit landed, the sweep cannot invent it");

        let pane = PaneBuffer {
            doc: doc.id,
            base_version: doc.base_version,
            base_text: doc.text.clone(),
            value: value.clone(),
        };
        host.runtime().block_on(save_all_with_pane(host_ref, WindowRegistry::MAIN, Some(pane))).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), value);
    }

    #[test]
    fn save_all_reports_a_failed_pane_save_and_still_sweeps_the_rest() {
        let (host, root) = TestHost::with_temp_base();
        std::fs::write(root.join("b.rs"), "fn b() {}").unwrap();
        let file_b = root.join("b.rs");
        let host_ref = host.host();

        let doc_b = host.runtime().block_on(DocHandle::open(host_ref, file_b.clone())).unwrap();
        let value_b = "fn b() { let y = 2; }".to_string();
        host.runtime()
            .block_on(doc_edit(
                host_ref,
                WindowRegistry::MAIN,
                doc_b.id,
                doc_b.base_version,
                edit_to(&doc_b.text, &value_b),
            ))
            .unwrap();

        // A closed document cannot be saved: the pane half fails for real,
        // but the sweep still writes the other dirty doc (TS saveAll runs
        // both halves and rejects with the first error, controller.ts:2570).
        let closed = host.runtime().block_on(DocHandle::open(host_ref, root.join("a.rs"))).unwrap();
        host.runtime().block_on(doc_close(host_ref, WindowRegistry::MAIN, closed.id)).unwrap();
        let pane = PaneBuffer {
            doc: closed.id,
            base_version: closed.base_version,
            base_text: closed.text.clone(),
            value: "never lands".to_string(),
        };

        let result = host.runtime().block_on(save_all_with_pane(host_ref, WindowRegistry::MAIN, Some(pane)));
        assert!(result.is_err(), "the failed pane save must surface");
        assert_eq!(std::fs::read_to_string(&file_b).unwrap(), value_b);
    }
}
