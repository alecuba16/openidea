//! The entry-gutter family: launchSettingsGutter.ts's .NET launch-profile
//! rows and markdownCommands.ts's Markdown command runner, both over the
//! npm entry gutter's provider shape (`entryGutter`: one mark per entry
//! line, click runs, right-click opens the row menu).
//!
//! - launchSettings: the `profiles` object of a `Properties/launchSettings.json`
//!   (or `My Project/launchSettings.json`), only `commandName: "Project"`
//!   profiles; the row menu offers the project's configuration for the
//!   profile (profileConfig: the saved one, else a temporary copy).
//! - Markdown: shell code blocks run in a terminal (the block's commands
//!   on the opening fence), a single line runs when a Run Anything
//!   provider recognizes it (`mvn test`, a configuration's name).

use crate::run_gutter::MAX_SCAN;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{LineDecoration, LineDecorationProvider};
use std::cell::RefCell;
use std::rc::Rc;

/// launchSettingsGutter.ts FILE: Properties/launchSettings.json or the
/// Visual Basic `My Project` folder.
pub fn is_launch_settings(path: &str) -> bool {
    let p = path.replace('\\', "/");
    p.ends_with("Properties/launchSettings.json") || p.ends_with("My Project/launchSettings.json")
}

/// markdownCommands.ts's `/\\.(md|markdown)$/i`.
pub fn is_markdown(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.ends_with(".md") || p.ends_with(".markdown")
}

/// The shell/powershell fence languages (markdownCommands.ts SHELL/POWERSHELL).
fn is_shell_language(language: &str) -> bool {
    matches!(language, "sh" | "bash" | "zsh" | "shell" | "shellscript" | "shell-script" | "console")
        || matches!(language, "powershell" | "pwsh" | "ps1")
}

/// markdownCommands.ts stripComment: `line` without a trailing `#`
/// comment outside quotes.
fn strip_comment(line: &str) -> String {
    let mut single = false;
    let mut double = false;
    let mut cut = None;
    let mut prev_space = true;
    for (i, c) in line.char_indices() {
        match c {
            '\'' if !double => single = !single,
            '"' if !single => double = !double,
            '#' if !single && !double && prev_space => {
                cut = Some(i);
                break;
            }
            _ => {}
        }
        prev_space = c.is_whitespace();
    }
    match cut {
        Some(i) => line[..i].trim_end().to_string(),
        None => line.to_string(),
    }
}

/// markdownCommands.ts trimPrompt: shell lines without a leading `$`
/// prompt or trailing comments; empty lines dropped.
pub fn trim_prompt(lines: &[&str]) -> Vec<String> {
    lines
        .iter()
        .map(|line| {
            let l = line.strip_prefix('$').unwrap_or(line);
            strip_comment(l).trim().to_string()
        })
        .filter(|l| !l.is_empty())
        .collect()
}

/// The runnable places of Markdown text (markdownCommands.ts
/// markdownCommands): shell blocks (on their opening fence) and block
/// lines `accepts` recognizes as commands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandEntry {
    /// 0-based buffer row the mark paints.
    pub row: usize,
    /// "block" (the fence) or "line".
    pub kind: &'static str,
    /// What runs: the block's commands, or the line's one.
    pub lines: Vec<String>,
}

/// Run Anything provider accepts (markdownCommands.ts `accepted`): the
/// port ships the built-in slice - a run configuration's name or a
/// shell-looking command line (`mvn test`, `./gradlew build`).
pub fn accepts_command(line: &str, config_names: &[&str]) -> bool {
    if config_names.contains(&line) {
        return true;
    }
    let trimmed = line.trim();
    trimmed.starts_with("mvn ")
        || trimmed.starts_with("./gradlew")
        || trimmed.starts_with("gradlew")
        || trimmed.starts_with("npm ")
        || trimmed.starts_with("cargo ")
        || trimmed.starts_with("go ")
}

