//! The native macOS application menu bar (MainMenu.tsx's port): the
//! backend menu spec (`menu::spec`, the source under the Tauri
//! `menu_model` command's model) installed into the NSApp main menu
//! through gpui's `App::set_menus` (app.rs:3059; the macOS platform impl
//! builds the NSMenu and forwards item picks back through
//! `App::dispatch_action`, platform.rs:1180).
//!
//! USER ruling (2026-12-08, lane A redirect): on macOS the app menu is
//! AppKit-owned, so the in-window row/toolbar/hamburger variants and the
//! lone-Alt/arrows keyboard handling the TS build carries (the web cannot
//! do native menus) are out of scope here. Item picks arrive as
//! `MenuAction { id }` on the app's global action listener and run through
//! the shell's action registry (`actions::execute_action`), the same path
//! a keymap binding takes.
//!
//! Built from the `Entry` spec, not the folded `MenuNode` model: the model
//! drops `Entry::Native` roles (they exist for the web frontend to map),
//! while the native bar wants them as AppKit selectors (Cut/Copy/Paste,
//! Undo/Redo, Services). Open Recent's rows come from the model's
//! recent-items fold, the same list `menu_model` serves.

use gpui_kit::gpui::{App, Menu, MenuItem, OsAction, SystemMenuType};
use ide_gpui::platform::i18n::{self, TextCatalogs};
use ide_host::menu::{self, Entry, MenuNode, Native, RecentItem};
use ide_workspace::RecentProjects;

/// The carrier action a native menu item dispatches: the menuModel action
/// id (plus Open Recent's path argument). `no_json` + `no_register`: it is
/// only ever constructed by the menu builder, never loaded from a keymap.
#[derive(Clone, PartialEq, Debug, gpui_kit::gpui::Action)]
#[action(namespace = menubar, no_json, no_register)]
pub struct MenuAction {
    pub id: String,
    pub arg: Option<String>,
}

/// Installs the application menu bar from the backend menu spec. Call at
/// startup and after a project opens (items can depend on project state).
///
/// The Git-menu hiding follows the TS `hiddenMenuEntries` rule
/// (workflowSettings.ts:879-885: Git off hides the `git` menu and
/// `vcs.cloneProject`; the shell has no other-VCS detection yet, so the
/// git menu hides entirely, the TS default state).
pub fn install(cx: &mut App, config_dir: &std::path::Path) {
    let recent = RecentProjects::load(config_dir).list_live();
    let git_enabled = ide_gpui::platform::ipc::try_host(cx)
        .map(|host| ide_host::ops::project::settings_get_global(&host).vcs.git.enabled)
        .unwrap_or(true);
    let spec = menu::spec(menu::Os::current());
    let spec = if !git_enabled { menu::without_hidden(spec, &hidden_entries()) } else { spec };
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let config = menu::MenuConfig::default();
    let recent_items = menu::recent_items(&recent, &[], home.as_deref());
    let catalogs = i18n::text_catalogs(cx);
    cx.set_menus(spec.iter().map(|entry| {
        match entry {
            Entry::Submenu { label, children, .. } => Menu::new(catalogs.tx(label, &[]))
                .items(children.iter().filter_map(|child| entry_item(child, &recent_items, &config, catalogs))),
            // The top level is submenus only in every spec (menu.rs `spec`).
            _ => Menu::new(""),
        }
    }));
}

/// Folds one spec entry into a native menu item. `None` drops the row (no
/// dynamic items configured yet: those slots render empty rather than
/// faking rows; the placeholder "No Recent Projects" is skipped too).
fn entry_item(
    entry: &Entry,
    recent: &[RecentItem],
    config: &menu::MenuConfig,
    catalogs: &TextCatalogs,
) -> Option<MenuItem> {
    let tx = |label: &str| catalogs.tx(label, &[]);
    match entry {
        Entry::Separator => Some(MenuItem::separator()),
        Entry::Native(native) => Some(native_item(*native, catalogs)),
        Entry::Action { id, label, .. } => Some(action_item(id, None, &tx(label), false)),
        Entry::RecentProjects => {
            // The model's fold (menu.rs model: RecentProjects expands
            // inline into placeholder headers + one action row per recent);
            // run the fold for a single-entry spec so the native row list
            // matches what `menu_model` serves, then wrap in the submenu
            // the spec placed it in.
            let model = recent_fold(recent, config);
            let items = model.iter().filter_map(|node| model_item(node, catalogs)).collect::<Vec<_>>();
            Some(MenuItem::submenu(Menu::new(tx("Open Recent")).items(items)))
        }
        Entry::Dynamic(_) => None,
        Entry::Submenu { label, children, .. } => {
            let items =
                children.iter().filter_map(|child| entry_item(child, recent, config, catalogs)).collect::<Vec<_>>();
            Some(MenuItem::submenu(Menu::new(tx(label)).items(items)))
        }
    }
}

