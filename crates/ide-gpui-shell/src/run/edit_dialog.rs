//! Run/Debug Configurations editor (slice 1 of the EditConfigsDialog
//! port, src/features/run/EditConfigsDialog.tsx + configs.ts): the
//! sidebar tree, the draft's add/remove/copy/folder/move operations and
//! validation, plus the save projection. The pure half is this module's
//! plain functions (unit-testable without GPUI); the entity in
//! `edit_dialog_ui.rs` is the GPUI glue only.
//!
//! Slice 3 adds the template machinery (`template_id`, `blank_template`,
//! `apply_template`), `parse_env`/`format_env` (configs.ts:405-452),
//! before-launch row labels (beforeLaunch.ts:52) and the import
//! skip-reason texts (importConfigs.tsx:43-76).

use std::collections::{BTreeMap, HashSet};

use ide_run::RunConfig;

/// `uid()` (configs.ts:365): a user config id.
fn uid() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let rnd: String = std::iter::repeat_with(|| {
        let n = std::process::id() as u64 * 1_000_003 + COUNTER.load(Ordering::Relaxed);
        format!("{n:x}")
    })
    .take(1)
    .next()
    .unwrap_or_default();
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("user:{rnd}{n:x}")
}

/// `uniqueName` (configs.ts:370).
pub fn unique_name(base: &str, configs: &[RunConfig]) -> String {
    let names: HashSet<&str> = configs.iter().map(|c| c.name.as_str()).collect();
    if !names.contains(base) {
        return base.to_owned();
    }
    for i in 2.. {
        let n = format!("{base} ({i})");
        if !names.contains(n.as_str()) {
            return n;
        }
    }
    unreachable!()
}

/// A blank user config (`newConfig`, configs.ts:378): Unnamed, command-less.
pub fn new_config(kind: &str, configs: &[RunConfig]) -> RunConfig {
    RunConfig {
        id: uid(),
        name: unique_name("Unnamed", configs),
        kind: kind.to_owned(),
        command: String::new(),
        args: vec![],
        cwd: None,
        env: BTreeMap::new(),
        detected: false,
        is_test: false,
        debug_adapter: None,
        allow_parallel: false,
        extras: Default::default(),
    }
}

/// `newConfigOfType` (types.ts:823): the kind's defaults as params, plus
/// the shell type's emulate-terminal default (types.ts:844).
pub fn new_config_of_type(kind: &str, configs: &[RunConfig], folder: Option<&str>) -> RunConfig {
    let mut config = new_config(kind, configs);
    if let Some(t) = super::config_types::type_for(kind) {
        config.extras.params = t.default_params();
        config.debug_adapter = t.debug_adapter.map(str::to_owned);
    }
    if kind == "shell" {
        config.extras.emulate_terminal = true;
    }
    config.extras.folder = folder.map(str::to_owned);
    config
}

/// `duplicateConfig` (configs.ts:309): a deep copy with a fresh id and a
/// `<name> (copy)` name, always a user config.
pub fn duplicate_config(config: &RunConfig, configs: &[RunConfig]) -> RunConfig {
    let mut copy = config.clone();
    copy.id = uid();
    copy.name = unique_name(&format!("{} (copy)", config.name), configs);
    copy.detected = false;
    copy
}

/// One row of the sidebar tree (`TreeRow`, EditConfigsDialog.tsx:47-52).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeRow {
    Group { key: String, kind: String, label: String },
    Folder { key: String, kind: String, name: String },
    Config { key: String, id: String, name: String, depth: u8 },
}

impl TreeRow {
    /// The row's stable key (`g:` / `f:` / `c:` prefix, EditConfigsDialog.tsx:65-78).
    pub fn key(&self) -> &str {
        match self {
            TreeRow::Group { key, .. } | TreeRow::Folder { key, .. } | TreeRow::Config { key, .. } => key,
        }
    }
}

/// The user-created folders that hold no configuration yet (the dialog's
/// `extraFolders` state, EditConfigsDialog.tsx:125).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtraFolder {
    pub kind: String,
    pub name: String,
}

