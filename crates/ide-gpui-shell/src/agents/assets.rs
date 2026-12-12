//! Session assets: the PRs, created issues, references and artifacts a
//! task's conversation names (sessionAssetsModel.ts), plus the thin host
//! bridges for external sessions, import/fork and diff base text. React
//! consumers: SessionAssets.tsx (pill bar above the composer),
//! AgentsView.tsx:890-950 (sessions from other apps), ChangesTab.tsx:647.

use super::composer::{MessageToken, message_tokens, parse_mention};
use ide_agent::{AgentChangesView, AgentEntry, AgentTask, ExternalSession};
use ide_core::IdeResult;
use ide_host::Host;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

/// PR asset states, sessionAssetsModel.ts:11.
pub const PR_STATE_OPEN: &str = "open";
pub const PR_STATE_MERGED: &str = "merged";
pub const PR_STATE_CLOSED: &str = "closed";
pub const PR_STATE_DRAFT: &str = "draft";

/// Issue asset states, sessionAssetsModel.ts:12.
pub const ISSUE_STATE_OPEN: &str = "open";
pub const ISSUE_STATE_CLOSED: &str = "closed";

/// `RemoteItemMeta`, sessionAssetsModel.ts:14-17.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemoteItemMeta {
    pub title: Option<String>,
    /// One of the PR or issue states above.
    pub state: Option<String>,
}

/// `SessionPullRequest`, sessionAssetsModel.ts:19-32.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionPullRequest {
    pub key: String,
    pub host: String,
    pub repo: String,
    pub number: u32,
    pub id_label: String,
    pub title: String,
    pub state: &'static str,
    pub url: String,
    /// `owner/repo` when hosted on `github.com` (eligible for `gh api`).
    pub github_repo: Option<String>,
    pub has_explicit_title: bool,
    pub has_explicit_state: bool,
}

/// `SessionIssue`, sessionAssetsModel.ts:34-46.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionIssue {
    pub key: String,
    pub host: String,
    pub repo: String,
    pub number: Option<u32>,
    pub id_label: String,
    pub title: String,
    pub state: &'static str,
    pub url: String,
    pub github_repo: Option<String>,
    pub has_explicit_title: bool,
    pub has_explicit_state: bool,
}

/// sessionAssetsModel.ts:48.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionReferenceKind {
    Issue,
    Commit,
    Discussion,
}

/// `SessionReference`, sessionAssetsModel.ts:50-61.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionReference {
    pub key: String,
    pub kind: SessionReferenceKind,
    pub id_label: String,
    pub title: String,
    pub state: Option<&'static str>,
    pub url: String,
    pub repo: String,
    /// `githubIssue`: `(repo, number)` when the reference can be looked up.
    pub github_issue: Option<(String, u32)>,
    pub has_explicit_title: bool,
    pub has_explicit_state: bool,
}

/// `SessionArtifact`, sessionAssetsModel.ts:63-77.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionArtifact {
    Website { key: String, title: String, url: String },
    File { key: String, name: String, path: String, rel: Option<String>, external_binary: bool },
}

impl SessionArtifact {
    /// The map key each touch and dismissal uses.
    pub fn key(&self) -> &str {
        match self {
            SessionArtifact::Website { key, .. } => key,
            SessionArtifact::File { key, .. } => key,
        }
    }
}

/// `SessionAssetsData`, sessionAssetsModel.ts:79-84.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionAssetsData {
    pub pull_requests: Vec<SessionPullRequest>,
    pub created_issues: Vec<SessionIssue>,
    pub references: Vec<SessionReference>,
    pub artifacts: Vec<SessionArtifact>,
}

/// `ParsedRemote`, sessionAssetsModel.ts:86-90.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedRemote {
    pub host: String,
    pub repo: String,
    pub kind: RemoteKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteKind {
    Github,
    Gitlab,
    Other,
}

/// sessionAssetsModel.ts:125.
const DEFAULT_BRANCHES: &[&str] = &["main", "master", "develop", "dev", "trunk", "head"];

/// `isFeatureBranch`, sessionAssetsModel.ts:128-135: not a default branch,
/// not a detached SHA.
pub fn is_feature_branch(branch: Option<&str>) -> bool {
    let Some(branch) = branch else { return false };
    let clean = branch.trim();
    if clean.is_empty() || DEFAULT_BRANCHES.contains(&clean.to_lowercase().as_str()) {
        return false;
    }
    let lower = clean.to_ascii_lowercase();
    let sha = lower.len() >= 7 && lower.len() <= 40 && lower.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    !sha
}

/// A URL split the way `parse_remote_coordinates` and `classify_url` need
/// it (the `URL` constructor's pieces), sessionAssetsModel.ts:141-172.
struct ParsedUrl {
    protocol: &'static str,
    /// Lowercased hostname.
    hostname: String,
    /// `${protocol}//${host}` for rebuilt canonical URLs.
    origin: String,
    pathname: String,
    search: String,
}

/// The `URL` constructor for the shapes this model meets (`http(s)://…`);
/// `None` where the TS `new URL` throws.
fn parse_url(raw: &str) -> Option<ParsedUrl> {
    let (protocol, rest) = raw
        .strip_prefix("https://")
        .map(|r| ("https:", r))
        .or_else(|| raw.strip_prefix("http://").map(|r| ("http:", r)))?;
    let authority_len = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_len];
    let after = &rest[authority_len..];
    let hostport = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let (hostname, port) = match hostport.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => (h, p.to_owned()),
        _ => (hostport, String::new()),
    };
    if hostname.is_empty() {
        return None;
    }
    // The default port never survives the constructor.
    let port = match (protocol, port.as_str()) {
        ("http:", "80") | ("https:", "443") => String::new(),
        _ => port,
    };
    let hostname = hostname.to_lowercase();
    let search = match after.find('?') {
        Some(q) => {
            let tail = &after[q..];
            match tail.find('#') {
                Some(h) => tail[..h].to_owned(),
                None => tail.to_owned(),
            }
        }
        None => String::new(),
    };
    let pathname = match after.find('#') {
        Some(h) => after[..h].to_owned(),
        None => after.to_owned(),
    };
    let origin =
        if port.is_empty() { format!("{protocol}//{hostname}") } else { format!("{protocol}//{hostname}:{port}") };
    Some(ParsedUrl { protocol, hostname, origin, pathname, search })
}

/// `parseRemoteCoordinates`, sessionAssetsModel.ts:141-172: git remote URLs
/// (https, scp-style, SSH aliases, `ssh://`).
pub fn parse_remote_coordinates(remote_url: Option<&str>) -> Option<ParsedRemote> {
    let raw = remote_url?.trim();
    if raw.is_empty() {
        return None;
    }
    let mut host = String::new();
    let mut path = String::new();
    // The scp form: `user@host:path` with no `://` (sessionAssetsModel.ts:146).
    if !raw.contains("://") && !raw.contains(char::is_whitespace) {
        let after_at = raw.rsplit_once('@').map(|(_, r)| r).unwrap_or(raw);
        if let Some((h, p)) = after_at.split_once(':')
            && !h.is_empty()
            && !h.contains('/')
            && !p.is_empty()
        {
            host = h.to_owned();
            path = p.to_owned();
        }
    }
    if host.is_empty() {
        let parsed = parse_url(raw)?;
        host = parsed.hostname;
        let mut pathname = parsed.pathname;
        while pathname.starts_with('/') {
            pathname.remove(0);
        }
        path = pathname;
    }
    // Strip `.git` and trailing slashes, sessionAssetsModel.ts:159.
    if path.to_lowercase().ends_with(".git") {
        path.truncate(path.len() - 4);
    }
    while path.ends_with('/') {
        path.pop();
    }
    if host.is_empty() || path.is_empty() || !path.contains('/') {
        return None;
    }
    let lower_host = host.to_lowercase();
    let kind = if lower_host.contains("github") {
        RemoteKind::Github
    } else if lower_host.contains("gitlab") {
        RemoteKind::Gitlab
    } else {
        RemoteKind::Other
    };
    // Host alias normalization, sessionAssetsModel.ts:163-170.
    let normalized_host = match kind {
        RemoteKind::Github
            if !lower_host.contains('.') || lower_host.starts_with("github-") || lower_host.starts_with("github_") =>
        {
            "github.com".to_owned()
        }
        RemoteKind::Gitlab if lower_host.starts_with("gitlab-") || lower_host.starts_with("gitlab_") => {
            "gitlab.com".to_owned()
        }
        _ => lower_host,
    };
    Some(ParsedRemote { host: normalized_host, repo: path, kind })
}

/// `basename` (src/platform/project.ts).
fn basename(path: &str) -> &str {
    let normalized = path.trim_end_matches('/');
    match normalized.rsplit_once('/') {
        Some((_, base)) => base,
        None => normalized,
    }
}

/// `fencedBlocks`, composerModel.ts:412-421: `(open, close)` line indices.
fn fenced_blocks(lines: &[&str]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let open_ticks = leading_backticks(lines[i]);
        if open_ticks < 3 {
            i += 1;
            continue;
        }
        let mut close: Option<usize> = None;
        for (j, line) in lines.iter().enumerate().skip(i + 1) {
            let t = leading_backticks(line);
            if t >= open_ticks && line[t..].trim().is_empty() {
                close = Some(j);
                break;
            }
        }
        // An unclosed fence never lands (TS `findIndex < 0` breaks).
        let Some(c) = close else { break };
        out.push((i, c));
        i = c;
    }
    out
}

fn leading_backticks(line: &str) -> usize {
    line.chars().take_while(|c| *c == '`').count()
}

/// `stripFencedCode`, sessionAssetsModel.ts:174-185.
pub fn strip_fenced_code(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let blocks = fenced_blocks(&lines);
    if blocks.is_empty() {
        return text.to_owned();
    }
    let mut keep = lines;
    for (open, close) in blocks {
        for line in keep.iter_mut().take(close + 1).skip(open) {
            *line = "";
        }
    }
    keep.join("\n")
}

/// `cleanMatchedUrl`, sessionAssetsModel.ts:187-213: strips trailing
/// sentence punctuation while keeping balanced `(...)` and `[...]`.
pub fn clean_matched_url(raw: &str) -> String {
    let mut url = raw.trim().to_owned();
    while let Some(last) = url.chars().last() {
        let is_closer = |close: char, open: char| {
            let (mut o, mut c) = (0usize, 0usize);
            for ch in url.chars() {
                if ch == open {
                    o += 1;
                } else if ch == close {
                    c += 1;
                }
            }
            c <= o
        };
        let punct = matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '>' | '\'' | '"' | '`' | '}');
        if punct || (last == ')' && !is_closer(')', '(')) || (last == ']' && !is_closer(']', '[')) {
            url.pop();
        } else {
            break;
        }
    }
    url
}

/// `extractLinks`, sessionAssetsModel.ts:220-241: markdown links then bare
/// URLs, in appearance order.
pub fn extract_links(text: &str) -> Vec<(String, Option<String>)> {
    let mut out: Vec<(String, Option<String>)> = Vec::new();
    let mut markdown_spans: Vec<(usize, usize)> = Vec::new();
    scan_markdown_links(text, |start, end, label, url| {
        markdown_spans.push((start, end));
        let url = clean_matched_url(&url);
        if !url.is_empty() {
            out.push((url, label));
        }
    });
    scan_bare_urls(text, |start, url| {
        if markdown_spans.iter().any(|(s, e)| start >= *s && start < *e) {
            return;
        }
        let url = clean_matched_url(&url);
        if !url.is_empty() {
            out.push((url, None));
        }
    });
    out
}

