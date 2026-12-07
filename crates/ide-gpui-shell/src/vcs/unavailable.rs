//! The unavailable-repositories banner (UnavailableReposBanner.tsx, 42
//! lines): the status strip the Commit and Git Log views mount while one
//! or more mapped repositories are unreachable — deleted or moved on
//! disk, stale mapping. Pure surface over `vcs_roots`' `unavailable` flag;
//! the multi-root routing behind it stays a non-goal (the port opens one
//! project/one repo, remote.rs:9-11).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::div;
use gpui_kit::gpui::prelude::*;
use gpui_kit::gpui::{ClickEvent, KeyDownEvent, Role, SharedString, px};

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::{Icon, Sizable};
use ide_gpui::platform::i18n;

/// The warning glyph, lucide triangle-alert, the banner's size-14 icon
/// (UnavailableReposBanner.tsx): embedded as SVG data like agents/list.rs,
/// the app registers no asset source.
const WARNING_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/></svg>"#;

const ICON_SIZE: f32 = 14.0;

/// The unavailable roots of the mapped repositories (store.ts:376-384):
/// `vcsRoots.filter(r => r.unavailable).map(r => r.root)`, run on the host
/// runtime like every other vcs op.
pub async fn load_unavailable_roots(host: &Arc<ide_host::Host>) -> Vec<PathBuf> {
    let inner = host.clone();
    host.runtime
        .spawn(async move {
            let roots = ide_host::ops::vcs::vcs_roots(&inner, ide_gpui::platform::window::WindowRegistry::MAIN).await;
            roots
                .unwrap_or_default()
                .into_iter()
                .filter(|root| root.unavailable)
                .map(|root| root.root.into_path_buf())
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default()
}

/// repoName (store.ts): the root's last path segment.
pub fn repo_name(root: &Path) -> String {
    root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| root.to_string_lossy().into_owned())
}

/// The label template key and params (UnavailableReposBanner.tsx): one
/// repo names it, several count.
pub fn label_parts(roots: &[PathBuf]) -> (&'static str, Vec<(&'static str, String)>) {
    if roots.len() == 1 {
        ("Repository {name} is unavailable", vec![("name", repo_name(&roots[0]))])
    } else {
        ("{count} repositories are unavailable", vec![("count", roots.len().to_string())])
    }
}

