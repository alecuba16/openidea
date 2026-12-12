//! Composer model (wave 6b B4): the draft, `@` / `/` completion and the
//! submission gate, GPUI-free so unit tests run without GPUI. React
//! reference: composerModel.ts (FileRef :19, ComposerDraft :28,
//! messageTokens :49, completionAt :80, applyCompletion :140, mentionOf
//! :504, isMentioned :514, toPrompt :548, shellCommand :566, canSend :571,
//! recall :577, atEdgeLine :584). Image attachments (composerImages.ts)
//! are deferred to a follow-on slice; the draft's `images` stay empty.

use ide_agent::{AgentCommand, AgentCommandChoice, AgentCommandSource, AgentPrompt};

/// FileRef, composerModel.ts:19: an `@` reference or an attached file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRef {
    /// Absolute path (in the task's directory).
    pub path: String,
    /// As written after `@`; the file name when `attached`.
    pub rel: String,
    /// Sent without an `@` mention: a file from outside the project.
    pub attached: bool,
}

/// ComposerDraft, composerModel.ts:28.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerDraft {
    pub text: String,
    pub files: Vec<FileRef>,
    /// The image attachments (Composer.tsx:4): pasted or dropped images,
    /// sent with the prompt. The strip renders them (ImageStrip.tsx).
    pub images: Vec<ide_agent::AgentImage>,
}

impl ComposerDraft {
    /// emptyDraft, composerModel.ts:36.
    pub fn empty() -> Self {
        Self::default()
    }
}

/// MessageToken, composerModel.ts:42: plain runs, `@file` references and
/// `/command` skills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageToken {
    Text,
    File,
    Command,
}

impl MessageToken {
    pub fn kind(self) -> &'static str {
        match self {
            MessageToken::Text => "text",
            MessageToken::File => "file",
            MessageToken::Command => "command",
        }
    }
}

/// Punctuation that ends an `@` / `/` word, ASCII and full-width
/// (composerModel.ts:53's regex tail :55).
const END_PUNCT: &str = ",.;:!?)]}>'\"，。；：！？、）】》」』";
/// Whether `ch` separates words for `@` / `/` scanning (the \s class plus
/// full-width punctuation, composerModel.ts:53).
fn is_sep(ch: char) -> bool {
    ch.is_whitespace()
        || matches!(
            ch,
            '，' | '。'
                | '；'
                | '：'
                | '！'
                | '？'
                | '、'
                | '（'
                | '）'
                | '【'
                | '】'
                | '《'
                | '》'
                | '「'
                | '」'
                | '『'
                | '』'
                | '@'
        )
}

/// Whether `token` matches composerModel.ts:57's `/word` command shape.
fn is_command_token(token: &str) -> bool {
    let mut chars = token.chars();
    match (chars.next(), chars.next_back()) {
        (Some('/'), Some(_)) => {
            let inner: String = token[1..].to_owned();
            let mut it = inner.chars();
            matches!(it.next(), Some(c) if c.is_ascii_alphabetic())
                && it.all(|c| c.is_alphanumeric() || matches!(c, ':' | '.' | '-' | '_'))
        }
        (Some('/'), None) => false,
        _ => false,
    }
}

/// messageTokens, composerModel.ts:49. Returns the (kind, value) pairs.
pub fn message_tokens(text: &str) -> Vec<(MessageToken, String)> {
    let mut out: Vec<(MessageToken, String)> = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut last = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        // The sign must sit at the start or after a separator — the
        // (^|\s) head of composerModel.ts:53.
        let at_boundary = i == 0 || is_sep(chars[i - 1]);
        if !(at_boundary && matches!(chars[i], '@' | '/')) {
            i += 1;
            continue;
        }
        let start_char = i;
        // The word runs from the sign; only separators end it
        // (composerModel.ts:53's class — ASCII punctuation is NOT a
        // boundary, it is stripped only from the tail at :55).
        let mut end = i + 1;
        while end < chars.len() && !is_sep(chars[end]) {
            end += 1;
        }
        // The sign alone is not a word (the `+` in composerModel.ts:53).
        if end == start_char + 1 {
            i += 1;
            continue;
        }
        let mut word: String = chars[start_char..end].iter().collect();
        // Punctuation that ends it belongs to the text (composerModel.ts:55).
        while word.chars().last().is_some_and(|c| END_PUNCT.contains(c)) {
            word.pop();
            end -= 1;
        }
        if word.is_empty() || (word.starts_with('/') && !is_command_token(&word)) {
            i = end;
            continue;
        }
        if start_char > last {
            out.push((MessageToken::Text, chars[last..start_char].iter().collect()));
        }
        out.push((if word.starts_with('/') { MessageToken::Command } else { MessageToken::File }, word));
        last = end;
        i = end;
    }
    if last < chars.len() {
        out.push((MessageToken::Text, chars[last..].iter().collect()));
    }
    out
}

/// Completion, composerModel.ts:67-73.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Completion {
    /// An `@file` query: (query, from, to).
    File { query: String, from: usize, to: usize },
    /// A `/command` query: (query, from, to).
    Command { query: String, from: usize, to: usize },
    /// First (or second) argument of a leading `/command …` at `caret`
    /// (composerModel.ts:71).
    CommandArg { command: String, subcommand: Option<String>, query: String, from: usize, to: usize },
    /// A `!` shell line's word: (query, from, to, is-command-position).
    Shell { query: String, from: usize, to: usize, command: bool },
}

/// `AgentContextSource`, contributions.ts:1197: one feature's `@` menu entry
/// (`@problems`, `@terminal`, `@changes`). `id` is typed after the `@`;
/// what a pick inserts resolves at pick time, `None` when there is nothing
/// to add right now.
#[derive(Clone)]
pub struct ContextSource {
    /// Typed after `@` (contributions.ts:1199).
    pub id: &'static str,
    /// The row's title (notifications use it too, contributions.ts:1202).
    pub title: &'static str,
    /// The row's description, contributions.ts:1203.
    pub description: &'static str,
    /// How a pick resolves into the composer (contributions.ts:1206
    /// `resolve`); the shell's sources resolve synchronously from pane state.
    pub resolve: fn(&ContextSourceInputs) -> Option<AgentContext>,
}

/// The `AgentContext` a source returns, contributions.ts:1191: a fenced
/// block (its `info` names the kind) or file references.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentContext {
    /// ``` block with the `info` label, contributions.ts:1191.
    Block { info: String, text: String },
    /// `@`-mentionable file paths, contributions.ts:1192.
    Files { paths: Vec<std::path::PathBuf> },
}

/// What the shell's context sources read when they resolve. The panes own
/// their state; the pane glue fills these in at pick time.
#[derive(Default)]
pub struct ContextSourceInputs {
    /// `@problems`: the live problem rows (rel path, 1-based line,
    /// severity, first line of the message).
    pub problems: Vec<ContextProblem>,
    /// `@terminal`: the active terminal's title and recent output
    /// (session.ts:1094 `recentOutput`).
    pub terminal: Option<ContextTerminal>,
    /// `@changes`: uncommitted file paths (`vcsStatus`, agents/index.ts:124).
    pub changes: Vec<std::path::PathBuf>,
}