/// The `mdRe` head, sessionAssetsModel.ts:224: `[label](url)` with an
/// `http(s)://` target (nested parens allowed by the TS pattern's tail).
fn scan_markdown_links<F: FnMut(usize, usize, Option<String>, String)>(text: &str, mut emit: F) {
    let mut i = 0usize;
    while i < text.len() {
        if !text.is_char_boundary(i) || text.as_bytes()[i] != b'[' {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let label_start = i + 1;
        let mut j = label_start;
        let mut label_len = 0usize;
        while j < text.len() {
            let c = text[j..].chars().next().unwrap();
            // `[^\\][\\n]{1,300}` for the label body
            if c == ']' || c == '[' || c == '\n' || label_len >= 300 {
                break;
            }
            label_len += 1;
            j += c.len_utf8();
        }
        if j >= text.len() || label_len == 0 || text[j..].starts_with(']') && !text[j + 1..].starts_with('(') {
            i += 1;
            continue;
        }
        if !text[j..].starts_with(']') {
            i += 1;
            continue;
        }
        let after_open = j + 2;
        let mut k = after_open;
        // `\s*(https?:\/\/[^\s<>)]+(?:\([^\s<>()]*\)[^\s<>)]*)*)\s*\)`
        let mut url: Option<String> = None;
        while k < text.len() {
            let c = text[k..].chars().next().unwrap();
            if c.is_whitespace() || c == '<' {
                // `\s*` before the URL: skip and keep looking
                k += c.len_utf8();
                continue;
            }
            if !text[k..].starts_with("http://") && !text[k..].starts_with("https://") {
                break;
            }
            let prefix_len = if text[k..].starts_with("https://") { 8 } else { 7 };
            let start = k;
            let mut end = k + prefix_len;
            let mut depth = 0usize;
            for c2 in text[start + prefix_len..].chars() {
                if c2 == '(' {
                    depth += 1;
                    end += c2.len_utf8();
                } else if c2 == ')' {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                    end += c2.len_utf8();
                } else if c2.is_whitespace() || c2 == '<' || c2 == '>' {
                    break;
                } else {
                    end += c2.len_utf8();
                }
            }
            let body = text[start..end].trim_end();
            let mut close = end;
            // `\s*\)` after the URL
            while close < text.len() && text[close..].chars().next().is_some_and(char::is_whitespace) {
                close += text[close..].chars().next().unwrap().len_utf8();
            }
            if text[close..].starts_with(')') {
                url = Some(body.to_owned());
                k = close + 1;
            }
            break;
        }
        if let Some(url) = url {
            let label: String = label_chars(text, label_start, j);
            emit(i, k, clean_label(&label), url);
            i = k;
            continue;
        }
        i += 1;
    }
}

fn label_chars(text: &str, from: usize, to: usize) -> String {
    text[from..to].to_owned()
}

/// Label cleanup, sessionAssetsModel.ts:228: strip `` ` *_~ `` then trim.
fn clean_label(label: &str) -> Option<String> {
    let stripped: String = label.chars().filter(|c| !matches!(c, '`' | '*' | '_' | '~')).collect();
    let trimmed = stripped.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// The `bareRe`, sessionAssetsModel.ts:233.
fn scan_bare_urls<F: FnMut(usize, String)>(text: &str, mut emit: F) {
    let mut i = 0usize;
    while i < text.len() {
        let rest = &text[i..];
        let prefix_len = if rest.starts_with("https://") {
            8
        } else if rest.starts_with("http://") {
            7
        } else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        };
        let start = i;
        let mut end = i + prefix_len;
        for c in rest[prefix_len..].chars() {
            if c.is_whitespace() || matches!(c, '<' | '>' | '[' | ']' | '"' | '\'' | '`') {
                break;
            }
            end += c.len_utf8();
        }
        if end > start + prefix_len {
            emit(start, text[start..end].to_owned());
        }
        i = end.max(i + 1);
    }
}

/// sessionAssetsModel.ts:287-310.
const NOISE_HOSTS: &[&str] = &[
    "www.w3.org",
    "w3.org",
    "schemas.microsoft.com",
    "schemas.openxmlformats.org",
    "json-schema.org",
    "json.schemastore.org",
    "schemastore.org",
    "avatars.githubusercontent.com",
    "user-images.githubusercontent.com",
    "camo.githubusercontent.com",
    "raw.githubusercontent.com",
    "objects.githubusercontent.com",
    "img.shields.io",
    "shields.io",
    "badge.fury.io",
    "registry.npmjs.org",
    "crates.io",
    "static.crates.io",
    "pypi.org",
    "files.pythonhosted.org",
    "api.github.com",
    "uploads.github.com",
];

/// sessionAssetsModel.ts:312.
const LOOPBACK_HOSTS: &[&str] = &["localhost", "127.0.0.1", "0.0.0.0", "::1", "[::1]"];

/// `DASHBOARD_HOST_PATTERNS`, sessionAssetsModel.ts:314-331.
fn is_dashboard_host(hostname: &str) -> bool {
    let h = hostname.to_lowercase();
    h.contains("datadoghq.")
        || h.ends_with("dataexplorer.azure.com")
        || h.ends_with("portal.azure.com")
        || h.contains("grafana")
        || h.contains("kibana")
        || h.ends_with("sentry.io")
        || h.ends_with("honeycomb.io")
        || h.ends_with("newrelic.com")
        || h.ends_with("docs.google.com")
        || h.ends_with("notion.so")
        || h.ends_with("notion.site")
        || h.ends_with("figma.com")
        || h.contains("confluence")
        || h.ends_with("sharepoint.com")
        || h.ends_with("slack.com")
        || h.ends_with("linear.app")
}

/// `isDashboardOrDocUrl`, sessionAssetsModel.ts:333-340.
pub fn is_dashboard_or_doc_url(url: &str) -> bool {
    parse_url(url).is_some_and(|u| is_dashboard_host(&u.hostname))
}

/// `formatWebsiteTitle`, sessionAssetsModel.ts:342-365.
fn format_website_title(u: &ParsedUrl) -> String {
    let host = u.hostname.strip_prefix("www.").unwrap_or(&u.hostname);
    let path = u.pathname.trim_end_matches('/');
    if host.contains("datadogh.") {
        if let Some((id, slug)) = datadog_segment(path, "dashboard") {
            return match slug {
                Some(s) => format!("Datadog Dashboard: {s} ({id})"),
                None => format!("Datadog Dashboard ({id})"),
            };
        }
        if let Some((id, slug)) = datadog_segment(path, "notebook") {
            return match slug {
                Some(s) => format!("Datadog Notebook: {s} ({id})"),
                None => format!("Datadog Notebook ({id})"),
            };
        }
    }
    if host.ends_with("dataexplorer.azure.com") && path.starts_with("/dashboards") {
        return format!("ADX Dashboard ({host}{path})");
    }
    if path.is_empty() {
        return host.to_owned();
    }
    let shown: String = if path.chars().count() > 48 {
        let mut head: String = path.chars().take(45).collect();
        head.push('…');
        head
    } else {
        path.to_owned()
    };
    format!("{host}{shown}")
}

/// `/dashboard/<id>[/<slug>]` and `/notebook/<id>[/<slug>]`,
/// sessionAssetsModel.ts:346-357 (decoded slug, `-_` → spaces).
fn datadog_segment(path: &str, kind: &str) -> Option<(String, Option<String>)> {
    let rest = path.strip_prefix(&format!("/{kind}/"))?;
    let mut parts = rest.splitn(2, '/');
    let id = parts.next()?;
    if id.is_empty() || id.contains(['/', '?', '#']) {
        return None;
    }
    let slug = parts.next().map(|s| percent_decode(s).replace(['-', '_'], " ").trim().to_owned());
    Some((id.to_owned(), slug))
}

/// `decodeURIComponent` for the shapes this model meets (slugs, file hrefs).
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(byte) = u8::from_str_radix(hex, 16)
            && let Some(c) = char::from_u32(byte as u32)
        {
            out.push(c);
            i += 3;
            continue;
        }
        let c = s[i..].chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// `ClassifiedUrl`, sessionAssetsModel.ts:243-285.
#[derive(Clone, Debug)]
pub enum ClassifiedUrl {
    Pr {
        key: String,
        host: String,
        repo: String,
        number: u32,
        id_label: String,
        url: String,
        github_repo: Option<String>,
    },
    Issue {
        key: String,
        host: String,
        repo: String,
        number: Option<u32>,
        id_label: String,
        url: String,
        github_repo: Option<String>,
        fallback_title: Option<String>,
    },
    Discussion {
        key: String,
        repo: String,
        id_label: String,
        url: String,
    },
    Commit {
        key: String,
        repo: String,
        id_label: String,
        url: String,
    },
    Website {
        key: String,
        url: String,
        fallback_title: String,
    },
}

/// Forge host tests, sessionAssetsModel.ts:409/420.
fn is_github_host(host: &str) -> bool {
    host == "github.com" || host.starts_with("github.") || host.contains(".github.")
}

fn is_gitlab_host(host: &str) -> bool {
    host == "gitlab.com" || host.starts_with("gitlab.") || host.contains(".gitlab.")
}

/// `GITHUB_REPO` (`[^/]+/[^/]+`), sessionAssetsModel.ts:403.
fn github_repo_segment(path: &str) -> Option<(&str, &str)> {
    let rest = path.strip_prefix('/')?;
    let seg_end = rest.find('/')?;
    let owner = &rest[..seg_end];
    let after = &rest[seg_end + 1..];
    let repo_end = after.find(['/', '?', '#']).unwrap_or(after.len());
    let repo = &after[..repo_end];
    if owner.is_empty() || repo.is_empty() {
        return None;
    }
    let repo_full = &rest[..seg_end + 1 + repo_end];
    Some((repo_full, &after[repo_end..]))
}

/// `GITLAB_REPO` (`(.+?)/-`), sessionAssetsModel.ts:404.
fn gitlab_repo_segment(path: &str) -> Option<(&str, &str)> {
    let rest = path.strip_prefix('/')?;
    let idx = rest.find("/-/")?;
    if idx == 0 {
        return None;
    }
    Some((&rest[..idx], &rest[idx..]))
}

#[derive(Clone, Copy)]
enum Forge {
    Github,
    Gitlab,
}

#[derive(Clone, Copy)]
enum RouteKind {
    Pr,
    Issue,
    Discussion,
    Commit,
}

/// The forge route tables, sessionAssetsModel.ts:406-428.
fn forge_routes(github: bool) -> &'static [(&'static str, RouteKind, &'static str, char)] {
    if github {
        &[
            ("pulls/", RouteKind::Pr, "pull", '#'),
            ("pull/", RouteKind::Pr, "pull", '#'),
            ("issues/", RouteKind::Issue, "issues", '#'),
            ("discussions/", RouteKind::Discussion, "discussions", '#'),
            ("commit/", RouteKind::Commit, "commit", '#'),
        ]
    } else {
        &[
            ("-/merge_requests/", RouteKind::Pr, "-/merge_requests", '!'),
            ("-/issues/", RouteKind::Issue, "-/issues", '#'),
            ("-/commit/", RouteKind::Commit, "-/commit", '#'),
        ]
    }
}

/// `forgeItem`, sessionAssetsModel.ts:430-456. `tail` is the pathname
/// after the repo segment (gitlab: starting at `/-/…`).
fn forge_item(host: &str, repo: &str, tail: &str, origin: &str, forge: Forge) -> Option<ClassifiedUrl> {
    let github = matches!(forge, Forge::Github);
    let lower_tail = tail.strip_prefix('/').unwrap_or(tail).to_lowercase();
    for (seg, kind, url_segment, sigil) in forge_routes(github) {
        let Some(after) = lower_tail.strip_prefix(seg) else { continue };
        let id_raw: String = after.chars().take_while(|c| !matches!(c, '/' | '?' | '#')).collect();
        if id_raw.is_empty() {
            continue;
        }
        // The id must end the tail or be followed by `/?#` (the `(?:[/?#]|$)`).
        let ends_clean = after[id_raw.len()..].is_empty()
            || matches!(after.as_bytes().get(id_raw.len()), Some(b'/') | Some(b'?') | Some(b'#'));
        if !ends_clean {
            continue;
        }
        let repo_key = format!("{host}/{}", repo.to_lowercase());
        match kind {
            RouteKind::Pr => {
                let number = id_raw.parse::<u32>().ok()?;
                let id = number.to_string();
                return Some(ClassifiedUrl::Pr {
                    key: format!("pr:{repo_key}{sigil}{id}"),
                    host: host.to_owned(),
                    repo: repo.to_owned(),
                    number,
                    id_label: format!("{sigil}{id}"),
                    url: format!("{origin}/{repo}/{url_segment}/{id}"),
                    github_repo: (host == "github.com").then(|| repo.to_owned()),
                });
            }
            RouteKind::Issue => {
                let number = id_raw.parse::<u32>().ok()?;
                let id = number.to_string();
                return Some(ClassifiedUrl::Issue {
                    key: format!("issue:{repo_key}{sigil}{id}"),
                    host: host.to_owned(),
                    repo: repo.to_owned(),
                    number: Some(number),
                    id_label: format!("{sigil}{id}"),
                    url: format!("{origin}/{repo}/{url_segment}/{id}"),
                    github_repo: (github && host == "github.com").then(|| repo.to_owned()),
                    fallback_title: None,
                });
            }
            RouteKind::Commit => {
                // `([0-9a-f]{7,40})` case-insensitive, sessionAssetsModel.ts:394.
                let sha = id_raw.to_ascii_lowercase();
                if sha.len() < 7 || sha.len() > 40 || !sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
                    continue;
                }
                let sha7 = &sha[..7];
                return Some(ClassifiedUrl::Commit {
                    key: format!("commit:{repo_key}@{sha7}"),
                    repo: repo.to_owned(),
                    id_label: sha7.to_owned(),
                    url: format!("{origin}/{repo}/{url_segment}/{id_raw}"),
                });
            }
            RouteKind::Discussion => {
                let number = id_raw.parse::<u32>().ok()?;
                let id = number.to_string();
                return Some(ClassifiedUrl::Discussion {
                    key: format!("discussion:{repo_key}#{id}"),
                    repo: repo.to_owned(),
                    id_label: format!("#{id}"),
                    url: format!("{origin}/{repo}/{url_segment}/{id}"),
                });
            }
        }
    }
    None
}

