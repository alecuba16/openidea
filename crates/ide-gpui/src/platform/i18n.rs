//! The source-text catalog behind `tx()` / `txTemplate()` in
//! `src/platform/i18n.ts`, ported for GPUI. The JSON files under
//! `src/platform/locales/text/` are the source of truth and are loaded from
//! disk byte-for-byte; later waves embed them.
//!
//! Ported semantics:
//! - keys are the English text itself (source-text catalog); `{name}` is the
//!   parameter placeholder, unknown parameters are left as written;
//! - text unknown to the catalog stays in English (as written);
//! - runtime-built text (`txTemplate`) matches `{name}` template keys, most
//!   specific (longest literal parts) first, translating the substituted
//!   parts through exact lookup;
//! - a key missing from the locale resolves through the English catalog
//!   (the task's fallback chain; the TS text layer achieves the same result
//!   because its English values are the keys).
//!
//! Not ported: ICU-lite `{n, plural, …}` / `{g, select, …}` / `{n, number}`
//! branches and locale number formatting (no `text/*.json` value uses them
//! today). A message containing one degrades the way `formatMessage`'s catch
//! path does in i18n.ts: it is returned unformatted, never half-substituted.
//! TS re-renders through `useTx()`/zustand, which the GPUI global replaces.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

// Explicit imports: a `gpui_kit::*` glob would shadow the built-in `#[test]`
// attribute macro with gpui's own test macro.
use gpui_kit::{App, Global};
use parking_lot::RwLock;

/// `DEFAULT_LOCALE` in i18n.ts.
pub const DEFAULT_LOCALE: &str = "en";

/// The UI languages of `LOCALES` in i18n.ts; a settings value or BCP 47 tag
/// resolves to one of these, anything else to English.
pub const SUPPORTED_LOCALES: &[&str] = &["en", "zh", "zh-TW", "ko", "fr", "pl", "pt", "es", "tr", "ru"];

/// Failure to read or parse a catalog file.
#[derive(Debug)]
pub struct CatalogError(pub String);

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cannot load text catalog: {}", self.0)
    }
}

impl std::error::Error for CatalogError {}

/// A `{name}` template entry of the catalog (a `txTemplate` pattern).
struct Template {
    /// Literal parts around the captures; `parts.len() == names.len() + 1`.
    parts: Vec<String>,
    names: Vec<String>,
    translation: String,
    /// Key length minus the placeholder names: the most specific template
    /// (largest) matches first, as `templatesOf` sorts in i18n.ts.
    literal_len: usize,
}

/// The source-text catalog of one locale, with English as fallback: the
/// merged key -> translation map (locale entries win, like `merged()` in
/// i18n.ts, applied to the text catalogs).
pub struct TextCatalog {
    locale: String,
    entries: BTreeMap<String, String>,
    templates: OnceLock<Vec<Template>>,
}

impl TextCatalog {
    /// Loads `<dir>/<locale>.json` over the English catalog. A missing file
    /// means an empty catalog (like `loadTexts` returning `{}`); only a
    /// missing English catalog is an error, since every locale falls back
    /// to it.
    pub fn load(dir: &Path, locale: &str) -> Result<Self, CatalogError> {
        let read = |name: &str| -> Result<BTreeMap<String, String>, CatalogError> {
            let path = dir.join(format!("{name}.json"));
            let bytes = std::fs::read(&path).map_err(|e| CatalogError(format!("{}: {e}", path.display())))?;
            serde_json::from_slice(&bytes).map_err(|e| CatalogError(format!("{}: {e}", path.display())))
        };

        let mut entries = read(DEFAULT_LOCALE)?;
        if locale != DEFAULT_LOCALE
            && let Ok(more) = read(locale)
        {
            entries.extend(more);
        }
        Ok(Self { locale: locale.to_string(), entries, templates: OnceLock::new() })
    }

