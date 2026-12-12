//! Custom ACP agents: save, import and remove (AgentList.tsx).

use ide_agent::{AcpImportOutcome, CustomAgentInput};
use ide_core::{IdeError, RequestId};
use ide_gpui::platform::window::WindowRegistry;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Suggests an agent-file id for a display name (`slugifyId`, model.ts:71):
/// `"My Agent!"` → `"my-agent"`.
pub fn slugify_id(name: &str) -> String {
    let lowered = name.to_lowercase();
    let mut slug = String::new();
    let mut in_run = false;
    for ch in lowered.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
            slug.push(ch);
            in_run = false;
        } else if !in_run && !slug.is_empty() {
            slug.push('-');
            in_run = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    slug
}

#[derive(Debug, PartialEq, Eq)]
pub struct ParseArgsError(pub &'static str);

/// Splits a command line into argv tokens, honouring `"…"` and `'…'` quotes
/// (`parseArgs`, AgentList.tsx:747-772). A dangling quote is an error.
pub fn parse_args(text: &str) -> Result<Vec<String>, ParseArgsError> {
    let mut out: Vec<String> = Vec::new();
    let mut current: Option<String> = None;
    let mut quote: Option<char> = None;
    for ch in text.trim().chars() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else if let Some(cur) = current.as_mut() {
                cur.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            current.get_or_insert_with(String::new);
            quote = Some(ch);
        } else if ch.is_whitespace() {
            if let Some(cur) = current.take() {
                out.push(cur);
            }
        } else {
            current.get_or_insert_with(String::new).push(ch);
        }
    }
    if quote.is_some() {
        return Err(ParseArgsError("Close the quoted argument before applying."));
    }
    if let Some(cur) = current.take() {
        out.push(cur);
    }
    Ok(out)
}

#[derive(Debug, PartialEq, Eq)]
pub struct ParseEnvError(pub String);

/// Parses `NAME=value` pairs separated by `;` or newlines (`parseEnv`,
/// AgentList.tsx:1499-1512). A bad key is an error naming the pair.
pub fn parse_env(text: &str) -> Result<BTreeMap<String, String>, ParseEnvError> {
    let mut env = BTreeMap::new();
    for raw in text.split([';', '\n']) {
        let pair = raw.trim();
        if pair.is_empty() {
            continue;
        }
        let (key, value) = match pair.find('=') {
            Some(eq) => (pair[..eq].trim(), pair[eq + 1..].trim()),
            None => ("", ""),
        };
        if !valid_env_key(key) {
            return Err(ParseEnvError(format!("Expected NAME=value: {pair}")));
        }
        env.insert(key.to_owned(), value.to_owned());
    }
    Ok(env)
}

/// `^[A-Za-z_][A-Za-z0-9_]*$` (AgentList.tsx:1505).
fn valid_env_key(key: &str) -> bool {
    let mut chars = key.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() || first == '_' => {}
        _ => return false,
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

/// `formatEnv` (AgentList.tsx:1514-1518): the draft box's `k=v; …` text.
pub fn format_env(env: &BTreeMap<String, String>) -> String {
    env.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ")
}

/// A name and the agent-file id suggested from it, until the id is edited
/// (`useNamedId`, AgentList.tsx:908-922).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct NamedId {
    pub name: String,
    pub id: String,
    id_touched: bool,
}

impl NamedId {
    pub fn new(initial_name: &str) -> Self {
        Self { name: initial_name.to_owned(), id: slugify_id(initial_name), id_touched: false }
    }

    pub fn change_name(&mut self, next: &str) {
        self.name = next.to_owned();
        if !self.id_touched {
            self.id = slugify_id(next);
        }
    }

    pub fn change_id(&mut self, next: &str) {
        self.id = next.to_owned();
        self.id_touched = true;
    }
}

/// The Add Custom Agent draft and its acp.json import state
/// (`adding`/`importing`/`notice`, AgentList.tsx:477-486 and
/// `CustomAgentModal`, :818+).
#[derive(Default)]
pub struct CustomAgentsModel {
    /// `saving` (:969).
    pub saving: bool,
    /// `importing` (:479).
    pub importing: bool,
    /// The import result or error line (`notice`, :481, :393).
    pub notice: Option<String>,
    /// The in-flight import request, for cancellation.
    pub active_request: Option<RequestId>,
}

impl CustomAgentsModel {
    /// `backend.saveCustom` (`agent_custom_save`): the trimmed draft with
    /// parsed args and env (CustomAgentInput, AgentList.tsx:818-826).
    pub fn build_input(
        draft: &NamedId,
        base: Option<&str>,
        command: &str,
        args_text: &str,
        env_text: &str,
    ) -> Result<CustomAgentInput, String> {
        let args = parse_args(args_text).map_err(|e| e.0.to_owned())?;
        let env = parse_env(env_text).map_err(|e| e.0)?;
        Ok(CustomAgentInput {
            id: draft.id.trim().to_owned(),
            name: draft.name.trim().to_owned(),
            base: base.map(str::to_owned),
            command: command.trim().to_owned(),
            args,
            env,
        })
    }