/// One `@problems` row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextProblem {
    pub rel_path: String,
    /// 1-based.
    pub line: u32,
    pub severity: &'static str,
    pub message: String,
    pub source: Option<String>,
}

/// `@terminal`'s recent output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextTerminal {
    /// The session's title (`terminal zsh`'s `zsh`).
    pub title: String,
    /// `recentOutput().text`, session.ts:1094.
    pub text: String,
}

impl ContextSource {
    /// `problemsReport`, problemsStore.ts:298: `rel:line:col: severity:
    /// message` rows, errors first, capped at 60 with the overflow note.
    /// `None` when there are no errors or warnings.
    pub fn report_problems(inputs: &ContextSourceInputs) -> Option<AgentContext> {
        const MAX: usize = 60;
        let mut rows: Vec<&ContextProblem> =
            inputs.problems.iter().filter(|p| p.severity == "error" || p.severity == "warning").collect();
        if rows.is_empty() {
            return None;
        }
        rows.sort_by_key(|p| p.severity != "error");
        let mut shown: Vec<String> = rows.iter().take(MAX).map(|p| p.report_line()).collect();
        if rows.len() > MAX {
            shown.push(format!("… {} more", rows.len() - MAX));
        }
        Some(AgentContext::Block { info: "problems".to_owned(), text: shown.join("\n") })
    }

    /// terminal/index.ts:134: the active session's recent output, or `None`
    /// when there is no text (no session, empty scrollback).
    pub fn report_terminal(inputs: &ContextSourceInputs) -> Option<AgentContext> {
        let terminal = inputs.terminal.as_ref()?;
        if terminal.text.is_empty() {
            return None;
        }
        Some(AgentContext::Block {
            info: format!("terminal {}", terminal.title).trim().to_owned(),
            text: terminal.text.clone(),
        })
    }

    /// agents/index.ts:119: the changed file paths, or `None` when the
    /// working copy is clean.
    pub fn report_changes(inputs: &ContextSourceInputs) -> Option<AgentContext> {
        (!inputs.changes.is_empty()).then(|| AgentContext::Files { paths: inputs.changes.clone() })
    }
}

impl ContextProblem {
    /// problemsStore.ts:306's `${rel}:${line}:${col}: ${severity}: ${message}`
    /// (col stays 1 like the TS range start).
    fn report_line(&self) -> String {
        let source = self.source.as_deref().map(|s| format!(" ({s})")).unwrap_or_default();
        let message = self.message.lines().next().unwrap_or("");
        format!("{}:{}:1: {}: {}{}", self.rel_path, self.line, self.severity, message, source)
    }
}

/// The `@` menu's Context sources, getAgentContextSources
/// (contributions.ts:1217). Registry order: problems (code-insight),
/// terminal, changes (agents/index.ts:119-126).
pub fn context_sources() -> Vec<ContextSource> {
    vec![
        ContextSource {
            id: "problems",
            title: "Problems",
            description: "The project's errors and warnings",
            resolve: ContextSource::report_problems,
        },
        ContextSource {
            id: "terminal",
            title: "Terminal",
            description: "The active terminal's recent output",
            resolve: ContextSource::report_terminal,
        },
        ContextSource {
            id: "changes",
            title: "Changes",
            description: "Files with uncommitted changes",
            resolve: ContextSource::report_changes,
        },
    ]
}

/// Composer.tsx:717: the `@` query's sources, a prefix match on the id.
pub fn match_context_sources(sources: &[ContextSource], query: &str) -> Vec<ContextSource> {
    if query.is_empty() {
        return Vec::new();
    }
    let q = query.to_lowercase();
    sources.iter().filter(|s| s.id.starts_with(&q)).cloned().collect()
}

/// matchCommands, composerModel.ts:167: prefix matches first (a plugin's
/// "plugin:name" also by its name), then substrings, then names holding
/// its letters in order; skills after plain commands within a rank.
pub fn match_commands(commands: &[AgentCommand], query: &str) -> Vec<AgentCommand> {
    let q = query.to_lowercase();
    let rank = |name: &str| -> i8 {
        let n = name.to_lowercase();
        if n.starts_with(&q) || n.rsplit(':').next().is_some_and(|tail| tail.starts_with(&q)) {
            return 0;
        }
        if n.contains(&q) {
            return 1;
        }
        let mut i = 0;
        for ch in n.chars() {
            if i < q.len() && ch == q.chars().nth(i).unwrap_or('\0') {
                i += 1;
            }
        }
        if !q.is_empty() && i >= q.len() { 2 } else { -1 }
    };
    let mut ranked: Vec<(usize, i8, &AgentCommand)> = commands
        .iter()
        .enumerate()
        .filter_map(|(i, command)| {
            let r = rank(&command.name);
            (r >= 0).then_some((i, r, command))
        })
        .collect();
    ranked.sort_by_key(|(i, r, command)| (std::cmp::Reverse(command.source != AgentCommandSource::Skill), *r, *i));
    ranked.into_iter().map(|(_, _, c)| c.clone()).collect()
}

/// `fenced`, composerModel.ts:514: `text` as a ``` block on its own lines,
/// fenced longer than any run of backticks in it.
pub fn fenced(text: &str, info: &str) -> String {
    let mut run = 0usize;
    let mut max_run = 1usize;
    for ch in text.chars() {
        if ch == '`' {
            run += 1;
            max_run = max_run.max(run);
        } else {
            run = 0;
        }
    }
    let fence = "`".repeat(max_run + 1);
    let trimmed = text.trim_end_matches(['\r', '\n']).trim_end();
    format!("{fence}{info}\n{trimmed}\n{fence}")
}

/// completionAt, composerModel.ts:80: the `@file` or `/command` being typed
/// at `caret` (UTF-16 offsets, the IPC coordinate rule), or in a `!` line
/// the word at the caret.
pub fn completion_at(text: &str, caret: usize) -> Option<Completion> {
    let before = utf16_slice(text, 0, caret);
    if text.starts_with('!') && caret > 0 {
        if before.contains('\n') {
            return None;
        }
        let query: String = before[1..]
            .chars()
            .rev()
            .take_while(|c| !c.is_whitespace())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let from = caret - query.chars().map(char::len_utf16).sum::<usize>();
        // command: the word is the first on the line (composerModel.ts:86).
        let command = utf16_slice(before.as_str(), 1, from).trim().is_empty();
        return Some(Completion::Shell { query, from, to: caret, command });
    }
    // The `(^|\s)([@/])([^\s@]*)$` tail (composerModel.ts:88).
    let tail_start = before.rfind(|c: char| c.is_whitespace()).map(|p| p + 1).unwrap_or(0);
    if let (Some(sign), true) =
        (before[tail_start..].chars().next(), matches!(before[tail_start..].chars().next(), Some('@') | Some('/')))
    {
        let query = &before[tail_start + 1..];
        if !query.contains('@') && !query.contains(' ') {
            let from = caret - query.chars().map(char::len_utf16).sum::<usize>() - 1;
            return Some(match sign {
                '/' => Completion::Command { query: query.to_owned(), from, to: caret },
                _ => Completion::File { query: query.to_owned(), from, to: caret },
            });
        }
    }
    // Argument positions only on a single-line draft
    // (composerModel.ts:96's `before.includes("\n")` gate).
    if before.contains('\n') {
        return None;
    }
    // `/command <arg>` at `caret` (composerModel.ts:103-108).
    if let Some((command, query)) = first_command_arg(&before) {
        let from = caret - utf16_len(&query);
        return Some(Completion::CommandArg { command, subcommand: None, query, from, to: caret });
    }
    // `/command <sub> <arg>` at `caret` (composerModel.ts:109-114).
    if let Some((command, subcommand, query)) = second_command_arg(&before) {
        let from = caret - utf16_len(&query);
        return Some(Completion::CommandArg { command, subcommand: Some(subcommand), query, from, to: caret });
    }
    None
}

