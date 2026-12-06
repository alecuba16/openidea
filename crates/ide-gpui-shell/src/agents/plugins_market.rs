//! Agent plugin marketplace browse/preview/install (AgentPluginsPage.tsx,
//! pluginsModel.ts).

use ide_agent::{
    AgentMarketplaceBrowseResult, AgentMarketplaceCandidate, AgentMarketplaceInfo, AgentPluginPreview,
    InstallAgentPluginRequest, McpScope,
};
use ide_core::{IdeError, RequestId};
use ide_gpui::platform::window::WindowRegistry;
use std::sync::Arc;

/// `SuggestedPluginMarketplace` (pluginsModel.ts:132-138).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuggestedPluginMarketplace {
    pub id: &'static str,
    pub name: &'static str,
    pub source: &'static str,
    pub description: &'static str,
}

/// `SUGGESTED_PLUGIN_MARKETPLACES` (pluginsModel.ts:139-150).
pub const SUGGESTED_PLUGIN_MARKETPLACES: &[SuggestedPluginMarketplace] = &[
    SuggestedPluginMarketplace {
        id: "awesome-copilot",
        name: "Awesome Copilot",
        source: "github/awesome-copilot#marketplace",
        description: "Official GitHub Copilot plugins marketplace",
    },
    SuggestedPluginMarketplace {
        id: "claude-plugins-official",
        name: "Claude Official Plugins",
        source: "anthropics/claude-plugins-official",
        description: "Official Anthropic Claude plugins marketplace",
    },
];

/// `canonicalMarketplaceKey` (pluginsModel.ts:157-165): trims, drops the
/// github.com host, `#ref` and `.git`/trailing slashes, lowercases.
pub fn canonical_marketplace_key(source: &str) -> String {
    let trimmed = source.trim().to_lowercase();
    let without_host = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
        .unwrap_or(&trimmed);
    let without_ref = without_host.split('#').next().unwrap_or(without_host);
    without_ref.strip_suffix(".git").unwrap_or(without_ref).trim_end_matches('/').to_owned()
}

/// `unregisteredSuggestedMarketplaces` (pluginsModel.ts:167-171): the
/// suggested presets the catalog does not list yet.
pub fn unregistered_suggested_marketplaces(registered: &[AgentMarketplaceInfo]) -> Vec<SuggestedPluginMarketplace> {
    let existing: Vec<String> = registered.iter().map(|m| canonical_marketplace_key(&m.source)).collect();
    SUGGESTED_PLUGIN_MARKETPLACES
        .iter()
        .filter(|preset| !existing.iter().any(|key| key == &canonical_marketplace_key(preset.source)))
        .cloned()
        .collect()
}

/// The marketplace tab's browse state (`marketFetch` + `marketQuery`,
/// AgentPluginsPage.tsx:251-286): one marketplace's candidates and the
/// in-filter.
#[derive(Default)]
pub struct MarketplaceBrowseModel {
    /// The marketplace tab's selected source (`marketSource`, :252).
    pub source: String,
    /// The free-text filter over candidates (`marketQuery`, :267).
    pub query: String,
    pub loading: bool,
    pub result: Option<AgentMarketplaceBrowseResult>,
    pub error: Option<String>,
    /// The in-flight browse request, for cancellation.
    pub active_request: Option<RequestId>,
}

impl MarketplaceBrowseModel {
    /// `filteredCandidates` (AgentPluginsPage.tsx:267-276): the query
    /// matches the display name, id or description.
    pub fn filtered_candidates(&self) -> Vec<AgentMarketplaceCandidate> {
        let Some(result) = self.result.as_ref() else { return Vec::new() };
        let q = self.query.trim().to_lowercase();
        if q.is_empty() {
            return result.candidates.clone();
        }
        result
            .candidates
            .iter()
            .filter(|c| {
                c.display_name.to_lowercase().contains(&q)
                    || c.name.to_lowercase().contains(&q)
                    || c.description.to_lowercase().contains(&q)
            })
            .cloned()
            .collect()
    }

    /// `agent_plugins_browse_marketplace` on the host runtime.
    pub async fn browse(
        host: Arc<ide_host::Host>,
        source: String,
        request: RequestId,
    ) -> Result<AgentMarketplaceBrowseResult, IdeError> {
        ide_host::ops::agent::agent_plugins_browse_marketplace(&host, WindowRegistry::MAIN, source, request).await
    }

    /// `agent_plugins_add_marketplace` (`backend.addMarketplace`).
    pub async fn add(
        host: Arc<ide_host::Host>,
        scope: McpScope,
        source: String,
    ) -> Result<ide_agent::AgentPluginCatalog, IdeError> {
        ide_host::ops::agent::agent_plugins_add_marketplace(&host, WindowRegistry::MAIN, scope, source).await
    }