/// `treeRows` (EditConfigsDialog.tsx:53-85): group per kind (in first-seen
/// order, `groupConfigs` configs.ts:221), folders inside, then configs —
/// foldered ones nested under their folder, the rest at depth 1.
pub fn tree_rows(configs: &[RunConfig], extra_folders: &[ExtraFolder], collapsed: &HashSet<String>) -> Vec<TreeRow> {
    let mut kinds: Vec<String> = Vec::new();
    for c in configs {
        if !kinds.contains(&c.kind) {
            kinds.push(c.kind.clone());
        }
    }
    for f in extra_folders {
        if !kinds.contains(&f.kind) {
            kinds.push(f.kind.clone());
        }
    }
    let mut rows = Vec::new();
    for kind in kinds {
        let group_key = format!("g:{kind}");
        let label = super::config_types::kind_label(&kind);
        rows.push(TreeRow::Group { key: group_key.clone(), kind: kind.clone(), label });
        if collapsed.contains(&group_key) {
            continue;
        }
        let groups: Vec<&RunConfig> = configs.iter().filter(|c| c.kind == kind).collect();
        let mut folders: Vec<String> = Vec::new();
        for c in &groups {
            if let Some(folder) = &c.extras.folder
                && !folders.contains(folder)
            {
                folders.push(folder.clone());
            }
        }
        for f in extra_folders {
            if f.kind == kind && !folders.contains(&f.name) {
                folders.push(f.name.clone());
            }
        }
        for name in folders {
            let folder_key = format!("f:{kind}:{name}");
            rows.push(TreeRow::Folder { key: folder_key.clone(), kind: kind.clone(), name: name.clone() });
            if collapsed.contains(&folder_key) {
                continue;
            }
            for c in &groups {
                if c.extras.folder.as_deref() == Some(name.as_str()) {
                    rows.push(TreeRow::Config {
                        key: format!("c:{}", c.id),
                        id: c.id.clone(),
                        name: c.name.clone(),
                        depth: 2,
                    });
                }
            }
        }
        for c in &groups {
            if c.extras.folder.is_none() {
                rows.push(TreeRow::Config {
                    key: format!("c:{}", c.id),
                    id: c.id.clone(),
                    name: c.name.clone(),
                    depth: 1,
                });
            }
        }
    }
    rows
}

/// `moveConfig` (EditConfigsDialog.tsx:88-100): swaps `id` with its
/// neighbour among the configurations of the same kind and folder.
pub fn move_config(configs: &[RunConfig], id: &str, delta: i32) -> Vec<RunConfig> {
    let Some(at) = configs.iter().position(|c| c.id == id) else { return configs.to_owned() };
    let current = &configs[at];
    let siblings: Vec<usize> = configs
        .iter()
        .enumerate()
        .filter(|(_, c)| c.kind == current.kind && c.extras.folder == current.extras.folder)
        .map(|(i, _)| i)
        .collect();
    let Some(pos) = siblings.iter().position(|&i| i == at) else { return configs.to_owned() };
    let Some(&other) = siblings.get(pos.checked_add_signed(delta as isize).unwrap_or(usize::MAX)) else {
        return configs.to_owned();
    };
    let mut out = configs.to_owned();
    out.swap(at, other);
    out
}

/// `uniqueFolder` (EditConfigsDialog.tsx:102-115).
pub fn unique_folder(kind: &str, configs: &[RunConfig], extra: &[ExtraFolder]) -> String {
    let mut taken: HashSet<String> =
        configs.iter().filter(|c| c.kind == kind).filter_map(|c| c.extras.folder.clone()).collect();
    taken.extend(extra.iter().filter(|f| f.kind == kind).map(|f| f.name.clone()));
    if !taken.contains("New Folder") {
        return "New Folder".to_owned();
    }
    for i in 2.. {
        let n = format!("New Folder ({i})");
        if !taken.contains(&n) {
            return n;
        }
    }
    unreachable!()
}

/// The validation errors of one config (`ConfigErrors`, configs.ts:324):
/// field key → message, both catalog keys on save (the entity renders
/// them through tx). Compound + before-launch checks that need a
/// before-launch surface stay with slice 3.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfigErrors {
    pub name: Option<&'static str>,
    pub command: Option<&'static str>,
    pub env: Option<&'static str>,
    /// Required field keys that are blank (`missingParams`), rendered
    /// under their own labels by the form.
    pub missing: Vec<&'static str>,
}