/// `classifyUrl`, sessionAssetsModel.ts:458-514.
pub fn classify_url(raw: &str, allow_loopback: bool) -> Option<ClassifiedUrl> {
    let u = parse_url(raw)?;
    if u.protocol != "http:" && u.protocol != "https:" {
        return None;
    }
    let host = u.hostname.clone();
    if NOISE_HOSTS.contains(&host.as_str()) {
        return None;
    }
    if !allow_loopback && LOOPBACK_HOSTS.contains(&host.as_str()) {
        return None;
    }
    let pathname = &u.pathname;

    if is_github_host(&host) {
        if let Some((repo, tail)) = github_repo_segment(pathname)
            && let Some(item) = forge_item(&host, repo, tail, &u.origin, Forge::Github)
        {
            return Some(item);
        }
        // Bare repository roots are not website artifacts,
        // sessionAssetsModel.ts:478: `^\/[^/]+\/[^/]+\/?$`.
        if let Some(rest) = pathname.strip_prefix('/') {
            let trimmed = rest.strip_suffix('/').unwrap_or(rest);
            if trimmed.split('/').count() == 2 && trimmed.split('/').all(|s| !s.is_empty()) {
                return None;
            }
        }
    } else if is_gitlab_host(&host)
        && let Some((repo, tail)) = gitlab_repo_segment(pathname)
        && let Some(item) = forge_item(&host, repo, tail, &u.origin, Forge::Gitlab)
    {
        return Some(item);
    }

    // Linear issues, sessionAssetsModel.ts:482-500.
    if host == "linear.app"
        && let Some(item) = linear_issue(&u)
    {
        return Some(item);
    }

    if pathname.to_lowercase().ends_with(".git") {
        return None;
    }
    // Static assets are not website artifacts unless a dashboard/doc host
    // (sessionAssetsModel.ts:503-505).
    if static_asset_path(&pathname.to_lowercase()) && !is_dashboard_host(&host) {
        return None;
    }

    // The canonical key, sessionAssetsModel.ts:507.
    let trimmed_path = pathname.trim_end_matches('/');
    let path = if trimmed_path.is_empty() { "/" } else { trimmed_path };
    let canonical = format!("{}{}{}", u.origin, path, u.search);
    Some(ClassifiedUrl::Website {
        key: format!("web:{canonical}"),
        url: raw.to_owned(),
        fallback_title: format_website_title(&u),
    })
}

/// `/\.(png|jpe?g|gif|webp|ico|woff2?|ttf|eot)$/i`, sessionAssetsModel.ts:503.
fn static_asset_path(path: &str) -> bool {
    const EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "ico", "woff", "woff2", "ttf", "eot"];
    let Some(dot) = path.rfind('.') else { return false };
    EXTS.contains(&&path[dot + 1..])
}

/// Linear issue route, sessionAssetsModel.ts:483-499.
fn linear_issue(u: &ParsedUrl) -> Option<ClassifiedUrl> {
    let rest = u.pathname.strip_prefix('/')?;
    let (workspace, tail) = rest.split_once("/issue/")?;
    if workspace.is_empty() || workspace.contains('/') {
        return None;
    }
    let (ident_raw, slug_part) = match tail.split_once('/') {
        Some((ident, slug)) => (ident, Some(slug)),
        None => (tail, None),
    };
    // `[A-Za-z][A-Za-z0-9]*-\d+`
    let dash = ident_raw.rfind('-')?;
    let (head, num) = (&ident_raw[..dash], &ident_raw[dash + 1..]);
    if head.is_empty()
        || !head.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        || !head.chars().all(|c| c.is_ascii_alphanumeric())
        || num.is_empty()
        || !num.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let identifier = ident_raw.to_uppercase();
    let slug = slug_part.map(|s| percent_decode(s).replace(['-', '_'], " ").trim().to_owned());
    let url = format!(
        "{}/{workspace}/issue/{identifier}{}",
        u.origin,
        slug_part.map(|s| format!("/{s}")).unwrap_or_default()
    );
    Some(ClassifiedUrl::Issue {
        key: format!("issue:linear.app/{}", identifier.to_lowercase()),
        host: u.hostname.clone(),
        repo: workspace.to_owned(),
        number: None,
        id_label: identifier,
        url,
        github_repo: None,
        fallback_title: slug,
    })
}

/// sessionAssetsModel.ts:516-529.
const GENERIC_LABELS: &[&str] = &[
    "link",
    "here",
    "url",
    "website",
    "open",
    "view",
    "source",
    "pr",
    "pull request",
    "issue",
    "commit",
    "discussion",
];

/// `meaningfulLabel`, sessionAssetsModel.ts:531-563.
fn meaningful_label(label: Option<&str>, id_label: Option<&str>) -> Option<String> {
    let label = label?;
    let mut cleaned = label.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() || cleaned.starts_with("http://") || cleaned.starts_with("https://") {
        return None;
    }
    if GENERIC_LABELS.contains(&cleaned.to_lowercase().as_str()) {
        return None;
    }
    if let Some(id) = id_label {
        let is_short_sha = id.len() == 7 && id.bytes().all(|b: u8| b.is_ascii_hexdigit());
        if label_repeats_id(&cleaned, id, is_short_sha) {
            return None;
        }
        // Strip a leading id prefix (`#123:`, `owner/repo#123 —`,
        // `Discussion #309:`, `a4f91c2 —`, sessionAssetsModel.ts:548-558).
        let stripped = strip_id_prefix(&cleaned, id);
        let stripped = stripped.trim();
        if stripped.is_empty() {
            return None;
        }
        cleaned = stripped.to_owned();
    }
    Some(cleaned)
}

/// `^(?:(?:PR|…|Commit)\s+)?ID$` case-insensitive, sessionAssetsModel.ts:539-545.
fn label_repeats_id(cleaned: &str, id: &str, is_short_sha: bool) -> bool {
    let lower = cleaned.to_lowercase();
    let id_lower = id.to_lowercase();
    let prefixes = ["pr ", "pull request ", "issue ", "mr ", "merge request ", "discussion ", "commit "];
    let rest = prefixes.iter().find_map(|p| lower.strip_prefix(p)).unwrap_or(&lower);
    if is_short_sha {
        // `ID[0-9a-f]{0,33}` — the sha plus up to 33 more hex chars.
        let mut chars = rest.chars();
        let mut consumed = 0usize;
        for c in chars.by_ref() {
            if consumed < id_lower.len() {
                if c != id_lower.as_bytes()[consumed] as char {
                    return false;
                }
            } else if !c.is_ascii_hexdigit() {
                return false;
            }
            consumed += 1;
            if consumed > id_lower.len() + 33 {
                return false;
            }
        }
        consumed >= id_lower.len()
    } else {
        rest == id_lower
    }
}

/// The two `replace` patterns of sessionAssetsModel.ts:550-557. The
/// match runs case-insensitively; the remainder keeps the original case
/// (TS `replace` slices the original string).
fn strip_id_prefix(cleaned: &str, id: &str) -> String {
    let id_lower = id.to_lowercase();
    let ci_starts_with =
        |hay: &str, needle: &str| hay.len() >= needle.len() && hay[..needle.len()].to_lowercase() == needle;
    let mut rest = cleaned;
    // `^(?:(?:PR|Pull Request|Issue|MR|Merge Request|Discussion|Commit)\s+)?`
    let words = ["pr", "pull request", "issue", "mr", "merge request", "discussion", "commit"];
    for w in words {
        if ci_starts_with(rest, w) && rest[w.len()..].starts_with(char::is_whitespace) {
            rest = rest[w.len()..].trim_start();
            break;
        }
    }
    // `(?:[\w.-]+\/[\w.-]+[@/]?)?` — an optional `owner/repo` prefix.
    if let Some(slash) = rest.find('/')
        && rest[..slash].chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        let after_slash = &rest[slash + 1..];
        let seg_end = after_slash.find('/').unwrap_or(after_slash.len());
        let second = &after_slash[..seg_end];
        if !second.is_empty() && second.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_')) {
            rest = &after_slash[seg_end..];
            rest = rest.strip_prefix(['/', '@']).unwrap_or(rest);
        }
    }
    // `ID(?:\s*[-–—:]\s*|\s+)` — the id plus its separator. When the id
    // matched but no separator followed, TS's first `replace` leaves the
    // string alone (the separator group is not optional).
    if ci_starts_with(rest, &id_lower) {
        let after_id = &rest[id_lower.len()..];
        let after_ws = after_id.trim_start();
        if after_ws.len() != after_id.len() {
            rest = after_ws;
        } else {
            let after_sep = after_ws.strip_prefix(['-', '–', '—', ':']).unwrap_or(after_ws);
            rest = after_sep.trim_start();
        }
    }
    // `^(?:[\w.-]+\/[\w.-]+)?[#!]\d+\s*(?:[-–—:]\s*)?` fallback,
    // sessionAssetsModel.ts:557.
    if let Some(pos) = rest.find(['#', '!']) {
        let after = &rest[pos + 1..];
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            let skip = pos + 1 + digits.len();
            let tail = rest[skip..].trim_start();
            let tail = tail.strip_prefix(['-', '–', '—', ':']).unwrap_or(tail);
            return tail.trim_start().to_owned();
        }
    }
    rest.to_owned()
}

/// sessionAssetsModel.ts:565-600.
const ARTIFACT_EXTENSIONS: &[&str] = &[
    "md",
    "mdx",
    "markdown",
    "rst",
    "adoc",
    "asciidoc",
    "txt",
    "pdf",
    "doc",
    "docx",
    "rtf",
    "odt",
    "csv",
    "tsv",
    "xls",
    "xlsx",
    "ppt",
    "pptx",
    "ipynb",
    "parquet",
    "excalidraw",
    "svg",
    "png",
    "jpg",
    "jpeg",
    "gif",
    "webp",
    "mp4",
    "mov",
    "webm",
    "html",
    "htm",
    "zip",
    "tgz",
];

/// sessionAssetsModel.ts:603-618.
const EXTERNAL_BINARY_EXTENSIONS: &[&str] =
    &["doc", "docx", "rtf", "odt", "xls", "xlsx", "ppt", "pptx", "parquet", "mp4", "mov", "webm", "zip", "tgz"];

/// sessionAssetsModel.ts:620-637.
const BOILERPLATE_FILENAMES: &[&str] = &[
    "agents.md",
    "claude.md",
    "gemini.md",
    "copilot-instructions.md",
    "readme.md",
    "readme.txt",
    "readme",
    "contributing.md",
    "changelog.md",
    "license",
    "license.md",
    "license.txt",
    "third_party_licenses.md",
    "security.md",
    "code_of_conduct.md",
    "pull_request_template.md",
];

/// sessionAssetsModel.ts:640-653.
const STANDALONE_ARTIFACT_EXTENSIONS: &[&str] =
    &["pdf", "doc", "docx", "rtf", "odt", "xls", "xlsx", "ppt", "pptx", "ipynb", "parquet", "excalidraw"];

/// sessionAssetsModel.ts:655-668.
const IGNORED_READ_SEGMENTS: &[&str] = &[
    "/.github/",
    "/.claude/",
    "/.agents/",
    "/.cursor/",
    "/node_modules/",
    "/target/",
    "/dist/",
    "/.git/",
    "/src/ui/expui/",
    "/src/ui/openidea/",
    "/src/ui/brands/",
    "/fixtures/",
];

/// `isInternalTempPath`, sessionAssetsModel.ts:670-674:
/// `/openidea-copilot/…` or a `copilot-tool-output-*.ext` file.
fn is_internal_temp_path(normalized: &str) -> bool {
    if normalized.contains("/openidea-copilot/") {
        return true;
    }
    // `\/(?:\d+-)?copilot-tool-output-[\w-]+\.\w+$`
    let Some((_, file)) = normalized.rsplit_once('/') else { return false };
    let body = file.strip_prefix("copilot-tool-output-").map_or_else(
        || {
            let digits = file.chars().take_while(|c| c.is_ascii_digit()).count();
            let rest = &file[digits..];
            rest.strip_prefix('-').and_then(|r| r.strip_prefix("copilot-tool-output-"))
        },
        Some,
    );
    let Some(after) = body else { return false };
    let Some(dot) = after.rfind('.') else { return false };
    let stem = &after[..dot];
    let ext = &after[dot + 1..];
    !stem.is_empty() && stem.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-') && !ext.is_empty()
}

