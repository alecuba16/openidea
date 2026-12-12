//! External Libraries (features/libraries/index.ts): the project's SDK and
//! library source folders as an extra section of the Project view. Groups
//! come from the streaming `sdk_project_libraries` op; the tree folds the
//! batches and the final result through [`LibraryState`].

use ide_sdk::libraries::{LibraryGroup, LibraryRoot};
use std::collections::HashSet;

/// An `<archive>!` path's entries live below it in the vfs
/// (read_archive_dir, ide-vfs/src/lib.rs:140; index.ts:96 isArchiveRoot).
pub fn is_archive_root(path: &str) -> bool {
    path.ends_with('!')
}

/// SDK groups, which IDEA writes in angle brackets (`< 21 >`) and sorts
/// first (index.ts:93 SDK_KINDS).
const SDK_KINDS: [&str; 6] = ["jdk", "python", "ruby", "go", "rust", "zig"];

/// Whether an fsChanged batch touches a library manifest (index.ts:99
/// MANIFESTS plus isGradleBuildInput). node_modules churn never counts.
pub fn touches_manifest(paths: &[String]) -> bool {
    paths.iter().any(|p| {
        if p.contains("/node_modules/") || p.contains("\\node_modules\\") {
            return false;
        }
        let name = p.rsplit(['/', '\\']).next().unwrap_or(p);
        is_gradle_build_input(name)
            || matches!(
                name,
                "pyvenv.cfg"
                    | "pom.xml"
                    | "build.gradle"
                    | "build.gradle.kts"
                    | "settings.gradle"
                    | "settings.gradle.kts"
                    | "package.json"
                    | "package-lock.json"
                    | "yarn.lock"
                    | "pnpm-lock.yaml"
                    | "pnpm-workspace.yaml"
                    | "bun.lock"
                    | "bun.lockb"
                    | "Cargo.toml"
                    | "Cargo.lock"
                    | "rust-toolchain"
                    | "rust-toolchain.toml"
                    | "go.mod"
                    | "go.sum"
                    | "go.work"
                    | "build.zig.zon"
                    | ".classpath"
                    | "pyproject.toml"
                    | "setup.py"
                    | "requirements.txt"
                    | ".python-version"
                    | "Gemfile"
                    | "Gemfile.lock"
                    | ".ruby-version"
                    | ".tool-versions"
                    | "mise.toml"
            )
    })
}

/// isGradleBuildInput (platform/buildFiles.ts): the build scripts that can
/// change Gradle's dependency list.
fn is_gradle_build_input(name: &str) -> bool {
    matches!(name, "build.gradle" | "build.gradle.kts" | "settings.gradle" | "settings.gradle.kts")
}

/// mergeLibraryGroups (platform/libraries.ts:4): same kind+name fuse, roots
/// de-duplicated by path, order preserved.
pub fn merge_library_groups(groups: Vec<LibraryGroup>) -> Vec<LibraryGroup> {
    let mut merged: Vec<LibraryGroup> = Vec::new();
    for group in groups {
        if let Some(existing) = merged.iter_mut().find(|g| g.kind == group.kind && g.name == group.name) {
            for root in group.roots {
                if !existing.roots.iter().any(|r| r.path == root.path) {
                    existing.roots.push(root);
                }
            }
        } else {
            merged.push(group);
        }
    }
    merged
}

/// localeCompare(…, { sensitivity: "base", numeric: true }) stand-in:
/// lowercase, digit runs compared as numbers, so `JDK 21` sorts after
/// `JDK 9` only by number.
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let mut a = a.to_lowercase();
    let mut b = b.to_lowercase();
    loop {
        let (ah, ad) = split_digits(&a);
        let (bh, bd) = split_digits(&b);
        match ah.cmp(bh) {
            Ordering::Equal => {}
            other => return other,
        }
        let (an, arest) = ad;
        let (bn, brest) = bd;
        match an.cmp(&bn) {
            Ordering::Equal => {}
            other => return other,
        }
        if arest.is_empty() && brest.is_empty() {
            return Ordering::Equal;
        }
        a = arest.to_string();
        b = brest.to_string();
    }
}