impl ConfigErrors {
    pub fn is_empty(&self) -> bool {
        self.name.is_none() && self.command.is_none() && self.env.is_none() && self.missing.is_empty()
    }
}

/// `templateId` (types.ts:792): a template row's id.
pub fn template_id(kind: &str) -> String {
    format!("template:{kind}")
}

/// `blankTemplate` (types.ts:795): what a new configuration of `kind`
/// gets without a stored template — the type's defaults, worked into a
/// command line.
pub fn blank_template(kind: &str) -> Option<RunConfig> {
    let t = super::config_types::type_for(kind)?;
    let mut config = new_config(kind, &[]);
    config.id = template_id(kind);
    config.name = t.label.to_owned();
    // `debugAdapter` (types.ts:606): the type names the adapter a Debug run
    // needs; the port's adapter registry resolves it at launch time.
    config.debug_adapter = t.debug_adapter.map(str::to_owned);
    config.extras.params = t.default_params();
    super::config_types::with_params(&mut config, t.default_params(), kind);
    Some(config)
}

/// The template a new configuration of `kind` applies: the stored one,
/// else the blank (EditConfigsDialog.tsx:215 `templateFor`).
pub fn template_for(kind: &str, templates: &[RunConfig]) -> Option<RunConfig> {
    templates.iter().find(|t| t.kind == kind).cloned().or_else(|| blank_template(kind))
}

/// `TEMPLATE_KEYS` (types.ts:773) applied: the template's carried-over
/// fields copied onto `config` (a deep copy each), params merged over the
/// type's defaults (`newConfigOfType`, types.ts:839-848).
pub fn apply_template(config: &mut RunConfig, template: &RunConfig) {
    config.env = template.env.clone();
    config.cwd = template.cwd.clone();
    config.is_test = template.is_test;
    config.debug_adapter = template.debug_adapter.clone();
    config.allow_parallel = template.allow_parallel;
    config.extras.include_system_env = template.extras.include_system_env;
    config.extras.env_files = template.extras.env_files.clone();
    config.extras.stdin_file = template.extras.stdin_file.clone();
    config.extras.output_file = template.extras.output_file.clone();
    config.extras.before_launch = template.extras.before_launch.clone();
    config.extras.show_on_stdout = template.extras.show_on_stdout;
    config.extras.show_on_stderr = template.extras.show_on_stderr;
    config.extras.open_tool_window = template.extras.open_tool_window;
    config.extras.focus_tool_window = template.extras.focus_tool_window;
    config.extras.emulate_terminal = template.extras.emulate_terminal;
    config.extras.target = template.extras.target.clone();
}

/// `formatEnv` (configs.ts:405): IDEA's one-line environment field,
/// `A=1;B=2`, with `;` and `\\` in values escaped.
pub fn format_env(env: &BTreeMap<String, String>) -> String {
    env.iter()
        .map(|(k, v)| format!("{k}={}", v.replace('\\', "\\\\").replace(';', "\\;")))
        .collect::<Vec<_>>()
        .join(";")
}

/// `parseEnv` (configs.ts:422): `A=1;B=2`, or one `NAME=value` per line
/// as pasted from a shell or a `.env` file (`export` prefixes, comments
/// and surrounding quotes dropped).
pub fn parse_env(text: &str) -> Vec<(String, String)> {
    let multiline = text.trim().contains('\n');
    let entries: Vec<String> = if multiline {
        text.lines().map(str::to_owned).collect()
    } else {
        let mut out: Vec<String> = Vec::new();
        let mut cur = String::new();
        let mut chars = text.chars();
        while let Some(ch) = chars.next() {
            match ch {
                '\\' => match chars.next() {
                    Some(next @ (';' | '\\')) => cur.push(next),
                    _ => cur.push('\\'),
                },
                ';' => {
                    out.push(std::mem::take(&mut cur));
                }
                _ => cur.push(ch),
            }
        }
        out.push(std::mem::take(&mut cur));
        out
    };
    let mut pairs = Vec::new();
    for raw in entries {
        let mut line = if multiline { raw.trim() } else { raw.trim_start() };
        if line.is_empty() || (multiline && line.starts_with('#')) {
            continue;
        }
        if multiline {
            line = line.strip_prefix("export ").unwrap_or(line);
        }
        let Some(eq) = line.find('=') else { continue };
        if eq == 0 {
            continue;
        }
        let key = line[..eq].trim().to_owned();
        let mut value = line[eq + 1..].to_owned();
        if multiline {
            value = value.trim().to_owned();
            let q = value.chars().next();
            if let Some(q @ ('"' | '\'')) = q
                && value.len() > 1
                && value.ends_with(q)
            {
                value = value[1..value.len() - 1].to_owned();
            }
        }
        pairs.push((key, value));
    }
    pairs
}

