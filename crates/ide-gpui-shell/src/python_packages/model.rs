//! Pure logic of the Python Packages tool window, the port of
//! src/features/python-packages/model.ts: what the list shows and the
//! requirement pip installs. The DOM-only helpers (`withoutMedia`,
//! `isPypiPage`, the package details rendering) are deferred: the shell
//! shows the rows and runs the operations, no embedded HTML surface
//! exists.

use ide_sdk::python::PythonPackage;
use ide_workspace::dependencies::pypi::PypiPackage;
use regex::Regex;
use std::collections::BTreeSet;

/// model.ts:5 `normalize`: how pip and PyPI compare names (PEP 503).
pub fn normalize(name: &str) -> String {
    let re = Regex::new(r"[-_.]+").unwrap();
    re.replace_all(&name.to_lowercase(), "-").into_owned()
}

/// model.ts:8 `isPackageName`: whether `text` can be a distribution
/// name, so it is worth asking PyPI for.
pub fn is_package_name(text: &str) -> bool {
    text.chars().count() <= 128 && Regex::new(r"^[A-Za-z0-9]([A-Za-z0-9._-]*[A-Za-z0-9])?$").unwrap().is_match(text)
}

/// model.ts:10-13 Row: a section header, an installed package or a PyPI
/// project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Section(SectionId),
    Installed { name: String, version: String, latest: Option<String> },
    Pypi { name: String, latest: Option<String> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionId {
    Installed,
    Pypi,
}

/// model.ts:15 `rowKey`.
pub fn row_key(row: &Row) -> String {
    match row {
        Row::Section(SectionId::Installed) => "section:installed".to_string(),
        Row::Section(SectionId::Pypi) => "section:pypi".to_string(),
        Row::Installed { name, .. } => format!("installed:{name}"),
        Row::Pypi { name, .. } => format!("pypi:{name}"),
    }
}

/// model.ts:22 `listRows`: the installed packages matching `query`, then
/// the PyPI projects that are not installed.
pub fn list_rows(
    installed: &[PythonPackage],
    newer: Option<&std::collections::BTreeMap<String, String>>,
    found: Option<&PypiPackage>,
    names: &[String],
    query: &str,
) -> Vec<Row> {
    let q = normalize(query.trim());
    let mut rows: Vec<Row> = Vec::new();
    for package in installed {
        if !q.is_empty() && !normalize(&package.name).contains(&q) {
            continue;
        }
        let latest = newer.and_then(|map| map.get(&package.name)).cloned();
        // `typing-extensions` finds `typing_extensions`, as pip would.
        rows.push(Row::Installed {
            name: package.name.clone(),
            version: package.version.clone(),
            latest: latest.filter(|latest| latest != &package.version),
        });
    }
    if !rows.is_empty() {
        rows.insert(0, Row::Section(SectionId::Installed));
    }
    let mut listed: BTreeSet<String> = installed.iter().map(|p| normalize(&p.name)).collect();
    let mut pypi: Vec<Row> = Vec::new();
    for project in found.iter().map(|p| p.name.as_str()).chain(names.iter().map(String::as_str)) {
        if listed.contains(&normalize(project)) {
            continue;
        }
        listed.insert(normalize(project));
        let latest = found.filter(|f| f.name == project).map(|f| f.latest.clone());
        pypi.push(Row::Pypi { name: project.to_string(), latest });
    }
    if !pypi.is_empty() {
        rows.push(Row::Section(SectionId::Pypi));
        rows.extend(pypi);
    }
    rows
}

/// model.ts:63 `requirementOf`: `name==version`, or the bare name for the
/// newest release.
pub fn requirement_of(name: &str, version: Option<&str>) -> String {
    version.map(|v| format!("{name}=={v}")).unwrap_or_else(|| name.to_string())
}

/// model.ts:69 `vcsRequirement`: what pip installs for a repository URL.
pub fn vcs_requirement(url: &str) -> String {
    let text = url.trim();
    if Regex::new(r"(?i)^(https?|ssh|git)://").unwrap().is_match(text) {
        return format!("git+{text}");
    }
    // scp-like `git@host:path`, never `git@host://path`.
    if let Some(captures) = Regex::new(r"^([\w.-]+@[\w.-]+):(.+)$").unwrap().captures(text) {
        let path = captures.get(2).map(|m| m.as_str()).unwrap_or_default();
        if !path.starts_with("//") {
            let user_host = captures.get(1).map(|m| m.as_str()).unwrap_or_default();
            return format!("git+ssh://{user_host}/{path}");
        }
    }
    text.to_string()
}

/// model.ts:83 `isVcsUrl`: whether `url` (after `vcsRequirement`) is a
/// version control URL pip can install, bare or as a direct reference.
pub fn is_vcs_url(url: &str) -> bool {
    Regex::new(r"(?i)^([A-Za-z0-9][\w.-]*(\[[^\]]*\])?\s*@\s*)?((git|hg|svn|bzr)\+[a-z]+://|bzr\+lp:)\S+$")
        .unwrap()
        .is_match(url.trim())
}

/// model.ts:92 `diskRequirement`: a path typed for Install from Disk,
/// made explicit so pip never reads it as a PyPI name.
pub fn disk_requirement(path: &str) -> String {
    let text = path.trim();
    let starts_like_path = text.starts_with("./")
        || text.starts_with('.')
        || text.starts_with('/')
        || text.starts_with('\\')
        || text.starts_with('~')
        || Regex::new(r"^[A-Za-z]:[\\/]").unwrap().is_match(text);
    if starts_like_path { text.to_string() } else { format!("./{text}") }
}

/// model.ts:99 `isArchive`: a wheel or source archive, which pip can
/// install but not in editable mode.
pub fn is_archive(path: &str) -> bool {
    Regex::new(r"(?i)\.(whl|zip|tar\.gz|tgz|tar\.bz2|tar\.xz)$").unwrap().is_match(path.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(name: &str, version: &str) -> PythonPackage {
        PythonPackage { name: name.into(), version: version.into(), latest_version: None }
    }

    #[test]
    fn normalize_is_pep_503() {
        assert_eq!(normalize("Typing_extensions.PY"), "typing-extensions-py");
        assert_eq!(normalize("A_B--C"), "a-b-c");
    }

    #[test]
    fn package_names_are_valid_distribution_names() {
        assert!(is_package_name("typing-extensions"));
        assert!(is_package_name("a"));
        assert!(!is_package_name("-a"));
        assert!(!is_package_name("a-"));
        assert!(!is_package_name(""));
        assert!(!is_package_name(&"x".repeat(129)));
    }

    #[test]
    fn rows_list_installed_then_pypi() {
        let installed = vec![package("requests", "2.0.0")];
        let mut newer = std::collections::BTreeMap::new();
        newer.insert("requests".to_string(), "2.31.0".to_string());
        let rows = list_rows(&installed, Some(&newer), None, &["flask".to_string()], "req");
        assert_eq!(
            rows,
            vec![
                Row::Section(SectionId::Installed),
                Row::Installed { name: "requests".into(), version: "2.0.0".into(), latest: Some("2.31.0".into()) },
                // The PyPI section is not filtered by the query (model.ts).
                Row::Section(SectionId::Pypi),
                Row::Pypi { name: "flask".into(), latest: None },
            ]
        );
        // No query: both sections.
        let rows = list_rows(&installed, Some(&newer), None, &["flask".to_string()], "");
        assert_eq!(
            rows,
            vec![
                Row::Section(SectionId::Installed),
                Row::Installed { name: "requests".into(), version: "2.0.0".into(), latest: Some("2.31.0".into()) },
                Row::Section(SectionId::Pypi),
                Row::Pypi { name: "flask".into(), latest: None },
            ]
        );
    }

    #[test]
    fn same_version_latest_is_hidden() {
        let installed = vec![package("requests", "2.31.0")];
        let mut newer = std::collections::BTreeMap::new();
        newer.insert("requests".to_string(), "2.31.0".to_string());
        let rows = list_rows(&installed, Some(&newer), None, &[], "");
        assert_eq!(rows[1], Row::Installed { name: "requests".into(), version: "2.31.0".into(), latest: None });
    }

    #[test]
    fn found_project_lands_first_with_latest() {
        let installed = vec![package("requests", "2.0.0")];
        let found = PypiPackage {
            name: "flask".into(),
            summary: String::new(),
            latest: "3.0.0".into(),
            versions: Vec::new(),
            description: String::new(),
            markdown: false,
            links: Vec::new(),
        };
        let rows = list_rows(&installed, None, Some(&found), &["gunicorn".to_string()], "");
        assert_eq!(
            rows[3..],
            vec![
                Row::Pypi { name: "flask".into(), latest: Some("3.0.0".into()) },
                Row::Pypi { name: "gunicorn".into(), latest: None }
            ]
        );
    }

    #[test]
    fn installed_namesake_is_not_listed_from_pypi() {
        let installed = vec![package("typing_extensions", "1.0")];
        let rows = list_rows(&installed, None, None, &["typing-extensions".to_string()], "");
        assert_eq!(rows.len(), 2, "the PyPI namesake of an installed package stays out");
    }

    #[test]
    fn row_keys_match_the_ts_shape() {
        assert_eq!(row_key(&Row::Section(SectionId::Installed)), "section:installed");
        assert_eq!(row_key(&Row::Installed { name: "a".into(), version: "1".into(), latest: None }), "installed:a");
        assert_eq!(row_key(&Row::Pypi { name: "b".into(), latest: None }), "pypi:b");
    }

    #[test]
    fn requirements_carry_the_version_when_known() {
        assert_eq!(requirement_of("flask", Some("3.0.0")), "flask==3.0.0");
        assert_eq!(requirement_of("flask", None), "flask");
    }

    #[test]
    fn vcs_requirements_cover_the_url_shapes() {
        assert_eq!(vcs_requirement("https://github.com/o/r"), "git+https://github.com/o/r");
        assert_eq!(vcs_requirement("git://github.com/o/r"), "git+git://github.com/o/r");
        assert_eq!(vcs_requirement("git@github.com:o/r"), "git+ssh://git@github.com/o/r");
        assert_eq!(vcs_requirement("git+https://github.com/o/r"), "git+https://github.com/o/r");
    }

    #[test]
    fn vcs_urls_recognize_bare_and_direct_forms() {
        assert!(is_vcs_url("git+https://github.com/o/r"));
        assert!(is_vcs_url("name @ git+https://github.com/o/r"));
        assert!(is_vcs_url("pkg[extra] @ bzr+lp:project"));
        assert!(!is_vcs_url("https://github.com/o/r"));
        assert!(!is_vcs_url("flask"));
    }

    #[test]
    fn disk_requirements_never_read_as_pypi_names() {
        assert_eq!(disk_requirement("some/dir"), "./some/dir");
        assert_eq!(disk_requirement("./rel"), "./rel");
        assert_eq!(disk_requirement("/abs"), "/abs");
        assert_eq!(disk_requirement("~/pkg"), "~/pkg");
        assert_eq!(disk_requirement("C:\\pkg"), "C:\\pkg");
    }

    #[test]
    fn archives_are_wheels_or_source() {
        assert!(is_archive("a.whl"));
        assert!(is_archive("a.TAR.GZ"));
        assert!(!is_archive("a.tar"));
        assert!(!is_archive("a.whl.txt"));
    }
}
