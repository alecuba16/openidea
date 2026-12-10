//! The dotnet EF Core migration flows (ef.ts, the `flow` chain behind the
//! dotnet.ef.* actions). The pure halves live here: the `dotnet ef`
//! argument shaping (`ef_args`, ef.ts:65), the tool-problem classification
//! of a failed `dotnet ef --version` (`ef_tool_problem`, ef.ts:33), the
//! `data:` JSON payload of a `--json --prefix-output` run (`ef_data`,
//! ef.ts:24), the startup-project candidates a workspace model would offer
//! (`startup_projects`, ef.ts:41) and the migration-name validation TS
//! asks for in the Add prompt (`migration_name_valid`, ef.ts:54). The
//! impure halves (tool check, prompts, the Build pane run) are the
//! shell's `run_dotnet_ef` in main.rs.

use serde_json::Value;
use std::path::{Path, PathBuf};

/// The dotnet-ef restore/install notification's action (ef.ts:113-128
/// `offerTool`): the `dotnet` arguments and the folder to run them in.
/// An action payload: `ShellAction::EfInstall` carries it through the
/// shell's pending-actions drain.
#[derive(Clone, Debug)]
pub struct EfInstall {
    pub args: Vec<String>,
    pub cwd: PathBuf,
}

/// The state one EF flow threads through its chain (`flow`'s locals,
/// ef.ts:140-278): the command, the migrations project, the name picked
/// in Add or Update, the startup project, framework and DbContext.
#[derive(Clone, Debug)]
pub struct EfInput {
    pub command: String,
    pub project: PathBuf,
    pub value: String,
    pub startup: String,
    pub framework: String,
    pub context: String,
    /// The explicit `dotnet ef` arguments, overriding the shaping of
    /// `ef_args` (the dbcontext-list fallback run sets its own).
    pub args: Vec<String>,
}

/// The first entry of a `chooseMany` result value (`pickOne`'s single
/// pick, ef.ts:104): the shell's prompt joins the checked options with
/// `", "`, so the first segment is the pick.
pub fn split_pick(value: &str) -> Vec<String> {
    value.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect()
}

/// The label the pick dialogs show for a path (ef.ts:99 `fileItems`:
/// `basename`).
pub fn ef_file_name(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_owned())
}

/// The `--project` / `--startup-project` / `--framework` words the
/// `--json --prefix-output` queries carry (ef.ts:171-183 `query`).
pub fn ef_query_args(input: &EfInput) -> Vec<String> {
    let mut args = Vec::new();
    if !input.framework.is_empty() {
        args.push("--framework".into());
        args.push(input.framework.clone());
    }
    args.push("--json".into());
    args.push("--prefix-output".into());
    args
}

/// Whether a project file is an executable SDK-style project
/// (`OutputType` other than Library, the default).
fn project_is_executable(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let Some(start) = lower.find("<outputtype>") else { return true };
    let after = &lower[start + "<outputtype>".len()..];
    let value = after.split('<').next().unwrap_or("").trim();
    !value.starts_with("library")
}

/// Whether a project file is a test one (a `Microsoft.NET.Test.Sdk`
/// PackageReference, the marker store.ts reads).
fn project_is_test(text: &str) -> bool {
    text.contains("Microsoft.NET.Test.Sdk")
}

/// The `<TargetFramework>` values of a project file.
fn project_frameworks(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("<TargetFramework") {
        rest = &rest[start..];
        if let Some(open_end) = rest.find('>') {
            if let Some(close) = rest[open_end..].find("</") {
                let value = rest[open_end + 1..open_end + close].trim();
                if !value.is_empty() {
                    out.push(value.to_owned());
                }
                rest = &rest[open_end + close..];
                continue;
            }
        }
        break;
    }
    out
}

