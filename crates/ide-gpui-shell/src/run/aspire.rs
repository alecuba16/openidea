//! The .NET Aspire Dashboard offer (aspireDashboard.ts): one run session's
//! output watched for the login URL, offered once as a notification.

use regex::Regex;
use std::sync::LazyLock;

/// The dashboard's login URL, with its token (aspireDashboard.ts:7-12):
/// `Login to the dashboard at <url>` from the AppHost, `Dashboard:  <url>`
/// from the Aspire CLI that `dotnet run` hands newer AppHosts to. On a
/// terminal the CLI wraps the visible text; the full URL is in its
/// hyperlink escape, which comes first, so a control character or space
/// must follow the token: half a chunk never matches.
pub static ASPIRE_LOGIN_URL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("https?://[^\x00-\x20\"'<>]+/login[?]t=[^\x00-\x20\"'<>&,]+").unwrap());

/// The tail length that survives between chunks (aspireDashboard.ts:18-22:
/// enough to hold a URL split between two feeds).
const TAIL: usize = 2048;

/// Watches one run session's output and offers its dashboard once
/// (watchAspireDashboard, aspireDashboard.ts:14-34).
pub struct AspireWatch {
    tail: String,
    offered: bool,
}

impl AspireWatch {
    pub fn new() -> Self {
        Self { tail: String::new(), offered: false }
    }

    /// Feeds one output chunk; the matched login URL the first time it
    /// appears, `None` after (the `offered` guard, aspireDashboard.ts:19).
    pub fn feed(&mut self, text: &str) -> Option<String> {
        if self.offered {
            return None;
        }
        self.tail.push_str(text);
        // The TS lookahead `(?=[\x00-\x20])` (aspireDashboard.ts:12): the
        // token must be followed by a control character or space, so half
        // a chunk never matches; the port checks the byte at the match's
        // end because the regex crate has no lookaheads.
        let url = ASPIRE_LOGIN_URL
            .find_iter(&self.tail)
            .filter(|m| self.tail.as_bytes().get(m.end()).is_some_and(|b| *b <= 0x20))
            .map(|m| m.as_str().to_string())
            .next();
        // Enough to hold a URL split between two chunks (aspireDashboard.ts:22).
        let keep = self.tail.len().saturating_sub(TAIL);
        self.tail.drain(..keep);
        url.as_ref()?;
        self.offered = true;
        self.tail.clear();
        url
    }
}

impl Default for AspireWatch {
    fn default() -> Self {
        Self::new()
    }
}

/// The run ended: its dashboard and token went with it
/// (expireAspireDashboard, aspireDashboard.ts:37-39 expire semantics).
pub fn expire_notification(session_key: &str) {
    let _ = crate::notifications::global_store().lock().map(|mut store| {
        let key = format!("Aspire Dashboard is ready\n{session_key}");
        let ids: Vec<u64> = store
            .items()
            .iter()
            .filter(|n| n.balloon && n.body.as_deref().map(|b| b == key).unwrap_or(false))
            .map(|n| n.id)
            .collect();
        for id in ids {
            store.dismiss_balloon(id);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The AppHost's `Login to the dashboard at <url>` line and the CLI's
    /// `Dashboard:  <url>` row both match; the offer fires only once.
    #[test]
    fn matches_the_login_url_once() {
        let mut watch = AspireWatch::new();
        let url = watch.feed("Login to the dashboard at https://localhost:7231/login?t=abc123\n");
        assert_eq!(url.as_deref(), Some("https://localhost:7231/login?t=abc123"));
        assert!(watch.feed("Dashboard:  https://localhost:7231/login?t=abc123").is_none());
    }

    /// A URL split between two chunks still matches (the 2048-byte tail,
    /// aspireDashboard.ts:18-22).
    #[test]
    fn matches_across_chunks() {
        let mut watch = AspireWatch::new();
        assert!(watch.feed("Dashboard:  https://localhost:72").is_none());
        let url = watch.feed("31/login?t=def456 \n");
        assert_eq!(url.as_deref(), Some("https://localhost:7231/login?t=def456"));
    }

    /// Half a URL (no terminator after the token) never matches
    /// (the control-character-or-space lookahead, aspireDashboard.ts:12).
    #[test]
    fn half_a_chunk_never_matches() {
        let mut watch = AspireWatch::new();
        assert!(watch.feed("https://localhost:7231/login?t=abc123").is_none());
    }

    /// A URL without the token is not the dashboard login URL.
    #[test]
    fn non_login_urls_do_not_match() {
        let mut watch = AspireWatch::new();
        assert!(watch.feed("see https://example.com/docs \n").is_none());
    }

    /// The tail keeps only the last 2048 bytes once it grows past them.
    #[test]
    fn tail_is_bounded() {
        let mut watch = AspireWatch::new();
        watch.feed(&"x".repeat(TAIL + 100));
        assert_eq!(watch.tail.len(), TAIL);
    }
}
