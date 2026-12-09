//! dependency-versions (features/dependencies): the Cargo.toml manifest
//! inspection - dependencies with a newer version available report an
//! info-severity diagnostic through the pane's normal diagnostics path
//! (the TS's setFileDiagnostics with DEPENDENCY_PRODUCER). The version
//! completions and quick fixes (go.mod / package.json / requirements.txt
//! slices) ride the completion and code-action surfaces the port mounts
//! elsewhere; this module owns the shared message.

use ide_core::{Diagnostic, Pos, Range, Severity};
use ide_workspace::dependencies::DependencyVersions;

/// The producer id, TS inspections.ts DEPENDENCY_PRODUCER.
pub const PRODUCER: &str = "dependency-versions";

/// cargoCheck.apply (dependencies/index.ts:75-88): one info diagnostic per
/// dependency that has an update, on the dependency's own UTF-16 span.
/// The message is the TS catalog key, localized at publish time by the
/// caller. Pure, unit-tested below.
pub fn diagnostics(versions: &[DependencyVersions], message: impl Fn(&str) -> String) -> Vec<Diagnostic> {
    versions
        .iter()
        .filter_map(|item| {
            let latest = item.update.as_ref()?;
            Some(Diagnostic {
                range: Range::new(Pos::new(0, item.dependency.from), Pos::new(0, item.dependency.to)),
                severity: Severity::Info,
                message: message(&latest.latest),
                source: Some("Cargo".into()),
                server: None,
                code: None,
                unnecessary: false,
                deprecated: false,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_workspace::dependencies::{DependencyUpdate, ManifestDependency};

    fn item(package: &str, from: u32, latest: Option<&str>) -> DependencyVersions {
        DependencyVersions {
            dependency: ManifestDependency {
                package: package.to_string(),
                requirement: "^1.0.0".to_string(),
                from,
                to: from + 5,
            },
            versions: Vec::new(),
            update: latest.map(|latest| DependencyUpdate { latest: latest.to_string(), replacement: String::new() }),
        }
    }

    #[test]
    fn one_info_diagnostic_per_update() {
        let items = [item("serde", 10, Some("1.10.0")), item("anyhow", 20, None), item("tokio", 30, Some("2.0.0"))];
        let found = diagnostics(&items, |latest| format!("Newer version available: {latest}"));
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].range.start.col, 10);
        assert_eq!(found[0].severity, Severity::Info);
        assert_eq!(found[0].source.as_deref(), Some("Cargo"));
        assert_eq!(found[0].message, "Newer version available: 1.10.0");
        assert_eq!(found[1].range.start.col, 30);
    }
}
