//! In-app UI test action queue, bear's ANALYSIS.md option 6 and the round-8
//! harness pivot. The CGEventPostToPid spike (SPIKE-RESULT.md in the round-8
//! scratch) proved macOS 26 drops posted events to non-frontmost apps, so the
//! only focus-free input route is dispatching through GPUI's own app loop.
//!
//! Script format, one action per line, `#` comments and blank lines skipped:
//!
//! ```text
//! open_file <path>            open the file in the editor pane
//! click_tree <name>           select the visible tree row named <name>
//!                             (first visible match; dirs also expand)
//! expand_tree <name>          expand the dir row named <name> without selecting
//! editor_type <text>          insert text at the editor caret (one line)
//! key <name>                  dispatch a key through the shell's own key path;
//!                             names: up down left right enter esc backspace
//!                             tab home end pageup pagedown, or a literal char
//! se_open                     open Search Everywhere
//! expect_status_bar <substr>  assert the status bar contains <substr>
//! expect_status_bar_not <sub> assert it does not contain <substr>
//! dump_png <name>             write <name>.png under the uitest dump dir
//! ```
//!
//! The runner lives in main.rs's splice: it needs the Shell entity and its
//! window, which this module never touches, so everything here is pure and
//! unit-testable. `dump_png` needs gpui's `test-support` feature
//! (`Window::render_to_image`, gpui-pre window.rs:3269); the action parses
//! regardless and the runner reports a clear error if the build lacks it.

use std::path::PathBuf;

/// One parsed script line. Paths stay strings until the runner resolves them
/// against the project root, so the parser needs no filesystem access.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    OpenFile(String),
    ClickTree(String),
    ExpandTree(String),
    EditorType(String),
    Key(String),
    SeOpen,
    ExpectStatusBar(String),
    ExpectStatusBarNot(String),
    DumpPng(String),
}

impl Action {
    /// The action's own word, for error messages.
    pub fn name(&self) -> &'static str {
        match self {
            Action::OpenFile(_) => "open_file",
            Action::ClickTree(_) => "click_tree",
            Action::ExpandTree(_) => "expand_tree",
            Action::EditorType(_) => "editor_type",
            Action::Key(_) => "key",
            Action::SeOpen => "se_open",
            Action::ExpectStatusBar(_) => "expect_status_bar",
            Action::ExpectStatusBarNot(_) => "expect_status_bar_not",
            Action::DumpPng(_) => "dump_png",
        }
    }
}

/// Parses a script. Unknown actions, missing arguments, and arguments on
/// argument-less verbs are errors with line numbers; the runner aborts on
/// the first one rather than running a half-parsed script.
pub fn parse(script: &str) -> Result<Vec<Action>, String> {
    let mut out = Vec::new();
    for (idx, raw) in script.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (verb, rest) = match line.split_once(' ') {
            Some((verb, rest)) => (verb, rest.trim()),
            None => (line, ""),
        };
        let action = match verb {
            "open_file" => Action::OpenFile(arg(verb, rest, idx)?),
            "click_tree" => Action::ClickTree(arg(verb, rest, idx)?),
            "expand_tree" => Action::ExpandTree(arg(verb, rest, idx)?),
            // The typed text is the rest of the line as written, inner
            // spacing included; the parser trims only the seam after the verb.
            "editor_type" => Action::EditorType(rest.to_string()),
            "key" => {
                let key = arg(verb, rest, idx)?;
                if !known_key(&key) {
                    return Err(format!("line {}: unknown key '{}'", idx + 1, key));
                }
                Action::Key(key)
            }
            "se_open" => {
                no_arg(verb, rest, idx)?;
                Action::SeOpen
            }
            "expect_status_bar" => Action::ExpectStatusBar(arg(verb, rest, idx)?),
            "expect_status_bar_not" => Action::ExpectStatusBarNot(arg(verb, rest, idx)?),
            "dump_png" => Action::DumpPng(arg(verb, rest, idx)?),
            _ => return Err(format!("line {}: unknown action '{}'", idx + 1, verb)),
        };
        out.push(action);
    }
    Ok(out)
}

fn arg(verb: &str, rest: &str, idx: usize) -> Result<String, String> {
    if rest.is_empty() { Err(format!("line {}: {} needs an argument", idx + 1, verb)) } else { Ok(rest.to_string()) }
}

