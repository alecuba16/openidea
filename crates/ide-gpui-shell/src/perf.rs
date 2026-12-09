//! The perf feature's shell slice (features/perf in the TS): the memory
//! indicator (perf.memory, MemoryStatus.tsx) fed from the host_metrics
//! op. The TS indicator's label is `OpenIDEA {formatBytes(app)}` where
//! `app` sums the App-category rows of AppMetrics.memory; the port's
//! HostMetrics.processes carries the same MemoryCategory::App rows, so
//! the label assembles the same way. The actions (perf.clearCaches,
//! perf.showMemory, perf.toggleMemoryIndicator, perf.toggleOverlay)
//! register in actions/mod.rs (install_settings_chrome); clearCaches is
//! desktop-only in the TS (src-tauri commands/perf.rs) and the
//! in-process host exposes no such op, so its row stays inert.

use ide_host::ops::host_metrics::{HostMetrics, host_metrics};
use ide_workspace::memory::MemoryCategory;
use std::sync::Arc;
use std::time::Duration;

/// MemoryStatus.tsx polls every 2s (METRICS_INTERVAL_MS).
pub const METRICS_INTERVAL_MS: u64 = 2000;

/// perf/format.ts KB/MB/GB.
const KB: f64 = 1024.0;
const MB: f64 = KB * 1024.0;
const GB: f64 = MB * 1024.0;

/// perf/format.ts trim: one decimal, trailing ".0" dropped.
fn trim(n: f64) -> String {
    let s = format!("{n:.1}");
    s.strip_suffix(".0").unwrap_or(&s).to_string()
}

/// perf/format.ts formatBytes: `512B`, `12K`, `412M`, `1.9G` (binary
/// units, like IDEA's indicator).
pub fn format_bytes(bytes: Option<u64>) -> String {
    let Some(bytes) = bytes else { return "–".to_string() };
    let bytes = bytes as f64;
    if bytes < KB {
        return format!("{}B", bytes.round());
    }
    if bytes < MB {
        return format!("{}K", (bytes / KB).round());
    }
    let m = (bytes / MB).round();
    if m < 1024.0 {
        return format!("{}M", m);
    }
    format!("{}G", trim(bytes / GB))
}

/// memory.ts summarizeMemory's `app`: the App-category rows' sum.
/// `None` when the snapshot carries no App rows (the first sample
/// before any process lands keeps the widget hidden).
fn app_bytes(metrics: &HostMetrics) -> Option<u64> {
    let known = metrics
        .processes
        .iter()
        .filter(|p| p.category == MemoryCategory::App)
        .filter_map(|p| p.bytes)
        .collect::<Vec<_>>();
    (!known.is_empty()).then(|| known.iter().sum())
}

/// memory.ts indicatorLabel: `OpenIDEA 560M`, `OpenIDEA –` without data.
pub fn indicator_label(metrics: &HostMetrics) -> String {
    match app_bytes(metrics) {
        Some(bytes) => format!("OpenIDEA {}", format_bytes(Some(bytes))),
        None => "OpenIDEA –".to_string(),
    }
}

/// One snapshot on the host runtime (host_metrics is an async op).
pub async fn snapshot(host: Arc<ide_host::Host>) -> Option<HostMetrics> {
    host_metrics(&host, ide_gpui::platform::window::WindowRegistry::MAIN, true).await.ok()
}

/// The poll cadence the refresh loop sleeps between snapshots.
pub fn interval() -> Duration {
    Duration::from_millis(METRICS_INTERVAL_MS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_workspace::memory::ProcessMemory;

    fn row(category: MemoryCategory, bytes: Option<u64>) -> ProcessMemory {
        ProcessMemory { category, label: "label".into(), detail: None, pid: 1, processes: 1, bytes, cpu_percent: None }
    }

    #[test]
    fn format_bytes_matches_the_ts_forms() {
        assert_eq!(format_bytes(Some(512)), "512B");
        assert_eq!(format_bytes(Some(12 * 1024)), "12K");
        assert_eq!(format_bytes(Some(412 * MB as u64)), "412M");
        assert_eq!(format_bytes(Some((1.9 * GB) as u64)), "1.9G");
        assert_eq!(format_bytes(None), "–");
    }

    #[test]
    fn indicator_label_sums_only_app_rows() {
        let mut metrics = HostMetrics::default();
        assert_eq!(indicator_label(&metrics), "OpenIDEA –");
        metrics.processes = vec![
            row(MemoryCategory::App, Some(560 * MB as u64)),
            row(MemoryCategory::LanguageServer, Some(1024 * MB as u64)),
        ];
        assert_eq!(indicator_label(&metrics), "OpenIDEA 560M");
        // Unknown-byte App rows do not conjure a label.
        metrics.processes = vec![row(MemoryCategory::App, None)];
        assert_eq!(indicator_label(&metrics), "OpenIDEA –");
    }
}