    /// The acp.json import's result line (`importAcpJson`,
    /// AgentList.tsx:374-393): what imported, what skipped and why.
    pub fn import_notice(outcomes: &[AcpImportOutcome]) -> String {
        let saved: Vec<&AcpImportOutcome> = outcomes.iter().filter(|o| o.saved).collect();
        let skipped: Vec<&AcpImportOutcome> = outcomes.iter().filter(|o| !o.saved).collect();
        let mut parts = Vec::new();
        if saved.is_empty() {
            parts.push("Imported nothing from acp.json.".to_owned());
        } else {
            let names = saved.iter().map(|o| o.name.as_str()).collect::<Vec<_>>().join(", ");
            parts.push(format!("Imported {names} from acp.json."));
        }
        if !skipped.is_empty() {
            let details = skipped.iter().map(|o| format!("{} ({})", o.name, o.reason)).collect::<Vec<_>>().join(", ");
            parts.push(format!("Skipped {details}."));
        }
        parts.join(" ")
    }

    /// `agent_custom_import` wrapped for the page: keeps the notice line.
    /// Runs on the host runtime (ops/mod.rs:160 needs a reactor there).
    pub async fn import(host: Arc<ide_host::Host>, text: String) -> Result<Vec<AcpImportOutcome>, IdeError> {
        ide_host::ops::agent::agent_custom_import(&host, WindowRegistry::MAIN, text).await
    }

    /// `agent_custom_save`.
    pub async fn save(host: Arc<ide_host::Host>, input: CustomAgentInput) -> Result<(), IdeError> {
        ide_host::ops::agent::agent_custom_save(&host, WindowRegistry::MAIN, input).await
    }

    /// `agent_custom_remove` (`backend.removeCustom`, AgentList.tsx:353-372).
    pub async fn remove(host: Arc<ide_host::Host>, id: String) -> Result<(), IdeError> {
        ide_host::ops::agent::agent_custom_remove(&host, WindowRegistry::MAIN, id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugify_matches_ts() {
        assert_eq!(slugify_id("My Agent!"), "my-agent");
        assert_eq!(slugify_id("Claude Code"), "claude-code");
        assert_eq!(slugify_id("  --A--B--  "), "a-b");
        assert_eq!(slugify_id("!!!"), "");
    }

    #[test]
    fn parse_args_plain_and_quoted() {
        assert_eq!(parse_args("a b  c").unwrap(), vec!["a", "b", "c"]);
        assert_eq!(parse_args(" run --x=\"1 2\" 'y z' ").unwrap(), vec!["run", "--x=1 2", "y z"]);
        assert_eq!(parse_args("  ").unwrap(), Vec::<String>::new());
    }

    #[test]
    fn parse_args_dangling_quote_is_error() {
        let err = parse_args("a \"b c").unwrap_err();
        assert_eq!(err.0, "Close the quoted argument before applying.");
    }

    #[test]
    fn parse_env_pairs_and_errors() {
        let env = parse_env("A=1; B=2\n C = 3 ;").unwrap();
        assert_eq!(env.get("A").map(String::as_str), Some("1"));
        assert_eq!(env.get("B").map(String::as_str), Some("2"));
        assert_eq!(env.get("C").map(String::as_str), Some("3"));
        assert_eq!(parse_env("1A=x").unwrap_err().0, "Expected NAME=value: 1A=x");
        assert_eq!(parse_env("NOEQ").unwrap_err().0, "Expected NAME=value: NOEQ");
        assert!(parse_env("").unwrap().is_empty());
    }

    #[test]
    fn format_env_round_trips() {
        let mut env = BTreeMap::new();
        env.insert("A".to_owned(), "1".to_owned());
        env.insert("B_C".to_owned(), "two words".to_owned());
        assert_eq!(format_env(&env), "A=1; B_C=two words");
    }

    #[test]
    fn named_id_follows_until_touched() {
        let mut named = NamedId::new("My Agent!");
        assert_eq!(named.id, "my-agent");
        named.change_name("Other Name");
        assert_eq!(named.id, "other-name");
        named.change_id("custom");
        named.change_name("Third");
        assert_eq!(named.id, "custom");
    }

    #[test]
    fn build_input_trims_and_parses() {
        let draft = NamedId::new("My Agent");
        let input = CustomAgentsModel::build_input(&draft, Some("claude"), " npx ", "-x \"a b\"", " K=1 ").unwrap();
        assert_eq!(input.id, "my-agent");
        assert_eq!(input.name, "My Agent");
        assert_eq!(input.command, "npx");
        assert_eq!(input.args, vec!["-x", "a b"]);
        assert_eq!(input.env.get("K").map(String::as_str), Some("1"));
    }

    #[test]
    fn build_input_surfaces_parse_errors() {
        let draft = NamedId::new("X");
        assert_eq!(
            CustomAgentsModel::build_input(&draft, None, "c", "\"oops", "").unwrap_err(),
            "Close the quoted argument before applying."
        );
        assert_eq!(
            CustomAgentsModel::build_input(&draft, None, "c", "", "bad").unwrap_err(),
            "Expected NAME=value: bad"
        );
    }

    #[test]
    fn import_notice_parts() {
        let outcomes = vec![
            AcpImportOutcome { name: "A".into(), id: "a".into(), saved: true, reason: String::new() },
            AcpImportOutcome { name: "B".into(), id: "b".into(), saved: false, reason: "no command".into() },
        ];
        assert_eq!(CustomAgentsModel::import_notice(&outcomes), "Imported A from acp.json. Skipped B (no command).");
        assert_eq!(CustomAgentsModel::import_notice(&[]), "Imported nothing from acp.json.");
    }
}
