//! Favorite branches (the branches pane's stars), persisted per project in
//! `.openidea/favorite_branches.json`. Which branches are favorites is
//! decided by the UI (branchOps.ts's localStorage list, v2 per project+repo);
//! this module only loads and saves the names.

use ide_core::IdeResult;
use std::path::Path;

/// The favorites shown before the user edits the list
/// (branches.ts DEFAULT_FAVORITES).
pub const DEFAULT_FAVORITES: [&str; 2] = ["main", "master"];

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteBranches {
    /// One list per repository root (the worktree path), like IDEA's
    /// per-repository favorites. Missing = the defaults.
    #[serde(default)]
    pub repos: std::collections::BTreeMap<String, Vec<String>>,
}

impl FavoriteBranches {
    /// The list `repo` was last saved with; `None` = the defaults show.
    pub fn of(&self, repo: &str) -> Option<&[String]> {
        self.repos.get(repo).map(Vec::as_slice)
    }

    /// Sets `repo`'s list (`None` restores the defaults).
    pub fn set(&mut self, repo: &str, names: Option<Vec<String>>) {
        match names {
            Some(names) => {
                self.repos.insert(repo.to_string(), names);
            }
            None => {
                self.repos.remove(repo);
            }
        }
    }
}

pub fn load(file: &Path) -> FavoriteBranches {
    std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save(file: &Path, state: &FavoriteBranches) -> IdeResult<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec_pretty(state).map_err(|e| ide_core::IdeError::internal(e.to_string()))?;
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, &json)?;
    std::fs::rename(&tmp, file)?;
    Ok(())
}

/// `origin/feature/x` → `feature/x` (branches.ts shortRemoteName), the name
/// the defaults match a remote branch by.
pub fn short_remote_name(name: &str) -> &str {
    match name.find('/') {
        Some(at) => &name[at + 1..],
        None => name,
    }
}

/// Whether `b` is a favorite given `repo`'s stored list (branches.ts
/// isFavoriteBranch): the user's list by name, or the defaults — local by
/// name, remote by its short name.
pub fn is_favorite(name: &str, remote: bool, stored: Option<&[String]>) -> bool {
    match stored {
        Some(stored) => stored.iter().any(|n| n == name),
        None => DEFAULT_FAVORITES.iter().any(|d| *d == if remote { short_remote_name(name) } else { name }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_local_and_remote_names() {
        assert!(is_favorite("main", false, None));
        assert!(is_favorite("master", false, None));
        assert!(is_favorite("origin/main", true, None));
        assert!(!is_favorite("origin/main", false, None));
        assert!(!is_favorite("feature/x", false, None));
    }

    #[test]
    fn stored_list_wins_over_defaults() {
        assert!(is_favorite("feature/x", false, Some(&["feature/x".to_string()])));
        assert!(!is_favorite("main", false, Some(&["feature/x".to_string()])));
    }

    #[test]
    fn round_trip_through_disk() {
        let dir = std::env::temp_dir().join(format!("favorites-{}", std::process::id()));
        let file = dir.join("favorite_branches.json");
        let mut state = FavoriteBranches::default();
        state.set("/repo", Some(vec!["feature/x".to_string()]));
        save(&file, &state).unwrap();
        assert_eq!(load(&file), state);
        state.set("/repo", None);
        assert_eq!(load(&file).repos.len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }
}