/// The runnable entries of Markdown text (markdownCommands.ts).
pub fn markdown_commands(text: &str, config_names: &[&str]) -> Vec<CommandEntry> {
    if text.len() > MAX_SCAN {
        return Vec::new();
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let trimmed_open = lines[i].trim_start();
        let Some(open) = fence_marker(trimmed_open) else {
            i += 1;
            continue;
        };
        let marker_char = open.chars().next().unwrap();
        let language = trimmed_open[open.len()..].trim().to_ascii_lowercase();
        let close_len = open.len();
        let mut end = i + 1;
        while end < lines.len() {
            let t = lines[end].trim_start();
            if t.len() >= close_len
                && t.chars().take(close_len).all(|c| c == marker_char)
                && t[close_len..].trim().is_empty()
            {
                break;
            }
            end += 1;
        }
        let body: Vec<&str> = lines[i + 1..end.min(lines.len())].iter().map(|l| l.trim_end_matches('\r')).collect();
        let shell = is_shell_language(&language);
        if shell {
            let commands = trim_prompt(&body);
            if !commands.is_empty() {
                out.push(CommandEntry { row: i, kind: "block", lines: commands });
            }
        } else {
            for (k, raw) in body.iter().enumerate() {
                if let Some(command) = trim_prompt(&[raw]).first()
                    && accepts_command(command, config_names)
                {
                    out.push(CommandEntry { row: i + 1 + k, kind: "line", lines: vec![command.clone()] });
                }
            }
        }
        i = end + 1;
    }
    out
}

/// The FENCE head: 0-3 spaces then 3+ backticks or tildes; returns the
/// marker run ("```", "~~~").
fn fence_marker(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("   ").or(line.strip_prefix("  ")).or(line.strip_prefix(" ")).unwrap_or(line);
    let backticks = rest.chars().take_while(|c| *c == '`').count();
    if backticks >= 3 {
        return Some(&rest[..backticks]);
    }
    let tildes = rest.chars().take_while(|c| *c == '~').count();
    if tildes >= 3 {
        return Some(&rest[..tildes]);
    }
    None
}

/// One launchSettings profile row (npmGutter's ScriptEntry shape).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileEntry {
    pub name: String,
    /// 0-based buffer row of the profile key.
    pub row: usize,
}

/// The `profiles` object entries the gutter paints
/// (launchSettingsGutter.ts projectProfiles over npmGutter's
/// objectEntries): only `commandName: "Project"` profiles, all entries
/// while the text does not parse.
pub fn launch_settings_profiles(text: &str) -> Vec<ProfileEntry> {
    if text.len() > MAX_SCAN {
        return Vec::new();
    }
    crate::gutter::object_entries(text, "profiles")
        .into_iter()
        .filter(|(_, row)| profile_is_project(text, *row))
        .map(|(name, row)| ProfileEntry { name, row })
        .collect()
}

/// Whether the profile object at `row` holds `commandName: "Project"`
/// (launchSettingsGutter.ts projectProfiles' filter): the brace-matched
/// object below the key, a small scan.
fn profile_is_project(text: &str, row: usize) -> bool {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut depth = 0i32;
    let mut started = false;
    for line in lines.iter().skip(row) {
        if let Some(found) = line.find("commandName") {
            // Braces opened before the occurrence put the key inside the
            // profile object (one-line JSON keeps everything on `row`).
            let before = line[..found].matches('{').count() as i32 - line[..found].matches('}').count() as i32;
            if depth + before >= 1 && line[found..].contains("Project") {
                return true;
            }
        }
        for c in line.chars() {
            if c == '{' {
                depth += 1;
                started = true;
            } else if c == '}' {
                depth -= 1;
                if started && depth <= 0 {
                    return false;
                }
            }
        }
    }
    false
}

/// One gutter mark over either family: the entry name, its row and kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryMark {
    LaunchSettings { name: String, row: usize },
    Markdown { kind: &'static str, label: String, row: usize, lines: Vec<String> },
}

impl EntryMark {
    pub fn row(&self) -> usize {
        match self {
            Self::LaunchSettings { row, .. } | Self::Markdown { row, .. } => *row,
        }
    }

    /// The mark's decoration: the run glyph (the npm entry gutter's look).
    pub fn decoration(&self, theme: &IslandsTheme) -> LineDecoration {
        LineDecoration::new(self.row()).with_gutter_icon("icons/circle-play.svg", theme.success())
    }
}

/// The shared provider (the npm provider's shape over the pane's marks).
pub struct EntryLineDecorations {
    marks: Rc<RefCell<Vec<EntryMark>>>,
}

impl EntryLineDecorations {
    pub fn new(marks: Rc<RefCell<Vec<EntryMark>>>) -> Self {
        Self { marks }
    }
}

