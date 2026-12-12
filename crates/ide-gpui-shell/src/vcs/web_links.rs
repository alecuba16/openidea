//! Web links of a Git remote (model.ts:180-260): the web page of a remote
//! URL, the hosting service that runs it, and the file/commit pages on it
//! (openOnRemote.ts, copyRemoteLink, vcs.log.openInBrowser). Pure model, no
//! IPC; the remote URL itself comes from `vcs_remotes`/`vcs_config_get`.

/// Hosts whose SSH front ends serve the same web pages under another name
/// (model.ts WEB_HOST_ALIASES).
const WEB_HOST_ALIASES: &[(&str, &str)] =
    &[("ssh.bitbucket.org", "bitbucket.org"), ("ssh.github.com", "github.com"), ("altssh.gitlab.com", "gitlab.com")];

/// How a hosting service lays out its file pages (model.ts HostingKind).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostingKind {
    GitHub,
    GitLab,
    Bitbucket,
}

/// The hosting service behind a remote, by its host (model.ts :221):
/// GitHub (and Enterprise, Gitee, GitCode — same URL layout), Bitbucket,
/// GitLab for gitlab.* hosts and any other host, named after itself
/// (self-managed GitLab is the usual company server). `None` for remotes
/// with no web page (local paths).
pub fn remote_hosting(url: &str) -> Option<(String, HostingKind)> {
    let base = remote_web_url(url)?;
    let host = web_host(&base)?;
    if host == "github.com" || host.contains("github") {
        Some(("GitHub".into(), HostingKind::GitHub))
    } else if host == "gitee.com" {
        Some(("Gitee".into(), HostingKind::GitHub))
    } else if host == "gitcode.com" {
        Some(("GitCode".into(), HostingKind::GitHub))
    } else if host == "bitbucket.org" {
        Some(("Bitbucket".into(), HostingKind::Bitbucket))
    } else if host.contains("gitlab") {
        Some(("GitLab".into(), HostingKind::GitLab))
    } else {
        Some((host, HostingKind::GitLab))
    }
}

/// The hosting service of an arbitrary host, including unknown hosts named
/// after themselves (remoteHosting's fallthrough: the host is the name).
pub fn hosting_of(url: &str) -> Option<(String, HostingKind)> {
    remote_hosting(url)
}

/// The `https://host/path` web page of a git remote URL — scp
/// (`git@github.com:o/r.git`), `ssh/git/http(s)://` forms, port stripped,
/// `.git` and trailing slashes stripped (model.ts remoteWebUrl :190).
/// `None` for local paths.
pub fn remote_web_url(url: &str) -> Option<String> {
    let u = url.trim().trim_end_matches('/').trim_end_matches(".git");
    let (host, path) = if let Some(rest) = u
        .strip_prefix("ssh://")
        .or_else(|| u.strip_prefix("git://"))
        .or_else(|| u.strip_prefix("https://").or_else(|| u.strip_prefix("http://")))
    {
        // scheme://[user[:token]@]host[:port]/path
        let rest = rest.split_once('@').map_or(rest, |(_, after)| after);
        let (host, path) = rest.split_once('/')?;
        // host[:port] — the port is digits only, the user token was split above.
        let host = host
            .rsplit_once(':')
            .map_or(host, |(h, port)| if port.chars().all(|c| c.is_ascii_digit()) { h } else { host });
        (host, path)
    } else {
        // scp: [user@]host:path (no slash before the colon)
        let rest = u.split_once('@').map_or(u, |(_, after)| after);
        let (host, path) = rest.split_once(':')?;
        if host.contains('/') || path.starts_with('/') {
            return None;
        }
        (host, path)
    };
    if host.is_empty() || path.is_empty() {
        return None;
    }
    let host =
        WEB_HOST_ALIASES.iter().find(|(alias, _)| *alias == host.to_ascii_lowercase()).map_or(host, |(_, real)| real);
    Some(format!("https://{}/{}", host, path.trim_start_matches('/')))
}