/// `extOf`, sessionAssetsModel.ts:676-680.
fn ext_of(file_path: &str) -> String {
    let base = basename(file_path).to_lowercase();
    match base.rfind('.') {
        Some(dot) if dot > 0 => base[dot + 1..].to_owned(),
        _ => String::new(),
    }
}

/// `isSessionArtifactDir`, sessionAssetsModel.ts:682-684.
fn is_session_artifact_dir(normalized: &str) -> bool {
    normalized.contains("/.copilot/session-state/") && normalized.contains("/files/")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetSource {
    Edit,
    Read,
    Mention,
}

/// `isArtifactCandidate`, sessionAssetsModel.ts:686-700.
fn is_artifact_candidate(normalized_path: &str, source: AssetSource) -> bool {
    if normalized_path.is_empty() || normalized_path.ends_with('/') {
        return false;
    }
    if is_internal_temp_path(normalized_path) {
        return false;
    }
    if is_session_artifact_dir(normalized_path) {
        return true;
    }
    let ext = ext_of(normalized_path);
    if !ARTIFACT_EXTENSIONS.contains(&ext.as_str()) {
        return false;
    }
    if matches!(source, AssetSource::Edit) {
        return true;
    }
    let name = basename(normalized_path).to_lowercase();
    if BOILERPLATE_FILENAMES.contains(&name.as_str()) {
        return false;
    }
    if IGNORED_READ_SEGMENTS.iter().any(|seg| normalized_path.contains(seg)) {
        return false;
    }
    if matches!(source, AssetSource::Read) {
        return STANDALONE_ARTIFACT_EXTENSIONS.contains(&ext.as_str());
    }
    true
}

/// `normalizeState`, sessionAssetsModel.ts:702-715.
fn normalize_state(state_raw: Option<&str>, merged: bool, draft: bool) -> Option<&'static str> {
    if merged {
        return Some(PR_STATE_MERGED);
    }
    if draft {
        return Some(PR_STATE_DRAFT);
    }
    match state_raw?.trim().to_lowercase().as_str() {
        "merged" => Some(PR_STATE_MERGED),
        "draft" => Some(PR_STATE_DRAFT),
        "closed" => Some(PR_STATE_CLOSED),
        "open" | "opened" => Some(PR_STATE_OPEN),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GhCliKind {
    Pr,
    Issue,
}

impl GhCliKind {
    /// The REST segment and the gh segment of the kind.
    pub fn segment(self) -> &'static str {
        match self {
            GhCliKind::Pr => "pulls",
            GhCliKind::Issue => "issues",
        }
    }
}

/// `parseRepoFlag`, sessionAssetsModel.ts:717-723: `-R owner/repo` or
/// `--repo=owner/repo` (an optional quote, optional `.git` suffix, optional
/// `https://github.com/` prefix) inside a shell command.
fn parse_repo_flag(cmd: &str) -> Option<String> {
    for flag in ["-R", "--repo"] {
        let mut from = 0usize;
        while let Some(pos) = cmd[from..].find(flag) {
            let at = from + pos;
            from = at + flag.len();
            if at > 0 && !cmd[..at].ends_with(|c: char| c.is_whitespace() || matches!(c, '|' | ';' | '&' | '(')) {
                continue;
            }
            let after = &cmd[at + flag.len()..];
            let rest = after.strip_prefix('=').map_or_else(|| after.trim_start(), |r| r);
            let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'');
            let body = quote.map_or(rest, |q| &rest[q.len_utf8()..]);
            let repo_len = body
                .chars()
                .take_while(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '/'))
                .map(char::len_utf8)
                .sum::<usize>();
            let repo_raw = &body[..repo_len];
            let ends_ok = {
                let tail = &body[repo_len..];
                match quote {
                    Some(q) => tail.starts_with(q),
                    None => {
                        tail.is_empty()
                            || tail.starts_with(char::is_whitespace)
                            || matches!(tail.chars().next(), Some('|') | Some(';') | Some('&') | Some(')'))
                    }
                }
            };
            let repo = repo_raw.strip_suffix(".git").unwrap_or(repo_raw);
            let repo = repo.strip_prefix("https://github.com/").unwrap_or(repo);
            if ends_ok && repo.split('/').count() == 2 && repo.split('/').all(|s| !s.is_empty()) {
                return Some(repo.to_owned());
            }
        }
    }
    None
}

/// `parseTitleFlag`, sessionAssetsModel.ts:725-728: `-t "…"` / `--title='…'`.
fn parse_title_flag(cmd: &str) -> Option<String> {
    for flag in ["-t", "--title"] {
        let mut from = 0usize;
        while let Some(pos) = cmd[from..].find(flag) {
            let at = from + pos;
            from = at + flag.len();
            if at > 0 && !cmd[..at].ends_with(|c: char| c.is_whitespace() || matches!(c, '|' | ';' | '&' | '(')) {
                continue;
            }
            let after = &cmd[at + flag.len()..];
            let rest = after.strip_prefix('=').map_or_else(|| after.trim_start(), |r| r);
            let quote = rest.chars().next()?;
            if quote != '"' && quote != '\'' {
                continue;
            }
            let body = &rest[quote.len_utf8()..];
            let end = body.find(quote)?;
            let title = body[..end].trim();
            if !title.is_empty() {
                return Some(title.to_owned());
            }
        }
    }
    None
}

/// `GhCliMatch`, sessionAssetsModel.ts:730-737.
#[derive(Clone, Debug, PartialEq)]
pub struct GhCliMatch {
    pub kind: GhCliKind,
    pub subcommand: String,
    pub number: Option<u32>,
    pub url: Option<String>,
    pub repo_flag: Option<String>,
    pub title_flag: Option<String>,
}

/// `parseGhCliCommands`, sessionAssetsModel.ts:740-771: `gh pr|issue
/// <sub> …` invocations inside a command string.
pub fn parse_gh_cli_commands(command: &str) -> Vec<GhCliMatch> {
    const SUBCOMMANDS: &[&str] = &[
        "view", "checks", "diff", "edit", "merge", "ready", "reopen", "close", "review", "comment", "checkout",
        "create", "status",
    ];
    let mut out = Vec::new();
    let mut from = 0usize;
    while let Some(pos) = command[from..].find("gh ") {
        let at = from + pos;
        from = at + 3;
        // `\bgh\s+…` — a word boundary before `gh`.
        if at > 0
            && !command[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_whitespace() || matches!(c, '|' | ';' | '&' | '(' | '`'))
        {
            continue;
        }
        let rest = &command[at + 3..];
        let (kind, tail) = if let Some(t) = rest.strip_prefix("pr ") {
            (GhCliKind::Pr, t)
        } else if let Some(t) = rest.strip_prefix("issue ") {
            (GhCliKind::Issue, t)
        } else {
            continue;
        };
        // `<subcommand>\b` then the args up to a newline or separator
        // (sessionAssetsModel.ts:743).
        let sub_len = tail.chars().take_while(|c| c.is_alphanumeric()).map(char::len_utf8).sum::<usize>();
        let sub = &tail[..sub_len];
        if !SUBCOMMANDS.contains(&sub) {
            continue;
        }
        let args: String = tail[sub_len..].chars().take_while(|c| !matches!(c, '\n' | '|' | ';' | '&')).collect();
        let args = args.strip_suffix(')').unwrap_or(&args);
        let repo_flag = parse_repo_flag(args);
        let title_flag = parse_title_flag(args);
        let url = scan_bare_urls_collect(args).into_iter().next().map(|(_, u)| clean_matched_url(&u));
        let number = if url.is_none() && sub != "create" && sub != "status" {
            // Strip flags that take an argument, then a `#?123` word
            // (sessionAssetsModel.ts:756-762).
            strip_flag_args(args).find_number_after_space()
        } else {
            None
        };
        if url.is_none() && number.is_none() && sub != "create" {
            continue;
        }
        out.push(GhCliMatch { kind, subcommand: sub.to_owned(), number, url, repo_flag, title_flag });
    }
    out
}

fn scan_bare_urls_collect(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    scan_bare_urls(text, |start, url| out.push((start, url)));
    out
}

/// `(?:-R|--repo|--jq|-q|--template|-t|--json|--body|-b)(=|\s+)arg`,
/// sessionAssetsModel.ts:758.
fn strip_flag_args(args: &str) -> StrippedArgs {
    const FLAGS: &[&str] = &["-R", "--repo", "--jq", "-q", "--template", "-t", "--json", "--body", "-b"];
    let mut out = String::new();
    let mut skip_next = false;
    for word in split_words(args) {
        if skip_next {
            skip_next = false;
            continue;
        }
        if FLAGS.contains(&word.as_str()) {
            skip_next = true;
            continue;
        }
        if let Some((flag, _)) = word.split_once('=')
            && FLAGS.contains(&flag)
        {
            continue;
        }
        out.push(' ');
        out.push_str(&word);
    }
    StrippedArgs(out)
}

struct StrippedArgs(String);

impl StrippedArgs {
    /// `(?:^|\s)#?(\d+)\b`, sessionAssetsModel.ts:760.
    fn find_number_after_space(&self) -> Option<u32> {
        for word in self.0.split_whitespace() {
            let digits = word.strip_prefix('#').unwrap_or(word);
            let boundary_ok = digits.len() == word.len() - usize::from(word.starts_with('#'));
            if boundary_ok && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                return digits.parse().ok();
            }
        }
        None
    }
}

fn split_words(args: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for c in args.chars() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else {
                    cur.push(c);
                }
            }
            None => {
                if c == '"' || c == '\'' {
                    quote = Some(c);
                } else if c.is_whitespace() {
                    if !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                    }
                } else {
                    cur.push(c);
                }
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// `extractJsonMetadata`, sessionAssetsModel.ts:773-818: `(url, title,
/// state)` triples from JSON in tool outputs.
pub fn extract_json_metadata(output: &str) -> Vec<(String, Option<String>, Option<&'static str>)> {
    if !output.contains('{') || (!output.contains("/pull/") && !output.contains("/issues/")) {
        return Vec::new();
    }
    let trimmed = output.trim();
    let candidates: Vec<serde_json::Value> = if trimmed.starts_with('{') || trimmed.starts_with('[') {
        trimmed.parse().ok().into_iter().collect()
    } else {
        trimmed
            .split('\n')
            .filter_map(|line| {
                let s = line.trim();
                (s.starts_with('{') || s.starts_with('[')).then(|| s.parse().ok()).flatten()
            })
            .collect()
    };
    let mut results = Vec::new();
    for c in candidates {
        visit_json_meta(&c, 0, &mut results);
    }
    results
}

fn visit_json_meta(
    node: &serde_json::Value,
    depth: usize,
    out: &mut Vec<(String, Option<String>, Option<&'static str>)>,
) {
    if depth > 5 {
        return;
    }
    match node {
        serde_json::Value::Array(items) => {
            for item in items {
                visit_json_meta(item, depth + 1, out);
            }
        }
        serde_json::Value::Object(rec) => {
            let url = match rec.get("html_url") {
                Some(serde_json::Value::String(s)) => Some(s.clone()),
                _ => rec.get("url").and_then(|v| v.as_str()).filter(|u| looks_like_item_url(u)).map(str::to_owned),
            };
            if let Some(url) = url {
                let title = rec.get("title").and_then(|v| v.as_str()).map(|s| s.trim().to_owned());
                let merged = rec.get("merged") == Some(&serde_json::Value::Bool(true))
                    || rec.get("merged_at").and_then(|v| v.as_str()).is_some_and(|s| !s.is_empty());
                let draft = rec.get("draft") == Some(&serde_json::Value::Bool(true))
                    || rec.get("isDraft") == Some(&serde_json::Value::Bool(true));
                let state = normalize_state(rec.get("state").and_then(|v| v.as_str()), merged, draft);
                out.push((url, title, state));
            }
            for v in rec.values() {
                if matches!(v, serde_json::Value::Object(_) | serde_json::Value::Array(_)) {
                    visit_json_meta(v, depth + 1, out);
                }
            }
        }
        _ => {}
    }
}

/// `^https?://[^/]+/[^/]+/[^/]+/(?:pulls?|issues)/\d+`,
/// sessionAssetsModel.ts:802.
fn looks_like_item_url(url: &str) -> bool {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).unwrap_or(url);
    let segs: Vec<&str> = rest.split('/').collect();
    segs.len() >= 5
        && matches!(segs[3], "pull" | "pulls" | "issues")
        && !segs[4].is_empty()
        && segs[4].bytes().all(|b| b.is_ascii_digit())
}

/// `resolveTyped`, composerModel.ts:289-300.
fn resolve_typed(root: &str, rel: &str) -> String {
    let rel_norm = rel.replace('\\', "/");
    let joined = if rel_norm.starts_with('/') {
        rel_norm
    } else {
        format!("{}/{}", root.replace('\\', "/").trim_end_matches('/'), rel_norm)
    };
    let mut out: Vec<String> = Vec::new();
    for part in joined.split('/') {
        if part == ".." {
            // Never fold away a Windows drive (`C:`).
            if out.len() > 1 || !is_drive(out.first().map(String::as_str).unwrap_or("")) {
                out.pop();
            }
        } else if !part.is_empty() && part != "." {
            out.push(part.to_owned());
        }
    }
    let joined = out.join("/");
    if is_drive(&joined) { joined } else { format!("/{joined}") }
}