    /// A catalog with no entries: the fallback installed when no catalog file
    /// could be read, so `tx` returns its text as written (English
    /// passthrough) instead of the global being missing and render panicking.
    pub fn empty(locale: &str) -> Self {
        Self { locale: locale.to_string(), entries: BTreeMap::new(), templates: OnceLock::new() }
    }

    pub fn locale(&self) -> &str {
        &self.locale
    }

    /// The raw translation for `text`; `None` when unknown to the chain.
    pub fn lookup(&self, text: &str) -> Option<&str> {
        self.entries.get(text).map(|s| s.as_str())
    }

    /// `tx` with parameters: looks `text` up as written (it may contain
    /// `{name}` placeholders) and fills the parameters into the translation;
    /// unknown text comes back as written with the parameters filled in
    /// (the `tx` tag's shape-less path in i18n.ts).
    pub fn tx(&self, text: &str, params: &[(&str, &str)]) -> String {
        if let Some(translation) = self.lookup(text) {
            return format_message(translation, params);
        }
        format_message(text, params)
    }

    /// `txTemplate` in i18n.ts: exact lookup first, then the `{name}` template
    /// keys (most specific first), translating the substituted parts through
    /// exact lookup; unknown text stays as written.
    pub fn tx_template(&self, text: &str) -> String {
        if let Some(exact) = self.lookup(text) {
            return exact.to_string();
        }
        for template in self.templates() {
            if let Some(captures) = match_template(&template.parts, text) {
                let params: Vec<(&str, String)> = template
                    .names
                    .iter()
                    .zip(&captures)
                    .map(|(name, value)| (name.as_str(), self.lookup(value).unwrap_or(value).to_string()))
                    .collect();
                let borrowed: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
                return format_message(&template.translation, &borrowed);
            }
        }
        text.to_string()
    }

    fn templates(&self) -> &[Template] {
        self.templates.get_or_init(|| {
            let mut templates = Vec::new();
            for (key, translation) in &self.entries {
                let Some((parts, names)) = split_template(key) else {
                    continue;
                };
                templates.push(Template {
                    literal_len: key.len() - names.iter().map(|n| n.len()).sum::<usize>(),
                    parts,
                    names,
                    translation: translation.clone(),
                });
            }
            // Most specific first, as `templatesOf` sorts in i18n.ts.
            templates.sort_by_key(|t| std::cmp::Reverse(t.literal_len));
            templates
        })
    }
}

/// Splits a key on its `{name}` placeholders (`\{(\w+)\}` in i18n.ts); keys
/// without one are not templates.
fn split_template(key: &str) -> Option<(Vec<String>, Vec<String>)> {
    let mut parts = Vec::new();
    let mut names = Vec::new();
    let mut rest = key;
    let mut found = false;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else { break };
        let name = &after[..close];
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            break;
        }
        parts.push(rest[..open].to_string());
        names.push(name.to_string());
        rest = &after[close + 1..];
        found = true;
    }
    if !found {
        return None;
    }
    parts.push(rest.to_string());
    Some((parts, names))
}

/// Matches `text` against a template's literal parts, the way the lazy
/// `(.+?)` joins of `templatesOf` (i18n.ts:313-330) do: each capture is
/// non-empty, the first part anchored at the start, the last at the end, and
/// when the rest fails to anchor the current literal retries at its next
/// occurrence, on a character boundary.
fn match_template<'a>(parts: &[String], text: &'a str) -> Option<Vec<&'a str>> {
    match_from(parts, 0, 0, text)
}