/// The `^\s*/([A-Za-z][\w:.-]*)\s+([^\s]*)$` head (composerModel.ts:101):
/// the command plus the first-argument word being typed at the caret.
fn first_command_arg(before: &str) -> Option<(String, String)> {
    let trimmed = before.trim_start();
    let rest = trimmed.strip_prefix('/')?;
    let (name, tail) = rest.split_once(char::is_whitespace)?;
    if !is_command_token(&format!("/{name}")) {
        return None;
    }
    let query = tail.trim_start();
    if query.contains(char::is_whitespace) {
        return None;
    }
    Some((name.to_owned(), query.to_owned()))
}

/// The `^\s*/([A-Za-z][\w:.-]*)\s+([^\s]+)\s+([^\s]*)$` shape
/// (composerModel.ts:108): command, completed subcommand, second-argument
/// word at the caret (empty when the caret trails a space).
fn second_command_arg(before: &str) -> Option<(String, String, String)> {
    let trimmed = before.trim_start();
    let rest = trimmed.strip_prefix('/')?;
    let (name, tail) = rest.split_once(char::is_whitespace)?;
    if !is_command_token(&format!("/{name}")) {
        return None;
    }
    let (sub, tail2) = tail.trim_start().split_once(char::is_whitespace)?;
    if sub.is_empty() {
        return None;
    }
    let query = tail2.trim_start();
    if query.contains(char::is_whitespace) {
        return None;
    }
    Some((name.to_owned(), sub.to_owned(), query.to_owned()))
}

/// LITERAL_CHOICE, composerModel.ts:172: a literal subcommand head.
fn is_literal_choice(head: &str) -> bool {
    let mut chars = head.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
}

/// commandChoices, composerModel.ts:179: fixed first-argument choices for
/// `command` — structured `choices` reported by the agent, or literal
/// pipe-separated options parsed from a leading `[a|b|c]` / `(a|b|c)`
/// hint (skipping `<placeholder>` tokens and prose).
pub fn command_choices(command: &AgentCommand) -> Vec<AgentCommandChoice> {
    if !command.choices.is_empty() {
        return command.choices.clone();
    }
    let Some(hint) = command.hint.as_deref().map(str::trim).filter(|h| !h.is_empty()) else {
        return Vec::new();
    };
    let Some(rest) = hint.strip_prefix('[').or_else(|| hint.strip_prefix('(')) else {
        return Vec::new();
    };
    // The capture runs to the first bracket/paren char, which must be a
    // closer (`^[\\[(]([^\\]()]*)[\\])]` — no `$`, trailing prose is fine).
    let Some(end) = rest.find(['[', ']', '(', ')']) else {
        return Vec::new();
    };
    if !matches!(rest.as_bytes()[end], b']' | b')') {
        return Vec::new();
    }
    let inner = &rest[..end];
    if !inner.contains('|') {
        return Vec::new();
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for raw in inner.split('|') {
        let mut parts = raw.split_whitespace();
        let Some(head) = parts.next() else { continue };
        // Allow a literal subcommand followed by flags/placeholders
        // (`collect --run`, `advance <commit>`), skip multi-word prose
        // (`pull request`).
        if !is_literal_choice(head) {
            continue;
        }
        if let Some(next) = parts.next()
            && !next.starts_with(['-', '<', '['])
        {
            continue;
        }
        let key = head.to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        out.push(AgentCommandChoice { name: head.to_owned(), description: String::new() });
    }
    out
}

/// matchCommandChoices, composerModel.ts:204: prefix, then part
/// ([-_:]-split), then substring (2+ chars), stable within rank.
pub fn match_command_choices(choices: &[AgentCommandChoice], query: &str) -> Vec<AgentCommandChoice> {
    if query.is_empty() {
        return choices.to_vec();
    }
    let q = query.to_lowercase();
    let rank = |name: &str| -> i8 {
        let n = name.to_lowercase();
        if n.starts_with(&q) {
            0
        } else if n.split(['-', '_', ':']).any(|part| part.starts_with(&q)) {
            1
        } else if q.len() >= 2 && n.contains(&q) {
            2
        } else {
            -1
        }
    };
    let mut ranked: Vec<(usize, i8, &AgentCommandChoice)> = choices
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let r = rank(&c.name);
            (r >= 0).then_some((i, r, c))
        })
        .collect();
    ranked.sort_by_key(|(i, r, _)| (*r, *i));
    ranked.into_iter().map(|(_, _, c)| c.clone()).collect()
}

/// findCommand, composerModel.ts:221: non-skill commands first.
fn find_command<'a>(commands: &'a [AgentCommand], name: &str) -> Option<&'a AgentCommand> {
    let lower = name.to_lowercase();
    commands
        .iter()
        .find(|c| c.source != AgentCommandSource::Skill && c.name.to_lowercase() == lower)
        .or_else(|| commands.iter().find(|c| c.name.to_lowercase() == lower))
}

/// commandArgSuggestions, composerModel.ts:234: suggestions for the first
/// or second argument of a leading `/command …`. First-arg suggestions come
/// from `commandChoices`; second-arg suggestions complete active skills for
/// `/skills info <skill>` and `/skills remove <skill>` when supported.
pub fn command_arg_suggestions(
    commands: &[AgentCommand],
    command_name: &str,
    subcommand: Option<&str>,
    query: &str,
) -> Vec<AgentCommandChoice> {
    let Some(cmd) = find_command(commands, command_name) else {
        return Vec::new();
    };
    let choices = command_choices(cmd);
    let Some(sub) = subcommand else {
        return match_command_choices(&choices, query);
    };
    let sub = sub.to_lowercase();
    if !choices.iter().any(|c| c.name.to_lowercase() == sub) {
        return Vec::new();
    }
    if cmd.name.to_lowercase() == "skills" && (sub == "info" || sub == "remove") {
        let mut seen = std::collections::BTreeSet::new();
        let mut skills: Vec<AgentCommandChoice> = Vec::new();
        for c in commands {
            if c.source != AgentCommandSource::Skill {
                continue;
            }
            let name = c.name.trim_start_matches('$').to_owned();
            let key = name.to_lowercase();
            if name.is_empty() || !seen.insert(key) {
                continue;
            }
            skills.push(AgentCommandChoice { name, description: c.description.clone() });
        }
        return match_command_choices(&skills, query);
    }
    Vec::new()
}