fn no_arg(verb: &str, rest: &str, idx: usize) -> Result<(), String> {
    if rest.is_empty() { Ok(()) } else { Err(format!("line {}: {} takes no argument", idx + 1, verb)) }
}

/// Whether the `key` action understands `name`. Named keys the runner maps
/// to gpui keystrokes, anything else must be a single printable char. Validated
/// at parse time so typos surface with a line number instead of a silent
/// no-op at run time.
pub fn known_key(name: &str) -> bool {
    matches!(
        name,
        "up" | "down"
            | "left"
            | "right"
            | "enter"
            | "esc"
            | "backspace"
            | "tab"
            | "home"
            | "end"
            | "pageup"
            | "pagedown"
    ) || name.chars().count() == 1 && !name.chars().next().is_some_and(|c| c.is_whitespace() || c.is_control())
}

/// Resolves a script path against the project root. Absolute paths pass
/// through untouched.
pub fn resolve_path(root: &std::path::Path, script_path: &str) -> PathBuf {
    let p = PathBuf::from(script_path);
    if p.is_absolute() { p } else { root.join(p) }
}

/// The dump dir for `dump_png` actions: `<root>/.uitest-dumps`, inside the
/// project so a failed run's captures sit next to the state that made them.
pub fn dump_dir(root: &std::path::Path) -> PathBuf {
    root.join(".uitest-dumps")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_actions_in_order() {
        let script = "# comment\n\
                     open_file src/main.rs\n\
                     click_tree src\n\
                     editor_type hello world\n\
                     key down\n\
                     se_open\n\
                     expect_status_bar Ln 1, Col 1\n\
                     dump_png shot\n";
        let actions = parse(script).unwrap();
        assert_eq!(
            actions,
            vec![
                Action::OpenFile("src/main.rs".into()),
                Action::ClickTree("src".into()),
                Action::EditorType("hello world".into()),
                Action::Key("down".into()),
                Action::SeOpen,
                Action::ExpectStatusBar("Ln 1, Col 1".into()),
                Action::DumpPng("shot".into()),
            ]
        );
    }

    #[test]
    fn blank_and_comment_lines_are_skipped() {
        let actions = parse("\n# a\n   \n# b\nse_open\n").unwrap();
        assert_eq!(actions, vec![Action::SeOpen]);
    }

    #[test]
    fn unknown_action_is_a_line_numbered_error() {
        let err = parse("se_open\nnuke_everything now").unwrap_err();
        assert_eq!(err, "line 2: unknown action 'nuke_everything'");
    }

    #[test]
    fn missing_argument_is_an_error() {
        let err = parse("open_file").unwrap_err();
        assert_eq!(err, "line 1: open_file needs an argument");
    }

    #[test]
    fn se_open_rejects_arguments() {
        let err = parse("se_open extra").unwrap_err();
        assert_eq!(err, "line 1: se_open takes no argument");
    }

    #[test]
    fn editor_type_keeps_inner_spacing() {
        let actions = parse("editor_type  two  spaces here ").unwrap();
        assert_eq!(actions, vec![Action::EditorType("two  spaces here".into())]);
    }

    #[test]
    fn known_key_names() {
        assert!(known_key("down"));
        assert!(known_key("enter"));
        assert!(known_key("a"));
        assert!(known_key("="));
        assert!(!known_key("ctrl x"));
        assert!(!known_key(""));
    }

    #[test]
    fn unknown_key_name_is_a_line_numbered_error() {
        let err = parse("key ctrl x").unwrap_err();
        assert_eq!(err, "line 1: unknown key 'ctrl x'");
    }

    #[test]
    fn resolve_path_absolute_vs_relative() {
        let root = std::path::Path::new("/proj");
        assert_eq!(resolve_path(root, "src/main.rs"), PathBuf::from("/proj/src/main.rs"));
        assert_eq!(resolve_path(root, "/abs/x.rs"), PathBuf::from("/abs/x.rs"));
    }

    #[test]
    fn dump_dir_is_inside_the_project() {
        assert_eq!(dump_dir(std::path::Path::new("/proj")), PathBuf::from("/proj/.uitest-dumps"));
    }
}
