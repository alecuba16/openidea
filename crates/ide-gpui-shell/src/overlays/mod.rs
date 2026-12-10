//! Workbench-level modal overlays shared by features: the prompt family
//! (prompt.rs) first; conflicts, changes review, and file-refactor
//! dialogs follow as they land.

pub mod about;
pub mod askpass;
pub mod cli_sign_in;
pub mod color_picker;
pub mod conflicts;
pub mod connect;
pub mod date_range;
pub mod delete_confirm;
pub mod dialog_window;
pub mod file_api_confirm;
pub mod file_refactor;
pub mod github_dialogs;
pub mod keymap_reference;
pub mod local_changes_review;
pub mod lsp_messages;
pub mod mcp_confirm;
pub mod multi_push;
pub mod nav_bar;
pub mod new_popup;
pub mod pair_dialog;
pub mod paste_history;
pub mod path_filter;
pub mod prompt;
pub mod select_in;
pub mod sync_dialog;
pub mod vim_action_list;
pub mod whatsnew;
pub mod workspace_dialog;