/// One step of the lazy match: `parts[pi]` is the literal to place at `pos`.
fn match_from<'a>(parts: &[String], pi: usize, pos: usize, text: &'a str) -> Option<Vec<&'a str>> {
    let part = parts.get(pi)?;
    if pi + 1 == parts.len() {
        // The last literal is anchored at the end; the capture before it must
        // be non-empty (`(.+?)`, not `(.*)`).
        let end = text.len().checked_sub(part.len())?;
        if end <= pos || !text[pos..].ends_with(part.as_str()) {
            return None;
        }
        return Some(vec![&text[pos..end]]);
    }
    if pi == 0 {
        if !text[pos..].starts_with(part.as_str()) {
            return None;
        }
        return match_from(parts, 1, pos + part.len(), text);
    }
    // Middle literal: the capture must be non-empty, so an occurrence at
    // `pos` itself is skipped; a failed remainder retries at the next
    // occurrence (regex backtracking).
    let mut search = pos;
    loop {
        let offset = text[search..].find(part.as_str())?;
        let occurrence = search + offset;
        if occurrence > pos
            && let Some(mut captures) = match_from(parts, pi + 1, occurrence + part.len(), text)
        {
            captures.insert(0, &text[pos..occurrence]);
            return Some(captures);
        }
        // Next start: one character past this occurrence, never a raw byte.
        let mut chars = text[occurrence..].char_indices();
        chars.next();
        let (next, _) = chars.next()?;
        search = occurrence + next;
    }
}

/// Fills `{name}` parameters into `message`; unknown parameters are left as
/// written, like `formatStrict` returning the source span. An ICU-lite
/// argument (`{n, plural, …}`, i18n.ts:461) is not formatted by this port:
/// like `formatMessage`'s catch path (i18n.ts:391-398) the whole message is
/// returned unformatted instead of half-substituted.
fn format_message(message: &str, params: &[(&str, &str)]) -> String {
    if !message.contains('{') {
        return message.to_string();
    }
    let mut out = String::with_capacity(message.len());
    let mut rest = message;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open..];
        let Some(close) = after.find('}') else {
            out.push_str(after);
            return out;
        };
        let name = after[1..close].trim();
        if name.contains(',') {
            return message.to_string();
        }
        if let Some((_, value)) = params.iter().find(|(k, _)| *k == name) {
            out.push_str(value);
        } else {
            out.push_str(&after[..=close]);
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// `resolveLocale` in i18n.ts: `system`/`auto`/empty picks the system
/// language, `zh-Hant` variants map to `zh-TW`, the tag's base language must
/// be supported, everything else falls back to English.
pub fn resolve_locale(setting: Option<&str>, system_language: &str) -> &'static str {
    let tag = match setting.map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) if !t.eq_ignore_ascii_case("system") && !t.eq_ignore_ascii_case("auto") => t,
        _ => match system_language.trim() {
            t if !t.is_empty() => t,
            _ => return DEFAULT_LOCALE,
        },
    };
    let lower = tag.to_ascii_lowercase();
    if lower.starts_with("zh-") || lower.starts_with("zh_") {
        let rest = &lower[3..];
        for prefix in ["hant", "tw", "hk", "mo"] {
            if let Some(after) = rest.strip_prefix(prefix)
                && (after.is_empty() || !after.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()))
            {
                return "zh-TW";
            }
        }
    }
    let base = lower.split(['-', '_']).next().unwrap_or("");
    SUPPORTED_LOCALES.iter().find(|&&locale| locale == base).copied().unwrap_or(DEFAULT_LOCALE)
}

/// The active text catalog, switchable at runtime (the zustand store of
/// i18n.ts).
pub struct TextCatalogs {
    dir: PathBuf,
    active: RwLock<TextCatalog>,
}

impl Global for TextCatalogs {}

/// Loads the catalog for `setting` and installs it as the global. A failed
/// load (a released binary has no `locales/text` directory next to it) still
/// installs an empty catalog so `tx` degrades to English text instead of the
/// missing global panicking at first render; the error is returned for the
/// caller to log.
pub fn init(
    cx: &mut App,
    dir: impl Into<PathBuf>,
    setting: Option<&str>,
    system_language: &str,
) -> Result<(), CatalogError> {
    let dir = dir.into();
    let locale = resolve_locale(setting, system_language);
    let catalog = match TextCatalog::load(&dir, locale) {
        Ok(catalog) => catalog,
        Err(error) => {
            tracing::warn!("text catalogs unavailable, showing English text: {error}");
            cx.set_global(TextCatalogs { dir, active: RwLock::new(TextCatalog::empty(locale)) });
            return Err(error);
        }
    };
    cx.set_global(TextCatalogs { dir, active: RwLock::new(catalog) });
    Ok(())
}