/// The `https://host/...` URL's host, lowercased.
fn web_host(base: &str) -> Option<String> {
    let rest = base.strip_prefix("https://")?;
    let host = rest.split('/').next()?;
    Some(host.to_ascii_lowercase())
}

/// A commit's page on the remote's web UI (model.ts commitWebUrl :207);
/// Bitbucket uses `/commits/`.
pub fn commit_web_url(remote_url: &str, sha: &str) -> Option<String> {
    let base = remote_web_url(remote_url)?;
    let segment = if base.contains("bitbucket.org/") { "commits" } else { "commit" };
    Some(format!("{base}/{segment}/{sha}"))
}

/// A file or directory page at `revision` on the remote's web UI, with the
/// 0-based `line` (through `end_line`, when later) selected (model.ts
/// fileWebUrl :238). `relative` is the `/`-separated path inside the
/// repository (`""` for its root).
pub fn file_web_url(
    remote_url: &str,
    revision: &str,
    relative: &str,
    dir: bool,
    line: Option<u32>,
    end_line: Option<u32>,
) -> Option<String> {
    let base = remote_web_url(remote_url)?;
    let kind = remote_hosting(remote_url).map(|(_, kind)| kind)?;
    let mut parts: Vec<String> = revision.split('/').filter(|s| !s.is_empty()).map(encode).collect();
    parts.extend(relative.split('/').filter(|s| !s.is_empty()).map(encode));
    let path = parts.join("/");
    let line = if dir { None } else { line.map(|l| l + 1) };
    let end = line.filter(|l| end_line.is_some_and(|e| e + 1 > *l)).and(end_line.map(|e| e + 1));
    let fragment = line.map(|l| match kind {
        HostingKind::GitHub => format!("#L{l}{}", end.map_or(String::new(), |e| format!("-L{e}"))),
        HostingKind::GitLab => format!("#L{l}{}", end.map_or(String::new(), |e| format!("-{e}"))),
        HostingKind::Bitbucket => format!("#lines-{l}{}", end.map_or(String::new(), |e| format!(":{e}"))),
    });
    let fragment = fragment.unwrap_or_default();
    let word = if dir { "tree" } else { "blob" };
    Some(match kind {
        HostingKind::GitHub => format!("{base}/{word}/{path}{fragment}"),
        HostingKind::GitLab => format!("{base}/-/{word}/{path}{fragment}"),
        HostingKind::Bitbucket => format!("{base}/src/{path}{fragment}"),
    })
}