/// commandArgHintAt, composerModel.ts:263: the inline argument hint shown
/// after a leading `/command ` when the caret sits at the end.
pub fn command_arg_hint_at(text: &str, caret: usize, commands: &[AgentCommand]) -> Option<String> {
    if caret != utf16_len(text) || text.contains('\n') {
        return None;
    }
    let trimmed = text.trim_start();
    let rest = trimmed.strip_prefix('/')?;
    let (name, tail) = rest.split_once(char::is_whitespace)?;
    if !is_command_token(&format!("/{name}")) || !tail.trim().is_empty() {
        return None;
    }
    let hint = find_command(commands, name)?.hint.as_deref()?.trim();
    (!hint.is_empty()).then(|| hint.to_owned())
}

/// applyCompletion, composerModel.ts:140: replaces the completion with
/// `insert` plus a space. Returns the new text and the caret after it.
pub fn apply_completion(text: &str, completion: &Completion, insert: &str) -> (String, usize) {
    let (from, to) = completion.range();
    let after = utf16_slice(text, to, usize::MAX);
    let head = utf16_slice(text, 0, from);
    let glue = if after.starts_with(' ') { "" } else { " " };
    let next = format!("{head}{insert}{glue}{after}");
    let caret = from + utf16_len(insert) + 1;
    (next, caret)
}

impl Completion {
    /// The (from, to) UTF-16 span the completion replaces.
    pub fn range(&self) -> (usize, usize) {
        match self {
            Completion::File { from, to, .. }
            | Completion::Command { from, to, .. }
            | Completion::CommandArg { from, to, .. }
            | Completion::Shell { from, to, .. } => (*from, *to),
        }
    }
}

/// shellHistoryMatches, composerModel.ts:128: earlier `!` commands (newest
/// first, without the `!`) that extend `query`, each once.
pub fn shell_history_matches(history: &[String], query: &str, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in history {
        if !line.starts_with('!') || line.contains('\n') {
            continue;
        }
        let command = line[1..].trim().to_owned();
        if command.is_empty() || command == query.trim() {
            continue;
        }
        if command.starts_with(query) && !out.contains(&command) {
            out.push(command);
        }
        if out.len() >= max {
            break;
        }
    }
    out
}

/// isPathQuery, composerModel.ts:272: a typed-out path rather than a
/// project file search.
pub fn is_path_query(query: &str) -> bool {
    query.starts_with("../") || query == ".." || query.starts_with("./") || query == "." || query.starts_with('/')
}

/// Mention, composerModel.ts:366: an `@` reference, optionally with a
/// 1-based line range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mention {
    pub rel: String,
    pub dir: bool,
    pub lines: Option<(u32, u32)>,
}

/// parseMention, composerModel.ts:375: `@src/a.rs:10-20` → its path and
/// lines; `None` for an empty `@`.
pub fn parse_mention(token: &str) -> Option<Mention> {
    let rest = token.strip_prefix('@')?;
    // The path runs to the first `:` starting a line suffix.
    let (rel, lines) = match rest.find(':') {
        Some(colon) => {
            let tail = &rest[colon + 1..];
            match parse_line_range(tail) {
                Some(lines) => (&rest[..colon], Some(lines)),
                None => (rest, None),
            }
        }
        None => (rest, None),
    };
    if rel.is_empty() {
        return None;
    }
    Some(Mention { rel: rel.to_owned(), dir: rel.ends_with('/'), lines })
}

/// "10" or "10-20", composerModel.ts:376.
fn parse_line_range(tail: &str) -> Option<(u32, u32)> {
    let (from, to) = match tail.split_once('-') {
        Some((a, b)) => {
            let from = a.parse().ok()?;
            let to = b.parse().ok()?;
            (from, to)
        }
        None => {
            let from = tail.parse().ok()?;
            (from, from)
        }
    };
    Some((from, to))
}

/// linesLabel, composerModel.ts:385: "10" or "10–20".
pub fn lines_label(lines: (u32, u32)) -> String {
    if lines.0 == lines.1 { lines.0.to_string() } else { format!("{}–{}", lines.0, lines.1) }
}

/// mentionOf, composerModel.ts:504: `@rel` with a line range suffix.
pub fn mention_of(rel: &str, lines: Option<(u32, u32)>) -> String {
    match lines {
        None => format!("@{rel}"),
        Some((from, to)) if from == to => format!("@{rel}:{from}"),
        Some((from, to)) => format!("@{rel}:{from}-{to}"),
    }
}

/// isMentioned, composerModel.ts:514: whether `text` still holds the
/// `@rel` mention, with or without a line range.
pub fn is_mentioned(text: &str, rel: &str) -> bool {
    let mut from = 0usize;
    let needle = format!("@{rel}");
    while let Some(pos) = text[from..].find(&needle) {
        let at = from + pos;
        let after = &text[at + needle.len()..];
        let first = after.chars().next();
        let ends_word = matches!(first, None | Some(':'))
            || first.is_none()
            || !matches!(first, Some(c) if c.is_alphanumeric() || matches!(c, '.' | '/' | '-' | '_'));
        if after.starts_with(':') || ends_word {
            return true;
        }
        from = at + 1;
    }
    false
}