/// One line of the before-launch list (`taskLabel`, beforeLaunch.ts:52),
/// for the common kinds the shell's editor manages.
pub fn before_launch_label(task: &ide_run::BeforeLaunchTask, configs: &[RunConfig]) -> String {
    let target = task.target.as_str();
    match task.kind.as_str() {
        "run" => {
            let name = configs.iter().find(|c| c.id == target).map(|c| c.name.as_str()).unwrap_or(target);
            format!("Run '{name}'")
        }
        "build" => configs
            .iter()
            .find(|c| c.id == target)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "Build Project".to_owned()),
        "maven" | "gradle" => {
            let label = if task.kind == "maven" { "Run Maven Goal" } else { "Run Gradle Task" };
            if target.is_empty() { label.to_owned() } else { format!("{label}: {target}") }
        }
        "tool" => format!("External tool '{target}'"),
        "command" => {
            if target.is_empty() {
                "Run shell command".to_owned()
            } else {
                format!("Run '{target}'")
            }
        }
        "toolWindow" => format!("Activate '{target}' tool window"),
        other => other.to_owned(),
    }
}

/// `skipReasonText` (importConfigs.tsx:43): why an entry was left out.
pub fn skip_reason_text(reason: &ide_run::import::SkipReason) -> String {
    use ide_run::import::SkipReason;
    match reason {
        SkipReason::NameTaken => "A configuration with this name already exists".to_owned(),
        SkipReason::SameAs { existing } => format!("Same as the existing configuration '{existing}'"),
        SkipReason::UnsupportedType { type_ } => format!("Type '{type_}' has no equivalent here"),
        SkipReason::UnsupportedRequest { request } => format!("Request '{request}' isn't supported"),
        SkipReason::UnsupportedAttach => "Only attaching to a host and port is supported".to_owned(),
        SkipReason::Variable { variable } => {
            format!("Uses {variable}, which is known only when VS Code starts it")
        }
        SkipReason::NothingToRun => "No program, module or command to run".to_owned(),
        SkipReason::PathVariable { variable } => format!("Uses {variable}, a path variable with no value here"),
        SkipReason::SeveralModules { variable } => {
            format!("Uses {variable}, and the project has several modules")
        }
        SkipReason::MissingFile { file } => format!("{file} isn't in the project"),
        SkipReason::InvalidFile { detail } => format!("The file can't be read: {detail}"),
        SkipReason::MissingMember { member } => format!("Its configuration '{member}' isn't imported"),
        SkipReason::Invalid => "Not a configuration with a name".to_owned(),
    }
}

/// The import notification's body (`importSummary`, importConfigs.tsx:80):
/// one line per skipped entry and per imported config's notes.
pub fn import_summary_lines(result: &ide_run::import::RunImport) -> (String, Vec<String>) {
    let n = result.imported.len();
    let title = if n == 0 {
        format!("No run configurations imported from {}", result.file)
    } else if n == 1 {
        format!("Imported {n} run configuration from {}", result.file)
    } else {
        format!("Imported {n} run configurations from {}", result.file)
    };
    let mut lines = Vec::new();
    for s in &result.skipped {
        let name = if s.name.is_empty() { "Unnamed".to_owned() } else { s.name.clone() };
        lines.push(format!("Skipped '{name}': {}", skip_reason_text(&s.reason)));
    }
    for c in &result.imported {
        if !c.ignored.is_empty() {
            lines.push(format!("Left out of '{}': {}", c.config.name, c.ignored.join(", ")));
        }
        if c.config.extras.local {
            lines.push(format!(
                "'{}' is saved in run.local.toml because it uses values from this machine",
                c.config.name
            ));
        }
    }
    if n > 0 {
        lines.push("Click OK or Apply to save them.".to_owned());
    }
    (title, lines)
}