fn is_drive(seg: &str) -> bool {
    seg.len() == 2 && seg.as_bytes()[0].is_ascii_alphabetic() && seg.as_bytes()[1] == b':'
}

/// `relativeIfUnder`, sessionAssetsModel.ts:820-829.
fn relative_if_under(bases: &[&str], abs_path: &str) -> Option<String> {
    let norm = resolve_typed("", abs_path);
    for b in bases {
        if b.is_empty() {
            continue;
        }
        let base = resolve_typed(b, ".");
        if norm == base {
            return None;
        }
        if let Some(stripped) = norm.strip_prefix(&format!("{base}/")) {
            return Some(stripped.to_owned());
        }
    }
    None
}

/// `fileAsset`, sessionAssetsModel.ts:833-852.
fn file_asset(raw_path: &str, source: AssetSource, cwd: &str, bases: &[&str]) -> Option<SessionArtifact> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() || has_url_scheme(trimmed) {
        return None;
    }
    let abs = if trimmed.starts_with('/') { resolve_typed("", trimmed) } else { resolve_typed(cwd, trimmed) };
    if !is_artifact_candidate(&abs, source) {
        return None;
    }
    let name = basename(&abs);
    Some(SessionArtifact::File {
        key: format!("file:{abs}"),
        name: if name.is_empty() { abs.clone() } else { name.to_owned() },
        path: abs.clone(),
        rel: relative_if_under(bases, &abs),
        external_binary: EXTERNAL_BINARY_EXTENSIONS.contains(&ext_of(&abs).as_str()),
    })
}

/// `^[a-z][a-z\d+.-]*:`, sessionAssetsModel.ts:841.
fn has_url_scheme(text: &str) -> bool {
    let mut chars = text.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    for c in chars {
        if c == ':' {
            return true;
        }
        if !(c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')) {
            return false;
        }
    }
    false
}

/// `opensOtherShare`, paths.ts:63-65: the written text spells a share, or
/// the resolved path sits on a share `base` is not on.
fn opens_other_share(path: &str, written: &str, base: &str) -> bool {
    if written.starts_with("//") || written.starts_with("\\\\") {
        return true;
    }
    if !(path.starts_with("//") || path.starts_with("\\\\")) {
        return false;
    }
    let share = share_of(path);
    match share {
        None => true,
        Some(s) => share_of(base).is_none_or(|b| b != s),
    }
}

/// `shareOf`, paths.ts:41-45: `server/share` of a share path, lowercased;
/// `?`/`.` device paths name no server.
fn share_of(path: &str) -> Option<String> {
    let rest = path.strip_prefix("//").or_else(|| path.strip_prefix("\\\\"))?;
    let rest = rest
        .strip_prefix("?/UNC/")
        .or_else(|| rest.strip_prefix("?\\UNC\\"))
        .or_else(|| rest.strip_prefix("?/UNC\\"))
        .or_else(|| rest.strip_prefix("?\\UNC/"))
        .unwrap_or(rest);
    let mut parts = rest.splitn(3, ['/', '\\']);
    let server = parts.next()?;
    let share = parts.next()?;
    if server.is_empty() || share.is_empty() || server == "?" || server == "." {
        return None;
    }
    Some(format!("{}/{}", server.to_lowercase(), share.to_lowercase()))
}

/// The `PATH` line/col suffix of `fileHref` and `pathLink`,
/// conversation.ts:59/68: `:line[:col]` or `#Lline` closing the string.
fn split_line_suffix(decoded: &str) -> (&str, ()) {
    if let Some(pos) = decoded.find("#L") {
        let tail = &decoded[pos + 2..];
        if !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()) {
            return (&decoded[..pos], ());
        }
    }
    let mut idx = 0usize;
    while let Some(off) = decoded[idx..].find(':') {
        let at = idx + off;
        let tail = &decoded[at + 1..];
        let digits: String = tail.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            let line: u32 = digits.parse().unwrap_or(0);
            let after = &tail[digits.len()..];
            let col = after
                .strip_prefix(':')
                .map(|c| c.chars().take_while(|d| d.is_ascii_digit()).collect::<String>())
                .filter(|c| !c.is_empty())
                .and_then(|c| c.parse::<u32>().ok());
            let ends = match col {
                Some(c) => after == format!(":{c}"),
                None => digits.len() == tail.len(),
            };
            if ends {
                let _ = line;
                return (&decoded[..at], ());
            }
        }
        idx = at + 1;
    }
    (decoded, ())
}

/// `fileHref`, conversation.ts:54-83: a markdown link that names a file
/// (with an optional `:line[:col]` / `#Lline` suffix). Returns the path.
fn file_href(href: &str, cwd: &str) -> Option<String> {
    if href.is_empty() || href.starts_with('#') {
        return None;
    }
    let decoded = percent_decode(href);
    // `/C:/…` → `C:/…` (conversation.ts:63).
    let decoded = if decoded.len() >= 3
        && decoded.starts_with('/')
        && decoded.as_bytes()[1].is_ascii_alphabetic()
        && decoded.as_bytes()[2] == b':'
    {
        decoded[1..].to_owned()
    } else {
        decoded
    };
    let windows = decoded.len() >= 3
        && decoded.as_bytes()[0].is_ascii_alphabetic()
        && decoded.as_bytes()[1] == b':'
        && matches!(decoded.as_bytes()[2], b'/' | b'\\');
    if !windows && has_url_scheme(&decoded) {
        return None;
    }
    let (path_part, _) = split_line_suffix(&decoded);
    if path_part.is_empty() || decoded.chars().any(|c| (c as u32) < 32) {
        return None;
    }
    let path = if windows {
        path_part.replace('\\', "/")
    } else if path_part.starts_with('/') {
        path_part.to_owned()
    } else {
        format!("{}/{}", cwd.trim_end_matches('/'), path_part)
    };
    if opens_other_share(&path, path_part, cwd) {
        return None;
    }
    Some(path)
}

/// `pathLink`, conversation.ts:85-104: the file an inline code span names.
fn path_link(text: &str, cwd: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() || t.contains(char::is_whitespace) || t.contains("://") {
        return None;
    }
    let absolute = t.starts_with('/');
    let body = if absolute { &t[1..] } else { t };
    let (main, _) = split_line_suffix(body);
    let (rel, after_rel) = rel_path_match(main.strip_prefix("./").unwrap_or(main))?;
    let _ = after_rel;
    let path = if absolute { format!("/{rel}") } else { format!("{}/{}", cwd.trim_end_matches('/'), rel) };
    Some(path)
}

/// The `[\w.@-]+(?:\/[\w.@-]+)*\.[A-Za-z][A-Za-z0-9]*` head of `PATH`,
/// conversation.ts:59.
fn rel_path_match(main: &str) -> Option<(&str, &str)> {
    let segs: Vec<&str> = main.split('/').collect();
    let mut consumed = 0usize;
    for (i, seg) in segs.iter().enumerate() {
        let last = i == segs.len() - 1;
        if last {
            let dot = seg.rfind('.')?;
            let stem = &seg[..dot];
            let ext = &seg[dot + 1..];
            let ext_ok = ext.len() >= 2
                && ext.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                && ext.chars().skip(1).all(|c| c.is_ascii_alphanumeric());
            if stem.is_empty() || !valid_path_seg(stem) || !ext_ok {
                return None;
            }
            consumed += seg.len();
        } else {
            if seg.is_empty() || !valid_path_seg(seg) {
                return None;
            }
            consumed += seg.len() + 1;
        }
    }
    Some((&main[..consumed], &main[consumed..]))
}

fn valid_path_seg(seg: &str) -> bool {
    !seg.is_empty() && seg.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '@' | '-' | '_'))
}

/// What one entry says about the session's assets
/// (`Finding`, sessionAssetsModel.ts:864-882).
#[derive(Clone, Debug)]
enum Finding {
    Pr(PrFields, Option<String>, Option<&'static str>),
    Issue(IssueFields, bool, Option<String>, Option<&'static str>),
    Reference {
        kind: SessionReferenceKind,
        key: String,
        id_label: String,
        url: String,
        repo: String,
        title: Option<String>,
    },
    Website {
        key: String,
        url: String,
        fallback_title: String,
        label: Option<String>,
    },
    File(SessionArtifact),
}

#[derive(Clone, Debug)]
struct PrFields {
    key: String,
    host: String,
    repo: String,
    number: u32,
    id_label: String,
    url: String,
    github_repo: Option<String>,
}

#[derive(Clone, Debug)]
struct IssueFields {
    key: String,
    host: String,
    repo: String,
    number: Option<u32>,
    id_label: String,
    url: String,
    github_repo: Option<String>,
    fallback_title: Option<String>,
}

/// `ExtractAssetsOptions`, sessionAssetsModel.ts:892-899. Branch PRs ride
/// `ide_github::PullRequestSummary` (the host's `gh_pr_list` type).
pub struct ExtractAssetsOptions<'a> {
    pub task: &'a AgentTask,
    pub entries: Option<&'a [AgentEntry]>,
    pub remote_url: Option<String>,
    pub branch_pull_requests: &'a [ide_github::PullRequestSummary],
    pub remote_meta: Option<&'a HashMap<String, RemoteItemMeta>>,
    pub dismissed: Option<&'a HashSet<String>>,
}

/// `extractSessionAssets`, sessionAssetsModel.ts:901-1363. The TS WeakMap
/// entry cache (:890, :1292-1300) is not portable to owned entries; every
/// entry is read again on each call.
pub fn extract_session_assets(opts: ExtractAssetsOptions) -> SessionAssetsData {
    let remote = parse_remote_coordinates(opts.remote_url.as_deref());
    let default_github_repo = match remote {
        Some(r) if r.kind == RemoteKind::Github && r.host == "github.com" => Some(r.repo),
        _ => None,
    };
    // `[task.cwd, task.projectRoot ?? ""].filter(Boolean)`,
    // sessionAssetsModel.ts:911.
    let cwd = opts.task.cwd.to_string_lossy().into_owned();
    let bases: Vec<String> =
        [Some(cwd.clone()), opts.task.project_root.as_ref().map(|p| p.to_string_lossy().into_owned())]
            .into_iter()
            .flatten()
            .filter(|b| !b.is_empty())
            .collect();
    let bases: Vec<&str> = bases.iter().map(String::as_str).collect();

    let mut acc = AssetAccumulator::default();

    // Seed branch PRs first, sessionAssetsModel.ts:1195-1201.
    for bpr in opts.branch_pull_requests {
        let Some(ClassifiedUrl::Pr { key, host, repo, number, id_label, url, github_repo }) =
            classify_url(&bpr.url, false)
        else {
            continue;
        };
        let state = match bpr.state {
            ide_github::PrState::Merged => normalize_state(Some("merged"), false, false),
            ide_github::PrState::Closed => normalize_state(Some("closed"), false, bpr.is_draft),
            ide_github::PrState::Open => normalize_state(Some("open"), false, bpr.is_draft),
        }
        .unwrap_or(PR_STATE_OPEN);
        acc.touch_pr(
            PrFields { key, host, repo, number, id_label, url, github_repo },
            Some(bpr.title.clone()),
            Some(state),
        );
    }

    for entry in opts.entries.unwrap_or(&[]) {
        for finding in read_entry(entry, &cwd, &bases, default_github_repo.as_deref()) {
            acc.touch(finding);
        }
    }

    if let Some(meta) = opts.remote_meta {
        acc.apply_remote_meta(meta);
    }

    let keep = |key: &str| opts.dismissed.is_none_or(|d| !d.contains(key));

    let mut pull_requests: Vec<_> = acc.prs.values().filter(|p| keep(&p.item.key)).cloned().collect();
    pull_requests.sort_by_key(|t| std::cmp::Reverse(t.seq));
    let mut created_issues: Vec<_> = acc.created_issues.values().filter(|i| keep(&i.item.key)).cloned().collect();
    created_issues.sort_by_key(|t| std::cmp::Reverse(t.seq));
    let mut references: Vec<_> = acc.references.values().filter(|r| keep(&r.item.key)).cloned().collect();
    references.sort_by_key(|t| std::cmp::Reverse(t.seq));

    // Websites then files, each newest-first, sessionAssetsModel.ts:1349-1356.
    let mut websites: Vec<_> = acc.websites.values().filter(|w| keep(&w.key)).collect::<Vec<_>>();
    websites.sort_by_key(|w| std::cmp::Reverse(w.seq));
    let mut files: Vec<_> = acc.files.values().filter(|f| keep(f.asset.key())).collect::<Vec<_>>();
    files.sort_by_key(|f| std::cmp::Reverse(f.seq));
    let artifacts: Vec<SessionArtifact> = websites
        .into_iter()
        .map(|w| SessionArtifact::Website { key: w.key.clone(), title: w.title.clone(), url: w.url.clone() })
        .chain(files.into_iter().map(|f| f.asset.clone()))
        .collect();

    SessionAssetsData {
        pull_requests: pull_requests.into_iter().map(|t| t.item).collect(),
        created_issues: created_issues.into_iter().map(|t| t.item).collect(),
        references: references.into_iter().map(|t| t.item).collect(),
        artifacts,
    }
}

#[derive(Clone, Debug)]
struct Tracked<T> {
    item: T,
    seq: u32,
}

#[derive(Default)]
struct AssetAccumulator {
    seq: u32,
    prs: HashMap<String, Tracked<SessionPullRequest>>,
    created_issues: HashMap<String, Tracked<SessionIssue>>,
    references: HashMap<String, Tracked<SessionReference>>,
    websites: HashMap<String, TrackedWeb>,
    files: HashMap<String, TrackedFile>,
}

struct TrackedWeb {
    key: String,
    url: String,
    title: String,
    has_label: bool,
    seq: u32,
}

struct TrackedFile {
    asset: SessionArtifact,
    seq: u32,
}

impl AssetAccumulator {
    fn bump(&mut self) -> u32 {
        self.seq += 1;
        self.seq
    }