pub fn text_catalogs(cx: &App) -> &TextCatalogs {
    cx.global::<TextCatalogs>()
}

impl TextCatalogs {
    pub fn locale(&self) -> String {
        self.active.read().locale().to_string()
    }

    /// An empty catalog for unit tests: `tx` returns the source text with
    /// params filled (the same fallback as init's failure branch).
    pub fn for_tests() -> Self {
        Self { dir: std::path::PathBuf::new(), active: RwLock::new(TextCatalog::empty("en")) }
    }

    /// A test catalog with the given entries (the caller's own
    /// translations), so label routing can be asserted without locale
    /// files on disk.
    pub fn for_tests_with(entries: &[(&str, &str)]) -> Self {
        let mut catalog = TextCatalog::empty("en");
        for (key, value) in entries {
            catalog.entries.insert((*key).to_string(), (*value).to_string());
        }
        Self { dir: std::path::PathBuf::new(), active: RwLock::new(catalog) }
    }

    /// `setLocale` in i18n.ts: switches the active catalog (loading it from
    /// the same directory); unsupported tags resolve to English.
    pub fn set_locale(&self, setting: Option<&str>, system_language: &str) -> Result<String, CatalogError> {
        let locale = resolve_locale(setting, system_language);
        let catalog = TextCatalog::load(&self.dir, locale)?;
        *self.active.write() = catalog;
        Ok(locale.to_string())
    }

    pub fn tx(&self, text: &str, params: &[(&str, &str)]) -> String {
        self.active.read().tx(text, params)
    }

