//! Provider icons (model.ts:100 `providerIcon`): the agent brand logos of
//! the Choose Agent menu rows, embedded as SVG data like list.rs's status
//! icons (the app registers no asset source beyond the kit's). The TS icon
//! set resolves `agent-<id>` against `src/ui/openidea/agents/<id>.svg`; the
//! shell embeds the same files through `include_bytes!`.

/// ICON_ALIASES, model.ts:91: legacy and ACP-adapter ids of the same agent.
const ICON_ALIASES: &[(&str, &str)] =
    &[("claude-acp", "claude"), ("codex-acp", "codex"), ("kimi-code", "kimi"), ("opencode-v2", "opencode")];

/// The generic agents tool-window sparkle (the fallback of
/// `providerIcon`, model.ts:105: `toolwindow-agents`).
pub const AGENTS_WINDOW_SVG: &[u8] = include_bytes!("../../../../src/ui/openidea/toolwindows/agents.svg");

macro_rules! agent_icon {
    ($name:literal) => {
        include_bytes!(concat!("../../../../src/ui/openidea/agents/", $name, ".svg"))
    };
}

/// `providerIcon`, model.ts:100: the brand logo of `provider` (a copy of a
/// built-in agent shows the logo of its `base`), `None` when the id has no
/// bundled logo (custom agents fall back to the sparkle).
pub fn provider_icon(provider: &str, base: Option<&str>) -> Option<&'static [u8]> {
    if let Some(base) = base {
        return provider_icon(base, None);
    }
    let id = ICON_ALIASES
        .iter()
        .find(|(from, _)| *from == provider)
        .map(|(_, to)| *to)
        .unwrap_or(if provider.starts_with("hermes-") { "hermes" } else { provider });
    let icon: &[u8] = match id {
        "agoragentic-acp" => agent_icon!("agoragentic-acp"),
        "amp-acp" => agent_icon!("amp-acp"),
        "antigravity-acp" => agent_icon!("antigravity-acp"),
        "auggie" => agent_icon!("auggie"),
        "autohand" => agent_icon!("autohand"),
        "bob" => agent_icon!("bob"),
        "claude" => agent_icon!("claude"),
        "cline" => agent_icon!("cline"),
        "codebuddy-code" => agent_icon!("codebuddy-code"),
        "codex" => agent_icon!("codex"),
        "copilot" => agent_icon!("copilot"),
        "cortex-code" => agent_icon!("cortex-code"),
        "corust-agent" => agent_icon!("corust-agent"),
        "crow-cli" => agent_icon!("crow-cli"),
        "cursor" => agent_icon!("cursor"),
        "deepagents" => agent_icon!("deepagents"),
        "devin" => agent_icon!("devin"),
        "dimcode" => agent_icon!("dimcode"),
        "dirac" => agent_icon!("dirac"),
        "factory-droid" => agent_icon!("factory-droid"),
        "fast-agent" => agent_icon!("fast-agent"),
        "gemini" => agent_icon!("gemini"),
        "glm-acp-agent" => agent_icon!("glm-acp-agent"),
        "goose" => agent_icon!("goose"),
        "grok-build" => agent_icon!("grok-build"),
        "harn" => agent_icon!("harn"),
        "hermes" => agent_icon!("hermes"),
        "junie" => agent_icon!("junie"),
        "kilo" => agent_icon!("kilo"),
        "kimchi" => agent_icon!("kimchi"),
        "kimi" => agent_icon!("kimi"),
        "kiro" => agent_icon!("kiro"),
        "minimax-code" => agent_icon!("minimax-code"),
        "minion-code" => agent_icon!("minion-code"),
        "muse-code" => agent_icon!("muse-code"),
        "nova" => agent_icon!("nova"),
        "omp" => agent_icon!("omp"),
        "opencode" => agent_icon!("opencode"),
        "pi-acp" => agent_icon!("pi-acp"),
        "poolside" => agent_icon!("poolside"),
        "qoder" => agent_icon!("qoder"),
        "qwen" => agent_icon!("qwen"),
        "sigit" => agent_icon!("sigit"),
        "stakpak" => agent_icon!("stakpak"),
        "vibe" => agent_icon!("vibe"),
        "vtcode" => agent_icon!("vtcode"),
        _ => return None,
    };
    Some(icon)
}

/// The kit `Icon` for a menu row: the brand logo, else the generic agents
/// sparkle (`isIconName` fallback, model.ts:105).
pub fn provider_menu_icon(provider: &str, base: Option<&str>) -> gpui_kit::component::Icon {
    use gpui_kit::component::Sizable as _;
    gpui_kit::component::Icon::default()
        .data(provider_icon(provider, base).unwrap_or(AGENTS_WINDOW_SVG))
        .with_size(gpui_kit::px(14.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// agents.test.ts:93 `providerIcon` pins.
    #[test]
    fn provider_icon_matches_the_ts_pins() {
        assert!(provider_icon("devin", None).is_some());
        assert!(provider_icon("amp-acp", None).is_some());
        assert_eq!(provider_icon("my-agent", None), None);
        assert_eq!(provider_icon("my-agent", Some("claude")), provider_icon("claude", None));
        // Aliases resolve to the same logo as their agent.
        assert_eq!(provider_icon("claude-acp", None), provider_icon("claude", None));
        assert_eq!(provider_icon("opencode-v2", None), provider_icon("opencode", None));
        // Hermes profiles share the Hermes logo.
        assert_eq!(provider_icon("hermes-prod", None), provider_icon("hermes", None));
        // Every embedded icon is a real SVG (the sparkle carries a leading comment).
        assert!(provider_icon("codex", None).unwrap().windows(4).any(|w| w == b"<svg"));
        assert!(AGENTS_WINDOW_SVG.windows(4).any(|w| w == b"<svg"));
    }
}