/// `encodeURIComponent` for a path segment: everything but URL-unreserved
/// characters, including `/` (each segment is encoded on its own).
fn encode(segment: &str) -> String {
    let mut out = String::new();
    for byte in segment.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_urls_parse_scp_full_and_local() {
        assert_eq!(remote_web_url("git@github.com:acme/app.git").as_deref(), Some("https://github.com/acme/app"));
        assert_eq!(
            remote_web_url("ssh://git@gitlab.example.com:2222/group/sub/app.git").as_deref(),
            Some("https://gitlab.example.com/group/sub/app")
        );
        assert_eq!(remote_web_url("https://user:token@github.com/o/r.git/").as_deref(), Some("https://github.com/o/r"));
        assert_eq!(remote_web_url("/srv/git/app.git"), None);
    }

    #[test]
    fn commit_pages_use_the_hostings_segment() {
        assert_eq!(
            commit_web_url("git@github.com:o/r.git", "abc").as_deref(),
            Some("https://github.com/o/r/commit/abc")
        );
        assert_eq!(
            commit_web_url("git@bitbucket.org:o/r.git", "abc").as_deref(),
            Some("https://bitbucket.org/o/r/commits/abc")
        );
    }

    #[test]
    fn hosting_detection_by_host() {
        for (url, name, kind) in [
            ("git@github.com:o/r.git", "GitHub", HostingKind::GitHub),
            ("https://github.example.com/o/r", "GitHub", HostingKind::GitHub),
            ("https://gitee.com/o/r.git", "Gitee", HostingKind::GitHub),
            ("https://gitcode.com/o/r.git", "GitCode", HostingKind::GitHub),
            ("git@bitbucket.org:o/r.git", "Bitbucket", HostingKind::Bitbucket),
            ("git@ssh.bitbucket.org:team/repo.git", "Bitbucket", HostingKind::Bitbucket),
            ("git@ssh.github.com:o/r.git", "GitHub", HostingKind::GitHub),
            ("ssh://git@gitlab.example.com:2222/group/sub/r.git", "GitLab", HostingKind::GitLab),
            ("git@git.example.com:group/r.git", "git.example.com", HostingKind::GitLab),
        ] {
            assert_eq!(hosting_of(url), Some((name.to_string(), kind)), "{url}");
        }
        assert_eq!(hosting_of("/srv/git/r.git"), None);
    }

    #[test]
    fn file_pages_per_hosting() {
        assert_eq!(
            file_web_url("git@github.com:o/r.git", "main", "src/a b.ts", false, Some(9), None).as_deref(),
            Some("https://github.com/o/r/blob/main/src/a%20b.ts#L10")
        );
        assert_eq!(
            file_web_url("git@github.com:o/r.git", "feature/x", "src", true, Some(3), None).as_deref(),
            Some("https://github.com/o/r/tree/feature/x/src")
        );
        assert_eq!(
            file_web_url(
                "ssh://git@gitlab.example.com:2222/group/sub/r.git",
                "abc123",
                "docs/中文.md",
                false,
                Some(0),
                None
            )
            .as_deref(),
            Some("https://gitlab.example.com/group/sub/r/-/blob/abc123/docs/%E4%B8%AD%E6%96%87.md#L1")
        );
        assert_eq!(
            file_web_url("git@gitlab.com:g/r.git", "main", "", true, None, None).as_deref(),
            Some("https://gitlab.com/g/r/-/tree/main")
        );
        assert_eq!(
            file_web_url("https://gitcode.com/o/r.git", "main", "", true, None, None).as_deref(),
            Some("https://gitcode.com/o/r/tree/main")
        );
        assert_eq!(
            file_web_url("git@bitbucket.org:o/r.git", "main", "a.py", false, Some(4), None).as_deref(),
            Some("https://bitbucket.org/o/r/src/main/a.py#lines-5")
        );
        assert_eq!(
            file_web_url("git@ssh.bitbucket.org:team/repo.git", "main", "a.py", false, Some(4), None).as_deref(),
            Some("https://bitbucket.org/team/repo/src/main/a.py#lines-5")
        );
    }

    #[test]
    fn line_ranges_per_hosting() {
        assert_eq!(
            file_web_url("git@github.com:o/r.git", "main", "a.ts", false, Some(9), Some(19)).as_deref(),
            Some("https://github.com/o/r/blob/main/a.ts#L10-L20")
        );
        assert_eq!(
            file_web_url("git@gitlab.com:g/r.git", "main", "a.ts", false, Some(9), Some(19)).as_deref(),
            Some("https://gitlab.com/g/r/-/blob/main/a.ts#L10-20")
        );
        assert_eq!(
            file_web_url("git@bitbucket.org:o/r.git", "main", "a.ts", false, Some(9), Some(19)).as_deref(),
            Some("https://bitbucket.org/o/r/src/main/a.ts#lines-10:20")
        );
    }

    #[test]
    fn single_line_and_no_fragment_for_dirs() {
        assert_eq!(
            file_web_url("git@gitlab.com:g/r.git", "main", "a.ts", false, Some(4), Some(4)).as_deref(),
            Some("https://gitlab.com/g/r/-/blob/main/a.ts#L5")
        );
        assert_eq!(
            file_web_url("git@gitlab.com:g/r.git", "main", "a.ts", false, Some(4), Some(2)).as_deref(),
            Some("https://gitlab.com/g/r/-/blob/main/a.ts#L5")
        );
        assert_eq!(
            file_web_url("git@gitlab.com:g/r.git", "main", "src", true, Some(4), Some(8)).as_deref(),
            Some("https://gitlab.com/g/r/-/tree/main/src")
        );
    }
}
/// A path with any trailing slash dropped (model.ts stripSlash :60).
fn strip_slash(path: &str) -> &str {
    path.strip_suffix('/').filter(|s| s.len() > 1).unwrap_or(path)
}