/// Splits `text` into its non-digit head and (leading number, rest).
fn split_digits(text: &str) -> (&str, (u64, &str)) {
    let head_end = text.find(|c: char| c.is_ascii_digit()).unwrap_or(text.len());
    let rest = &text[head_end..];
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).map(char::len_utf8).sum::<usize>();
    let num = rest[..digits].parse().unwrap_or(u64::MAX);
    (&text[..head_end], (num, &rest[digits..]))
}

/// IDEA's order (index.ts:161 sortedGroups): SDKs first, then libraries,
/// each by name, case-insensitive, numeric-aware.
pub fn sorted_groups(groups: &[LibraryGroup]) -> Vec<LibraryGroup> {
    let mut out = groups.to_vec();
    out.sort_by(|a, b| {
        let rank = |g: &LibraryGroup| if SDK_KINDS.contains(&g.kind.as_str()) { 0u8 } else { 1 };
        rank(a).cmp(&rank(b)).then_with(|| natural_cmp(&a.name, &b.name))
    });
    out
}

/// Last folder name of the directory holding `path` (index.ts:169
/// parentName: `/a/.venv/Lib` → `.venv`).
fn parent_name(path: &str) -> String {
    let parts: Vec<&str> = path.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    parts.get(parts.len().saturating_sub(2)).copied().unwrap_or_default().to_string()
}

/// How IDEA shows a root's location (index.ts:178 rootDetail): plain
/// "library root", plus the parent folder's name when a sibling root shares
/// this one's name (#7444's venv `Lib` beside the base interpreter's).
pub fn root_detail(roots: &[LibraryRoot], root: &LibraryRoot) -> (String, Option<String>) {
    if roots.iter().filter(|r| r.name == root.name).count() < 2 {
        return ("library root".to_string(), None);
    }
    let parent = parent_name(&root.path.to_string_lossy());
    ("library root".to_string(), (!parent.is_empty()).then_some(parent))
}

/// The pane side of libraries/index.ts's activate(): the shown groups and
/// the settled kinds between refreshes (index.ts:258-263).
#[derive(Debug, Default)]
pub struct LibraryState {
    /// shownGroups: what renders now.
    shown: Vec<LibraryGroup>,
    /// settled: the last complete result, filling in kinds that have not
    /// reported in the current refresh yet (index.ts:328).
    settled: Vec<LibraryGroup>,
    /// The batches the current refresh has streamed so far.
    collected: Vec<LibraryGroup>,
}

impl LibraryState {
    pub fn groups(&self) -> &[LibraryGroup] {
        &self.shown
    }

    /// A null libraries section renders nothing (index.ts:189).
    pub fn is_empty(&self) -> bool {
        self.shown.is_empty()
    }

    /// The group label (index.ts:199): SDKs in angle brackets, libraries
    /// plain (`Maven: g:a:v`).
    pub fn group_label(group: &LibraryGroup) -> String {
        if SDK_KINDS.contains(&group.kind.as_str()) { format!("< {} >", group.name) } else { group.name.clone() }
    }

    /// Whether a root shows the archive icon (index.ts:203).
    pub fn root_is_archive(root: &LibraryRoot) -> bool {
        is_archive_root(&root.path.to_string_lossy())
    }

    /// channel.onmessage (index.ts:325): a streamed batch merges into the
    /// collected set, and shown becomes it plus the settled kinds the batch
    /// did not re-report.
    pub fn on_batch(&mut self, groups: Vec<LibraryGroup>) {
        self.collected.extend(groups);
        self.collected = merge_library_groups(std::mem::take(&mut self.collected));
        self.shown = self.merged_with_settled(self.collected.clone());
    }

    /// The call's final result (index.ts:332): collected and settled both
    /// become it.
    pub fn on_result(&mut self, groups: Vec<LibraryGroup>) {
        self.settled = groups.clone();
        self.collected = groups.clone();
        self.shown = self.merged_with_settled(groups);
    }