    /// `agent_plugins_remove_marketplace` (`backend.removeMarketplace`).
    pub async fn remove(
        host: Arc<ide_host::Host>,
        scope: McpScope,
        source: String,
    ) -> Result<ide_agent::AgentPluginCatalog, IdeError> {
        ide_host::ops::agent::agent_plugins_remove_marketplace(&host, WindowRegistry::MAIN, scope, source).await
    }
}

/// The install dialog's preview state (`preview`/`browsing`/`installing`,
/// AgentPluginsPage.tsx:1355-1400) with the confirmation checkboxes the
/// preview gates on (`confirmWarnings`/`overwrite`/`approveCaps`).
pub struct PluginPreviewModel {
    /// The previewed bundle (`applyPreview`).
    pub preview: Option<AgentPluginPreview>,
    /// The install source box (`installSourceInit`, :1350).
    pub source: String,
    /// The target harness (`harness`, the target picker's selection).
    pub harness: String,
    /// The install scope.
    pub scope: McpScope,
    /// Scan-warnings confirmation (like the skill dialog's checkbox).
    pub confirm_warnings: bool,
    /// Same-version overwrite confirmation.
    pub overwrite: bool,
    /// Capability approval (`approveCaps`, doInstall passes the preview's
    /// `capabilityHash` only when set, :1381-1382).
    pub approve_capabilities: bool,
    pub browsing: bool,
    pub installing: bool,
    pub error: Option<String>,
    /// The in-flight preview request, for cancellation.
    pub active_request: Option<RequestId>,
}

impl Default for PluginPreviewModel {
    /// `defaultInstallScope`: `user` unless a trusted project's settings
    /// say workspace (AgentPluginsPage.tsx:103); the pane re-seeds scope.
    fn default() -> Self {
        Self {
            preview: None,
            source: String::new(),
            harness: String::new(),
            scope: McpScope::User,
            confirm_warnings: false,
            overwrite: false,
            approve_capabilities: false,
            browsing: false,
            installing: false,
            error: None,
            active_request: None,
        }
    }
}

impl PluginPreviewModel {
    /// The install request built from the preview (`doInstall`,
    /// AgentPluginsPage.tsx:1369-1400): the previewed tree pins the exact
    /// reviewed bundle, and its capability hash is approved only when
    /// `approve_capabilities` is set.
    pub fn install_request(&self) -> Option<InstallAgentPluginRequest> {
        let preview = self.preview.as_ref()?;
        let capabilities_hash = preview.capabilities.capability_hash.clone();
        Some(InstallAgentPluginRequest {
            source_kind: preview.source_kind.clone(),
            owner: preview.owner.clone(),
            repo: preview.repo.clone(),
            git_ref: preview.git_ref.clone(),
            tree_sha: preview.tree_sha.clone(),
            commit_sha: preview.commit_sha.clone(),
            subpath: preview.subpath.clone(),
            local_path: preview.local_path.clone(),
            marketplace: preview.marketplace.clone(),
            marketplace_source: preview.marketplace_source.clone(),
            scope: self.scope,
            harness: self.harness.clone(),
            approve_capabilities: self.approve_capabilities,
            approved_capability_hash: if self.approve_capabilities { capabilities_hash } else { None },
            confirm_warnings: self.confirm_warnings,
            overwrite: self.overwrite,
        })
    }

    /// `agent_plugins_preview` on the host runtime (the browse row's
    /// `preview(candidate.sourceSpec, candidate.subpath, candidate.marketplace)`).
    pub async fn preview(
        host: Arc<ide_host::Host>,
        source: String,
        subpath: Option<String>,
        marketplace: Option<String>,
        request: RequestId,
    ) -> Result<AgentPluginPreview, IdeError> {
        ide_host::ops::agent::agent_plugins_preview(&host, WindowRegistry::MAIN, source, subpath, marketplace, request)
            .await
    }

    /// `agent_plugins_install` on the host runtime; the refreshed catalog
    /// re-seeds the page.
    pub async fn install(
        host: Arc<ide_host::Host>,
        input: InstallAgentPluginRequest,
        request: RequestId,
    ) -> Result<ide_agent::AgentPluginCatalog, IdeError> {
        ide_host::ops::agent::agent_plugins_install(&host, WindowRegistry::MAIN, input, request).await
    }
}