    /// `touchPr`, sessionAssetsModel.ts:924-952.
    fn touch_pr(&mut self, f: PrFields, title: Option<String>, state: Option<&'static str>) {
        let seq = self.bump();
        let clean_title = title.filter(|t| !t.trim().is_empty());
        if let Some(existing) = self.prs.get_mut(&f.key) {
            existing.seq = seq;
            if let Some(t) = &clean_title
                && (!existing.item.has_explicit_title || t.chars().count() > existing.item.title.chars().count())
            {
                existing.item.title = t.clone();
                existing.item.has_explicit_title = true;
            }
            if let Some(s) = state {
                existing.item.state = s;
                existing.item.has_explicit_state = true;
            }
            return;
        }
        self.prs.insert(
            f.key.clone(),
            Tracked {
                item: SessionPullRequest {
                    key: f.key,
                    host: f.host,
                    repo: f.repo.clone(),
                    number: f.number,
                    id_label: f.id_label,
                    title: clean_title.clone().unwrap_or_else(|| f.repo.clone()),
                    state: state.unwrap_or(PR_STATE_OPEN),
                    url: f.url,
                    github_repo: f.github_repo,
                    has_explicit_title: clean_title.is_some(),
                    has_explicit_state: state.is_some(),
                },
                seq,
            },
        );
    }

    /// `touchIssue`, sessionAssetsModel.ts:954-1010.
    fn touch_issue(&mut self, f: IssueFields, created: bool, title: Option<String>, state: Option<&'static str>) {
        let seq = self.bump();
        let clean_title = title.filter(|t| !t.trim().is_empty());
        if created || self.created_issues.contains_key(&f.key) {
            // Promote from `references` if it was seen before the create
            // completed (sessionAssetsModel.ts:957-959).
            let prev_ref = self.references.remove(&f.key).map(|t| t.item);
            if let Some(existing) = self.created_issues.get_mut(&f.key) {
                existing.seq = seq;
                if let Some(t) = &clean_title {
                    existing.item.title = t.clone();
                    existing.item.has_explicit_title = true;
                }
                if let Some(s) = state {
                    existing.item.state = s;
                    existing.item.has_explicit_state = true;
                }
                return;
            }
            let title = clean_title
                .clone()
                .or_else(|| prev_ref.as_ref().filter(|p| p.has_explicit_title).map(|p| p.title.clone()))
                .or(f.fallback_title.clone())
                .unwrap_or_else(|| f.repo.clone());
            let has_explicit_title = clean_title.is_some() || prev_ref.as_ref().is_some_and(|p| p.has_explicit_title);
            let resolved_state = state.or(prev_ref.as_ref().and_then(|p| p.state)).unwrap_or(ISSUE_STATE_OPEN);
            let has_explicit_state = state.is_some() || prev_ref.as_ref().is_some_and(|p| p.has_explicit_state);
            let seq = self.bump();
            self.created_issues.insert(
                f.key.clone(),
                Tracked {
                    item: SessionIssue {
                        key: f.key,
                        host: f.host,
                        repo: f.repo.clone(),
                        number: f.number,
                        id_label: f.id_label,
                        title,
                        state: resolved_state,
                        url: f.url,
                        github_repo: f.github_repo,
                        has_explicit_title,
                        has_explicit_state,
                    },
                    seq,
                },
            );
            return;
        }
        if let Some(existing) = self.references.get_mut(&f.key) {
            existing.seq = seq;
            if let Some(t) = &clean_title
                && (!existing.item.has_explicit_title || t.chars().count() > existing.item.title.chars().count())
            {
                existing.item.title = t.clone();
                existing.item.has_explicit_title = true;
            }
            if let Some(s) = state {
                existing.item.state = Some(s);
                existing.item.has_explicit_state = true;
            }
            return;
        }
        let github_issue = match (&f.github_repo, f.number) {
            (Some(repo), Some(number)) => Some((repo.clone(), number)),
            _ => None,
        };
        self.references.insert(
            f.key.clone(),
            Tracked {
                item: SessionReference {
                    key: f.key,
                    kind: SessionReferenceKind::Issue,
                    id_label: f.id_label,
                    title: clean_title.clone().or(f.fallback_title.clone()).unwrap_or_else(|| f.repo.clone()),
                    state: state.or(Some(ISSUE_STATE_OPEN)),
                    url: f.url,
                    repo: f.repo,
                    github_issue,
                    has_explicit_title: clean_title.is_some(),
                    has_explicit_state: state.is_some(),
                },
                seq,
            },
        );
    }

    /// `touchOtherReference`, sessionAssetsModel.ts:1012-1041.
    fn touch_other_reference(
        &mut self,
        kind: SessionReferenceKind,
        key: String,
        id_label: String,
        url: String,
        repo: String,
        title: Option<String>,
    ) {
        let seq = self.bump();
        let clean_title = title.filter(|t| !t.trim().is_empty());
        if let Some(existing) = self.references.get_mut(&key) {
            existing.seq = seq;
            if let Some(t) = &clean_title
                && !existing.item.has_explicit_title
            {
                existing.item.title = t.clone();
                existing.item.has_explicit_title = true;
            }
            return;
        }
        self.references.insert(
            key.clone(),
            Tracked {
                item: SessionReference {
                    key,
                    kind,
                    id_label,
                    title: clean_title.unwrap_or_else(|| repo.clone()),
                    state: None,
                    url,
                    repo,
                    github_issue: None,
                    has_explicit_title: false,
                    has_explicit_state: true,
                },
                seq,
            },
        );
    }

    /// `touchWebsite`, sessionAssetsModel.ts:1043-1062.
    fn touch_website(&mut self, key: String, url: String, fallback_title: String, label: Option<String>) {
        let seq = self.bump();
        let clean_label = meaningful_label(label.as_deref(), None);
        if let Some(existing) = self.websites.get_mut(&key) {
            existing.seq = seq;
            if let Some(l) = clean_label
                && (!existing.has_label || l.chars().count() > existing.title.chars().count())
            {
                existing.title = l;
                existing.has_label = true;
            }
            return;
        }
        self.websites.insert(
            key.clone(),
            TrackedWeb {
                key,
                url,
                has_label: clean_label.is_some(),
                title: clean_label.unwrap_or(fallback_title),
                seq,
            },
        );
    }

    /// `touchFile`, sessionAssetsModel.ts:1064-1071.
    fn touch_file(&mut self, asset: SessionArtifact) {
        let seq = self.bump();
        let key = asset.key().to_owned();
        if let Some(existing) = self.files.get_mut(&key) {
            existing.seq = seq;
            return;
        }
        self.files.insert(key, TrackedFile { asset, seq });
    }

    fn touch(&mut self, finding: Finding) {
        match finding {
            Finding::Pr(f, title, state) => self.touch_pr(f, title, state),
            Finding::Issue(f, created, title, state) => self.touch_issue(f, created, title, state),
            Finding::Reference { kind, key, id_label, url, repo, title } => {
                self.touch_other_reference(kind, key, id_label, url, repo, title);
            }
            Finding::Website { key, url, fallback_title, label } => {
                self.touch_website(key, url, fallback_title, label);
            }
            Finding::File(asset) => self.touch_file(asset),
        }
    }

    /// The live `gh api` enrichment pass, sessionAssetsModel.ts:1302-1340.
    fn apply_remote_meta(&mut self, meta: &HashMap<String, RemoteItemMeta>) {
        for pr in self.prs.values_mut() {
            let Some(m) = meta.get(&pr.item.key) else { continue };
            if let Some(t) = &m.title {
                pr.item.title = t.clone();
                pr.item.has_explicit_title = true;
            }
            if let Some(s) = &m.state {
                pr.item.state = pr_state_of(s);
                pr.item.has_explicit_state = true;
            }
        }
        for issue in self.created_issues.values_mut() {
            let Some(m) = meta.get(&issue.item.key) else { continue };
            if let Some(t) = &m.title {
                issue.item.title = t.clone();
                issue.item.has_explicit_title = true;
            }
            if let Some(s) = m.state.as_ref().filter(|s| matches!(s.as_str(), ISSUE_STATE_OPEN | ISSUE_STATE_CLOSED)) {
                issue.item.state = issue_state_of(s);
                issue.item.has_explicit_state = true;
            }
        }
        for r in self.references.values_mut() {
            let Some(m) = meta.get(&r.item.key) else { continue };
            if let Some(t) = &m.title {
                r.item.title = t.clone();
                r.item.has_explicit_title = true;
            }
            if let Some(s) = m.state.as_ref().filter(|s| matches!(s.as_str(), ISSUE_STATE_OPEN | ISSUE_STATE_CLOSED)) {
                r.item.state = Some(issue_state_of(s));
                r.item.has_explicit_state = true;
            }
        }
    }
}

/// A remote state string clamped to the PR states (unknowns read open,
/// matching the store's default).
fn pr_state_of(s: &str) -> &'static str {
    match s {
        PR_STATE_MERGED => PR_STATE_MERGED,
        PR_STATE_DRAFT => PR_STATE_DRAFT,
        PR_STATE_CLOSED => PR_STATE_CLOSED,
        _ => PR_STATE_OPEN,
    }
}

fn issue_state_of(s: &str) -> &'static str {
    match s {
        ISSUE_STATE_CLOSED => ISSUE_STATE_CLOSED,
        _ => ISSUE_STATE_OPEN,
    }
}