/// The `Include` attribute of every `<ProjectReference ...>` in a
/// project file, as written (relative or absolute).
fn project_references(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("<ProjectReference") {
        rest = &rest[start..];
        let tag_end = rest.find('>').map(|i| i + 1).unwrap_or(rest.len());
        let tag = &rest[..tag_end];
        if let Some(include) = tag.find("Include=") {
            let after = tag[include + "Include=".len()..].trim();
            if let Some(quote) = after.chars().next() {
                if let Some(value) = after[1..].split(quote).next() {
                    if !value.is_empty() {
                        out.push(value.to_owned());
                    }
                }
            }
        }
        rest = &rest[tag_end..];
    }
    out
}

/// The .NET projects a folder or solution lists (the workspace model
/// `startupProjects` reads, store.ts `ensureDotnetModel`): every
/// `*.csproj` / `*.fsproj` / `*.vbproj` under `dir` (the solution's own
/// list would miss projects outside it, the folder walk is the port's
/// model), with the executable / test / frameworks / references flags
/// the flow picks by. References resolve relative to the project's own
/// folder.
pub fn read_dotnet_projects(dir: &Path) -> std::io::Result<Vec<EfProject>> {
    let mut projects = Vec::new();
    let mut queue = vec![dir.to_path_buf()];
    let mut visited = vec![dir.to_path_buf()];
    while let Some(current) = queue.pop() {
        let entries = std::fs::read_dir(&current)?;
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            if path.is_dir() {
                if lower.starts_with('.') || lower == "bin" || lower == "obj" || lower == "node_modules" {
                    continue;
                }
                if !visited.contains(&path) {
                    visited.push(path.clone());
                    queue.push(path);
                }
            } else if lower.ends_with(".csproj") || lower.ends_with(".fsproj") || lower.ends_with(".vbproj") {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                let parent = path.parent().unwrap_or(dir);
                projects.push(EfProject {
                    path: path.to_string_lossy().into_owned(),
                    executable: project_is_executable(&text),
                    test: project_is_test(&text),
                    frameworks: project_frameworks(&text),
                    references: project_references(&text)
                        .into_iter()
                        .map(|r| normalize_reference(&r, parent))
                        .collect(),
                });
            }
        }
    }
    Ok(projects)
}

/// Resolves one `ProjectReference Include` against the project's own
/// folder (the absolute path as written stays as written).
fn normalize_reference(reference: &str, project_dir: &Path) -> String {
    let path = Path::new(reference);
    if path.is_absolute() {
        return clean_path(path).to_string_lossy().into_owned();
    }
    clean_path(&project_dir.join(path)).to_string_lossy().into_owned()
}

/// Lexically collapses `.` and `..` components, the way an OS path
/// resolver would, without touching the disk.
fn clean_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// What `dotnet ef --version` failing means (ef.ts:33 `efToolProblem`): a
/// local tool not restored yet, no tool at all, or nothing EF-specific.
pub fn ef_tool_problem(error: &str) -> Option<&'static str> {
    if error.contains("dotnet tool restore") {
        Some("restore")
    } else {
        (error.contains("dotnet-ef does not exist")).then_some("install")
    }
}

/// The `dotnet ef` arguments of one EF command (ef.ts:65 `efArgs`): the
/// verb's own words, then `--context <context>` when one was picked.
pub fn ef_args(command: &str, value: &str, context: &str) -> Vec<String> {
    let mut args: Vec<String> = match command {
        "add" => vec!["migrations".into(), "add".into(), value.into()],
        "remove" => vec!["migrations".into(), "remove".into()],
        "list" => vec!["migrations".into(), "list".into()],
        _ => vec!["database".into(), "update".into()],
    };
    if command == "update" && !value.is_empty() {
        args.push(value.into());
    }
    if !context.is_empty() {
        args.push("--context".into());
        args.push(context.into());
    }
    args
}

/// The JSON payload of a `dotnet ef … --json --prefix-output` run
/// (ef.ts:24 `efData`): the `data:` lines apart from the build output,
/// joined back into the JSON document dotnet ef printed.
pub fn ef_data(output: &str) -> Option<Value> {
    let joined = output.lines().filter_map(|line| line.strip_prefix("data:")).collect::<Vec<_>>().join("\n");
    serde_json::from_str(&joined).ok()
}