fn escape_regex(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if matches!(ch, '.' | '*' | '+' | '?' | '^' | '$' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '\\') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// hasMention, composerModel.ts:510: whether `text` holds exactly
/// `mention` (as made by [`mention_of`]).
pub fn has_mention(text: &str, mention: &str) -> bool {
    let needle = format!("(?:^|\\s){}(?=\\s|$)", escape_regex(mention));
    regex_lite_search(&needle, text).is_some()
}

/// A tiny anchored helper for the one pattern [`has_mention`] needs:
/// finds `mention` preceded by start/whitespace and followed by
/// end/whitespace.
fn regex_lite_search(pattern: &str, text: &str) -> Option<usize> {
    // The pattern is always ours; extract the literal between the groups.
    let literal = pattern.trim_start_matches("(?:^|\\s)").trim_end_matches("(?=\\s|$)");
    let literal = unescape_regex(literal);
    let mut from = 0usize;
    while let Some(pos) = text[from..].find(&literal) {
        let at = from + pos;
        let before_ok = at == 0 || text[..at].chars().last().is_some_and(|c| c.is_whitespace());
        let after = &text[at + literal.len()..];
        let after_ok = after.is_empty() || after.starts_with(char::is_whitespace);
        if before_ok && after_ok {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

fn unescape_regex(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\'
            && let Some(next) = chars.next()
        {
            out.push(next);
        } else {
            out.push(ch);
        }
    }
    out
}

/// toPrompt, composerModel.ts:548: the prompt to send — attached files and
/// files still mentioned in the text, each once. Images are the deferred
/// slice (always empty here).
pub fn to_prompt(draft: &ComposerDraft) -> AgentPrompt {
    let mut seen: Vec<&str> = Vec::new();
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    for file in &draft.files {
        if seen.contains(&file.path.as_str()) || !(file.attached || is_mentioned(&draft.text, &file.rel)) {
            continue;
        }
        seen.push(file.path.as_str());
        files.push(std::path::PathBuf::from(&file.path));
    }
    AgentPrompt {
        target_provider: None,
        target_config: Vec::new(),
        text: draft.text.trim().to_owned(),
        files: files.into_iter().map(ide_core::IpcPath).collect(),
        images: draft.images.clone(),
    }
}

/// shellCommand, composerModel.ts:566: the command of a message starting
/// with `!`, run in the task's folder instead of going to the agent.
pub fn shell_command(draft: &ComposerDraft) -> Option<String> {
    if !draft.text.starts_with('!') || draft.files.iter().any(|f| f.attached) {
        return None;
    }
    let command = draft.text[1..].trim().to_owned();
    if command.is_empty() { None } else { Some(command) }
}

/// canSend, composerModel.ts:571.
pub fn can_send(draft: &ComposerDraft) -> bool {
    !draft.text.trim().is_empty() || draft.files.iter().any(|f| f.attached) || !draft.images.is_empty()
}

/// recall, composerModel.ts:577: ↑ / ↓ through sent messages (newest
/// first); −1 is the unsent draft. `None` lets the key move the caret.
pub fn recall(history_len: usize, index: i32, up: bool) -> Option<i32> {
    let next = index + if up { 1 } else { -1 };
    if next < -1 || (next >= 0 && next as usize >= history_len) { None } else { Some(next) }
}

/// atEdgeLine, composerModel.ts:584: whether ↑ / ↓ recalls history — the
/// caret is on the first / last line.
pub fn at_edge_line(text: &str, caret: usize, up: bool) -> bool {
    if up { !utf16_slice(text, 0, caret).contains('\n') } else { !utf16_slice(text, caret, usize::MAX).contains('\n') }
}

fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// The byte offset of a UTF-16 offset in `text` (the kit's inputs take byte
/// ranges; the composer model speaks UTF-16, composerModel.ts:80).
pub fn utf16_to_byte(text: &str, offset: usize) -> usize {
    let mut units = 0usize;
    for (idx, ch) in text.char_indices() {
        if units >= offset {
            return idx;
        }
        units += ch.len_utf16();
    }
    text.len()
}

fn utf16_slice(text: &str, from: usize, to: usize) -> String {
    let mut start = 0usize;
    let mut end = 0usize;
    let mut out = String::new();
    for ch in text.chars() {
        let len = ch.len_utf16();
        if (start >= from && start + len <= to) || (start < from && start + len > from && to == usize::MAX) {
            out.push(ch);
        }
        start += len;
        if start > to && to != usize::MAX {
            break;
        }
        end = start;
    }
    let _ = end;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(text: &str, files: Vec<FileRef>) -> ComposerDraft {
        ComposerDraft { text: text.to_owned(), files, ..Default::default() }
    }

    #[test]
    fn message_tokens_splits_files_commands_and_text() {
        let tokens = message_tokens("see @src/a.rs, then /review now");
        let kinds: Vec<&str> = tokens.iter().map(|(k, _)| k.kind()).collect();
        assert_eq!(kinds, vec!["text", "file", "text", "command", "text"]);
        assert_eq!(tokens[1].1, "@src/a.rs");
        assert_eq!(tokens[3].1, "/review");
    }

    #[test]
    fn message_tokens_leading_words_and_full_width_punctuation() {
        let tokens = message_tokens("/plan @a.rs");
        let kinds: Vec<&str> = tokens.iter().map(|(k, _)| k.kind()).collect();
        assert_eq!(kinds, vec!["command", "text", "file"]);
        // Full-width punctuation ends the word (composerModel.ts:53);
        // the sign still needs a real (^|\s) boundary before it.
        let tokens = message_tokens("see @a.rs，然后");
        assert_eq!(tokens[1].1, "@a.rs");
        assert_eq!(tokens[2].1, "，然后");
    }

    #[test]
    fn message_tokens_non_commands_stay_text() {
        let tokens = message_tokens("/3 is not a command");
        let kinds: Vec<&str> = tokens.iter().map(|(k, _)| k.kind()).collect();
        assert_eq!(kinds[0], "text");
    }

    #[test]
    fn completion_at_file_and_command() {
        let c = completion_at("see @src/ma", 11).unwrap();
        assert_eq!(c, Completion::File { query: "src/ma".to_owned(), from: 4, to: 11 });
        let c = completion_at("/re", 3).unwrap();
        assert_eq!(c, Completion::Command { query: "re".to_owned(), from: 0, to: 3 });
        assert!(completion_at("plain text", 11).is_none());
    }

    #[test]
    fn completion_at_command_arg_positions() {
        // composerModel.ts:103: first argument of a leading `/command`.
        let c = completion_at("/skills li", 10).unwrap();
        assert_eq!(
            c,
            Completion::CommandArg {
                command: "skills".to_owned(),
                subcommand: None,
                query: "li".to_owned(),
                from: 8,
                to: 10,
            }
        );
        // After the separating space the query is empty (regex `[^\s]*`).
        let c = completion_at("/skills ", 8).unwrap();
        assert_eq!(
            c,
            Completion::CommandArg {
                command: "skills".to_owned(),
                subcommand: None,
                query: String::new(),
                from: 8,
                to: 8,
            }
        );
        // composerModel.ts:109: second argument after a subcommand.
        let c = completion_at("/skills info rev", 16).unwrap();
        assert_eq!(
            c,
            Completion::CommandArg {
                command: "skills".to_owned(),
                subcommand: Some("info".to_owned()),
                query: "rev".to_owned(),
                from: 13,
                to: 16,
            }
        );
        // Not a command shape: plain words stay null (no [@/] word, and
        // `run\s` without a leading `/` fails the `^\s*/` head).
        assert!(completion_at("run rev", 7).is_none());
        // Multi-line text never reaches the arg positions
        // (composerModel.ts:96).
        assert!(completion_at("/skills\nli", 10).is_none());
    }

    #[test]
    fn command_choices_prefer_structured_then_hint_literals() {
        // Structured choices win (composerModel.ts:180).
        let cmd = AgentCommand {
            name: "skills".to_owned(),
            description: String::new(),
            hint: Some("[list|info|remove] <skill>".to_owned()),
            source: AgentCommandSource::Command,
            choices: vec![AgentCommandChoice { name: "list".to_owned(), description: "d".to_owned() }],
        };
        assert_eq!(command_choices(&cmd).len(), 1);
        assert_eq!(command_choices(&cmd)[0].name, "list");
        // Hint pipe group: literals only, prose and placeholders skipped
        // (composerModel.ts:183-198).
        let cmd = AgentCommand {
            name: "collect".to_owned(),
            description: String::new(),
            hint: Some("[advance <commit>|collect --run|pull request|List]".to_owned()),
            source: AgentCommandSource::Command,
            choices: Vec::new(),
        };
        let heads = command_choices(&cmd);
        let names: Vec<&str> = heads.iter().map(|c| c.name.as_str()).collect();
        // `advance <commit>` and `collect --run` keep their head, prose
        // `pull request` skipped, `List` fails the lowercase literal test.
        assert_eq!(names, vec!["advance", "collect"]);
        // No hint, no choices.
        let cmd = AgentCommand {
            name: "x".to_owned(),
            description: String::new(),
            hint: None,
            source: AgentCommandSource::Command,
            choices: Vec::new(),
        };
        assert!(command_choices(&cmd).is_empty());
    }

    #[test]
    fn match_command_choices_ranks_prefix_part_substring() {
        // composerModel.ts:204-219.
        let choices = ["list", "listen", "all-lists", "Detail"]
            .iter()
            .map(|n| AgentCommandChoice { name: (*n).to_owned(), description: String::new() })
            .collect::<Vec<_>>();
        let names = |q: &str| match_command_choices(&choices, q).iter().map(|c| c.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(""), vec!["list", "listen", "all-lists", "Detail"]);
        // `li`: prefix hits list/listen (rank 0), and `lists` — a part of
        // `all-lists` — starts with it (rank 1, composerModel.ts:209).
        assert_eq!(names("li"), vec!["list", "listen", "all-lists"]);
        assert_eq!(names("lis"), vec!["list", "listen", "all-lists"]);
        // Prefix on both `list` and `listen`; `all-lists` ranks 1 via its
        // `lists` part.
        assert_eq!(names("list"), vec!["list", "listen", "all-lists"]);
        // Substring needs 2+ chars.
        assert!(names("l").iter().all(|n| n != "Detail"));
        assert_eq!(names("ai"), vec!["Detail"]);
        assert!(names("zz").is_empty());
    }

    #[test]
    fn command_arg_suggestions_first_and_second_arg() {
        let mut skills = AgentCommand {
            name: "skills".to_owned(),
            description: String::new(),
            hint: Some("[list|info|remove] <skill>".to_owned()),
            source: AgentCommandSource::Command,
            choices: Vec::new(),
        };
        // (hint literals are the first-arg choices here)
        let _ = &mut skills;
        let skill_commands = [
            AgentCommand {
                name: "$reviewer".to_owned(),
                description: "reviews code".to_owned(),
                hint: None,
                source: AgentCommandSource::Skill,
                choices: Vec::new(),
            },
            AgentCommand {
                name: "reviewer".to_owned(),
                description: "dup".to_owned(),
                hint: None,
                source: AgentCommandSource::Skill,
                choices: Vec::new(),
            },
        ];
        let commands = [
            skills.clone(),
            AgentCommand {
                name: "plain".to_owned(),
                description: String::new(),
                hint: None,
                source: AgentCommandSource::Command,
                choices: Vec::new(),
            },
            skill_commands[0].clone(),
            skill_commands[1].clone(),
        ];
        // Unknown command: nothing (composerModel.ts:240).
        assert!(command_arg_suggestions(&commands, "nope", None, "").is_empty());
        // First arg: hint literals matched against the query.
        let out = command_arg_suggestions(&commands, "skills", None, "li");
        assert_eq!(out.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), vec!["list"]);
        // Second arg needs a valid subcommand (composerModel.ts:246).
        assert!(command_arg_suggestions(&commands, "skills", Some("bogus"), "").is_empty());
        // `/skills info <skill>` completes skills, `$` stripped, dupes once
        // (composerModel.ts:247-256).
        let out = command_arg_suggestions(&commands, "skills", Some("info"), "rev");
        assert_eq!(out.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), vec!["reviewer"]);
        assert_eq!(out[0].description, "reviews code");
        // Non-skills subcommand with a valid sub: no second-arg choices.
        let mut plain = commands[1].clone();
        plain.hint = Some("[list|info]".to_owned());
        let cmds2 = [plain.clone(), commands[0].clone()];
        assert!(command_arg_suggestions(&cmds2, "plain", Some("list"), "").is_empty());
    }

    #[test]
    fn command_arg_hint_shows_after_trailing_space() {
        // composerModel.ts:263-268.
        let commands = [AgentCommand {
            name: "issue".to_owned(),
            description: String::new(),
            hint: Some("  <number> the issue to fix  ".to_owned()),
            source: AgentCommandSource::Command,
            choices: Vec::new(),
        }];
        let text = "/issue ";
        assert_eq!(command_arg_hint_at(text, 7, &commands).as_deref(), Some("<number> the issue to fix"));
        // Not at the end, or with an argument already typed: no hint.
        assert_eq!(command_arg_hint_at(text, 3, &commands), None);
        assert_eq!(command_arg_hint_at("/issue 12", 9, &commands), None);
        // Unknown command or empty hint: null.
        assert_eq!(command_arg_hint_at("/nope ", 6, &commands), None);
        let mut bare = commands.clone();
        bare[0].hint = None;
        assert_eq!(command_arg_hint_at(text, 7, &bare), None);
    }

    #[test]
    fn completion_at_shell_line() {
        let c = completion_at("!git che", 8).unwrap();
        match c {
            Completion::Shell { query, from, to, command } => {
                // "che" is the line's second word: not command position
                // (composerShell.test.ts:112's "!cat src/ma" shape).
                assert_eq!((query.as_str(), from, to, command), ("che", 5, 8, false));
            }
            other => panic!("{other:?}"),
        }
        let c = completion_at("!git status --", 14).unwrap();
        match c {
            Completion::Shell { command, .. } => assert!(!command),
            other => panic!("{other:?}"),
        }
        assert!(completion_at("!\nls", 5).is_none());
    }

    #[test]
    fn apply_completion_glues_a_space() {
        let c = completion_at("see @src/ma", 11).unwrap();
        let (text, caret) = apply_completion("see @src/ma", &c, "@src/main.rs");
        assert_eq!(text, "see @src/main.rs ");
        assert_eq!(caret, utf16_len(&text));
        let c =
            completion_at("see @src/ma ", 11).unwrap_or(Completion::File { query: String::new(), from: 11, to: 11 });
        let (text, _) = apply_completion("see @src/ma ", &c, "@src/main.rs");
        assert_eq!(text, "see @src/main.rs ");
    }

    #[test]
    fn shell_history_matches_prefix_once_newest_first() {
        let history = vec!["!ls -la".to_owned(), "!git status".to_owned(), "!ls -la".to_owned(), "plain".to_owned()];
        let matches = shell_history_matches(&history, "ls", 5);
        assert_eq!(matches, vec!["ls -la".to_owned()]);
    }

    #[test]
    fn is_path_query_typed_paths() {
        assert!(is_path_query("../x"));
        assert!(is_path_query(".."));
        assert!(is_path_query("./x"));
        assert!(is_path_query("/abs"));
        assert!(!is_path_query("main.rs"));
    }

    #[test]
    fn parse_mention_and_line_range() {
        let m = parse_mention("@src/a.rs:10-20").unwrap();
        assert_eq!(m.rel, "src/a.rs");
        assert_eq!(m.lines, Some((10, 20)));
        assert_eq!(parse_mention("@src/a.rs:7").unwrap().lines, Some((7, 7)));
        let m = parse_mention("@src/").unwrap();
        assert!(m.dir);
        assert!(parse_mention("@").is_none());
        assert_eq!(lines_label((7, 7)), "7");
        assert_eq!(lines_label((10, 20)), "10–20");
    }

    #[test]
    fn mention_of_and_is_mentioned() {
        assert_eq!(mention_of("src/a.rs", None), "@src/a.rs");
        assert_eq!(mention_of("src/a.rs", Some((10, 10))), "@src/a.rs:10");
        assert_eq!(mention_of("src/a.rs", Some((10, 20))), "@src/a.rs:10-20");
        assert!(is_mentioned("see @src/a.rs now", "src/a.rs"));
        assert!(is_mentioned("see @src/a.rs:10", "src/a.rs"));
        assert!(!is_mentioned("see @src/a.rs2", "src/a.rs"));
        assert!(has_mention("see @src/a.rs:10", &mention_of("src/a.rs", Some((10, 10)))));
        assert!(!has_mention("see @src/a.rs:20", &mention_of("src/a.rs", Some((10, 10)))));
    }

    #[test]
    fn to_prompt_dedupes_and_keeps_mentioned_files() {
        let draft = draft(
            "look at @src/a.rs",
            vec![
                FileRef { path: "/p/src/a.rs".to_owned(), rel: "src/a.rs".to_owned(), attached: false },
                FileRef { path: "/p/src/a.rs".to_owned(), rel: "src/a.rs".to_owned(), attached: false },
                FileRef { path: "/p/notes.md".to_owned(), rel: "notes.md".to_owned(), attached: true },
                FileRef { path: "/p/gone.rs".to_owned(), rel: "gone.rs".to_owned(), attached: false },
            ],
        );
        let prompt = to_prompt(&draft);
        assert_eq!(prompt.text, "look at @src/a.rs");
        let files: Vec<String> = prompt.files.iter().map(|p| p.0.display().to_string()).collect();
        assert_eq!(files, vec!["/p/src/a.rs", "/p/notes.md"]);
        assert!(prompt.images.is_empty());
    }

    #[test]
    fn shell_command_gated_on_attachments() {
        assert_eq!(shell_command(&draft("! cargo test", vec![])), Some("cargo test".to_owned()));
        assert_eq!(shell_command(&draft("!   ", vec![])), None);
        assert_eq!(
            shell_command(&draft(
                "! cargo test",
                vec![FileRef { path: "/p/a".to_owned(), rel: "a".to_owned(), attached: true }]
            )),
            None
        );
        assert_eq!(shell_command(&draft("cargo test", vec![])), None);
    }

    #[test]
    fn can_send_matches_ts() {
        assert!(!can_send(&ComposerDraft::empty()));
        assert!(can_send(&draft("hello", vec![])));
        assert!(!can_send(&draft("   ", vec![])));
        assert!(can_send(&draft("", vec![FileRef { path: "/p/a".to_owned(), rel: "a".to_owned(), attached: true }])));
    }

    #[test]
    fn recall_walks_history() {
        // history newest-first; index -1 is the draft.
        assert_eq!(recall(2, -1, true), Some(0));
        assert_eq!(recall(2, 0, true), Some(1));
        assert_eq!(recall(2, 1, true), None);
        assert_eq!(recall(2, 1, false), Some(0));
        assert_eq!(recall(2, 0, false), Some(-1));
        assert_eq!(recall(2, -1, false), None);
    }

    #[test]
    fn at_edge_line_first_and_last() {
        let text = "one\ntwo";
        assert!(at_edge_line(text, 3, true));
        assert!(!at_edge_line(text, 5, true));
        assert!(at_edge_line(text, 5, false));
        assert!(!at_edge_line(text, 1, false));
    }
}

use ide_agent::{AgentConfigOption, AgentContextCategory, AgentContextUsage};

/// `nextValue`, composerModel.ts:799: the value after `current` in
/// `option.values`, wrapping to the head; `None` when there is nothing to
/// cycle (no values, or an empty list).
pub fn next_value(option: &AgentConfigOption, current: Option<&str>) -> Option<String> {
    if option.values.is_empty() {
        return None;
    }
    let current = current.unwrap_or(option.current.as_deref().unwrap_or(""));
    let i = option.values.iter().position(|v| v.value == current);
    Some(option.values[(i.map(|i| i + 1).unwrap_or(0)) % option.values.len()].value.clone())
}

/// The effort option, effortFocus.ts:21: the `thought_level` config entry
/// with values.
pub fn effort_option(config: &[AgentConfigOption]) -> Option<&AgentConfigOption> {
    config.iter().find(|entry| entry.category.as_deref() == Some("thought_level") && !entry.values.is_empty())
}

/// The composer send decision, store.ts:2062 `sendMessage`: a `!` line goes
/// to the task's shell, anything else is a prompt. `None` cannot send
/// (`canSend`, composerModel.ts:571).
#[derive(Clone, Debug, PartialEq)]
pub enum SendPath {
    /// `runShell`, store.ts:1909: the command after `!`.
    Shell(String),
    /// `commands.agentPrompt`, store.ts:2064.
    Prompt(AgentPrompt),
}

pub fn send_path(draft: &ComposerDraft) -> Option<SendPath> {
    if !can_send(draft) {
        return None;
    }
    match shell_command(draft) {
        Some(command) => Some(SendPath::Shell(command)),
        None => Some(SendPath::Prompt(to_prompt(draft))),
    }
}

/// `tokens`, composerModel.ts:993: `167k`, `1M`, `42` — 1 decimal under
/// 100k, none above, trailing `.0` dropped (TS `+x.toFixed(1)`).
pub fn tokens(n: u32) -> String {
    if n >= 1_000_000 {
        let v = (n as f64 / 1_000_000.0 * 10.0).round() / 10.0;
        return format!("{}M", v);
    }
    if n >= 1_000 {
        let v = (n as f64 / 1_000.0 * 10.0).round() / 10.0;
        return format!("{}k", v);
    }
    format!("{n}")
}

/// `usageLabel`, composerModel.ts:817: "167k/1M (17%)" of the context
/// window. `None` when the window size is unknown.
pub fn usage_label(used: u32, size: u32) -> Option<(String, u32)> {
    if size == 0 {
        return None;
    }
    let percent = (used as f64 / size as f64 * 100.0).round() as u32;
    let percent = percent.min(100);
    Some((format!("{}/{} ({percent}%)", tokens(used), tokens(size)), percent))
}

/// The context-usage chip's numbers, ContextMeter.tsx:196-200: the
/// breakdown report's counts override the task's usage snapshot.
pub fn context_meter(usage: Option<(u32, u32)>, report: Option<&AgentContextUsage>) -> Option<(String, u32)> {
    let (used, size) = match report {
        Some(report) => (report.total_tokens, report.max_tokens),
        None => usage?,
    };
    usage_label(used, size)
}

/// `groupContextCategories`, composerModel.ts:863: the breakdown rows split
/// into System / User Context (the report's `group` wins, then the known
/// names), free and deferred rows and the autocompact buffer skipped.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GroupedCategories {
    pub system: Vec<AgentContextCategory>,
    pub user_context: Vec<AgentContextCategory>,
    /// The `Autocompact buffer` row's tokens.
    pub buffer_tokens: u32,
}

