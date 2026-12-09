//! Session pickers (wave 8): the MCP / skills / memory per-session override
//! models the New Task composer's three pickers ride. React reference:
//! mcpModel.ts (normalizeProviderId :264, matchesAgentProvider :266,
//! resolveSessionMcp :319, nextSessionOverrides :410), skillsModel.ts
//! (resolveSessionSkills :85, nextSkillOverrides :122), memoryModel.ts
//! (autoMemoryControlKey :197, resolveSessionMemory :239,
//! nextAutoMemoryOverride :295). The pane glue is home.rs's
//! open_agent_menu family; the picker rows land in a PopupMenu per family.

use ide_agent::{AgentMemoryCatalog, AgentMemoryOverrides, AgentSkillState, McpExternalSource, McpScope, McpServer};
use ide_core::settings::{AgentSkillMode, AutoMemoryMode};
use std::collections::BTreeMap;

/// `BUILTIN_MCP_NAME`, mcpModel.ts:25.
pub const BUILTIN_MCP_NAME: &str = "openidea";

/// `normalizeProviderId`, mcpModel.ts:264.
pub fn normalize_provider_id(id: &str) -> &str {
    id.strip_suffix("-acp").unwrap_or(id)
}

/// `matchesAgentProvider`, mcpModel.ts:266: an empty list means all agents;
/// a row matches by raw id or the normalized id.
pub fn matches_agent_provider(agents: &[String], provider: &str) -> bool {
    if agents.is_empty() {
        return true;
    }
    let target = normalize_provider_id(provider);
    agents.iter().any(|raw| {
        let trimmed = raw.trim();
        trimmed == provider || normalize_provider_id(trimmed) == target
    })
}

/// One MCP server row, mcpModel.ts:271's SessionMcpItem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionMcpItem {
    pub name: String,
    pub level: McpLevel,
    /// Default inherited from IDE / Project / Global settings for `provider`.
    pub default_enabled: bool,
    /// Effective state for this session after applying `overrides`.
    pub enabled: bool,
    /// True when `overrides` explicitly diverges from `defaultEnabled`.
    pub overridden: bool,
    /// Cannot be toggled in-session (IDE MCP off globally, or unapproved).
    pub locked: bool,
}

/// mcpModel.ts:273's level union.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McpLevel {
    Ide,
    Workspace,
    User,
    /// A native CLI config file not yet imported.
    NativeCli,
}

/// mcpModel.ts:310's ResolvedSessionMcp, row-list form: IDE, Project
/// (shadowing Global by name, mcpModel.ts:344), Global, then the agent's
/// native CLI config files, with the TS counts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolvedSessionMcp {
    pub rows: Vec<SessionMcpItem>,
    /// `activeCount`.
    pub active_count: usize,
    /// `overrideCount`.
    pub override_count: usize,
}

/// `resolveSessionMcp`, mcpModel.ts:319.
pub fn resolve_session_mcp(
    servers: &[McpServer],
    sources: &[McpExternalSource],
    ide_mcp_enabled: bool,
    provider: &str,
    overrides: &BTreeMap<String, bool>,
) -> ResolvedSessionMcp {
    let mut rows: Vec<SessionMcpItem> = Vec::new();
    let mut seen: Vec<String> = vec![BUILTIN_MCP_NAME.to_owned()];
    let mut active_count = 0usize;
    let mut override_count = 0usize;

    // The IDE row (mcpModel.ts:329): off globally is locked, not overridden.
    let ide_override = overrides.get(BUILTIN_MCP_NAME).copied();
    let ide_enabled = ide_mcp_enabled && ide_override.unwrap_or(true);
    let ide_overridden = ide_mcp_enabled && ide_override.is_some_and(|v| v != ide_mcp_enabled);
    rows.push(SessionMcpItem {
        name: BUILTIN_MCP_NAME.to_owned(),
        level: McpLevel::Ide,
        default_enabled: ide_mcp_enabled,
        enabled: ide_enabled,
        overridden: ide_overridden,
        locked: !ide_mcp_enabled,
    });
    active_count += ide_enabled as usize;
    override_count += ide_overridden as usize;

    // Workspace then User; a Project server shadows a Global of the same
    // name (mcpModel.ts:344-369).
    for scope in [McpScope::Workspace, McpScope::User] {
        for srv in servers.iter().filter(|s| s.scope == scope) {
            if seen.iter().any(|n| n == &srv.name) {
                continue;
            }
            seen.push(srv.name.clone());
            let unapproved = srv.unapproved;
            let default_enabled = !unapproved && srv.enabled && matches_agent_provider(&srv.agents, provider);
            let explicit = overrides.get(&srv.name).copied();
            let enabled = if unapproved { false } else { explicit.unwrap_or(default_enabled) };
            let overridden = !unapproved && explicit.is_some_and(|v| v != default_enabled);
            active_count += enabled as usize;
            override_count += overridden as usize;
            rows.push(SessionMcpItem {
                name: srv.name.clone(),
                level: if scope == McpScope::Workspace { McpLevel::Workspace } else { McpLevel::User },
                default_enabled,
                enabled,
                overridden,
                locked: unapproved,
            });
        }
    }

    // Native CLI configs of this agent family (mcpModel.ts:371-392).
    let normalized = normalize_provider_id(provider);
    for src in sources {
        let Some(native) = src.native_provider.as_deref() else { continue };
        if normalize_provider_id(native) != normalized {
            continue;
        }
        for srv in &src.servers {
            if seen.iter().any(|n| n == &srv.name) || !srv.enabled {
                continue;
            }
            seen.push(srv.name.clone());
            let explicit = overrides.get(&srv.name).copied();
            let enabled = explicit.unwrap_or(true);
            let overridden = explicit.is_some_and(|v| !v);
            active_count += enabled as usize;
            override_count += overridden as usize;
            rows.push(SessionMcpItem {
                name: srv.name.clone(),
                level: McpLevel::NativeCli,
                default_enabled: true,
                enabled,
                overridden,
                locked: false,
            });
        }
    }

    ResolvedSessionMcp { rows, active_count, override_count }
}