/// A DbContext of `dotnet ef dbcontext list --json`: `fullName` is what
/// `--context` takes, `safeName` is what the pick dialog shows.
#[derive(Clone, Debug, PartialEq)]
pub struct EfContext {
    pub full_name: String,
    pub safe_name: String,
}

/// The DbContexts `ef_data` carries; absent or malformed fields skip the
/// row, like TS reading them off the JSON object.
pub fn ef_contexts(payload: &Value) -> Vec<EfContext> {
    payload
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let full_name = row.get("fullName")?.as_str()?.to_owned();
                    let safe_name = row.get("safeName").and_then(|v| v.as_str()).unwrap_or(&full_name).to_owned();
                    Some(EfContext { full_name, safe_name })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The migration ids `ef_data` carries (ef.ts:246 `migrations.map((m) => m.id)`).
pub fn ef_migration_ids(payload: &Value) -> Vec<String> {
    payload
        .as_array()
        .map(|rows| rows.iter().filter_map(|row| row.get("id").and_then(|v| v.as_str()).map(str::to_owned)).collect())
        .unwrap_or_default()
}

/// One workspace project of the model ef.ts reads (store.ts DotnetProject):
/// the path, whether it is executable, a test project, its references and
/// target frameworks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EfProject {
    pub path: String,
    pub executable: bool,
    pub test: bool,
    pub references: Vec<String>,
    pub frameworks: Vec<String>,
}

/// The startup candidates for the migrations of `project` (ef.ts:41
/// `startupProjects`): the executable, non-test projects that are it or
/// reference it through the model's graph, in the model's order.
pub fn startup_projects(project: &str, projects: &[EfProject]) -> Vec<String> {
    fn reaches<'a>(
        target: &str,
        path: &'a str,
        by_path: &std::collections::HashMap<&'a str, &'a EfProject>,
        seen: &mut Vec<&'a str>,
    ) -> bool {
        if path == target {
            return true;
        }
        if seen.contains(&path) {
            return false;
        }
        seen.push(path);
        by_path.get(path).map(|p| p.references.iter().any(|r| reaches(target, r, by_path, seen))).unwrap_or(false)
    }
    let by_path = projects.iter().map(|p| (p.path.as_str(), p)).collect::<std::collections::HashMap<_, _>>();
    projects
        .iter()
        .filter(|p| p.executable && !p.test && reaches(project, p.path.as_str(), &by_path, &mut Vec::new()))
        .map(|p| p.path.clone())
        .collect()
}

/// Whether the migration name `dotnet ef migrations add` can use
/// (ef.ts:54 `migrationNameError`): EF names the class after it, so it
/// has to be an identifier (a letter or `_`, then letters, digits or `_`).
pub fn migration_name_valid(name: &str) -> bool {
    let trimmed = name.trim();
    let mut chars = trimmed.chars();
    match chars.next() {
        Some(c) if c.is_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_alphanumeric() || c == '_')
}

/// The file rows `newestMigration` (ef.ts:61-74) accepts: the
/// `<timestamp>_<name>` migration source file `dotnet ef migrations add`
/// wrote.
pub fn is_migration_file(name: &str, migration: &str) -> bool {
    let Some((stamp, rest)) = name.split_once('_') else { return false };
    let Some((stem, ext)) = rest.rsplit_once('.') else { return false };
    stamp.len() == 14
        && stamp.bytes().all(|b| b.is_ascii_digit())
        && stem == migration
        && matches!(ext, "cs" | "fs" | "vb")
}