/// composerModel.ts:838's known system rows.
const SYSTEM_CATEGORY_NAMES: [&str; 9] = [
    "System prompt",
    "Custom instructions",
    "Tool Definitions",
    "System tools",
    "System tools (deferred)",
    "MCP tools",
    "MCP tools (deferred)",
    "MCP server instructions",
    "Custom agents",
];

/// `contextShareLabel`, composerModel.ts:899.
pub fn context_share_label(used: u32, max: u32) -> String {
    if max == 0 || used == 0 {
        return "0.0%".to_owned();
    }
    let pct = used as f64 / max as f64 * 100.0;
    if pct < 0.05 {
        return "<0.1%".to_owned();
    }
    format!("{pct:.1}%")
}

/// composerModel.ts:863 `groupContextCategories`.
pub fn group_context_categories(categories: &[AgentContextCategory]) -> GroupedCategories {
    let mut out = GroupedCategories::default();
    for c in categories {
        if c.tokens == 0
            || c.kind.as_deref() == Some("free")
            || c.kind.as_deref() == Some("deferred")
            || c.name == "Free space"
            || c.name.ends_with(" (deferred)")
        {
            continue;
        }
        if c.name == "Autocompact buffer" {
            out.buffer_tokens += c.tokens;
            continue;
        }
        let group = c.group.clone().unwrap_or_else(|| {
            if SYSTEM_CATEGORY_NAMES.contains(&c.name.as_str()) { "System" } else { "User Context" }.to_owned()
        });
        if group == "System" {
            out.system.push(c.clone());
        } else {
            out.user_context.push(c.clone());
        }
    }
    out
}