/// `readEntry`, sessionAssetsModel.ts:1203-1268: what one entry says, in
/// the order it says it.
fn read_entry(entry: &AgentEntry, cwd: &str, bases: &[&str], default_github_repo: Option<&str>) -> Vec<Finding> {
    let mut found: Vec<Finding> = Vec::new();
    let found_file = |path: &str, source: AssetSource, found: &mut Vec<Finding>| {
        if let Some(asset) = file_asset(path, source, cwd, bases) {
            found.push(Finding::File(asset));
        }
    };
    // `ingestUrl`, sessionAssetsModel.ts:1080-1139.
    let mut ingest_url = |raw_url: &str,
                          label: Option<String>,
                          allow_websites: bool,
                          allow_loopback: bool,
                          created_issue: bool,
                          found: &mut Vec<Finding>| {
        let Some(classified) = classify_url(raw_url, allow_loopback) else { return };
        match classified {
            ClassifiedUrl::Pr { key, host, repo, number, url, github_repo, id_label } => {
                let title = meaningful_label(label.as_deref(), Some(&id_label));
                found.push(Finding::Pr(PrFields { key, host, repo, number, id_label, url, github_repo }, title, None));
            }
            ClassifiedUrl::Issue { key, host, repo, number, url, github_repo, fallback_title, id_label } => {
                let title = meaningful_label(label.as_deref(), Some(&id_label));
                found.push(Finding::Issue(
                    IssueFields { key, host, repo, number, id_label, url, github_repo, fallback_title },
                    created_issue,
                    title,
                    None,
                ));
            }
            ClassifiedUrl::Discussion { key, repo, id_label, url } => {
                found.push(Finding::Reference {
                    kind: SessionReferenceKind::Discussion,
                    key,
                    id_label,
                    url,
                    repo,
                    title: None,
                });
            }
            ClassifiedUrl::Commit { key, repo, id_label, url } => {
                found.push(Finding::Reference {
                    kind: SessionReferenceKind::Commit,
                    key,
                    id_label,
                    url,
                    repo,
                    title: None,
                });
            }
            ClassifiedUrl::Website { key, url, fallback_title } => {
                if allow_websites {
                    found.push(Finding::Website { key, url, fallback_title, label });
                }
            }
        }
    };
    // `ingestProse`, sessionAssetsModel.ts:1172-1193.
    let ingest_prose = |text: &str, found: &mut Vec<Finding>| {
        let prose = strip_fenced_code(text);
        for (url, label) in extract_links(&prose) {
            ingest_url(&url, label, true, true, false, found);
        }
        // Markdown relative/absolute file links, sessionAssetsModel.ts:1177-1180.
        scan_markdown_file_links(&prose, cwd, |path, found| found_file(&path, AssetSource::Mention, found));
        // `@file` mentions, sessionAssetsModel.ts:1182-1187.
        for (kind, value) in message_tokens(&prose) {
            if !matches!(kind, MessageToken::File) {
                continue;
            }
            if let Some(m) = parse_mention(&value)
                && !m.dir
            {
                found_file(&m.rel, AssetSource::Mention, found);
            }
        }
        // Inline code spans naming an artifact file, sessionAssetsModel.ts:1188-1192.
        for span in code_spans(&prose) {
            if let Some(path) = path_link(&span, cwd) {
                found_file(&path, AssetSource::Mention, found);
            }
        }
    };
    match entry {
        AgentEntry::User { text, attachments, images, .. } => {
            ingest_prose(text, &mut found);
            // Attachments minus the images, sessionAssetsModel.ts:1206-1208.
            let attached = attachments.len().saturating_sub(images.len());
            for a in attachments.iter().take(attached) {
                found_file(a, AssetSource::Mention, &mut found);
            }
        }
        AgentEntry::Agent { text } | AgentEntry::Message { text, .. } => {
            ingest_prose(text, &mut found);
        }
        AgentEntry::Subagent { prompt, reply, .. } => {
            if let Some(p) = prompt {
                ingest_prose(p, &mut found);
            }
            if let Some(r) = reply {
                ingest_prose(r, &mut found);
            }
        }
        AgentEntry::Tool { title, kind, locations, output, diffs, .. } => {
            let edited = kind == "edit" || kind == "move" || !diffs.is_empty();
            for diff in diffs {
                found_file(&diff.path.to_string_lossy(), AssetSource::Edit, &mut found);
            }
            if edited || kind == "read" {
                let source = if edited { AssetSource::Edit } else { AssetSource::Read };
                for loc in locations {
                    found_file(&loc.to_string_lossy(), source, &mut found);
                }
            }
            if kind == "fetch" {
                for (url, label) in extract_links(title) {
                    ingest_url(&url, label, true, false, false, &mut found);
                }
            }
            if kind == "execute" {
                // `gh …` invocations, sessionAssetsModel.ts:1231-1260.
                let cli_matches = parse_gh_cli_commands(title);
                let creates_pr =
                    cli_matches.iter().find(|c| matches!(c.kind, GhCliKind::Pr) && c.subcommand == "create").cloned();
                let creates_issue = cli_matches
                    .iter()
                    .find(|c| matches!(c.kind, GhCliKind::Issue) && c.subcommand == "create")
                    .cloned();
                for cli in &cli_matches {
                    if let Some(url) = &cli.url {
                        ingest_url(
                            url,
                            cli.title_flag.clone(),
                            false,
                            false,
                            matches!(cli.kind, GhCliKind::Issue) && cli.subcommand == "create",
                            &mut found,
                        );
                        continue;
                    }
                    let target_repo = cli.repo_flag.clone().or_else(|| default_github_repo.map(str::to_owned));
                    if let (Some(number), Some(repo)) = (cli.number, target_repo) {
                        let url = match cli.kind {
                            GhCliKind::Pr => format!("https://github.com/{repo}/pull/{number}"),
                            GhCliKind::Issue => format!("https://github.com/{repo}/issues/{number}"),
                        };
                        ingest_url(&url, cli.title_flag.clone(), false, false, false, &mut found);
                    }
                }
                if let Some(output) = output {
                    ingest_tool_output(
                        output,
                        IngestedCreate {
                            created_issue: creates_issue.is_some(),
                            issue_title: creates_issue.as_ref().and_then(|c| c.title_flag.clone()),
                            link_label: creates_pr
                                .as_ref()
                                .or(creates_issue.as_ref())
                                .and_then(|c| c.title_flag.clone()),
                        },
                        &mut found,
                        &mut ingest_url,
                    );
                }
                return found;
            }
            // Other tools: links in the title, JSON in the output
            // (sessionAssetsModel.ts:1262-1266).
            for (url, label) in extract_links(title) {
                ingest_url(&url, label, false, false, false, &mut found);
            }
            if let Some(output) = output {
                ingest_tool_output(output, IngestedCreate::default(), &mut found, &mut ingest_url);
            }
        }
        _ => {}
    }
    found
}

/// What a `gh … create` command announced
/// (`created`, sessionAssetsModel.ts:1141-1149).
#[derive(Default)]
struct IngestedCreate {
    created_issue: bool,
    issue_title: Option<String>,
    link_label: Option<String>,
}

type IngestUrl<'a> = &'a mut dyn FnMut(&str, Option<String>, bool, bool, bool, &mut Vec<Finding>);

/// `ingestToolOutput`, sessionAssetsModel.ts:1141-1170.
fn ingest_tool_output(output: &str, created: IngestedCreate, found: &mut Vec<Finding>, ingest_url: IngestUrl) {
    for (url, title, state) in extract_json_metadata(output) {
        match classify_url(&url, false) {
            Some(ClassifiedUrl::Pr { key, host, repo, number, id_label, url, github_repo }) => {
                found.push(Finding::Pr(PrFields { key, host, repo, number, id_label, url, github_repo }, title, state));
            }
            Some(ClassifiedUrl::Issue { key, host, repo, number, id_label, url, github_repo, .. }) => {
                // sessionAssetsModel.ts:1155: closed stays closed, any
                // other state reads open.
                let state = match state {
                    Some(ISSUE_STATE_CLOSED) => Some(ISSUE_STATE_CLOSED),
                    Some(_) => Some(ISSUE_STATE_OPEN),
                    None => None,
                };
                found.push(Finding::Issue(
                    IssueFields { key, host, repo, number, id_label, url, github_repo, fallback_title: None },
                    created.created_issue,
                    title.or(created.issue_title.clone()),
                    state,
                ));
            }
            _ => {}
        }
    }
    for (url, label) in extract_links(output) {
        // Websites only when a dashboard/doc URL, sessionAssetsModel.ts:1165.
        let allow_websites = is_dashboard_or_doc_url(&url);
        ingest_url(
            &url,
            label.or_else(|| created.link_label.clone()),
            allow_websites,
            false,
            created.created_issue,
            found,
        );
    }
}

/// `\[([^\][\n]{1,200})\]\(\s*([^)\s]+)\s*\)`, sessionAssetsModel.ts:1178:
/// markdown links whose target names a file.
fn scan_markdown_file_links(text: &str, cwd: &str, mut emit: impl FnMut(String, &mut Vec<Finding>)) {
    let mut i = 0usize;
    while i < text.len() {
        if !text.is_char_boundary(i) || text.as_bytes()[i] != b'[' {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let label_start = i + 1;
        let mut j = label_start;
        let mut label_len = 0usize;
        while j < text.len() {
            let c = text[j..].chars().next().unwrap();
            if c == ']' || c == '[' || c == '\n' || label_len >= 200 {
                break;
            }
            label_len += 1;
            j += c.len_utf8();
        }
        if j >= text.len() || label_len == 0 || !text[j..].starts_with(']') || !text[j + 1..].starts_with('(') {
            i += 1;
            continue;
        }
        let after_open = j + 2;
        let mut k = after_open;
        let mut href: Option<String> = None;
        while k < text.len() {
            let c = text[k..].chars().next().unwrap();
            if c.is_whitespace() {
                k += c.len_utf8();
                continue;
            }
            if c == ')' {
                break;
            }
            let start = k;
            while k < text.len() {
                let c = text[k..].chars().next().unwrap();
                if c.is_whitespace() || c == ')' {
                    break;
                }
                k += c.len_utf8();
            }
            // `\s*\)` after the target, conversation.ts's shape.
            let mut close = k;
            while close < text.len() && text[close..].chars().next().is_some_and(char::is_whitespace) {
                close += text[close..].chars().next().unwrap().len_utf8();
            }
            if text[close..].starts_with(')') {
                href = Some(text[start..k].to_owned());
                k = close + 1;
            }
            break;
        }
        if let Some(href) = href
            && let Some(path) = file_href(&href, cwd)
        {
            emit(path, &mut Vec::new());
        }
        i = k.max(i + 1);
    }
}

/// Inline code spans, sessionAssetsModel.ts:1189: `` `…` `` of 3-240 chars.
fn code_spans(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < text.len() {
        if !text.is_char_boundary(i) || text.as_bytes()[i] != b'`' {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let start = i + 1;
        let Some(end) = text[start..].find('`') else { break };
        let span = &text[start..start + end];
        let span_len = span.chars().count();
        if (3..=240).contains(&span_len) && !span.contains('\n') {
            out.push(span.to_owned());
        }
        i = start + end + 1;
    }
    out
}

// Host bridges.

/// `refreshExternalSessions`, store.ts:1710: sessions on this machine no
/// task holds yet, newest first (`agent_external_sessions`, ops/agent.rs:521).
pub async fn fetch_external_sessions(host: &Host, window: &str) -> IdeResult<Vec<ExternalSession>> {
    ide_host::ops::agent::agent_external_sessions(host, window).await
}

/// `importOne`, store.ts:1745 (`agent_import_session`, ops/agent.rs:529).
pub async fn import_external_session(
    host: Arc<Host>,
    window: &str,
    provider: &str,
    session_id: &str,
) -> IdeResult<AgentTask> {
    ide_host::ops::agent::agent_import_session(&host, window, provider.to_owned(), session_id.to_owned()).await
}

/// `forkOne`, store.ts:1755 (`agent_fork_session`, ops/agent.rs:543).
pub async fn fork_external_session(
    host: Arc<Host>,
    window: &str,
    provider: &str,
    session_id: &str,
    cwd: &str,
) -> IdeResult<AgentTask> {
    ide_host::ops::agent::agent_fork_session(&host, window, provider.to_owned(), session_id.to_owned(), cwd.to_owned())
        .await
}

/// `externalKey`, store.ts:1752.
pub fn external_key(provider: &str, session_id: &str) -> String {
    format!("{provider}:{session_id}")
}

/// `changeDiffData`'s base read, ChangesTab.tsx:647: `agent_base_text`
/// with `lastTurn` when the diff scope is the last turn, else the task's
/// start (`agent_base_text`, ops/agent.rs:909).
pub async fn base_text(
    host: Arc<Host>,
    window: &str,
    task: &str,
    path: &str,
    last_turn: bool,
) -> IdeResult<Option<String>> {
    let view = last_turn.then_some(AgentChangesView::LastTurn);
    ide_host::ops::agent::agent_base_text(&host, window, task.to_owned(), path.into(), view).await
}

/// `MAX_GH_META`, SessionAssets.tsx:55.
const MAX_GH_META: usize = 500;

/// The shared per-process `gh api` cache, SessionAssets.tsx:56-58:
/// resolved metadata, insertion-ordered for the eviction.
type GhMetaCache = std::sync::Mutex<(Vec<String>, HashMap<String, RemoteItemMeta>)>;

fn gh_meta_cache() -> &'static GhMetaCache {
    static CACHE: OnceLock<GhMetaCache> = OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new((Vec::new(), HashMap::new())))
}

/// `parseGhItemResponse`, SessionAssets.tsx:73-99.
pub fn parse_gh_item_response(raw: &str, kind: GhCliKind) -> Option<RemoteItemMeta> {
    let data: serde_json::Value = serde_json::from_str(raw).ok()?;
    let title = data.get("title").and_then(|v| v.as_str()).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    let raw_state = data.get("state").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
    let state = match kind {
        GhCliKind::Pr => {
            let merged = data.get("merged") == Some(&serde_json::Value::Bool(true))
                || data.get("merged_at").and_then(|v| v.as_str()).is_some_and(|s| !s.is_empty());
            let draft = data.get("draft") == Some(&serde_json::Value::Bool(true));
            if merged {
                Some(PR_STATE_MERGED)
            } else if draft {
                Some(PR_STATE_DRAFT)
            } else {
                match raw_state.as_str() {
                    "closed" => Some(PR_STATE_CLOSED),
                    "open" => Some(PR_STATE_OPEN),
                    _ => None,
                }
            }
        }
        GhCliKind::Issue => match raw_state.as_str() {
            "closed" => Some(ISSUE_STATE_CLOSED),
            "open" => Some(ISSUE_STATE_OPEN),
            _ => None,
        },
    };
    (title.is_some() || state.is_some()).then(|| RemoteItemMeta { title, state: state.map(str::to_owned) })
}

