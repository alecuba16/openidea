//! SVN Checkout Options (slice 6): the destination-target strategies of
//! the checkout dialog opened from the repository browser's Checkout…
//! (checkoutTargets, svnCheckout.tsx:76-100), the relative path a checkout
//! is named by (checkoutRelativePath, svnCheckout.tsx:101-115), the URL
//! check (validRepositoryUrl, svnCheckout.tsx:119) and the plan its options
//! dialog submits (SvnCheckoutPlan + finish, svnCheckout.tsx:541-653).
//! The dialog itself lives in dialogs.rs (SvnView::Checkout); the checkout
//! runs `svn_checkout` (clone.tsx runSvnCheckout). The reference's
//! repository-location manager (svnLocations.ts) stays a declared gap: the
//! shell's browser is single-root, so there is no locations list to manage.

use super::core::normalize_url;
use ide_host::ops::svn as ops;

/// svn's `--depth` values, as the checkout's DepthCombo names them
/// (CHECKOUT_DEPTHS, svnCheckout.tsx:553-557); `infinity` first because
/// it is the dialog's default selection (svnCheckout.tsx:648), which the
/// port's row(0) reproduces. The TS lists them empty-first; only the
/// default differs, no user-visible difference.
pub const CHECKOUT_DEPTH_KEYS: [&str; 4] = ["infinity", "immediates", "files", "empty"];

/// `dir.split(/[/\\]+/).filter(Boolean)` (segmentsOf, svnCheckout.tsx:36).
fn segments_of(path: &str) -> Vec<&str> {
    path.split(['/', '\\']).filter(|s| !s.is_empty()).collect()
}

/// joinLocal (svnCheckout.tsx:38-42): `\` between the parts when the dir
/// already uses `\` and no `/`, `/` otherwise.
fn join_local(dir: &str, segments: &[&str]) -> String {
    if segments.is_empty() {
        return dir.to_string();
    }
    let sep = if dir.contains('\\') && !dir.contains('/') { "\\" } else { "/" };
    let trimmed = dir.trim_end_matches(['/', '\\']);
    format!("{trimmed}{sep}{}", segments.join(sep))
}

/// localParent (svnCheckout.tsx:44-52).
fn local_parent(dir: &str) -> Option<String> {
    let trimmed = dir.trim_end_matches(['/', '\\']);
    let at = match (trimmed.rfind('/'), trimmed.rfind('\\')) {
        (None, None) => return None,
        (a, b) => a.max(b).unwrap(),
    };
    if at == 0 {
        return (trimmed.len() > 1).then(|| "/".to_string());
    }
    let head = &trimmed[..at];
    // `C:\work` → `C:\`
    if head.len() == 2 && head.ends_with(':') && head.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
        Some(format!("{head}\\"))
    } else {
        Some(head.to_string())
    }
}

/// isFileSystemRoot (svnCheckout.tsx:54).
fn is_file_system_root(dir: &str) -> bool {
    let trimmed = dir.trim_matches(|c: char| c == '/' || c == '\\');
    trimmed.is_empty()
        || (trimmed.len() == 2
            && trimmed.ends_with(':')
            && trimmed.chars().next().is_some_and(|c| c.is_ascii_alphabetic()))
}

fn base_name(dir: &str) -> &str {
    segments_of(dir).last().copied().unwrap_or("")
}

/// The folders a checkout of `relative_path` into `dir` may go to
/// (checkoutTargets, svnCheckout.tsx:76-100): `dir/<path>`, `dir` itself,
/// `dir/<last folder>`, `<parent of dir>/<path>` when `dir` is named as the
/// path's first folder, and `dir/<project>` for a `trunk`, `branches/x` or
/// `tags/x`. Distinct, sorted as IntelliJ's `File`s are.
pub fn checkout_targets(dir: &str, relative_path: &str) -> Vec<String> {
    let rel = segments_of(relative_path);
    let last = rel.last().copied();
    let parent = local_parent(dir);
    let is_layout_folder =
        |name: Option<&str>| name.is_some_and(|n| n.eq_ignore_ascii_case("branches") || n.eq_ignore_ascii_case("tags"));
    // SvnTrunkCheckoutStrategy (svnCheckout.tsx:88-94)
    let trunk = if last.is_some_and(|l| l.eq_ignore_ascii_case("trunk")) && rel.len() > 1 {
        Some(join_local(dir, &rel[..rel.len() - 1]))
    } else if is_layout_folder(rel.len().checked_sub(2).and_then(|i| rel.get(i)).copied()) && rel.len() > 2 {
        Some(join_local(dir, &rel[..rel.len() - 2]))
    } else {
        None
    };
    // CheckoutToTheDirectoryWithModuleName (svnCheckout.tsx:83-85)
    let module = match (rel.first().copied(), parent) {
        (Some(first), Some(parent)) if base_name(dir) == first => Some(join_local(&parent, &rel)),
        _ => None,
    };
    let candidates: [Option<String>; 5] = [
        // SimpleCheckoutStrategy
        Some(join_local(dir, &rel)),
        // CheckoutFolderToTheSameFolder
        (!is_file_system_root(dir)).then(|| dir.to_string()),
        // CreateDirectoryForFolderStrategy
        last.map(|l| join_local(dir, &[l])),
        module,
        trunk,
    ];
    let mut out: Vec<String> = Vec::new();
    for target in candidates.into_iter().flatten() {
        if !out.contains(&target) {
            out.push(target);
        }
    }
    out.sort();
    out
}