pub fn validate_config(config: &RunConfig, all: &[RunConfig]) -> ConfigErrors {
    let mut errors = ConfigErrors::default();
    if config.name.trim().is_empty() {
        errors.name = Some("Name is required");
    } else if all.iter().any(|c| c.id != config.id && c.name.trim() == config.name.trim()) {
        errors.name = Some("Another configuration has this name");
    }
    let t = super::config_types::type_for(&config.kind);
    if config.kind != "compound" {
        let command_optional = t.is_some_and(|t| t.command_optional);
        if config.command.trim().is_empty() && !command_optional && config.kind != "program" {
            // Slice-1 types derive command from params; a blank command
            // means the required params are blank, listed below. The
            // generic message covers unlisted kinds too (ConfigForm's
            // "Command is required" field, configs.ts:343).
            let missing = super::config_types::missing_params(&config.kind, &config.extras.params);
            if missing.is_empty() {
                errors.command = Some("Command is required");
            } else {
                errors.missing = missing;
            }
        } else if config.kind == "program" {
            errors.missing = super::config_types::missing_params(&config.kind, &config.extras.params);
        }
    }
    for key in config.env.keys() {
        if key.trim().is_empty() {
            errors.env = Some("Environment variable names can't be empty");
            break;
        }
        if key.chars().any(|c| c == '=' || c.is_whitespace() || c == '\0') {
            errors.env = Some("Invalid environment variable name");
            break;
        }
    }
    errors
}