/// `fetchGithubMeta`, SessionAssets.tsx:101-133: `gh api` per item
/// (`repos/{repo}/{pulls|issues}/{number}`), cached, oldest evicted past
/// `MAX_GH_META`.
pub async fn fetch_github_meta(
    host: Arc<Host>,
    window: &str,
    repo_root: Option<std::path::PathBuf>,
    github_repo: &str,
    kind: GhCliKind,
    number: u32,
) -> Option<RemoteItemMeta> {
    let cache_key = format!("{}/{kind:?}:{number}", github_repo.to_lowercase());
    if let Ok(cache) = gh_meta_cache().lock()
        && let Some(meta) = cache.1.get(&cache_key)
    {
        return Some(meta.clone());
    }
    let request = ide_github::GhApiRequest {
        method: "GET".to_owned(),
        endpoint: format!("repos/{github_repo}/{}/{number}", kind.segment()),
        body: None,
        paginate: false,
        host: None,
    };
    let meta = ide_host::ops::github::gh_api(&host, window, repo_root, request)
        .await
        .ok()
        .and_then(|text| parse_gh_item_response(&text, kind));
    if let Ok(mut cache) = gh_meta_cache().lock() {
        if cache.0.len() >= MAX_GH_META
            && let Some(oldest) = cache.0.first().cloned()
        {
            cache.0.remove(0);
            cache.1.remove(&oldest);
        }
        if let Some(m) = &meta {
            cache.0.push(cache_key.clone());
            cache.1.insert(cache_key, m.clone());
        }
    }
    meta
}

/// The history popup's external rows cap, AgentsView.tsx:909.
pub const EXTERNAL_ROW_CAP: usize = 50;

#[cfg(test)]
mod tests {
    use super::*;

    fn user(text: &str) -> AgentEntry {
        AgentEntry::User {
            text: text.to_owned(),
            attachments: Vec::new(),
            images: Vec::new(),
            sent_ms: None,
            done_ms: None,
            steered: false,
            recovery: None,
            retry_attempt: None,
            turn_summary: None,
        }
    }

    #[test]
    fn is_feature_branch_matches_ts() {
        assert!(is_feature_branch(Some("feature/x")));
        assert!(!is_feature_branch(None));
        assert!(!is_feature_branch(Some("main")));
        assert!(!is_feature_branch(Some("Master")));
        assert!(!is_feature_branch(Some("a4f91c2")));
        assert!(!is_feature_branch(Some("a4f91c2aa66bb44cc77dd8899ee")));
    }

    #[test]
    fn parse_remote_coordinates_shapes() {
        let https = parse_remote_coordinates(Some("https://github.com/owner/repo.git")).unwrap();
        assert_eq!(https.host, "github.com");
        assert_eq!(https.repo, "owner/repo");
        assert_eq!(https.kind, RemoteKind::Github);

        let scp = parse_remote_coordinates(Some("git@github.com:owner/repo.git")).unwrap();
        assert_eq!(scp.repo, "owner/repo");

        let alias = parse_remote_coordinates(Some("git@github-personal:owner/repo.git")).unwrap();
        assert_eq!(alias.host, "github.com");

        assert!(parse_remote_coordinates(Some("not a remote")).is_none());
        assert!(parse_remote_coordinates(Some("https://github.com/onlyrepo")).is_none());
    }

    #[test]
    fn clean_matched_url_strips_punctuation_keeps_parens() {
        assert_eq!(clean_matched_url("https://x.com/a."), "https://x.com/a");
        assert_eq!(clean_matched_url("https://x.com/a)."), "https://x.com/a");
        assert_eq!(clean_matched_url("https://x.com/a(b))."), "https://x.com/a(b)");
    }

    #[test]
    fn extract_links_markdown_and_bare() {
        let links = extract_links("see [The fix](https://x.com/pull/1) and https://y.com/b.");
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].1.as_deref(), Some("The fix"));
        assert_eq!(links[1].1, None);
        assert_eq!(links[1].0, "https://y.com/b");
    }

    #[test]
    fn classify_url_kinds() {
        match classify_url("https://github.com/o/r/pull/12", false) {
            Some(ClassifiedUrl::Pr { key, number, id_label, github_repo, .. }) => {
                assert_eq!(key, "pr:github.com/o/r#12");
                assert_eq!(number, 12);
                assert_eq!(id_label, "#12");
                assert_eq!(github_repo.as_deref(), Some("o/r"));
            }
            other => panic!("{other:?}"),
        }
        // `012` normalizes to `12`, sessionAssetsModel.ts:433.
        match classify_url("https://github.com/o/r/issues/0031", false) {
            Some(ClassifiedUrl::Issue { number, .. }) => assert_eq!(number, Some(31)),
            other => panic!("{other:?}"),
        }
        match classify_url("https://github.com/o/r/commit/a4f91c2aa66bb44", false) {
            Some(ClassifiedUrl::Commit { id_label, .. }) => assert_eq!(id_label, "a4f91c2"),
            other => panic!("{other:?}"),
        }
        match classify_url("https://github.com/o/r/discussions/309", false) {
            Some(ClassifiedUrl::Discussion { id_label, .. }) => assert_eq!(id_label, "#309"),
            other => panic!("{other:?}"),
        }
        assert!(classify_url("https://github.com/o/r/pull/12/", false).is_some());
        // Bare repo root is not a website artifact, sessionAssetsModel.ts:478.
        assert!(classify_url("https://github.com/o/r", false).is_none());
        assert!(classify_url("https://crates.io/crates/regex", false).is_none());
        assert!(classify_url("http://127.0.0.1:8080/x", false).is_none());
        assert!(classify_url("http://127.0.0.1:8080/x", true).is_some());
        // Linear, sessionAssetsModel.ts:482-500.
        match classify_url("https://linear.app/ws/issue/ENG-123/some-slug", false) {
            Some(ClassifiedUrl::Issue { id_label, number, fallback_title, .. }) => {
                assert_eq!(id_label, "ENG-123");
                assert_eq!(number, None);
                assert_eq!(fallback_title.as_deref(), Some("some slug"));
            }
            other => panic!("{other:?}"),
        }
        match classify_url("https://example.com/deep/path", false) {
            Some(ClassifiedUrl::Website { key, fallback_title, .. }) => {
                assert_eq!(key, "web:https://example.com/deep/path");
                assert_eq!(fallback_title, "example.com/deep/path");
            }
            other => panic!("{other:?}"),
        }
        // GitLab MR, sessionAssetsModel.ts:422.
        match classify_url("https://gitlab.com/group/proj/-/merge_requests/7", false) {
            Some(ClassifiedUrl::Pr { id_label, github_repo, .. }) => {
                assert_eq!(id_label, "!7");
                assert_eq!(github_repo, None);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn parse_gh_cli_commands_shapes() {
        let m = parse_gh_cli_commands("gh pr view 12");
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].subcommand, "view");
        assert_eq!(m[0].number, Some(12));

        let m = parse_gh_cli_commands("gh issue view --repo o/r --jq .number 45");
        assert_eq!(m[0].number, Some(45));
        assert_eq!(m[0].repo_flag.as_deref(), Some("o/r"));

        let m = parse_gh_cli_commands(r#"gh pr create -t "A title""#);
        assert_eq!(m[0].subcommand, "create");
        assert_eq!(m[0].title_flag.as_deref(), Some("A title"));
        assert_eq!(m[0].number, None);

        let m = parse_gh_cli_commands("gh issue view https://github.com/o/r/issues/9");
        assert_eq!(m[0].url.as_deref(), Some("https://github.com/o/r/issues/9"));
    }

    #[test]
    fn meaningful_label_filters() {
        assert_eq!(meaningful_label(Some("here"), None), None);
        assert_eq!(meaningful_label(Some("https://x.com"), None), None);
        assert_eq!(meaningful_label(Some("#123"), Some("#123")), None);
        assert_eq!(meaningful_label(Some("PR #123"), Some("#123")), None);
        assert_eq!(meaningful_label(Some("Fix the login flow"), None).as_deref(), Some("Fix the login flow"));
        assert_eq!(meaningful_label(Some("#123: Fix the login"), Some("#123")).as_deref(), Some("Fix the login"));
    }

    #[test]
    fn strip_fenced_code_removes_closed_blocks() {
        let text = "before\n```js\nhttp://x.com\n```\nafter";
        assert_eq!(strip_fenced_code(text), "before\n\n\n\nafter");
        let unclosed = "a\n```js\nb";
        assert_eq!(strip_fenced_code(unclosed), unclosed);
    }

    #[test]
    fn extract_json_metadata_finds_items() {
        let out = r#"{"html_url":"https://github.com/o/r/pull/3","title":"T","state":"open"}"#;
        let items = extract_json_metadata(out);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].0, "https://github.com/o/r/pull/3");
        let merged = r#"{"url":"https://github.com/o/r/pull/4","merged_at":"2024-01-01"}"#;
        assert_eq!(extract_json_metadata(merged)[0].2, Some(PR_STATE_MERGED));
    }

    #[test]
    fn file_asset_shapes() {
        let a = file_asset("docs/report.md", AssetSource::Mention, "/w", &["/w"]).unwrap();
        match a {
            SessionArtifact::File { key, rel, external_binary, path, .. } => {
                assert_eq!(key, "file:/w/docs/report.md");
                assert_eq!(rel.as_deref(), Some("docs/report.md"));
                assert!(!external_binary);
                assert_eq!(path, "/w/docs/report.md");
            }
            other => panic!("{other:?}"),
        }
        // Reads of boilerplate never count, sessionAssetsModel.ts:694.
        assert!(file_asset("/w/README.md", AssetSource::Read, "/w", &["/w"]).is_none());
        // Edits of boilerplate do, sessionAssetsModel.ts:692.
        assert!(file_asset("/w/README.md", AssetSource::Edit, "/w", &["/w"]).is_some());
        assert!(file_asset("https://x.com", AssetSource::Mention, "/w", &["/w"]).is_none());
    }

    #[test]
    fn extract_session_assets_orders_and_filters() {
        let entries = vec![user("see https://github.com/o/r/pull/12"), user("also https://example.com/page")];
        let task = crate::agents::model::test_task("t", ide_agent::AgentStatus::Ready);
        let data = extract_session_assets(ExtractAssetsOptions {
            task: &task,
            entries: Some(&entries),
            remote_url: None,
            branch_pull_requests: &[],
            remote_meta: None,
            dismissed: None,
        });
        assert_eq!(data.pull_requests.len(), 1);
        assert_eq!(data.pull_requests[0].number, 12);
        assert_eq!(data.artifacts.len(), 1);

        // `dismissed` filters, sessionAssetsModel.ts:1342.
        let mut dismissed = HashSet::new();
        dismissed.insert("pr:github.com/o/r#12".to_owned());
        let data = extract_session_assets(ExtractAssetsOptions {
            task: &task,
            entries: Some(&entries),
            remote_url: None,
            branch_pull_requests: &[],
            remote_meta: None,
            dismissed: Some(&dismissed),
        });
        assert!(data.pull_requests.is_empty());
    }

    #[test]
    fn remote_meta_enriches() {
        let entries = vec![user("https://github.com/o/r/pull/12")];
        let task = crate::agents::model::test_task("t", ide_agent::AgentStatus::Ready);
        let mut meta = HashMap::new();
        meta.insert(
            "pr:github.com/o/r#12".to_owned(),
            RemoteItemMeta { title: Some("Real title".to_owned()), state: Some(PR_STATE_MERGED.to_owned()) },
        );
        let data = extract_session_assets(ExtractAssetsOptions {
            task: &task,
            entries: Some(&entries),
            remote_url: None,
            branch_pull_requests: &[],
            remote_meta: Some(&meta),
            dismissed: None,
        });
        assert_eq!(data.pull_requests[0].title, "Real title");
        assert_eq!(data.pull_requests[0].state, PR_STATE_MERGED);
        assert!(data.pull_requests[0].has_explicit_title);
    }

    #[test]
    fn parse_gh_item_response_states() {
        assert_eq!(
            parse_gh_item_response(r#"{"title":"T","state":"open","merged":true}"#, GhCliKind::Pr)
                .unwrap()
                .state
                .as_deref(),
            Some(PR_STATE_MERGED)
        );
        assert_eq!(
            parse_gh_item_response(r#"{"state":"closed"}"#, GhCliKind::Issue).unwrap().state.as_deref(),
            Some(ISSUE_STATE_CLOSED)
        );
        assert!(parse_gh_item_response("{}", GhCliKind::Pr).is_none());
    }

    #[test]
    fn external_key_shape() {
        assert_eq!(external_key("claude", "abc"), "claude:abc");
    }
}