#[cfg(test)]
mod send_tests {
    use super::*;
    use ide_agent::{AgentConfigValue, AgentConfigVia};

    fn option(values: &[&str], current: Option<&str>) -> AgentConfigOption {
        AgentConfigOption {
            id: "effort".to_owned(),
            name: "Effort".to_owned(),
            description: None,
            category: Some("thought_level".to_owned()),
            current: current.map(str::to_owned),
            default_value: None,
            values: values
                .iter()
                .map(|v| AgentConfigValue {
                    value: (*v).to_owned(),
                    name: (*v).to_owned(),
                    description: None,
                    cost_category: None,
                    usage_multiplier: None,
                    pricing: None,
                })
                .collect(),
            via: AgentConfigVia::default(),
            boolean: None,
        }
    }

    // effortFocus.ts:24-29 / composerModel.ts:799-803: the cycle wraps and
    // rides `option.current` when the caller passes none.
    #[test]
    fn next_value_cycles_and_wraps() {
        let opt = option(&["low", "medium", "high"], Some("medium"));
        assert_eq!(next_value(&opt, None).as_deref(), Some("high"));
        assert_eq!(next_value(&opt, Some("high")).as_deref(), Some("low"));
        assert_eq!(next_value(&opt, Some("low")).as_deref(), Some("medium"));
        // A current outside the list lands on the head (findIndex -1).
        assert_eq!(next_value(&opt, Some("gone")).as_deref(), Some("low"));
        let empty = option(&[], Some("x"));
        assert_eq!(next_value(&empty, None), None);
    }