/// `userConfigs` projection (`saveEditedConfigs` → `saveUserConfigs`,
/// store.ts:699): only non-detected configs reach `run_save_configs` —
/// the host merges the rest with detection, and sending detected
/// configs would persist them.
pub fn user_projection(draft: &[RunConfig]) -> Vec<RunConfig> {
    draft
        .iter()
        .filter(|c| !c.detected)
        .map(|c| {
            let mut c = c.clone();
            c.detected = false;
            c
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(id: &str, name: &str, kind: &str, folder: Option<&str>) -> RunConfig {
        let mut c = new_config(kind, &[]);
        c.id = id.to_owned();
        c.name = name.to_owned();
        if let Some(folder) = folder {
            c.extras.folder = Some(folder.to_owned());
        }
        c
    }

    #[test]
    fn unique_name_appends_counter() {
        let configs = vec![config("a", "Unnamed", "shell", None)];
        assert_eq!(unique_name("Unnamed", &configs), "Unnamed (2)");
        assert_eq!(unique_name("Fresh", &configs), "Fresh");
    }

    #[test]
    fn new_config_of_type_carries_defaults() {
        let c = new_config_of_type("npm", &[], None);
        assert_eq!(c.extras.params.get("command").map(String::as_str), Some("run"));
        assert_eq!(c.extras.params.get("packageManager").map(String::as_str), Some("npm"));
        assert!(!c.detected);
        // shell runs in a terminal by default (types.ts:844).
        assert!(new_config_of_type("shell", &[], None).extras.emulate_terminal);
        // folder preselects when a folder of that kind is selected (:263).
        assert_eq!(new_config_of_type("npm", &[], Some("Web")).extras.folder.as_deref(), Some("Web"));
    }

    #[test]
    fn duplicate_resets_id_and_detected() {
        let original = config("npm:dev", "dev", "npm", None);
        let mut original = original;
        original.detected = true;
        let dup = duplicate_config(&original, &[original.clone()]);
        assert_ne!(dup.id, original.id);
        assert!(!dup.detected);
        assert_eq!(dup.name, "dev (copy)");
    }

    #[test]
    fn tree_rows_groups_folders_then_configs() {
        let configs = vec![
            config("a", "app", "shell", None),
            config("b", "web dev", "npm", Some("Web")),
            config("c", "web test", "npm", Some("Web")),
            config("d", "plain npm", "npm", None),
        ];
        let rows = tree_rows(&configs, &[], &HashSet::new());
        let labels: Vec<(String, u8)> = rows
            .iter()
            .map(|r| match r {
                TreeRow::Group { label, .. } => (label.clone(), 0),
                TreeRow::Folder { name, .. } => (name.clone(), 0),
                TreeRow::Config { name, depth, .. } => (name.clone(), *depth),
            })
            .collect();
        assert_eq!(
            labels,
            vec![
                ("Shell Script".into(), 0),
                ("app".into(), 1),
                ("npm".into(), 0),
                ("Web".into(), 0),
                ("web dev".into(), 2),
                ("web test".into(), 2),
                ("plain npm".into(), 1),
            ]
        );
    }

    #[test]
    fn tree_rows_collapsed_group_hides_children() {
        let configs = vec![config("a", "app", "shell", None)];
        let mut collapsed = HashSet::new();
        collapsed.insert("g:shell".to_owned());
        let rows = tree_rows(&configs, &[], &collapsed);
        assert_eq!(rows.len(), 1, "only the group row shows");
        // A collapsed folder hides only its configs, not the siblings.
        let configs = vec![config("a", "app", "shell", None), config("b", "folded", "shell", Some("F"))];
        let mut collapsed = HashSet::new();
        collapsed.insert("f:shell:F".to_owned());
        let rows = tree_rows(&configs, &[], &collapsed);
        let keys: Vec<&str> = rows.iter().map(|r| r.key()).collect();
        assert_eq!(keys, ["g:shell", "f:shell:F", "c:a"]);
    }

    #[test]
    fn extra_folders_render_empty_groups() {
        let rows = tree_rows(&[], &[ExtraFolder { kind: "npm".into(), name: "Empty".into() }], &HashSet::new());
        let keys: Vec<&str> = rows.iter().map(|r| r.key()).collect();
        assert_eq!(keys, ["g:npm", "f:npm:Empty"]);
    }

    #[test]
    fn move_config_swaps_within_kind_and_folder() {
        let configs = vec![
            config("a", "one", "shell", None),
            config("b", "two", "shell", None),
            config("c", "three", "npm", None),
            config("d", "foldered", "shell", Some("F")),
        ];
        // Moving the first shell config down swaps with the second, not
        // with the npm or foldered ones.
        let moved = move_config(&configs, "a", 1);
        let ids: Vec<&str> = moved.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["b", "a", "c", "d"]);
        // At the edge the order stays.
        let moved = move_config(&configs, "a", -1);
        assert_eq!(moved, configs);
        let moved = move_config(&configs, "b", 1);
        assert_eq!(moved, configs);
    }

    #[test]
    fn unique_folder_counters() {
        let configs = vec![config("a", "x", "npm", Some("New Folder"))];
        assert_eq!(unique_folder("npm", &configs, &[]), "New Folder (2)");
        assert_eq!(unique_folder("shell", &configs, &[]), "New Folder");
        let extra = vec![ExtraFolder { kind: "shell".into(), name: "New Folder (2)".into() }];
        assert_eq!(unique_folder("shell", &[], &extra), "New Folder");
    }

    #[test]
    fn validate_catches_name_command_env() {
        let c = config("a", "  ", "shell", None);
        let errors = validate_config(&c, &[]);
        assert_eq!(errors.name, Some("Name is required"));
        // Blank command with no params: the generic message.
        assert_eq!(errors.command, Some("Command is required"));

        // A duplicate name.
        let all = vec![config("b", "app", "shell", None)];
        let c = config("a", " app ", "shell", None);
        assert_eq!(validate_config(&c, &all).name, Some("Another configuration has this name"));

        // npm with a blank script: missing params, not the generic command.
        let mut c = config("a", "dev", "npm", None);
        c.extras.params.insert("command".into(), "run".into());
        let errors = validate_config(&c, &[]);
        assert_eq!(errors.command, None);
        assert_eq!(errors.missing, ["script"]);

        // A bad env key.
        let mut c = config("a", "app", "shell", None);
        c.env.insert("A B".into(), "1".into());
        assert_eq!(validate_config(&c, &[]).env, Some("Invalid environment variable name"));
        let mut c = config("a", "app", "shell", None);
        c.env.insert(" ".into(), "1".into());
        assert_eq!(validate_config(&c, &[]).env, Some("Environment variable names can't be empty"));
    }

    #[test]
    fn user_projection_drops_detected() {
        let mut detected = config("npm:dev", "dev", "npm", None);
        detected.detected = true;
        let user = config("user:x", "x", "shell", None);
        let out = user_projection(&[detected.clone(), user.clone()]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, "user:x");
        assert!(!out[0].detected);
    }

    #[test]
    fn format_env_escapes_and_round_trips() {
        let mut env = BTreeMap::new();
        env.insert("A".to_owned(), "1;2".to_owned());
        env.insert("B".to_owned(), "x\\y".to_owned());
        let text = format_env(&env);
        assert_eq!(text, "A=1\\;2;B=x\\\\y");
        let parsed = parse_env(&text);
        assert_eq!(parsed, vec![("A".to_owned(), "1;2".to_owned()), ("B".to_owned(), "x\\y".to_owned())]);
    }

    #[test]
    fn parse_env_multiline_dotenv() {
        let parsed = parse_env("export A=1\n# comment\nB=\"two words\"\n\n C = 3 ");
        assert_eq!(
            parsed,
            vec![
                ("A".to_owned(), "1".to_owned()),
                ("B".to_owned(), "two words".to_owned()),
                ("C".to_owned(), "3".to_owned())
            ]
        );
    }

    #[test]
    fn parse_env_skips_bad_lines() {
        assert!(parse_env("no equals sign").is_empty());
        assert!(parse_env("=1").is_empty());
        assert!(parse_env("").is_empty());
    }

    #[test]
    fn template_for_falls_back_to_blank() {
        assert!(template_for("npm", &[]).is_some());
        assert_eq!(template_for("npm", &[]).unwrap().id, "template:npm");
        let mut stored = template_for("npm", &[]).unwrap();
        stored.name = "Custom".to_owned();
        let found = template_for("npm", &[stored]).unwrap();
        assert_eq!(found.name, "Custom");
        // Unknown kinds have no template at all.
        assert!(template_for("no-such-kind", &[]).is_none());
    }

    #[test]
    fn apply_template_copies_keys() {
        let mut template = blank_template("shell").unwrap();
        template.env.insert("A".to_owned(), "1".to_owned());
        template.is_test = true;
        template.allow_parallel = true;
        template.extras.emulate_terminal = true;
        template.extras.before_launch.push(ide_run::BeforeLaunchTask {
            kind: "build".to_owned(),
            target: String::new(),
            project_dir: None,
        });
        let mut config = new_config("shell", &[]);
        apply_template(&mut config, &template);
        assert_eq!(config.env.get("A").map(String::as_str), Some("1"));
        assert!(config.is_test);
        assert!(config.allow_parallel);
        assert!(config.extras.emulate_terminal);
        assert_eq!(config.extras.before_launch.len(), 1);
        assert_eq!(config.extras.before_launch[0].kind, "build");
    }

    #[test]
    fn before_launch_labels() {
        let configs = vec![config("app", "App", "shell", None)];
        let task = |kind: &str, target: &str| ide_run::BeforeLaunchTask {
            kind: kind.to_owned(),
            target: target.to_owned(),
            project_dir: None,
        };
        assert_eq!(before_launch_label(&task("run", "app"), &configs), "Run 'App'");
        assert_eq!(before_launch_label(&task("build", ""), &[]), "Build Project");
        assert_eq!(before_launch_label(&task("maven", "clean"), &[]), "Run Maven Goal: clean");
        assert_eq!(before_launch_label(&task("tool", "fmt"), &[]), "External tool 'fmt'");
        assert_eq!(before_launch_label(&task("command", ""), &[]), "Run shell command");
        assert_eq!(before_launch_label(&task("toolWindow", "terminal"), &[]), "Activate 'terminal' tool window");
    }
}