/// newestMigration (ef.ts:61-74) over the host's directory listing: a BFS
/// of `dir` (skipping dot, `bin`, `obj` and `node_modules` folders, the
/// ef.ts:69 skip set) for the newest `<timestamp>_<name>.(cs|fs|vb)` file
/// of the Add run that just finished. One level of listing per queue pop,
/// like the TS walk.
pub async fn newest_migration_file(
    host: &std::sync::Arc<ide_host::Host>,
    dir: std::path::PathBuf,
    migration: &str,
) -> Option<std::path::PathBuf> {
    let mut queue = vec![dir];
    let mut found: Option<(String, std::path::PathBuf)> = None;
    while let Some(folder) = queue.pop() {
        let entries = ide_host::ops::fs::fs_read_dir(host, ide_gpui::platform::window::WindowRegistry::MAIN, folder)
            .await
            .ok()?;
        for entry in entries {
            if entry.kind == ide_vfs::EntryKind::Dir {
                if !entry.name.starts_with('.')
                    && entry.name != "bin"
                    && entry.name != "obj"
                    && entry.name != "node_modules"
                {
                    queue.push(entry.path.into_path_buf());
                }
            } else if is_migration_file(&entry.name, migration)
                && found.as_ref().is_none_or(|(name, _)| entry.name > *name)
            {
                found = Some((entry.name, entry.path.into_path_buf()));
            }
        }
    }
    found.map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ef_args_shape_each_command() {
        assert_eq!(ef_args("add", "Init", ""), ["migrations", "add", "Init"]);
        assert_eq!(ef_args("remove", "", ""), ["migrations", "remove"]);
        assert_eq!(ef_args("list", "", ""), ["migrations", "list"]);
        // The value only rides `update` (ef.ts:68): an empty value is the latest migration.
        assert_eq!(ef_args("update", "", ""), ["database", "update"]);
        assert_eq!(ef_args("update", "20240101_Init", ""), ["database", "update", "20240101_Init"]);
        assert_eq!(ef_args("update", "0", "AppDb"), ["database", "update", "0", "--context", "AppDb"]);
        assert_eq!(ef_args("list", "", "AppDb"), ["migrations", "list", "--context", "AppDb"]);
    }

    #[test]
    fn migration_file_rows_match_the_ts_regex() {
        assert!(is_migration_file("20240101000000_Init.cs", "Init"));
        assert!(is_migration_file("20240101000000_Add_Orders.fs", "Add_Orders"));
        assert!(is_migration_file("20240101000000_Init.vb", "Init"));
        // A wrong stamp, a wrong name or a wrong extension never matches
        // (the TS wanted regex is anchored and case-insensitive, but
        // migration names are identifiers and stamps digits).
        assert!(!is_migration_file("240101000000_Init.cs", "Init"));
        assert!(!is_migration_file("20240101000000_Other.cs", "Init"));
        assert!(!is_migration_file("20240101000000_Init.csproj", "Init"));
        assert!(!is_migration_file("Init.cs", "Init"));
    }

    #[test]
    fn ef_tool_problem_classifies_the_version_failure() {
        assert_eq!(ef_tool_problem("... You must call dotnet tool restore ..."), Some("restore"));
        assert_eq!(ef_tool_problem("dotnet-ef does not exist"), Some("install"));
        assert_eq!(ef_tool_problem("could not execute"), None);
    }

    #[test]
    fn ef_data_joins_the_prefixed_json_lines() {
        let output = "info: build started\ndata: [\ndata: {\"fullName\":\"AppDb\",\"safeName\":\"App Db\"}\ndata: ]\n";
        let payload = ef_data(output).expect("json");
        assert_eq!(ef_contexts(&payload), [EfContext { full_name: "AppDb".into(), safe_name: "App Db".into() }]);
        assert!(ef_data("no data lines here").is_none());
        let migrations = ef_data("data: [{\"id\":\"20240101000000_Init\"}]").unwrap();
        assert_eq!(ef_migration_ids(&migrations), ["20240101000000_Init"]);
        assert!(ef_contexts(&serde_json::json!([])).is_empty());
    }

    #[test]
    fn startup_projects_walk_the_reference_graph() {
        let projects = vec![
            EfProject { path: "Data.csproj".into(), executable: false, ..Default::default() },
            EfProject {
                path: "App.csproj".into(),
                executable: true,
                references: vec!["Data.csproj".into()],
                ..Default::default()
            },
            EfProject {
                path: "Tests.csproj".into(),
                executable: true,
                test: true,
                references: vec!["Data.csproj".into()],
                ..Default::default()
            },
            EfProject {
                path: "Web.csproj".into(),
                executable: true,
                references: vec!["App.csproj".into()],
                ..Default::default()
            },
            EfProject {
                path: "Cyclic.csproj".into(),
                executable: true,
                references: vec!["Cyclic.csproj".into()],
                ..Default::default()
            },
        ];
        // App and the Web app that reaches Data through it; the test project never.
        assert_eq!(startup_projects("Data.csproj", &projects), ["App.csproj", "Web.csproj"]);
        // A project is its own startup project when nothing references it.
        assert_eq!(startup_projects("App.csproj", &projects), ["App.csproj", "Web.csproj"]);
        // A cycle does not loop (Cyclic reaches itself through the seen set).
        assert_eq!(startup_projects("Cyclic.csproj", &projects), ["Cyclic.csproj"]);
        assert!(startup_projects("Gone.csproj", &projects).is_empty());
    }

    #[test]
    fn migration_names_must_be_identifiers() {
        for name in ["Init", "Add_Orders", "_2024", "Ünïcode", " padded "] {
            assert!(migration_name_valid(name), "{name}");
        }
        for name in ["", "1Init", "with space", "drop-table", "a.b"] {
            assert!(!migration_name_valid(name), "{name}");
        }
    }

    #[test]
    fn read_dotnet_projects_flags_the_flow_picks_by() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("App")).unwrap();
        std::fs::create_dir_all(dir.path().join("Data")).unwrap();
        std::fs::write(
            dir.path().join("App/App.csproj"),
            "<Project Sdk=\"Microsoft.NET.Sdk.Web\">\n  <ItemGroup>\n    <ProjectReference Include=\"../Data/Data.csproj\" />\n  </ItemGroup>\n</Project>\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("Data/Data.csproj"),
            "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    <OutputType>Library</OutputType>\n    <TargetFramework>net10.0</TargetFramework>\n  </PropertyGroup>\n</Project>\n",
        )
        .unwrap();
        // bin/obj and dotfolders stay out of the walk.
        std::fs::create_dir_all(dir.path().join("App/obj")).unwrap();
        std::fs::write(dir.path().join("App/obj/obj.csproj"), "<Project />").unwrap();
        let mut projects = read_dotnet_projects(dir.path()).unwrap();
        projects.sort_by(|a, b| a.path.cmp(&b.path));
        assert_eq!(projects.len(), 2);
        let app = projects.iter().find(|p| p.path.ends_with("App.csproj")).unwrap();
        assert!(app.executable);
        assert!(!app.test);
        assert_eq!(app.frameworks, Vec::<String>::new());
        assert_eq!(app.references, [dir.path().join("Data/Data.csproj").to_string_lossy().into_owned()]);
        let data = projects.iter().find(|p| p.path.ends_with("Data.csproj")).unwrap();
        assert!(!data.executable);
        assert_eq!(data.frameworks, ["net10.0".to_owned()]);
        let mut input = EfInput {
            command: "add".into(),
            project: dir.path().join("Data/Data.csproj"),
            value: "Init".into(),
            startup: String::new(),
            framework: String::new(),
            context: String::new(),
            args: Vec::new(),
        };
        input.framework = "net10.0".into();
        assert_eq!(ef_query_args(&input), ["--framework", "net10.0", "--json", "--prefix-output"]);
        input.framework = String::new();
        assert_eq!(ef_query_args(&input), ["--json", "--prefix-output"]);
    }

    #[test]
    fn picks_and_file_names_shape_the_prompts() {
        assert_eq!(split_pick("App.csproj, Web.csproj"), ["App.csproj", "Web.csproj"]);
        assert_eq!(split_pick(""), Vec::<String>::new());
        assert_eq!(ef_file_name("/tmp/App/App.csproj"), "App.csproj");
        assert_eq!(ef_file_name("Data.csproj"), "Data.csproj");
    }
}