    #[test]
    fn effort_option_picks_thought_level() {
        let config = vec![option(&["low"], None)];
        assert!(effort_option(&config).is_some());
        let other = AgentConfigOption { category: Some("model".to_owned()), ..option(&["m"], None) };
        assert!(effort_option(&[other]).is_none());
    }

    // store.ts:2062-2071 sendMessage: `!` lines shell, the rest prompt;
    // canSend gates both.
    #[test]
    fn send_path_shells_bang_lines_and_prompts_the_rest() {
        let bang = ComposerDraft { text: "!cargo test".to_owned(), files: vec![], ..Default::default() };
        assert_eq!(send_path(&bang), Some(SendPath::Shell("cargo test".to_owned())));
        let msg = ComposerDraft { text: "fix it".to_owned(), files: vec![], ..Default::default() };
        assert_eq!(
            send_path(&msg),
            Some(SendPath::Prompt(AgentPrompt {
                target_provider: None,
                target_config: Vec::new(),
                text: "fix it".to_owned(),
                files: vec![],
                images: vec![],
            }))
        );
        assert_eq!(send_path(&ComposerDraft::empty()), None);
    }

    // composerModel.ts:993-998 tokens.
    #[test]
    fn tokens_formats_k_and_m() {
        assert_eq!(tokens(42), "42");
        assert_eq!(tokens(167_000), "167k");
        assert_eq!(tokens(1_000_000), "1M");
        assert_eq!(tokens(1_500_000), "1.5M");
    }

    // composerModel.ts:817-825 usageLabel.
    #[test]
    fn usage_label_formats_short_form() {
        assert_eq!(usage_label(167_000, 1_000_000).unwrap(), ("167k/1M (17%)".to_owned(), 17));
        assert_eq!(usage_label(1_000_000, 1_000_000).unwrap(), ("1M/1M (100%)".to_owned(), 100));
        assert_eq!(usage_label(0, 0), None);
    }

    // ContextMeter.tsx:196-199: the report's counts win over the snapshot.
    #[test]
    fn context_meter_prefers_the_report() {
        assert_eq!(context_meter(Some((10, 100)), None).unwrap().1, 10);
        let report = AgentContextUsage {
            categories: vec![],
            total_tokens: 50,
            max_tokens: 100,
            model: "m".to_owned(),
            is_auto_compact_enabled: None,
            auto_compact_threshold: None,
            reserved_tokens: None,
        };
        assert_eq!(context_meter(Some((10, 100)), Some(&report)).unwrap().1, 50);
        assert_eq!(context_meter(None, None), None);
    }

    // composerModel.ts:863 groupContextCategories + :899 contextShareLabel.
    #[test]
    fn context_groups_split_and_skip_free_rows() {
        let cat = |name: &str, tokens: u32, kind: Option<&str>| AgentContextCategory {
            name: name.to_owned(),
            tokens,
            kind: kind.map(str::to_owned),
            group: None,
        };
        let grouped = group_context_categories(&[
            cat("System prompt", 100, None),
            cat("Messages", 200, None),
            cat("Free space", 900, None),
            cat("MCP tools (deferred)", 50, None),
            cat("Autocompact buffer", 30, None),
            cat("Custom agents", 10, Some("free")),
        ]);
        assert_eq!(grouped.system.len(), 1);
        assert_eq!(grouped.system[0].name, "System prompt");
        assert_eq!(grouped.user_context.len(), 1);
        assert_eq!(grouped.user_context[0].name, "Messages");
        assert_eq!(grouped.buffer_tokens, 30);
        // The report's own group wins over the known names.
        let mut overridden = cat("Messages", 5, None);
        overridden.group = Some("System".to_owned());
        assert_eq!(group_context_categories(&[overridden]).system.len(), 1);
        assert_eq!(context_share_label(0, 0), "0.0%");
        assert_eq!(context_share_label(1, 10_000), "<0.1%");
        assert_eq!(context_share_label(2_000, 10_000), "20.0%");
    }
}
