//! Run/Debug Configurations editor (slice 1 of the EditConfigsDialog
//! port, src/features/run/EditConfigsDialog.tsx + configs.ts): the
//! sidebar tree, the draft's add/remove/copy/folder/move operations and
//! validation, plus the save projection. The pure half is this module's
//! plain functions (unit-testable without GPUI); the entity in
//! `edit_dialog_ui.rs` is the GPUI glue only.
//!
//! Templates mode, import links and the before-launch/modify-options
//! menus stay on the board (brief steps 5-7, slice 3).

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

/// `validateConfig` (configs.ts:330-370) for slice 1's shapes.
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
}