    pub fn tx_template(&self, text: &str) -> String {
        self.active.read().tx_template(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text")
    }

    #[test]
    fn loads_and_translates_exact_keys() {
        let en = TextCatalog::load(&text_dir(), "en").unwrap();
        let zh = TextCatalog::load(&text_dir(), "zh").unwrap();
        assert_eq!(en.locale(), "en");
        assert_eq!(en.tx("Large Files", &[]), "Large Files");
        assert_eq!(zh.tx("Large Files", &[]), "大文件");
        assert_eq!(zh.tx("Duplicate Template", &[]), "复制模板");
        assert_eq!(zh.tx("Show Revision in SVN Log", &[]), "在 SVN 日志中显示修订");
    }

    #[test]
    fn interpolates_params_and_leaves_unknown_as_written() {
        let en = TextCatalog::load(&text_dir(), "en").unwrap();
        let zh = TextCatalog::load(&text_dir(), "zh").unwrap();
        assert_eq!(en.tx("Add File to {system}", &[("system", "Git")]), "Add File to Git");
        assert_eq!(zh.tx("Add File to {system}", &[("system", "Git")]), "将文件添加到 Git");
        assert_eq!(en.tx("Add File to {system}", &[]), "Add File to {system}");
    }

    #[test]
    fn missing_text_stays_as_written() {
        let zh = TextCatalog::load(&text_dir(), "zh").unwrap();
        assert_eq!(zh.tx("No catalog ever had this text zqx", &[]), "No catalog ever had this text zqx");
    }

    #[test]
    fn zh_falls_back_to_en_for_keys_it_lacks() {
        let zh = TextCatalog::load(&text_dir(), "zh").unwrap();
        assert_eq!(zh.tx("{used} of {total}", &[("used", "3"), ("total", "5")]), "3 of 5");
        assert_eq!(zh.lookup("Large Files"), Some("大文件"));
    }

    #[test]
    fn matches_runtime_built_text_against_templates() {
        let zh = TextCatalog::load(&text_dir(), "zh").unwrap();
        assert_eq!(zh.tx_template("Add File to Git"), "将文件添加到 Git");
        assert_eq!(zh.tx_template("Nothing matches this zqx"), "Nothing matches this zqx");
    }

    #[test]
    fn resolves_locale_tags() {
        assert_eq!(resolve_locale(Some("zh-CN"), "en"), "zh");
        assert_eq!(resolve_locale(Some("zh-Hant-HK"), "en"), "zh-TW");
        assert_eq!(resolve_locale(Some("zh_tw"), "en"), "zh-TW");
        assert_eq!(resolve_locale(Some("ko-KR"), "en"), "ko");
        assert_eq!(resolve_locale(Some("xx-YY"), "en"), "en");
        assert_eq!(resolve_locale(None, "fr"), "fr");
        assert_eq!(resolve_locale(Some("system"), "de"), "en");
        assert_eq!(resolve_locale(Some("auto"), "tr-TR"), "tr");
    }

    #[test]
    fn split_and_match_templates() {
        let (parts, names) = split_template("Language server '{name}' is not installed").unwrap();
        assert_eq!(names, ["name"]);
        let captures = match_template(&parts, "Language server 'jdtls' is not installed").unwrap();
        assert_eq!(captures, ["jdtls"]);
        assert!(split_template("Plain text").is_none());
        assert!(split_template("Prefix{unterminated").is_none());
        let (parts2, names2) = split_template("{first} and {second}").unwrap();
        assert_eq!(names2, ["first", "second"]);
        assert_eq!(match_template(&parts2, "a and b").unwrap(), ["a", "b"]);
        assert!(match_template(&parts2, " and b").is_none());
        assert!(match_template(&parts2, "a and ").is_none());
    }

    #[test]
    fn template_matching_backtracks_like_the_ts_regex() {
        // `^A(.+?)B(.+?)C$` against these texts: JS grows a capture past an
        // occurrence that leaves the tail unmatched.
        let (parts, _names) = split_template("A{x}B{y}C").unwrap();
        // No match in JS either: the text ends in `r`, never in `C`.
        assert!(match_template(&parts, "AqBsBCr").is_none());
        // The first `B` yields a non-empty capture but the remainder fails;
        // the regex retries at the second `B`.
        assert_eq!(match_template(&parts, "ABBsC").unwrap(), ["B", "s"]);
        assert_eq!(match_template(&parts, "AqBsBC").unwrap(), ["q", "sB"]);
        // The empty-capture start is skipped, so `ABBBC` still matches: the
        // first `B` becomes the capture, the second anchors.
        assert_eq!(match_template(&parts, "ABBBC").unwrap(), ["B", "B"]);
        let (multi, _) = split_template("A{x}B{y}B{z}C").unwrap();
        assert_eq!(match_template(&multi, "AqBsrBtC").unwrap(), ["q", "sr", "t"]);
    }

    #[test]
    fn tx_template_backtracks_through_catalog_templates() {
        // A synthetic catalog entry whose key needs backtracking to match.
        let mut catalog = TextCatalog::empty("zh");
        catalog.entries.insert("A{x}B{y}C".into(), "甲{x}乙{y}丙".into());
        catalog.entries.insert("A{x}B{y}B{z}C".into(), "甲{x}乙{y}乙{z}丙".into());
        assert_eq!(catalog.tx_template("ABBsC"), "甲B乙s丙");
        assert_eq!(catalog.tx_template("AqBsrBtC"), "甲q乙sr乙t丙");
    }

    #[test]
    fn icu_arguments_degrade_to_the_unformatted_message() {
        // The TS `formatMessage` catch path (i18n.ts:391-398) returns the
        // message as written on a malformed argument; a future catalog entry
        // with a plural must degrade the same way, never half-substituted.
        let mut catalog = TextCatalog::empty("zh");
        catalog.entries.insert("Added".into(), "{count, plural, one {# file} other {# files}}".into());
        assert_eq!(catalog.tx("Added", &[("count", "3")]), "{count, plural, one {# file} other {# files}}");
        // Plain placeholders still format when no ICU argument is present.
        catalog.entries.insert("Moved {name}".into(), "已移动 {name}".into());
        assert_eq!(catalog.tx("Moved {name}", &[("name", "a.txt")]), "已移动 a.txt");
    }
}