/// The repository root containing `path`, the longest match wins; a root
/// itself is its own root (model.ts rootOf :100).
pub fn root_of<'a>(path: &str, roots: &'a [String]) -> Option<&'a str> {
    let p = strip_slash(path);
    let mut best: Option<&str> = None;
    for r in roots {
        let r = strip_slash(r);
        if p.starts_with(&format!("{r}/")) && best.is_none_or(|b| r.len() > b.len()) {
            best = Some(r);
        }
    }
    best.or(roots.iter().map(|r| strip_slash(r)).find(|r| *r == p))
}

/// The paths inside a repository, each from its own (innermost) root, one
/// per line, `.` for a root itself (copyRepositoryPath.ts :13-22). `None`
/// when none of the paths is inside a repository.
pub fn repository_paths(paths: &[String], roots: &[String]) -> Option<String> {
    let mut relative: Vec<String> = Vec::new();
    for path in paths.iter().map(|p| strip_slash(p).to_string()) {
        // A nested repository's own root is its root, not a folder of the
        // outer one (copyRepositoryPath.ts :17-18).
        let root = match roots.iter().find(|r| strip_slash(r) == path) {
            Some(r) => r.as_str(),
            None => match root_of(&path, roots) {
                Some(root) => root,
                None => continue,
            },
        };
        relative.push(path.strip_prefix(&format!("{root}/")).unwrap_or(".").to_string());
    }
    (!relative.is_empty()).then(|| relative.join("\n"))
}

#[cfg(test)]
mod copy_tests {
    use super::*;

    fn roots() -> Vec<String> {
        ["/w/api", "/w/web", "/w/api/third_party/lib"].map(String::from).to_vec()
    }

    fn preview(paths: &[&str]) -> Option<String> {
        let paths: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
        repository_paths(&paths, &roots())
    }

    #[test]
    fn innermost_root_and_one_line_per_path() {
        assert_eq!(preview(&["/w/api/internal/server.go"]).as_deref(), Some("internal/server.go"));
        assert_eq!(preview(&["/w/api/third_party/lib/a.go"]).as_deref(), Some("a.go"));
        assert_eq!(preview(&["/w/api/main.go", "/w/web/src/app.ts"]).as_deref(), Some("main.go\nsrc/app.ts"));
    }

    #[test]
    fn root_itself_is_a_dot_and_trailing_slashes_drop() {
        assert_eq!(preview(&["/w/api"]).as_deref(), Some("."));
        assert_eq!(preview(&["/w/api/"]).as_deref(), Some("."));
        assert_eq!(preview(&["/w/api/third_party/lib"]).as_deref(), Some("."));
        assert_eq!(preview(&["/w/web/src/"]).as_deref(), Some("src"));
    }

    #[test]
    fn outside_paths_are_left_out_and_none_when_all_outside() {
        assert_eq!(preview(&["/w/api/a.go", "/w/notes.md", "/w/web/b.ts"]).as_deref(), Some("a.go\nb.ts"));
        assert_eq!(preview(&["/w/notes.md"]), None);
        assert_eq!(preview(&["/w/api2/a.go"]), None);
        assert_eq!(preview(&["/w/notes.md", "/w/api2/a.go"]), None);
        assert_eq!(preview(&[]), None);
        assert_eq!(repository_paths(&["/w/api/a.go".into()], &[]), None);
    }
}