    fn merged_with_settled(&self, collected: Vec<LibraryGroup>) -> Vec<LibraryGroup> {
        let reported: HashSet<String> = collected.iter().map(|g| g.kind.clone()).collect();
        let mut all = collected;
        all.extend(self.settled.iter().filter(|g| !reported.contains(&g.kind)).cloned());
        merge_library_groups(all)
    }

    /// A failed refresh keeps the last shown groups, like the TS's warn.
    pub fn on_error(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(name: &str, kind: &str, roots: &[(&str, &str)]) -> LibraryGroup {
        LibraryGroup {
            name: name.to_string(),
            kind: kind.to_string(),
            roots: roots.iter().map(|(n, p)| LibraryRoot { name: n.to_string(), path: (*p).into() }).collect(),
        }
    }

    #[test]
    fn merge_dedupes_by_kind_name_and_path() {
        let a = group("Python 3.12 (.venv)", "python", &[("python3.12", "/py/3.12/lib")]);
        let b = group(
            "Python 3.12 (.venv)",
            "python",
            &[("site-packages", "/v/Lib/site-packages"), ("python3.12", "/py/3.12/lib")],
        );
        let merged = merge_library_groups(vec![a, b]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].roots.len(), 2);
        assert_eq!(merge_library_groups(vec![merged[0].clone(), group("JDK 21", "jdk", &[])]).len(), 2);
    }

    #[test]
    fn sdk_groups_first_angle_brackets() {
        let groups = sorted_groups(&[group("Maven: g:a:1", "maven", &[]), group("Python 3.12", "python", &[])]);
        assert_eq!(groups[0].kind, "python");
        assert_eq!(LibraryState::group_label(&groups[0]), "< Python 3.12 >");
        assert_eq!(LibraryState::group_label(&groups[1]), "Maven: g:a:1");
    }

    #[test]
    fn numeric_name_order() {
        let groups = sorted_groups(&[group("JDK 21", "jdk", &[]), group("JDK 9", "jdk", &[])]);
        assert_eq!(groups[0].name, "JDK 9");
    }

    #[test]
    fn manifest_names_trigger_refresh() {
        assert!(touches_manifest(&["/p/Cargo.toml".to_string()]));
        assert!(touches_manifest(&["/p/build.gradle.kts".to_string()]));
        assert!(!touches_manifest(&["/p/src/main.rs".to_string()]));
        assert!(!touches_manifest(&["/p/node_modules/x/package.json".to_string()]));
    }

    #[test]
    fn root_detail_parent_on_name_collision() {
        let roots = vec![
            LibraryRoot { name: "Lib".into(), path: "/a/.venv/Lib".into() },
            LibraryRoot { name: "Lib".into(), path: "/base/3.12/Lib".into() },
        ];
        assert_eq!(root_detail(&roots, &roots[0]), ("library root".to_string(), Some(".venv".to_string())));
        assert_eq!(
            root_detail(&roots, &LibraryRoot { name: "site-packages".into(), path: "/a/x".into() }),
            ("library root".to_string(), None)
        );
    }

    #[test]
    fn archive_roots_flagged() {
        assert!(LibraryState::root_is_archive(&LibraryRoot {
            name: "src.zip".into(),
            path: "/jdk/lib/src.zip!".into()
        }));
        assert!(!LibraryState::root_is_archive(&LibraryRoot {
            name: "site-packages".into(),
            path: "/v/Lib/site-packages".into()
        }));
    }

    #[test]
    fn batches_fill_settled_kinds_then_result_replaces() {
        let mut state = LibraryState::default();
        let python = group("Python 3.12", "python", &[("python3.12", "/py/lib")]);
        let jdk = group("JDK 21", "jdk", &[("src.zip", "/jdk/lib/src.zip!")]);
        state.on_result(vec![python.clone(), jdk.clone()]);
        // A refresh where only python re-reports keeps the JDK section.
        state.on_batch(vec![python.clone()]);
        let kinds: Vec<&str> = state.groups().iter().map(|g| g.kind.as_str()).collect();
        assert!(kinds.contains(&"python") && kinds.contains(&"jdk"));
        state.on_result(vec![python]);
        assert!(!state.groups().iter().any(|g| g.kind == "jdk"));
    }
}