/// `nextSessionOverrides`, mcpModel.ts:410: back to default deletes the
/// override, a divergence records it.
pub fn next_mcp_overrides(
    current: &BTreeMap<String, bool>,
    name: &str,
    default_enabled: bool,
    next_enabled: bool,
) -> BTreeMap<String, bool> {
    let mut next = current.clone();
    if next_enabled == default_enabled {
        next.remove(name);
    } else {
        next.insert(name.to_owned(), next_enabled);
    }
    next
}

/// One skill row, skillsModel.ts:62's SessionSkillItem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionSkillItem {
    pub name: String,
    pub default_mode: AgentSkillMode,
    pub mode: AgentSkillMode,
    pub overridden: bool,
    /// Workspace Trust locks a workspace skill off.
    pub locked: bool,
}

/// `resolveSessionSkills`, skillsModel.ts:85: every discovered skill with the
/// session's effective mode.
pub fn resolve_session_skills(
    skills: &[AgentSkillState],
    overrides: &BTreeMap<String, AgentSkillMode>,
) -> Vec<SessionSkillItem> {
    skills
        .iter()
        .map(|state| {
            let locked = state.origin == ide_agent::AgentSkillOrigin::Trust;
            let explicit = overrides.get(&state.skill.name).copied();
            let mode = if locked { AgentSkillMode::Off } else { explicit.unwrap_or(state.mode) };
            SessionSkillItem {
                name: state.skill.name.clone(),
                default_mode: state.mode,
                mode,
                overridden: !locked && explicit.is_some_and(|m| m != state.mode),
                locked,
            }
        })
        .collect()
}

/// `nextSkillOverrides`, skillsModel.ts:122: returning to the default policy
/// deletes the override; a divergence sets `auto` / `off`.
pub fn next_skill_overrides(
    current: &BTreeMap<String, AgentSkillMode>,
    name: &str,
    default_mode: AgentSkillMode,
    next_enabled: bool,
) -> BTreeMap<String, AgentSkillMode> {
    let mut next = current.clone();
    let default_enabled = default_mode != AgentSkillMode::Off;
    if next_enabled == default_enabled {
        next.remove(name);
    } else {
        next.insert(name.to_owned(), if next_enabled { AgentSkillMode::Auto } else { AgentSkillMode::Off });
    }
    next
}

/// The memory picker's resolved state, memoryModel.ts:226's
/// ResolvedSessionMemory (the picker-relevant slice: the provider's
/// auto-memory status row and the effective mode).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolvedSessionMemory {
    pub supported_modes: Vec<AutoMemoryMode>,
    pub default_auto_memory: AutoMemoryMode,
    pub auto_memory: AutoMemoryMode,
    pub auto_memory_overridden: bool,
    pub supports_session_auto_control: bool,
    /// The trigger's file count (`totalCount`).
    pub total_count: usize,
}

/// `autoMemoryControlKey`, memoryModel.ts:197: Hermes profiles share one row.
fn auto_memory_control_key(provider: &str) -> &str {
    let trimmed = provider.trim();
    if trimmed == "hermes" || trimmed.starts_with("hermes-") { "hermes" } else { trimmed }
}

