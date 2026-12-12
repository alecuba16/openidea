//! Large-file handling (document.ts:155-162 bannerFor): the backend reports
//! `large` above `ide_vfs::LARGE_FILE_THRESHOLD` (code insight off) and
//! `too_large` above `ide_vfs::READ_ONLY_THRESHOLD` (editing off); the pane
//! skips live sync and the LSP providers for those documents instead of
//! forcing a multi-MB document through the worker. The kit's editor already
//! paints only the laid-out visible rows (gpui-base element.rs), so no render
//! cap is needed here.

use ide_workspace::DocumentInfo;

/// Whether the document keeps code insight (folding, language servers).
/// `bannerFor` "codeInsightDisabled": `info.large` alone.
pub fn keeps_code_insight(info: &DocumentInfo) -> bool {
    !info.large && !info.too_large
}

/// Whether the document may be edited and synced. `bannerFor` "tooLarge":
/// `info.tooLarge ?? (info.readOnly && info.large)` — a read-only large
/// document is too large, other read-only states keep their own banner.
pub fn editable(info: &DocumentInfo) -> bool {
    !info.read_only || (!info.large && !info.too_large)
}

/// The editable flag from the pane's cached doc state (read_only plus the
/// code-insight flag a read-only large document loses).
pub fn editable_of(read_only: bool, keeps_code_insight: bool) -> bool {
    !read_only || keeps_code_insight
}

/// Whether live sync (DocSync) should start for the document: only editable
/// documents with code insight sync, matching the TS editor that never
/// wires DocSync for banner documents.
pub fn starts_live_sync(info: &DocumentInfo) -> bool {
    editable(info) && keeps_code_insight(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_workspace::DocumentInfo;

    fn info(read_only: bool, large: bool, too_large: bool) -> DocumentInfo {
        let value = serde_json::json!({
            "id": 1,
            "path": "/p/large.go",
            "text": "x",
            "version": 1,
            "language": "go",
            "encoding": "utf-8",
            "hasBom": false,
            "lineEnding": "lf",
            "readOnly": read_only,
            "dirty": false,
            "canReloadEncoding": true,
            "large": large,
            "tooLarge": too_large,
        });
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn normal_document_keeps_everything() {
        let i = info(false, false, false);
        assert!(keeps_code_insight(&i));
        assert!(editable(&i));
        assert!(starts_live_sync(&i));
    }

    #[test]
    fn large_document_loses_code_insight_but_stays_editable() {
        let i = info(false, true, false);
        assert!(!keeps_code_insight(&i));
        assert!(editable(&i));
        assert!(!starts_live_sync(&i));
    }

    #[test]
    fn too_large_document_is_never_editable() {
        // The backend already forces read_only for too_large files; the
        // banner rule holds either way.
        let i = info(true, false, true);
        assert!(!editable(&i));
        assert!(!starts_live_sync(&i));
        assert!(!keeps_code_insight(&i));
    }

    #[test]
    fn read_only_large_document_is_not_editable() {
        // bannerFor: tooLarge when readOnly && large, even without too_large.
        let i = info(true, true, false);
        assert!(!editable(&i));
    }
}