/// One model node (the Recent-projects fold) as a native item.
fn model_item(node: &MenuNode, catalogs: &TextCatalogs) -> Option<MenuItem> {
    let tx = |label: &str| catalogs.tx(label, &[]);
    match node {
        MenuNode::Separator => Some(MenuItem::separator()),
        // Section headers and "No Recent Projects": no native header row
        // exists, drop rather than fake.
        MenuNode::Placeholder { .. } => None,
        MenuNode::Action { id, label, checked, arg, .. } => {
            Some(action_item(id, arg.as_deref(), label, checked.unwrap_or_default()))
        }
        MenuNode::Submenu { label, children, .. } => {
            let items = children.iter().filter_map(|node| model_item(node, catalogs)).collect::<Vec<_>>();
            Some(MenuItem::submenu(Menu::new(tx(label)).items(items)))
        }
    }
}

/// The recents fold the `menu_model` command serves for the slot alone.
fn recent_fold(recent: &[RecentItem], config: &menu::MenuConfig) -> Vec<MenuNode> {
    let entries = [Entry::RecentProjects];
    menu::model(&entries, recent, config)
}

/// An OS-owned row: the macOS impl maps the `OsAction` to the real
/// selector (`sel!(cut:)` etc., platform.rs:372-382), so the system owns
/// undo/cut/copy/paste/selectAll; the action itself never runs.
fn native_item(native: Native, catalogs: &TextCatalogs) -> MenuItem {
    let label = catalogs.tx(native.default_label(), &[]);
    match native {
        Native::Undo => MenuItem::os_action(label, NoActionCarrier, OsAction::Undo),
        Native::Redo => MenuItem::os_action(label, NoActionCarrier, OsAction::Redo),
        Native::Cut => MenuItem::os_action(label, NoActionCarrier, OsAction::Cut),
        Native::Copy => MenuItem::os_action(label, NoActionCarrier, OsAction::Copy),
        Native::Paste => MenuItem::os_action(label, NoActionCarrier, OsAction::Paste),
        Native::SelectAll => MenuItem::os_action(label, NoActionCarrier, OsAction::SelectAll),
        // The Services submenu AppKit fills in.
        Native::Services => MenuItem::os_submenu(label, SystemMenuType::Services),
        // Hide/Minimize/Zoom/BringAllToFront: AppKit's application and
        // window menus attach these themselves (setWindowsMenu on the
        // "Window" menu name, the app menu's standard rows), so no
        // explicit row is needed.
        Native::Hide
        | Native::HideOthers
        | Native::ShowAll
        | Native::Minimize
        | Native::Zoom
        | Native::BringAllToFront => MenuItem::separator(),
    }
}

/// An action row: the carrier `MenuAction` carries the id (and Open
/// Recent's path), `checked` maps to the native check mark. Enablement is
/// validateMenuItem's job (gpui's `is_action_available`, which always
/// passes because the carrier is a registered global listener), so rows
/// install enabled; dynamic enable is the native limitation noted in the
/// summary.
fn action_item(id: &str, arg: Option<&str>, label: &str, checked: bool) -> MenuItem {
    let action = MenuAction { id: id.to_string(), arg: arg.map(str::to_string) };
    let item = MenuItem::action(label, action);
    if checked { item.checked(true) } else { item }
}

/// A no-op carrier for OS-owned rows: gpui maps the `OsAction` to the real
/// selector, the action itself never runs.
#[derive(Clone, PartialEq, Debug, gpui_kit::gpui::Action)]
#[action(namespace = menubar, no_json, no_register)]
struct NoActionCarrier;