/// `agent_plugins_set_enabled` on the host runtime.
pub async fn set_enabled(
    host: Arc<ide_host::Host>,
    id: String,
    scope: McpScope,
    enabled: bool,
    approve_capabilities: bool,
    capability_hash: Option<String>,
) -> Result<ide_agent::AgentPluginCatalog, IdeError> {
    ide_host::ops::agent::agent_plugins_set_enabled(
        &host,
        WindowRegistry::MAIN,
        id,
        scope,
        enabled,
        approve_capabilities,
        capability_hash,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(source: &str) -> AgentMarketplaceInfo {
        AgentMarketplaceInfo {
            id: "x".into(),
            name: "X".into(),
            source: source.into(),
            scope: McpScope::User,
            discovered: false,
        }
    }

    #[test]
    fn canonical_key_matches_ts() {
        assert_eq!(canonical_marketplace_key(" GitHub/Awesome-Copilot#Marketplace "), "github/awesome-copilot");
        assert_eq!(canonical_marketplace_key("https://github.com/o/r.git"), "o/r");
        assert_eq!(canonical_marketplace_key("http://github.com/o/r/"), "o/r");
        assert_eq!(canonical_marketplace_key("o/r#main"), "o/r");
        assert_eq!(canonical_marketplace_key("local/path"), "local/path");
    }

    #[test]
    fn unregistered_suggested_filters_registered() {
        let registered = vec![info("github/awesome-copilot#marketplace")];
        let left = unregistered_suggested_marketplaces(&registered);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, "claude-plugins-official");
        assert!(
            unregistered_suggested_marketplaces(&[info("anthropics/claude-plugins-official")])
                .iter()
                .all(|m| m.id != "claude-plugins-official")
        );
        assert_eq!(unregistered_suggested_marketplaces(&[]).len(), 2);
    }

    fn candidate(name: &str, display: &str, description: &str) -> AgentMarketplaceCandidate {
        AgentMarketplaceCandidate {
            name: name.into(),
            display_name: display.into(),
            version: None,
            description: description.into(),
            author: None,
            marketplace: None,
            icon_url: None,
            icon_dark_url: None,
            source_spec: format!("spec/{name}"),
            subpath: String::new(),
            keywords: Vec::new(),
            already_installed_user: false,
            already_installed_workspace: false,
        }
    }

    #[test]
    fn query_filters_candidates_ts_parity() {
        let mut model = MarketplaceBrowseModel {
            result: Some(AgentMarketplaceBrowseResult {
                source: "s".into(),
                marketplace_name: "m".into(),
                owner: None,
                repo: None,
                git_ref: None,
                tree_sha: None,
                candidates: vec![candidate("a", "Alpha Tool", "fast"), candidate("b", "Beta", "the ALPHA of nothing")],
            }),
            ..Default::default()
        };
        assert_eq!(model.filtered_candidates().len(), 2);
        model.query = "alpha".into();
        assert_eq!(model.filtered_candidates().len(), 2, "matches display and description");
        model.query = "  ".into();
        assert_eq!(model.filtered_candidates().len(), 2, "blank query is no filter");
        model.query = "beta".into();
        assert_eq!(model.filtered_candidates().len(), 1);
        assert_eq!(model.result.as_ref().unwrap().candidates.len(), 2, "does not mutate the source");
    }

    fn preview_fixture() -> AgentPluginPreview {
        AgentPluginPreview {
            source_kind: "github".into(),
            owner: Some("o".into()),
            repo: Some("r".into()),
            git_ref: Some("main".into()),
            tree_sha: Some("tree".into()),
            commit_sha: Some("commit".into()),
            subpath: "plugins/x".into(),
            local_path: None,
            marketplace: Some("m".into()),
            marketplace_source: Some("github/awesome-copilot#marketplace".into()),
            name: "x".into(),
            display_name: "X".into(),
            version: Some("1.0".into()),
            description: String::new(),
            icon_url: None,
            icon_dark_url: None,
            formats: Vec::new(),
            capabilities: ide_agent::AgentPluginCapabilities::default(),
            files: Vec::new(),
            scan_warnings: Vec::new(),
            targets: Vec::new(),
        }
    }

    #[test]
    fn install_request_pins_preview_tree() {
        let mut model = PluginPreviewModel { preview: Some(preview_fixture()), ..Default::default() };
        model.harness = "copilot".into();
        model.approve_capabilities = true;
        let request = model.install_request().expect("request");
        assert_eq!(request.tree_sha.as_deref(), Some("tree"));
        assert_eq!(request.commit_sha.as_deref(), Some("commit"));
        assert_eq!(request.harness, "copilot");
        assert!(request.approve_capabilities);
        model.approve_capabilities = false;
        let request = model.install_request().expect("request");
        assert!(request.approved_capability_hash.is_none());
    }

    #[test]
    fn install_request_needs_preview() {
        let model = PluginPreviewModel::default();
        assert!(model.install_request().is_none());
    }
}