impl LineDecorationProvider for EntryLineDecorations {
    fn line_decorations(&self, rows: std::ops::Range<usize>, cx: &gpui_kit::App) -> Vec<LineDecoration> {
        let theme = ide_gpui::platform::theme::theme(cx);
        self.marks
            .borrow()
            .iter()
            .filter(|mark| rows.contains(&mark.row()))
            .map(|mark| mark.decoration(theme))
            .collect()
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

/// The Run Anything provider names snapshot (the run pane's
/// configuration names): the shell refreshes it whenever the
/// configuration list changes; the pane's Markdown parse reads it.
static CONFIG_NAMES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Reads the snapshot.
pub fn config_names() -> Vec<String> {
    CONFIG_NAMES.lock().map(|names| names.clone()).unwrap_or_default()
}

/// The shell's refresh entry point.
pub fn set_config_names(names: Vec<String>) {
    if let Ok(mut store) = CONFIG_NAMES.lock() {
        *store = names;
    }
}

/// The marks for a document: launchSettings profiles, Markdown commands
/// (Run Anything provider names feed the line-accepts gate), nothing else.
pub fn entry_marks(text: &str, path: &str, config_names: &[String]) -> Vec<EntryMark> {
    if is_launch_settings(path) {
        return launch_settings_profiles(text)
            .into_iter()
            .map(|p| EntryMark::LaunchSettings { name: p.name, row: p.row })
            .collect();
    }
    if is_markdown(path) {
        let names: Vec<&str> = config_names.iter().map(String::as_str).collect();
        return markdown_commands(text, &names)
            .into_iter()
            .map(|c| EntryMark::Markdown {
                kind: c.kind,
                label: c.lines.first().cloned().unwrap_or_default(),
                row: c.row,
                lines: c.lines,
            })
            .collect();
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fence_blocks_detected_with_commands() {
        let text = "```bash\n$ echo hi\ncargo build # comment\n```\n";
        let out = markdown_commands(text, &[]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].kind, "block");
        assert_eq!(out[0].row, 0);
        assert_eq!(out[0].lines, ["echo hi".to_string(), "cargo build".to_string()]);
    }

    #[test]
    fn recognized_line_inside_any_block() {
        let text = "```js\nmvn test\nnothing\n```\n";
        let out = markdown_commands(text, &[]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].kind, "line");
        assert_eq!(out[0].row, 1);
        assert_eq!(out[0].lines, ["mvn test".to_string()]);
    }

    #[test]
    fn config_name_line_accepted() {
        let text = "```\nspring boot dev\n```\n";
        let out = markdown_commands(text, &["spring boot dev"]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].lines, ["spring boot dev".to_string()]);
    }

    #[test]
    fn tildes_fences_and_powershell_filter() {
        let text = "~~~powershell\nWrite-Host hi\n~~~\n";
        let out = markdown_commands(text, &[]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].lines, ["Write-Host hi".to_string()]);
    }

    #[test]
    fn trim_prompt_strips_prompts_and_comments() {
        assert_eq!(trim_prompt(&["$ ls -la", "plain # note", ""]), ["ls -la".to_string(), "plain".to_string()]);
    }

    #[test]
    fn launch_settings_profile_rows() {
        let text = "{\n  \"profiles\": {\n    \"https\": {\n      \"commandName\": \"Project\"\n    },\n    \"IIS\": {\n      \"commandName\": \"IIS\"\n    }\n  }\n}";
        let out = launch_settings_profiles(text);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].name, "https");
        assert_eq!(out[0].row, 2);
    }

    #[test]
    fn entry_marks_pick_the_family_by_path() {
        // A `profiles` object with no Project-profile rows paints nothing.
        assert!(entry_marks("{\"profiles\": {}}", "Properties/launchSettings.json", &[]).is_empty());
        assert!(matches!(
            entry_marks(
                "{\"profiles\": {\"https\": {\"commandName\": \"Project\"}}}",
                "Properties/launchSettings.json",
                &[]
            )
            .first(),
            Some(EntryMark::LaunchSettings { .. })
        ));
        assert!(!entry_marks("```sh\necho hi\n```", "readme.md", &[]).is_empty());
        assert!(entry_marks("hello", "src/main.rs", &[]).is_empty());
    }
}