/// `resolveSessionMemory`, memoryModel.ts:239 (the picker slice).
pub fn resolve_session_memory(
    catalog: &AgentMemoryCatalog,
    provider: &str,
    overrides: Option<&AgentMemoryOverrides>,
) -> ResolvedSessionMemory {
    let key = auto_memory_control_key(provider);
    let status = catalog.providers.iter().find(|p| p.provider == key);
    let supported_modes = status.map(|p| p.supported_modes.clone()).unwrap_or_default();
    let native_config_only = status.is_some_and(|p| p.native_config_only);
    let supports = !native_config_only && !supported_modes.is_empty();
    let default_auto_memory = status.map(|p| p.mode).unwrap_or(AutoMemoryMode::Inherit);
    let explicit = overrides.and_then(|o| o.auto_memory).filter(|m| supports && supported_modes.contains(m));
    let auto_memory = explicit.unwrap_or(default_auto_memory);
    ResolvedSessionMemory {
        auto_memory_overridden: explicit.is_some_and(|m| m != default_auto_memory),
        supported_modes,
        default_auto_memory,
        auto_memory,
        supports_session_auto_control: supports,
        total_count: catalog.entries.len(),
    }
}

/// `nextAutoMemoryOverride`, memoryModel.ts:295: back to default clears the
/// override.
pub fn next_auto_memory_override(default: AutoMemoryMode, next: AutoMemoryMode) -> AgentMemoryOverrides {
    AgentMemoryOverrides { auto_memory: (next != default).then_some(next) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_agent::{
        AgentMemoryEntry, AgentSkill, AgentSkillOrigin, AgentSkillSource, McpDiscoveredServer, McpTransport,
    };
    use ide_core::IpcPath;

    fn server(name: &str, scope: McpScope, enabled: bool, agents: &[&str]) -> McpServer {
        McpServer {
            id: format!("{scope:?}:{name}"),
            name: name.to_owned(),
            scope,
            transport: McpTransport::Stdio,
            enabled,
            command: Some("cmd".to_owned()),
            args: Vec::new(),
            env: Vec::new(),
            url: None,
            headers: Vec::new(),
            agents: agents.iter().map(|a| a.to_string()).collect(),
            unapproved: false,
            plugin_id: None,
            plugin_name: None,
            registry_name: None,
            registry_url: None,
        }
    }

    fn skill_state(name: &str, mode: AgentSkillMode, origin: AgentSkillOrigin) -> AgentSkillState {
        AgentSkillState {
            skill: AgentSkill {
                name: name.to_owned(),
                description: String::new(),
                hint: None,
                path: IpcPath::from("/p"),
                source: AgentSkillSource::User,
                also_in: Vec::new(),
                user_invocable: true,
                disable_model_invocation: false,
                context_fork: false,
                paths: Vec::new(),
                valid: true,
                warnings: Vec::new(),
                plugin_id: None,
                plugin_name: None,
            },
            mode,
            origin,
        }
    }

    fn overrides(pairs: &[(&str, bool)]) -> BTreeMap<String, bool> {
        pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
    }

    #[test]
    fn normalize_strips_acp_only() {
        assert_eq!(normalize_provider_id("claude-code-acp"), "claude-code");
        assert_eq!(normalize_provider_id("codex"), "codex");
    }

    #[test]
    fn mcp_resolve_layers_and_counts() {
        // mcpModel.ts:319: IDE + workspace shadowing a user server of the
        // same name + a provider-filtered row.
        let servers = vec![
            server("fs", McpScope::Workspace, true, &[]),
            server("fs", McpScope::User, true, &[]),
            server("other-agent", McpScope::User, true, &["other-agent"]),
        ];
        let resolved = resolve_session_mcp(&servers, &[], true, "claude-code", &overrides(&[("fs", false)]));
        let names: Vec<&str> = resolved.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["openidea", "fs", "other-agent"]);
        // The workspace `fs` row is overridden off; the user `fs` is shadowed.
        assert!(resolved.rows[1].overridden);
        assert!(!resolved.rows[1].enabled);
        // `other-agent` does not match claude-code: default off.
        assert!(!resolved.rows[2].enabled);
        assert_eq!(resolved.active_count, 1);
        assert_eq!(resolved.override_count, 1);

        // IDE MCP off globally: the IDE row is locked, not overridden.
        let resolved = resolve_session_mcp(&[], &[], false, "claude-code", &overrides(&[]));
        assert!(resolved.rows[0].locked);
        assert!(!resolved.rows[0].overridden);
    }

    #[test]
    fn mcp_native_cli_rows_for_the_provider() {
        let src = McpExternalSource {
            id: "claude-code".to_owned(),
            label: "Claude Code".to_owned(),
            path: IpcPath::from("~/.claude.json"),
            suggested_scope: McpScope::User,
            native_provider: Some("claude-code-acp".to_owned()),
            servers: vec![McpDiscoveredServer {
                name: "native".to_owned(),
                enabled: true,
                command: None,
                args: Vec::new(),
                url: None,
                transport: McpTransport::Stdio,
                env_keys: Vec::new(),
                header_keys: Vec::new(),
            }],
        };
        let resolved = resolve_session_mcp(&[], &[src], true, "claude-code", &overrides(&[("native", false)]));
        assert_eq!(resolved.rows.len(), 2);
        assert_eq!(resolved.rows[1].level, McpLevel::NativeCli);
        assert!(resolved.rows[1].overridden);
        assert_eq!(resolved.override_count, 1);
    }

    #[test]
    fn mcp_next_overrides_minimal() {
        // mcpModel.ts:410: back to default deletes, divergence records.
        let current = overrides(&[("fs", false)]);
        let next = next_mcp_overrides(&current, "fs", true, true);
        assert!(next.is_empty());
        let next = next_mcp_overrides(&current, "fs", true, false);
        assert_eq!(next.get("fs"), Some(&false));
    }

    #[test]
    fn skills_resolve_and_next() {
        // skillsModel.ts:85: trust locks off; the override applies elsewhere.
        let skills = vec![
            skill_state("reviewer", AgentSkillMode::Auto, AgentSkillOrigin::None),
            skill_state("locked", AgentSkillMode::Auto, AgentSkillOrigin::Trust),
            skill_state("offby", AgentSkillMode::Off, AgentSkillOrigin::None),
        ];
        let mut over: BTreeMap<String, AgentSkillMode> = BTreeMap::new();
        over.insert("offby".to_owned(), AgentSkillMode::Auto);
        let items = resolve_session_skills(&skills, &over);
        assert_eq!(items[0].mode, AgentSkillMode::Auto);
        assert!(items[1].locked);
        assert_eq!(items[1].mode, AgentSkillMode::Off);
        assert!(items[2].overridden);

        // skillsModel.ts:122: on for a default-off skill overrides to auto;
        // back to default deletes.
        let next = next_skill_overrides(&over, "offby", AgentSkillMode::Off, true);
        assert_eq!(next.get("offby"), Some(&AgentSkillMode::Auto));
        let next = next_skill_overrides(&over, "offby", AgentSkillMode::Off, false);
        assert!(!next.contains_key("offby"));
    }

    #[test]
    fn memory_resolves_and_overrides() {
        // memoryModel.ts:239: the provider row decides support; an
        // unsupported explicit mode falls back to the default.
        let mut catalog = AgentMemoryCatalog { providers: vec![], entries: vec![], workspace_trusted: true };
        catalog.providers.push(ide_agent::AgentAutoMemoryStatus {
            provider: "claude-code".to_owned(),
            label: "Claude Code".to_owned(),
            mode: AutoMemoryMode::Inherit,
            origin: ide_agent::AgentMemoryOrigin::None,
            supported_modes: vec![AutoMemoryMode::ReadWrite, AutoMemoryMode::Off],
            native_config_only: false,
            note_count: 0,
            rollout_count: 0,
            approx_tokens: 0,
            supports_reset: false,
            storage_path: None,
        });
        catalog.entries.push(AgentMemoryEntry {
            id: "workspace::agents".to_owned(),
            title: "AGENTS.md".to_owned(),
            description: String::new(),
            kind: ide_agent::AgentMemoryKind::Instruction,
            source: ide_agent::AgentMemorySource::Workspace,
            also_in: Vec::new(),
            path: IpcPath::from("/p/AGENTS.md"),
            paths: Vec::new(),
            category: None,
            approx_tokens: 10,
            line_count: 1,
            byte_len: 10,
            modified_ms: None,
            writable: false,
            valid: true,
            warnings: Vec::new(),
            plugin_id: None,
            plugin_name: None,
        });
        let resolved = resolve_session_memory(&catalog, "claude-code", None);
        assert!(resolved.supports_session_auto_control);
        assert_eq!(resolved.total_count, 1);

        let over = AgentMemoryOverrides { auto_memory: Some(AutoMemoryMode::Off) };
        let resolved = resolve_session_memory(&catalog, "claude-code", Some(&over));
        assert!(resolved.auto_memory_overridden);
        assert_eq!(resolved.auto_memory, AutoMemoryMode::Off);

        // memoryModel.ts:295: back to default clears.
        assert_eq!(
            next_auto_memory_override(AutoMemoryMode::Inherit, AutoMemoryMode::Off).auto_memory,
            Some(AutoMemoryMode::Off)
        );
        assert_eq!(next_auto_memory_override(AutoMemoryMode::Off, AutoMemoryMode::Off).auto_memory, None);
    }
}