/// A minimal percent-decoder for the repository path (the TS
/// `decodeURIComponent`).
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(byte) = hex {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// urlPath (svnCheckout.tsx:102-108): the URL's decoded path segments.
fn url_path(url: &str) -> String {
    let Some((_, rest)) = url.split_once("://") else { return String::new() };
    let path = rest.split_once('/').map(|(_, p)| p).unwrap_or("");
    segments_of(path).iter().map(|s| percent_decode(s)).collect::<Vec<_>>().join("/")
}

/// The path a checkout of `url` is named by (checkoutRelativePath,
/// svnCheckout.tsx:108-115): under `repository_root`, its path from there;
/// a repository location itself (or a root that could not be read) by the
/// URL's whole path.
pub fn checkout_relative_path(url: &str, repository_root: Option<&str>) -> String {
    let clean = normalize_url(url);
    let Some(root) = repository_root.map(normalize_url) else { return url_path(&clean) };
    if clean == root {
        return String::new();
    }
    let prefix = format!("{root}/");
    if !clean.starts_with(&prefix) {
        return url_path(&clean);
    }
    segments_of(&clean[prefix.len()..]).iter().map(|s| percent_decode(s)).collect::<Vec<_>>().join("/")
}

/// Whether `url` is a URL svn could take (validRepositoryUrl,
/// svnCheckout.tsx:119: IntelliJ's "Could not parse url" check). No port
/// consumer yet: it serves the repository-location manager
/// (svnLocations.ts), a declared gap alongside the browser's locations list.
pub fn valid_repository_url(url: &str) -> bool {
    let trimmed = url.trim();
    let Some((scheme, rest)) = trimmed.split_once("://") else { return false };
    let scheme_ok = !scheme.is_empty()
        && scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'));
    // The TS rejects a bare scheme (`svn://`, `svn:///`): after `://` only
    // optional extra separators may remain.
    scheme_ok && !rest.is_empty() && !rest.trim_matches('/').is_empty() && !rest.chars().any(|c| c.is_whitespace())
}

/// The checkout the options dialog submits (SvnCheckoutPlan,
/// svnCheckout.tsx:541-547).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SvnCheckoutPlan {
    pub url: String,
    pub dest: String,
    /// `None`: HEAD.
    pub revision: Option<String>,
    pub depth: ops::SvnDepth,
    pub ignore_externals: bool,
}

impl SvnCheckoutPlan {
    /// The plan the options dialog builds from its fields (finish,
    /// svnCheckout.tsx:640-653): HEAD folds away, Include externals
    /// locations inverts into `--ignore-externals`.
    pub fn finish(url: String, target: String, revision_text: String, depth: ops::SvnDepth, externals: bool) -> Self {
        let revision = if revision_text.eq_ignore_ascii_case("HEAD") { None } else { Some(revision_text) };
        Self { url, dest: target, revision, depth, ignore_externals: !externals }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reference's destination tests (svnCheckoutFlow.test.tsx:114-137).
    #[test]
    fn checkout_targets_match_the_ts_strategies() {
        assert_eq!(
            checkout_targets("/work", "app/trunk"),
            vec!["/work", "/work/app", "/work/app/trunk", "/work/trunk"]
        );
        assert_eq!(checkout_targets("/src/app", "app/lib"), vec!["/src/app", "/src/app/app/lib", "/src/app/lib"]);
        assert!(checkout_targets("/work", "app/branches/fix").contains(&"/work/app".to_string()));
        assert!(checkout_targets("/work", "app/tags/v1").contains(&"/work/app".to_string()));
        assert_eq!(checkout_targets("/work", "branches/fix"), vec!["/work", "/work/branches/fix", "/work/fix"]);
    }

    /// svnCheckoutFlow.test.tsx:139-147: the root into the folder itself,
    /// never a file-system root itself.
    #[test]
    fn checkout_targets_root_and_filesystem_root() {
        assert_eq!(checkout_targets("/work", ""), vec!["/work"]);
        assert_eq!(checkout_targets("/", "app"), vec!["/app"]);
        assert_eq!(
            checkout_targets("C:\\work", "app\\trunk"),
            vec!["C:\\work", "C:\\work\\app", "C:\\work\\app\\trunk", "C:\\work\\trunk"]
        );
    }

    /// svnCheckoutFlow.test.tsx:149-153.
    #[test]
    fn checkout_relative_path_matches_the_ts() {
        let repo = "https://svn.example.com/repos";
        let app = format!("{repo}/app");
        assert_eq!(checkout_relative_path(&format!("{app}/my%20lib"), Some(repo)), "app/my lib");
        assert_eq!(checkout_relative_path(&app, None), "repos/app");
        assert_eq!(checkout_relative_path(repo, Some(repo)), "");
        assert_eq!(checkout_relative_path("https://other.example.com/x", Some(repo)), "x");
    }

    /// svnCheckout.tsx:119-120.
    #[test]
    fn valid_repository_url_matches_the_ts() {
        assert!(valid_repository_url("https://svn.example.com/repos"));
        assert!(valid_repository_url("svn+ssh://host/x"));
        assert!(!valid_repository_url("svn://"));
        assert!(!valid_repository_url("svn:///"));
        assert!(!valid_repository_url("not a url"));
        assert!(!valid_repository_url(""));
    }

    /// finish (svnCheckout.tsx:640-653): HEAD folds away, externals invert.
    #[test]
    fn plan_finish_folds_head_and_externals() {
        let plan =
            SvnCheckoutPlan::finish("u".into(), "/work/app".into(), "HEAD".into(), ops::SvnDepth::Infinity, true);
        assert_eq!(plan.revision, None);
        assert!(!plan.ignore_externals);
        let plan = SvnCheckoutPlan::finish("u".into(), "/d".into(), "12".into(), ops::SvnDepth::Files, false);
        assert_eq!(plan.revision.as_deref(), Some("12"));
        assert!(plan.ignore_externals);
    }
}