/// The TS hiddenMenuEntries rule with no other-VCS detection: Git off
/// hides the whole version control menu and `vcs.cloneProject`
/// (workflowSettings.ts:879-885, `otherVcs` false).
fn hidden_entries() -> menu::MenuConfig {
    menu::MenuConfig { hidden: vec!["git".into(), "vcs.cloneProject".into()], ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalogs() -> TextCatalogs {
        // The same fallback path as init's failure branch: tx returns the
        // source text, so label assertions hold in English.
        TextCatalogs::for_tests()
    }

    #[test]
    fn hidden_entries_hide_git_menu_when_integration_is_off() {
        let config = hidden_entries();
        assert!(config.hidden.contains(&"git".to_string()));
        assert!(config.hidden.contains(&"vcs.cloneProject".to_string()));
    }

    #[test]
    fn spec_top_level_is_submenus() {
        let spec = menu::spec(menu::Os::Mac);
        assert!(spec.iter().all(|e| matches!(e, Entry::Submenu { .. })));
        let labels: Vec<&str> = spec
            .iter()
            .filter_map(|e| match e {
                Entry::Submenu { label, .. } => Some(*label),
                _ => None,
            })
            .collect();
        assert_eq!(labels.first(), Some(&"OpenIDEA"));
        assert!(labels.contains(&"File"));
        assert!(labels.contains(&"Edit"));
        assert!(labels.contains(&"Help"));
    }

    #[test]
    fn action_rows_carry_the_id_and_arg() {
        let item = action_item("file.settings", None, "Settings…", false);
        let MenuItem::Action { action, .. } = item else { panic!("not an action row") };
        let carrier = action.as_any().downcast_ref::<MenuAction>().expect("carrier");
        assert_eq!(carrier.id, "file.settings");
        assert!(carrier.arg.is_none());
    }

    #[test]
    fn open_recent_arg_survives_the_fold() {
        let item = action_item("welcome.openRecent", Some("/tmp/proj"), "~/proj", false);
        let MenuItem::Action { action, .. } = item else { panic!("not an action row") };
        let carrier = action.as_any().downcast_ref::<MenuAction>().expect("carrier");
        assert_eq!(carrier.arg.as_deref(), Some("/tmp/proj"));
    }

    #[test]
    fn checked_rows_carry_the_check() {
        let item = action_item("file.togglePowerSave", None, "Power Save Mode", true);
        assert!(item.is_checked());
    }

    #[test]
    fn native_edit_rows_map_to_os_actions() {
        let MenuItem::Action { os_action, .. } = native_item(Native::Cut, &catalogs()) else {
            panic!("not an action row")
        };
        assert!(matches!(os_action, Some(OsAction::Cut)));
        let MenuItem::Action { os_action, .. } = native_item(Native::SelectAll, &catalogs()) else {
            panic!("not an action row")
        };
        assert!(matches!(os_action, Some(OsAction::SelectAll)));
    }

    #[test]
    fn mac_edit_keeps_undo_redo_rows() {
        // The model drops Entry::Native; the native bar must not (the
        // redirect's Edit menu regression guard).
        let spec = menu::spec(menu::Os::Mac);
        let edit = spec
            .iter()
            .find_map(|e| match e {
                Entry::Submenu { id: "edit", children, .. } => Some(children),
                _ => None,
            })
            .expect("edit menu");
        let items: Vec<MenuItem> =
            edit.iter().filter_map(|c| entry_item(c, &[], &menu::MenuConfig::default(), &catalogs())).collect();
        let labels: Vec<String> = items
            .iter()
            .filter_map(|i| match i {
                MenuItem::Action { name, .. } => Some(name.to_string()),
                _ => None,
            })
            .collect();
        assert!(labels.iter().any(|l| l == "Undo"));
        assert!(labels.iter().any(|l| l == "Redo"));
        assert!(labels.iter().any(|l| l == "Cut"));
        assert!(labels.iter().any(|l| l == "Copy"));
        assert!(labels.iter().any(|l| l == "Paste"));
        assert!(labels.iter().any(|l| l == "Select All"));
    }

    #[test]
    fn placeholders_are_dropped_not_faked() {
        let node = MenuNode::Placeholder { id: "recent.none".into(), label: "No Recent Projects".into() };
        assert!(model_item(&node, &catalogs()).is_none());
    }

    #[test]
    fn labels_route_through_the_catalog() {
        let catalogs = TextCatalogs::for_tests_with(&[
            ("File", "\u{6587}\u{4ef6}"),
            ("Open Recent", "\u{6253}\u{5f00}\u{8fd1}\u{671f}\u{9879}\u{76ee}"),
            ("Find…", "\u{67e5}\u{627e}…"),
        ]);
        let entry = menu::sub("file", "File", vec![menu::act("find.inFile", "Find…"), Entry::RecentProjects]);
        let item = entry_item(&entry, &[], &menu::MenuConfig::default(), &catalogs).unwrap();
        let MenuItem::Submenu(sub) = &item else { panic!("not a submenu") };
        assert_eq!(sub.name.to_string(), "\u{6587}\u{4ef6}");
        let MenuItem::Action { name, .. } = &sub.items[0] else { panic!("not an action row") };
        assert_eq!(name.to_string(), "\u{67e5}\u{627e}…");
        let MenuItem::Submenu(open_recent) = &sub.items[1] else { panic!("no open recent submenu") };
        assert_eq!(open_recent.name.to_string(), "\u{6253}\u{5f00}\u{8fd1}\u{671f}\u{9879}\u{76ee}");
    }
}