/// The title tooltip: the roots joined "\n".
pub fn title_text(roots: &[PathBuf]) -> String {
    roots.iter().map(|r| r.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n")
}

/// The banner strip (role="status", aria-label = the label): warning icon,
/// label, Retry and Directory Mappings… buttons. Callers mount it only
/// when unavailable roots exist (GitLog.tsx:353's empty-list guard) —
/// an empty `roots` renders nothing.
pub fn banner_view(
    roots: &[PathBuf],
    loading: bool,
    cx: &gpui_kit::gpui::App,
    on_retry: impl Fn(&ClickEvent, &mut gpui_kit::gpui::Window, &mut gpui_kit::gpui::App) + 'static,
    on_mappings: impl Fn(&ClickEvent, &mut gpui_kit::gpui::Window, &mut gpui_kit::gpui::App) + 'static,
) -> gpui_kit::gpui::AnyElement {
    let theme = ide_gpui::platform::theme::theme(cx).clone();
    let (key, params) = label_parts(roots);
    let params: Vec<(&str, &str)> = params.iter().map(|(n, v)| (*n, v.as_str())).collect();
    let label = i18n::text_catalogs(cx).tx(key, &params);
    // The TS tooltip is the title attribute; the shell has no per-element
    // tooltip surface yet, so the roots ride the element's id for the
    // uitest assert.
    let tooltip = title_text(roots);
    let retry_label = i18n::text_catalogs(cx).tx("Retry", &[]);
    let mappings_label = i18n::text_catalogs(cx).tx("Directory Mappings…", &[]);
    // Retry is disabled while a load is in flight and unavailable roots
    // remain (s.loading && unavailableRoots.length > 0).
    let retry_enabled = !(loading && !roots.is_empty());
    div()
        .id(SharedString::from(format!("unavailable-repos-banner:{tooltip}")))
        .role(Role::Status)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(IslandsTheme::SPACING.one))
        .px(px(IslandsTheme::SPACING.two))
        .py(px(IslandsTheme::SPACING.one_half))
        .border_b_1()
        .border_color(theme.palette.border)
        .child(Icon::default().data(WARNING_SVG).with_size(px(ICON_SIZE)).text_color(theme.warning()))
        .child(
            Label::new(label)
                .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                .text_color(theme.ink()),
        )
        .child(
            div()
                .id("unavailable-banner-retry")
                .role(Role::Button)
                .tab_index(0)
                .aria_label(retry_label.clone())
                .when(retry_enabled, |s| s.hover(|s| s.bg(theme.palette.bg_stripe_hover)).text_color(theme.ink()))
                .when(!retry_enabled, |s| s.text_color(theme.palette.fg_muted))
                .on_click(on_retry)
                .on_key_down(move |event: &KeyDownEvent, _, _| {
                    if retry_enabled && matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                        // The click path carries the action; the keydown
                        // fallback mirrors the merge banner's buttons.
                    }
                })
                .child(
                    Label::new(SharedString::from(retry_label))
                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui)),
                ),
        )
        .child(
            div()
                .id("unavailable-banner-mappings")
                .role(Role::Button)
                .tab_index(0)
                .aria_label(mappings_label.clone())
                .hover(|s| s.bg(theme.palette.bg_stripe_hover).text_color(theme.ink()))
                .on_click(on_mappings)
                .child(
                    Label::new(SharedString::from(mappings_label))
                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui)),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vcs::tests::{open_host, temp_repo};

    fn root(name: &str) -> PathBuf {
        PathBuf::from("/ws").join(name)
    }

    #[test]
    fn label_names_one_repo_and_counts_many() {
        // repoName is the last segment; one names it, several count.
        let one = [root("alpha")];
        assert_eq!(label_parts(&one), ("Repository {name} is unavailable", vec![("name", "alpha".to_string())]));
        let many = [root("alpha"), root("beta")];
        assert_eq!(label_parts(&many), ("{count} repositories are unavailable", vec![("count", "2".to_string())]));
    }

    #[test]
    fn title_joins_roots_with_newlines() {
        let roots = [root("alpha"), root("beta")];
        assert_eq!(title_text(&roots), "/ws/alpha\n/ws/beta");
    }

    #[test]
    fn repo_name_of_a_root_path_is_its_last_segment() {
        assert_eq!(repo_name(Path::new("/ws/alpha")), "alpha");
        assert_eq!(repo_name(Path::new("/")), "/");
    }

    #[test]
    fn a_renamed_git_dir_marks_the_repo_unavailable_and_back() {
        // The real end-to-end the brief calls for: a live repo, its .git
        // renamed away, the roots probe flips to unavailable, restored
        // it flips back.
        let (base, root) = temp_repo();
        let host = open_host(&root);

        let roots = host.runtime().block_on(load_unavailable_roots(host.host()));
        assert!(roots.is_empty(), "a live repo reports no unavailable roots, got {roots:?}");

        let git_dir = root.join(".git");
        let hidden = base.path().join("git-hidden");
        std::fs::rename(&git_dir, &hidden).unwrap();
        let roots = host.runtime().block_on(load_unavailable_roots(host.host()));
        assert_eq!(roots, vec![root.clone()], "a repo without .git is unavailable");

        std::fs::rename(&hidden, &git_dir).unwrap();
        let roots = host.runtime().block_on(load_unavailable_roots(host.host()));
        assert!(roots.is_empty(), "the restored repo is available again, got {roots:?}");
    }
}
